//! Motion reconstruction for the opt-in FSR hybrid mode. AMD writes one
//! midpoint into a private texture. The same direct queue checks it against
//! the real frames while generating both quarters. The presenter only reads
//! the three final outputs, never the history or the raw midpoint.

#[cfg(all(test, target_os = "windows"))]
#[path = "warp.rs"]
mod warp;

use std::sync::Arc;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::{INPUT_REST, Inputs, Made, Pictures, describe, texture, transition};

const SHADER: &str = include_str!("hybrid.hlsl");
const WORDS: u32 = 11;

pub(super) struct State {
    made: Made,
    pass: Arc<Pass>,
    views: Vec<Arc<ID3D12DescriptorHeap>>,
    jitter: [f32; 2],
}

struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    history: ID3D12Resource,
    native_mid: ID3D12Resource,
}

// The list's retirement queue holds this until the graphics fence passes.
// Never edit a descriptor table a previous dispatch can still read.
pub(super) struct Dispatch {
    pass: Arc<Pass>,
    views: Arc<ID3D12DescriptorHeap>,
    constants: [u32; WORDS as usize],
    pub warmup: bool,
}

fn supports(device: &ID3D12Device, format: DXGI_FORMAT, store: bool) -> bool {
    let mut caps = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    // SAFETY: a format query with the size of its own structure.
    let result = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&raw mut caps).cast(),
            size_of_val(&caps) as u32,
        )
    };
    result.is_ok()
        && caps.Support1.0 & D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE.0 != 0
        && (!store
            || (caps.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
                && caps.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0))
}

fn motion_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R16G16_TYPELESS => DXGI_FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R32G32_TYPELESS => DXGI_FORMAT_R32G32_FLOAT,
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R16G16_FLOAT
        | DXGI_FORMAT_R32G32_FLOAT
        | DXGI_FORMAT_R16G16_SNORM
        | DXGI_FORMAT_R16G16B16A16_FLOAT
        | DXGI_FORMAT_R32G32B32A32_FLOAT => format,
        _ => return None,
    })
}

impl Pass {
    fn make(
        device: &ID3D12Device,
        history: ID3D12Resource,
        native_mid: ID3D12Resource,
    ) -> windows::core::Result<Self> {
        let range = |kind, count, start| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: count,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: start,
        };
        let ranges = [
            range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 5, 0),
            range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 3, 5),
        ];
        let params = [
            crate::host::root_param_constants(0, WORDS),
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = crate::host::compile(SHADER, s!("main"), s!("cs_5_1"))?;
        // SAFETY: all arrays and the shader blob outlive their creation calls.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let pipeline =
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })?;
            Ok(Self {
                root,
                pipeline,
                history,
                native_mid,
            })
        }
    }
}

fn new_table(device: &ID3D12Device) -> windows::core::Result<ID3D12DescriptorHeap> {
    // SAFETY: eight descriptors, owned and populated before recording.
    unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: 8,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        })
    }
}

fn fill_table(
    device: &ID3D12Device,
    views: &ID3D12DescriptorHeap,
    reads: [&ID3D12Resource; 5],
    writes: [&ID3D12Resource; 3],
    motion: DXGI_FORMAT,
) {
    // SAFETY: the heap is idle. Each texture is a single-sampled 2D
    // resource, and all eight descriptors are retained by this submission.
    unsafe {
        let start = views.GetCPUDescriptorHandleForHeapStart().ptr;
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
            as usize;
        let cpu = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: start + i * step,
        };
        for (i, source) in reads.into_iter().enumerate() {
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: if i == 3 {
                    motion
                } else {
                    source.GetDesc().Format
                },
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV {
                        MipLevels: 1,
                        ..Default::default()
                    },
                },
            };
            device.CreateShaderResourceView(source, Some(&view), cpu(i));
        }
        for (i, target) in writes.into_iter().enumerate() {
            device.CreateUnorderedAccessView(target, None::<&ID3D12Resource>, None, cpu(5 + i));
        }
    }
}

pub(super) fn prepare(
    state: &mut Option<State>,
    device: &ID3D12Device,
    made: Made,
    pictures: &Pictures,
    inputs: &Inputs,
    scene: Option<&ID3D12Resource>,
    reset: bool,
) -> Result<Dispatch, String> {
    let (desc, key) = describe(&pictures.kept);
    let (field, _) = describe(&inputs.copies.vectors);
    let motion =
        motion_format(field.Format).ok_or_else(|| format!("motion format {}", field.Format.0))?;
    let [vw, vh] = inputs.vectors_size;
    if field.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || field.DepthOrArraySize != 1
        || field.SampleDesc.Count != 1
        || vw == 0
        || vh == 0
        || u64::from(vw) > field.Width
        || vh > field.Height
        || inputs.render.contains(&0)
        || !inputs
            .vectors_scale
            .iter()
            .chain(&inputs.jitter)
            .all(|v| v.is_finite())
    {
        return Err("invalid motion field".to_owned());
    }
    let rebuild = state.as_ref().is_none_or(|s| s.made != made);
    if rebuild {
        if !supports(device, desc.Format, true) || !supports(device, motion, false) {
            return Err("unsupported picture or velocity sampling format".to_owned());
        }
        let history = texture(&desc, INPUT_REST).ok_or("no history texture")?;
        let native_mid = texture(&desc, INPUT_REST).ok_or("no intermediate midpoint texture")?;
        let pass = Pass::make(device, history, native_mid)
            .map_err(|e| format!("interpolation pipeline: {e}"))?;
        *state = Some(State {
            made,
            pass: Arc::new(pass),
            views: Vec::new(),
            jitter: inputs.jitter,
        });
    }
    let state = state.as_mut().ok_or("no interpolation resources")?;
    let views = if let Some(item) = state.views.iter().find(|v| Arc::strong_count(v) == 1) {
        item.clone()
    } else {
        if state.views.len() >= 32 {
            return Err("too many pending interpolation lists".to_owned());
        }
        let table = Arc::new(new_table(device).map_err(|e| format!("descriptor heap: {e}"))?);
        state.views.push(table.clone());
        table
    };
    let scene = scene.filter(|r| describe(r).1 == key);
    let [first, mid, last] = pictures.generated.as_slice() else {
        return Err("missing quarter outputs".to_owned());
    };
    fill_table(
        device,
        &views,
        [
            &state.pass.history,
            &state.pass.native_mid,
            &pictures.kept,
            &inputs.copies.vectors,
            scene.unwrap_or(&pictures.kept),
        ],
        [first, mid, last],
        motion,
    );
    let mut constants = [0; WORDS as usize];
    for i in 0..2 {
        let scale = inputs.vectors_scale[i];
        let field_size = inputs.vectors_size[i] as f32;
        let size = [desc.Width as u32, desc.Height][i];
        constants[i] = (1.0 / size as f32).to_bits();
        constants[i + 2] = ((if scale == 0.0 { 1.0 } else { scale }) / field_size).to_bits();
        constants[i + 4] = inputs.vectors_size[i];
        if inputs.vectors_jittered {
            constants[i + 6] =
                ((state.jitter[i] - inputs.jitter[i]) / inputs.render[i] as f32).to_bits();
        }
        constants[i + 8] = size;
    }
    constants[10] = u32::from(scene.is_some());
    state.jitter = inputs.jitter;
    Ok(Dispatch {
        pass: state.pass.clone(),
        views,
        constants,
        warmup: reset || rebuild,
    })
}

impl Dispatch {
    // Only this graphics queue accesses the intermediate. Bracket even a
    // warm-up or failed call so the next submission sees the same state.
    pub(super) fn begin(&self, list: &ID3D12GraphicsCommandList) -> &ID3D12Resource {
        let mid = &self.pass.native_mid;
        // SAFETY: retained through retirement of the list alongside history.
        unsafe {
            list.ResourceBarrier(&[transition(
                mid,
                INPUT_REST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
        }
        mid
    }

    pub(super) fn finish(
        &self,
        list: &ID3D12GraphicsCommandList,
        current: &ID3D12Resource,
        scene: Option<&ID3D12Resource>,
        success: bool,
    ) {
        let pass = &self.pass;
        let uav = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let src = D3D12_RESOURCE_STATE_COPY_SOURCE;
        let dst = D3D12_RESOURCE_STATE_COPY_DEST;
        let history_source = scene.filter(|_| self.constants[10] != 0).unwrap_or(current);
        // SAFETY: FSR has returned the middle output in UAV state. The
        // current picture and history are compute-readable. Our list is
        // ordered after every earlier history update on this direct queue.
        unsafe {
            list.ResourceBarrier(&[transition(&pass.native_mid, uav, INPUT_REST)]);
            if !success {
                return;
            }
            if !self.warmup {
                list.SetDescriptorHeaps(&[Some((*self.views).clone())]);
                list.SetComputeRootSignature(&pass.root);
                list.SetPipelineState(&pass.pipeline);
                list.SetComputeRoot32BitConstants(0, WORDS, self.constants.as_ptr().cast(), 0);
                list.SetComputeRootDescriptorTable(
                    1,
                    self.views.GetGPUDescriptorHandleForHeapStart(),
                );
                list.Dispatch(
                    self.constants[8].div_ceil(8),
                    self.constants[9].div_ceil(8),
                    1,
                );
            }
            list.ResourceBarrier(&[
                transition(history_source, INPUT_REST, src),
                transition(&pass.history, INPUT_REST, dst),
            ]);
            list.CopyResource(&pass.history, history_source);
            list.ResourceBarrier(&[
                transition(&pass.history, dst, INPUT_REST),
                transition(history_source, src, INPUT_REST),
            ]);
        }
    }
}

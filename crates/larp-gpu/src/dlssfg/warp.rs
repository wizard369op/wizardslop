// A 33x9 offscreen fixture on Microsoft's software adapter. The width
// exercises partial thread groups. No game, physical GPU or vendor SDK.
use super::*;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4,
};
use windows::core::Interface;

const W: u32 = 33;
const H: u32 = 9;
const COLOR: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const FLOW: DXGI_FORMAT = DXGI_FORMAT_R32G32_FLOAT;

fn resource(
    device: &ID3D12Device,
    heap: D3D12_HEAP_TYPE,
    format: DXGI_FORMAT,
    state: D3D12_RESOURCE_STATES,
) -> windows::core::Result<ID3D12Resource> {
    let buffer = format == DXGI_FORMAT_UNKNOWN;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: if buffer {
            D3D12_RESOURCE_DIMENSION_BUFFER
        } else {
            D3D12_RESOURCE_DIMENSION_TEXTURE2D
        },
        Width: if buffer {
            512 * u64::from(H)
        } else {
            u64::from(W)
        },
        Height: if buffer { 1 } else { H },
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: if buffer {
            D3D12_TEXTURE_LAYOUT_ROW_MAJOR
        } else {
            D3D12_TEXTURE_LAYOUT_UNKNOWN
        },
        Flags: if buffer {
            D3D12_RESOURCE_FLAG_NONE
        } else {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        },
        ..Default::default()
    };
    let mut output = None;
    // SAFETY: single-owner committed fixture resources.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: heap,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &desc,
            state,
            None,
            &mut output,
        )?;
    }
    Ok(output.expect("committed resource"))
}

fn location(resource: &ID3D12Resource, buffer: Option<DXGI_FORMAT>) -> D3D12_TEXTURE_COPY_LOCATION {
    // SAFETY: the caller retains the resource for the entire submission.
    let borrowed = unsafe { std::mem::transmute_copy(resource) };
    if let Some(format) = buffer {
        D3D12_TEXTURE_COPY_LOCATION {
            pResource: borrowed,
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: format,
                        Width: W,
                        Height: H,
                        Depth: 1,
                        RowPitch: 512,
                    },
                },
            },
        }
    } else {
        D3D12_TEXTURE_COPY_LOCATION {
            pResource: borrowed,
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: 0,
            },
        }
    }
}

#[test]
fn software_quarters_follow_motion_and_keep_the_hud() -> windows::core::Result<()> {
    run_fixture(false)
}

#[test]
fn software_pan_keeps_foreground_and_rejects_midpoint_trails() -> windows::core::Result<()> {
    run_fixture(true)
}

// A still subject in front of a bright moving background. The simulated
// midpoint loses the subject, leaves a red trail and fills the exposed
// border with a clamped sample. Each case occupies whole scanlines.
const SUBJECT: u32 = 0xff604020;
const LIGHT: u32 = 0xff0000ff;
const DARK: u32 = 0xff101010;

fn pan_row(row: &mut [u32], y: usize, input: usize, x: usize) {
    let width = W as usize;
    if input == 3 {
        for k in 0..width {
            let dx = match y {
                0..=2 if (13..=18).contains(&k) => 0.0f32,
                1 => 8.0,
                2 => -12.0,
                4 => f32::NAN,
                5 => 0.0,
                _ => -8.0,
            };
            row[k * 2] = dx.to_bits();
        }
        return;
    }
    row[..width].fill(DARK);
    match y {
        0..=2 => {
            // The foreground stays in screen space. At a motion boundary,
            // an otherwise plausible background lookup in the old image
            // can hit the subject. Inject that same error in the midpoint.
            row[13..=18].fill(if input == 1 { LIGHT } else { SUBJECT });
            // Two lights pan 12 pixels behind the subject. Each is visible in
            // just one real frame, so selecting the same frame everywhere
            // would lose one of the lights or leave a copy of the subject.
            if y == 2 && input != 1 {
                row[if input == 0 { 3 } else { 29 }] = LIGHT;
            }
            if input == 1 {
                match y {
                    0 => row[19..=22].fill(SUBJECT),
                    1 => row[9..=12].fill(SUBJECT),
                    _ => {
                        row[19..=24].fill(SUBJECT);
                        row[9] = LIGHT;
                    }
                }
            }
        }
        3 => {
            row[x] = LIGHT;
            if input == 1 {
                row[16] = LIGHT;
            }
        }
        4 | 5 => row[..width].fill(match input {
            0 => DARK,
            1 => 0xff808080,
            _ => 0xffeeeeee,
        }),
        6 => row[..width].fill(if input == 1 { LIGHT } else { SUBJECT }),
        _ => row[..width].fill(match input {
            0 => 0xff303030,
            1 => 0xff363636,
            _ => 0xff383838,
        }),
    }
}

fn check_pan(row: &[u32], y: usize, expected: usize) {
    match y {
        0..=2 => {
            // Checking only the centre missed a second, displaced outline.
            let travelled = (expected - 8) * 3 / 2;
            for (k, &pixel) in row[..W as usize].iter().enumerate() {
                if y == 2 && (k == 3 + travelled || k == 17 + travelled) {
                    assert_eq!(pixel, LIGHT, "lost moving light at {k}, phase {expected}");
                } else if (13..=18).contains(&k) {
                    assert_eq!(pixel, SUBJECT, "background bled through the subject");
                } else {
                    assert_eq!(
                        pixel, DARK,
                        "second silhouette at {k}, row {y}, phase {expected}"
                    );
                }
            }
        }
        3 => {
            for (k, &pixel) in row[..W as usize].iter().enumerate() {
                assert_eq!(
                    pixel,
                    if k == expected { LIGHT } else { DARK },
                    "pole at {k}, expected {expected}"
                );
            }
        }
        4 | 5 => assert_eq!(
            row[16],
            if expected < 12 { DARK } else { 0xffeeeeee },
            "unreliable motion blended two different surfaces"
        ),
        6 => {
            assert_eq!(row[0], SUBJECT, "exposed left edge");
            assert_eq!(row[W as usize - 1], SUBJECT, "exposed right edge");
        }
        _ if expected == 12 => assert_eq!(row[16], 0xff363636, "good FSR midpoint changed"),
        _ => {}
    }
}

fn run_fixture(pan: bool) -> windows::core::Result<()> {
    // SAFETY: the software device, list, uploads, descriptors and readbacks
    // all outlive the fence wait. Each mapped row occupies exactly 512 bytes.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter()?;
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device)?;
        let device = device.unwrap();
        let direct = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: direct,
            ..Default::default()
        })?;
        let alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(direct)?;
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, direct, &alloc, None::<&ID3D12PipelineState>)?;
        let uav = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let dst = D3D12_RESOURCE_STATE_COPY_DEST;
        let src = D3D12_RESOURCE_STATE_COPY_SOURCE;
        let tex = |format, state| resource(&device, D3D12_HEAP_TYPE_DEFAULT, format, state);
        let mut uploads = Vec::new();
        let mut inputs = Vec::new();
        for (i, x) in [8, 12, 16, 0, 16].into_iter().enumerate() {
            let format = if i == 3 { FLOW } else { COLOR };
            let texture = tex(format, dst)?;
            let upload = resource(
                &device,
                D3D12_HEAP_TYPE_UPLOAD,
                DXGI_FORMAT_UNKNOWN,
                D3D12_RESOURCE_STATE_GENERIC_READ,
            )?;
            let mut ptr = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut ptr))?;
            let rows = std::slice::from_raw_parts_mut(ptr.cast::<u32>(), H as usize * 128);
            rows.fill(0);
            for (y, row) in rows.chunks_exact_mut(128).enumerate() {
                if pan {
                    pan_row(row, y, i, x);
                } else if i == 3 {
                    for k in 0..W as usize {
                        row[k * 2] = (-8.0f32).to_bits();
                    }
                } else {
                    row[x] = 0xff0000ff;
                    if i == 2 {
                        row[26] = 0xff00ff00;
                    }
                }
            }
            upload.Unmap(0, None);
            list.CopyTextureRegion(
                &location(&texture, None),
                0,
                0,
                0,
                &location(&upload, Some(format)),
                None,
            );
            list.ResourceBarrier(&[transition(&texture, dst, INPUT_REST)]);
            inputs.push(texture);
            uploads.push(upload);
        }
        let history = tex(COLOR, INPUT_REST)?;
        let pass = Arc::new(Pass::make(&device, history, inputs[1].clone())?);
        let outputs = [tex(COLOR, uav)?, tex(COLOR, uav)?, tex(COLOR, uav)?];
        let views = Arc::new(new_table(&device)?);
        fill_table(
            &device,
            &views,
            [
                &pass.history,
                &inputs[1],
                &inputs[2],
                &inputs[3],
                &inputs[4],
            ],
            [&outputs[0], &outputs[1], &outputs[2]],
            FLOW,
        );
        let dx = (1.0 / W as f32).to_bits();
        let dy = (1.0 / H as f32).to_bits();
        let constants = [dx, dy, dx, dy, W, H, 0, 0, W, H, 1];
        let mut frame = Dispatch {
            pass,
            views,
            constants,
            warmup: true,
        };
        frame.begin(&list);
        frame.finish(&list, &inputs[0], None, true);
        frame.warmup = false;
        // A failed provider call must not advance history.
        frame.begin(&list);
        frame.finish(&list, &inputs[2], Some(&inputs[4]), false);
        frame.begin(&list);
        frame.finish(&list, &inputs[2], Some(&inputs[4]), true);
        let mut results = Vec::new();
        for output in &outputs {
            let readback = resource(&device, D3D12_HEAP_TYPE_READBACK, DXGI_FORMAT_UNKNOWN, dst)?;
            list.ResourceBarrier(&[transition(output, uav, src)]);
            list.CopyTextureRegion(
                &location(&readback, Some(COLOR)),
                0,
                0,
                0,
                &location(output, None),
                None,
            );
            results.push(readback);
        }
        list.Close()?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        queue.ExecuteCommandLists(&[Some(list.cast()?)]);
        queue.Signal(&fence, 1)?;
        let start = std::time::Instant::now();
        while fence.GetCompletedValue() < 1 {
            assert!(start.elapsed().as_secs() < 15, "WARP timeout");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        device.GetDeviceRemovedReason()?;
        for (result, expected) in results.iter().zip([10, 12, 14]) {
            let mut ptr = std::ptr::null_mut();
            result.Map(0, None, Some(&mut ptr))?;
            let rows = std::slice::from_raw_parts(ptr.cast::<u32>(), H as usize * 128);
            for (y, row) in rows.chunks_exact(128).enumerate() {
                if pan {
                    check_pan(row, y, expected);
                    continue;
                }
                assert_eq!(row[26], 0xff00ff00, "embedded HUD changed");
                for (k, pixel) in row[..W as usize].iter().enumerate() {
                    if k == expected {
                        assert!(pixel & 255 >= 253, "missing moving stripe at {k}");
                    } else {
                        assert!(
                            pixel & 255 <= 2,
                            "unexpected red at {k} for quarter {expected}"
                        );
                    }
                }
            }
            result.Unmap(0, None);
        }
    }
    Ok(())
}

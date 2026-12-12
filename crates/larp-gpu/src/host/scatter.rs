//! Optional coalescing of small fed-heap transfers on the upload queue.
//!
//! The queue, fences and allocator pool belong to the whole upload stream.
//! In this mode it is a COMPUTE or DIRECT queue, so plain copies and dispatches stay
//! ordered without another handoff. Each disjoint run has its own Execute.
//! Other buffer classes and unusable runs still use CopyBufferRegion.
//!
//! This consumes only bytes already staged. The CPU never reads the title's
//! memory here. In particular, an unannounced gap can contain GPU writes.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::{CopyClass, CopyRef, compile, root_param_descriptor, root_signature_from_params, transition};
use crate::staging::Staging;

const LEAST: usize = 64;
const MOST: usize = 65535;
const MAX_SIZE: u64 = 2048;
const LIMIT: u64 = 0x7fff_ffc0;

pub(super) struct Kernel {
    pub(super) kind: D3D12_COMMAND_LIST_TYPE,
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    tables: Mutex<Staging>,
}

pub(super) fn queue(device: &ID3D12Device) -> windows::core::Result<(ID3D12CommandQueue, Option<Kernel>)> {
    let create = |kind| {
        // SAFETY: ordinary queue creation on the host device.
        unsafe {
            device.CreateCommandQueue::<ID3D12CommandQueue>(&D3D12_COMMAND_QUEUE_DESC {
                Type: kind,
                ..Default::default()
            })
        }
    };
    let kind = match std::env::var("LARP_SCATTER_UPLOADS").as_deref() {
        Ok("compute") => Some(D3D12_COMMAND_LIST_TYPE_COMPUTE),
        Ok("direct") => Some(D3D12_COMMAND_LIST_TYPE_DIRECT),
        _ => None,
    };
    if let Some(kind) = kind
        && crate::perf_flags::opt_copy_batch()
    {
        match Kernel::new(device, kind).and_then(|kernel| Ok((create(kind)?, kernel))) {
            Ok((queue, kernel)) => {
                tracing::info!(?kind, "small fed heap writes on a shader-capable upload queue (LARP_SCATTER_UPLOADS)");
                return Ok((queue, Some(kernel)));
            }
            Err(e) => tracing::warn!("could not start scatter uploads ({e}), keeping the copy queue"),
        }
    }
    Ok((create(D3D12_COMMAND_LIST_TYPE_COPY)?, None))
}

struct Group {
    start: usize,
    count: u32,
    source: u64,
}

pub(super) struct Plan {
    pub(super) ordinary: usize,
    destination: usize,
    copied: bool,
    table: u64,
    groups: Vec<Group>,
    bytes: u64,
    count: usize,
}

#[inline]
fn region(from: u64, at: u64, size: u64, source: u64, destination: u64, slot: usize) -> Option<[u32; 4]> {
    if size == 0
        || size > MAX_SIZE
        || (from | at | size) & 3 != 0
        || from.checked_add(size)? > source.min(LIMIT)
        || at.checked_add(size)? > destination.min(LIMIT)
    {
        return None;
    }
    Some([from as u32, at as u32, size as u32, slot as u32])
}

// The unused fourth word holds the slot in the sorted run until upload.
// Only compact after the entire table has been successfully staged.
fn compact(run: &mut [usize], regions: &[[u32; 4]]) -> usize {
    let mut first = 0;
    let mut out = 0;
    for &[_, _, _, slot] in regions {
        let slot = slot as usize;
        debug_assert!(slot >= first && slot < run.len());
        if first < slot {
            run.copy_within(first..slot, out);
            out += slot - first;
        }
        first = slot + 1;
    }
    let n = out + run.len() - first;
    run.copy_within(first.., out);
    n
}

impl Kernel {
    fn new(device: &ID3D12Device, kind: D3D12_COMMAND_LIST_TYPE) -> windows::core::Result<Kernel> {
        let bytes = compile(include_str!("scatter.hlsl"), windows::core::s!("scatter"), windows::core::s!("cs_5_1"))?;
        let root = root_signature_from_params(
            device,
            &[
                root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
                root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
                root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            ],
        )?;
        // SAFETY: borrowed signature (ManuallyDrop) and code live throughout creation.
        let pso = unsafe {
            device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() },
                ..Default::default()
            })?
        };
        let tables = Staging::new(crate::staging::Traffic::Other, "scatter upload ranges", |_, _| {});
        Ok(Self { kind, root, pso, tables: Mutex::new(tables) })
    }

    fn upload(&self, number: u64, rows: &[[u32; 4]]) -> Option<u64> {
        let mut made = None;
        let bytes = std::mem::size_of_val(rows);
        debug_assert!((LEAST..=MOST).contains(&rows.len()) && bytes < 4 << 20);
        loop {
            let mut tables = self.tables.lock().unwrap_or_else(|e| e.into_inner());
            let piece = match tables.cut_from(bytes as u64, &mut made) {
                Ok(piece) => piece,
                Err(want) => {
                    drop(tables);
                    made = Some(want.make()?);
                    continue;
                }
            };
            // Never rely on a standalone allocation after dropping this piece.
            let arena = piece.arena?;
            // SAFETY: a unique mapped range under the staging lock. The arena
            // retains the buffer through the submission that waits for us.
            let address = unsafe {
                std::ptr::copy_nonoverlapping(rows.as_ptr().cast::<u8>(), piece.data, bytes);
                piece.buffer.GetGPUVirtualAddress()
            };
            tables.taken(Some(arena), number);
            return (address != 0).then_some(address + piece.offset);
        }
    }

    /// Called after sorting a single disjoint run by (destination, source, offset).
    /// Either stage a complete plan and move plain copies to the front or leave
    /// the original run intact. The dispatch reads the same buffers as the copies.
    pub(super) fn plan(&self, number: u64, copies: &[CopyRef<'_>], run: &mut [usize]) -> Option<Plan> {
        if !(LEAST..=MOST).contains(&run.len()) {
            return None;
        }
        let destination = *run.iter().find(|&&i| matches!(copies[i].class, CopyClass::Heap))?;
        let target = copies[destination].to;
        // SAFETY: the feed holds its destination live throughout submission.
        let desc = unsafe { target.GetDesc() };
        if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER
            || desc.Flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS == D3D12_RESOURCE_FLAG_NONE
            || unsafe { target.GetGPUVirtualAddress() } == 0
        {
            return None;
        }
        let mut rows = Vec::with_capacity(run.len());
        let mut groups = Vec::new();
        let mut writes = 0;
        let mut seen = 0;
        let mut bytes = 0;
        for chunk in run.chunk_by(|&a, &b| {
            copies[a].to.as_raw() == copies[b].to.as_raw() && copies[a].from.as_raw() == copies[b].from.as_raw()
        }) {
            let base = seen;
            seen += chunk.len();
            let first = &copies[chunk[0]];
            if first.to.as_raw() != target.as_raw() {
                continue;
            }
            writes += chunk.len();
            if chunk.len() < LEAST {
                continue;
            }
            // SAFETY: the source is a staging buffer held for this submission.
            let (source, address) = unsafe { (first.from.GetDesc(), first.from.GetGPUVirtualAddress()) };
            if source.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER
                || source.Flags & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE != D3D12_RESOURCE_FLAG_NONE
                || address == 0
            {
                continue;
            }
            let start = rows.len();
            let mut size = 0;
            for (j, &i) in chunk.iter().enumerate() {
                let c = &copies[i];
                if matches!(c.class, CopyClass::Heap)
                    && let Some(range) = region(c.offset, c.at, c.len, source.Width, desc.Width, base + j)
                {
                    rows.push(range);
                    size += c.len;
                }
            }
            let count = rows.len() - start;
            if count < LEAST {
                rows.truncate(start);
            } else {
                groups.push(Group { start, count: count as u32, source: address });
                bytes += size;
            }
        }
        if groups.is_empty() {
            return None;
        }
        let Some(table) = self.upload(number, &rows) else {
            MISSED.fetch_add(1, Relaxed);
            return None;
        };
        Some(Plan {
            ordinary: compact(run, &rows),
            destination,
            copied: writes > rows.len(),
            table,
            groups,
            bytes,
            count: rows.len(),
        })
    }

    /// After any plain copies in this run, before closing the list. A plain
    /// copy promotes this destination to COPY_DEST. Otherwise it starts in
    /// COMMON (buffers decay after each Execute). The transition back orders
    /// the writes. All dispatches here write disjoint bytes in one buffer.
    pub(super) fn emit(
        &self,
        list: &ID3D12GraphicsCommandList,
        copies: &[CopyRef<'_>],
        plan: Plan,
        local: &mut [u64; 2 * super::COPY_CLASSES],
    ) {
        let target = copies[plan.destination].to;
        let before = if plan.copied { D3D12_RESOURCE_STATE_COPY_DEST } else { D3D12_RESOURCE_STATE_COMMON };
        let uav = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        // SAFETY: this is a compute-capable list owned by this submission. The kernel
        // owns the root and PSO. All root VAs stay live through its completion,
        // and region() checked both ends of each raw load/store.
        unsafe {
            list.ResourceBarrier(&[transition(target, before, uav)]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pso);
            list.SetComputeRootUnorderedAccessView(2, target.GetGPUVirtualAddress());
            for group in &plan.groups {
                list.SetComputeRootShaderResourceView(0, group.source);
                list.SetComputeRootShaderResourceView(1, plan.table + 16 * group.start as u64);
                list.Dispatch(group.count, 1, 1);
            }
            list.ResourceBarrier(&[transition(target, uav, D3D12_RESOURCE_STATE_COMMON)]);
        }
        local[2 * CopyClass::Heap as usize] += plan.count as u64;
        local[2 * CopyClass::Heap as usize + 1] += plan.bytes;
        RANGES.fetch_add(plan.count as u64, Relaxed);
        BYTES.fetch_add(plan.bytes, Relaxed);
        GROUPS.fetch_add(plan.groups.len() as u64, Relaxed);
    }
}

static RANGES: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static GROUPS: AtomicU64 = AtomicU64::new(0);
static MISSED: AtomicU64 = AtomicU64::new(0);

pub(super) fn report(frames: f64) {
    let per_frame = |c: &AtomicU64| c.swap(0, Relaxed) as f64 / frames;
    let [ranges, bytes, groups, missed] = [&RANGES, &BYTES, &GROUPS, &MISSED].map(per_frame);
    if crate::cardzones::times() && (ranges > 0.0 || missed > 0.0) {
        tracing::info!(
            "of the fed heap copies per frame, scatter uploads: {ranges:.1} ranges ({:.3} MB) in {groups:.1} dispatches, {missed:.1} table failures",
            bytes / 1e6
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_both_buffer_ends_alignment_and_shader_limit() {
        assert_eq!(region(4, 8, 20, 24, 28, 21), Some([4, 8, 20, 21]));
        assert_eq!(region(LIMIT - 4, LIMIT - 4, 4, u64::MAX, u64::MAX, 0).unwrap()[2], 4);
        assert!(region(4, 8, 20, 23, 28, 0).is_none());
        assert!(region(4, 8, 20, 24, 27, 0).is_none());
        for (from, at, size) in [
            (0, 0, 0),
            (1, 0, 4),
            (0, 2, 4),
            (0, 0, 3),
            (0, 0, MAX_SIZE + 4),
            (LIMIT, 0, 4),
            (0, LIMIT, 4),
            (u64::MAX - 3, 0, 4),
            (0, u64::MAX - 3, 4),
        ] {
            assert!(region(from, at, size, u64::MAX, u64::MAX, 0).is_none());
        }
    }

    #[test]
    fn conventional_prefix_is_the_stable_complement_of_the_table() {
        for mask in 0..=255 {
            let mut run = [4, 15, 9, 101, 2, 7, 66, 5];
            let entries: Vec<_> = (0..8).filter(|i| (mask >> i) & 1 != 0).map(|slot| [0, 0, 4, slot]).collect();
            let expected: Vec<_> =
                run.iter().enumerate().filter(|(i, _)| (mask >> i) & 1 == 0).map(|(_, e)| *e).collect();
            let end = compact(&mut run, &entries);
            assert_eq!(&run[..end], expected);
        }
    }

    #[test]
    fn word_and_vector_loops_cover_each_word_exactly_once() {
        for size in (4..=MAX_SIZE as usize).step_by(4) {
            let mut words = vec![0u32; size / 4];
            for lane in 0..32 {
                let mut p = lane * 16;
                while p + 16 <= size {
                    for w in &mut words[p / 4..p / 4 + 4] {
                        *w += 1;
                    }
                    p += 512;
                }
                if lane * 4 < (size & 15) {
                    words[(size & !15) / 4 + lane] += 1;
                }
            }
            assert!(words.into_iter().all(|n| n == 1));
        }
    }

    #[test]
    fn hybrid_runs_keep_last_writer_gaps_and_odd_transfers() {
        let mut seed = 417u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as usize
        };
        for round in 0..80 {
            let source: Vec<u8> = (0..8192).map(|_| (random() >> 24) as u8).collect();
            let copies: Vec<_> = (0..256)
                .map(|i| {
                    let from = random() % 1800 * 4;
                    let at = (random() >> 8) % 1800 * 4 + usize::from(i % 5 == 0);
                    let size = (1 + (random() >> 12) % (1 + round)) * 4;
                    (from, at, size)
                })
                .collect();
            let mut normal = vec![0x8d; 8192];
            let mut hybrid = normal.clone();
            for &(a, b, len) in &copies {
                normal[b..b + len].copy_from_slice(&source[a..a + len]);
            }
            for mut run in super::super::copy_runs_core(copies.len(), true, false, |i| {
                let (_, b, len) = copies[i];
                (1, b as u64, len as u64)
            }) {
                run.sort_unstable_by_key(|&i| copies[i].1);
                let mut last = 0;
                for &i in &run {
                    let (_, b, len) = copies[i];
                    assert!(b >= last);
                    last = b + len;
                }
                let table: Vec<_> = run
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, &i)| {
                        let (a, b, len) = copies[i];
                        region(a as u64, b as u64, len as u64, 8192, 8192, slot)
                    })
                    .collect();
                let end = compact(&mut run, &table);
                for &i in &run[..end] {
                    let (a, b, len) = copies[i];
                    hybrid[b..b + len].copy_from_slice(&source[a..a + len]);
                }
                for &[a, b, len, _] in table.iter().rev() {
                    let (a, b, len) = (a as usize, b as usize, len as usize);
                    hybrid[b..b + len].copy_from_slice(&source[a..a + len]);
                }
            }
            assert_eq!(hybrid, normal);
        }
    }
}

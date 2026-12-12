//! Fresh slots for one repeated 256 × 1 texture description.
//!
//! Placed textures with disjoint memory for their full lifetimes, across
//! submissions. A slot is never reused, including on failure. In particular
//! the heap is not a cache of initialized textures. Keep the original
//! layout, and exclude render targets, depth surfaces, casts and MSAA.
//! The driver's size and alignment must fit a whole 64 KiB slot.
//!
//! A resource keeps its own heap alive. Its destruction can be much later
//! than the release of the title object, so the cap uses the actual heap
//! lifetime. The allocation token counts only placement in progress. Set
//! the slack equal to the cap and do not estimate the number still alive.

use super::Request;
use crate::ownedslab::{ALIGN, Counts, HEAP, Rules, Slabs, ask};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32G32B32A32_FLOAT;

const CAP: u64 = 64 << 20;
static COUNTS: Counts = Counts::new();
static SLOTS: Slabs<ID3D12Heap> =
    Slabs::new(&COUNTS, Rules { least: ALIGN, most: ALIGN, slack: CAP, cap: CAP, rest: 256 });
static OK: AtomicU64 = AtomicU64::new(0);
static MISSED: AtomicU64 = AtomicU64::new(0);
static COST: AtomicU64 = AtomicU64::new(0);

fn matches(request: &Request) -> bool {
    let d = request.plain;
    matches!(d.Dimension, D3D12_RESOURCE_DIMENSION_TEXTURE1D | D3D12_RESOURCE_DIMENSION_TEXTURE2D)
        && d.Width == 256
        && d.Height == 1
        && d.DepthOrArraySize == 1
        && d.MipLevels == 1
        && d.Format == DXGI_FORMAT_R32G32B32A32_FLOAT
        && d.Flags == D3D12_RESOURCE_FLAG_NONE
        && d.Layout == D3D12_TEXTURE_LAYOUT_UNKNOWN
        && d.SampleDesc.Count == 1
        && d.SampleDesc.Quality == 0
        && request.formats.is_empty()
        && request.clear.is_none()
}

fn fits(bytes: u64, alignment: u64) -> bool {
    (1..=ALIGN).contains(&bytes) && alignment.is_power_of_two() && alignment <= ALIGN
}

fn heap(device: &ID3D12Device10, book: &std::sync::Arc<crate::ownedslab::Book>) -> Option<ID3D12Heap> {
    if !crate::cardmem::may_place(HEAP) {
        return None;
    }
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP,
        Properties: super::heap(),
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES,
    };
    crate::made::at("256 x 1 texture heap", HEAP);
    let mut heap = None;
    // SAFETY: a default heap restricted to single-sampled ordinary
    // textures. No uninitialized-heap flag and no previous placements.
    unsafe { device.CreateHeap(&desc, &mut heap) }.ok()?;
    let heap = heap?;
    crate::hostmem::copy_heap(crate::hostmem::Pool::Textures, &heap, book).then_some(heap)
}

fn place(device: &ID3D12Device10, request: &Request) -> Option<ID3D12Resource> {
    // SAFETY: same complete, non-castable description as for a commit.
    let info = unsafe { device.GetResourceAllocationInfo(0, &[request.plain]) };
    if !fits(info.SizeInBytes, info.Alignment) {
        return None;
    }
    let (heap, offset, _allocation) = SLOTS.place_tracked(ALIGN, |book| heap(device, book))?;
    let mut resource: Option<ID3D12Resource> = None;
    // SAFETY: disjoint region, held by heap for creation and then by
    // the resource itself. No aliasing, no optimized clear or cast list.
    let result = unsafe {
        device.CreatePlacedResource2(
            &heap,
            offset,
            &request.description(),
            D3D12_BARRIER_LAYOUT(request.state as i32),
            None,
            None,
            &mut resource,
        )
    };
    if result.is_ok()
        && let Some(t) = resource.as_ref()
        && crate::copyslab::hold(t, &heap)
    {
        return resource;
    }
    drop(resource);
    if SLOTS.failed(&heap, offset == 0) {
        tracing::warn!(error=?result.err(),"256 x 1 texture placement unavailable, using committed resources");
    }
    None
}

pub(in crate::resource) fn try_place(device: &ID3D12Device10, request: &Request) -> Option<ID3D12Resource> {
    if !matches(request) {
        return None;
    }
    let start = std::time::Instant::now();
    let result = place(device, request);
    if result.is_some() {
        OK.fetch_add(1, Relaxed);
    } else {
        MISSED.fetch_add(1, Relaxed);
    }
    COST.fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
    result
}

pub(super) fn report() {
    let (ok, miss) = (OK.swap(0, Relaxed), MISSED.swap(0, Relaxed));
    let cost = COST.swap(0, Relaxed);
    if ok + miss == 0 {
        return;
    }
    let n = COUNTS.asks();
    tracing::info!(
        placed = ok,
        fallback = miss,
        ms = cost as f64 / 1e6,
        heaps_total = n[ask::HEAPS],
        kept_mib = COUNTS.kept() >> 20,
        at_cap_total = n[ask::BOUND],
        no_heap_total = n[ask::UNMADE],
        "256 x 1 textures since last report"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip() -> Request {
        let mut d = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 256,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
            ..Default::default()
        };
        d.SampleDesc.Count = 1;
        Request { plain: d, state: 1, clear: None, formats: vec![] }
    }

    #[test]
    fn requires_exact_shape_and_no_render_or_alias_features() {
        let mut req = strip();
        assert!(matches(&req));
        req.plain.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE1D;
        assert!(matches(&req));
        req.plain.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
        assert!(!matches(&req));
        let mut req = strip();
        req.formats.push(DXGI_FORMAT_R32G32B32A32_FLOAT);
        assert!(!matches(&req));
        req.formats.clear();
        req.clear = Some([0; 5]);
        assert!(!matches(&req));
        for flag in [
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
        ] {
            let mut req = strip();
            req.plain.Flags = flag;
            assert!(!matches(&req));
        }
        for n in 0..6 {
            let mut req = strip();
            match n {
                0 => req.plain.Width = 128,
                1 => req.plain.Height = 2,
                2 => req.plain.MipLevels = 2,
                3 => req.plain.DepthOrArraySize = 2,
                4 => req.plain.SampleDesc.Count = 4,
                _ => req.plain.Format = Default::default(),
            }
            assert!(!matches(&req));
        }
    }

    #[test]
    fn only_places_if_the_driver_allocation_fits_a_whole_slot() {
        assert!(fits(4096, 4096));
        assert!(fits(65536, 65536));
        assert!(!fits(0, 65536));
        assert!(!fits(u64::MAX, 65536));
        assert!(!fits(8192, 0));
        assert!(!fits(8192, 384));
        assert!(!fits(4096, 1 << 22));
        assert!(!fits(65537, 65536));
    }
}

//! A sparse count of the work done by mesh draws. Timings still belong to
//! the whole pipeline. These are the driver's raw invocation and primitive
//! counts. A zero pixel count does not mean a draw is safe to omit.
//!
//! A sample covers exactly one direct dispatch or one ExecuteIndirect,
//! including any count buffer. Begin and end are on the recording list.
//! Its close resolves only paired slots into a separate tail of the existing
//! time read-back. The same fence that covers the timestamps covers the tail.
//! A sample does not ask for a wait, change bindings or touch draw arguments.

use super::{HostList, Marks, Stamps};
use crate::pipeline::host::HostPipeline;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_D3D12_OPTIONS9, D3D12_FEATURE_D3D12_OPTIONS12, D3D12_FEATURE_DATA_D3D12_OPTIONS9,
    D3D12_FEATURE_DATA_D3D12_OPTIONS12, D3D12_QUERY_DATA_PIPELINE_STATISTICS1 as Counts, D3D12_QUERY_HEAP_DESC,
    D3D12_QUERY_HEAP_TYPE, D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS1, D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
    D3D12_QUERY_TYPE_PIPELINE_STATISTICS1 as KIND, ID3D12GraphicsCommandList, ID3D12QueryHeap,
};

const SLOTS: usize = 12;
const ROWS: usize = 1024;
const ONE_IN: u64 = 128;
const _: () = assert!(size_of::<Counts>() == 14 * 8 && align_of::<Counts>() == 8);

static ELIGIBLE: AtomicU64 = AtomicU64::new(0);
static SELECTED: AtomicU64 = AtomicU64::new(0);
static CAPPED: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static SERIAL: AtomicU64 = AtomicU64::new(0);

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    super::times() && *ON.get_or_init(|| std::env::var("LARP_MESH_STATS").as_deref() == Ok("1"))
}

fn supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    let Some(host) = crate::host::host() else { return false };
    *SUPPORTED.get_or_init(|| {
        let mut o9 = D3D12_FEATURE_DATA_D3D12_OPTIONS9::default();
        // SAFETY: matching feature, structure and byte size for both calls.
        let ok = unsafe {
            host.device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS9, (&raw mut o9).cast(), size_of_val(&o9) as u32)
        };
        if ok.is_err() || !o9.MeshShaderPipelineStatsSupported.as_bool() {
            tracing::warn!("mesh samples unavailable on this device, continuing without them");
            return false;
        }
        let mut o12 = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
        // SAFETY: as above. An older system can answer just the first check.
        let culled = unsafe {
            host.device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS12,
                (&raw mut o12).cast(),
                size_of_val(&o12) as u32,
            )
        }
        .ok()
        .map(|_| o12.MSPrimitivesPipelineStatisticIncludesCulledPrimitives.0);
        tracing::info!(
            ?culled,
            "mesh samples enabled, about one in {ONE_IN}, at most {SLOTS} per list. Raw counters only"
        );
        true
    })
}

// Hash a serial number instead of taking every 128th draw. A repeating
// sequence of draws should not always pick the same pipelines.
fn choose(serial: u64) -> bool {
    let z = serial.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)).is_multiple_of(ONE_IN)
}

fn tail(count: u32) -> u64 {
    // Two u64 timestamp ranges, including the optional second read-back.
    u64::from(count) * 16
}

fn room(count: u32, extra: bool) -> u64 {
    tail(count) + if extra { (size_of::<Counts>() * SLOTS) as u64 } else { 0 }
}

pub(super) fn width(count: u32, kind: D3D12_QUERY_HEAP_TYPE) -> u64 {
    room(count, kind == D3D12_QUERY_HEAP_TYPE_TIMESTAMP && enabled())
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Pixel {
    None,
    Ordinary(u64),
    WithMask(u64),
    MaskOnly,
}

impl Pixel {
    fn parse(hash: Option<&str>, variant: bool, synthetic: bool) -> Option<Self> {
        match (hash, variant, synthetic) {
            (None, false, false) => Some(Self::None),
            (Some(_), false, true) => Some(Self::MaskOnly),
            (Some(h), _, false) => {
                let id = u64::from_str_radix(h, 16).ok()?;
                Some(if variant { Self::WithMask(id) } else { Self::Ordinary(id) })
            }
            _ => None,
        }
    }
}

impl std::fmt::Display for Pixel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::None => f.write_str("-"),
            Self::Ordinary(id) => write!(f, "{id:016x}"),
            Self::WithMask(id) => write!(f, "{id:016x}q"),
            Self::MaskOnly => f.write_str("mask"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Key {
    mesh: u64,
    pixel: Pixel,
    direct: bool,
}

impl Key {
    fn new(p: &HostPipeline, direct: bool) -> Option<Self> {
        if !p.mesh || p.compute || p.stages.len() > 2 {
            return None;
        }
        let mesh = p.stages.first()?;
        if mesh.shader.stage != "mesh" {
            return None;
        }
        let mesh = u64::from_str_radix(&mesh.shader.hash, 16).ok()?;
        let ps = p.stages.get(1);
        if ps.is_some_and(|s| s.shader.stage != "pixel") {
            return None;
        }
        let pixel = Pixel::parse(ps.map(|s| s.shader.hash.as_str()), ps.is_some_and(|s| s.quad), p.quad_stage)?;
        Some(Self { mesh, pixel, direct })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Event {
    key: Key,
    groups: Option<u32>,
}

pub(super) struct Samples {
    heap: Option<ID3D12QueryHeap>,
    ended: Vec<Event>,
}

impl Samples {
    fn new() -> Self {
        let mut heap: Option<ID3D12QueryHeap> = None;
        if let Some(host) = crate::host::host() {
            let desc = D3D12_QUERY_HEAP_DESC {
                Type: D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS1,
                Count: SLOTS as u32,
                NodeMask: 0,
            };
            // SAFETY: matching supported heap kind. A failure is remembered
            // on this host list so the next draw will not try again.
            if unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.is_err() {
                heap = None;
            }
        }
        Self { heap, ended: Vec::with_capacity(SLOTS) }
    }

    pub(super) fn reset(&mut self) {
        self.ended.clear();
    }

    pub(super) fn resolve(&self, list: &ID3D12GraphicsCommandList, stamps: &Stamps) {
        let Some(heap) = &self.heap else { return };
        let Some(count) = resolvable(self.ended.len()) else { return };
        // SAFETY: only EndQuery appends a record. Slots start at zero,
        // and the mapped COPY_DEST has these bytes after both time ranges.
        unsafe { list.ResolveQueryData(heap, KIND, 0, count, &stamps.back, tail(stamps.count)) }
    }
}

fn resolvable(n: usize) -> Option<u32> {
    (1..=SLOTS).contains(&n).then_some(n as u32)
}

/// Called with the pipeline that actually passed preparation, after any
/// quad-mask selection. Never look the pipeline up again on this path.
#[inline]
pub(crate) fn pick(p: &HostPipeline, groups: Option<u32>) -> Option<Event> {
    if !enabled() {
        return None;
    }
    ELIGIBLE.fetch_add(1, Ordering::Relaxed);
    if !choose(SERIAL.fetch_add(1, Ordering::Relaxed)) {
        return None;
    }
    SELECTED.fetch_add(1, Ordering::Relaxed);
    let Some(key) = Key::new(p, groups.is_some()) else {
        FAILED.fetch_add(1, Ordering::Relaxed);
        return None;
    };
    Some(Event { key, groups })
}

// The guard lives only across the actual D3D call. A close or a reset can
// never see a half-open slot.
pub(crate) struct Sample<'a> {
    marks: MutexGuard<'a, Marks>,
    list: &'a ID3D12GraphicsCommandList,
    event: Event,
}

impl Drop for Sample<'_> {
    fn drop(&mut self) {
        if let Some(s) = self.marks.mesh.as_deref_mut()
            && let Some(heap) = &s.heap
        {
            let index = s.ended.len() as u32;
            // SAFETY: the guard owns exclusive access from the matching
            // BeginQuery on this list, and only then can it be constructed.
            unsafe { self.list.EndQuery(heap, KIND, index) };
            s.ended.push(self.event);
        }
    }
}

pub(crate) fn begin(list: &HostList, event: Event) -> Option<Sample<'_>> {
    if !supported() {
        FAILED.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let mut marks = list.zones.marks();
    if !marks.on || marks.stamps.is_none() || marks.marks.is_empty() || marks.closed != 0 {
        FAILED.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let s = marks.mesh.get_or_insert_with(|| Box::new(Samples::new()));
    let Some(heap) = &s.heap else {
        FAILED.fetch_add(1, Ordering::Relaxed);
        return None;
    };
    if s.ended.len() >= SLOTS {
        CAPPED.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    // SAFETY: an open direct list, a fresh index in its private,
    // feature-checked query heap. The returned guard ends this query.
    unsafe { list.list.BeginQuery(heap, KIND, s.ended.len() as u32) };
    Some(Sample { marks, list: &list.list, event })
}

#[derive(Default)]
struct Totals {
    calls: u64,
    groups: u64,
    ms: u64,
    primitives: u64,
    pixel: u64,
    zero_ms: u64,
    no_pixels: u64,
    other_stages: u64,
}

impl Totals {
    fn add(&mut self, e: Event, c: &Counts) {
        self.calls += 1;
        self.groups += u64::from(e.groups.unwrap_or_default());
        self.ms = self.ms.saturating_add(c.MSInvocations);
        self.primitives = self.primitives.saturating_add(c.MSPrimitives);
        self.pixel = self.pixel.saturating_add(c.PSInvocations);
        self.zero_ms += u64::from(c.MSInvocations == 0);
        self.no_pixels += u64::from(c.MSInvocations != 0 && c.PSInvocations == 0);
        self.other_stages += u64::from(c.VSInvocations | c.CSInvocations | c.ASInvocations != 0);
    }
}

#[derive(Default)]
struct Window {
    lines: BTreeMap<Key, Totals>,
    other: Totals,
}

impl Window {
    fn add(&mut self, e: Event, c: &Counts) {
        if self.lines.len() >= ROWS && !self.lines.contains_key(&e.key) {
            self.other.add(e, c);
        } else {
            self.lines.entry(e.key).or_default().add(e, c);
        }
    }
}

fn window() -> &'static Mutex<Window> {
    static RESULTS: OnceLock<Mutex<Window>> = OnceLock::new();
    RESULTS.get_or_init(Default::default)
}

impl Samples {
    pub(super) fn landed(&self, stamps: &Stamps) {
        let Some(n) = resolvable(self.ended.len()) else { return };
        // SAFETY: this flight is over, the mapped copy lives with the
        // timestamps, and resolve wrote n complete, aligned records here.
        let at = unsafe { stamps.at.byte_add(tail(stamps.count) as usize).cast::<Counts>() };
        let mut w = window().lock().unwrap_or_else(|e| e.into_inner());
        for (i, event) in self.ended.iter().copied().take(n as usize).enumerate() {
            // SAFETY: the byte range and index were checked above.
            let counts = unsafe { at.add(i).read() };
            w.add(event, &counts);
        }
    }
}

// Recording and landing run on separate clocks. The first counters cover
// selections made by CPU threads. Only the rows below are completed queries.
pub(super) fn report() {
    if !enabled() {
        return;
    }
    let win = std::mem::take(&mut *window().lock().unwrap_or_else(|e| e.into_inner()));
    let take = |c: &AtomicU64| c.swap(0, Ordering::Relaxed);
    let landed = win.other.calls + win.lines.values().map(|v| v.calls).sum::<u64>();
    tracing::info!(
        "mesh sampling: requested {} of {} recorded, {} capped, {} unavailable, {landed} landed, {} outside table",
        take(&SELECTED),
        take(&ELIGIBLE),
        take(&CAPPED),
        take(&FAILED),
        win.other.calls,
    );
    // Fixed fields, one line per 16 pipelines. No user-provided names.
    let mut out = String::new();
    for (i, (k, v)) in win.lines.iter().enumerate() {
        use std::fmt::Write;
        let pixel = k.pixel;
        let kind = if k.direct { 'D' } else { 'I' };
        let _ = write!(
            out,
            " {:016x}+{pixel},{kind},{},{},{},{},{},{},{},{}",
            k.mesh, v.calls, v.groups, v.ms, v.primitives, v.pixel, v.zero_ms, v.no_pixels, v.other_stages
        );
        if (i + 1) % 16 == 0 || i + 1 == win.lines.len() {
            tracing::info!("mesh samples:{out}");
            out.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(mesh: u64, groups: Option<u32>) -> Event {
        Event { key: Key { mesh, pixel: Pixel::None, direct: groups.is_some() }, groups }
    }

    #[test]
    fn the_tail_follows_both_timestamp_copies() {
        for timestamps in [0, 1, 257, 4097, u32::MAX] {
            let base = tail(timestamps);
            assert_eq!(room(timestamps, false), u64::from(timestamps) * 16);
            assert_eq!(base, room(timestamps, false));
            for index in 0..SLOTS {
                let start = base + (size_of::<Counts>() * index) as u64;
                assert!(start.is_multiple_of(8));
                assert!(start + 112 <= room(timestamps, true));
            }
            assert_eq!(room(timestamps, true) - base, (SLOTS * 112) as u64);
        }
    }

    #[test]
    fn only_ended_slots_are_resolved_and_reset_discards_them() {
        let mut s = Samples { heap: None, ended: vec![] };
        assert_eq!(resolvable(s.ended.len()), None);
        for i in 0..SLOTS {
            s.ended.push(event(i as u64, None));
            assert_eq!(resolvable(s.ended.len()), Some(i as u32 + 1));
        }
        assert_eq!(resolvable(SLOTS + 1), None);
        assert_eq!(resolvable(usize::MAX), None);
        s.reset();
        assert_eq!(resolvable(s.ended.len()), None);
    }

    #[test]
    fn a_periodic_draw_stream_does_not_alias_the_sampler() {
        let mut hist = [0; ONE_IN as usize];
        for i in 0..(1 << 21) {
            if choose(i) {
                hist[(i % ONE_IN) as usize] += 1;
            }
        }
        assert!(hist.iter().all(|&count| (60..200).contains(&count)));
        let sum: u32 = hist.iter().sum();
        assert!((15500..17300).contains(&sum));
    }

    #[test]
    fn masked_programs_are_distinct_even_with_the_same_hash() {
        let value = "0888abc19876feed";
        let h = Some(value);
        let plain = Pixel::parse(h, false, false).unwrap();
        let masked = Pixel::parse(h, true, false).unwrap();
        assert_ne!(plain, masked);
        assert_eq!(plain.to_string(), value);
        assert_eq!(masked.to_string(), "0888abc19876feedq");
        let only = Pixel::parse(Some("1234-quad-mask"), false, true).unwrap();
        assert_eq!(only.to_string(), "mask");
        assert_eq!(Pixel::parse(None, false, false).unwrap().to_string(), "-");
        assert_eq!(Pixel::parse(None, false, true), None);
        assert_eq!(Pixel::parse(Some("bad-name"), true, false), None);
    }

    #[test]
    fn mesh_only_and_no_mesh_do_not_overlap() {
        let mut w = Window::default();
        let e = event(9, None);
        let direct = event(9, Some(23));
        let c = Counts { MSInvocations: 2, MSPrimitives: 256, ..Default::default() };
        let full = Counts { PSInvocations: 109, ..c };
        w.add(e, &Counts::default());
        w.add(e, &c);
        w.add(e, &full);
        w.add(direct, &full);
        w.add(direct, &Counts { VSInvocations: 2, ..Default::default() });
        assert_eq!(w.lines.len(), 2);
        let t = &w.lines[&e.key];
        assert_eq!((t.calls, t.groups, t.ms, t.primitives, t.pixel), (3, 0, 4, 512, 109));
        assert_eq!((t.zero_ms, t.no_pixels, t.other_stages), (1, 1, 0));
        let t = &w.lines[&direct.key];
        assert_eq!((t.calls, t.groups, t.ms, t.other_stages), (2, 46, 2, 1));
    }

    #[test]
    fn retain_known_rows_after_the_bound_and_reset_the_whole_window() {
        let mut w = Window::default();
        let c = Counts { MSInvocations: 1, ..Default::default() };
        for i in 0..ROWS + 8 {
            w.add(event(i as u64, None), &c);
        }
        let first = event(0, None);
        w.add(first, &c);
        assert_eq!(w.lines.len(), ROWS);
        assert_eq!(w.lines[&first.key].calls, 2);
        assert_eq!((w.other.calls, w.other.ms), (8, 8));
        let old = std::mem::take(&mut w);
        assert!(w.lines.is_empty());
        assert_eq!((w.other.calls, old.other.calls), (0, 8));
    }
}

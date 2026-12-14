//! The hitch line (`LARP_HITCH_MS=<ms>`, off unless set): what the layer's
//! counters did in a frame that took `<ms>` or longer, beside what they do in
//! an ordinary frame.
//!
//! Ported from our earlier fork's hitch recorder, which split one drive's
//! slow frames into pipelines made in the drive, page-fault storms,
//! texture creation and buffer creation, so each class could be taken on by
//! itself. The frame line and the times between presents say that a frame
//! was long; this says what else happened in it.
//!
//! At every present ([`frame`]) a handful of monotonic counters is read
//! ([`snapshot`]), each frame's changes are kept in a ring of [`RING`]
//! frames, and a frame at or over the threshold is logged at WARN (target
//! `larp_gpu::hitch`) with its changes beside the ring's median of each and
//! the ring's median frame. Timed counters are sums over all threads (four
//! threads waiting 100 ms each show 400 ms). A frame that is long for a
//! reason outside these counters (the title's own work, a load, the driver)
//! shows small changes everywhere, which is an answer too.
//!
//! Cost with the switch set: a dozen relaxed loads, one
//! `K32GetProcessMemoryInfo` and one `GlobalMemoryStatusEx` (together
//! about 10 µs) and a short lock per present, plus two clock reads for each
//! wait our threads note ([`crate::stall::doing`]). Without it: a relaxed
//! add at the counted events (pipeline waits, textures and host lists made)
//! and nothing per frame.
//!
//! With the switch set, two more things ride on it (each its own line, so
//! the hitch line and the 5 s present line read as before):
//! - every host buffer creation is timed by place and kind
//!   ([`crate::made::times`]): a long frame's slowest places follow its
//!   hitch line ("hitch buffers: ..."), and every frame's counts go to the
//!   session's totals, long frames and the others apart ("buffer times
//!   ..."). Two clock reads and a short lock per creation, a pass over the
//!   places in use per present.
//! - every time between presents goes to a fixed histogram
//!   ([`presents`]): "present intervals ..." every 60 s of presents and at
//!   exit, with the last 60 s, the session after a 30 s warmup and the
//!   warmup.

pub(crate) mod activity;
pub(crate) mod batch;
mod presents;
mod streaming;

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// A counter of ours, added to where its event happens.
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum K {
    /// Draws and dispatches that found their pipeline not made, and the
    /// microseconds they waited for it (`pipeline::make::ready`).
    PipelineWaits,
    PipelineWaitUs,
    /// Host textures made, and the microseconds the runtime took.
    Textures,
    TextureUs,
    /// Host lists made (with their allocators), and the microseconds.
    HostLists,
    HostListUs,
    /// Buffers made (card, upload, shared, read-back, mapped) and their bytes
    /// (`crate::made::at`).
    Buffers,
    BufferBytes,
    /// Heaps, allocators and other host objects (`crate::made::at`).
    OtherObjects,
    /// Preparing submissions on the submitting thread (µs).
    PrepareUs,
    /// Our threads' noted waits (`crate::stall::Doing`), in microseconds.
    WaitCardUs,
    WaitLineUs,
    WaitWideUs,
    WaitPipelineUs,
    MakePipelineUs,
    WaitGuardsUs,
    WaitJournalUs,
    WaitReadingUs,
    WaitChangeUs,
    GuardHandlerUs,
    /// The write-combined heap's commits and decommits (`crate::wcdemand`):
    /// bytes of the page ranges that succeeded (a page two allocations share
    /// is in each one's range), nanoseconds in `VirtualAlloc` and
    /// `VirtualFree`, and nanoseconds waiting for its live allocations' lock
    /// to allocate and to free. Added only with the line on.
    WcCommitBytes,
    WcCommitNs,
    WcDecommitBytes,
    WcDecommitNs,
    WcAllocLockNs,
    WcFreeLockNs,
    /// New objects with a 64 KiB allocation, from planning through staging
    /// their bytes, including the buffer creation timed separately in made.
    First64,
    First64Ns,
    /// Portion of that interval after the copy was published, still
    /// holding the upload queue, reading and appending the initial data.
    First64UploadNs,
    /// Whole calls, including any lookups and first uses counted above.
    TitleCreations,
    TitleCreateNs,
    BufferSrvs,
    BufferSrvNs,
    /// Streamed textures and two other sources of "other host objects".
    /// Early preparation can include placement, on a separate thread.
    /// Count the placement bytes only when placement succeeds.
    PlacedCalls,
    PlacedNs,
    PlacedBytes,
    EarlyCalls,
    EarlyNs,
    LoadedCalls,
    LoadedNs,
    LoadedBytes,
    CommandAllocators,
    /// Counts and sizes of requests crossing the title, storage and
    /// texture layers. The measured intervals can overlap.
    MipScratch,
    MipScratchNs,
    MipScratchBytes,
    MipDetile,
    MipDetileNs,
    MipInput,
    MipUpload,
    Storage,
    StorageNs,
    StorageIn,
    StorageScratch,
    StorageOther,
    MapPages,
    MapPagesNs,
    PageMap,
    PageClear,
    ViewChange,
    ViewBytes,
    RtCommittedBytes,
    RtCommittedNs,
    RtScratchBytes,
    RtStructuresBytes,
    RtCommitted,
}

const OURS: usize = K::RtCommitted as usize + 1;
static COUNT: [AtomicU64; OURS] = [const { AtomicU64::new(0) }; OURS];

/// What each column is called in the line: ours ([`K`]), then the ones read
/// from elsewhere ([`snapshot`]).
const NAMES: [&str; COLUMNS] = [
    "draws that found their pipeline not made",
    "µs until it was made or they went on",
    "textures made",
    "µs making them",
    "host lists made",
    "µs making them",
    "buffers made",
    "buffer bytes",
    "other host objects made",
    "µs preparing submissions",
    "µs waiting for the card",
    "µs waiting for the line of submissions",
    "µs waiting for refresh jobs",
    "µs waiting for another thread's pipeline",
    "µs making a pipeline on the waiting thread",
    "µs waiting for the guards' lock",
    "µs waiting for the journal's lock",
    "µs reading while a mapping changed",
    "µs changing a mapping while reads ran",
    "µs in guard faults",
    "write-combined bytes committed",
    "ns in VirtualAlloc committing them",
    "write-combined bytes decommitted",
    "ns in VirtualFree decommitting them",
    "ns waiting for the write-combined heap's lock to allocate",
    "ns waiting for it to free",
    "new objects in 64 KiB buffers",
    "ns making and staging them",
    "ns of that reading and queuing bytes",
    "title buffer creates",
    "ns in those creates",
    "buffer SRVs made or tried",
    "ns in those attempts",
    "streamed texture placement calls",
    "ns in streamed texture placement",
    "streamed texture bytes placed",
    "texture preparations on the streaming thread",
    "ns in those preparations",
    "loaded texture handouts",
    "ns in those handouts",
    "bytes in those handouts",
    "command allocator requests",
    "mip scratch allocations",
    "ns allocating mip scratch",
    "zeroed mip scratch bytes",
    "mip detile attempts",
    "ns detiling mips",
    "mip detile source bytes",
    "mip footprint bytes requested",
    "storage jobs",
    "ns executing storage jobs",
    "storage source bytes requested",
    "storage destination bytes in mip scratch",
    "other storage destination bytes requested",
    "physical page change requests",
    "ns in physical page change requests",
    "64 KiB pages requested mapped",
    "64 KiB pages requested cleared",
    "views mapped or unmapped",
    "bytes in those views",
    "committed RT buffer bytes",
    "ns making committed RT buffers",
    "committed RT scratch bytes",
    "committed RT structure bytes",
    "committed RT requests",
    // (Read from elsewhere.)
    "pipelines made or loaded",
    "pipelines made on title threads",
    "draws dropped while their pipeline was made",
    "page faults",
    "private bytes",
    "working set bytes",
];
const COLUMNS: usize = OURS + 6;

/// `n` more of counter `k`.
#[inline]
pub(crate) fn add(k: K, n: u64) {
    COUNT[k as usize].fetch_add(n, Relaxed);
}

/// A whole call, regardless of early returns. These intervals may
/// contain each other. Keep nanoseconds for frequent short calls.
pub(crate) struct Span {
    count: K,
    ns: K,
    start: Instant,
}

impl Span {
    pub(crate) fn begin(count: K, ns: K) -> Option<Self> {
        Self::started(count, ns, on().then(Instant::now))
    }

    pub(crate) fn started(count: K, ns: K, start: Option<Instant>) -> Option<Self> {
        start.map(|start| Self { count, ns, start })
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let ns = self.start.elapsed().as_nanos() as u64;
        add(self.count, 1);
        add(self.ns, ns);
    }
}

/// Record the request sizes near the end of the timed call. A long
/// allocation can straddle a present. Charging bytes at entry and time
/// at exit would put them in different frames. These are requests, not
/// counts of pages actually faulted or bytes successfully transferred.
pub(crate) fn volume<const N: usize>(count: K, ns: K, sizes: [(K, u64); N]) -> Option<impl Drop> {
    struct Volume<const N: usize> {
        _timer: Span,
        sizes: [(K, u64); N],
    }
    impl<const N: usize> Drop for Volume<N> {
        fn drop(&mut self) {
            for (k, n) in self.sizes {
                add(k, n);
            }
        }
    }
    Span::begin(count, ns).map(|timer| Volume { _timer: timer, sizes })
}

/// Adds one to `count` and the microseconds until it is dropped to `us`.
pub(crate) struct Timed {
    count: K,
    us: K,
    since: Instant,
}

impl Timed {
    pub(crate) fn new(count: K, us: K) -> Self {
        Timed { count, us, since: Instant::now() }
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        add(self.count, 1);
        add(self.us, self.since.elapsed().as_micros() as u64);
    }
}

/// The threshold in milliseconds (`LARP_HITCH_MS`; `None`: off).
fn threshold() -> Option<f32> {
    static AT: OnceLock<Option<f32>> = OnceLock::new();
    *AT.get_or_init(|| {
        let ms = std::env::var("LARP_HITCH_MS").ok()?.trim().parse::<f32>().ok().filter(|&ms| ms > 0.0)?;
        let ms = ms.max(20.0);
        tracing::info!(
            ms,
            "hitch line: a frame at or over this is logged with what the layer did in it (LARP_HITCH_MS)"
        );
        Some(ms)
    })
}

/// Whether the hitch line is on (the waits are timed only then).
#[inline]
pub(crate) fn on() -> bool {
    threshold().is_some()
}

/// The counter a noted wait of kind `what` is timed into (`None`: not
/// timed).
pub(crate) fn wait_counter(what: crate::stall::Doing) -> Option<K> {
    use crate::stall::Doing as D;
    Some(match what {
        D::Nothing | D::Idle => return None,
        D::GuardsLock => K::WaitGuardsUs,
        D::JournalLock => K::WaitJournalUs,
        D::ReadingWait => K::WaitReadingUs,
        D::ChangeWait => K::WaitChangeUs,
        D::Handler => K::GuardHandlerUs,
        D::CardWait => K::WaitCardUs,
        D::LineWait => K::WaitLineUs,
        D::WideWait => K::WaitWideUs,
        D::PipelineWait => K::WaitPipelineUs,
        D::PipelineMake => K::MakePipelineUs,
    })
}

/// Frames kept: ten seconds at 60 frames a second, twenty at 30.
const RING: usize = 600;
/// Frames before the ring is a baseline.
const LEAST: usize = 30;

#[derive(Clone, Copy)]
struct Frame {
    ms: f32,
    values: [u64; COLUMNS],
    /// Buffer creations timed in it, and their µs summed over threads
    /// ([`crate::made::times`]).
    buffers: [u64; 2],
}

struct State {
    last: [u64; COLUMNS],
    ring: VecDeque<Frame>,
    /// Frames logged, and frames at or over the threshold.
    said: u64,
    over: u64,
    /// Buffer creation times, the frame's and the session's.
    buffers: crate::made::times::Session,
    /// Every time between presents.
    presents: presents::Presents,
    streaming: streaming::Windows,
    accounted: Option<[u64; 9]>,
}

/// Instantaneous host-side accounting, not a driver residency query.
/// Free space is already in the totals, and includes streamed free space.
fn accounted_bytes(a: &crate::hostmem::Account) -> [u64; 9] {
    use crate::hostmem::{Place, Pool};
    let card = |p: Pool| a.pools[p as usize][Place::Card as usize];
    [
        a.total(Place::Card),
        a.total(Place::Pc),
        card(Pool::RayTracing),
        card(Pool::Geometry),
        card(Pool::Copies),
        card(Pool::Textures),
        card(Pool::Streamed),
        a.free[Place::Card as usize],
        a.streamed_free,
    ]
}

fn net_bytes(current: [u64; 9], previous: [u64; 9]) -> [i64; 9] {
    std::array::from_fn(|i| current[i] as i64 - previous[i] as i64)
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The process's page faults, working set and private bytes
/// (`K32GetProcessMemoryInfo`).
fn memory() -> (u64, u64, u64) {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    (u64::from(c.PageFaultCount), c.WorkingSetSize as u64, c.PagefileUsage as u64)
}

/// The PC's free physical memory in bytes (`GlobalMemoryStatusEx`).
fn free_physical() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a sized structure of our own.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return 0;
    }
    m.ullAvailPhys
}

/// The counters now. The last two (private bytes, working set) are levels;
/// their change from the frame before is what a frame shows.
fn snapshot() -> [u64; COLUMNS] {
    let (faults, working, private) = memory();
    let [made, here, skipped] = crate::pipeline::hitch_counts();
    let mut all = [0; COLUMNS];
    for (a, c) in all.iter_mut().zip(&COUNT) {
        *a = c.load(Relaxed);
    }
    all[OURS..].copy_from_slice(&[made, here, skipped, faults, private, working]);
    all
}

/// The middle reading (the upper of the two middle ones of an even count).
fn median(values: &mut [u64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    values[values.len() / 2]
}

/// A frame was presented `us` after the one before.
pub(crate) fn frame(us: u32, end: Instant) {
    let Some(at) = threshold() else { return };
    let ms = us as f32 / 1000.0;
    let now = snapshot();
    let bytes = crate::cardzones::times().then(|| accounted_bytes(&crate::hostmem::now()));
    crate::made::times::mark_presenter();
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(|| {
        crate::stall::on_exit(exit_lines);
        State {
            last: now,
            ring: VecDeque::with_capacity(RING + 1),
            said: 0,
            over: 0,
            buffers: crate::made::times::Session::new(),
            presents: presents::Presents::new(),
            streaming: streaming::Windows::default(),
            accounted: bytes,
        }
    });
    // (Private bytes and the working set may fall: a fall is a change of 0.)
    let values: [u64; COLUMNS] = std::array::from_fn(|i| now[i].saturating_sub(state.last[i]));
    state.last = now;
    let previous = std::mem::replace(&mut state.accounted, bytes);
    if crate::cardzones::times() {
        state.streaming.add(us, &values);
    }
    let buffers = state.buffers.take(&crate::made::times::TABLE);
    let frames = state.ring.len();
    batch::end(ms >= at && frames >= LEAST);
    if ms >= at && frames >= LEAST {
        state.over += 1;
        crate::cardzones::episodes::note(state.over, us, end);
        let mut times: Vec<u64> = state.ring.iter().map(|f| f.ms as u64).collect();
        let middle = median(&mut times);
        // Only the columns this frame or the ring moved: the rest are 0 in both.
        let mut rows = Vec::new();
        for (i, name) in NAMES.iter().enumerate() {
            let mut column: Vec<u64> = state.ring.iter().map(|f| f.values[i]).collect();
            let usual = median(&mut column);
            if values[i] != 0 || usual != 0 {
                rows.push(format!("{name} {} ({usual})", values[i]));
            }
        }
        let (working, private) = (now[COLUMNS - 1], now[COLUMNS - 2]);
        state.said += 1;
        tracing::warn!(
            target: "larp_gpu::hitch",
            nth = state.over,
            being_made = crate::pipeline::being_made(),
            "hitch: a frame of {ms:.1} ms against {frames} frames of {middle} ms (median); this frame (the ring's median): \
             {}; timed counters are sums over all threads; private {} MB, in memory {} MB, the PC has {} MB free",
            if rows.is_empty() { "nothing moved".to_owned() } else { rows.join(", ") },
            private >> 20,
            working >> 20,
            free_physical() >> 20,
        );
        if let (Some(current), Some(previous)) = (bytes, previous) {
            let [card, pc, rt, geometry, copies, textures, streamed, free, stream_free] = net_bytes(current, previous);
            tracing::info!(
                target: "larp_gpu::hitch",
                nth = state.over,
                "host byte changes, card {card}, PC {pc}, RT {rt}, geometry {geometry}, copies {copies}, \
                 textures {textures}, streamed {streamed}, free {free}, including streamed free {stream_free}"
            );
        }
        let usual: [u64; 2] = std::array::from_fn(|k| {
            let mut column: Vec<u64> = state.ring.iter().map(|f| f.buffers[k]).collect();
            median(&mut column)
        });
        tracing::warn!(
            target: "larp_gpu::hitch",
            nth = state.over,
            "{}",
            state.buffers.frame_line(&crate::made::times::TABLE, usual)
        );
        activity::report(end, us);
    }
    state.buffers.close(ms >= at);
    if state.presents.add(us) {
        say_session(state, at, "every 60 s of presents");
        state.presents.roll();
    }
    state.ring.push_back(Frame { ms, values, buffers });
    if state.ring.len() > RING {
        state.ring.pop_front();
    }
}

/// Take exactly the frames since the previous card report, including
/// those that would never appear as individual hitches.
pub(crate) fn streaming_window() {
    if !on() {
        return;
    }
    let window = {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(state) = guard.as_mut() else { return };
        std::mem::take(&mut state.streaming)
    };
    window.report();
}

/// The session's lines so far: present intervals and buffer times.
fn say_session(state: &State, at: f32, scope: &str) {
    tracing::info!(target: "larp_gpu::hitch", "{}", state.presents.line(scope));
    for line in state.buffers.summary(&crate::made::times::TABLE, at, scope) {
        tracing::info!(target: "larp_gpu::hitch", "{line}");
    }
}

/// At exit: the session's lines once more (skipped if a present holds the
/// state).
fn exit_lines() {
    let Some(at) = threshold() else { return };
    let guard = match STATE.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return,
    };
    if let Some(state) = guard.as_ref() {
        say_session(state, at, "at exit");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_median_is_the_middle_reading() {
        assert_eq!(median(&mut []), 0);
        assert_eq!(median(&mut [7]), 7);
        assert_eq!(median(&mut [9, 3, 5]), 5);
        assert_eq!(median(&mut [9, 3, 5, 7]), 7);
    }

    #[test]
    fn decreases_in_allocated_bytes_are_visible() {
        let previous = [120, 100, 12, 10, 5, 20, 40, 30, 18];
        let current = [100, 120, 10, 10, 4, 22, 41, 10, 0];
        assert_eq!(net_bytes(current, previous), [-20, 20, -2, 0, -1, 2, 1, -20, -18]);
    }

    #[test]
    fn every_column_has_a_name() {
        assert_eq!(NAMES.len(), COLUMNS);
        assert_eq!(OURS, 65);
        assert_eq!(NAMES[K::RtCommittedBytes as usize], "committed RT buffer bytes");
        assert_eq!(NAMES[K::RtCommittedNs as usize], "ns making committed RT buffers");
        assert_eq!(NAMES[K::RtScratchBytes as usize], "committed RT scratch bytes");
        assert_eq!(NAMES[K::RtStructuresBytes as usize], "committed RT structure bytes");
        assert_eq!(NAMES[K::MapPagesNs as usize], "ns in physical page change requests");
        assert_eq!(NAMES[K::MipScratchBytes as usize], "zeroed mip scratch bytes");
        assert_eq!(NAMES[K::StorageScratch as usize], "storage destination bytes in mip scratch");
        assert_eq!(NAMES[K::PlacedNs as usize], "ns in streamed texture placement");
        assert_eq!(NAMES[K::EarlyCalls as usize], "texture preparations on the streaming thread");
        assert_eq!(NAMES[K::LoadedBytes as usize], "bytes in those handouts");
    }

    #[test]
    fn the_write_combined_columns_are_ours_and_named() {
        let wc =
            [K::WcCommitBytes, K::WcCommitNs, K::WcDecommitBytes, K::WcDecommitNs, K::WcAllocLockNs, K::WcFreeLockNs];
        for (n, k) in wc.into_iter().enumerate() {
            assert_eq!(k as usize, K::GuardHandlerUs as usize + 1 + n);
            assert!(k as usize >= 20 && (k as usize) < OURS);
        }
        assert!(NAMES[K::WcCommitBytes as usize].contains("committed"));
        assert!(NAMES[K::WcDecommitNs as usize].contains("VirtualFree"));
        assert_eq!(NAMES[OURS], "pipelines made or loaded");
    }

    #[test]
    fn every_timed_wait_has_its_own_counter() {
        use crate::stall::Doing as D;
        let kinds = [
            D::GuardsLock,
            D::JournalLock,
            D::ReadingWait,
            D::ChangeWait,
            D::Handler,
            D::CardWait,
            D::LineWait,
            D::WideWait,
            D::PipelineWait,
            D::PipelineMake,
        ];
        let mut seen: Vec<usize> = kinds.iter().map(|&k| wait_counter(k).unwrap() as usize).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), kinds.len());
        assert!(wait_counter(D::Idle).is_none() && wait_counter(D::Nothing).is_none());
    }
}

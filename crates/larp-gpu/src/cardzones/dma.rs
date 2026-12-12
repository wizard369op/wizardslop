//! Optional native COPY timestamps. The regular CARD_TIMES reporter can
//! say a submission was put behind the copy fence. This adds the end
//! time of the last copy list before that fence. It never polls in a loop,
//! waits for work, changes queues or introduces another signal.
//!
//! All lists and signals on this queue are sent under the submission
//! lock. A list therefore belongs to the next signal. Its two slots cannot
//! be reused until a report has seen that signal complete and consumed
//! the pair. Drop measurements on pressure, never a command.
//!
//! Native D3D12 only. A timestamp is not a completion fence. Its resolve
//! and the actual queue signal still follow the work we time. Calibration
//! is an estimate, especially if a queue clock stops when idle.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, OnceLock};
use windows::Win32::Graphics::Direct3D12::*;

const SLOTS: usize = 8192;
static ASKED: LazyLock<bool> = LazyLock::new(|| std::env::var("LARP_DMA_TIMES").is_ok_and(|s| s == "1"));
static METER: OnceLock<Option<Meter>> = OnceLock::new();
static BEHIND: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn behind(queue: usize, value: u64) {
    if super::times() && *ASKED {
        BEHIND[queue].store(value, Relaxed);
    }
}

pub(super) fn signal(queue: usize) -> u64 {
    if *ASKED { BEHIND[queue].swap(0, Relaxed) } else { 0 }
}

struct Batch {
    slot: u32,
    signal: u64,
    writes: u64,
    bytes: u64,
}

struct Log {
    stamps: super::Stamps,
    next: u32,
    pending: VecDeque<Batch>,
    recent: VecDeque<(u64, u64)>,
    dropped: u64,
}

// SAFETY: stamps owns both objects and the mapping. Only the holder
// of the log's mutex reads completed slots, and only after the device
// fence reaches their signal. D3D12 resources are free-threaded.
unsafe impl Send for Log {}

struct Meter {
    log: Mutex<Log>,
    copy: ID3D12CommandQueue,
    fence: ID3D12Fence,
    targets: [ID3D12CommandQueue; 2],
    frequency: u64,
}

impl Meter {
    fn new(copy: &ID3D12CommandQueue, fence: &ID3D12Fence, targets: &[ID3D12CommandQueue; 2]) -> Option<Self> {
        if crate::host::on_wine() {
            return None;
        }
        let mut support = D3D12_FEATURE_DATA_D3D12_OPTIONS3::default();
        let host = crate::host::host()?;
        let mut frequency = 0;
        // SAFETY: the query structure and output are initialized, with
        // the correct size. No timestamp is recorded until support is known.
        unsafe {
            host.device
                .CheckFeatureSupport(
                    D3D12_FEATURE_D3D12_OPTIONS3,
                    (&raw mut support).cast(),
                    size_of_val(&support) as u32,
                )
                .ok()?;
            if !support.CopyQueueTimestampQueriesSupported.as_bool()
                || copy.GetDesc().Type != D3D12_COMMAND_LIST_TYPE_COPY
                || windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut frequency) == 0
                || frequency <= 0
            {
                return None;
            }
        }
        Clock::read(copy)?;
        let stamps = super::typed_stamps((SLOTS * 2) as u32, D3D12_QUERY_HEAP_TYPE_COPY_QUEUE_TIMESTAMP)?;
        let log = Log {
            stamps,
            next: 0,
            pending: VecDeque::with_capacity(SLOTS),
            recent: VecDeque::with_capacity(SLOTS),
            dropped: 0,
        };
        Some(Self {
            log: Mutex::new(log),
            copy: copy.clone(),
            fence: fence.clone(),
            targets: targets.clone(),
            frequency: frequency as u64,
        })
    }
}

pub(crate) struct Marker {
    meter: &'static Meter,
    slot: u32,
    signal: u64,
}

pub(crate) fn begin(
    copy: &ID3D12CommandQueue,
    fence: &ID3D12Fence,
    targets: &[ID3D12CommandQueue; 2],
    last: &AtomicU64,
    list: &ID3D12GraphicsCommandList,
) -> Option<Marker> {
    if !super::times() || !*ASKED {
        return None;
    }
    let meter = METER
        .get_or_init(|| {
            let m = Meter::new(copy, fence, targets);
            if m.is_none() {
                tracing::info!("DMA timing needs a native COPY queue with timestamp support. Skipping it.");
            }
            m
        })
        .as_ref()?;
    let mut log = meter.log.lock().unwrap_or_else(|e| e.into_inner());
    let signal = last.load(Relaxed).checked_add(1)?;
    if log.pending.len() == SLOTS {
        log.dropped += 1;
        return None;
    }
    let slot = log.next;
    log.next = (slot + 1) % SLOTS as u32;
    // SAFETY: an open COPY list, its own timestamp heap, a free pair.
    // Recording and submitting lists is serialized by the submitter.
    unsafe { list.EndQuery(&log.stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * slot) };
    Some(Marker { meter, slot, signal })
}

impl Marker {
    pub(crate) fn end(self, list: &ID3D12GraphicsCommandList, counts: &[u64]) {
        let mut log = self.meter.log.lock().unwrap_or_else(|e| e.into_inner());
        let index = 2 * self.slot;
        let marks = &log.stamps;
        // SAFETY: both timestamps have been issued on this same list
        // before resolving its pair into two in-bounds u64 slots.
        unsafe {
            list.EndQuery(&marks.heap, D3D12_QUERY_TYPE_TIMESTAMP, index + 1);
            list.ResolveQueryData(&marks.heap, D3D12_QUERY_TYPE_TIMESTAMP, index, 2, &marks.back, u64::from(index) * 8);
        }
        log.pending.push_back(Batch {
            slot: self.slot,
            signal: self.signal,
            writes: counts.iter().step_by(2).sum(),
            bytes: counts.iter().skip(1).step_by(2).sum(),
        });
    }
}

#[derive(Clone, Copy)]
struct Clock {
    tick: u64,
    qpc: u64,
    hz: u64,
}

impl Clock {
    fn read(q: &ID3D12CommandQueue) -> Option<Self> {
        let (mut tick, mut qpc) = (0, 0);
        // SAFETY: both outputs live through this calibration.
        let hz = unsafe {
            q.GetClockCalibration(&mut tick, &mut qpc).ok()?;
            q.GetTimestampFrequency().ok()?
        };
        (hz > 0).then_some(Self { tick, qpc, hz })
    }

    /// Project a timestamp using signed *differences*, including the
    /// time between the two calibrations. No shared epoch is assumed.
    fn project(self, t: u64, dest: Self, frequency: u64) -> Option<u64> {
        if dest.hz == 0 {
            return None;
        }
        let scale = |a: u64, b: u64, hz: u64| {
            (i128::from(a) - i128::from(b)).checked_mul(i128::from(dest.hz))?.checked_div(i128::from(hz))
        };
        let offset = scale(t, self.tick, self.hz)?;
        let span = scale(self.qpc, dest.qpc, frequency)?;
        i128::from(dest.tick).checked_add(offset)?.checked_add(span)?.try_into().ok()
    }
}

pub(super) struct Snapshot {
    copy: Clock,
    targets: [Option<Clock>; 2],
    frequency: u64,
    ready: Vec<(u64, u64)>,
}

impl Snapshot {
    pub(super) fn last(&self, queue: usize, value: u64) -> Option<u64> {
        if value == 0 {
            return None;
        }
        let i = self.ready.binary_search_by_key(&value, |p| p.0).ok()?;
        self.copy.project(self.ready[i].1, self.targets[queue]?, self.frequency)
    }
}

impl Log {
    // The submission lock serializes recording, so all batches of
    // a signal are consecutive. Replace earlier endpoints. A late
    // report retains recent endpoints for waits landed in the next.
    fn save(recent: &mut VecDeque<(u64, u64)>, signal: u64, end: u64) {
        if let Some((last, t)) = recent.back_mut()
            && *last == signal
        {
            *t = end;
            return;
        }
        if recent.len() == SLOTS {
            recent.pop_front();
        }
        recent.push_back((signal, end));
    }
}

#[derive(Default)]
struct Traffic {
    lists: u64,
    bytes: u64,
    writes: u64,
    ticks: u64,
    longest: u64,
}

impl Traffic {
    fn add(&mut self, b: &Batch, ticks: u64) {
        self.lists += 1;
        self.bytes += b.bytes;
        self.writes += b.writes;
        self.ticks += ticks;
        self.longest = self.longest.max(ticks);
    }
}

pub(super) fn snapshot(frames: f64) -> Option<Snapshot> {
    let m = METER.get()?.as_ref()?;
    let copy = Clock::read(&m.copy)?;
    let targets = m.targets.each_ref().map(Clock::read);
    // SAFETY: query our upload queue's fence. A removed device returns
    // UINT64_MAX, which gives no permission to read pending ranges.
    let done = unsafe { m.fence.GetCompletedValue() };
    if done == u64::MAX {
        return None;
    }
    let mut log = m.log.lock().unwrap_or_else(|e| e.into_inner());
    let mut totals = Traffic::default();
    let mut dense = Traffic::default();
    let mut dropped = std::mem::take(&mut log.dropped);
    while log.pending.front().is_some_and(|b| b.signal <= done) {
        let b = log.pending.pop_front()?;
        let i = b.slot as usize * 2;
        // SAFETY: a slot has two mapped u64s. Its timestamp resolve
        // finished before the signal observed above. No new recording
        // can claim either slot while this lock is held.
        let (a, z) = unsafe { (log.stamps.at.add(i).read_volatile(), log.stamps.at.add(i + 1).read_volatile()) };
        if z < a || a == 0 {
            dropped += 1;
            continue;
        }
        Log::save(&mut log.recent, b.signal, z);
        totals.add(&b, z - a);
        if b.writes >= 256 {
            dense.add(&b, z - a);
        }
    }
    if dropped > 0 {
        log.recent.clear();
    }
    let ready = log.recent.iter().copied().collect();
    drop(log);
    let per = |n: u64| n as f64 / frames;
    let ms = |n: u64| n as f64 * 1000.0 / copy.hz as f64;
    tracing::info!(
        "DMA lists (LARP_DMA_TIMES) over {frames:.0} frames: {:.2} lists, {:.1} writes, {:.3} MB, {:.4} ms per frame, longest {:.4} ms. Of these, lists of 256+ writes: {:.2} lists, {:.1} writes, {:.3} MB, {:.4} ms per frame. {dropped} omitted",
        per(totals.lists),
        per(totals.writes),
        per(totals.bytes) * 1e-6,
        ms(totals.ticks) / frames,
        ms(totals.longest),
        per(dense.lists),
        per(dense.writes),
        per(dense.bytes) * 1e-6,
        ms(dense.ticks) / frames
    );
    Some(Snapshot { copy, targets, frequency: m.frequency, ready })
}

/// Part of the calibrated gap *after* the batch was sent, partitioned
/// by the last COPY timestamp before its signal. A prerequisite still
/// outstanding need not be the only one. Timestamp resolution, fence
/// signaling and queue scheduling all follow the end marker.
#[derive(Default)]
pub(super) struct Dependency {
    pub hits: u64,
    pub lost: u64,
    pub late: u64,
    pub busy: u64,
    pub left: u64,
}

impl Dependency {
    pub(super) fn add(&mut self, begin: u64, end: u64, ready: Option<u64>) {
        let Some(t) = ready else {
            self.lost += 1;
            return;
        };
        self.hits += 1;
        self.late += u64::from(t > end);
        let boundary = t.clamp(begin, end);
        self.busy += boundary - begin;
        self.left += end - boundary;
    }
}

impl Dependency {
    pub(super) fn report(&self, queue: usize, frames: f64, hz: u64) {
        if self.hits + self.lost == 0 {
            return;
        }
        let per = |t: u64| t as f64 * 1e3 / hz as f64 / frames;
        tracing::info!(
            "DMA dependency (LARP_DMA_TIMES) on {} over {frames:.0} frames: {} tagged gaps matched, {} unavailable, {} with the endpoint later than the next GPU mark. After send, {:.4} ms per frame up to the last COPY end mark, {:.4} ms from there to the next list",
            if queue == crate::queues::GRAPHICS { "graphics" } else { "compute" },
            self.hits,
            self.lost,
            self.late,
            per(self.busy),
            per(self.left)
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_by_signal_not_by_flight_or_input_order() {
        let mut ready = VecDeque::new();
        for (n, last) in [(12, 51), (12, 81), (14, 112), (15, 117), (15, 171)] {
            Log::save(&mut ready, n, last);
        }
        let clock = Clock { tick: 2, qpc: 20, hz: 1000 };
        let s = Snapshot { copy: clock, targets: [Some(clock), None], frequency: 10, ready: ready.into() };
        assert_eq!(s.last(0, 0), None);
        assert_eq!(s.last(0, 12), Some(81));
        assert_eq!(s.last(0, 13), None);
        assert_eq!(s.last(0, 14), Some(112));
        assert_eq!(s.last(0, 15), Some(171));
        assert_eq!(s.last(1, 15), None);
        assert_eq!(s.last(0, 16), None);
    }

    #[test]
    fn history_is_bounded_and_keeps_the_last_sample_of_each_signal() {
        let mut ready = VecDeque::new();
        for n in 0..(SLOTS as u64 + 12) {
            Log::save(&mut ready, n, n * 4);
            Log::save(&mut ready, n, n * 4 + 1);
        }
        assert_eq!(ready.len(), SLOTS);
        assert_eq!(ready.front(), Some(&(12, 49)));
    }

    #[test]
    fn clocks_of_different_rates_and_origins() {
        let copy = Clock { tick: 50100, qpc: 100, hz: 20_000 };
        let graphics = Clock { tick: 1000, qpc: 130, hz: 1000 };
        assert_eq!(copy.project(50100, graphics, 1000), Some(970));
        assert_eq!(copy.project(50000, graphics, 1000), Some(965));
        assert_eq!(graphics.project(965, copy, 1000), Some(50000));
        assert_eq!(copy.project(0, graphics, 1000), None);
        assert_eq!(copy.project(50000, graphics, 0), None);
        assert_eq!(Clock { hz: 0, ..copy }.project(50000, graphics, 1000), None);
        assert!(graphics.project(u64::MAX, copy, 1000).is_none());
    }

    #[test]
    fn tagged_time_does_not_create_extra_gap_ticks() {
        for ready in [0, 10, 11, 15, 19, 20, 37, u64::MAX] {
            let mut entry = Dependency::default();
            entry.add(10, 20, None);
            entry.add(10, 20, Some(ready));
            assert_eq!(entry.hits, 1);
            assert_eq!(entry.lost, 1);
            assert_eq!(entry.busy + entry.left, 10);
            assert_eq!(entry.busy, ready.saturating_sub(10).min(10));
            assert_eq!(entry.late, u64::from(ready > 20));
        }
    }
}

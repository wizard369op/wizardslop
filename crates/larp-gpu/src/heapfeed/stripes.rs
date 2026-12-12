//! Concurrent cache write-backs to the fed heap. A small range entirely
//! within an address granule has exactly one owner. Overlapping small
//! writes therefore use the same lock. Adjacent granules may be reordered
//! only because their destination bytes are disjoint.
//!
//! A crossing write, a partial exclusion or any other event takes the
//! original feed lock, then the relevant lanes in index order, appends
//! their pending ranges and takes its bytes before letting the lanes go.
//! By default every lane is included. Submissions and changes to card-owned
//! spans always take all lanes. A lane holder never takes the feed lock
//! (even to fall back) and never calls the host to allocate an arena.
//!
//! Only the central queue participates in the diagnostics heap model.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Instant;

use super::{Event, Queued, Source, fast, timing};
use crate::staging::{Piece, Staging, Traffic};

const LANES: usize = 8;

fn setting(s: &str) -> Option<usize> {
    match s.trim().to_ascii_lowercase().as_str() {
        "" | "off" => Some(0),
        "1k" => Some(10),
        "4k" => Some(12),
        "16k" => Some(14),
        "64k" => Some(16),
        _ => None,
    }
}

static SHIFT: LazyLock<usize> = LazyLock::new(|| {
    let shift = setting(&crate::tuning::value("LARP_FEED_STRIPES").unwrap_or_default()).unwrap_or_else(|| {
        tracing::warn!("LARP_FEED_STRIPES takes 1k, 4k, 16k or 64k. Keeping the shared feed.");
        0
    });
    #[cfg(feature = "diagnostics")]
    if super::check_on() {
        return 0;
    }
    shift
});

#[repr(align(64))]
struct Lane {
    staging: Staging,
    queued: Vec<Queued>,
    excluded: Vec<(usize, usize)>,
    bytes: u64,
    refused: [u64; 2],
    held_us: u64,
    waits: [Waits; GROUPS.len()],
}

impl Lane {
    const fn new() -> Self {
        Self {
            staging: Staging::new(Traffic::Writes, "upload memory for small write-backs", super::uploads_made),
            queued: Vec::new(),
            excluded: Vec::new(),
            bytes: 0,
            refused: [0; 2],
            held_us: 0,
            waits: [Waits { calls: 0, ns: 0, long: 0 }; GROUPS.len()],
        }
    }
}

static ROWS: [Mutex<Lane>; LANES] = [const { Mutex::new(Lane::new()) }; LANES];
static COUNTS: [AtomicU64; LANES] = [const { AtomicU64::new(0) }; LANES];

pub(super) struct Locked([Option<MutexGuard<'static, Lane>>; LANES]);

const FULL: usize = (1 << LANES) - 1;

// A sleeping waiter often costs more than a 92-byte update. Bound the
// retry period and let the ordinary mutex put the caller to sleep when a
// long update, a drain or a descheduled owner has the lane.
fn attempts(raw: &str) -> usize {
    match raw.trim() {
        "16" => 16,
        "64" => 64,
        "256" => 256,
        _ => 0,
    }
}

static PAUSES: LazyLock<usize> = LazyLock::new(|| attempts(&std::env::var("LARP_FEED_SPIN").unwrap_or_default()));

fn wait_for<T>(mutex: &Mutex<T>, tries: usize) -> MutexGuard<'_, T> {
    for _ in 0..tries {
        if let Ok(guard) = mutex.try_lock() {
            return guard;
        }
        std::hint::spin_loop();
    }
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn lock(i: usize) -> MutexGuard<'static, Lane> {
    ROWS[i].lock().unwrap_or_else(|e| e.into_inner())
}

fn selected(mask: usize) -> Option<Locked> {
    (*SHIFT != 0).then(|| Locked(std::array::from_fn(|i| (mask & (1 << i) != 0).then(|| lock(i)))))
}

/// Called holding the feed lock. All lane writes observe either the old
/// exclusions or the new ones. Pending ranges have already taken bytes.
pub(super) fn exclude(ranges: &[(usize, usize)]) {
    if let Some(mut rows) = selected(FULL) {
        for row in rows.0.iter_mut().flatten() {
            row.excluded.clear();
            row.excluded.extend_from_slice(ranges);
        }
    }
}

/// A submission takes every pending range. The guards stay in place
/// until all arena uses are charged to this submission.
pub(super) fn join(queued: &mut Vec<Queued>) -> Option<Locked> {
    drain(queued, FULL)
}

/// Every lane that can have touched [from,to) must publish its updates
/// before the central write. A different lane can only have disjoint
/// bytes. While the central lock is held no other central operation,
/// submission or change of the exclusions can get past us.
pub(super) fn join_write(queued: &mut Vec<Queued>, from: usize, to: usize) -> Option<Locked> {
    if *SHIFT == 0 {
        return None;
    }
    let mask = if crate::asked!("LARP_FEED_LOCAL") { touched(from, to, *SHIFT) } else { FULL };
    drain(queued, mask)
}

fn touched(from: usize, to: usize, shift: usize) -> usize {
    if to <= from {
        return 0;
    }
    let a = from >> shift;
    let b = (to - 1) >> shift;
    if b - a >= LANES - 1 {
        return FULL;
    }
    (a..=b).fold(0, |mask, page| mask | (1 << lane_for(page)))
}

fn drain(queued: &mut Vec<Queued>, mask: usize) -> Option<Locked> {
    let mut rows = selected(mask)?;
    collect(&mut rows, |_, row| queued.append(&mut row.queued));
    Some(rows)
}

fn collect(rows: &mut Locked, mut take: impl FnMut(usize, &mut Lane)) {
    let mut counts = [0; 5];
    for (i, lane) in rows.0.iter_mut().enumerate() {
        let Some(lane) = lane else { continue };
        let n = lane.queued.len() as u64;
        if n > 0 {
            if crate::cardzones::times() {
                COUNTS[i].fetch_add(n, Ordering::Relaxed);
            }
            counts[0] += n;
            counts[1] += std::mem::take(&mut lane.bytes);
        }
        take(i, lane);
        counts[2] += std::mem::take(&mut lane.refused[0]);
        counts[3] += std::mem::take(&mut lane.refused[1]);
        counts[4] += std::mem::take(&mut lane.held_us);
    }
    let base = 2 * Event::WriteBack as usize;
    for (at, n) in [base, base + 1, super::REFUSED, super::REFUSED + 1, super::HELD_US].into_iter().zip(counts) {
        if n > 0 {
            super::count(at, n);
        }
    }
}

/// Empty vectors retained by the central owner. During submission the
/// lanes exchange pending vectors with these. Only the central thread
/// appends their contents, after producers are allowed to run again.
pub(super) struct Handoff<T>([Vec<T>; LANES]);

impl<T> Handoff<T> {
    pub(super) const fn new() -> Self {
        Self([const { Vec::new() }; LANES])
    }

    fn exchange(&mut self, i: usize, pending: &mut Vec<T>) {
        debug_assert!(self.0[i].is_empty());
        if !pending.is_empty() {
            std::mem::swap(&mut self.0[i], pending);
        }
    }

    fn append(&mut self, queued: &mut Vec<T>) {
        queued.reserve(self.0.iter().map(Vec::len).sum());
        for row in &mut self.0 {
            queued.append(row);
        }
    }
}

impl Handoff<Queued> {
    /// Called under the feed lock. At the instant all lanes are locked
    /// every cut piece is either in the central queue or in its owner's
    /// lane. A central write can have drained a lane without submitting
    /// it, so charge even the lanes whose own queue is now empty.
    pub(super) fn take(&mut self, queued: &mut Vec<Queued>, shared: &mut Staging, number: u64) -> bool {
        if *SHIFT == 0 || !crate::asked!("LARP_FEED_HANDOFF") {
            return false;
        }
        let Some(mut rows) = selected(FULL) else { return false };
        let mut pieces = shared.taken_all(number);
        collect(&mut rows, |i, row| {
            pieces += row.staging.taken_all(number);
            self.exchange(i, &mut row.queued);
        });
        // New writers must be able to publish the next batch as soon
        // as the first lane is released. Never reset this after unlock.
        super::QUEUED.store(false, Ordering::Release);
        drop(rows);
        self.append(queued);
        debug_assert_eq!(pieces, queued.iter().filter(|q| !matches!(q.source, Source::Alone)).count());
        true
    }
}

pub(super) fn taken(rows: &mut Option<Locked>, lane: u8, arena: usize, number: u64) {
    let row = &mut rows.as_mut().expect("striped copy with no locked lanes").0[lane as usize];
    row.as_mut().expect("submission locks every stripe").staging.taken(Some(arena), number);
}

fn index(from: usize, to: usize, shift: usize) -> Option<usize> {
    if shift == 0 || from >= to || from >> shift != (to - 1) >> shift {
        return None;
    }
    Some(lane_for(from >> shift))
}

fn lane_for(page: usize) -> usize {
    // Mix in the page block so distant equal-stride writes spread too.
    (page ^ (page >> 3) ^ (page >> 6) ^ (page >> 9)) & (LANES - 1)
}

/// False means the central path must take the range. Nothing has been
/// kept in that case. If the range needs an arena the exclusions are
/// checked again after allocation, exactly as in the central path.
pub(super) fn write(start: usize, from: usize, to: usize, profile: bool) -> bool {
    let Some(i) = index(from, to, *SHIFT) else { return false };
    let len = (to - from) as u64;
    let mut made = None;
    loop {
        let wait = profile.then(Instant::now);
        let mut row = wait_for(&ROWS[i], *PAUSES);
        let held = Instant::now();
        if let Some(wait) = wait {
            row.note((from - start) as u64, len, held.duration_since(wait).as_nanos() as u64);
        }
        if !fast::whole(from, to, &row.excluded) {
            if row.excluded.iter().any(|&(a, b)| a <= from && to <= b) {
                row.refused[0] += 1;
                row.refused[1] += len;
                account(row, wait, held);
                return true;
            }
            account(row, wait, held);
            return false;
        }
        match row.staging.cut_from(len, &mut made) {
            Ok(Piece { buffer, offset, data, arena }) => {
                let arena = arena.expect("one address granule fits in a stripe arena");
                super::take(from, data, to - from);
                let first = row.queued.is_empty();
                row.queued.push(Queued {
                    buffer,
                    offset,
                    source: Source::Stripe { lane: i as u8, arena },
                    at: (from - start) as u64,
                    len,
                });
                row.bytes += len;
                if first {
                    super::QUEUED.store(true, Ordering::Release);
                }
                account(row, wait, held);
                return true;
            }
            Err(want) => {
                account(row, wait, held);
                made = want.make();
                if made.is_none() {
                    // The shared arena may already have room.
                    return false;
                }
            }
        }
    }
}

fn account(mut row: MutexGuard<'static, Lane>, wait: Option<Instant>, held: Instant) {
    let end = Instant::now();
    row.held_us += end.duration_since(held).as_micros() as u64;
    drop(row);
    if let Some(start) = wait {
        timing::note(Event::WriteBack, start, held, end);
    }
}

// Last pending write on the same lane at acquisition, for diagnosing
// contention. The previous writer need not have held the lock throughout
// the wait. Keep byte contents and addresses out of the report.
#[derive(Clone, Copy, Default)]
struct Waits {
    calls: u64,
    ns: u64,
    long: u64,
}

const GROUPS: [&str; 6] = ["after join", "overlap", "same KiB", "same page", "same 16 KiB", "other"];

fn group(prev: Option<(u64, u64)>, at: u64, len: u64) -> usize {
    let Some((prior, size)) = prev else { return 0 };
    if prior < at + len && at < prior + size {
        return 1;
    }
    for (n, s) in [10, 12, 14].into_iter().enumerate() {
        if prior >> s == at >> s {
            return n + 2;
        }
    }
    5
}

impl Lane {
    fn note(&mut self, at: u64, len: u64, ns: u64) {
        let prev = self.queued.last().map(|q| (q.at, q.len));
        let slot = &mut self.waits[group(prev, at, len)];
        slot.calls += 1;
        slot.ns += ns;
        slot.long += u64::from(ns >= 10_000);
    }
}

fn distribution(frames: f64) {
    let mut totals = [Waits::default(); GROUPS.len()];
    for k in 0..LANES {
        let waits = std::mem::take(&mut lock(k).waits);
        for (total, one) in totals.iter_mut().zip(waits) {
            total.calls += one.calls;
            total.ns += one.ns;
            total.long += one.long;
        }
    }
    let by = GROUPS
        .into_iter()
        .zip(totals)
        .map(|(label, w)| {
            format!(
                "{label} {:.1}/{:.3}/{:.1}",
                w.calls as f64 / frames,
                w.ns as f64 / frames / 1e6,
                w.long as f64 / frames
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    tracing::info!(
        "feed neighbors (LARP_CARD_TIMES) per frame by previous range, calls/ms waiting/waits of 10 us or more: {by}"
    );
}

pub(super) fn report(frames: f64) {
    if *SHIFT == 0 {
        return;
    }
    let by = COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    let total = by.iter().sum::<u64>();
    let max = by.into_iter().max().unwrap_or_default();
    if total > 0 {
        distribution(frames);
        tracing::info!(
            "feed stripes (LARP_FEED_STRIPES) per frame: {:.1} writes, busiest lane {:.1} of {LANES}, {} KiB granules",
            total as f64 / frames,
            max as f64 / frames,
            1usize << (*SHIFT - 10)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_wait_is_bounded_and_releases_the_same_protected_value() {
        let counter = Mutex::new(0);
        for (raw, n) in [("16", 16), ("64", 64), (" 256 ", 256), ("1", 0), ("4096", 0), ("-1", 0), ("", 0)] {
            assert_eq!(attempts(raw), n);
            std::thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(|| {
                        for _ in 0..300 {
                            *wait_for(&counter, n) += 1;
                        }
                    });
                }
            });
        }
        assert_eq!(*counter.lock().unwrap(), 8400);
    }

    #[test]
    fn wait_groups_are_exclusive() {
        assert_eq!(group(None, 1, 7), 0);
        for (prior, want) in [(50, 1), (100, 2), (1024, 3), (4096, 4), (16384, 5)] {
            assert_eq!(group(Some((prior, 20)), 8, 92), want);
        }
    }

    #[test]
    fn disabled_and_boundary() {
        assert_eq!(setting(""), Some(0));
        assert_eq!(setting("off"), Some(0));
        assert_eq!(setting("1"), None);
        assert_eq!(index(2, 3, 0), None);
        assert_eq!(index(4, 4, 12), None);
        for text in ["1k", "4k", "16K", "64k"] {
            let shift = setting(text).unwrap();
            let page = 1usize << shift;
            assert!(page as u64 <= Traffic::Writes.max_piece());
            assert_eq!(index(0, page, shift), index(page - 1, page, shift));
            assert_eq!(index(page - 1, page + 1, shift), None);
            assert_ne!(index(0, page, shift), index(page, page + 1, shift));
        }
    }

    #[test]
    fn any_two_overlapping_short_writes_share_their_lock() {
        for shift in [10, 12, 14, 16] {
            let page = 1usize << shift;
            for p in 1..300 {
                let a = p * page - 80;
                for b in [a, a + 4, a + 40, a + 79, a + 80] {
                    for x in [b, b + 1, b + 56] {
                        if let (Some(first), Some(second)) = (index(a, a + 80, shift), index(b, x + 1, shift)) {
                            if b < a + 80 {
                                assert_eq!(first, second);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn drain_mask_covers_every_overlapping_lane() {
        assert_eq!(touched(7, 7, 12), 0);
        assert_eq!(touched(0, usize::MAX, 12), FULL);
        for shift in [10, 12, 14, 16] {
            let size = 1usize << shift;
            for p in [0, 1, 6, 7, 8, 63, 64, 511, 4096, usize::MAX / size - 16] {
                let start = p * size + size / 2;
                assert_eq!(touched(start, start + 1, shift), 1 << index(start, start + 1, shift).unwrap());
                for n in 0..=9 {
                    for last in [p * size + (n + 1) * size, p * size + (n + 1) * size + 1] {
                        let mask = touched(start, last, shift);
                        for block in p..=(last - 1) >> shift {
                            let x = (block * size).max(start);
                            let y = ((block + 1) * size).min(last);
                            let i = index(x, y, shift).unwrap();
                            assert_ne!(mask & (1 << i), 0);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn handoff_preserves_lanes_and_does_not_take_new_arrivals() {
        let mut hand = Handoff::new();
        let mut rows: [Vec<u32>; LANES] = Default::default();
        let mut central = vec![0];
        for (i, row) in rows.iter_mut().enumerate() {
            if i % 2 == 0 {
                row.push(1 + i as u32);
            }
            hand.exchange(i, row);
            assert!(row.is_empty());
            row.push(11 + i as u32);
        }
        hand.append(&mut central);
        assert_eq!(central, [0, 1, 3, 5, 7]);
        central.clear();
        central.append(&mut rows[2]);
        central.push(20);
        for (i, row) in rows.iter_mut().enumerate() {
            hand.exchange(i, row);
            assert!(row.is_empty());
        }
        hand.append(&mut central);
        assert_eq!(central, [13, 20, 11, 12, 14, 15, 16, 17, 18]);
        assert!(rows[0].capacity() > 0);
        hand.append(&mut central);
        assert_eq!(central.len(), 9);
    }

    #[test]
    fn the_last_writer_matches_serial_order_at_each_submission() {
        compare_serial(false);
        compare_serial(true);
    }

    fn compare_serial(local: bool) {
        // Small address granules make collisions and crossing writes common.
        let mut seed = 0xabc9872711u64;
        let mut rand = |max| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize % max
        };
        let mut expected = vec![0u32; 8192];
        let mut got = expected.clone();
        type Write = (usize, usize, u32);
        let mut rows: [Vec<Write>; LANES] = Default::default();
        let mut central = Vec::new();
        let join = |rows: &mut [Vec<Write>; LANES], queued: &mut Vec<Write>, mask: usize| {
            for (i, row) in rows.iter_mut().enumerate() {
                if mask & (1 << i) != 0 {
                    queued.append(row);
                }
            }
        };
        for id in 1..=50000 {
            let a = rand(8128);
            let b = a + 1 + rand(64);
            expected[a..b].fill(id);
            let record = (a, b, id);
            if let Some(i) = index(a, b, 7).filter(|_| rand(32) > 0) {
                rows[i].push(record);
            } else {
                join(&mut rows, &mut central, if local { touched(a, b, 7) } else { FULL });
                central.push(record);
            }
            if rand(110) == 0 || id == 50000 {
                join(&mut rows, &mut central, FULL);
                for (start, end, value) in central.drain(..) {
                    got[start..end].fill(value);
                }
                assert_eq!(got, expected);
            }
        }
    }
}

//! Millisecond activity during one long present interval. Only when both
//! LARP_CARD_TIMES (draw/submit clocks) and LARP_HITCH_MS are set. These
//! are point events on any thread, not durations or GPU execution times.
//! Keep the clock tag and bits in one word so a worker delayed across a
//! wrap cannot put last cycle's activity into a new frame.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Event {
    Draw,
    Execute,
    Buffer,
    Upload,
    Commit,
    Decommit,
}

const NAMES: [&str; 6] = [
    "draw/dispatch",
    "ExecuteCommandLists",
    "64 KiB buffers ready",
    "whole uploads staged",
    "WC commits",
    "WC decommits",
];

const MS: u64 = 1_000_000;
const HISTORY: usize = 2048;
static RING: Ring<HISTORY> = Ring::new();

struct Ring<const N: usize>([AtomicU64; N]);

impl<const N: usize> Ring<N> {
    const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; N])
    }

    fn mark(&self, ms: u64, event: Event) {
        let cell = &self.0[ms as usize % N];
        let bit = 1 << event as u8;
        let tag = (ms + 1) << 8;
        let mut old = cell.load(Relaxed);
        loop {
            let next = match (old & !255).cmp(&tag) {
                std::cmp::Ordering::Greater => return,
                std::cmp::Ordering::Equal if old & bit != 0 => return,
                std::cmp::Ordering::Equal => old | bit,
                std::cmp::Ordering::Less => tag | bit,
            };
            match cell.compare_exchange_weak(old, next, Relaxed, Relaxed) {
                Ok(_) => return,
                Err(actual) => old = actual,
            }
        }
    }

    /// Include only full milliseconds inside [start, end). Leave room
    /// for the partial current bin. All offsets are from the first bin.
    fn line(&self, start: u64, end: u64) -> String {
        use std::fmt::Write;
        let last = end / MS;
        let first = start.div_ceil(MS).max(last.saturating_sub(N as u64 - 1));
        if first >= last {
            return "hitch activity: no complete milliseconds".to_owned();
        }
        let mut stats = [(0, None, 0); NAMES.len()];
        let mut current = [0; NAMES.len()];
        let mut in_gap = current;
        let (mut silent, mut longest, mut until) = (0, 0, 0);
        for (offset, ms) in (first..last).enumerate() {
            let word = self.0[ms as usize % N].load(Relaxed);
            let bits = if word >> 8 == ms + 1 { word as u8 } else { 0 };
            if bits & ((1 << Event::Draw as u8) | (1 << Event::Execute as u8)) == 0 {
                silent += 1;
                for (k, n) in current.iter_mut().enumerate() {
                    *n += usize::from(bits & (1 << k) != 0);
                }
                if silent > longest {
                    (longest, until) = (silent, offset + 1);
                    in_gap = current;
                }
            } else {
                silent = 0;
                current.fill(0);
            }
            for (k, (count, begin, end)) in stats.iter_mut().enumerate() {
                if bits & (1 << k) != 0 {
                    *count += 1;
                    begin.get_or_insert(offset);
                    *end = offset;
                }
            }
        }
        let mut line = format!(
            "hitch activity: {} full ms starting {:.2} ms into the interval, longest stretch without draw/dispatch or \
             ExecuteCommandLists {} ms [{}..{}), active bins (first to last, ms from window start)",
            last - first,
            (first * MS - start) as f64 / MS as f64,
            longest,
            until - longest,
            until
        );
        for ((name, (count, begin, end)), inside) in NAMES.into_iter().zip(stats).zip(in_gap) {
            let _ = write!(line, ", {name} {count}");
            if let Some(begin) = begin {
                let _ = write!(line, " ({begin} to {end})");
                if inside != 0 {
                    let _ = write!(line, " of which {inside} in the gap");
                }
            }
        }
        line
    }
}

/// Only called from the existing card timing path. Reuse its timestamp.
#[inline]
pub(crate) fn command(event: Event, ns: u64) {
    if super::on() {
        RING.mark(ns / MS, event);
    }
}

/// The clock is read lazily where the caller has no existing timestamp.
#[inline]
pub(crate) fn mark(event: Event, at: impl FnOnce() -> Instant) {
    if crate::cardzones::times() && super::on() {
        RING.mark(crate::framewaits::clock(at()) / MS, event);
    }
}

pub(super) fn report(end: Instant, us: u32) {
    if crate::cardzones::times() {
        let end = crate::framewaits::clock(end);
        let line = RING.line(end.saturating_sub(u64::from(us) * 1000), end);
        tracing::info!(target: "larp_gpu::hitch", "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_active_bins_and_keeps_memory_events_in_a_gap() {
        let ring = Ring::<32>::new();
        ring.mark(1, Event::Draw);
        ring.mark(1, Event::Draw);
        ring.mark(1, Event::Buffer);
        ring.mark(3, Event::Commit);
        ring.mark(5, Event::Execute);
        let line = ring.line(0, 8 * MS);
        assert!(line.contains("3 ms [2..5)"));
        assert!(line.contains("draw/dispatch 1 (1 to 1)"));
        assert!(line.contains("64 KiB buffers ready 1 (1 to 1)"));
        assert!(line.contains("WC commits 1 (3 to 3) of which 1 in the gap"));
    }

    #[test]
    fn delayed_mark_cannot_change_a_newer_tag_and_edges_are_excluded() {
        let ring = Ring::<8>::new();
        ring.mark(8, Event::Upload);
        ring.mark(0, Event::Draw);
        ring.mark(9, Event::Draw);
        ring.mark(7, Event::Commit);
        let line = ring.line(7 * MS + 1, 10 * MS - 1);
        assert!(line.contains("1 full ms"));
        assert!(line.contains("1 ms [0..1)"));
        assert!(line.contains("whole uploads staged 1 (0 to 0)"));
        assert!(line.contains("WC commits 0"));
        assert!(line.contains("draw/dispatch 0"));
    }

    #[test]
    fn long_intervals_keep_a_bounded_tail_and_do_not_replay_stale_bins() {
        let ring = Ring::<8>::new();
        ring.mark(7, Event::Draw);
        let line = ring.line(0, 16 * MS);
        assert!(line.contains("7 full ms starting 9.00 ms"));
        assert!(line.contains("7 ms [0..7)"));
        assert!(line.contains("draw/dispatch 0"));
    }
}

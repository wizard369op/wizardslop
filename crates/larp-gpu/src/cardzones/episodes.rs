//! Put individual long intervals between presents onto the graphics
//! queue's clock. These are the commands executing during the pause.
//! Pipelining means the game may have recorded them for another frame.
//! Only uses timestamps already taken with card times on.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Instant;

use super::{Before, Group, Mark, Span, WAIT_COPY, Work, dma};

const LIMIT: usize = 64;
static PENDING: Mutex<VecDeque<Window>> = Mutex::new(VecDeque::new());

/// Adjacent marks with the same kind share one endpoint. Keep these
/// together across a whole report so a list needs no new allocation.
/// No strings or references into a list survive its retirement here.
pub(super) struct Part {
    pub(super) end: u64,
    pub(super) kind: Group,
}

pub(super) fn record(parts: &mut Vec<Part>, marks: &[Mark], t: &[u64]) -> std::ops::Range<usize> {
    let first = parts.len();
    let mut start = t[0];
    for (mark, &end) in marks.iter().zip(&t[1..]) {
        if end <= start {
            continue;
        }
        let kind = Group::of(&mark.name);
        if parts.len() > first
            && let Some(last) = parts.last_mut()
            && last.kind == kind
        {
            last.end = end;
        } else {
            parts.push(Part { end, kind });
        }
        start = end;
    }
    first..parts.len()
}

#[derive(Default)]
struct Window {
    before: Before,
    work: Work,
    nth: u64,
    hz: u64,
    query_us: u64,
    from: u64,
    to: u64,
    lists: u64,
    longest: u64,
    inside: u64,
    unsent: u64,
    sent: u64,
    unknown: u64,
    // Part of sent with a copy fence ahead of the list, and the part
    // of that with a measured transfer still in progress.
    copy: u64,
    pending: u64,
    unmatched: u64,
}

/// One extra calibration only at a hitch. Use the query midpoint and
/// report the bracket, so an unusually slow query is visible.
pub(crate) fn note(nth: u64, us: u32, end: Instant) {
    if !super::times() {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let before = Instant::now();
    let Some((stamp, hz)) = host.queue_clock(0) else { return };
    let query = before.elapsed();
    let age = (before + query / 2).saturating_duration_since(end);
    let Some(to) = super::request_clock(age, (stamp, hz)) else { return };
    let Some(from) = super::request_clock(std::time::Duration::from_micros(us.into()), (to, hz)) else { return };
    let mut windows = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if windows.len() >= LIMIT {
        return;
    }
    windows.push_back(Window { nth, hz, query_us: query.as_micros() as u64, from, to, ..Window::default() });
}

impl Window {
    fn clip(&self, lo: u64, hi: u64) -> u64 {
        hi.min(self.to).saturating_sub(lo.max(self.from))
    }

    fn credit(&mut self, reach: u64, s: &Span, parts: &[Part]) {
        let mut start = reach.max(s.start).max(self.from);
        let stop = s.end.min(self.to);
        if start >= stop {
            return;
        }
        for part in &parts[s.parts.clone()] {
            let end = part.end.min(stop);
            if end > start {
                self.work.credit(part.kind, end - start);
                start = end;
            }
            if start == stop {
                return;
            }
        }
        // A read-back measured beyond the last named mark also counts
        // as execution of the list. Never charge it to the final draw.
        self.work.credit(Group::Other, stop - start);
    }

    fn add(&mut self, reach: u64, previous: u64, s: &Span, copy_end: impl FnOnce(u64) -> Option<u64>) {
        // Start at the furthest tick accounted for, including when two
        // lists have overlapping timestamps. Never invent a gap before
        // the very first list.
        let body = self.clip(reach.max(s.start), s.end);
        self.lists += body;
        self.longest = self.longest.max(body);
        if reach == 0 || s.start <= reach {
            return;
        }
        let between = self.clip(reach, s.start);
        if s.sent.submission != 0 && previous == s.sent.submission {
            self.inside += between;
        } else if s.sent.clock == 0 {
            self.unknown += between;
        } else {
            let cut = s.sent.clock.clamp(reach, s.start);
            let unsent = self.clip(reach, cut);
            self.unsent += unsent;
            if unsent != 0 {
                self.before.add(reach.max(self.from), cut.min(self.to), s.sent.origin);
            }
            let ready = self.clip(cut, s.start);
            self.sent += ready;
            if ready != 0 && s.sent.behind & WAIT_COPY != 0 {
                self.copy += ready;
                if let Some(end) = copy_end(s.sent.copy_signal) {
                    self.pending += self.clip(cut, end.min(s.start));
                } else {
                    self.unmatched += ready;
                }
            }
        }
    }

    fn missing(&self) -> u64 {
        (self.to - self.from).saturating_sub(self.lists + self.inside + self.unsent + self.sent + self.unknown)
    }

    fn report(&self) {
        let ms = |t: u64| t as f64 * 1e3 / self.hz as f64;
        let us = |t| (ms(t) * 1e3).round() as u64;
        debug_assert_eq!(self.lists, self.work.total());
        debug_assert_eq!(
            self.unsent,
            self.before.before_request() + self.before.call_to_send + self.before.no_request()
        );
        tracing::info!(
            target: "larp_gpu::hitch",
            nth = self.nth,
            query_us = self.query_us,
            to_close_us = us(self.before.to_close),
            closed_to_call_us = us(self.before.closed_to_call),
            missing_close_us = us(self.before.missing_close),
            call_to_send_us = us(self.before.call_to_send),
            no_request_us = us(self.before.no_request()),
            draws_us = us(self.work.draws),
            compute_us = us(self.work.dispatches),
            upscale_us = us(self.work.upscale),
            structures_us = us(self.work.structures),
            uploads_us = us(self.work.uploads),
            start_us = us(self.work.start),
            other_us = us(self.work.other),
            "graphics queue during hitch (ms): {:.3} in lists (longest part {:.3}), {:.3} between lists of a batch, \
             {:.3} before send, {:.3} after send, {:.3} unknown gap, {:.3} uncovered. Of after send, {:.3} behind \
             copy fence ({:.3} with copy work pending, {:.3} without an endpoint)",
            ms(self.lists), ms(self.longest), ms(self.inside), ms(self.unsent), ms(self.sent), ms(self.unknown),
            ms(self.missing()), ms(self.copy), ms(self.pending), ms(self.unmatched),
        );
    }
}

/// Fold in a batch of landed lists using the same order and starting
/// frontier as the five-second totals. Keep unfinished windows for the
/// next batch. An interval already outside the history shows as uncovered.
pub(super) fn landed(mut reach: u64, mut previous: u64, spans: &[Span], parts: &[Part], copy: Option<&dma::Snapshot>) {
    let mut windows = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if windows.is_empty() {
        return;
    }
    let mut first = 0;
    for s in spans {
        if s.end < reach || s.end < s.start {
            continue;
        }
        while first < windows.len() && windows[first].to <= reach {
            first += 1;
        }
        if first == windows.len() {
            break;
        }
        for w in windows.range_mut(first..) {
            if w.from >= s.end {
                continue;
            }
            w.add(reach, previous, s, |v| copy.and_then(|c| c.last(0, v)));
            w.credit(reach, s, parts);
        }
        (reach, previous) = (s.end, s.sent.submission);
    }
    while windows.front().is_some_and(|w| w.to <= reach) {
        if let Some(w) = windows.pop_front() {
            w.report();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{START, Sending};
    use super::*;

    fn span(start: u64, end: u64, sent: u64, submission: u64) -> Span {
        Span {
            start,
            end,
            sent: Sending { clock: sent, submission, ..Default::default() },
            last: "".into(),
            parts: 0..0,
        }
    }

    #[test]
    fn classify_only_ticks_inside_the_window_and_the_new_part_of_a_list() {
        let mark = |name: &'static str| Mark { scope: None, name: name.into() };
        let mut parts = Vec::new();
        let mut a = span(1, 35, 1, 1);
        a.parts = record(
            &mut parts,
            &[mark("draws"), mark("draws: mesh"), mark("compute a"), mark(START), mark("layer: texture uploads")],
            &[1, 6, 15, 23, 22, 32],
        );
        let mut b = span(30, 60, 20, 2);
        b.parts = record(&mut parts, &[mark("layer: texture uploads"), mark("compute b")], &[30, 46, 60]);
        assert_eq!(a.parts, 0..3);
        assert_eq!(b.parts, 3..5);
        let mut w = Window { from: 10, to: 48, ..Window::default() };
        w.credit(0, &a, &parts);
        w.credit(35, &b, &parts);
        assert_eq!(w.work.total(), 38);
        assert_eq!((w.work.draws, w.work.dispatches, w.work.uploads, w.work.other), (5, 10, 20, 3));
        let mut inner = Window { from: 17, to: 20, ..Window::default() };
        inner.credit(0, &a, &parts);
        assert_eq!((inner.work.total(), inner.work.dispatches), (3, 3));
    }

    #[test]
    fn send_boundaries_are_clipped_to_the_unsent_part_of_the_hitch() {
        use super::super::Origin;
        let mut w = Window { from: 12, to: 30, ..Window::default() };
        let mut s = span(40, 42, 33, 2);
        s.sent.origin = Origin::Title { call: 24, closed: Some(17) };
        w.add(8, 1, &s, |_| unreachable!());
        let p = &w.before;
        assert_eq!((w.unsent, p.to_close, p.closed_to_call, p.call_to_send), (18, 5, 7, 6));
        let mut aft = Window { from: 36, to: 42, ..Window::default() };
        aft.add(8, 1, &s, |_| unreachable!());
        assert_eq!((aft.unsent, aft.sent, aft.before.before_request()), (0, 4, 0));
    }

    #[test]
    fn one_interval_can_cross_a_report_a_fence_and_two_batches() {
        let mut w = Window { from: 10, to: 50, ..Window::default() };
        w.add(2, 1, &span(4, 15, 3, 2), |_| unreachable!());
        assert_eq!(w.missing(), 35);
        w.add(15, 2, &span(20, 30, 3, 2), |_| unreachable!());
        let mut s = span(45, 63, 35, 3);
        s.sent.behind = WAIT_COPY;
        s.sent.copy_signal = 123;
        w.add(30, 2, &s, |v| {
            assert_eq!(v, 123);
            Some(41)
        });
        assert_eq!((w.lists, w.longest, w.inside, w.unsent, w.sent, w.unknown), (20, 10, 5, 5, 10, 0));
        assert_eq!((w.copy, w.pending, w.unmatched, w.missing()), (10, 6, 0, 0));
    }

    #[test]
    fn clip_the_fence_to_the_actual_gap_within_the_cpu_interval() {
        let mut s = span(50, 70, 10, 4);
        s.sent.behind = WAIT_COPY;
        for (end, pending, unknown) in [(Some(3), 0, 0), (Some(25), 5, 0), (Some(80), 10, 0), (None, 0, 10)] {
            let mut w = Window { from: 20, to: 30, ..Window::default() };
            w.add(17, 2, &s, |_| end);
            assert_eq!((w.copy, w.pending, w.unmatched, w.missing()), (10, pending, unknown, 0));
        }
    }

    #[test]
    fn no_coverage_before_history_and_no_double_counting_overlapping_lists() {
        let mut w = Window { from: 1, to: 41, ..Window::default() };
        w.add(0, 0, &span(8, 22, 5, 1), |_| unreachable!());
        w.add(22, 1, &span(14, 32, 15, 2), |_| unreachable!());
        w.add(32, 2, &span(35, 57, 0, 3), |_| unreachable!());
        assert_eq!((w.lists, w.unknown, w.sent, w.unsent, w.missing()), (30, 3, 0, 0, 7));
    }

    #[test]
    fn a_hitch_wholly_before_the_next_send_is_not_a_fence_stall() {
        let mut w = Window { from: 15, to: 30, ..Window::default() };
        let mut s = span(50, 70, 44, 5);
        s.sent.behind = WAIT_COPY;
        w.add(12, 4, &s, |_| unreachable!());
        assert_eq!((w.unsent, w.sent, w.copy, w.missing()), (15, 0, 0, 0));
    }
}

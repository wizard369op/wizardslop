//! How far could hiding dispatches behind draws in the same submission go?
//! Reuse completed GPU timestamps. No commands change and no wait is added.
//! Ignore dependencies and contention, and give the two queues perfect
//! concurrency. These are optimistic arithmetic limits for that model.
//! Never infer that a list is safe to move from the kinds of its marks.

use super::{Group, Span, episodes::Part};

/// One list or one contiguous run of lists from the same known submission.
/// A dispatch-only list has no timed content besides dispatch and start marks.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Work {
    draws: u64,
    dispatches: u64,
    pure: u64,
}

impl Work {
    fn add(&mut self, list: Self) {
        self.draws += list.draws;
        self.dispatches += list.dispatches;
        self.pure += list.pure;
    }

    fn whole(self) -> u64 {
        self.draws.min(self.pure)
    }

    fn split(self) -> u64 {
        self.draws.min(self.dispatches)
    }
}

/// Last submission, which can straddle a five-second report boundary.
#[derive(Clone, Copy, Debug)]
pub(super) struct Batch {
    id: u64,
    work: Work,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Estimate {
    work: Work,
    whole: u64,
    split: u64,
    mixed: u64,
    unknown: u64,
    clipped: u64,
}

impl Estimate {
    pub(super) fn measure(tail: &mut Option<Batch>, mut reach: u64, landed: &[Span], parts: &[Part]) -> Self {
        let mut result = Self::default();
        for list in landed {
            let mut work = Work::default();
            let mut pure = true;
            let mut previous = list.start;
            // Overlapping timestamps on the same queue were already
            // credited. Exclude the gap and the trailing timing readback.
            for p in &parts[list.parts.clone()] {
                let end = p.end.min(list.end);
                let ticks = end.saturating_sub(previous.max(reach));
                result.clipped += end.saturating_sub(previous) - ticks;
                previous = previous.max(end);
                match p.kind {
                    Group::Dispatches => work.dispatches += ticks,
                    Group::Start => {}
                    Group::Draws => {
                        pure = false;
                        work.draws += ticks;
                    }
                    _ => pure = false,
                }
            }
            reach = reach.max(list.end);
            if pure {
                work.pure = work.dispatches;
            }
            result.add(tail, list.sent.submission, work);
        }
        result
    }

    fn add(&mut self, tail: &mut Option<Batch>, id: u64, work: Work) {
        self.work.add(work);
        self.mixed += work.split();
        if id == 0 {
            // Two missing send IDs do not imply a common submission.
            self.unknown += work.draws + work.dispatches;
            *tail = None;
            return;
        }
        let batch = tail.get_or_insert(Batch { id, work: Work::default() });
        if batch.id != id {
            *batch = Batch { id, work: Work::default() };
        }
        // Only credit the increase, including at a report boundary.
        // Each tick participates at most once in each model.
        let before = batch.work;
        batch.work.add(work);
        self.whole += batch.work.whole() - before.whole();
        self.split += batch.work.split() - before.split();
    }

    pub(super) fn report(&self, frames: f64, hz: u64) {
        let ms = |ticks: u64| ticks as f64 * 1000.0 / hz as f64 / frames;
        tracing::info!(
            "GPU overlap model (LARP_CARD_TIMES), graphics over {frames:.0} frames, ms/frame, \
             draws {:.3}, dispatches {:.3}, on dispatch-only lists {:.3}, \
             ideal pairing in each known submission with whole lists {:.3}, allowing splits {:.3}, \
             within individual lists {:.3}, draws or dispatches lacking submission {:.3}, \
             overlapping timestamps clipped {:.3}. Ignores dependencies and contention",
            ms(self.work.draws),
            ms(self.work.dispatches),
            ms(self.work.pure),
            ms(self.whole),
            ms(self.split),
            ms(self.mixed),
            ms(self.unknown),
            ms(self.clipped),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::Sending;
    use super::*;

    fn span(id: u64, start: u64, end: u64, parts: std::ops::Range<usize>) -> Span {
        Span { start, end, parts, sent: Sending { submission: id, ..Default::default() }, last: "".into() }
    }

    #[test]
    fn suppress_non_work_and_do_not_pair_across_submissions() {
        let parts = [
            Part { kind: Group::Start, end: 3 },
            Part { kind: Group::Dispatches, end: 10 },
            Part { kind: Group::Draws, end: 17 },
            Part { kind: Group::Draws, end: 103 },
            Part { kind: Group::Upscale, end: 106 },
            Part { kind: Group::Dispatches, end: 110 },
            Part { kind: Group::Dispatches, end: 118 },
            Part { kind: Group::Draws, end: 126 },
        ];
        let lists = [
            span(1, 1, 12, 0..2),
            span(1, 12, 17, 2..3),
            span(2, 100, 111, 3..6),
            span(0, 111, 118, 6..7),
            span(0, 119, 127, 7..8),
        ];
        let r = Estimate::measure(&mut None, 0, &lists, &parts);
        assert_eq!(r.work, Work { draws: 15, dispatches: 18, pure: 14 });
        assert_eq!((r.whole, r.split, r.mixed), (5, 8, 3));
        assert_eq!((r.unknown, r.clipped), (14, 0));
    }

    #[test]
    fn partially_overlapping_timestamps_credit_each_tick_once() {
        let parts = [
            Part { kind: Group::Draws, end: 44 },
            Part { kind: Group::Dispatches, end: 42 },
            Part { kind: Group::Dispatches, end: 53 },
            Part { kind: Group::Dispatches, end: 67 },
        ];
        let lists = [span(9, 30, 45, 0..1), span(9, 35, 53, 1..3), span(9, 50, 60, 3..4)];
        let r = Estimate::measure(&mut None, 40, &lists, &parts);
        assert_eq!(r.work, Work { draws: 4, dispatches: 15, pure: 15 });
        assert_eq!((r.whole, r.split, r.mixed), (4, 4, 0));
        assert_eq!(r.clipped, 23);
    }

    #[test]
    fn dispatches_next_to_other_gpu_work_need_a_split() {
        for kind in [Group::Structures, Group::Uploads, Group::Upscale, Group::Other] {
            let parts = [
                Part { kind, end: 4 },
                Part { kind: Group::Dispatches, end: 10 },
                Part { kind: Group::Draws, end: 22 },
            ];
            let lists = [span(1, 0, 10, 0..2), span(1, 10, 22, 2..3)];
            let r = Estimate::measure(&mut None, 0, &lists, &parts);
            assert_eq!(r.work, Work { draws: 12, dispatches: 6, pure: 0 });
            assert_eq!((r.whole, r.split, r.mixed), (0, 6, 0));
        }
    }

    #[test]
    fn credit_a_batch_across_reports_only_once() {
        let parts = [
            Part { kind: Group::Draws, end: 15 },
            Part { kind: Group::Dispatches, end: 20 },
            Part { kind: Group::Dispatches, end: 35 },
            Part { kind: Group::Draws, end: 44 },
        ];
        let lists = [span(8, 0, 15, 0..1), span(8, 15, 20, 1..2), span(8, 20, 35, 2..3), span(8, 35, 44, 3..4)];
        let mut tail = None;
        let first = Estimate::measure(&mut tail, 0, &lists[..2], &parts);
        let empty = Estimate::measure(&mut tail, 20, &[], &[]);
        let second = Estimate::measure(&mut tail, 20, &lists[2..3], &parts);
        let third = Estimate::measure(&mut tail, 35, &lists[3..], &parts);
        let all = Estimate::measure(&mut None, 0, &lists, &parts);
        assert_eq!(empty, Estimate::default());
        assert_eq!((first.whole, second.whole, third.whole), (5, 10, 5));
        assert_eq!(all.whole, 20);
        assert_eq!(all.split, first.split + second.split + third.split);
    }

    #[test]
    fn incremental_pairing_matches_independent_totals() {
        // Every sequence of six lists selected from four kinds. Include
        // adjacent submits, reports in the middle and a missing send ID.
        let choices = [
            Work { draws: 7, dispatches: 0, pure: 0 },
            Work { draws: 0, dispatches: 5, pure: 5 },
            Work { draws: 3, dispatches: 4, pure: 0 },
            Work { draws: 0, dispatches: 6, pure: 0 },
        ];
        for mut code in 0..4096 {
            let mut tail = None;
            let mut after = [Estimate::default(), Estimate::default()];
            let mut amounts = [[0u64; 3]; 3];
            for (k, id) in [1, 1, 1, 0, 2, 2].into_iter().enumerate() {
                let w = choices[code % 4];
                code /= 4;
                after[usize::from(k >= 2)].add(&mut tail, id, w);
                let [d, c, only] = &mut amounts[id as usize];
                *d += w.draws;
                *c += w.dispatches;
                *only += w.pure;
            }
            let expected = |k: usize| amounts[1..].iter().map(|a| a[0].min(a[k])).sum::<u64>();
            assert_eq!(after[0].whole + after[1].whole, expected(2));
            assert_eq!(after[0].split + after[1].split, expected(1));
            assert_eq!(after[0].unknown + after[1].unknown, amounts[0][0] + amounts[0][1]);
        }
    }
}

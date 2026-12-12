//! Find the watched memory ranges that meet a change, without walking
//! every key of a large hash table. A watch belongs to exactly one set,
//! ordered by its start. Sets have increasing bounds on the watch width.
//! Very wide watches are unusual and can always take the linear path.

use std::collections::BTreeSet;

type Range = (u64, u64);
const WIDTHS: [u64; 4] = [4096, 65536, 16777216, u64::MAX];

#[derive(Default)]
pub(super) struct Watches {
    lanes: [BTreeSet<Range>; WIDTHS.len()],
}

fn lane((a, b): Range) -> usize {
    WIDTHS.partition_point(|n| *n < b.saturating_sub(a))
}

impl Watches {
    pub(super) fn insert(&mut self, range: Range) {
        self.lanes[lane(range)].insert(range);
    }

    pub(super) fn remove(&mut self, range: Range) {
        self.lanes[lane(range)].remove(&range);
    }

    /// `changes` is joined in ascending order. Yield a watch exactly once
    /// even if the watch covers several changes. The ordinary hash walk
    /// remains available for very large batches of changes.
    pub(super) fn visit(&self, changes: &[Range], mut hit: impl FnMut(Range)) {
        for (lane, width) in self.lanes.iter().zip(WIDTHS) {
            if lane.is_empty() {
                continue;
            }
            if lane.len() <= changes.len().saturating_mul(4) || width == u64::MAX {
                for &watch in lane {
                    if super::meets(changes, watch) {
                        hit(watch);
                    }
                }
                continue;
            }
            let mut prev_end = 0;
            for &(from, to) in changes {
                // A watch starting before from - width must have ended.
                // One crossing the preceding change was already reported.
                // All remaining start addresses are in [lo, to).
                let lo = from.saturating_sub(width).max(prev_end);
                if lo < to {
                    for &(a, b) in lane.range((lo, 0)..(to, 0)) {
                        if b > from {
                            hit((a, b));
                        }
                    }
                }
                prev_end = to;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(w: &Watches, ranges: &BTreeSet<Range>, changes: Vec<Range>) {
        let c = super::super::joined(changes);
        let mut hits = BTreeSet::new();
        w.visit(&c, |r| assert!(hits.insert(r), "duplicate hit {r:?}"));
        let all: BTreeSet<_> = ranges.iter().copied().filter(|&r| super::super::meets(&c, r)).collect();
        assert_eq!(hits, all);
    }

    #[test]
    fn changed_watches_match_a_whole_table_scan() {
        let mut w = Watches::default();
        let mut ranges = BTreeSet::new();
        let last = u64::MAX;
        for width in [1, 4095, 4096, 4097, 65536, 65537, 16777216, 16777217] {
            for i in 0..253 {
                let a = i * 173;
                for r in [(a, a + width), (last - width - a, last - a)] {
                    ranges.insert(r);
                    w.insert(r);
                }
            }
        }
        for i in 0..54 {
            let k = i * 831;
            check(&w, &ranges, vec![(0, 1), (1, 4), (k, k + 100), (last - k - 17, last - k), (last - 1, last)]);
            check(&w, &ranges, vec![(k, k), (k.saturating_sub(1), k), (k + 1, k + 2)]);
        }
        check(&w, &ranges, vec![(0, last)]);
        check(&w, &ranges, (0..350).map(|i| (i * 100, i * 100 + 1)).collect());
        check(&w, &ranges, vec![]);
        ranges.retain(|&r| {
            if r.0 % 3 != 0 {
                w.remove(r);
                false
            } else {
                true
            }
        });
        check(&w, &ranges, vec![(512, 1024), (1025, 65536), (last - 100000, last)]);
    }
}

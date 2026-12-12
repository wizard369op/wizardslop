//! Incremental updates for the per-frame heap pass. Streaming can retire
//! tens of thousands of views between passes. Losing any part of the
//! interval forces a scan of the entire shader-visible heap.

use std::collections::VecDeque;

// As in SousaTrashBin/larp RC6, keep several large bursts. Counts are
// contiguous under the writer's lock, so only the newest count needs
// storage. The two histories together hold at most 5 MiB of entries.
const CAPACITY: usize = 1 << 18;

pub(super) struct History<T> {
    entries: VecDeque<T>,
    newest: u64,
}

impl<T: Copy> History<T> {
    pub(super) const fn new() -> Self {
        Self {
            entries: VecDeque::new(),
            newest: 0,
        }
    }

    /// Publish the returned count before releasing the writer's lock.
    pub(super) fn push(&mut self, entry: T) -> u64 {
        if self.entries.len() == CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
        self.newest += 1;
        self.newest
    }

    /// Newest first in (after, upto]. A reader can take its snapshot
    /// before another burst arrives. Skip that suffix by index.
    pub(super) fn between(&self, after: u64, upto: u64) -> Option<Vec<T>> {
        if upto <= after {
            return Some(Vec::new());
        }
        let before = self.newest - self.entries.len() as u64;
        if after < before || upto > self.newest {
            return None;
        }
        let range = (after - before) as usize..(upto - before) as usize;
        Some(self.entries.range(range).rev().copied().collect())
    }
}

impl History<(u64, u64)> {
    /// Per-view checks run under the same lock as writers. Keep the old
    /// 4,096-change limit and conservatively refresh older views.
    pub(super) fn met_since(&self, stamp: u64, (start, end): (u64, u64)) -> bool {
        let n = self.newest.saturating_sub(stamp);
        n > 4096
            || self
                .entries
                .iter()
                .rev()
                .take(n as usize)
                .any(|&(a, b)| a < end && start < b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_streaming_burst_and_a_wrapped_snapshot_stay_incremental() {
        let mut log = History::new();
        assert_eq!(log.between(0, 1), None);
        let burst = 48 * 1024;
        for i in 1..=burst {
            assert_eq!(log.push(i as u32), i);
        }
        let entries = log.between(0, burst).unwrap();
        assert_eq!(entries.len(), burst as usize);
        assert_eq!((entries[0], entries[entries.len() - 1]), (burst as u32, 1));

        let wrap = CAPACITY as u64;
        for i in burst + 1..=wrap + 10 {
            log.push(i as u32);
        }
        assert_eq!(log.between(9, 11), None);
        assert_eq!(log.between(10, 13), Some(vec![13, 12, 11]));
        assert_eq!(log.between(10, wrap + 10).unwrap().len(), CAPACITY);
        let w = wrap as u32;
        assert_eq!(log.between(wrap - 2, wrap + 1), Some(vec![w + 1, w, w - 1]));
        assert_eq!(log.between(1, 1), Some(vec![]));
        assert_eq!(log.between(11, 9), Some(vec![]));
    }

    #[test]
    fn individual_views_have_a_shorter_lookback_than_the_heap() {
        let mut log = History::new();
        log.push((1, 2));
        for _ in 0..4096 {
            log.push((10, 20));
        }
        assert_eq!(log.between(0, 2), Some(vec![(10, 20), (1, 2)]));
        assert!(log.met_since(0, (20, 30)));
        assert!(!log.met_since(1, (20, 30)));
        assert!(!log.met_since(1, (1, 10)));
        assert!(log.met_since(4096, (19, 21)));
        assert!(!log.met_since(4097, (19, 21)));
    }
}

//! Endpoints for the views that name one buffer copy.
//! A pass reads the outer pair for every live span. Usually it changes
//! only a few. Keep the pair next to the copy when caching is enabled.
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Ends {
    from: BTreeMap<u64, u32>,
    to: BTreeMap<u64, u32>,
    outer: (u64, u64),
}

impl Ends {
    pub(super) fn insert(&mut self, from: u64, to: u64, cache: bool) {
        if cache {
            self.outer = if self.from.is_empty() { (from, to) } else { (self.outer.0.min(from), self.outer.1.max(to)) };
        }
        *self.from.entry(from).or_default() += 1;
        *self.to.entry(to).or_default() += 1;
    }

    /// Returns true when the last range went away.
    pub(super) fn remove(&mut self, from: u64, to: u64, cache: bool) -> bool {
        for (ends, at) in [(&mut self.from, from), (&mut self.to, to)] {
            if let Some(n) = ends.get_mut(&at) {
                *n -= 1;
                if *n == 0 {
                    ends.remove(&at);
                }
            }
        }
        if self.from.is_empty() {
            return true;
        }
        if cache && (self.outer.0 == from || self.outer.1 == to) {
            self.outer = self.bounds(false).expect("a span has both endpoints");
        }
        false
    }

    pub(super) fn bounds(&self, cache: bool) -> Option<(u64, u64)> {
        if cache {
            let result = (!self.from.is_empty()).then_some(self.outer);
            debug_assert_eq!(result, self.bounds(false));
            return result;
        }
        Some((*self.from.keys().next()?, *self.to.keys().next_back()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cached_extremes_match_rebuilding_after_each_write() {
        for cache in [false, true] {
            let mut ends = Ends::default();
            let mut live = Vec::new();
            let mut n = 9u64;
            for _ in 0..4000 {
                n = n.wrapping_mul(6364136223846793005).wrapping_add(1);
                if live.is_empty() || (n >> 62) >= 2 {
                    let a = n % 19;
                    let b = a + 1 + (n >> 16) % 43;
                    live.push((a, b));
                    ends.insert(a, b, cache);
                } else {
                    let (a, b) = live.swap_remove(n as usize % live.len());
                    assert_eq!(ends.remove(a, b, cache), live.is_empty());
                }
                let outer = live.iter().map(|r| r.0).min().zip(live.iter().map(|r| r.1).max());
                assert_eq!(ends.bounds(cache), outer);
            }
            while let Some((a, b)) = live.pop() {
                assert_eq!(ends.remove(a, b, cache), live.is_empty());
            }
            assert_eq!(ends.bounds(cache), None);
            ends.insert(0, u64::MAX, cache);
            assert_eq!(ends.bounds(cache), Some((0, u64::MAX)));
        }
    }
}

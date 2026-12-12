//! Reuse the drained metadata vector once its buffers have been handled.
//! A submission can recycle only an empty vector. The queued copies stay
//! behind the feed lock as usual. No arena slice is reused by this code.

use std::sync::OnceLock;

pub(super) const MAX_KEEP: usize = 32768;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::tuning::value("LARP_FEED_FAST").as_deref() == Some("1"))
}

/// True when a clipped write can be enqueued whole. Card-owned spans
/// are sorted and disjoint. The first ending after the start is the
/// only candidate we need to test.
pub(super) fn whole(from: usize, to: usize, skip: &[(usize, usize)]) -> bool {
    let first = skip.partition_point(|&(_, end)| end <= from);
    skip.get(first).is_none_or(|&(start, _)| start >= to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_means_the_same_as_clipping_every_byte() {
        let cuts = [(3, 7), (8, 9), (13, 20), (37, 60), (90, 99)];
        for n in 0..=cuts.len() {
            for start in 0..105 {
                for end in start + 1..=105 {
                    let rest = super::super::outside(start, end, &cuts[..n]);
                    assert_eq!(whole(start, end, &cuts[..n]), rest == [(start, end)]);
                }
            }
        }
    }
}

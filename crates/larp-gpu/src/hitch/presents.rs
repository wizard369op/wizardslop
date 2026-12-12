//! Every time between presents, with the hitch line (`LARP_HITCH_MS`), in a
//! fixed histogram: the whole session's tail (p99, p99.9, frames over 25,
//! 33.3 and 50 ms), not the median of five-second windows the 5 s line and
//! the launcher give.
//!
//! Three scopes, each said in the line: the last [`WINDOW_US`] of presents,
//! the whole session after the first [`WARMUP_US`] of presents (from the
//! second present on: loading, menus and world entry are in it), and that
//! warmup alone. Bins are 0.1 ms below 100 ms and 1 ms below 1 s, one bin
//! past that; a quantile is its bin's upper edge (at most the longest
//! frame), so it is never under the true value and at most 0.1 ms over it
//! below 100 ms.

/// Bins of 0.1 ms below 100 ms, of 1 ms from there to 1 s, and one for the
/// rest.
const FINE: usize = 1_000;
const COARSE: usize = 900;
const BINS: usize = FINE + COARSE + 1;

/// Presents of the first 30 s are the warmup.
pub(crate) const WARMUP_US: u64 = 30_000_000;
/// A line every 60 s of presents.
pub(crate) const WINDOW_US: u64 = 60_000_000;

/// Intervals are truncated to whole microseconds. 16,667 is the first
/// whole number of microseconds over one 60 Hz period.
const MISSED_US: u32 = 1_000_000 / 60;
const OVER25_US: u32 = 25_000;
const OVER33_US: u32 = 33_333;
const FROM50_US: u32 = 50_000;

fn bin(us: u32) -> usize {
    match us {
        0..100_000 => us as usize / 100,
        100_000..1_000_000 => FINE + (us as usize - 100_000) / 1_000,
        _ => BINS - 1,
    }
}

/// The upper edge of bin `b`, in µs (the last bin's: none).
fn upper(b: usize) -> u32 {
    if b < FINE {
        (b as u32 + 1) * 100
    } else if b < FINE + COARSE {
        100_000 + (b - FINE + 1) as u32 * 1_000
    } else {
        u32::MAX
    }
}

/// Times between presents, binned.
#[derive(Default)]
pub(crate) struct Intervals {
    bins: Vec<u32>,
    n: u64,
    sum_us: u64,
    max_us: u32,
    /// Over [`MISSED_US`], [`OVER25_US`], [`OVER33_US`]; [`FROM50_US`] or more.
    missed: u64,
    over25: u64,
    over33: u64,
    from50: u64,
    /// Frames over [`MISSED_US`] in a row now, and the most in a row.
    run: u64,
    longest_run: u64,
}

impl Intervals {
    pub(crate) fn new() -> Self {
        Intervals {
            bins: vec![0; BINS],
            ..Intervals::default()
        }
    }

    pub(crate) fn add(&mut self, us: u32) {
        let b = &mut self.bins[bin(us)];
        *b = b.saturating_add(1);
        self.n += 1;
        self.sum_us += u64::from(us);
        self.max_us = self.max_us.max(us);
        if us > MISSED_US {
            self.missed += 1;
            self.run += 1;
            self.longest_run = self.longest_run.max(self.run);
        } else {
            self.run = 0;
        }
        self.over25 += u64::from(us > OVER25_US);
        self.over33 += u64::from(us > OVER33_US);
        self.from50 += u64::from(us >= FROM50_US);
    }

    pub(crate) fn reset(&mut self) {
        let mut bins = std::mem::take(&mut self.bins);
        bins.fill(0);
        *self = Intervals {
            bins,
            ..Intervals::default()
        };
    }

    /// The `q` quantile (nearest rank) in µs: the upper edge of its bin, at
    /// most the longest. `None` without frames.
    pub(crate) fn quantile(&self, q: f64) -> Option<u32> {
        if self.n == 0 {
            return None;
        }
        let rank = ((q * self.n as f64).ceil() as u64).clamp(1, self.n);
        let mut seen = 0u64;
        for (b, &count) in self.bins.iter().enumerate() {
            seen += u64::from(count);
            if seen >= rank {
                return Some(upper(b).min(self.max_us));
            }
        }
        Some(self.max_us)
    }

    /// The scope said: frames, mean, quantiles and counts over.
    pub(crate) fn said(&self) -> String {
        if self.n == 0 {
            return "no frames".to_owned();
        }
        let q = |q: f64| self.quantile(q).unwrap_or(0) as f64 / 1e3;
        format!(
            "{} frames, mean {:.2} ms, median {:.1}, p95 {:.1}, p99 {:.1}, p99.9 {:.1}, longest {:.1}; over 1/60 s {} \
             (most in a row {}), over 25 ms {}, over 33.3 ms {}, 50 ms or more {}",
            self.n,
            self.sum_us as f64 / self.n as f64 / 1e3,
            q(0.5),
            q(0.95),
            q(0.99),
            q(0.999),
            self.max_us as f64 / 1e3,
            self.missed,
            self.longest_run,
            self.over25,
            self.over33,
            self.from50,
        )
    }
}

/// The three scopes, and the time of presents seen.
pub(crate) struct Presents {
    window: Intervals,
    settled: Intervals,
    warmup: Intervals,
    since_start_us: u64,
    window_us: u64,
}

impl Presents {
    pub(crate) fn new() -> Self {
        Presents {
            window: Intervals::new(),
            settled: Intervals::new(),
            warmup: Intervals::new(),
            since_start_us: 0,
            window_us: 0,
        }
    }

    /// A present `us` after the one before; true once a window is full (the
    /// caller says [`Presents::line`] and calls [`Presents::roll`]).
    pub(crate) fn add(&mut self, us: u32) -> bool {
        if self.since_start_us < WARMUP_US {
            self.warmup.add(us);
        } else {
            self.settled.add(us);
        }
        self.window.add(us);
        self.since_start_us += u64::from(us);
        self.window_us += u64::from(us);
        self.window_us >= WINDOW_US
    }

    /// The line: the window's, the session's after warmup, the warmup's.
    pub(crate) fn line(&self, scope: &str) -> String {
        format!(
            "present intervals (LARP_HITCH_MS), {scope}; every present counted, bins of 0.1 ms under 100 ms, a quantile \
             is its bin's upper edge: the last {:.0} s: {}; whole session after the first {} s of presents: {}; those \
             first {} s (warmup, not in the whole session's): {}",
            self.window_us as f64 / 1e6,
            self.window.said(),
            WARMUP_US / 1_000_000,
            self.settled.said(),
            WARMUP_US / 1_000_000,
            self.warmup.said(),
        )
    }

    /// Starts the next window.
    pub(crate) fn roll(&mut self) {
        self.window.reset();
        self.window_us = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bins_and_their_edges() {
        assert_eq!(bin(0), 0);
        assert_eq!(bin(99), 0);
        assert_eq!(bin(100), 1);
        assert_eq!(bin(16_667), 166);
        assert_eq!(bin(99_999), FINE - 1);
        assert_eq!(bin(100_000), FINE);
        assert_eq!(bin(999_999), FINE + COARSE - 1);
        assert_eq!(bin(1_000_000), BINS - 1);
        assert_eq!(bin(u32::MAX), BINS - 1);
        assert_eq!(upper(0), 100);
        assert_eq!(upper(166), 16_700);
        assert_eq!(upper(FINE - 1), 100_000);
        assert_eq!(upper(FINE), 101_000);
        assert_eq!(upper(FINE + COARSE - 1), 1_000_000);
        for us in [0, 99, 100, 16_667, 99_999, 100_000, 100_999, 999_999] {
            assert!(upper(bin(us)) > us, "{us}");
        }
    }

    #[test]
    fn no_frames_no_quantile() {
        let i = Intervals::new();
        assert_eq!(i.quantile(0.99), None);
        assert_eq!(i.said(), "no frames");
    }

    #[test]
    fn the_tail_is_the_nearest_rank_and_never_past_the_longest() {
        let mut i = Intervals::new();
        for _ in 0..990 {
            i.add(16_600);
        }
        for _ in 0..10 {
            i.add(50_000);
        }
        assert_eq!(i.quantile(0.5), Some(16_700));
        // Rank 990 of 1000: the last ordinary frame.
        assert_eq!(i.quantile(0.99), Some(16_700));
        // Rank 999: a long one, its bin's edge past the longest.
        assert_eq!(i.quantile(0.999), Some(50_000));
        assert_eq!(i.quantile(1.0), Some(50_000));
        assert_eq!(i.quantile(0.0), Some(16_700));
        let mut one = Intervals::new();
        one.add(2_000_000);
        assert_eq!(one.quantile(0.5), Some(2_000_000));
    }

    #[test]
    fn counts_over_take_their_edges_as_said() {
        let mut i = Intervals::new();
        for us in [
            16_666, 16_667, 25_000, 25_001, 33_333, 33_334, 49_999, 50_000,
        ] {
            i.add(us);
        }
        assert_eq!(i.missed, 7);
        assert_eq!(i.over25, 5);
        assert_eq!(i.over33, 3);
        assert_eq!(i.from50, 1);
        assert_eq!(i.longest_run, 7);
        i.add(10_000);
        i.add(20_000);
        assert_eq!((i.run, i.longest_run), (1, 7));
        assert!(
            i.said()
                .contains("over 25 ms 5, over 33.3 ms 3, 50 ms or more 1"),
            "{}",
            i.said()
        );
    }

    #[test]
    fn a_reset_forgets_everything() {
        let mut i = Intervals::new();
        i.add(60_000);
        i.add(60_000);
        i.reset();
        assert_eq!(i.bins.len(), BINS);
        assert!(i.bins.iter().all(|&b| b == 0));
        assert_eq!(
            (
                i.n,
                i.sum_us,
                i.max_us,
                i.missed,
                i.from50,
                i.run,
                i.longest_run
            ),
            (0, 0, 0, 0, 0, 0, 0)
        );
        assert_eq!(i.quantile(0.5), None);
        i.add(1_000);
        assert_eq!(i.quantile(0.5), Some(1_000));
    }

    #[test]
    fn warmup_then_session_then_windows() {
        let mut p = Presents::new();
        // 30 s of 100 ms frames: the warmup.
        for _ in 0..300 {
            assert!(!p.add(100_000));
        }
        assert_eq!((p.warmup.n, p.settled.n), (300, 0));
        // The next 30 s fill the first window.
        let mut full = 0;
        for _ in 0..1_800 {
            full += usize::from(p.add(16_667));
        }
        assert_eq!(full, 1);
        assert_eq!((p.warmup.n, p.settled.n, p.window.n), (300, 1_800, 2_100));
        let line = p.line("so far");
        assert!(line.contains("the last 60 s: 2100 frames"), "{line}");
        assert!(
            line.contains("after the first 30 s of presents: 1800 frames"),
            "{line}"
        );
        assert!(!line.contains("times between presents"));
        p.roll();
        assert_eq!((p.window.n, p.window_us, p.settled.n), (0, 0, 1_800));
        assert!(!p.add(16_667));
        assert_eq!((p.window.n, p.settled.n), (1, 1_801));
    }
}

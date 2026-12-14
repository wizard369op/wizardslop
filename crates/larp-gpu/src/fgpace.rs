//! Pacing arithmetic for frame generation's presentation queue
//! (`LARP_FG_PRESENT_QUEUE`, `crate::fgqueue`). Pure: no clock reads, no
//! D3D12, so every rule here is unit-tested.
//!
//! The pictures of a title frame ("a pair" at FSR 2x: the generated picture,
//! then the title's own kept one) are timed from when the card made the
//! generated picture (`ready`, our fence seen passing its value), not from
//! the title's CPU present. The step between pictures comes from the
//! smoothed time between pairs being ready, so a title frame whose GPU work
//! queued behind the next frame is neither shown early nor rushed when the
//! next CPU present arrives.

use std::time::{Duration, Instant};

/// Bounds of a measured pair interval (as `dlssfg::clamp_step`).
pub(crate) const MIN_INTERVAL: Duration = Duration::from_millis(4);
pub(crate) const MAX_INTERVAL: Duration = Duration::from_millis(160);

/// A gap between ready times longer than this many intervals is a pause
/// (menu, load, hitch): the clock starts anew instead of learning from it.
const PAUSE_INTERVALS: u32 = 4;

/// The smoothed pair interval and the deadline of the last picture handed
/// to the presentation queue.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PairClock {
    interval: Duration,
    last_ready: Option<Instant>,
    last_due: Option<Instant>,
}

/// When each picture of one pair goes to the presentation queue: the
/// generated ones in order, then the kept one last.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plan {
    pub(crate) at: Vec<Instant>,
}

impl Plan {
    #[cfg(test)]
    pub(crate) fn kept(&self) -> Instant {
        *self.at.last().expect("a plan has the kept picture")
    }
}

impl PairClock {
    pub(crate) fn new(interval: Duration) -> Self {
        PairClock { interval: interval.clamp(MIN_INTERVAL, MAX_INTERVAL), last_ready: None, last_due: None }
    }

    pub(crate) fn interval(&self) -> Duration {
        self.interval
    }

    /// Forget the history (generation reset, resize, a frame presented
    /// plainly): the next pair is shown as soon as it is ready.
    pub(crate) fn restart(&mut self) {
        self.last_ready = None;
        self.last_due = None;
    }

    /// Pairs were shown without being seen made (flushed while the card
    /// was still on them): the next one teaches nothing of the interval,
    /// but still follows the last picture's time.
    pub(crate) fn forget_ready(&mut self) {
        self.last_ready = None;
    }

    /// The pair whose generated picture the card made at `ready`, with
    /// `generated` pictures before the kept one (1 for FSR 2x). Gives the
    /// time each picture is handed over, never before `ready`, each after
    /// the one before it, at least `step / 2` after the previous pair's
    /// kept picture. A backlog (the previous pair's last picture due later
    /// than one step before `ready`) is drained by halving it per pair, so
    /// latency stays bounded without a short-long burst.
    pub(crate) fn plan(&mut self, ready: Instant, generated: u32) -> Plan {
        let generated = generated.max(1);
        if let Some(last) = self.last_ready {
            let delta = ready.saturating_duration_since(last);
            // After a pause the next pair is ready long after the last
            // picture's time: it is shown when ready (order still holds).
            if delta <= self.interval * PAUSE_INTERVALS {
                let delta = delta.clamp(self.interval / 2, self.interval * 2).clamp(MIN_INTERVAL, MAX_INTERVAL);
                // A quarter of the way to the new delta.
                self.interval = if delta >= self.interval {
                    self.interval + (delta - self.interval) / 4
                } else {
                    self.interval - (self.interval - delta) / 4
                };
            }
        }
        self.last_ready = Some(ready);
        let step = self.interval / (generated + 1);
        let first = match self.last_due {
            None => ready,
            Some(due) => {
                let lag = (due + step).saturating_duration_since(ready);
                let gap = step.saturating_sub(lag / 2).max(step / 2);
                ready.max(due + gap)
            }
        };
        let at: Vec<Instant> = (0..=generated).map(|k| first + step * k).collect();
        self.last_due = at.last().copied();
        Plan { at }
    }
}

/// At the title's next present, pictures of the last pair that still wait
/// are shown at once (the old `catch_up`) only when the oldest of them is
/// more than one interval overdue, or the pair behind them would have to
/// wait more than one interval: otherwise they keep their times. Bounds the
/// delay a slow presentation queue can build up.
pub(crate) fn must_flush(oldest_due: Instant, now: Instant, interval: Duration, newest_due: Instant) -> bool {
    now.saturating_duration_since(oldest_due) > interval || newest_due.saturating_duration_since(now) > interval
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t: Instant, ms: f64) -> Instant {
        t + Duration::from_secs_f64(ms / 1000.0)
    }

    fn gaps(times: &[Instant]) -> Vec<f64> {
        times.windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0).collect()
    }

    #[test]
    fn steady_pairs_are_even() {
        let t = Instant::now();
        let mut clock = PairClock::new(Duration::from_micros(16_667));
        let mut shown = Vec::new();
        for i in 0..20 {
            shown.extend(clock.plan(ms(t, 16.667 * f64::from(i)), 1).at);
        }
        for g in &gaps(&shown)[4..] {
            assert!((g - 8.333).abs() < 0.05, "gap {g}");
        }
    }

    #[test]
    fn interval_learns_from_ready_times_not_a_guess() {
        let t = Instant::now();
        let mut clock = PairClock::new(Duration::from_millis(33));
        for i in 0..40 {
            clock.plan(ms(t, 13.3 * f64::from(i)), 1);
        }
        assert!((clock.interval().as_secs_f64() * 1000.0 - 13.3).abs() < 0.1);
    }

    #[test]
    fn jitter_does_not_give_short_long_pairs() {
        // Ready times alternate early and late by 3 ms around 16.7 ms.
        let t = Instant::now();
        let mut clock = PairClock::new(Duration::from_micros(16_667));
        let mut shown = Vec::new();
        for i in 0..60 {
            let wobble = if i % 2 == 0 { 3.0 } else { -3.0 };
            shown.extend(clock.plan(ms(t, 16.667 * f64::from(i) + wobble), 1).at);
        }
        let g = gaps(&shown);
        let worst = g[10..].iter().copied().fold(f64::MAX, f64::min);
        // Today the kept picture can land ~1 ms after the next generated one.
        // Ready times ±3 ms: the drain rule trades this for latency; the
        // shortest gap stays near step - jitter, never ~1 ms.
        assert!(worst >= 4.0, "shortest gap {worst} ms");
    }

    #[test]
    fn never_before_ready_and_always_in_order() {
        let t = Instant::now();
        let mut clock = PairClock::new(Duration::from_micros(16_667));
        let mut last = None;
        let readies = [0.0, 5.0, 6.0, 30.0, 31.0, 31.5, 70.0, 90.0];
        for &r in &readies {
            let ready = ms(t, r);
            let plan = clock.plan(ready, 1);
            assert!(plan.at[0] >= ready);
            if let Some(prev) = last {
                assert!(plan.at[0] > prev);
            }
            assert!(plan.at.windows(2).all(|w| w[1] > w[0]));
            last = Some(plan.kept());
        }
    }

    #[test]
    fn backlog_halves_each_pair() {
        let t = Instant::now();
        let mut clock = PairClock::new(Duration::from_micros(16_000));
        clock.plan(t, 1);
        // Pretend the previous kept picture was pushed 6 ms late.
        clock.last_due = Some(ms(t, 8.0 + 6.0));
        let mut lags = Vec::new();
        for i in 1..8 {
            let ready = ms(t, 16.0 * f64::from(i));
            let plan = clock.plan(ready, 1);
            lags.push((plan.at[0] - ready).as_secs_f64() * 1000.0);
        }
        assert!((lags[0] - 3.0).abs() < 0.01, "{lags:?}");
        assert!(lags.windows(2).all(|w| w[1] <= w[0] / 2.0 + 0.01), "{lags:?}");
    }

    #[test]
    fn a_pause_restarts_instead_of_teaching_the_interval() {
        let t = Instant::now();
        let mut clock = PairClock::new(Duration::from_micros(16_667));
        clock.plan(t, 1);
        let plan = clock.plan(ms(t, 500.0), 1);
        assert_eq!(plan.at[0], ms(t, 500.0));
        assert_eq!(clock.interval(), Duration::from_micros(16_667));
    }

    #[test]
    fn three_generated_pictures_split_the_interval() {
        let t = Instant::now();
        let mut clock = PairClock::new(Duration::from_millis(20));
        let plan = clock.plan(t, 3);
        assert!(gaps(&plan.at).iter().all(|g| (g - 5.0).abs() < 1e-6));
    }

    #[test]
    fn a_pair_after_unseen_ones_learns_nothing_and_keeps_its_place() {
        let t = Instant::now();
        let mut clock = PairClock::new(Duration::from_micros(16_667));
        clock.plan(t, 1);
        let before = clock.plan(ms(t, 16.667), 1);
        clock.forget_ready();
        // Two pairs later: no 33 ms interval is learnt from it.
        let plan = clock.plan(ms(t, 50.0), 1);
        assert_eq!(clock.interval(), Duration::from_micros(16_667));
        assert!(plan.at[0] > before.kept());
    }

    #[test]
    fn flush_only_past_one_interval() {
        let t = Instant::now();
        let i = Duration::from_millis(16);
        assert!(!must_flush(ms(t, 0.0), ms(t, 4.0), i, ms(t, 8.0)));
        assert!(must_flush(ms(t, 0.0), ms(t, 17.0), i, ms(t, 20.0)));
        assert!(must_flush(ms(t, 0.0), ms(t, 1.0), i, ms(t, 20.0)));
    }
}

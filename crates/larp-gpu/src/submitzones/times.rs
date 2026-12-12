//! Wall time inside Host::submit, using the same boundaries as the
//! profiler. Times are disjoint within a call. Different callers can
//! overlap, including one thread blocked waiting for another to finish.
//! Copy batches are a second view of work inside these intervals.

use super::Place;
use std::sync::Mutex;
use std::time::Instant;

const STAGES: usize = Place::Sync as usize + 1;
const NAMES: [&str; STAGES] = [
    "lock",
    "plan",
    "blocked",
    "sweep",
    "begin",
    "write watch",
    "steps",
    "preludes",
    "flush",
    "snapshots",
    "pieces",
    "mips",
    "textures",
    "slots",
    "open objects",
    "buffers",
    "before send",
    "execute",
    "after",
    "sync",
];

#[derive(Default)]
struct Totals {
    ns: [u64; STAGES],
    submissions: u64,
    batches: u64,
    copies: u64,
    runs: u64,
    plan: u64,
    record: u64,
}

static TOTALS: std::sync::LazyLock<Mutex<Totals>> = std::sync::LazyLock::new(Mutex::default);

struct Clock {
    previous: Instant,
    place: Place,
    ns: [u64; STAGES],
}

impl Clock {
    fn start(now: Instant) -> Self {
        Self { previous: now, place: Place::Lock, ns: [0; STAGES] }
    }

    fn advance(&mut self, next: Place, now: Instant) {
        self.ns[self.place as usize] += now.duration_since(self.previous).as_nanos() as u64;
        self.previous = now;
        self.place = next;
    }
}

pub(crate) struct Submission {
    _trace: super::Opened,
    clock: Option<Clock>,
}

impl Submission {
    #[inline]
    pub(crate) fn start() -> Self {
        Self { _trace: super::submission(), clock: crate::cardzones::times().then(|| Clock::start(Instant::now())) }
    }

    #[inline]
    pub(crate) fn to(&mut self, next: Place) {
        super::to(next);
        if let Some(clock) = &mut self.clock {
            clock.advance(next, Instant::now());
        }
    }
}

impl Drop for Submission {
    fn drop(&mut self) {
        if let Some(clock) = &mut self.clock {
            clock.advance(Place::Lock, Instant::now());
            let mut t = TOTALS.lock().unwrap_or_else(|e| e.into_inner());
            for (sum, v) in t.ns.iter_mut().zip(clock.ns) {
                *sum += v;
            }
            t.submissions += 1;
        }
    }
}

pub(crate) struct Batch {
    copies: usize,
    runs: usize,
    plan: u64,
    start: Instant,
}

impl Batch {
    pub(crate) fn planned(start: Instant, copies: usize, runs: usize) -> Self {
        let now = Instant::now();
        Self { copies, runs, plan: now.duration_since(start).as_nanos() as u64, start: now }
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        let ns = self.start.elapsed().as_nanos() as u64;
        let mut t = TOTALS.lock().unwrap_or_else(|e| e.into_inner());
        t.batches += 1;
        t.copies += self.copies as u64;
        t.runs += self.runs as u64;
        t.plan += self.plan;
        t.record += ns;
    }
}

pub(crate) fn report(frames: f64) {
    let t = std::mem::take(&mut *TOTALS.lock().unwrap_or_else(|e| e.into_inner()));
    let ms = |ns: u64| ns as f64 * 1e-6 / frames;
    let stages =
        NAMES.iter().zip(t.ns).map(|(name, ns)| format!("{name} {:.3}", ms(ns))).collect::<Vec<_>>().join(", ");
    tracing::info!(
        "CPU submissions (LARP_CARD_TIMES) over {frames:.0} frames, per frame {:.2} calls, {:.3} ms summed across threads: {stages}. \
         Copy batches (overlap these stages): {:.2} batches, {:.1} inputs, {:.2} runs, {:.3} ms planning and {:.3} ms recording and sending",
        t.submissions as f64 / frames,
        ms(t.ns.iter().sum()),
        t.batches as f64 / frames,
        t.copies as f64 / frames,
        t.runs as f64 / frames,
        ms(t.plan),
        ms(t.record),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn repeated_stages_add_once_and_skipped_stages_stay_zero() {
        let start = Instant::now();
        let mut clock = Clock::start(start);
        for (n, stage) in
            [(2, Place::Steps), (6, Place::Preludes), (7, Place::Steps), (10, Place::After), (18, Place::Lock)]
        {
            clock.advance(stage, start + Duration::from_nanos(n));
        }
        assert_eq!(clock.ns[Place::Lock as usize], 2);
        assert_eq!(clock.ns[Place::Steps as usize], 7);
        assert_eq!(clock.ns[Place::Preludes as usize], 1);
        assert_eq!(clock.ns[Place::After as usize], 8);
        assert_eq!(clock.ns[Place::Blocked as usize], 0);
        assert_eq!(clock.ns.iter().sum::<u64>(), 18);
    }
}

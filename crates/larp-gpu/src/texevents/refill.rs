//! Coordinate only the slow path that replaces a texture upload arena.
//! Holding the queue lock across a driver call would also block drains.
//! A worker waiting here holds no queue lock. It retries the ordinary
//! queue cut before allocating, including its admission check.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    Report,
    Serial,
}

fn mode(value: Option<&str>) -> Mode {
    match value {
        Some("1") => Mode::Serial,
        Some("report") => Mode::Report,
        _ => Mode::Off,
    }
}

static MODE: LazyLock<Mode> = LazyLock::new(|| {
    let m = mode(std::env::var("LARP_UPLOAD_REFILL").ok().as_deref());
    if m != Mode::Off {
        crate::stall::on_exit(report);
    }
    m
});

static TURN: Mutex<()> = Mutex::new(());
static MISSES: AtomicU64 = AtomicU64::new(0);
static WAIT_NS: AtomicU64 = AtomicU64::new(0);
static LONGEST_NS: AtomicU64 = AtomicU64::new(0);
static MADE: AtomicU64 = AtomicU64::new(0);
static REUSED: AtomicU64 = AtomicU64::new(0);
static REDUNDANT: AtomicU64 = AtomicU64::new(0);
static CANCELLED: AtomicU64 = AtomicU64::new(0);

fn acquire(lock: &Mutex<()>, m: Mode) -> Option<MutexGuard<'_, ()>> {
    (m == Mode::Serial).then(|| lock.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn turn() -> Option<MutexGuard<'static, ()>> {
    let m = *MODE;
    if m == Mode::Off {
        return None;
    }
    MISSES.fetch_add(1, Relaxed);
    if m == Mode::Report {
        return None;
    }
    let start = Instant::now();
    let guard = acquire(&TURN, m);
    let ns = start.elapsed().as_nanos() as u64;
    WAIT_NS.fetch_add(ns, Relaxed);
    LONGEST_NS.fetch_max(ns, Relaxed);
    guard
}

pub(super) fn made() {
    if *MODE != Mode::Off {
        MADE.fetch_add(1, Relaxed);
    }
}

pub(super) fn redundant() {
    if *MODE != Mode::Off {
        REDUNDANT.fetch_add(1, Relaxed);
    }
}

pub(super) fn cancelled() {
    if *MODE != Mode::Off {
        CANCELLED.fetch_add(1, Relaxed);
    }
}

pub(super) fn reused() {
    REUSED.fetch_add(1, Relaxed);
}

pub(crate) fn report() {
    if *MODE == Mode::Off {
        return;
    }
    tracing::info!(
        mode = ?*MODE,
        arena_mib = super::ARENA >> 20,
        misses = MISSES.load(Relaxed),
        made = MADE.load(Relaxed),
        reused_after_wait = REUSED.load(Relaxed),
        redundant = REDUNDANT.load(Relaxed),
        cancelled_after_creation = CANCELLED.load(Relaxed),
        summed_wait_ms = WAIT_NS.load(Relaxed) as f64 / 1e6,
        longest_wait_ms = LONGEST_NS.load(Relaxed) as f64 / 1e6,
        "texture upload arenas since start"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn only_one_serializes_and_report_leaves_the_gate_free() {
        let lock = Mutex::new(());
        for value in [None, Some(""), Some("0"), Some("true"), Some(" 1")] {
            assert_eq!(mode(value), Mode::Off);
        }
        assert_eq!(mode(Some("report")), Mode::Report);
        assert!(acquire(&lock, Mode::Report).is_none());
        assert!(acquire(&lock, Mode::Off).is_none());
        let guard = acquire(&lock, mode(Some("1"))).unwrap();
        assert!(lock.try_lock().is_err());
        drop(guard);
        assert!(lock.try_lock().is_ok());
    }

    #[test]
    fn eleven_simultaneous_misses_need_one_arena_and_get_distinct_cuts() {
        let gate = Mutex::new(());
        let queue = Mutex::new((0u64, 0u64));
        let all_missed = Barrier::new(11);
        let mut offsets = std::thread::scope(|scope| {
            let jobs = (0..11)
                .map(|_| {
                    scope.spawn(|| {
                        assert_eq!(queue.lock().unwrap().0, 0);
                        all_missed.wait();
                        let _turn = acquire(&gate, Mode::Serial).unwrap();
                        let mut q = queue.lock().unwrap();
                        if q.0 == 0 {
                            q.0 = super::super::ARENA;
                            q.1 += 1;
                        }
                        q.0 -= 1 << 20;
                        q.0
                    })
                })
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        });
        offsets.sort_unstable();
        assert!(offsets.windows(2).all(|w| w[1] - w[0] == 1 << 20));
        assert_eq!(queue.lock().unwrap().1, 1);
    }
}

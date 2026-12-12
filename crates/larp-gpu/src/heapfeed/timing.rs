//! Where the title's announcements wait. Private counters per thread,
//! swapped at report time. The sum of waiting callers can exceed elapsed
//! time. This covers lock attempts, including the retry for a new arena.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::{EVENTS, Event};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

const MAX_THREADS: usize = 96;

#[derive(Default)]
struct EventStats {
    calls: AtomicU64,
    wait_ns: AtomicU64,
    hold_ns: AtomicU64,
    longest_ns: AtomicU64,
}

#[repr(align(64))]
struct Thread {
    id: u32,
    by: [EventStats; EVENTS],
}

static THREADS: Mutex<Vec<Arc<Thread>>> = Mutex::new(Vec::new());
static OVER: AtomicU64 = AtomicU64::new(0);
thread_local! {
    static HERE: Option<Arc<Thread>> = {
        let mut all = THREADS.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() == MAX_THREADS {
            OVER.fetch_add(1, Relaxed);
            None
        } else {
            // SAFETY: this thread's ID for its report.
            let id = unsafe { GetCurrentThreadId() };
            let row = Arc::new(Thread { id, by: Default::default() });
            all.push(row.clone());
            Some(row)
        }
    };
}

pub(super) fn note(event: Event, start: Instant, held: Instant, end: Instant) {
    let _ = HERE.try_with(|here| {
        if let Some(row) = here {
            let v = &row.by[event as usize];
            let wait = held.duration_since(start).as_nanos() as u64;
            let hold = end.duration_since(held).as_nanos() as u64;
            v.calls.fetch_add(1, Relaxed);
            v.wait_ns.fetch_add(wait, Relaxed);
            v.hold_ns.fetch_add(hold, Relaxed);
            v.longest_ns.fetch_max(wait, Relaxed);
        }
    });
}

pub(super) fn report(frames: f64) {
    let mut sum = [[0u64; 3]; EVENTS];
    let mut slowest = 0;
    let mut busiest = (0, 0);
    for row in THREADS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let mut waited = 0;
        for (event, v) in sum.iter_mut().zip(&row.by) {
            let wait = v.wait_ns.swap(0, Relaxed);
            event[0] += v.calls.swap(0, Relaxed);
            event[1] += wait;
            event[2] += v.hold_ns.swap(0, Relaxed);
            slowest = slowest.max(v.longest_ns.swap(0, Relaxed));
            waited += wait;
        }
        if waited > busiest.0 {
            busiest = (waited, row.id);
        }
    }
    let totals: [u64; 3] = std::array::from_fn(|i| sum.iter().map(|v| v[i]).sum());
    if totals[0] == 0 {
        return;
    }
    let ms = |ns: u64| ns as f64 * 1e-6 / frames;
    let by = sum
        .into_iter()
        .enumerate()
        .filter(|(_, v)| v[0] > 0)
        .map(|(i, [calls, wait, held])| {
            format!("{} {:.1}/{:.3}/{:.3}", NAMES[i], calls as f64 / frames, ms(wait), ms(held))
        })
        .collect::<Vec<_>>()
        .join(", ");
    tracing::info!(
        "feed locks (LARP_CARD_TIMES) per frame: {:.1} attempts, {:.3} ms waiting across threads, {:.3} ms held, {:.3} ms waiting on busiest waiter {}, longest wait {:.3} ms, {} threads over limit. Attempts/wait/hold by event: {by}",
        totals[0] as f64 / frames,
        ms(totals[1]),
        ms(totals[2]),
        ms(busiest.0),
        busiest.1,
        slowest as f64 * 1e-6,
        OVER.load(Relaxed)
    );
}

const NAMES: [&str; EVENTS] =
    ["writeback", "flip", "release", "kick", "retired", "material", "record", "instances", "layer"];

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn waiting_ends_when_the_lock_is_obtained() {
        let start = Instant::now();
        for (wait, held) in [(3, 7), (11, 31)] {
            let got = start + Duration::from_nanos(wait);
            note(Event::TransientKick, start, got, got + Duration::from_nanos(held));
        }
        HERE.with(|here| {
            let row = here.as_ref().unwrap();
            let cell = &row.by[Event::TransientKick as usize];
            assert_eq!(cell.calls.load(Relaxed), 2);
            assert_eq!(cell.wait_ns.load(Relaxed), 14);
            assert_eq!(cell.hold_ns.load(Relaxed), 38);
            assert_eq!(cell.longest_ns.load(Relaxed), 11);
            assert_eq!(row.by[Event::WriteBack as usize].calls.load(Relaxed), 0);
        });
    }
}

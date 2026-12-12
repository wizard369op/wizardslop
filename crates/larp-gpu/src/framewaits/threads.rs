//! CPU cost of the threads that participate in the frame. OS thread IDs
//! let a profile distinguish the presenter, submitter and recorders even
//! if the title never named them. No role is inferred from priority.
//!
//! Only called under LARP_CARD_TIMES. A recording thread registers once,
//! then counts in its own cache line. Read the OS times at registration
//! and report boundaries. They include *everything* the thread did.
//! The call counts and CPU samples can straddle a report boundary.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{DuplicateHandle, FILETIME};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetCurrentThreadId, GetThreadTimes, THREAD_QUERY_LIMITED_INFORMATION,
};

use super::Call;

const LIMIT: usize = 128;

#[derive(Default)]
#[repr(align(64))]
struct Activity {
    records: AtomicU64,
    submissions: AtomicU64,
    submission_us: AtomicU64,
    presents: AtomicU64,
    waits: AtomicU64,
    yields: AtomicU64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cpu {
    user: u64,
    kernel: u64,
}

impl Cpu {
    fn since(self, earlier: Self) -> Option<Self> {
        Some(Self { user: self.user.checked_sub(earlier.user)?, kernel: self.kernel.checked_sub(earlier.kernel)? })
    }

    fn total(self) -> u64 {
        self.user + self.kernel
    }
}

struct Thread {
    id: u32,
    handle: Option<OwnedHandle>,
    last: Option<Cpu>,
    activity: Arc<Activity>,
}

/// Convert the current-thread pseudo handle to one the reporting thread
/// can query, including just after the original thread has exited.
fn current() -> Option<OwnedHandle> {
    let mut handle = std::ptr::null_mut();
    // SAFETY: both process handles and the thread refer to us, and the
    // output slot is ours. The duplicate is ours to close exactly once.
    unsafe {
        let process = GetCurrentProcess();
        if DuplicateHandle(process, GetCurrentThread(), process, &mut handle, THREAD_QUERY_LIMITED_INFORMATION, 0, 0)
            == 0
        {
            return None;
        }
        Some(OwnedHandle::from_raw_handle(handle))
    }
}

fn times(handle: &OwnedHandle) -> Option<Cpu> {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our query handle is live, the four outputs distinct and valid.
    if unsafe { GetThreadTimes(handle.as_raw_handle(), &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let ticks = |f: FILETIME| u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime);
    Some(Cpu { user: ticks(user), kernel: ticks(kernel) })
}

static THREADS: Mutex<Vec<Thread>> = Mutex::new(Vec::new());
static MISSED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static HERE: Option<Arc<Activity>> = {
        let mut threads = THREADS.lock().unwrap_or_else(|e| e.into_inner());
        if threads.len() >= LIMIT {
            MISSED.fetch_add(1, Relaxed);
            None
        } else {
            let handle = current();
            let last = handle.as_ref().and_then(times);
            let activity = Arc::new(Activity::default());
            // SAFETY: identifies only the calling thread.
            let id = unsafe { GetCurrentThreadId() };
            threads.push(Thread { id, handle, last, activity: activity.clone() });
            Some(activity)
        }
    };
}

fn note(f: impl FnOnce(&Activity)) {
    let _ = HERE.try_with(|here| {
        if let Some(a) = here {
            f(a);
        }
    });
}

pub(super) fn record() {
    note(|a| {
        a.records.fetch_add(1, Relaxed);
    });
}

pub(super) fn yielded() {
    note(|a| {
        a.yields.fetch_add(1, Relaxed);
    });
}

pub(super) fn finished(what: Call, us: u64) {
    match what {
        Call::Execute => note(|a| {
            a.submissions.fetch_add(1, Relaxed);
            a.submission_us.fetch_add(us, Relaxed);
        }),
        Call::Present => note(|a| {
            a.presents.fetch_add(1, Relaxed);
        }),
        Call::EventPoll | Call::EventWait => note(|a| {
            a.waits.fetch_add(1, Relaxed);
        }),
        Call::Signal | Call::Wait => {}
    }
}

#[derive(Debug)]
struct Sample {
    id: u32,
    cpu: Option<Cpu>,
    counts: [u64; 6],
}

impl Thread {
    fn take(&mut self, now: Option<Cpu>) -> Sample {
        let cpu = self.last.zip(now).and_then(|(then, now)| now.since(then));
        // A failed sample must not charge two windows to the next one.
        self.last = now;
        let a = &self.activity;
        let counts = [&a.records, &a.submissions, &a.submission_us, &a.presents, &a.waits, &a.yields]
            .map(|n| n.swap(0, Relaxed));
        Sample { id: self.id, cpu, counts }
    }
}

fn collect(threads: &mut Vec<Thread>) -> Vec<Sample> {
    let mut out = Vec::with_capacity(threads.len());
    threads.retain_mut(|thread| {
        // One reference in this table and one in the participant's TLS.
        // After it exits, take its last sample and close the handle.
        let alive = Arc::strong_count(&thread.activity) > 1;
        let s = thread.take(thread.handle.as_ref().and_then(times));
        if s.counts != [0; 6] || s.cpu.is_some_and(|cpu| cpu.total() != 0) {
            out.push(s);
        }
        alive
    });
    out
}

fn line(mut rows: Vec<Sample>, frames: f64, missed: u64) -> String {
    rows.sort_by_key(|s| std::cmp::Reverse(s.cpu.map_or(0, Cpu::total)));
    let entries = rows
        .iter()
        .map(|s| {
            let [records, submits, us, presents, waits, yields] = s.counts;
            let cpu = match s.cpu {
                Some(c) => format!("{:.2}/{:.2}", c.user as f64 / 1e4 / frames, c.kernel as f64 / 1e4 / frames),
                None => "?/?".into(),
            };
            let per = |n: u64| n as f64 / frames;
            format!(
                "{} {cpu} {:.1} {:.2} {:.2} {:.2} {:.2} {:.1}",
                s.id,
                per(records),
                per(submits),
                per(us) / 1e3,
                per(presents),
                per(waits),
                per(yields)
            )
        })
        .collect::<Vec<_>>();
    format!(
        "frame threads (LARP_CARD_TIMES), per frame over {frames:.0} frames, OS id, whole thread user/kernel ms, \
        draws and dispatches, submits, submit wall ms, presents, frame event waits, Sleep(0) calls \
        ({missed} new threads beyond the limit): {}",
        entries.join("; ")
    )
}

pub(super) fn report(frames: f64) {
    let rows = collect(&mut THREADS.lock().unwrap_or_else(|e| e.into_inner()));
    let missed = MISSED.swap(0, Relaxed);
    if !rows.is_empty() || missed > 0 {
        tracing::info!("{}", line(rows, frames, missed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(activity: Arc<Activity>) -> Thread {
        Thread { id: 41, handle: None, last: Some(Cpu { user: 12, kernel: 15 }), activity }
    }

    #[test]
    fn the_calls_and_the_whole_threads_time_have_distinct_units() {
        let mut t = thread(Arc::default());
        t.activity.submissions.store(5, Relaxed);
        t.activity.submission_us.store(3750, Relaxed);
        t.activity.records.store(88, Relaxed);
        t.activity.presents.store(2, Relaxed);
        t.activity.waits.store(4, Relaxed);
        t.activity.yields.store(13, Relaxed);
        let s = t.take(Some(Cpu { user: 50012, kernel: 10015 }));
        assert_eq!(s.cpu, Some(Cpu { user: 50000, kernel: 10000 }));
        assert_eq!(s.counts, [88, 5, 3750, 2, 4, 13]);
        let text = line(vec![s], 2.0, 3);
        assert!(text.ends_with("41 2.50/0.50 44.0 2.50 1.88 1.00 2.00 6.5"), "{text}");
        assert!(text.contains("3 new threads"));
        let s = t.take(Some(Cpu { user: 50012, kernel: 10015 }));
        assert_eq!(s.counts, [0; 6]);
        assert_eq!(s.cpu.unwrap().total(), 0);
    }

    #[test]
    fn unavailable_or_decreasing_clocks_never_wrap_or_leak_into_a_later_report() {
        let mut t = thread(Arc::default());
        assert_eq!(t.take(None).cpu, None);
        assert_eq!(t.take(Some(Cpu { user: 100, kernel: 200 })).cpu, None);
        let bad = t.take(Some(Cpu { user: 110, kernel: 199 }));
        assert_eq!(bad.cpu, None);
        assert!(line(vec![bad], 1.0, 0).contains("41 ?/?"));
        assert_eq!(t.take(Some(Cpu { user: 111, kernel: 202 })).cpu, Some(Cpu { user: 1, kernel: 3 }));
    }

    #[test]
    fn participants_are_sampled_once_after_retirement_and_then_released() {
        let a = Arc::new(Activity::default());
        let mut threads = vec![thread(a.clone())];
        let weak = Arc::downgrade(&a);
        assert!(collect(&mut threads).is_empty());
        assert_eq!(threads.len(), 1);
        a.records.store(5, Relaxed);
        drop(a);
        let last = collect(&mut threads);
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].counts[0], 5);
        assert!(threads.is_empty() && weak.upgrade().is_none());
    }

    #[test]
    fn a_workers_handle_can_be_sampled_after_it_exits() {
        let (handle, before) = std::thread::spawn(|| {
            let handle = current().unwrap();
            let before = times(&handle).unwrap();
            (handle, before)
        })
        .join()
        .unwrap();
        assert!(times(&handle).unwrap().since(before).is_some());
    }

    #[test]
    fn the_same_thread_can_record_submit_and_present_without_counting_other_threads() {
        let worker = |draws: usize| {
            std::thread::spawn(move || {
                for _ in 0..draws {
                    record();
                }
                finished(Call::Execute, 15);
                finished(Call::Signal, 7);
                finished(Call::Wait, 9);
                finished(Call::Execute, 19);
                finished(Call::EventPoll, 10);
                finished(Call::EventWait, 11);
                finished(Call::Present, 23);
                yielded();
                HERE.with(|here| Arc::downgrade(here.as_ref().unwrap()))
            })
        };
        let (a, b) = (worker(38), worker(517));
        let (a, b) = (a.join().unwrap(), b.join().unwrap());
        let mut ours = Vec::new();
        {
            let mut threads = THREADS.lock().unwrap_or_else(|e| e.into_inner());
            for activity in [&a, &b] {
                let index = threads.iter().position(|t| Arc::as_ptr(&t.activity) == activity.as_ptr()).unwrap();
                ours.push(threads.swap_remove(index));
            }
        }
        let mut samples = collect(&mut ours);
        samples.sort_by_key(|s| s.counts[0]);
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].counts, [38, 2, 34, 1, 2, 1]);
        assert_eq!(samples[1].counts, [517, 2, 34, 1, 2, 1]);
        assert!(a.upgrade().is_none() && b.upgrade().is_none());
    }
}

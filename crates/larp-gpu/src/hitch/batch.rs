//! Identify what first needed a newly uploaded object during a hitch.
//! The top-level ray tracing intervals include their own first uses.
//! Durations are sums over callers, never a wall-time decomposition.

use std::panic::Location;
use std::sync::Mutex;
use std::thread::ThreadId;
use std::time::Instant;

const SITES: usize = 8;

#[derive(Clone, Copy)]
struct Site {
    file: &'static str,
    line: u32,
    thread: ThreadId,
    count: u32,
    bytes: u64,
    first: Instant,
    last: Instant,
    longest_gap_us: u64,
}

impl Site {
    fn add(&mut self, at: Instant, bytes: u64) {
        self.count += 1;
        self.bytes += bytes;
        self.longest_gap_us = self.longest_gap_us.max(at.saturating_duration_since(self.last).as_micros() as u64);
        self.last = self.last.max(at);
    }
}

#[derive(Clone, Copy, Default)]
struct Calls {
    count: u64,
    items: u64,
    setup_ns: u64,
    record_ns: u64,
}

impl Calls {
    fn note(&mut self, n: usize, setup_ns: u64, record_ns: u64) {
        self.count += 1;
        self.items += n as u64;
        self.setup_ns += setup_ns;
        self.record_ns += record_ns;
    }
}

#[derive(Default)]
struct Frame {
    sites: [Option<Site>; SITES],
    other: u64,
    builds: Calls,
    rehydrates: Calls,
}

impl Frame {
    fn first(&mut self, file: &'static str, line: u32, thread: ThreadId, at: Instant, bytes: u64) {
        for entry in &mut self.sites {
            if let Some(s) = entry {
                if (s.line, s.thread, s.file) == (line, thread, file) {
                    s.add(at, bytes);
                    return;
                }
            } else {
                *entry = Some(Site { file, line, thread, count: 1, bytes, first: at, last: at, longest_gap_us: 0 });
                return;
            }
        }
        self.other += 1;
    }
}

static FRAME: Mutex<Frame> = Mutex::new(Frame {
    sites: [None; SITES],
    other: 0,
    builds: Calls { count: 0, items: 0, setup_ns: 0, record_ns: 0 },
    rehydrates: Calls { count: 0, items: 0, setup_ns: 0, record_ns: 0 },
});

/// Called after the first upload was queued, only with hitch reporting.
#[track_caller]
pub(crate) fn first(at: Instant, bytes: u64) {
    let p = Location::caller();
    let thread = std::thread::current().id();
    FRAME.lock().unwrap_or_else(|e| e.into_inner()).first(p.file(), p.line(), thread, at, bytes);
}

/// Clock once per batch boundary. Charge a batch to the interval it ends in.
pub(crate) fn recorded(start: Instant, record: Instant, rehydrate: bool, n: usize) {
    let setup_ns = record.duration_since(start).as_nanos() as u64;
    let record_ns = record.elapsed().as_nanos() as u64;
    let mut f = FRAME.lock().unwrap_or_else(|e| e.into_inner());
    let calls = if rehydrate { &mut f.rehydrates } else { &mut f.builds };
    calls.note(n, setup_ns, record_ns);
}

pub(super) fn end(report: bool) {
    let f = std::mem::take(&mut *FRAME.lock().unwrap_or_else(|e| e.into_inner()));
    if report && (f.sites[0].is_some() || f.builds.items + f.rehydrates.items != 0) {
        say(f);
    }
}

#[cold]
fn say(f: Frame) {
    let mut sites = Vec::new();
    for s in f.sites.into_iter().flatten() {
        let file = s.file.rsplit(['/', '\\']).next().unwrap_or(s.file);
        let span = s.last.duration_since(s.first).as_secs_f64() * 1e3;
        sites.push(format!(
            "{}:{} on {:?} {}x {} bytes in {:.2} ms span, longest gap {} us",
            file, s.line, s.thread, s.count, s.bytes, span, s.longest_gap_us
        ));
    }
    let calls = |x: Calls| {
        format!(
            "{} batches {} jobs, {:.3} ms before recording, {:.3} ms recording",
            x.count,
            x.items,
            x.setup_ns as f64 / 1e6,
            x.record_ns as f64 / 1e6
        )
    };
    tracing::info!(
        target: "larp_gpu::hitch",
        "hitch first uses of uploaded objects up to 64 KiB: {} ({} others). Host ray tracing across threads, including any first uses: builds {}, rehydrates {}",
        sites.join(", "), f.other, calls(f.builds), calls(f.rehydrates)
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn repeated_uses_keep_their_site_and_the_elapsed_span() {
        let mut frame = Frame::default();
        let thread = std::thread::current().id();
        let at = Instant::now();
        for t in [0, 4, 7, 19] {
            frame.first("rt.rs", 5, thread, at + Duration::from_micros(t), 100);
        }
        frame.first("draw.rs", 5, thread, at, 200);
        for n in 0..SITES {
            frame.first("more.rs", n as u32, thread, at, 1);
        }
        frame.first("draw.rs", 5, thread, at, 210);
        let a = frame.sites[0].unwrap();
        assert_eq!((a.count, a.bytes, a.longest_gap_us), (4, 400, 12));
        assert_eq!(a.last.duration_since(a.first), Duration::from_micros(19));
        assert_eq!(frame.sites[1].unwrap().bytes, 410);
        assert_eq!(frame.other, 2);
        let old = std::mem::take(&mut frame);
        assert_eq!(old.other, 2);
        assert!(frame.sites[0].is_none());
        assert_eq!(frame.other, 0);
    }

    #[test]
    fn recording_and_setup_stay_separate() {
        let mut f = Frame::default();
        f.rehydrates.note(10, 14, 20);
        f.rehydrates.note(200, 4, 3);
        let x = f.rehydrates;
        assert_eq!((x.count, x.items, x.setup_ns, x.record_ns), (2, 210, 18, 23));
        assert_eq!(f.builds.count, 0);
    }
}

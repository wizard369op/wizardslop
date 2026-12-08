//! `LARP_HOST_STALL=report`: host calls that make heaps and placed buffers
//! timed; each of 20 ms or more said at once (at most 200 a run), and a
//! summary at exit.
//!
//! Ported and slimmed from a public GPL-3.0 larp fork's `hoststall.rs` (GPL-3.0-or-later):
//! the same `begin`/`Kind` interface for `crate::heaps`, without its thread
//! classes, per-frame CSV columns and memory snapshot.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub(crate) enum Kind {
    /// `crate::heaps`: a heap of placed buffers (128 MiB).
    PiecesHeap = 0,
    /// `crate::heaps`: a buffer placed in one.
    PiecesPlaced = 1,
}

const KINDS: usize = 2;
const NAMES: [&str; KINDS] = ["a heap of placed buffers", "a placed buffer"];
/// Per kind: calls, nanoseconds, calls of 5 ms+, of 20 ms+, the longest.
static RUN: [[AtomicU64; 5]; KINDS] = [const { [const { AtomicU64::new(0) }; 5] }; KINDS];
static SAID: AtomicU64 = AtomicU64::new(0);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_HOST_STALL").is_ok_and(|v| matches!(v.trim(), "report" | "1"));
        if on {
            tracing::info!("LARP_HOST_STALL=report: heap and placed-buffer creations timed (report only)");
            crate::stall::on_exit(exit_line);
        }
        on
    })
}

pub(crate) struct Timed {
    kind: Kind,
    size: u64,
    began: Instant,
}

/// A timer for one host call of `kind` making `size` bytes; none while the
/// switch is off.
pub(crate) fn begin(kind: Kind, size: u64) -> Option<Timed> {
    on().then(|| Timed { kind, size, began: Instant::now() })
}

/// Whether the calling thread records, renders or submits the title's
/// frames. (Not known in this slim port: the callers' frame-thread column
/// counts under "other".)
pub(crate) fn frame_thread() -> bool {
    false
}

impl Drop for Timed {
    fn drop(&mut self) {
        let ns = self.began.elapsed().as_nanos() as u64;
        let k = &RUN[self.kind as usize];
        k[0].fetch_add(1, Relaxed);
        k[1].fetch_add(ns, Relaxed);
        if ns >= 5_000_000 {
            k[2].fetch_add(1, Relaxed);
        }
        if ns >= 20_000_000 {
            k[3].fetch_add(1, Relaxed);
        }
        k[4].fetch_max(ns, Relaxed);
        if ns >= 20_000_000 && SAID.fetch_add(1, Relaxed) < 200 {
            let thread = std::thread::current();
            tracing::info!(
                "host stall (LARP_HOST_STALL): {} of {:.1} KiB took {:.3} ms on thread {} (frame {})",
                NAMES[self.kind as usize],
                self.size as f64 / 1024.0,
                ns as f64 / 1e6,
                thread.name().unwrap_or("unnamed"),
                crate::frame::current(),
            );
        }
    }
}

fn exit_line() {
    for (k, name) in NAMES.iter().enumerate() {
        let r: [u64; 5] = std::array::from_fn(|i| RUN[k][i].load(Relaxed));
        tracing::info!(
            "host stall (LARP_HOST_STALL) at exit: {name}: {} calls, {:.1} ms in all, {} of 5 ms+, {} of 20 ms+, the longest {:.3} ms",
            r[0],
            r[1] as f64 / 1e6,
            r[2],
            r[3],
            r[4] as f64 / 1e6,
        );
    }
}

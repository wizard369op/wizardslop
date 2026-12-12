//! A narrow test for title lists that do nothing except set draw state.
//!
//! Only a normal title reset can arm this test. Opening a recycled host
//! list, creating a side list, or cutting a list cannot. The accessors for
//! recording commands disarm it. The state setters in `list` are the only
//! exception. Unlike a zero draw count, this also excludes barriers, cache
//! syncs, copies, queries and other operations with observable effects.
//!
//! At submission check deferred work before it is drained. Keep the
//! submission itself, its position, signals and the lifetime of the list.
//! With card times alone, count the candidates and submit all of them.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Off,
    Count,
    Omit,
}

fn select(asked: bool, timing: bool, keep_markers: bool) -> Mode {
    if asked && !keep_markers {
        Mode::Omit
    } else if timing || asked {
        Mode::Count
    } else {
        Mode::Off
    }
}

pub(crate) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let asked = std::env::var("LARP_SKIP_EMPTY_LISTS").is_ok_and(|v| v == "1");
        let mode = select(asked, crate::cardzones::times(), asked && crate::markers::on());
        if asked {
            tracing::info!(?mode, "state-only title lists (LARP_SKIP_EMPTY_LISTS)");
        }
        mode
    })
}

/// One recording thread at a time. The same submission ordering that
/// publishes the recorded commands publishes this bit.
#[derive(Default)]
pub(crate) struct Recording(AtomicBool);

impl Recording {
    pub(crate) fn title_reset(&self) {
        self.0.store(true, Relaxed);
    }

    #[inline]
    pub(crate) fn command(&self) {
        if self.0.load(Relaxed) {
            self.0.store(false, Relaxed);
        }
    }

    /// Check host-side work only for lists that passed the cheap tests.
    #[inline]
    pub(crate) fn candidate(&self, first: bool, untouched: impl FnOnce() -> bool) -> bool {
        first && self.0.load(Relaxed) && untouched()
    }
}

static CHECKED: AtomicU64 = AtomicU64::new(0);
static EMPTY: AtomicU64 = AtomicU64::new(0);
static OMITTED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn omit(mode: Mode, eligible: bool) -> bool {
    CHECKED.fetch_add(1, Relaxed);
    if !eligible {
        return false;
    }
    EMPTY.fetch_add(1, Relaxed);
    if mode == Mode::Omit {
        OMITTED.fetch_add(1, Relaxed);
        return true;
    }
    false
}

pub(crate) fn report() {
    let mode = mode();
    if mode != Mode::Off {
        tracing::info!(
            "state-only lists since last report (LARP_SKIP_EMPTY_LISTS {mode:?}): {} checked, {} eligible, {} omitted",
            CHECKED.swap(0, Relaxed),
            EMPTY.swap(0, Relaxed),
            OMITTED.swap(0, Relaxed),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measurement_alone_and_debug_markers_keep_all_lists() {
        assert_eq!(select(false, false, false), Mode::Off);
        assert_eq!(select(false, true, false), Mode::Count);
        assert_eq!(select(true, false, true), Mode::Count);
        assert_eq!(select(true, true, true), Mode::Count);
        assert_eq!(select(true, true, false), Mode::Omit);
        assert_eq!(select(true, false, false), Mode::Omit);
        assert!(!omit(Mode::Count, true));
        assert!(!omit(Mode::Omit, false));
        assert!(omit(Mode::Omit, true));
    }

    #[test]
    fn only_a_fresh_title_recording_can_be_empty() {
        let recording = Recording::default();
        let never = || panic!("unexpected deferred work lookup");
        assert!(!recording.candidate(true, never));
        recording.title_reset();
        assert!(recording.candidate(true, || true));
        assert!(!recording.candidate(false, never));
        assert!(!recording.candidate(true, || false));
        recording.command();
        recording.command();
        assert!(!recording.candidate(true, never));
        recording.title_reset();
        assert!(recording.candidate(true, || true));
    }
}

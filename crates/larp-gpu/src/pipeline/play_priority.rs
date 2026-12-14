//! Optional protection against short bursts of CPU competition during play.
//! The ordinary pipeline progress thread already wakes once a quarter second.
//! Leave the startup pipeline build, background applications and the title's
//! relative thread priorities alone.

use windows_sys::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS as ABOVE, GetCurrentProcess, GetPriorityClass,
    NORMAL_PRIORITY_CLASS as NORMAL, SetPriorityClass,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Keep,
    Raise,
    Restore,
    StandDown,
}

// Change only a normal process. If somebody else set its priority class,
// leave their choice alone for the rest of this run.
fn decide(current: u32, ours: bool, foreground: bool) -> Action {
    match (current, ours, foreground) {
        (NORMAL, false, true) => Action::Raise,
        (ABOVE, true, false) => Action::Restore,
        (NORMAL, false, false) | (ABOVE, true, true) => Action::Keep,
        _ => Action::StandDown,
    }
}

#[derive(Default)]
pub(super) struct PlayPriority {
    enabled: bool,
    raised: bool,
    warned: bool,
}

impl PlayPriority {
    /// Called once when the menu's initial hold ends.
    pub(super) fn start(&mut self) {
        self.enabled =
            std::env::var("LARP_PLAY_PRIORITY").is_ok_and(|v| v == "1") && !crate::host::on_wine();
        self.tick();
    }

    pub(super) fn tick(&mut self) {
        if self.enabled {
            self.apply(crate::host::picture_in_front());
        }
    }

    fn apply(&mut self, foreground: bool) {
        // SAFETY: the process pseudo-handle refers only to the calling process.
        let process = unsafe { GetCurrentProcess() };
        let current = unsafe { GetPriorityClass(process) };
        if current == 0 {
            self.failed();
            return;
        }
        let next = match decide(current, self.raised, foreground) {
            Action::Keep => return,
            Action::StandDown => {
                tracing::info!(
                    current,
                    "play priority leaves the externally selected process class in place"
                );
                self.enabled = false;
                self.raised = false;
                return;
            }
            Action::Raise => ABOVE,
            Action::Restore => NORMAL,
        };
        // SAFETY: the same process handle, and only the two ordinary
        // Windows classes checked above. No change to any other process.
        if unsafe { SetPriorityClass(process, next) } == 0 {
            self.failed();
            return;
        }
        self.raised = next == ABOVE;
        self.warned = false;
        tracing::info!(
            raised = self.raised,
            "play priority (LARP_PLAY_PRIORITY) changed the game process class"
        );
    }

    fn failed(&mut self) {
        if !self.warned {
            let error = std::io::Error::last_os_error();
            tracing::warn!(%error, "play priority could not read or set the game process class");
            self.warned = true;
        }
        // A failed boost is optional. Keep trying to restore one we own.
        self.enabled = self.raised;
    }
}

impl Drop for PlayPriority {
    fn drop(&mut self) {
        if self.raised {
            self.apply(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raises_only_normal_in_front_and_restores_only_its_own() {
        assert_eq!(decide(NORMAL, false, true), Action::Raise);
        assert_eq!(decide(ABOVE, true, true), Action::Keep);
        assert_eq!(decide(ABOVE, true, false), Action::Restore);
        assert_eq!(decide(NORMAL, false, false), Action::Keep);
    }

    #[test]
    fn manual_changes_and_inherited_classes_win() {
        for front in [false, true] {
            assert_eq!(decide(NORMAL, true, front), Action::StandDown);
            assert_eq!(decide(ABOVE, false, front), Action::StandDown);
            for class in [0x40, 0x4000, 0x80, 0x100] {
                assert_eq!(decide(class, false, front), Action::StandDown);
                assert_eq!(decide(class, true, front), Action::StandDown);
            }
        }
    }
}

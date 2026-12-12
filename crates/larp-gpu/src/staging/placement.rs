//! Opt-in location of reusable staging arenas. Leave large one-off uploads
//! and auxiliary tables alone. This only changes where the CPU writes the
//! staging copy. The existing upload fence still owns every slice until
//! the last GPU copy from it is complete.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Traffic {
    Feed,
    Objects,
    /// Write-back stripes have their own small PC arenas. They do not
    /// compete for the feed's card staging allowance.
    Writes,
    Other,
}

const COUNT: usize = (128 << 20) / super::ARENA as usize;
static TRIES: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static ASKED: LazyLock<[bool; 2]> = LazyLock::new(|| {
    let v = std::env::var("LARP_CARD_STAGE").unwrap_or_default();
    setting(&v).unwrap_or_else(|| {
        tracing::warn!("LARP_CARD_STAGE takes feed, objects or both. Using ordinary upload arenas.");
        [false; 2]
    })
});

fn setting(v: &str) -> Option<[bool; 2]> {
    Some(match v.trim().to_ascii_lowercase().as_str() {
        "" | "off" => [false; 2],
        "feed" => [true, false],
        "objects" => [false, true],
        "both" => [true; 2],
        _ => return None,
    })
}

// Counting attempts is conservative. The arenas live through the session,
// and a spare may be made as another producer supplies the requested room.
fn reserve(attempts: &AtomicUsize) -> bool {
    attempts.fetch_update(Relaxed, Relaxed, |n| (n < COUNT).then_some(n + 1)).is_ok()
}

impl Traffic {
    pub(super) fn capacity(self) -> u64 {
        match self {
            Self::Writes => 2 << 20,
            _ => super::ARENA,
        }
    }

    pub(crate) fn max_piece(self) -> u64 {
        match self {
            Self::Writes => self.capacity() / 4,
            _ => super::ARENA_PIECE_MOST,
        }
    }

    fn index(self) -> Option<usize> {
        match self {
            Self::Feed => Some(0),
            Self::Objects => Some(1),
            Self::Other | Self::Writes => None,
        }
    }

    pub(super) fn try_card(self) -> bool {
        let Some(i) = self.index() else { return false };
        ASKED[i] && reserve(&TRIES[i]) && crate::cardmem::may_place(super::ARENA)
    }

    pub(super) fn made(self, local: bool) {
        if local {
            tracing::info!("buffer staging: new 16 MiB arena on the card for {self:?}");
        } else if let Some(i) = self.index() {
            // Unsupported devices and allocation failures keep ordinary
            // arenas. Don't keep trying at every new high-water mark.
            if TRIES[i].swap(COUNT, Relaxed) < COUNT {
                tracing::info!("buffer staging: using ordinary arenas for {self:?} after a card arena was unavailable");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_requested_kinds_move() {
        assert_eq!(setting(""), Some([false; 2]));
        assert_eq!(setting("off"), Some([false; 2]));
        assert_eq!(setting(" Feed "), Some([true, false]));
        assert_eq!(setting("OBJECTS"), Some([false, true]));
        assert_eq!(setting("both"), Some([true; 2]));
        assert_eq!(setting("1"), None);
        assert_eq!(Traffic::Feed.index(), Some(0));
        assert_eq!(Traffic::Objects.index(), Some(1));
        assert!(!Traffic::Other.try_card());
        assert!(!Traffic::Writes.try_card());
        assert_eq!(Traffic::Writes.capacity(), 2 << 20);
        assert_eq!(Traffic::Feed.max_piece(), super::super::ARENA_PIECE_MOST);
    }

    #[test]
    fn simultaneous_producers_cannot_overbook() {
        let n = AtomicUsize::new(0);
        let won = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..COUNT {
                        if reserve(&n) {
                            won.fetch_add(1, Relaxed);
                        }
                    }
                });
            }
        });
        assert_eq!(n.load(Relaxed), COUNT);
        assert_eq!(won.load(Relaxed) as u64 * super::super::ARENA, 128 << 20);
        assert!(!reserve(&n));
    }
}

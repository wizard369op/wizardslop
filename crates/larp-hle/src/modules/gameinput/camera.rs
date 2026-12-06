//! Raw mouse look: the mouse's counts turn the title's look cameras
//! directly, a fixed angle a count, as a PC game with raw input does. No
//! stick in between: no dead zone, no curve, no top speed, no ramp, no
//! smoothing. The mouse stops, the camera stops.
//!
//! The title reads no mouse (it asks its input API for pads and keyboards
//! only), so the turn goes in where the title makes its own from the right
//! stick: `apps/larp` hooks the function that fills a look camera's input
//! block each frame (`larp_game::hooks::LookInput`) and, when it returns,
//! adds what [`turn`] gives to the block's heading and pitch changes.
//!
//! The counts come from the raw mouse thread ([`add`]), so a frame turns by
//! every count up to the moment the title reads its look, not up to the
//! last poll. Each look block takes the counts since its own last frame
//! (two cameras can look in one frame, while one blends into the other).
//!
//! The camera takes the mouse only while it can be the camera's ([`poll`]):
//! the hook is placed, the controls ask for mouse look and raw look, the
//! pointer is held in the game's window (or an input script drives the
//! mouse), no menu of the layer takes the input, the title asked for its
//! look in the last [`LIVE_US`] and its weapon wheel is not open. Then the
//! poll gives the keyboard's pad a still mouse. Otherwise the mouse is the
//! right stick, as before (`keys::Look`): in menus, on the map, in the
//! weapon wheel, with raw look off, and on a build the hook does not know.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Radians a count at sensitivity 1: 0.086 degrees, a turn for 4,190
/// counts (13 cm at 800 counts an inch). Upstream larp's (41d8c5f), from
/// Darner's mouse camera.
pub const RADIANS_PER_COUNT: f32 = 0.0015;
/// The title asked for its look this recently (µs): it is in the world.
pub const LIVE_US: u64 = 100_000;
/// Look blocks remembered at once; the title has two look cameras.
const BLOCKS: usize = 4;

/// The hook is placed (`apps/larp`), with the title's weapon wheel check.
static WHEEL_CHECK: OnceLock<fn() -> bool> = OnceLock::new();
/// The controls ask for mouse look and raw look.
static RAW: AtomicBool = AtomicBool::new(true);
/// Radians a count (sensitivity times [`RADIANS_PER_COUNT`]), f32 bits.
static SCALE: AtomicU32 = AtomicU32::new(RADIANS_PER_COUNT.to_bits());
static INVERT: AtomicBool = AtomicBool::new(false);
/// The camera takes the mouse now ([`poll`]).
static LIVE: AtomicBool = AtomicBool::new(false);
/// [`LIVE`] has been true this run (logged once).
static TOOK: AtomicBool = AtomicBool::new(false);
/// Every count taken while [`LIVE`], right and down positive.
static TOTAL_X: AtomicI64 = AtomicI64::new(0);
static TOTAL_Y: AtomicI64 = AtomicI64::new(0);
/// When the title last asked for its look (µs, `super::now`; 0 never).
static LAST_LOOK: AtomicU64 = AtomicU64::new(0);
/// The weapon wheel was open at the title's last look.
static WHEEL: AtomicBool = AtomicBool::new(false);

/// What a look block has had: the totals it took last, when, and for the
/// report the heading and pitch its frames turned since the last line.
#[derive(Clone, Copy, Default)]
struct Seen {
    block: usize,
    x: i64,
    y: i64,
    at: u64,
    /// Radians: the title's own (the pad's stick), ours; counts given.
    title: (f32, f32),
    ours: (f32, f32),
    counts: (i64, i64),
    frames: u32,
    since: u64,
}

/// Only the title's look calls it (one thread a camera; a lock for two).
static SEEN: Mutex<[Seen; BLOCKS]> = Mutex::new([Seen {
    block: 0,
    x: 0,
    y: 0,
    at: 0,
    title: (0.0, 0.0),
    ours: (0.0, 0.0),
    counts: (0, 0),
    frames: 0,
    since: 0,
}; BLOCKS]);

/// The hook is in, with `wheel_open`: whether the title shows its weapon
/// wheel now (read on the title's look thread). `apps/larp` calls it once.
pub fn placed(wheel_open: fn() -> bool) {
    if WHEEL_CHECK.set(wheel_open).is_ok() {
        tracing::info!(
            raw = RAW.load(Ordering::Relaxed),
            radians_per_count = RADIANS_PER_COUNT,
            "raw mouse look: the title's look hook is in; the mouse turns its camera directly while raw look is on"
        );
    }
}

/// Whether the hook is in.
pub fn is_placed() -> bool {
    WHEEL_CHECK.get().is_some()
}

/// The controls in force (`keys::update`).
pub(super) fn set(mouse_look: bool, raw: bool, sensitivity: f32, invert: bool) {
    RAW.store(mouse_look && raw, Ordering::Relaxed);
    SCALE.store((sensitivity * RADIANS_PER_COUNT).to_bits(), Ordering::Relaxed);
    INVERT.store(invert, Ordering::Relaxed);
}

/// Whether the camera takes the mouse now (the last poll's word).
pub(super) fn live() -> bool {
    LIVE.load(Ordering::Relaxed)
}

/// Counts from the mouse (raw input), right and down positive; kept only
/// while the camera takes the mouse.
pub(super) fn add(dx: i32, dy: i32) {
    if LIVE.load(Ordering::Relaxed) {
        TOTAL_X.fetch_add(i64::from(dx), Ordering::Relaxed);
        TOTAL_Y.fetch_add(i64::from(dy), Ordering::Relaxed);
    }
}

/// The poll, at `now` (µs): `captured`, the mouse is the game's (the
/// pointer held in its window or a script's mouse, no menu of ours taking
/// the input). Whether the camera takes the mouse; if so, the stick gets
/// none of it.
pub(super) fn poll(captured: bool, now: u64) -> bool {
    let last = LAST_LOOK.load(Ordering::Relaxed);
    let live = is_placed()
        && RAW.load(Ordering::Relaxed)
        && captured
        && last != 0
        && now.saturating_sub(last) < LIVE_US
        && !WHEEL.load(Ordering::Relaxed);
    if LIVE.swap(live, Ordering::Relaxed) != live {
        if live && !TOOK.swap(true, Ordering::Relaxed) {
            tracing::info!("raw mouse look: the mouse turns the camera directly (the first time this run)");
        }
        tracing::debug!(live, "raw mouse look: the camera {} the mouse", if live { "takes" } else { "lets go of" });
    }
    live
}

/// One look of the title's, by the block at `block` (its address): `title`,
/// the heading and pitch changes the title made this frame of the pad's
/// stick, and `zoom_of`, the block's scale on them (the camera's own slowing
/// while aiming or through a scope; out of 0.02 to 2, 1). The heading and
/// pitch change to add, in radians (heading left positive, pitch up
/// positive), or `None` when the camera does not take the mouse or the
/// mouse did not move.
pub fn turn(block: usize, title: (f32, f32), zoom_of: (f32, f32)) -> Option<(f32, f32)> {
    // (0 is "never" here; the clock's first microsecond is 1)
    let now = super::now().max(1);
    LAST_LOOK.store(now, Ordering::Relaxed);
    let wheel = WHEEL_CHECK.get().is_some_and(|open| open());
    WHEEL.store(wheel, Ordering::Relaxed);
    let (x, y) = (TOTAL_X.load(Ordering::Relaxed), TOTAL_Y.load(Ordering::Relaxed));
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let i = seen.iter().position(|s| s.block == block).unwrap_or_else(|| {
        // A block not seen: in the slot looked by longest ago.
        (0..BLOCKS).min_by_key(|&i| seen[i].at).unwrap_or(0)
    });
    let s = &mut seen[i];
    if s.block != block {
        *s = Seen { block, since: now, ..Seen::default() };
    }
    // A block that did not look for a while starts from now: the counts
    // since are not its own (another camera's, or none's).
    let fresh = s.at != 0 && now.saturating_sub(s.at) < LIVE_US;
    let (dx, dy) = if fresh { (x - s.x, y - s.y) } else { (0, 0) };
    (s.x, s.y, s.at) = (x, y, now);
    let live = LIVE.load(Ordering::Relaxed) && !wheel;
    let ours = if live && (dx != 0 || dy != 0) {
        let scale = f32::from_bits(SCALE.load(Ordering::Relaxed));
        let zoom = |z: f32| if z.is_finite() && (0.02..=2.0).contains(&z) { z } else { 1.0 };
        let pitch = if INVERT.load(Ordering::Relaxed) { dy } else { -dy };
        Some((-(dx as f32) * scale * zoom(zoom_of.0), pitch as f32 * scale * zoom(zoom_of.1)))
    } else {
        None
    };
    report(s, title, ours, if live { (dx, dy) } else { (0, 0) }, now);
    ours
}

/// Sums a block's turns and logs them about once a second while it turns
/// (debug: what the stick and the mouse turned, for measuring the feel).
fn report(s: &mut Seen, title: (f32, f32), ours: Option<(f32, f32)>, counts: (i64, i64), now: u64) {
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    s.title = (s.title.0 + finite(title.0), s.title.1 + finite(title.1));
    if let Some((h, p)) = ours {
        s.ours = (s.ours.0 + h, s.ours.1 + p);
    }
    s.counts = (s.counts.0 + counts.0, s.counts.1 + counts.1);
    s.frames += 1;
    if s.since == 0 {
        s.since = now;
    }
    let span = now.saturating_sub(s.since);
    if span < 1_000_000 {
        return;
    }
    let moved = s.title.0 != 0.0 || s.title.1 != 0.0 || s.ours.0 != 0.0 || s.ours.1 != 0.0;
    if moved {
        tracing::debug!(
            block = format_args!("{:#x}", s.block),
            seconds = format_args!("{:.3}", span as f64 / 1e6),
            frames = s.frames,
            heading_stick = format_args!("{:.4}", s.title.0),
            pitch_stick = format_args!("{:.4}", s.title.1),
            heading_mouse = format_args!("{:.4}", s.ours.0),
            pitch_mouse = format_args!("{:.4}", s.ours.1),
            counts_x = s.counts.0,
            counts_y = s.counts.1,
            "raw mouse look: turned (radians)"
        );
    }
    (s.title, s.ours, s.counts, s.frames, s.since) = ((0.0, 0.0), (0.0, 0.0), (0, 0), 0, now);
}

/// A line for the settings menu: whether the mouse can turn the camera
/// directly in this run.
pub fn status() -> String {
    if !is_placed() {
        "This game build has no raw look: the mouse works as the right stick.".to_owned()
    } else if !RAW.load(Ordering::Relaxed) {
        "Off: the mouse works as the right stick.".to_owned()
    } else if LIVE.load(Ordering::Relaxed) {
        "The mouse turns the camera directly now.".to_owned()
    } else {
        "The mouse turns the camera directly in the world (as the stick in menus and wheels).".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test for the module's statics.
    #[test]
    fn counts_turn_each_block_once_and_only_while_live() {
        let _ = WHEEL_CHECK.set(|| false);
        set(true, true, 1.0, false);
        // The title has not looked yet: not live, counts dropped.
        assert!(!poll(true, super::super::now()));
        add(100, 0);
        assert_eq!(turn(0x1000, (0.0, 0.0), (1.0, 1.0)), None);
        assert!(poll(true, super::super::now()));
        // The first look of a block starts it; then its counts.
        assert_eq!(turn(0x1000, (0.0, 0.0), (1.0, 1.0)), None);
        add(100, -50);
        let (h, p) = turn(0x1000, (0.0, 0.0), (1.0, 1.0)).expect("a turn");
        assert!((h + 100.0 * RADIANS_PER_COUNT).abs() < 1e-6, "{h}");
        assert!((p - 50.0 * RADIANS_PER_COUNT).abs() < 1e-6, "{p}");
        // The second camera of the same frame gets the same counts.
        assert_eq!(turn(0x2000, (0.0, 0.0), (1.0, 1.0)), None);
        add(10, 0);
        let a = turn(0x1000, (0.0, 0.0), (1.0, 1.0)).expect("a turn").0;
        let b = turn(0x2000, (0.0, 0.0), (1.0, 1.0)).expect("a turn").0;
        assert_eq!(a, b);
        // Taken once: nothing more without motion.
        assert_eq!(turn(0x1000, (0.0, 0.0), (1.0, 1.0)), None);
        // Sensitivity and invert.
        set(true, true, 2.0, true);
        add(0, 10);
        let (_, p) = turn(0x1000, (0.0, 0.0), (1.0, 1.0)).expect("a turn");
        assert!((p - 20.0 * RADIANS_PER_COUNT).abs() < 1e-6, "{p}");
        // The block's zoom scale (sensitivity 2 and invert still); out of its
        // bounds, none.
        add(10, 0);
        let h = turn(0x1000, (0.0, 0.0), (0.5, f32::NAN)).expect("a turn").0;
        assert!((h + 10.0 * 2.0 * 0.5 * RADIANS_PER_COUNT).abs() < 1e-6, "{h}");
        add(0, -10);
        let p = turn(0x1000, (0.0, 0.0), (0.5, 9.0)).expect("a turn").1;
        assert!((p + 10.0 * 2.0 * RADIANS_PER_COUNT).abs() < 1e-6, "{p}");
        // Raw look off, or the pointer not ours: the stick's again.
        set(true, false, 1.0, false);
        assert!(!poll(true, super::super::now()));
        set(true, true, 1.0, false);
        assert!(!poll(false, super::super::now()));
        add(100, 0);
        assert_eq!(turn(0x1000, (0.0, 0.0), (1.0, 1.0)), None);
    }
}

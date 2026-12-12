//! `LARP_HEAP_STATS=1` (off unless `1`, read once): a line at the info
//! level every [`EVERY`] on the card memory the layer holds free and where,
//! for the long-session question of the frame study (11 Dec 2026, "separate
//! memory lead"): late in a 40-minute run the system's headroom fell to a
//! few hundred MB while the layer's heaps held GB free. Is that free space
//! where the next texture fits, and is the kept textures' cache dropped and
//! read again?
//!
//! What the line separates:
//! - the free space of all the layer's heaps on the card (`crate::hostmem`'s
//!   account); of it the streamed textures' heaps' (D3D12 Memory
//!   Allocator's, `crate::texheap`); and the rest, the layer's other heaps
//!   (`crate::heaps`);
//! - the streamed textures' heaps by pool: the textures on 64 KiB that are
//!   no targets ("large"), the targets, the textures placed on 4 KiB
//!   ("small"), and the heaps of one texture each (a texture larger than a
//!   heap). Of each pool: its heaps, its pieces, its free bytes, its free
//!   ranges and the largest of them, and whether one of its heaps is empty;
//! - the placements since the line before, by pool: how many and their
//!   bytes, the largest, how many came while the budget allowed no new heap
//!   (the use with one more heap past the target, `crate::cardmem::may_grow`)
//!   and how many of those found no room and had a heap made past the
//!   target all the same; placements that failed;
//! - the kept mip textures (`crate::mips`' store, a cache within the pieces
//!   taken): their bytes; changes answered from a shown texture, from a kept
//!   one, or not found; kept textures dropped for free space and their
//!   bytes, and completed insertions of names dropped before;
//! - the card's budget, its use, the target and the headroom, as the
//!   frame's last look had them (`crate::cardmem::held`: no look is made);
//! - each figure's change since the line before.
//!
//! What the figures are and are not:
//! - The largest free range is an upper bound of what one piece can take in
//!   the pool: a piece must also meet its alignment there.
//! - "An empty heap" is a free range of a whole heap. The allocator keeps
//!   at most one empty heap a pool and none while it is past its own budget
//!   (D3D12MemAlloc.cpp `BlockVector::Free`), so yes or no is the count.
//! - Refills are a lower bound: the dropped names are a table of [`RECENT`]
//!   slots, a later drop into a slot forgets the name before it, and a name
//!   counts at its first refill only. A name is the store's (a texture's
//!   file, index and first level), so a refill is that content read again.
//! - Not known here: which free range the next request asks of (its size
//!   is known only at its placement); what the system pages or moves (the
//!   use is the system's count of the card's memory in use).
//!
//! The cost. Off: one load of a flag set once, at each placement and at
//! each look in the store. On: a few atomic adds there, and every
//! [`EVERY`] a walk over the allocator's pools on this module's own thread,
//! each pool under its read lock (a placement in that pool waits; the line
//! says how long the walk took). The walk is the allocator's public
//! statistics (`Pool::CalculateStatistics`). Nothing of the allocator's is
//! changed, nor what is placed, kept or dropped.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::texheap::PoolFigures;

/// How often the line is written.
const EVERY: Duration = Duration::from_secs(30);

/// Whether the line is asked for (module comment), read once.
#[inline]
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| is_on(std::env::var_os("LARP_HEAP_STATS").as_deref()))
}

/// On with `1` alone.
fn is_on(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|v| v == "1")
}

// The pools, in `d3d12ma/shim.cpp` `Heaps::pools`' order, and the heaps of
// one texture.
const LARGE: usize = 0;
const TARGETS: usize = 1;
const SMALL: usize = 2;
const OWN: usize = 3;
const CLASSES: usize = 4;
const CLASS_NAMES: [&str; CLASSES] = [
    "large (no targets, on 64 KiB)",
    "render and depth targets",
    "small (on 4 KiB)",
    "a heap each (larger than a heap)",
];

/// The pool a placement went to, by the shim's `how` and whether the
/// texture is a target.
fn class_of(how: u32, target: bool) -> usize {
    if how & 3 == 2 {
        OWN
    } else if how & 4 != 0 {
        SMALL
    } else if target {
        TARGETS
    } else {
        LARGE
    }
}

// The placements by pool, since the start.
const PLACED: usize = 0;
const BYTES: usize = 1;
const NO_GROW: usize = 2;
const PAST_TARGET: usize = 3;
const REQUEST_COUNTS: usize = 4;
static REQUESTS: [[AtomicU64; REQUEST_COUNTS]; CLASSES] =
    [const { [const { AtomicU64::new(0) }; REQUEST_COUNTS] }; CLASSES];
/// The largest placement by pool since the line before (this module's
/// thread takes them).
static LARGEST: [AtomicU64; CLASSES] = [const { AtomicU64::new(0) }; CLASSES];
static NOT_PLACED: AtomicU64 = AtomicU64::new(0);

/// A texture was placed (`crate::texheap::texture`): `how` as the shim's
/// `larp_d3d12ma_texture` says it, `grow` whether its pool might make a
/// heap for it, `bytes` its piece.
pub(crate) fn placed(how: u32, target: bool, grow: bool, bytes: u64) {
    let class = class_of(how, target);
    let c = &REQUESTS[class];
    c[PLACED].fetch_add(1, Relaxed);
    c[BYTES].fetch_add(bytes, Relaxed);
    LARGEST[class].fetch_max(bytes, Relaxed);
    // A texture larger than a heap has a heap of its own whatever the
    // budget says.
    if !grow && class != OWN {
        c[NO_GROW].fetch_add(1, Relaxed);
        if how & 3 == 1 {
            c[PAST_TARGET].fetch_add(1, Relaxed);
        }
    }
}

/// A texture could not be placed (`crate::texheap::texture`).
pub(crate) fn not_placed() {
    NOT_PLACED.fetch_add(1, Relaxed);
}

// The kept textures' store, since the start.
const FROM_SHOWN: usize = 0;
const FROM_KEPT: usize = 1;
const NOT_FOUND: usize = 2;
const REFILLED: usize = 3;
const DROPPED: usize = 4;
const DROPPED_BYTES: usize = 5;
const STORE_COUNTS: usize = 6;
static STORE: [AtomicU64; STORE_COUNTS] = [const { AtomicU64::new(0) }; STORE_COUNTS];

/// A change was answered from the store (`crate::mips` `Store::find`):
/// from a kept texture, or from one a handle shows.
pub(crate) fn found(kept: bool) {
    STORE[if kept { FROM_KEPT } else { FROM_SHOWN }].fetch_add(1, Relaxed);
}

pub(crate) fn not_found() {
    STORE[NOT_FOUND].fetch_add(1, Relaxed);
}

/// A miss may fail to load or be superseded. Only a completed insertion
/// in the store counts as a refill.
pub(crate) fn inserted(key: u64) {
    if DROPPED_NAMES.take(key) {
        STORE[REFILLED].fetch_add(1, Relaxed);
    }
}

/// A kept texture of name `key` ([`name_key`]) and `bytes` was dropped
/// for free space (`crate::mips` `Store::drop_oldest`).
pub(crate) fn dropped(key: u64, bytes: u64) {
    STORE[DROPPED].fetch_add(1, Relaxed);
    STORE[DROPPED_BYTES].fetch_add(bytes, Relaxed);
    DROPPED_NAMES.note(key);
}

/// A store's name (its file's path hash, its index there, its first
/// level) as one number, never 0.
pub(crate) fn name_key(path: u32, index: u32, first: u32) -> u64 {
    // splitmix64's finish over the three.
    let mut x = (u64::from(path) << 32 | u64::from(index))
        ^ u64::from(first).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    x | 1
}

/// The slots of the table of dropped names.
const RECENT: usize = 4096;

/// Names dropped from the store, one a slot (module comment: a lower
/// bound). Atomics: no lock.
struct Recent([AtomicU64; RECENT]);

static DROPPED_NAMES: Recent = Recent::new();

impl Recent {
    const fn new() -> Recent {
        Recent([const { AtomicU64::new(0) }; RECENT])
    }

    fn slot(&self, key: u64) -> &AtomicU64 {
        &self.0[(key >> 40) as usize % RECENT]
    }

    /// `key` was dropped.
    fn note(&self, key: u64) {
        self.slot(key).store(key, Relaxed);
    }

    /// Whether `key` was dropped and is still in its slot; it leaves it.
    fn take(&self, key: u64) -> bool {
        self.slot(key)
            .compare_exchange(key, 0, Relaxed, Relaxed)
            .is_ok()
    }
}

/// The line's figures at one time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Snapshot {
    secs: u64,
    frame: u64,
    /// The card's budget, use and target (`None`: no figures).
    card: Option<[u64; 3]>,
    /// Free on the card in all the layer's heaps, and of it in the
    /// streamed textures' heaps.
    free: u64,
    streamed_free: u64,
    kept: u64,
    /// The pools' walk and all the allocator's heaps (count, bytes, pieces'
    /// bytes); `None` before the first texture.
    pools: Option<([PoolFigures; 3], [u64; 3])>,
    walk_us: u64,
    requests: [[u64; REQUEST_COUNTS]; CLASSES],
    /// Since the line before.
    largest: [u64; CLASSES],
    not_placed: u64,
    store: [u64; STORE_COUNTS],
}

impl Snapshot {
    /// The heaps of one texture: their count and bytes (all the
    /// allocator's less the pools').
    fn own_heaps(&self) -> Option<[u64; 2]> {
        let (pools, all) = self.pools?;
        Some([
            all[0].saturating_sub(pools.iter().map(|p| p.blocks).sum()),
            all[1].saturating_sub(pools.iter().map(|p| p.block_bytes).sum()),
        ])
    }
}

/// The figures now. Each reader alone, holding nothing: the account's
/// atomics and the allocator's budget lock, the handles' lock (the kept
/// bytes), the budget's look's lock, then each pool's lock in turn.
fn snapshot(start: Instant) -> Snapshot {
    let account = crate::hostmem::now();
    let kept = crate::mips::kept_bytes();
    let card = crate::cardmem::held().map(|f| [f.budget, f.used, f.target()]);
    let walk = crate::texheap::pool_walk();
    Snapshot {
        secs: start.elapsed().as_secs(),
        frame: crate::frame::current(),
        card,
        free: account.free[crate::hostmem::Place::Card as usize],
        streamed_free: account.streamed_free,
        kept,
        pools: walk.map(|(pools, all, _)| (pools, all)),
        walk_us: walk.map_or(0, |(_, _, took)| took.as_micros() as u64),
        requests: std::array::from_fn(|c| std::array::from_fn(|i| REQUESTS[c][i].load(Relaxed))),
        largest: std::array::from_fn(|c| LARGEST[c].swap(0, Relaxed)),
        not_placed: NOT_PLACED.load(Relaxed),
        store: std::array::from_fn(|i| STORE[i].load(Relaxed)),
    }
}

/// Starts the line's thread, once (`crate::hostmem::second`, with
/// [`on`]).
pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let start = Instant::now();
        match std::thread::Builder::new().name("larp heap stats".into()).spawn(move || run(start)) {
            Ok(_) => tracing::info!(
                "heap stats (LARP_HEAP_STATS=1): a line every {} s from a thread of its own on the free space of \
                 larp's heaps on the card by pool, the streamed textures' placements and the kept mip textures; \
                 each line walks the allocator's pools, one at a time under the pool's lock (a placement there \
                 waits; the line says for how long). Nothing placed, kept or dropped changes",
                EVERY.as_secs()
            ),
            Err(e) => tracing::warn!(error = %e, "heap stats (LARP_HEAP_STATS=1): no thread for the line: none is written"),
        }
    });
}

fn run(start: Instant) {
    let mut before: Option<Snapshot> = None;
    loop {
        std::thread::sleep(EVERY);
        let now = snapshot(start);
        tracing::info!("{}", line(before.as_ref(), &now));
        before = Some(now);
    }
}

fn mb(b: u64) -> u64 {
    b >> 20
}

/// `b` in MB with one decimal.
fn mb1(b: u64) -> String {
    format!("{:.1}", b as f64 / f64::from(1 << 20))
}

/// The change from `before` to `now` in MB, as " (+n MB)"; nothing for the
/// first line.
fn change_mb(now: u64, before: Option<u64>) -> String {
    before.map_or(String::new(), |b| {
        format!(" ({:+} MB)", (now as i64 - b as i64) / (1 << 20))
    })
}

/// The change from `before` to `now`, as " (+n)"; nothing for the first
/// line.
fn change(now: u64, before: Option<u64>) -> String {
    before.map_or(String::new(), |b| format!(" ({:+})", now as i64 - b as i64))
}

/// The line, from the figures of the line before (`None`: the first) and
/// now. Counts are since the line before (the start for the first);
/// figures in parentheses are changes since it.
fn line(before: Option<&Snapshot>, now: &Snapshot) -> String {
    let since = |now: u64, before: Option<u64>| now.saturating_sub(before.unwrap_or(0));
    let card = match now.card {
        Some([budget, used, target]) => format!(
            "in use {} of a budget of {}, headroom {}{}; target {}, the use {} it by {}",
            mb(used),
            mb(budget),
            mb(budget.saturating_sub(used)),
            change_mb(
                budget.saturating_sub(used),
                before
                    .and_then(|b| b.card)
                    .map(|[b, u, _]| b.saturating_sub(u))
            ),
            mb(target),
            if used > target { "over" } else { "under" },
            mb(used.abs_diff(target)),
        ),
        None => "the system has reported no figures yet".to_owned(),
    };
    let other_free = now.free.saturating_sub(now.streamed_free);
    let mut parts = vec![format!(
        "heap stats (LARP_HEAP_STATS) at {} s, frame {}; the card's memory, MB: {card}; free in larp's heaps on the \
         card {}{}: in the streamed textures' heaps {}{}, in larp's other heaps {}{}; kept mip textures {}{} (a cache \
         in the streamed textures' pieces, dropped for free space)",
        now.secs,
        now.frame,
        mb(now.free),
        change_mb(now.free, before.map(|b| b.free)),
        mb(now.streamed_free),
        change_mb(now.streamed_free, before.map(|b| b.streamed_free)),
        mb(other_free),
        change_mb(
            other_free,
            before.map(|b| b.free.saturating_sub(b.streamed_free))
        ),
        mb(now.kept),
        change_mb(now.kept, before.map(|b| b.kept)),
    )];
    let requests = |class: usize| {
        let r = |i: usize| since(now.requests[class][i], before.map(|b| b.requests[class][i]));
        let mut s = format!(
            "placed {} ({} MB), the largest {} MB",
            r(PLACED),
            mb1(r(BYTES)),
            mb1(now.largest[class])
        );
        if class != OWN {
            s += &format!(
                ", {} with no new heap allowed (the use with one more heap past the target), {} of them in a heap \
                 made past the target",
                r(NO_GROW),
                r(PAST_TARGET)
            );
        }
        s
    };
    match now.pools {
        Some((pools, _)) => {
            let before_pools = before.and_then(|b| b.pools).map(|(p, _)| p);
            for (class, p) in pools.iter().enumerate() {
                let b = before_pools.map(|b| b[class]);
                let free = p.block_bytes.saturating_sub(p.piece_bytes);
                parts.push(format!(
                    "{}: {} heaps{} of {} MB, {} pieces of {} MB (the largest {} MB), free {} MB{} in {} ranges \
                     (the largest {} MB), an empty heap {}; {}",
                    CLASS_NAMES[class],
                    p.blocks,
                    change(p.blocks, b.map(|b| b.blocks)),
                    mb(p.block_bytes),
                    p.pieces,
                    mb(p.piece_bytes),
                    mb1(p.largest_piece),
                    mb(free),
                    change_mb(free, b.map(|b| b.block_bytes.saturating_sub(b.piece_bytes))),
                    p.free_ranges,
                    mb1(p.largest_free),
                    if p.largest_free >= crate::texheap::BLOCK { "yes" } else { "no" },
                    requests(class),
                ));
            }
            let [count, bytes] = now.own_heaps().unwrap_or_default();
            let before_own = before.and_then(Snapshot::own_heaps);
            parts.push(format!(
                "{}: {count} heaps{} of {} MB; {}",
                CLASS_NAMES[OWN],
                change(count, before_own.map(|o| o[0])),
                mb(bytes),
                requests(OWN)
            ));
        }
        None => parts.push("the streamed textures' heaps: none yet (no texture placed)".to_owned()),
    }
    let s = |i: usize| since(now.store[i], before.map(|b| b.store[i]));
    parts.push(format!(
        "placements failed {}; the kept textures' store: changes answered from a shown texture {}, from a kept one {}, \
         not found {}, completed refills of dropped names at least {}; kept textures dropped {} ({} MB); the \
         pools' walk took {:.3} ms",
        since(now.not_placed, before.map(|b| b.not_placed)),
        s(FROM_SHOWN),
        s(FROM_KEPT),
        s(NOT_FOUND),
        s(REFILLED),
        s(DROPPED),
        mb1(s(DROPPED_BYTES)),
        now.walk_us as f64 / 1e3,
    ));
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_with_one_alone() {
        assert!(is_on(Some("1".as_ref())));
        for off in [
            None,
            Some(""),
            Some("0"),
            Some("on"),
            Some("true"),
            Some(" 1"),
        ] {
            assert!(!is_on(off.map(std::ffi::OsStr::new)), "{off:?}");
        }
    }

    #[test]
    fn a_placement_is_of_the_pool_the_shim_placed_it_in() {
        assert_eq!(class_of(0, false), LARGE);
        assert_eq!(class_of(1, false), LARGE);
        assert_eq!(class_of(0, true), TARGETS);
        assert_eq!(class_of(1, true), TARGETS);
        assert_eq!(class_of(4, false), SMALL);
        assert_eq!(class_of(5, false), SMALL);
        assert_eq!(class_of(2, false), OWN);
        assert_eq!(class_of(2, true), OWN);
        assert_eq!(class_of(6, false), OWN);
    }

    #[test]
    fn names_are_never_zero_and_tell_their_parts_apart() {
        let keys = [
            name_key(0, 0, 0),
            name_key(1, 0, 0),
            name_key(0, 1, 0),
            name_key(0, 0, 1),
            name_key(1, 2, 3),
        ];
        for (i, k) in keys.iter().enumerate() {
            assert_ne!(*k, 0);
            for other in &keys[i + 1..] {
                assert_ne!(k, other);
            }
        }
        assert_eq!(name_key(7, 8, 9), name_key(7, 8, 9));
    }

    #[test]
    fn a_dropped_name_is_a_refill_once_and_a_later_drop_in_its_slot_forgets_it() {
        let recent = Recent::new();
        let a = name_key(10, 20, 0);
        assert!(!recent.take(a), "never dropped");
        recent.note(a);
        assert!(recent.take(a));
        assert!(!recent.take(a), "counted at its first refill only");
        // Another name in the same slot takes it over: the first is
        // forgotten (a lower bound).
        recent.note(a);
        let same_slot = (0u32..)
            .map(|i| name_key(i, 1, 1))
            .find(|&k| k != a && (k >> 40) % RECENT as u64 == (a >> 40) % RECENT as u64)
            .unwrap();
        recent.note(same_slot);
        assert!(!recent.take(a));
        assert!(recent.take(same_slot));
    }

    fn pool(blocks: u64, pieces_mb: u64, largest_free_mb: u64) -> PoolFigures {
        PoolFigures {
            blocks,
            pieces: pieces_mb,
            block_bytes: blocks * (64 << 20),
            piece_bytes: pieces_mb << 20,
            free_ranges: 3,
            largest_free: largest_free_mb << 20,
            largest_piece: 1 << 20,
        }
    }

    fn snapshot_at(secs: u64, large: PoolFigures) -> Snapshot {
        let pools = [large, pool(2, 100, 10), pool(1, 20, 44)];
        let pooled: u64 = pools.iter().map(|p| p.block_bytes).sum();
        Snapshot {
            secs,
            frame: secs * 60,
            card: Some([16_000 << 20, 15_600 << 20, 15_000 << 20]),
            free: 3_000 << 20,
            streamed_free: 2_500 << 20,
            kept: 400 << 20,
            pools: Some((
                pools,
                [
                    pools.iter().map(|p| p.blocks).sum::<u64>() + 2,
                    pooled + (200 << 20),
                    0,
                ],
            )),
            walk_us: 1_250,
            ..Snapshot::default()
        }
    }

    #[test]
    fn the_first_line_has_figures_and_no_changes() {
        let now = snapshot_at(30, pool(10, 300, 64));
        let line = line(None, &now);
        assert!(
            line.starts_with("heap stats (LARP_HEAP_STATS) at 30 s, frame 1800;"),
            "{line}"
        );
        assert!(line.contains("in use 15600 of a budget of 16000, headroom 400; target 15000, the use over it by 600"), "{line}");
        assert!(line.contains("free in larp's heaps on the card 3000: in the streamed textures' heaps 2500, in larp's other heaps 500"), "{line}");
        assert!(line.contains("large (no targets, on 64 KiB): 10 heaps of 640 MB, 300 pieces of 300 MB (the largest 1.0 MB), free 340 MB in 3 ranges (the largest 64.0 MB), an empty heap yes"), "{line}");
        assert!(
            line.contains("render and depth targets: 2 heaps of 128 MB"),
            "{line}"
        );
        assert!(line.contains("an empty heap no"), "{line}");
        assert!(
            line.contains("a heap each (larger than a heap): 2 heaps of 200 MB"),
            "{line}"
        );
        assert!(line.contains("the pools' walk took 1.250 ms"), "{line}");
        assert!(
            !line.contains("(+") && !line.contains("(-"),
            "no changes on the first line: {line}"
        );
    }

    #[test]
    fn a_later_line_says_changes_and_counts_since_the_line_before() {
        let mut before = snapshot_at(30, pool(10, 300, 64));
        before.requests[LARGE] = [100, 100 << 20, 5, 1];
        before.store = [10, 20, 30, 1, 40, 80 << 20];
        let mut now = snapshot_at(60, pool(12, 700, 2));
        now.card = Some([16_000 << 20, 15_900 << 20, 15_000 << 20]);
        now.free = 2_000 << 20;
        now.streamed_free = 1_700 << 20;
        now.kept = 100 << 20;
        now.requests[LARGE] = [150, 160 << 20, 25, 4];
        now.largest[LARGE] = 3 << 20;
        now.store = [15, 22, 70, 9, 90, 200 << 20];
        now.not_placed = 2;
        let line = line(Some(&before), &now);
        assert!(line.contains("headroom 100 (-300 MB)"), "{line}");
        assert!(line.contains("on the card 2000 (-1000 MB): in the streamed textures' heaps 1700 (-800 MB), in larp's other heaps 300 (-200 MB)"), "{line}");
        assert!(line.contains("kept mip textures 100 (-300 MB)"), "{line}");
        assert!(line.contains("12 heaps (+2) of 768 MB, 700 pieces of 700 MB (the largest 1.0 MB), free 68 MB (-272 MB) in 3 ranges (the largest 2.0 MB), an empty heap no"), "{line}");
        assert!(line.contains("placed 50 (60.0 MB), the largest 3.0 MB, 20 with no new heap allowed (the use with one more heap past the target), 3 of them in a heap made past the target"), "{line}");
        assert!(
            line.contains("a heap each (larger than a heap): 2 heaps (+0) of 200 MB"),
            "{line}"
        );
        assert!(line.contains("placements failed 2"), "{line}");
        assert!(line.contains("from a shown texture 5, from a kept one 2, not found 40, completed refills of dropped names at least 8; kept textures dropped 50 (120.0 MB)"), "{line}");
    }

    #[test]
    fn before_any_texture_and_any_look_the_line_says_so() {
        let line = line(None, &Snapshot::default());
        assert!(
            line.contains("the system has reported no figures yet"),
            "{line}"
        );
        assert!(
            line.contains("the streamed textures' heaps: none yet (no texture placed)"),
            "{line}"
        );
    }

    #[test]
    fn the_shims_figures_are_seven_words() {
        // `d3d12ma/shim.cpp` `LarpPoolFigures`: seven UINT64, no padding.
        assert_eq!(std::mem::size_of::<PoolFigures>(), 7 * 8);
        assert_eq!(std::mem::align_of::<PoolFigures>(), 8);
    }
}

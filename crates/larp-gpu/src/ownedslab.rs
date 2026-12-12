//! Host copies of memory the GPU owns outside the title's alias pool
//! (`crate::shadow`'s owned copies), placed in heaps shared by many.
//!
//! Each such copy was a committed buffer of its own. Making one is a call
//! into the kernel, 1 to 3 ms on an RTX 5060, on the title's render thread
//! that binds the view asking for it. A frame reset made about 210 of them
//! in one frame (190 to 370 ms of the reset's stall), and the world's entry
//! 2,320 (640 ms). Placing a buffer in a heap made already takes
//! microseconds.
//!
//! A copy is placed at the next free offset of the heap made last, and a
//! range is never placed twice: a heap is zeroed when it is made, so a copy
//! starts with zeroed bytes, as a committed buffer did. When a copy does not
//! fit, a new heap is made and the last one is let go here: each placed copy
//! holds its heap (`crate::poolheap::hold`), so a heap goes with the last
//! copy in it, after the card is done with that copy. A copy larger than
//! [`LARGEST`] is committed as before, and so is one whose heap or placement
//! the host refuses.
//!
//! **What heaps keep.** A copy that lives on keeps its whole heap, with the
//! ranges of copies gone before it. So the bytes of the copies alive
//! (`Counts::live`) and of the heaps they keep (`Counts::kept`) are
//! counted, and a heap is made only while the heaps kept, with it, stay
//! within twice the copies alive and [`SLACK`] ([`may_grow`]). Past that a
//! copy is committed on its own until copies are let go. So the heaps
//! kept never pass twice the most bytes of copies alive at once, the slack
//! and the heap being filled; a committed buffer each kept the bytes alive.
//!
//! The original pool counts heaps until the last copy and allocator
//! reference go away. The experimental `crate::copyslab` pools also hold
//! the book in a host memory tag until the driver releases the heap.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, ID3D12Heap,
};

/// The bytes of a heap.
pub(crate) const HEAP: u64 = 16 << 20;
/// The largest copy placed: one heap holds 16 of them at least.
const LARGEST: u64 = 1 << 20;
/// A buffer's placement alignment.
pub(crate) const ALIGN: u64 = 1 << 16;
/// What the heaps kept may hold past twice the copies alive.
const SLACK: u64 = 64 << 20;

/// What a set of slabs places and how much it may keep.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rules {
    /// The fewest and most bytes of a copy placed, on [`ALIGN`]: another
    /// is committed on its own.
    pub(crate) least: u64,
    pub(crate) most: u64,
    /// What the heaps kept may hold past twice the copies alive.
    pub(crate) slack: u64,
    /// The most bytes of heaps kept at once, however many copies are alive.
    pub(crate) cap: u64,
    /// After a heap that could not be made, how many asks are committed on
    /// their own before a heap is tried again (0: tried at the next ask).
    pub(crate) rest: u32,
}

/// The rules of the copies of memory the GPU owns (`crate::shadow`
/// `owned_copy`): any size up to [`LARGEST`], kept within twice the copies
/// alive and [`SLACK`], a heap tried again at each ask.
const OWNED: Rules = Rules {
    least: 1,
    most: LARGEST,
    slack: SLACK,
    cap: u64::MAX,
    rest: 0,
};

/// What [`Counts::asks`] counts, by its index.
pub(crate) mod ask {
    /// Copies placed.
    pub(crate) const PLACED: usize = 0;
    /// Heaps made.
    pub(crate) const HEAPS: usize = 1;
    /// Copies committed on their own: a size the rules leave out.
    pub(crate) const SIZE: usize = 2;
    /// Copies committed on their own: the heaps kept at their bound.
    pub(crate) const BOUND: usize = 3;
    /// Copies committed on their own: their heap could not be made.
    pub(crate) const UNMADE: usize = 4;
    /// Copies committed on their own while resting after that ([`Rules::rest`]).
    pub(crate) const RESTING: usize = 5;
    pub(crate) const COUNT: usize = 6;
}

/// The bytes of copies placed and alive, and of the heaps that hold them
/// (with the one placed in now); and what became of the asks ([`ask`]).
#[derive(Default)]
pub(crate) struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
    asks: Option<[AtomicU64; ask::COUNT]>,
}

impl Counts {
    pub(crate) const fn new() -> Counts {
        Counts {
            live: AtomicU64::new(0),
            kept: AtomicU64::new(0),
            asks: Some([const { AtomicU64::new(0) }; ask::COUNT]),
        }
    }

    /// The bytes of copies placed and alive.
    pub(crate) fn live(&self) -> u64 {
        self.live.load(Relaxed)
    }

    /// The bytes of heaps kept (with the one placed in now).
    pub(crate) fn kept(&self) -> u64 {
        self.kept.load(Relaxed)
    }

    /// What became of the asks, by [`ask`]'s indices.
    pub(crate) fn asks(&self) -> [u64; ask::COUNT] {
        self.asks.as_ref().map_or([0; ask::COUNT], |a| std::array::from_fn(|i| a[i].load(Relaxed)))
    }

    pub(crate) fn count(&self, what: usize) {
        if let Some(a) = &self.asks {
            a[what].fetch_add(1, Relaxed);
        }
    }
}

// Only the experimental pools need a breakdown of placement outcomes.
static COUNTS: Counts = Counts { asks: None, ..Counts::new() };

/// A heap's share of `Counts::kept`, given back when the last copy in it
/// and the heap's turn as the one placed in are over.
pub(crate) struct Book {
    counts: &'static Counts,
}

impl Drop for Book {
    fn drop(&mut self) {
        self.counts.kept.fetch_sub(HEAP, Relaxed);
    }
}

/// A copy's place: kept with the copy, it counts the copy's bytes as alive
/// and its heap as kept until the copy is let go.
pub(crate) struct Placed {
    book: Arc<Book>,
    bytes: u64,
}

impl Drop for Placed {
    fn drop(&mut self) {
        self.book.counts.live.fetch_sub(self.bytes, Relaxed);
    }
}

/// Where in a heap whose next free offset is `next` a buffer of `size`
/// bytes goes (the offset, and the next free one after it); `None` if it
/// does not fit.
fn fit(next: u64, size: u64) -> Option<(u64, u64)> {
    let at = next.checked_next_multiple_of(ALIGN)?;
    let end = at.checked_add(size.checked_next_multiple_of(ALIGN)?)?;
    (end <= HEAP).then_some((at, end))
}

/// Whether one more heap may be made for a copy of `size` bytes, with
/// `live` bytes of copies alive and `kept` bytes of heaps kept, by `rules`.
fn may_grow(rules: &Rules, live: u64, kept: u64, size: u64) -> bool {
    let grown = kept.saturating_add(HEAP);
    grown <= rules.cap
        && grown
            <= live
                .saturating_add(size)
                .saturating_mul(2)
                .saturating_add(rules.slack)
}

/// The heap placed in now, and its next free offset.
struct Now<H> {
    heap: H,
    next: u64,
    book: Arc<Book>,
}

/// The heaps copies are placed in, of `H` (a host heap; a stand-in in the
/// tests).
pub(crate) struct Slabs<H> {
    counts: &'static Counts,
    rules: Rules,
    cursor: Mutex<Cursor<H>>,
    // Only a request that cannot use the current heap waits here. Take
    // this without the cursor lock, then check for room again.
    refill: Mutex<()>,
}

struct Cursor<H> {
    now: Option<Now<H>>,
    /// Asks left to commit on their own before a heap is tried again.
    resting: u32,
    disabled: bool,
}

impl<H: Clone> Now<H> {
    fn take(&mut self, bytes: u64) -> Option<(H, u64, Placed)> {
        let (at, end) = fit(self.next, bytes)?;
        self.next = end;
        self.book.counts.live.fetch_add(bytes, Relaxed);
        self.book.counts.count(ask::PLACED);
        Some((self.heap.clone(), at, Placed { book: self.book.clone(), bytes }))
    }
}

impl<H: Clone> Slabs<H> {
    pub(crate) const fn new(counts: &'static Counts, rules: Rules) -> Slabs<H> {
        Slabs {
            counts,
            rules,
            cursor: Mutex::new(Cursor { now: None, resting: 0, disabled: false }),
            refill: Mutex::new(()),
        }
    }

    fn cursor(&self) -> std::sync::MutexGuard<'_, Cursor<H>> {
        self.cursor.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Retire only the heap that failed unless its first placement failed,
    /// which disables the pool. Return true on the first such failure.
    pub(crate) fn failed(&self, heap: &H, first: bool) -> bool
    where
        H: PartialEq,
    {
        let mut cursor = self.cursor();
        let disabled = first && !cursor.disabled;
        cursor.disabled |= first;
        if disabled || cursor.now.as_ref().is_some_and(|n| &n.heap == heap) {
            cursor.resting = self.rules.rest;
            let retired = cursor.now.take();
            drop(cursor);
            drop(retired);
        }
        disabled
    }

    /// A fresh offset, or `None` to commit a separate buffer.
    pub(crate) fn place(&self, size: u64, make: impl FnOnce() -> Option<H>) -> Option<(H, u64, Placed)> {
        self.place_tracked(size, |_| make())
    }

    /// A heap can outlive the last Shadow if a host list still holds a
    /// resource. The heap's own destruction tag can retain this book too.
    pub(crate) fn place_tracked(
        &self,
        size: u64,
        make: impl FnOnce(&Arc<Book>) -> Option<H>,
    ) -> Option<(H, u64, Placed)> {
        let counts = self.counts;
        let Some(bytes) = size.checked_next_multiple_of(ALIGN) else {
            counts.count(ask::SIZE);
            return None;
        };
        if size == 0 || bytes < self.rules.least || bytes > self.rules.most || bytes > HEAP {
            counts.count(ask::SIZE);
            return None;
        }

        // Only one worker makes a heap per pool. During CreateHeap, a
        // smaller request can still use the tail of the previous heap.
        let mut refill = None;
        let mut cursor = loop {
            let mut cursor = self.cursor();
            if cursor.disabled || cursor.resting > 0 {
                cursor.resting = cursor.resting.saturating_sub(1);
                counts.count(ask::RESTING);
                return None;
            }
            if let Some(place) = cursor.now.as_mut().and_then(|n| n.take(bytes)) {
                return Some(place);
            }
            if refill.is_some() {
                break cursor;
            }
            drop(cursor);
            refill = Some(self.refill.lock().unwrap_or_else(|e| e.into_inner()));
        };
        // Release a spent heap before checking the cap. A live heap
        // with usable space stays available even if growth is refused.
        let retired = if cursor.now.as_ref().is_some_and(|n| {
            n.next == HEAP || Arc::strong_count(&n.book) == 1
        }) {
            cursor.now.take()
        } else {
            None
        };
        drop(cursor);
        drop(retired);
        if !may_grow(&self.rules, counts.live(), counts.kept(), bytes) {
            counts.count(ask::BOUND);
            return None;
        }
        counts.kept.fetch_add(HEAP, Relaxed);
        let book = Arc::new(Book { counts });
        let Some(heap) = make(&book) else {
            self.cursor().resting = self.rules.rest;
            counts.count(ask::UNMADE);
            return None;
        };
        counts.count(ask::HEAPS);
        let mut cursor = self.cursor();
        // A concurrent first placement in the old heap may have failed.
        if cursor.disabled {
            counts.count(ask::RESTING);
            return None;
        }
        let mut next = Now { heap, next: 0, book };
        let place = next.take(bytes);
        let retired = cursor.now.replace(next);
        drop(cursor);
        drop(refill);
        drop(retired);
        place
    }
}

static SLABS: Slabs<ID3D12Heap> = Slabs::new(&COUNTS, OWNED);

/// A heap and an offset in it, never placed before, for a buffer of
/// `size` bytes, and the place to keep with the copy; `None` for a copy to
/// commit on its own.
pub(crate) fn place(size: u64) -> Option<(ID3D12Heap, u64, Placed)> {
    SLABS.place(size, make)
}

fn make() -> Option<ID3D12Heap> {
    let host = crate::host::host()?;
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(error = ?made.err(), "host copies: no heap to place them in: each is made on its own (said once)")
        });
        return None;
    };
    crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
    crate::host::name(&heap, || "host copies of memory the GPU owns".to_owned());
    tracing::debug!(
        live_mb = COUNTS.live.load(Relaxed) >> 20,
        kept_mb = COUNTS.kept.load(Relaxed) >> 20,
        "host copies: a heap made for copies of memory the GPU owns"
    );
    Some(heap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts() -> &'static Counts {
        Box::leak(Box::default())
    }

    #[test]
    fn copies_are_placed_one_after_another_on_64_kib() {
        assert_eq!(fit(0, 1), Some((0, ALIGN)));
        assert_eq!(fit(ALIGN, 3 * ALIGN), Some((ALIGN, 4 * ALIGN)));
        assert_eq!(fit(ALIGN + 1, ALIGN), Some((2 * ALIGN, 3 * ALIGN)));
    }

    #[test]
    fn a_copy_that_does_not_fit_asks_for_a_new_heap() {
        assert_eq!(fit(HEAP - ALIGN, ALIGN), Some((HEAP - ALIGN, HEAP)));
        assert_eq!(fit(HEAP - ALIGN, ALIGN + 1), None);
        assert_eq!(fit(HEAP, 1), None);
        assert_eq!(fit(u64::MAX - 1, ALIGN), None);
    }

    #[test]
    fn the_largest_copy_fits_a_fresh_heap_many_times() {
        const { assert!(LARGEST <= HEAP / 16) };
        assert_eq!(fit(0, LARGEST), Some((0, LARGEST)));
    }

    #[test]
    fn copies_and_heaps_are_counted_until_let_go() {
        let c = counts();
        let slabs = Slabs::<u32>::new(c, OWNED);
        let a = slabs.place(1, || Some(1)).unwrap();
        let b = slabs.place(ALIGN + 1, || unreachable!()).unwrap();
        assert_eq!((a.0, a.1, b.0, b.1), (1, 0, 1, ALIGN));
        assert_eq!(
            (c.live.load(Relaxed), c.kept.load(Relaxed)),
            (3 * ALIGN, HEAP)
        );
        assert!(slabs.place(LARGEST + 1, || unreachable!()).is_none());
        drop((a, b));
        assert_eq!(c.live.load(Relaxed), 0);
        // The heap placed in now is still kept.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        drop(slabs);
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// Leave one slot free and pin the heap with one live placement.
    fn almost_full(slabs: &Slabs<u32>) -> Placed {
        let (_, _, pin) = slabs.place(ALIGN, || Some(1)).unwrap();
        for _ in 1..HEAP / ALIGN - 1 {
            drop(slabs.place(ALIGN, || unreachable!()).unwrap());
        }
        pin
    }

    #[test]
    fn a_shorter_copy_can_use_the_tail_during_refill() {
        let c = counts();
        let slabs = Slabs::new(c, OWNED);
        let pin = almost_full(&slabs);
        let next = slabs.place(2 * ALIGN, || {
            assert!(slabs.cursor.try_lock().is_ok());
            assert!(slabs.refill.try_lock().is_err());
            let tail = slabs.place(ALIGN, || unreachable!()).unwrap();
            assert_eq!((tail.0, tail.1), (1, HEAP - ALIGN));
            Some(2)
        }).unwrap();
        assert_eq!((next.0, next.1), (2, 0));
        assert_eq!((c.live(), c.kept()), (3 * ALIGN, 2 * HEAP));
        drop((pin, next, slabs));
        assert_eq!((c.live(), c.kept()), (0, 0));
    }

    #[test]
    fn a_capped_refill_keeps_the_tail_and_releases_a_spent_heap() {
        let c = counts();
        let slabs = Slabs::new(c, Rules { cap: HEAP, ..OWNED });
        let pin = almost_full(&slabs);
        assert!(slabs.place(2 * ALIGN, || unreachable!()).is_none());
        let tail = slabs.place(ALIGN, || unreachable!()).unwrap();
        assert_eq!((tail.0, tail.1), (1, HEAP - ALIGN));
        drop((pin, tail));
        let fresh = slabs.place(2 * ALIGN, || Some(2)).unwrap();
        assert_eq!((fresh.0, fresh.1, c.kept()), (2, 0, HEAP));
    }

    #[test]
    fn disabling_a_pool_during_refill_does_not_install_another_heap() {
        let c = counts();
        let slabs = Slabs::new(c, OWNED);
        let pin = almost_full(&slabs);
        let next = slabs.place(2 * ALIGN, || {
            assert!(slabs.failed(&1, true));
            Some(2)
        });
        assert!(next.is_none());
        assert!(!slabs.failed(&1, true));
        assert!(slabs.place(ALIGN, || unreachable!()).is_none());
        drop(pin);
        assert_eq!((c.live(), c.kept()), (0, 0));
    }

    /// Places 200,000 copies of 64 KiB, the `n`th let go `life(n)` copies
    /// later (never for `None`), and checks after each that the heaps kept
    /// stay within twice the most copies alive so far, the slack and the
    /// heap being filled. Returns the copies placed, those left to commit,
    /// and the bytes of copies alive and of heaps kept at the end.
    fn churn(life: impl Fn(u32) -> Option<u32>) -> (u32, u32, u64, u64) {
        let c = counts();
        let slabs = Slabs::<u32>::new(c, OWNED);
        let mut alive: std::collections::BTreeMap<u32, Vec<Placed>> = Default::default();
        let mut forever = Vec::new();
        let (mut placed, mut committed, mut most) = (0, 0, 0);
        for n in 0..200_000u32 {
            alive.remove(&n);
            match slabs.place(ALIGN, || Some(n)) {
                Some((_, _, p)) => {
                    placed += 1;
                    match life(n) {
                        Some(l) => alive.entry(n + l.max(1)).or_default().push(p),
                        None => forever.push(p),
                    }
                }
                None => committed += 1,
            }
            let (live, kept) = (c.live.load(Relaxed), c.kept.load(Relaxed));
            most = most.max(live);
            assert!(
                kept <= 2 * most + SLACK + HEAP,
                "kept {kept} most alive {most} at {n}"
            );
        }
        (
            placed,
            committed,
            c.live.load(Relaxed),
            c.kept.load(Relaxed),
        )
    }

    /// Copies let go after a few hundred others, as a frame's are: all are
    /// placed.
    #[test]
    fn short_lived_copies_are_all_placed() {
        let (placed, committed, _, kept) = churn(|n| Some(200 + n % 300));
        assert_eq!((placed, committed), (200_000, 0));
        // The copies of about two heaps alive at the end.
        assert!(kept <= 3 * HEAP, "kept {kept}");
    }

    /// Lifetimes from one copy to about 100,000, spread: the heaps kept stay
    /// within the bound, and every copy is placed or committed.
    #[test]
    fn staggered_lifetimes_stay_within_the_bound() {
        let (placed, committed, _, _) = churn(|n| Some(n.wrapping_mul(2_654_435_761) % 100_000));
        assert_eq!(placed + committed, 200_000);
    }

    /// One copy in seven kept for good pins every heap: past the bound the
    /// rest are committed on their own, and the heaps kept stay within it.
    #[test]
    fn copies_kept_for_good_fall_back_to_their_own_buffers() {
        let (placed, committed, _, _) = churn(|n| (n % 7 != 0).then_some(300));
        assert!(
            placed > 0 && committed > 0,
            "placed {placed} committed {committed}"
        );
    }
}

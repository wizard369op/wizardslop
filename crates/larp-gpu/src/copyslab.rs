//! Independent experiments for small buffers. `LARP_COPY_SLAB` places
//! 64 KiB host copies in shared heaps using `crate::ownedslab`.
//!
//! Two paths of `crate::shadow` commit a buffer per copy: a buffer
//! object's copy (`Shadow::uploaded_copy`, a buffer in the card's memory)
//! and a title buffer's mirrored copy (`mirrored`, a buffer in the PC's
//! memory that the CPU maps, write-back). Some long frames coincide with
//! bursts of 64 KiB buffers. Test each caller independently.
//!
//! `LARP_COPY_SLAB` (read once, at the first such copy):
//! - `card`: buffer objects' copies of 64 KiB are placed in heaps in the
//!   card's memory ([`Kind::Card`]);
//! - `mapped`: mirrored copies of 64 KiB are placed in heaps in the PC's
//!   memory, write-back, that the CPU maps ([`Kind::Mapped`]);
//! - `both`: both.
//!
//! `LARP_LIST_BUDGET_POOL=1` gives command lists their own two pools.
//! Their 256-byte buffers keep the original width and take one fresh
//! aligned slot apiece. A list can outlive many transient copies.
//!
//! `LARP_LOAD_SLAB` adds separate, bounded pools for medium uploads and
//! the small scratch buffer a list takes first. These are opt-in only.
//! The new pools never consume space in the existing ones.
//!
//! The default of `LARP_COPY_SLAB` is `both` on tested adapters with enough
//! free memory and off elsewhere. An explicit empty or unrecognized value,
//! including `off`, restores committed buffers for both 64 KiB paths.
//!
//! Each kind has slabs of its own (`crate::ownedslab::Slabs`, under its own
//! [`Rules`]): a copy takes a range of its heap never placed before, so it
//! starts zeroed as a committed buffer did; the buffer has the committed
//! one's description, state and size, and holds its heap (host private
//! data) until the host destroys it, after the last list holding its copy.
//! Ranges are never placed again. A buffer is committed as before when
//! it falls outside the pool's size range or the pool reaches its limit
//! (twice live bytes plus slack, subject to a cap). Card heaps must also
//! pass `crate::cardmem::may_place`. Any failure to make, hold or map a
//! resource falls back to a committed buffer. After a heap failure, that
//! pool waits for its configured number of requests before trying again.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_CPU_PAGE_PROPERTY_WRITE_BACK, D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_CUSTOM, D3D12_HEAP_TYPE_DEFAULT, D3D12_MEMORY_POOL_L0,
    D3D12_HEAP_TYPE_GPU_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON, ID3D12Heap, ID3D12Resource,
};

use crate::ownedslab::{ALIGN, Counts, HEAP, Placed, Rules, Slabs, ask};

/// Original copy pools take the smallest aligned buffers only.
const SLOT: u64 = ALIGN;
/// What the heaps kept of a kind may hold past twice its copies alive.
const SLACK: u64 = 32 << 20;
/// The most bytes of heaps kept for buffer objects' copies in the card's
/// memory.
const CARD_CAP: u64 = 256 << 20;
/// The most bytes of heaps kept for mirrored copies in the PC's memory.
const MAPPED_CAP: u64 = 128 << 20;
pub(crate) const LIST_BYTES: u64 = 256;
const LIST_CAP: u64 = 64 << 20;
const MEDIUM: Rules = Rules {
    least: 2 * ALIGN,
    most: 2 << 20,
    cap: 4 * HEAP,
    rest: 32,
    slack: HEAP,
};
const SCRATCH: Rules = Rules {
    least: crate::host::SCRATCH_FIRST,
    most: crate::host::SCRATCH_FIRST,
    cap: 3 * HEAP,
    rest: (HEAP / crate::host::SCRATCH_FIRST) as u32,
    slack: HEAP,
};
/// Asks committed on their own after a heap could not be made: one heap's
/// worth.
const REST: u32 = (HEAP / SLOT) as u32;

const fn rules(cap: u64) -> Rules {
    Rules {
        least: SLOT,
        most: SLOT,
        slack: SLACK,
        cap,
        rest: REST,
    }
}

/// Which copies are placed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// Buffer objects' copies, in the card's memory.
    Card = 0,
    /// Mirrored copies, in the PC's memory, mapped write-back.
    Mapped = 1,
    ListCard = 2,
    ListMapped = 3,
    Medium = 4,
    Scratch = 5,
}
const KINDS: [Kind; 6] = [Kind::Card, Kind::Mapped, Kind::ListCard, Kind::ListMapped, Kind::Medium, Kind::Scratch];

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Card => "card",
            Kind::Mapped => "mapped",
            Kind::ListCard => "list card",
            Kind::ListMapped => "list mapped",
            Kind::Medium => "medium upload",
            Kind::Scratch => "list scratch",
        }
    }

    fn accepts(self, size: u64) -> bool {
        match self {
            Kind::Card | Kind::Mapped => size == SLOT,
            Kind::ListCard | Kind::ListMapped => size == LIST_BYTES,
            Kind::Medium => (MEDIUM.least..=MEDIUM.most).contains(&size) && size.is_multiple_of(ALIGN),
            Kind::Scratch => size == SCRATCH.least,
        }
    }

    fn pool(self) -> crate::hostmem::Pool {
        match self {
            Kind::Card | Kind::Mapped | Kind::Medium => crate::hostmem::Pool::Copies,
            Kind::ListCard | Kind::ListMapped | Kind::Scratch => crate::hostmem::Pool::Bind,
        }
    }
}

/// What `LARP_COPY_SLAB` turns on: card, mapped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Mode {
    card: bool,
    mapped: bool,
}

const OFF: Mode = Mode {
    card: false,
    mapped: false,
};

/// `LARP_COPY_SLAB`'s value read: `card`, `mapped` or `both`, case and
/// surrounding spaces aside; anything else is off.
fn parse(value: Option<&str>) -> Mode {
    let Some(value) = value.map(str::trim) else {
        return OFF;
    };
    let is = |word: &str| value.eq_ignore_ascii_case(word);
    let both = is("both");
    Mode {
        card: both || is("card"),
        mapped: both || is("mapped"),
    }
}

static MODE: LazyLock<Mode> = LazyLock::new(|| {
    let value = crate::tuning::value("LARP_COPY_SLAB");
    let mode = parse(value.as_deref());
    match &value {
        Some(v) if mode == OFF && !v.trim().is_empty() && !v.trim().eq_ignore_ascii_case("off") && v.trim() != "0" => {
            tracing::warn!(value = %v, "copy slabs: LARP_COPY_SLAB is not card, mapped or both: off")
        }
        Some(_) if mode != OFF => {
            tracing::info!(
                card = mode.card,
                mapped = mode.mapped,
                "copy slabs: 64 KiB host copies placed in shared heaps"
            )
        }
        _ => {}
    }
    mode
});

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Load {
    objects: bool,
    scratch: bool,
}

impl Load {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "off" | "0" => Some(Self::default()),
            "objects" => Some(Self { objects: true, scratch: false }),
            "scratch" => Some(Self { objects: false, scratch: true }),
            "both" => Some(Self { objects: true, scratch: true }),
            _ => None,
        }
    }
}

static LOAD: LazyLock<Load> = LazyLock::new(|| {
    let value = std::env::var("LARP_LOAD_SLAB").unwrap_or_default();
    Load::parse(&value).unwrap_or_else(|| {
        tracing::warn!("LARP_LOAD_SLAB expects objects, scratch, both or off. Using the usual buffers.");
        Load::default()
    })
});

/// Whether to place command list budget buffers.
pub(crate) fn list_budgets() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("LARP_LIST_BUDGET_POOL").is_some_and(|v| v == "1"));
    *ON
}

fn on(kind: Kind) -> bool {
    match kind {
        Kind::Card => MODE.card,
        Kind::Mapped => MODE.mapped,
        Kind::ListCard | Kind::ListMapped => list_budgets(),
        Kind::Medium => LOAD.objects,
        Kind::Scratch => LOAD.scratch,
    }
}

static COUNTS: [Counts; KINDS.len()] = [const { Counts::new() }; KINDS.len()];

pub(crate) fn eligible(kind: Kind, size: u64) -> bool {
    kind.accepts(size) && on(kind)
}

static SLABS: [Slabs<ID3D12Heap>; KINDS.len()] = [
    Slabs::new(&COUNTS[Kind::Card as usize], rules(CARD_CAP)),
    Slabs::new(&COUNTS[Kind::Mapped as usize], rules(MAPPED_CAP)),
    Slabs::new(&COUNTS[Kind::ListCard as usize], rules(LIST_CAP)),
    Slabs::new(&COUNTS[Kind::ListMapped as usize], rules(LIST_CAP)),
    Slabs::new(&COUNTS[Kind::Medium as usize], MEDIUM),
    Slabs::new(&COUNTS[Kind::Scratch as usize], SCRATCH),
];

/// Per kind, beside the slabs' counts: copies placed and made, heaps the
/// card's budget refused (among the slabs' unmade), and buffers not made
/// in a place had (committed on their own; the range is not placed again).
const MADE: usize = 0;
const BUDGET: usize = 1;
const LOST: usize = 2;
static MORE: [[AtomicU64; 3]; KINDS.len()] =
    [const { [const { AtomicU64::new(0) }; 3] }; KINDS.len()];

fn more(kind: Kind, what: usize) {
    MORE[kind as usize][what].fetch_add(1, Relaxed);
}

/// A place for a copy of `kind` of `size` bytes: the heap, the offset and
/// the place to keep with the copy. `None` (counted) for a copy to commit.
fn place(kind: Kind, size: u64) -> Option<(ID3D12Heap, u64, Placed)> {
    if !kind.accepts(size) {
        COUNTS[kind as usize].count(ask::SIZE);
        return None;
    }
    SLABS[kind as usize].place_tracked(size, |book| make(kind, book))
}

fn failed(kind: Kind, heap: &ID3D12Heap, offset: u64) {
    more(kind, LOST);
    // A driver that refuses the very first resource in a new heap may
    // never support this combination. Do not keep allocating test heaps.
    if SLABS[kind as usize].failed(heap, offset == 0) {
        tracing::warn!(
            kind = kind.name(),
            "copy slabs: first placement failed, using committed buffers for this kind for the rest of the run"
        );
    }
}

/// A buffer object's copy of `size` bytes in the card's memory placed in a
/// heap shared with others, as `Host::uav_buffer` makes it (its
/// description, the common state, zeroed), and the place to keep with the
/// copy. A refused placement goes through the original committed path.
pub(crate) fn card_buffer(size: u64) -> Option<(ID3D12Resource, Placed)> {
    card(upload_kind(size), size)
}

pub(crate) fn upload_kind(size: u64) -> Kind {
    if eligible(Kind::Medium, size) { Kind::Medium } else { Kind::Card }
}

pub(crate) fn list_card() -> Option<(ID3D12Resource, Placed)> {
    card(Kind::ListCard, LIST_BYTES)
}

fn card(kind: Kind, size: u64) -> Option<(ID3D12Resource, Placed)> {
    if !on(kind) {
        return None;
    }
    let host = crate::host::host()?;
    let (heap, offset, placed) = place(kind, size)?;
    let Some(buffer) = host
        .uav_buffer_from(&heap, offset, size)
        .filter(|b| hold(b, &heap))
    else {
        failed(kind, &heap, offset);
        return None;
    };
    more(kind, MADE);
    crate::host::MADE[4].fetch_add(1, Relaxed);
    crate::host::MADE[5].fetch_add(size, Relaxed);
    crate::made::at("placed card buffer", size);
    Some((buffer, placed))
}

/// A mirrored copy's buffer of `size` bytes in the PC's memory, write-back,
/// mapped, placed in a heap shared with others, as `Host::shared_buffer`
/// makes it (its description, the common state, zeroed), with the CPU's
/// pointer to it and the place to keep with the copy. `None` for one to
/// commit as before: [`Kind::Mapped`] off, or not placed (see the module).
pub(crate) fn mapped_buffer(
    size: u64,
    clock: &mut Option<crate::made::times::Clock<'_>>,
) -> Option<(ID3D12Resource, *mut u8, Placed)> {
    mapped(Kind::Mapped, size, clock)
}

pub(crate) fn list_mapped(
    clock: &mut Option<crate::made::times::Clock<'_>>,
) -> Option<(ID3D12Resource, *mut u8, Placed)> {
    mapped(Kind::ListMapped, LIST_BYTES, clock)
}

/// For the first scratch chunk of a list. The caller has checked GPU upload
/// support. A placed buffer, like the committed one, has no UAV flag.
pub(crate) fn scratch(clock: &mut Option<crate::made::times::Clock<'_>>) -> Option<(ID3D12Resource, *mut u8, Placed)> {
    mapped(Kind::Scratch, crate::host::SCRATCH_FIRST, clock)
}

fn mapped_desc(kind: Kind, size: u64) -> windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC {
    let mut desc = crate::poolheap::buffer_desc(size);
    if kind == Kind::Scratch {
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
    }
    desc
}

fn mapped(
    kind: Kind,
    size: u64,
    clock: &mut Option<crate::made::times::Clock<'_>>,
) -> Option<(ID3D12Resource, *mut u8, Placed)> {
    if !on(kind) {
        return None;
    }
    let host = crate::host::host()?;
    let (heap, offset, placed) = place(kind, size)?;
    let desc = mapped_desc(kind, size);
    let mut buffer: Option<ID3D12Resource> = None;
    let mut data = std::ptr::null_mut();
    // SAFETY: plain creation in a live heap, at a range of it no other
    // resource was placed in, and the mapping of the buffer made.
    let made = unsafe {
        host.device
            .CreatePlacedResource(
                &heap,
                offset,
                &desc,
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut buffer,
            )
            .and_then(|()| {
                let b = buffer.as_ref().ok_or_else(windows::core::Error::empty)?;
                if !hold(b, &heap) {
                    return Err(windows::core::Error::empty());
                }
                crate::made::times::mapping(clock);
                b.Map(0, None, Some(&mut data))
            })
    };
    match (made, buffer) {
        (Ok(()), Some(buffer)) if !data.is_null() => {
            more(kind, MADE);
            // A list scratch chunk is counted at its caller like a
            // committed GPU upload. The other kinds are in PC memory.
            if kind != Kind::Scratch {
                crate::host::MADE[2].fetch_add(1, Relaxed);
                crate::host::MADE[3].fetch_add(size, Relaxed);
                crate::made::at("placed shared buffer", size);
            }
            Some((buffer, data.cast(), placed))
        }
        (made, _) => {
            failed(kind, &heap, offset);
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(error = ?made.err(), offset, "copy slabs: a mapped buffer not made in its heap: committed on its own (said once; counted)")
            });
            None
        }
    }
}

/// Makes `resource`, placed in `heap`, hold it until the host destroys the
/// resource (after the last list that holds its copy). Its own key: not the
/// alias pool's generation (`crate::poolheap::hold`), whose descriptors'
/// reclaim reads it. The same applies to the disjoint 256 × 1 textures:
/// their descriptors have the lifetime of committed resources' views.
pub(crate) fn hold(resource: &ID3D12Resource, heap: &ID3D12Heap) -> bool {
    // {3D7A51C2-94E8-4B0F-8E61-C2B07F49A1D3}
    const KEY: windows::core::GUID =
        windows::core::GUID::from_u128(0x3d7a51c2_94e8_4b0f_8e61_c2b07f49a1d3);
    // SAFETY: a plain call on a live object; the host takes a reference of
    // its own to the heap and releases it when it destroys the resource.
    match unsafe { resource.SetPrivateDataInterface(&KEY, heap) } {
        Ok(()) => true,
        Err(e) => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!(error = %e, "a placed resource could not hold its heap: committing separately (said once; counted)"));
            false
        }
    }
}

/// A heap of [`HEAP`] for copies of `kind`, zeroed (made without
/// `CREATE_NOT_ZEROED`), counted among the host copies (`crate::hostmem`)
/// until the host destroys it; `None` if the card's budget refuses one
/// (card heaps) or the host does.
fn make(kind: Kind, book: &std::sync::Arc<crate::ownedslab::Book>) -> Option<ID3D12Heap> {
    let host = crate::host::host()?;
    if matches!(kind, Kind::Card | Kind::ListCard | Kind::Medium | Kind::Scratch)
        && !crate::cardmem::may_place(HEAP)
    {
        more(kind, BUDGET);
        return None;
    }
    let properties = match kind {
        Kind::Scratch => D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_GPU_UPLOAD,
            ..Default::default()
        },
        Kind::Card | Kind::ListCard | Kind::Medium => D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        Kind::Mapped | Kind::ListMapped => D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        },
    };
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP,
        Properties: properties,
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    // Heaps and the individual buffers placed in them are counted separately.
    crate::made::at(
        match kind {
            Kind::Card => "copy slab heap (card)",
            Kind::Mapped => "copy slab heap (mapped)",
            Kind::ListCard => "list budget heap (card)",
            Kind::ListMapped => "list budget heap (mapped)",
            Kind::Medium => "upload heap (medium copies)",
            Kind::Scratch => "list scratch heap (GPU upload)",
        },
        HEAP,
    );
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: [std::sync::Once; KINDS.len()] =
            [const { std::sync::Once::new() }; KINDS.len()];
        SAID[kind as usize].call_once(|| {
            tracing::warn!(kind = kind.name(), error = ?made.err(), "copy slabs: no heap to place copies in: committed on their own a while (said once; counted)")
        });
        return None;
    };
    if !crate::hostmem::copy_heap(kind.pool(), &heap, book) {
        return None;
    }
    crate::host::name(&heap, || format!("placed buffers ({})", kind.name()));
    let counts = &COUNTS[kind as usize];
    tracing::debug!(
        kind = kind.name(),
        live_mb = counts.live() >> 20,
        kept_mb = counts.kept() >> 20,
        "copy slabs: a heap made"
    );
    Some(heap)
}

/// Of `kind`: the bytes of copies alive and of heaps kept; the slabs' asks
/// (`crate::ownedslab::ask`); copies made, heaps the budget refused and
/// buffers not made in a place had.
fn counts(kind: Kind) -> (u64, u64, [u64; ask::COUNT], [u64; 3]) {
    let c = &COUNTS[kind as usize];
    let more = std::array::from_fn(|i| MORE[kind as usize][i].load(Relaxed));
    (c.live(), c.kept(), c.asks(), more)
}

/// The enabled pools' counts for the log. Absent when all pools are off.
pub(crate) fn line() -> Option<String> {
    let mode = *MODE;
    if mode == OFF && !list_budgets() && *LOAD == Load::default() {
        return None;
    }
    let mut out = String::from("copy slabs:");
    for kind in KINDS {
        if !on(kind) {
            continue;
        }
        let (live, kept, asks, more) = counts(kind);
        out.push_str(&format!(
            " {}: {} placed in {} heaps, {} KiB of slots alive in {} MiB kept; committed: {} other sizes, {} at the bound, {} heap not made \
             ({} by the budget), {} resting or disabled, {} buffer not made;",
            kind.name(),
            more[MADE],
            asks[ask::HEAPS],
            live >> 10,
            kept >> 20,
            asks[ask::SIZE],
            asks[ask::BOUND],
            asks[ask::UNMADE],
            more[BUDGET],
            asks[ask::RESTING],
            more[LOST],
        ));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts() -> &'static Counts {
        Box::leak(Box::new(Counts::new()))
    }

    #[test]
    fn load_pools_are_independent_and_off_unless_requested() {
        let off = Some(Load::default());
        for value in ["", "0", "off", " OFF "] {
            assert_eq!(Load::parse(value), off);
        }
        assert_eq!(Load::parse("OBJECTS"), Some(Load { objects: true, scratch: false }));
        assert_eq!(Load::parse(" scratch "), Some(Load { objects: false, scratch: true }));
        assert_eq!(Load::parse("both"), Some(Load { objects: true, scratch: true }));
        for bad in ["card", "1", "scratch,objects", "any"] {
            assert_eq!(Load::parse(bad), None);
        }
        for (i, &kind) in KINDS.iter().enumerate() {
            assert_eq!(kind as usize, i);
        }
        assert_eq!(Kind::Medium.pool(), crate::hostmem::Pool::Copies);
        assert_eq!(Kind::Scratch.pool(), crate::hostmem::Pool::Bind);
    }

    #[test]
    fn load_pools_take_only_the_requested_widths_and_flags() {
        use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        assert_eq!(SCRATCH.least, 256 << 10);
        assert_eq!(SCRATCH.most, SCRATCH.least);
        for n in 0..=66 {
            for change in [0, 1, ALIGN - 1] {
                let size = n * ALIGN + change;
                assert_eq!(Kind::Medium.accepts(size), (2..=32).contains(&n) && change == 0);
                assert_eq!(Kind::Scratch.accepts(size), size == 256 << 10);
                assert_eq!(Kind::Card.accepts(size), size == SLOT);
                assert_eq!(Kind::Mapped.accepts(size), size == SLOT);
                assert_eq!(Kind::ListMapped.accepts(size), size == LIST_BYTES);
            }
        }
        let desc = mapped_desc(Kind::Scratch, SCRATCH.least);
        assert_eq!(desc.Width, 256 << 10);
        assert_eq!(desc.Flags, D3D12_RESOURCE_FLAG_NONE);
        for (kind, width) in [(Kind::Mapped, SLOT), (Kind::ListMapped, LIST_BYTES)] {
            let normal = mapped_desc(kind, width);
            assert_eq!(normal.Width, width);
            assert_eq!(normal.Flags, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        }
    }

    #[test]
    fn scratch_has_three_heaps_of_unique_small_chunks_then_commits() {
        let c = counts();
        let pool = Slabs::new(c, SCRATCH);
        let mut chunks = Vec::new();
        for i in 0..192 {
            let (id, offset, chunk) = pool.place(256 << 10, || Some(i / 64)).unwrap();
            assert_eq!(id * HEAP + offset, i * (256 << 10));
            chunks.push(chunk);
        }
        assert_eq!(c.live(), 48 << 20);
        assert_eq!(c.kept(), 48 << 20);
        assert!(pool.place(256 << 10, || unreachable!()).is_none());
        assert!(pool.place(4 << 20, || unreachable!()).is_none());
        drop(chunks);
        assert_eq!(c.live(), 0);
    }

    #[test]
    fn mixed_sizes_keep_a_disjoint_range_even_after_the_copy_is_dropped() {
        let c = counts();
        let pool = Slabs::new(c, MEDIUM);
        let mut made = 0;
        let mut holds = Vec::new();
        let mut high = [0; 4];
        let mut misses = 0;
        for i in 0..2048 {
            let size = (2 + (i * 7) % 31) * ALIGN;
            let Some((heap, offset, placed)) = pool.place(size, || {
                made += 1;
                Some(made - 1)
            }) else {
                misses += 1;
                continue;
            };
            assert!(offset >= high[heap] && offset.is_multiple_of(ALIGN));
            assert!(offset + size <= HEAP);
            high[heap] = offset + size;
            if i % 5 != 1 {
                holds.push(placed);
            }
        }
        assert_eq!(made, 4);
        assert!(misses > 0);
        assert_eq!(c.kept(), MEDIUM.cap);
        assert!(c.live() <= c.kept());
        drop(holds);
        assert_eq!(c.live(), 0);
    }

    #[test]
    fn a_refused_loading_heap_never_prevents_a_committed_fallback() {
        for rules in [MEDIUM, SCRATCH] {
            let c = counts();
            let pool = Slabs::<u32>::new(c, rules);
            assert!(pool.place(rules.least, || None).is_none());
            assert_eq!((c.live(), c.kept()), (0, 0));
            for _ in 0..rules.rest {
                assert!(pool.place(rules.least, || unreachable!()).is_none());
            }
            let (id, at, p) = pool.place(rules.least, || Some(12)).unwrap();
            assert_eq!(at, 0);
            assert!(pool.failed(&id, true));
            drop(p);
            assert_eq!((c.live(), c.kept()), (0, 0));
            for _ in 0..=rules.rest {
                assert!(pool.place(rules.least, || unreachable!()).is_none());
            }
        }
    }

    #[test]
    fn budgets_use_fresh_aligned_slots_and_separate_limits() {
        let card = counts();
        let mapped = counts();
        let a = Slabs::new(card, rules(LIST_CAP));
        let b = Slabs::new(mapped, rules(LIST_CAP));
        let mut kept = Vec::new();
        for n in 0..LIST_CAP / SLOT {
            let (id, at, placed) = a.place(LIST_BYTES, || Some(n / u64::from(REST))).unwrap();
            assert_eq!(id * HEAP + at, n * SLOT);
            kept.push(placed);
        }
        assert_eq!(card.kept(), LIST_CAP);
        assert!(a.place(LIST_BYTES, || unreachable!()).is_none());
        let (_, at, _other) = b.place(LIST_BYTES, || Some(0)).unwrap();
        assert_eq!((at, mapped.kept()), (0, HEAP));
        assert_eq!(Kind::ListMapped.pool(), crate::hostmem::Pool::Bind);
        assert_eq!(Kind::ListCard.pool(), crate::hostmem::Pool::Bind);
        assert_eq!(Kind::Card.pool(), crate::hostmem::Pool::Copies);
        assert!(Kind::ListMapped.accepts(LIST_BYTES));
        assert!(Kind::Card.accepts(SLOT));
    }

    #[test]
    fn concurrent_first_use_reserves_each_range_once() {
        let c = counts();
        let slabs = Slabs::new(c, rules(CARD_CAP));
        let gate = std::sync::Barrier::new(4);
        let made = AtomicU64::new(0);
        let copies = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        gate.wait();
                        (0..128)
                            .map(|_| {
                                slabs
                                    .place(SLOT, || Some(made.fetch_add(1, Relaxed)))
                                    .unwrap()
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|t| t.join().unwrap())
                .collect::<Vec<_>>()
        });
        let slots: std::collections::HashSet<_> =
            copies.iter().map(|(heap, at, _)| (*heap, *at)).collect();
        assert_eq!(slots.len(), 512);
        assert_eq!(made.load(Relaxed), 2);
        assert_eq!((c.live(), c.kept()), (2 * HEAP, 2 * HEAP));
        drop(copies);
        drop(slabs);
        assert_eq!((c.live(), c.kept()), (0, 0));
    }

    #[test]
    fn a_list_holding_the_last_resource_still_counts_against_the_cap() {
        let c = counts();
        let slabs = Slabs::<u32>::new(c, rules(HEAP));
        let mut held = None;
        for _ in 0..REST {
            let (_, _, shadow) = slabs
                .place_tracked(SLOT, |book| {
                    held = Some(book.clone());
                    Some(1)
                })
                .unwrap();
            drop(shadow);
        }
        assert!(slabs.place(SLOT, || unreachable!()).is_none());
        assert_eq!((c.live(), c.kept()), (0, HEAP));
        drop(held);
        assert_eq!(c.kept(), 0);
        assert!(slabs.place(SLOT, || Some(2)).is_some());
    }

    #[test]
    fn failure_retires_only_the_failed_heap_and_backs_off() {
        let c = counts();
        let slabs = Slabs::new(c, rules(MAPPED_CAP));
        let (old, _, _first) = slabs.place(SLOT, || Some(1)).unwrap();
        assert!(!slabs.failed(&old, false));
        for _ in 0..REST {
            assert!(slabs.place(SLOT, || unreachable!()).is_none());
        }
        let (new, at, _next) = slabs.place(SLOT, || Some(2)).unwrap();
        assert_eq!((new, at), (2, 0));
        assert!(!slabs.failed(&old, false));
        assert_eq!(slabs.place(SLOT, || unreachable!()).unwrap().1, SLOT);
    }

    #[test]
    fn the_switch_is_off_unless_it_names_a_kind() {
        let card = Mode {
            card: true,
            mapped: false,
        };
        let mapped = Mode {
            card: false,
            mapped: true,
        };
        let both = Mode {
            card: true,
            mapped: true,
        };
        assert_eq!(parse(None), OFF);
        for off in [
            "",
            " ",
            "0",
            "1",
            "on",
            "true",
            "cards",
            "card,mapped",
            "map",
            "none",
        ] {
            assert_eq!(parse(Some(off)), OFF, "{off:?}");
        }
        assert_eq!(parse(Some("card")), card);
        assert_eq!(parse(Some(" Card ")), card);
        assert_eq!(parse(Some("mapped")), mapped);
        assert_eq!(parse(Some("MAPPED\n")), mapped);
        assert_eq!(parse(Some("both")), both);
    }

    /// Only 64 KiB copies are placed; each in a range of its own, one
    /// after another, 256 to a heap.
    #[test]
    fn only_64_kib_copies_are_placed_in_ranges_of_their_own() {
        let c = counts();
        let slabs = Slabs::<u32>::new(c, rules(CARD_CAP));
        assert!(slabs.place(0, || unreachable!()).is_none());
        assert!(slabs.place(SLOT + 1, || unreachable!()).is_none());
        assert!(slabs.place(2 * SLOT, || unreachable!()).is_none());
        assert!(slabs.place(u64::MAX, || unreachable!()).is_none());
        assert_eq!(c.asks()[ask::SIZE], 4);
        assert_eq!((c.live(), c.kept()), (0, 0));
        let mut made = 0;
        let mut kept = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..2 * REST + 1 {
            let (heap, at, placed) = slabs
                .place(SLOT, || {
                    made += 1;
                    Some(made)
                })
                .unwrap();
            assert!(at % ALIGN == 0 && at + SLOT <= HEAP, "{at}");
            assert!(seen.insert((heap, at)), "placed twice: {heap} {at}");
            kept.push(placed);
        }
        assert_eq!(made, 3);
        assert_eq!(c.asks()[ask::HEAPS], 3);
        assert_eq!(c.asks()[ask::PLACED], u64::from(2 * REST + 1));
        assert_eq!(
            (c.live(), c.kept()),
            ((2 * u64::from(REST) + 1) * SLOT, 3 * HEAP)
        );
    }

    /// One copy alive pins its heap; the heap's bytes are given back only
    /// when it and the heap's turn as the one placed in are both over.
    #[test]
    fn a_live_copy_pins_its_heap_until_let_go() {
        let c = counts();
        let slabs = Slabs::<u32>::new(c, rules(MAPPED_CAP));
        let pin = slabs.place(SLOT, || Some(1)).unwrap();
        let rest: Vec<_> = (1..REST)
            .map(|_| slabs.place(SLOT, || unreachable!()).unwrap())
            .collect();
        drop(rest);
        assert_eq!((c.live(), c.kept()), (SLOT, HEAP));
        // The heap is full: the next copy goes to a new one, and the first
        // is kept for its copy alone.
        let next = slabs.place(SLOT, || Some(2)).unwrap();
        assert_eq!((next.0, next.1), (2, 0));
        assert_eq!(c.kept(), 2 * HEAP);
        drop(pin);
        assert_eq!((c.live(), c.kept()), (SLOT, HEAP));
        drop(next);
        assert_eq!((c.live(), c.kept()), (0, HEAP));
    }

    /// Copies kept for good, one per heap: heaps stop at twice the copies
    /// alive and the slack, then at the cap, whatever lives.
    #[test]
    fn the_heaps_kept_stop_at_the_bound_and_the_cap() {
        for cap in [CARD_CAP, MAPPED_CAP] {
            let c = counts();
            let slabs = Slabs::<u32>::new(c, rules(cap));
            let mut pins = Vec::new();
            let mut n = 0;
            for _ in 0..100_000 {
                match slabs.place(SLOT, || {
                    n += 1;
                    Some(n)
                }) {
                    // Keep the first of each heap for good, let the rest go.
                    Some((_, 0, p)) => pins.push(p),
                    Some(_) => {}
                    None => {}
                }
                assert!(c.kept() <= cap, "kept {} cap {cap}", c.kept());
                assert!(
                    c.kept() <= 2 * c.live() + SLACK + HEAP,
                    "kept {} live {}",
                    c.kept(),
                    c.live()
                );
            }
            assert!(c.asks()[ask::BOUND] > 0);
            // Many copies alive: only the cap stops the heaps.
            let c = counts();
            let slabs = Slabs::<u32>::new(c, rules(cap));
            let mut alive = Vec::new();
            let mut fell = 0;
            for i in 0..(cap / SLOT + 1_000) as u32 {
                match slabs.place(SLOT, || Some(i)) {
                    Some(p) => alive.push(p),
                    None => fell += 1,
                }
            }
            assert_eq!(c.kept(), cap);
            assert_eq!(alive.len() as u64, cap / SLOT);
            assert_eq!(fell, 1_000);
            assert_eq!(c.asks()[ask::BOUND], 1_000);
            drop(alive);
            assert_eq!(c.live(), 0);
        }
    }

    /// Short-lived copies, as a frame's: all placed, and what is kept stays
    /// near what lives.
    #[test]
    fn churn_of_short_lived_copies_is_all_placed() {
        let c = counts();
        let slabs = Slabs::<u32>::new(c, rules(CARD_CAP));
        let mut alive = std::collections::VecDeque::new();
        let mut heaps = 0;
        for n in 0..200_000u32 {
            while alive.len() > 400 + (n % 300) as usize {
                alive.pop_front();
            }
            let (_, _, p) = slabs
                .place(SLOT, || {
                    heaps += 1;
                    Some(n)
                })
                .expect("placed");
            alive.push_back(p);
            assert!(c.kept() <= 2 * c.live() + SLACK + HEAP);
        }
        assert_eq!(c.asks()[ask::PLACED], 200_000);
        assert_eq!(heaps, 200_000u32.div_ceil(REST));
        assert!(c.kept() <= 4 * HEAP, "kept {}", c.kept());
    }

    /// A heap that cannot be made: the next [`REST`] asks commit without
    /// trying, then one is tried again; copies placed before stay counted.
    #[test]
    fn a_heap_not_made_rests_then_tries_again() {
        let c = counts();
        let slabs = Slabs::<u32>::new(c, rules(CARD_CAP));
        let first: Vec<_> = (0..REST)
            .map(|_| slabs.place(SLOT, || Some(1)).unwrap())
            .collect();
        let mut tries = 0;
        assert!(
            slabs
                .place(SLOT, || {
                    tries += 1;
                    None
                })
                .is_none()
        );
        for _ in 0..REST {
            assert!(slabs.place(SLOT, || unreachable!("resting")).is_none());
        }
        assert_eq!(
            (tries, c.asks()[ask::UNMADE], c.asks()[ask::RESTING]),
            (1, 1, u64::from(REST))
        );
        let again = slabs.place(SLOT, || Some(2)).unwrap();
        assert_eq!((again.0, again.1), (2, 0));
        assert_eq!(
            (c.live(), c.kept()),
            ((u64::from(REST) + 1) * SLOT, 2 * HEAP)
        );
        drop(first);
        drop(again);
        assert_eq!(c.live(), 0);
    }

    /// A place given up (its buffer not made) gives its bytes back at once
    /// and its range is not placed again.
    #[test]
    fn a_place_given_up_is_not_placed_again() {
        let c = counts();
        let slabs = Slabs::<u32>::new(c, rules(MAPPED_CAP));
        let (_, at, lost) = slabs.place(SLOT, || Some(1)).unwrap();
        drop(lost);
        assert_eq!(c.live(), 0);
        let (_, next, _kept) = slabs.place(SLOT, || unreachable!()).unwrap();
        assert_eq!((at, next), (0, SLOT));
    }

    #[test]
    fn the_rules_fit_their_heaps() {
        const { assert!(SLOT == ALIGN && HEAP.is_multiple_of(SLOT)) };
        const { assert!(CARD_CAP.is_multiple_of(HEAP) && MAPPED_CAP.is_multiple_of(HEAP) && MAPPED_CAP >= HEAP) };
        const { assert!(SLACK >= HEAP) };
    }
}

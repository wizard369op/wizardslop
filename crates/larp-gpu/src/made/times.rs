//! Buffer creation times, with the hitch line (`LARP_HITCH_MS`; nothing is
//! timed without it).
//!
//! [`crate::made::at`] counts what was made and by whom; this times it. Each
//! host buffer the layer makes on its own (committed in the card's memory,
//! in the PC's memory mapped, upload, read-back, the card's memory the CPU
//! maps, the GPU-owned copies placed or committed, and a piece placed in a
//! heap of ours where the committed path is the fallback) is timed from the
//! first call to the runtime through `Map`, and counted under the place that
//! asked for it (the logical caller: the `#[track_caller]` chain of
//! `crate::host`'s buffer functions ends there) and its kind.
//!
//! Each completion updates a whole row under the same lock that accounts
//! for overlapping calls. A present splits busy time at the boundary and
//! assigns the full duration of each call to its completion frame. At each
//! present the hitch line takes the frame's counts ([`Session::take`]): a
//! long frame says its slowest places at once, and every frame, long or not,
//! adds to the session's totals, kept apart for frames at or over the
//! threshold and the others (the control).
//!
//! Roles, by the calling thread: the thread that presents (marked at each
//! present, [`mark_presenter`]), other unnamed threads (the title's own,
//! started through its `CreateThread`, and the process's main thread), and
//! named threads (the layer's workers). A creation on the presenting thread
//! holds the frame up; one on a worker need not.

use std::cell::Cell;
use std::panic::Location;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// The kind of buffer, by the path that made it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    /// `Host::uav_buffer`: committed in the card's memory.
    Card = 0,
    /// `Host::uav_buffer_in_heap`: a heap of its own and a buffer placed in it.
    CardOwnHeap,
    /// `Host::owned_title_buffer` without a placement: committed.
    OwnedCommitted,
    /// `Host::owned_title_buffer` placed in a heap given.
    OwnedPlaced,
    /// `Host::shared_buffer`: committed in the PC's memory, mapped.
    Shared,
    /// `Host::upload_buffer`: committed upload memory, mapped.
    Upload,
    /// `Host::read_back_buffer`: committed read-back memory.
    ReadBack,
    /// `Host::card_mapped_buffer_as`: committed in the card's memory the CPU
    /// maps (a GPU upload heap).
    CardMapped,
    /// Includes waiting for the pool and making a fresh heap when needed.
    CardSlab,
    MappedSlab,
    ListCard,
    ListMapped,
    MediumSlab,
    ScratchSlab,
    /// A piece placed in a heap of ours (`crate::heaps`), mapped where the
    /// caller maps it.
    Piece,
}

pub(crate) const CLASSES: usize = Class::Piece as usize + 1;
const CLASS_NAMES: [&str; CLASSES] = [
    "card, committed",
    "card, in a heap of its own",
    "GPU-owned copy, committed",
    "GPU-owned copy, placed",
    "shared (PC memory, mapped), committed",
    "upload, committed",
    "read-back, committed",
    "card memory the CPU maps, committed",
    "uploaded copy, placed",
    "mirrored copy, placed",
    "list budget, placed on card",
    "list budget, placed and mapped",
    "medium uploaded copy, placed",
    "GPU upload list scratch, placed",
    "piece of a heap of ours",
];

/// Who made a buffer, by its thread.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    Presenter,
    Title,
    Layer,
}

/// Keep the first sites individually, then one overflow row per kind so
/// that a late caller still contributes to its kind's totals.
pub(crate) const SLOTS: usize = 64;
const ROWS: usize = SLOTS + CLASSES;

/// What a row counted: creations, nanoseconds (summed over threads), the
/// longest, bytes asked for, nanoseconds in `Map`, nanoseconds on the
/// presenting thread and on other unnamed threads, creations of exactly
/// 64 KiB, creations that came after a placement was declined, and
/// creations that failed.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) n: u64,
    pub(crate) ns: u64,
    pub(crate) max_ns: u64,
    pub(crate) bytes: u64,
    pub(crate) map_ns: u64,
    pub(crate) presenter_ns: u64,
    pub(crate) title_ns: u64,
    pub(crate) exact64: u64,
    pub(crate) declined: u64,
    pub(crate) failed: u64,
}

impl Counts {
    fn merge(&mut self, o: &Counts) {
        self.n += o.n;
        self.ns += o.ns;
        self.max_ns = self.max_ns.max(o.max_ns);
        self.bytes += o.bytes;
        self.map_ns += o.map_ns;
        self.presenter_ns += o.presenter_ns;
        self.title_ns += o.title_ns;
        self.exact64 += o.exact64;
        self.declined += o.declined;
        self.failed += o.failed;
    }

    /// Nanoseconds on named threads (the layer's).
    pub(crate) fn layer_ns(&self) -> u64 {
        self.ns.saturating_sub(self.presenter_ns + self.title_ns)
    }
}

/// Creation times by kind, in bins with these upper edges (µs), and one for
/// the rest.
const EDGES_US: [u64; 8] = [50, 100, 250, 500, 1_000, 2_000, 5_000, 20_000];
const BINS: usize = EDGES_US.len() + 1;

fn bin(ns: u64) -> usize {
    let us = ns / 1_000;
    EDGES_US
        .iter()
        .position(|&e| us < e)
        .unwrap_or(EDGES_US.len())
}

type Site = (&'static Location<'static>, Class);

struct Active {
    underway: u32,
    since: Option<Instant>,
    ns: u64,
    rows: [Option<Counts>; ROWS],
    durations: [[u64; BINS]; CLASSES],
}

impl Active {
    fn leave(&mut self, at: Instant) {
        self.underway = self.underway.saturating_sub(1);
        if self.underway == 0
            && let Some(start) = self.since.take()
        {
            self.ns += at.saturating_duration_since(start).as_nanos() as u64;
        }
    }

    fn cut(&mut self, at: Instant) -> u64 {
        if let Some(start) = &mut self.since {
            self.ns += at.saturating_duration_since(*start).as_nanos() as u64;
            *start = at;
        }
        std::mem::take(&mut self.ns)
    }
}

pub(crate) struct Table {
    sites: [OnceLock<Site>; SLOTS],
    busy: Mutex<Active>,
}

pub(crate) static TABLE: Table = Table::new();

impl Table {
    const fn new() -> Self {
        Table {
            sites: [const { OnceLock::new() }; SLOTS],
            busy: Mutex::new(Active {
                underway: 0,
                since: None,
                ns: 0,
                rows: [None; ROWS],
                durations: [[0; BINS]; CLASSES],
            }),
        }
    }

    /// The row of `site` and `class`: its own, taken in order as places come;
    /// the overflow row of its kind when all are taken.
    fn row(&self, site: &'static Location<'static>, class: Class) -> usize {
        let same = |k: &(&'static Location<'static>, Class)| {
            k.1 == class && (std::ptr::eq(k.0, site) || *k.0 == *site)
        };
        for (i, row) in self.sites.iter().enumerate() {
            match row.get() {
                Some(k) if same(k) => return i,
                Some(_) => {}
                None => {
                    // (Another thread may take it first, for this place or another.)
                    let _ = row.set((site, class));
                    if row.get().is_some_and(same) {
                        return i;
                    }
                }
            }
        }
        SLOTS + class as usize
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn record(
        &self,
        site: &'static Location<'static>,
        class: Class,
        bytes: u64,
        ns: u64,
        map_ns: u64,
        role: Role,
        declined: bool,
        failed: bool,
    ) {
        let at = Instant::now();
        self.enter(at);
        self.finish(
            (site, class),
            bytes,
            (ns, map_ns),
            role,
            (declined, failed),
            at,
        );
    }

    fn finish(
        &self,
        site: Site,
        bytes: u64,
        times: (u64, u64),
        role: Role,
        flags: (bool, bool),
        at: Instant,
    ) {
        let (ns, map_ns) = times;
        let (declined, failed) = flags;
        let row = self.row(site.0, site.1);
        let mut active = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        active.leave(at);
        let c = active.rows[row].get_or_insert_default();
        c.n += 1;
        c.ns += ns;
        c.max_ns = c.max_ns.max(ns);
        c.bytes += bytes;
        c.map_ns += map_ns;
        match role {
            Role::Presenter => c.presenter_ns += ns,
            Role::Title => c.title_ns += ns,
            Role::Layer => {}
        }
        c.exact64 += u64::from(bytes == 64 << 10);
        c.declined += u64::from(declined);
        c.failed += u64::from(failed);
        active.durations[site.1 as usize][bin(ns)] += 1;
    }

    fn enter(&self, at: Instant) {
        let mut active = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        active.since.get_or_insert(at);
        active.underway += 1;
    }

    fn leave(&self, at: Instant) {
        self.busy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .leave(at);
    }

    // Startup creations precede the first measured present interval.
    pub(crate) fn start(&self) {
        let mut active = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        active.rows.fill(None);
        active.durations.fill([0; BINS]);
        active.cut(Instant::now());
    }

    #[cfg(test)]
    fn take(&self, into: &mut [Counts]) -> u64 {
        self.take_frame(into, &mut [[0; BINS]; CLASSES])
    }

    fn take_frame(&self, into: &mut [Counts], durations: &mut [[u64; BINS]; CLASSES]) -> u64 {
        let mut active = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        let elapsed = active.cut(Instant::now());
        *durations = active.durations;
        for (out, row) in into.iter_mut().zip(&mut active.rows) {
            *out = row.take().unwrap_or_default();
        }
        elapsed
    }

    fn site(&self, row: usize) -> Option<Site> {
        self.sites.get(row)?.get().copied()
    }

    #[cfg(test)]
    fn durations(&self, class: usize) -> [u64; BINS] {
        self.busy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .durations[class]
    }
}

thread_local! {
    /// 0 unknown, 1 the presenting thread, 2 other unnamed, 3 named.
    static ROLE: Cell<u8> = const { Cell::new(0) };
}

/// The calling thread presents the title's frames.
pub(crate) fn mark_presenter() {
    let _ = ROLE.try_with(|r| r.set(1));
}

fn role() -> Role {
    ROLE.try_with(|r| {
        if r.get() == 0 {
            let named = std::thread::current().name().is_some_and(|n| n != "main");
            r.set(if named { 3 } else { 2 });
        }
        match r.get() {
            1 => Role::Presenter,
            3 => Role::Layer,
            _ => Role::Title,
        }
    })
    .unwrap_or(Role::Title)
}

/// One creation being timed ([`begin`]).
pub(crate) struct Clock<'a> {
    table: &'a Table,
    began: Instant,
    mapped: Option<Instant>,
    prior_map_ns: u64,
    declined: bool,
    done: bool,
}

/// A clock for one buffer creation, if the hitch line is on.
#[inline]
pub(crate) fn begin() -> Option<Clock<'static>> {
    begin_in(&TABLE, crate::hitch::on())
}

fn begin_in(table: &Table, on: bool) -> Option<Clock<'_>> {
    if !on {
        return None;
    }
    let began = Instant::now();
    table.enter(began);
    Some(Clock {
        table,
        began,
        mapped: None,
        prior_map_ns: 0,
        declined: false,
        done: false,
    })
}

/// `Map` starts now.
#[inline]
pub(crate) fn mapping(clock: &mut Option<Clock<'_>>) {
    if let Some(c) = clock {
        c.mapped = Some(Instant::now());
    }
}

/// The placed path declined: what follows is its fallback.
#[inline]
pub(crate) fn declined(clock: &mut Option<Clock<'_>>) {
    if let Some(c) = clock {
        if let Some(start) = c.mapped.take() {
            c.prior_map_ns += start.elapsed().as_nanos() as u64;
        }
        c.declined = true;
    }
}

/// The creation is over: counted as `class`, `bytes` long, under the caller
/// (`#[track_caller]`); `ok` false for one that failed.
#[inline]
#[track_caller]
pub(crate) fn end(clock: Option<Clock<'_>>, class: Class, bytes: u64, ok: bool) {
    if let Some(c) = clock {
        let at = Instant::now();
        c.end_at(Location::caller(), class, bytes, ok, at, role());
        if ok && bytes == 64 << 10 {
            crate::hitch::activity::mark(crate::hitch::activity::Event::Buffer, || at);
        }
    }
}

impl Clock<'_> {
    fn end_at(
        mut self,
        site: &'static Location<'static>,
        class: Class,
        bytes: u64,
        ok: bool,
        at: Instant,
        role: Role,
    ) {
        let ns = at.saturating_duration_since(self.began).as_nanos() as u64;
        let map_ns = self.prior_map_ns
            + self
                .mapped
                .map_or(0, |m| at.saturating_duration_since(m).as_nanos() as u64);
        self.table.finish(
            (site, class),
            bytes,
            (ns, map_ns),
            role,
            (self.declined, !ok),
            at,
        );
        self.done = true;
    }
}

impl Drop for Clock<'_> {
    fn drop(&mut self) {
        // (Left on an early return: the creation is not counted, but it is
        // no longer under way.)
        if !self.done {
            self.table.leave(Instant::now());
        }
    }
}

/// The hitch line's own: the frame's counts, and the session's.
pub(crate) struct Session {
    // Snapshot under the frame lock. Exit logging never waits for workers.
    durations: [[u64; BINS]; CLASSES],
    /// This frame's, by row ([`Table::take`]).
    frame: Vec<Counts>,
    /// The session's, by row: in frames under the threshold, and at or over it.
    rows: [Vec<Counts>; 2],
    /// Frames, frames with any creation, and nanoseconds with one under way:
    /// under the threshold, and at or over it.
    frames: [u64; 2],
    frames_with: [u64; 2],
    busy_ns: [u64; 2],
    /// This frame's total, and its time with one under way.
    total: Counts,
    busy: u64,
}

impl Session {
    pub(crate) fn new() -> Self {
        Session {
            durations: [[0; BINS]; CLASSES],
            frame: vec![Counts::default(); ROWS],
            rows: [vec![Counts::default(); ROWS], vec![Counts::default(); ROWS]],
            frames: [0; 2],
            frames_with: [0; 2],
            busy_ns: [0; 2],
            total: Counts::default(),
            busy: 0,
        }
    }

    /// Takes the frame's counts from `table`: (creations, µs summed over
    /// threads).
    pub(crate) fn take(&mut self, table: &Table) -> [u64; 2] {
        self.busy = table.take_frame(&mut self.frame, &mut self.durations);
        let mut total = Counts::default();
        for c in &self.frame {
            total.merge(c);
        }
        self.total = total;
        [total.n, total.ns / 1_000]
    }

    /// Adds the frame taken to the session's: `long`, at or over the
    /// threshold.
    pub(crate) fn close(&mut self, long: bool) {
        let k = usize::from(long);
        self.frames[k] += 1;
        if self.total.n > 0 {
            self.frames_with[k] += 1;
        }
        self.busy_ns[k] += self.busy;
        for (s, f) in self.rows[k].iter_mut().zip(&self.frame) {
            s.merge(f);
        }
    }

    /// The frame's line: its total and its slowest places. `usual` is the
    /// ring's median of creations and of their µs a frame.
    pub(crate) fn frame_line(&self, table: &Table, usual: [u64; 2]) -> String {
        let t = &self.total;
        let mut order: Vec<usize> = (0..ROWS).filter(|&i| self.frame[i].n > 0).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(self.frame[i].ns));
        let places: Vec<String> = order
            .iter()
            .take(8)
            .map(|&i| place(table, i, &self.frame[i]))
            .collect();
        format!(
            "hitch buffers: this frame's timed buffer creations {} (the ring's median {}), {:.1} ms summed over threads \
             (median {:.1}), {:.1} ms with one or more under way, the longest {:.2} ms; presenting thread {:.1} ms, \
             other unnamed threads {:.1} ms, named threads {:.1} ms; {} of exactly 64 KiB, {:.1} ms in Map, {} after a \
             declined placement, {} failed; by time: {}",
            t.n,
            usual[0],
            ms(t.ns),
            usual[1] as f64 / 1e3,
            ms(self.busy),
            ms(t.max_ns),
            ms(t.presenter_ns),
            ms(t.title_ns),
            ms(t.layer_ns()),
            t.exact64,
            ms(t.map_ns),
            t.declined,
            t.failed,
            if places.is_empty() {
                "none".to_owned()
            } else {
                places.join(", ")
            },
        )
    }

    /// The session's lines so far: by kind, then by place. `scope` says when
    /// (periodic or at exit).
    pub(crate) fn summary(&self, table: &Table, threshold_ms: f32, scope: &str) -> [String; 2] {
        let [normal, long] = [0, 1].map(|k| {
            let mut c = Counts::default();
            for r in &self.rows[k] {
                c.merge(r);
            }
            c
        });
        let mut kinds = Vec::new();
        for (k, name) in CLASS_NAMES.iter().enumerate() {
            let mut c = Counts::default();
            for (i, (a, b)) in self.rows[0].iter().zip(&self.rows[1]).enumerate() {
                if i == SLOTS + k || table.site(i).is_some_and(|(_, class)| class as usize == k) {
                    c.merge(a);
                    c.merge(b);
                }
            }
            let d = self.durations[k];
            if c.n == 0 && d.iter().all(|&x| x == 0) {
                continue;
            }
            kinds.push(format!(
                "{name} {} ({:.1} ms, longest {:.2} ms, {} of 64 KiB, {:.1} ms in Map, {} after a declined placement, \
                 {} failed; by time {})",
                c.n,
                ms(c.ns),
                ms(c.max_ns),
                c.exact64,
                ms(c.map_ns),
                c.declined,
                c.failed,
                d.iter().map(u64::to_string).collect::<Vec<_>>().join("/"),
            ));
        }
        let first = format!(
            "buffer times (LARP_HITCH_MS), {scope}, from the first present, sums over threads: {} frames under \
             {threshold_ms} ms with {} timed creations ({:.1} ms, {:.1} ms with one or more under way, longest {:.2} ms) \
             in {} of them; {} frames at or over it with {} ({:.1} ms, {:.1} ms under way, longest {:.2} ms) in {} of \
             them; by kind (bins under 0.05/0.1/0.25/0.5/1/2/5/20 ms and over, sites after {SLOTS} grouped by kind): {}",
            self.frames[0],
            normal.n,
            ms(normal.ns),
            ms(self.busy_ns[0]),
            ms(normal.max_ns),
            self.frames_with[0],
            self.frames[1],
            long.n,
            ms(long.ns),
            ms(self.busy_ns[1]),
            ms(long.max_ns),
            self.frames_with[1],
            if kinds.is_empty() {
                "none".to_owned()
            } else {
                kinds.join("; ")
            },
        );
        let mut order: Vec<usize> = (0..ROWS)
            .filter(|&i| self.rows[0][i].n + self.rows[1][i].n > 0)
            .collect();
        order.sort_by_key(|&i| std::cmp::Reverse(self.rows[0][i].ns + self.rows[1][i].ns));
        let places: Vec<String> = order
            .iter()
            .take(12)
            .map(|&i| {
                let mut all = self.rows[0][i];
                all.merge(&self.rows[1][i]);
                let l = &self.rows[1][i];
                format!(
                    "{} [in long frames {}, {:.1} ms]",
                    place(table, i, &all),
                    l.n,
                    ms(l.ns)
                )
            })
            .collect();
        let second = format!(
            "buffer times by place (LARP_HITCH_MS), {scope}, the {} slowest of {} in all: {}",
            places.len(),
            order.len(),
            if places.is_empty() {
                "none".to_owned()
            } else {
                places.join(", ")
            },
        );
        [first, second]
    }
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

/// One row, said: kind, place, count, time and its split.
fn place(table: &Table, row: usize, c: &Counts) -> String {
    let (kind, at) = match table.site(row) {
        Some((at, class)) => {
            let file = at.file().rsplit(['/', '\\']).next().unwrap_or("?");
            (CLASS_NAMES[class as usize], format!("{file}:{}", at.line()))
        }
        None => (CLASS_NAMES[row - SLOTS], "additional sites".to_owned()),
    };
    format!(
        "{kind} at {at} {}x {:.1} ms (longest {:.2}, {:.0} KiB each, {} of 64 KiB, Map {:.1} ms; presenting {:.1}, \
         unnamed {:.1}, named {:.1}{}{})",
        c.n,
        ms(c.ns),
        ms(c.max_ns),
        c.bytes as f64 / c.n.max(1) as f64 / 1024.0,
        c.exact64,
        ms(c.map_ns),
        ms(c.presenter_ns),
        ms(c.title_ns),
        ms(c.layer_ns()),
        if c.declined > 0 {
            format!(", {} after a declined placement", c.declined)
        } else {
            String::new()
        },
        if c.failed > 0 {
            format!(", {} failed", c.failed)
        } else {
            String::new()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[track_caller]
    fn here() -> &'static Location<'static> {
        Location::caller()
    }

    const CLASS_ALL: [Class; CLASSES] = [
        Class::Card,
        Class::CardOwnHeap,
        Class::OwnedCommitted,
        Class::OwnedPlaced,
        Class::Shared,
        Class::Upload,
        Class::ReadBack,
        Class::CardMapped,
        Class::CardSlab,
        Class::MappedSlab,
        Class::ListCard,
        Class::ListMapped,
        Class::MediumSlab,
        Class::ScratchSlab,
        Class::Piece,
    ];

    fn table() -> Box<Table> {
        Box::new(Table::new())
    }

    #[test]
    fn every_kind_has_a_name() {
        assert_eq!(CLASS_NAMES.len(), CLASSES);
        for (i, c) in CLASS_ALL.iter().enumerate() {
            assert_eq!(*c as usize, i);
        }
    }

    #[test]
    fn creation_bins_take_their_upper_edge_to_the_next() {
        assert_eq!(bin(0), 0);
        assert_eq!(bin(49_999), 0);
        assert_eq!(bin(50_000), 1);
        assert_eq!(bin(999_999), 4);
        assert_eq!(bin(1_000_000), 5);
        assert_eq!(bin(19_999_999), 7);
        assert_eq!(bin(20_000_000), 8);
        assert_eq!(bin(u64::MAX), 8);
    }

    #[test]
    fn one_place_and_kind_adds_up_in_one_row() {
        let t = table();
        let a = here();
        let b = here();
        t.record(
            a,
            Class::Card,
            64 << 10,
            2_000_000,
            0,
            Role::Presenter,
            false,
            false,
        );
        t.record(
            a,
            Class::Card,
            64 << 10,
            5_000_000,
            1_000,
            Role::Title,
            false,
            false,
        );
        t.record(
            a,
            Class::Card,
            128 << 10,
            1_000_000,
            0,
            Role::Layer,
            true,
            true,
        );
        t.record(
            a,
            Class::Shared,
            64 << 10,
            3_000_000,
            0,
            Role::Layer,
            false,
            false,
        );
        t.record(b, Class::Card, 1, 1, 0, Role::Layer, false, false);
        let mut out = vec![Counts::default(); ROWS];
        t.take(&mut out);
        assert_eq!(
            out[0],
            Counts {
                n: 3,
                ns: 8_000_000,
                max_ns: 5_000_000,
                bytes: 256 << 10,
                map_ns: 1_000,
                presenter_ns: 2_000_000,
                title_ns: 5_000_000,
                exact64: 2,
                declined: 1,
                failed: 1,
            }
        );
        assert_eq!(out[0].layer_ns(), 1_000_000);
        assert_eq!(t.site(0), Some((a, Class::Card)));
        assert_eq!(t.site(1), Some((a, Class::Shared)));
        assert_eq!((out[1].n, out[1].ns), (1, 3_000_000));
        assert_eq!(t.site(2), Some((b, Class::Card)));
        assert_eq!(out[2].n, 1);
        assert!(out[3..].iter().all(|c| *c == Counts::default()));
        // The bins are the session's: not taken.
        assert_eq!(
            t.durations(Class::Card as usize),
            [1, 0, 0, 0, 0, 1, 1, 1, 0]
        );
    }

    #[test]
    fn a_frame_taken_leaves_nothing_for_the_next() {
        let t = table();
        t.record(here(), Class::Upload, 10, 10, 0, Role::Layer, false, false);
        let mut out = vec![Counts::default(); ROWS];
        t.take(&mut out);
        assert_eq!(out[0].n, 1);
        t.take(&mut out);
        assert!(out.iter().all(|c| *c == Counts::default()));
        // The place keeps its row.
        t.record(
            t.site(0).unwrap().0,
            Class::Upload,
            10,
            10,
            0,
            Role::Layer,
            false,
            false,
        );
        t.take(&mut out);
        assert_eq!(out[0].n, 1);
    }

    #[test]
    fn sites_past_the_table_keep_their_kind() {
        let t = table();
        let sites = [
            here(),
            here(),
            here(),
            here(),
            here(),
            here(),
            here(),
            here(),
        ];
        let mut n = 0;
        for s in sites {
            for c in CLASS_ALL {
                t.record(s, c, 1, 1, 0, Role::Layer, false, false);
                n += 1;
            }
        }
        assert_eq!(n, (sites.len() * CLASSES) as u64);
        let mut out = vec![Counts::default(); ROWS];
        t.take(&mut out);
        assert!(out[..SLOTS].iter().all(|c| c.n == 1));
        assert_eq!(
            out[SLOTS..].iter().map(|c| c.n).sum::<u64>(),
            n - SLOTS as u64
        );
        for (kind, class) in CLASS_ALL.into_iter().enumerate() {
            let known: u64 = (0..SLOTS)
                .filter(|&i| t.site(i).unwrap().1 == class)
                .map(|i| out[i].n)
                .sum();
            assert_eq!(known + out[SLOTS + kind].n, sites.len() as u64);
        }
        assert!(t.site(SLOTS).is_none());
        // A place already in the table keeps its own row.
        t.record(sites[0], Class::Card, 1, 1, 0, Role::Layer, false, false);
        t.take(&mut out);
        assert_eq!((out[0].n, out[SLOTS].n), (1, 0));
    }

    #[test]
    fn time_under_way_is_the_union_not_the_sum() {
        let t = table();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        t.enter(at(0));
        t.enter(at(1));
        t.leave(at(2));
        t.leave(at(5));
        // A gap, then one alone.
        t.enter(at(10));
        t.leave(at(13));
        let mut out = vec![Counts::default(); ROWS];
        assert_eq!(t.take(&mut out), 8_000_000);
        assert_eq!(t.take(&mut out), 0);
        // A leave too many does not wrap.
        t.leave(at(20));
        assert_eq!(t.busy.lock().unwrap().underway, 0);
    }

    #[test]
    fn busy_time_crossing_a_present_is_split_at_the_boundary() {
        let t = table();
        let start = Instant::now();
        t.enter(start);
        let mut active = t.busy.lock().unwrap();
        assert_eq!(active.cut(start + Duration::from_millis(8)), 8_000_000);
        active.leave(start + Duration::from_millis(11));
        assert_eq!(active.cut(start + Duration::from_millis(15)), 3_000_000);
    }

    #[test]
    fn a_concurrent_completion_never_splits_a_row_across_frames() {
        let t = table();
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                for _ in 0..4_096 {
                    t.record(
                        here(),
                        Class::MappedSlab,
                        64 << 10,
                        100,
                        40,
                        Role::Presenter,
                        false,
                        false,
                    );
                }
            });
            let mut out = vec![Counts::default(); ROWS];
            let mut total = 0;
            loop {
                let done = writer.is_finished();
                t.take(&mut out);
                let c = out[0];
                assert_eq!((c.ns, c.map_ns, c.exact64), (100 * c.n, 40 * c.n, c.n));
                total += c.n;
                if done {
                    break;
                }
                std::thread::yield_now();
            }
            assert_eq!(total, 4_096);
        });
    }

    #[test]
    fn startup_work_is_excluded_from_the_first_interval() {
        let t = table();
        t.record(
            here(),
            Class::MappedSlab,
            64 << 10,
            1_000,
            500,
            Role::Layer,
            false,
            false,
        );
        t.start();
        assert_eq!(Session::new().take(&t), [0, 0]);
        assert_eq!(t.durations(Class::MappedSlab as usize), [0; BINS]);
    }

    #[test]
    fn off_times_nothing() {
        let t = table();
        assert!(begin_in(&t, false).is_none());
        let mut none: Option<Clock<'_>> = None;
        mapping(&mut none);
        declined(&mut none);
        end(none, Class::Card, 1, true);
        assert_eq!(t.busy.lock().unwrap().underway, 0);
        let mut out = vec![Counts::default(); ROWS];
        assert_eq!(t.take(&mut out), 0);
        assert!(out.iter().all(|c| *c == Counts::default()));
        assert!(t.site(0).is_none());
    }

    #[test]
    fn a_clock_ended_counts_and_one_dropped_does_not() {
        let t = table();
        let mut clock = begin_in(&t, true);
        assert_eq!(t.busy.lock().unwrap().underway, 1);
        mapping(&mut clock);
        declined(&mut clock);
        let site = here();
        let c = clock.unwrap();
        let at = c.began + Duration::from_millis(3);
        c.end_at(site, Class::Shared, 64 << 10, false, at, Role::Presenter);
        assert_eq!(t.busy.lock().unwrap().underway, 0);
        let dropped = begin_in(&t, true);
        assert_eq!(t.busy.lock().unwrap().underway, 1);
        drop(dropped);
        assert_eq!(t.busy.lock().unwrap().underway, 0);
        let mut out = vec![Counts::default(); ROWS];
        t.take(&mut out);
        assert_eq!(out[0].n, 1);
        assert_eq!(out[0].ns, 3_000_000);
        assert_eq!(out[0].presenter_ns, 3_000_000);
        assert!(out[0].map_ns <= out[0].ns);
        assert_eq!((out[0].exact64, out[0].declined, out[0].failed), (1, 1, 1));
        assert_eq!(out[1].n, 0);
    }

    #[test]
    fn the_session_keeps_long_frames_apart() {
        let t = table();
        let site = here();
        let mut s = Session::new();
        t.record(
            site,
            Class::Card,
            64 << 10,
            4_000_000,
            0,
            Role::Presenter,
            false,
            false,
        );
        t.record(
            site,
            Class::Card,
            64 << 10,
            6_000_000,
            0,
            Role::Presenter,
            false,
            false,
        );
        assert_eq!(s.take(&t), [2, 10_000]);
        s.close(true);
        assert_eq!(s.take(&t), [0, 0]);
        s.close(false);
        t.record(
            site,
            Class::Card,
            64 << 10,
            1_000_000,
            0,
            Role::Layer,
            false,
            false,
        );
        assert_eq!(s.take(&t), [1, 1_000]);
        s.close(false);
        assert_eq!(s.frames, [2, 1]);
        assert_eq!(s.frames_with, [1, 1]);
        assert_eq!(
            (s.rows[1][0].n, s.rows[1][0].ns, s.rows[1][0].max_ns),
            (2, 10_000_000, 6_000_000)
        );
        assert_eq!((s.rows[0][0].n, s.rows[0][0].ns), (1, 1_000_000));
        let line = s.frame_line(&t, [0, 0]);
        assert!(
            line.starts_with("hitch buffers: this frame's timed buffer creations 1 "),
            "{line}"
        );
        assert!(line.contains("card, committed at times.rs:"), "{line}");
        let [kinds, places] = s.summary(&t, 50.0, "so far");
        assert!(
            kinds.contains("2 frames under 50 ms with 1 timed creations"),
            "{kinds}"
        );
        assert!(kinds.contains("1 frames at or over it with 2"), "{kinds}");
        assert!(kinds.contains("card, committed 3 (11.0 ms"), "{kinds}");
        assert!(places.contains("[in long frames 2, 10.0 ms]"), "{places}");
        // Nothing that would be read as the hitch line or the 5 s present line.
        for l in [&line, &kinds, &places] {
            assert!(!l.contains("hitch: a frame of") && !l.contains("times between presents"));
        }
    }

    #[test]
    fn an_empty_frame_says_none() {
        let t = table();
        let mut s = Session::new();
        s.take(&t);
        assert!(s.frame_line(&t, [3, 400]).ends_with("by time: none"));
        let [kinds, places] = s.summary(&t, 50.0, "at exit");
        assert!(kinds.ends_with("none") && places.ends_with("none"));
    }
}

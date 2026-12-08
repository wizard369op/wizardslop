//! Markers of where the card is in the frame (`LARP_MARKERS=1`, and on by
//! itself with device-removed data, `LARP_D3D12_DRED`; `LARP_MARKERS=0`
//! keeps them off then too).
//!
//! The host lists get `BeginEvent` / `EndEvent` pairs around the title's
//! render phases (the zones `crate::cardzones` names, where the build has
//! the phase hook) and, inside them, around the layer's own passes: the
//! upscalers, frame generation, the present's copy, the depth twins, the
//! ray-tracing builds, the layer's own lists of sends, preludes and copies
//! back. The host queues get one around each submission's
//! `ExecuteCommandLists`. Each event's data is the public PIX form for a
//! plain string: metadata 0 and a UTF-16 string with its closing NUL, the
//! size in bytes with the NUL (WinPixEventRuntime's
//! `WINPIX_EVENT_UNICODE_VERSION`, MIT; no runtime linked). PIX shows them
//! in a GPU or timing capture as a tree.
//!
//! With device-removed data on, D3D12 records every `BeginEvent` and
//! `EndEvent` of a list as a breadcrumb (`D3D12_AUTO_BREADCRUMB_OP_BEGINEVENT`,
//! `_ENDEVENT`) and, with breadcrumb contexts on (DRED 1.2,
//! `ID3D12DeviceRemovedExtendedDataSettings1::SetBreadcrumbContextEnablement`),
//! the string of each beside its place in the history. The report of a
//! removed device walks a stopped list's history up to the command the card
//! had not finished, keeping the events still open there, and names the
//! innermost: "card was in: <phase> > <pass>" ([`open_at`]). Where the
//! runtime kept no strings the names come from this module's own record
//! of each list's events, in the order they were begun ([`begun`]).
//!
//! Off: one load of a flag where a mark is placed, nothing recorded. On: a
//! begin or an end only where the phase or the pass changes (a few dozen
//! a frame), each name encoded once for the run; the record of a list is a
//! vector of small numbers that keeps its room from one recording to the
//! next.
//!
//! AMD's own tools (Radeon GPU Profiler, Radeon GPU Detective) take
//! application markers from the driver; D3D12 passes these to the driver
//! only on an Agility SDK of version 1.721 or later with the device's user
//! annotations in driver mode, which the Agility SDK larp ships (1.620)
//! does not have.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12GraphicsCommandList};
use windows::core::Interface;

use crate::host::HostList;

/// PIX's metadata for an event whose data is a NUL-terminated UTF-16
/// string (`WINPIX_EVENT_UNICODE_VERSION`). D3D12 keeps such a string as
/// the breadcrumb's context.
pub(crate) const UNICODE: u32 = 0;

/// The breadcrumb ops of an event's begin and end
/// (`D3D12_AUTO_BREADCRUMB_OP_BEGINEVENT`, `_ENDEVENT`).
pub(crate) const OP_BEGIN: i32 = 1;
pub(crate) const OP_END: i32 = 2;

/// The layer's frame generation, around what it records into its own list.
pub(crate) const FRAME_GENERATION: &str = "layer: frame generation";

/// Whether markers are recorded in this run.
#[inline(always)]
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| wanted(std::env::var("LARP_MARKERS").ok().as_deref(), crate::host::dred_on()))
}

/// [`on`] from `LARP_MARKERS` and whether device-removed data is on: `0`
/// or `off` is off, unset or empty follows the device-removed data, any
/// other value is on.
fn wanted(value: Option<&str>, dred: bool) -> bool {
    match value.map(str::trim) {
        None | Some("") => dred,
        Some("0") | Some("off") => false,
        Some(_) => true,
    }
}

/// `text` as a PIX string event's data: UTF-16 with a closing NUL. Its size
/// for `BeginEvent` is [`bytes`].
pub(crate) fn encode(text: &str) -> Box<[u16]> {
    text.encode_utf16().chain([0]).collect()
}

/// The size `BeginEvent` is given for an encoded string: its bytes, the
/// NUL's too.
pub(crate) fn bytes(wide: &[u16]) -> u32 {
    (wide.len() * 2) as u32
}

/// An encoded name's text again: up to the first NUL (the tests' check of
/// the form).
#[cfg(test)]
fn decode(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

/// A list's events this recording: the names begun, in order, and how
/// many are open.
#[derive(Default)]
struct Record {
    begun: Vec<u16>,
    open: u32,
}

/// Most events a list's record keeps; past them its begins are recorded
/// and not kept (a list that is never opened anew through this module).
const RECORD_MOST: usize = 1 << 16;

/// New event names said in the log, at most.
const NAMES_SAID: usize = 64;

#[derive(Default)]
struct State {
    /// Each name's number by its text's place and length.
    ids: HashMap<(usize, usize), u16>,
    /// The names by number, and each encoded once for the run.
    names: Vec<(&'static str, &'static [u16])>,
    /// Each list's record, by the list's interface pointer.
    lists: HashMap<usize, Record>,
}

impl State {
    /// `name`'s number, encoding it the first time.
    fn id(&mut self, name: &'static str) -> u16 {
        let key = (name.as_ptr() as usize, name.len());
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let id = self.names.len().min(u16::MAX as usize) as u16;
        if self.names.len() < u16::MAX as usize {
            self.names.push((name, Box::leak(encode(name))));
            // (a few dozen in a run: the phases the title records and the
            // layer's passes; says the markers are being placed)
            if self.names.len() <= NAMES_SAID {
                tracing::info!(count = self.names.len(), "markers: first event named {name:?}");
            }
        }
        self.ids.insert(key, id);
        id
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens an event named `name` on `list`, kept in its record.
fn begin(list: &ID3D12GraphicsCommandList, name: &'static str) {
    let wide = {
        let mut s = state();
        let id = s.id(name);
        let wide = s.names.get(id as usize).map_or(&[0u16][..], |n| n.1);
        let record = s.lists.entry(list.as_raw() as usize).or_default();
        if record.begun.len() < RECORD_MOST {
            record.begun.push(id);
        }
        record.open += 1;
        wide
    };
    // SAFETY: an open list; the string lives for the run and is copied
    // when recorded.
    unsafe { list.BeginEvent(UNICODE, Some(wide.as_ptr().cast()), bytes(wide)) };
}

/// Closes the innermost event open on `list`, if one is.
fn end(list: &ID3D12GraphicsCommandList) {
    {
        let mut s = state();
        let Some(record) = s.lists.get_mut(&(list.as_raw() as usize)) else {
            return;
        };
        if record.open == 0 {
            return;
        }
        record.open -= 1;
    }
    // SAFETY: an open list with an event open.
    unsafe { list.EndEvent() };
}

/// Closes every event open on `list`.
fn end_all(list: &ID3D12GraphicsCommandList) {
    let open = {
        let mut s = state();
        s.lists.get_mut(&(list.as_raw() as usize)).map_or(0, |r| std::mem::take(&mut r.open))
    };
    for _ in 0..open {
        // SAFETY: an open list with these events open.
        unsafe { list.EndEvent() };
    }
}

/// `list` was opened anew: its record starts empty (its room kept).
fn fresh(list: &ID3D12GraphicsCommandList) {
    if let Some(record) = state().lists.get_mut(&(list.as_raw() as usize)) {
        record.begun.clear();
        record.open = 0;
    }
}

/// The names of the events begun on the list `list` (an interface
/// pointer) in its last recording, in order.
pub(crate) fn begun(list: usize) -> Vec<&'static str> {
    let s = state();
    s.lists.get(&list).map_or_else(Vec::new, |r| {
        r.begun.iter().filter_map(|&id| s.names.get(id as usize).map(|n| n.0)).collect()
    })
}

/// What a host list has open: the phase's and the pass's keys ([`key`]; 0:
/// none).
#[derive(Default)]
pub(crate) struct OnList {
    phase: AtomicUsize,
    pass: AtomicUsize,
}

/// A name's key for [`OnList`]: its place and length; 0 for none.
fn key(name: Option<&'static str>) -> usize {
    name.map_or(0, |n| (n.as_ptr() as usize) ^ (n.len() << 48) | 1)
}

/// Before work is recorded into `list`: `pass` is the layer's pass it
/// belongs to (`None`: the title's own work), under the title's phase this
/// thread records. Events open and close where either changes.
#[inline(always)]
pub(crate) fn at(list: &HostList, pass: Option<&'static str>) {
    if on() {
        moved(list, crate::cardzones::title_phase(), pass);
    }
}

fn moved(list: &HostList, phase: Option<&'static str>, pass: Option<&'static str>) {
    let m = &list.markers;
    let (phase_key, pass_key) = (key(phase), key(pass));
    let phase_changed = m.phase.load(Ordering::Relaxed) != phase_key;
    if !phase_changed && m.pass.load(Ordering::Relaxed) == pass_key {
        return;
    }
    if m.pass.swap(0, Ordering::Relaxed) != 0 {
        end(&list.list);
    }
    if phase_changed {
        if m.phase.swap(phase_key, Ordering::Relaxed) != 0 {
            end(&list.list);
        }
        if let Some(phase) = phase {
            begin(&list.list, phase);
        }
    }
    if let Some(pass) = pass {
        begin(&list.list, pass);
        m.pass.store(pass_key, Ordering::Relaxed);
    }
}

/// `list` was opened for a recording.
pub(crate) fn opened(list: &HostList) {
    if on() {
        list.markers.phase.store(0, Ordering::Relaxed);
        list.markers.pass.store(0, Ordering::Relaxed);
        fresh(&list.list);
    }
}

/// Before `list` is closed: what is open closes.
pub(crate) fn closing(list: &HostList) {
    if on() {
        list.markers.phase.store(0, Ordering::Relaxed);
        list.markers.pass.store(0, Ordering::Relaxed);
        end_all(&list.list);
    }
}

/// At the start of a list of the layer's own (`crate::cardzones::layer`),
/// just opened: one event named `name` around all of it.
pub(crate) fn layer(list: &ID3D12GraphicsCommandList, name: &'static str) {
    if on() {
        fresh(list);
        begin(list, name);
    }
}

/// Before a list [`layer`] began is closed.
pub(crate) fn layer_close(list: &ID3D12GraphicsCommandList) {
    if on() {
        end_all(list);
    }
}

/// An event named `name` around what `queue` is sent in `send` (no
/// breadcrumbs: D3D12 keeps a queue's events for captures only).
pub(crate) fn on_queue<T>(queue: &ID3D12CommandQueue, name: &'static str, send: impl FnOnce() -> T) -> T {
    if !on() {
        return send();
    }
    let wide = {
        let mut s = state();
        let id = s.id(name);
        s.names.get(id as usize).map_or(&[0u16][..], |n| n.1)
    };
    // SAFETY: our queue; the string lives for the run.
    unsafe { queue.BeginEvent(UNICODE, Some(wide.as_ptr().cast()), bytes(wide)) };
    let sent = send();
    // SAFETY: the event just begun.
    unsafe { queue.EndEvent() };
    sent
}

/// The events open where a list stopped: its breadcrumb `history` (the
/// ops' values), `done` of them finished. Each begin's name is the
/// runtime's context string for its place in the history, if it kept one
/// (`contexts`: place and string), else the next of `begun` (this module's
/// record of the list, in order), else "an unnamed event". Outermost
/// first.
pub(crate) fn open_at(history: &[i32], done: usize, contexts: &[(u32, String)], begun: &[&str]) -> Vec<String> {
    let mut open = Vec::new();
    let mut next = 0;
    for (at, &op) in history.iter().enumerate().take(done) {
        match op {
            OP_BEGIN => {
                let name = contexts
                    .iter()
                    .find(|(place, _)| *place as usize == at)
                    .map(|(_, text)| text.clone())
                    .or_else(|| begun.get(next).map(|n| (*n).to_owned()))
                    .unwrap_or_else(|| "an unnamed event".to_owned());
                next += 1;
                open.push(name);
            }
            OP_END => {
                open.pop();
            }
            _ => {}
        }
    }
    open
}

/// A breadcrumb op's name, as D3D12 names it (`D3D12_AUTO_BREADCRUMB_OP`).
pub(crate) fn op_name(op: i32) -> &'static str {
    const NAMES: [&str; 49] = [
        "SetMarker",
        "BeginEvent",
        "EndEvent",
        "DrawInstanced",
        "DrawIndexedInstanced",
        "ExecuteIndirect",
        "Dispatch",
        "CopyBufferRegion",
        "CopyTextureRegion",
        "CopyResource",
        "CopyTiles",
        "ResolveSubresource",
        "ClearRenderTargetView",
        "ClearUnorderedAccessView",
        "ClearDepthStencilView",
        "ResourceBarrier",
        "ExecuteBundle",
        "Present",
        "ResolveQueryData",
        "BeginSubmission",
        "EndSubmission",
        "DecodeFrame",
        "ProcessFrames",
        "AtomicCopyBufferUint",
        "AtomicCopyBufferUint64",
        "ResolveSubresourceRegion",
        "WriteBufferImmediate",
        "DecodeFrame1",
        "SetProtectedResourceSession",
        "DecodeFrame2",
        "ProcessFrames1",
        "BuildRaytracingAccelerationStructure",
        "EmitRaytracingAccelerationStructurePostbuildInfo",
        "CopyRaytracingAccelerationStructure",
        "DispatchRays",
        "InitializeMetaCommand",
        "ExecuteMetaCommand",
        "EstimateMotion",
        "ResolveMotionVectorHeap",
        "SetPipelineState1",
        "InitializeExtensionCommand",
        "ExecuteExtensionCommand",
        "DispatchMesh",
        "EncodeFrame",
        "ResolveEncoderOutputMetadata",
        "Barrier",
        "BeginCommandList",
        "DispatchGraph",
        "SetProgram",
    ];
    usize::try_from(op).ok().and_then(|i| NAMES.get(i)).copied().unwrap_or("an op of a later D3D12")
}

/// The "card was in" text for a list that stopped at command `done` of
/// its `history` on the queue `queue`: the open events ([`open_at`]),
/// innermost last, the command it had not finished and the last it had.
pub(crate) fn card_was_in(queue: &str, history: &[i32], done: usize, contexts: &[(u32, String)], begun: &[&str]) -> String {
    let open = open_at(history, done, contexts, begun);
    let place = if open.is_empty() { "no marker open".to_owned() } else { open.join(" > ") };
    let at = history.get(done).map_or("past its end", |&op| op_name(op));
    // (markers and events are no work of the card's)
    let last = history[..done.min(history.len())]
        .iter()
        .rposition(|&op| !matches!(op, 0 | OP_BEGIN | OP_END))
        .map_or("none", |i| op_name(history[i]));
    format!(
        "card was in: {place} ({queue} queue, command {done} of {}: {at}, last done {last})",
        history.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARK: i32 = 0;
    const DRAW: i32 = 4;
    const DISPATCH: i32 = 6;
    const BARRIER: i32 = 15;

    #[test]
    fn the_switch() {
        assert!(!wanted(None, false));
        assert!(wanted(None, true));
        assert!(wanted(Some(""), true));
        assert!(!wanted(Some(""), false));
        assert!(wanted(Some("1"), false));
        assert!(!wanted(Some("0"), true));
        assert!(!wanted(Some(" off "), true));
        assert!(wanted(Some("yes"), false));
    }

    #[test]
    fn a_name_is_pix_unicode() {
        let wide = encode("layer: upscaler (FSR)");
        assert_eq!(*wide.last().unwrap(), 0, "closing NUL");
        assert_eq!(wide.len(), "layer: upscaler (FSR)".len() + 1);
        assert_eq!(bytes(&wide), 2 * ("layer: upscaler (FSR)".len() as u32 + 1));
        assert_eq!(decode(&wide), "layer: upscaler (FSR)");
        // Not ASCII: UTF-16 units, the NUL counted.
        let wide = encode("é > ü");
        assert_eq!(wide.len(), 6);
        assert_eq!(bytes(&wide), 12);
        assert_eq!(decode(&wide), "é > ü");
        assert_eq!(UNICODE, 0);
    }

    #[test]
    fn a_name_is_encoded_once() {
        static NAME: &str = "layer: a name for the test";
        let mut s = State::default();
        let a = s.id(NAME);
        let first = s.names[a as usize].1.as_ptr();
        let b = s.id(NAME);
        assert_eq!(a, b);
        assert_eq!(s.names.len(), 1);
        assert_eq!(s.names[b as usize].1.as_ptr(), first, "the same encoding, not made again");
    }

    #[test]
    fn the_open_events_at_the_stop() {
        // phase { pass { draw draw } } phase2 { draw [stop] draw }
        let history = [OP_BEGIN, OP_BEGIN, MARK, DRAW, DRAW, OP_END, OP_END, OP_BEGIN, BARRIER, MARK, DRAW, DRAW, OP_END];
        let begun = ["phase 3: one", "layer: upscaler (FSR)", "phase 4: two"];
        assert_eq!(open_at(&history, 4, &[], &begun), ["phase 3: one", "layer: upscaler (FSR)"]);
        assert_eq!(open_at(&history, 6, &[], &begun), ["phase 3: one"]);
        assert_eq!(open_at(&history, 11, &[], &begun), ["phase 4: two"]);
        assert!(open_at(&history, 0, &[], &begun).is_empty());
        assert!(open_at(&history, history.len(), &[], &begun).is_empty());
    }

    #[test]
    fn the_runtime_strings_come_first() {
        let history = [OP_BEGIN, DISPATCH, OP_BEGIN, DRAW, DRAW];
        let contexts = [(0, "phase 9: runtime".to_owned()), (2, "layer: present's copy".to_owned())];
        assert_eq!(open_at(&history, 4, &contexts, &["ours", "ours too"]), ["phase 9: runtime", "layer: present's copy"]);
        // A begin without a context takes our record's name of the same place.
        let contexts = [(0, "phase 9: runtime".to_owned())];
        assert_eq!(open_at(&history, 4, &contexts, &["ours", "ours too"]), ["phase 9: runtime", "ours too"]);
        // Neither: still counted, so the names after it stay in place.
        assert_eq!(open_at(&history, 4, &[], &["ours"]), ["ours", "an unnamed event"]);
    }

    #[test]
    fn an_extra_end_is_harmless() {
        let history = [OP_END, OP_BEGIN, DRAW];
        assert_eq!(open_at(&history, 3, &[], &["a"]), ["a"]);
    }

    #[test]
    fn the_line() {
        let history = [OP_BEGIN, OP_BEGIN, MARK, DRAW, DRAW, OP_END];
        let begun = ["phase 3: one", "layer: upscaler (FSR)"];
        assert_eq!(
            card_was_in("graphics", &history, 4, &[], &begun),
            "card was in: phase 3: one > layer: upscaler (FSR) (graphics queue, command 4 of 6: DrawIndexedInstanced, \
             last done DrawIndexedInstanced)"
        );
        assert_eq!(
            card_was_in("compute", &[DISPATCH], 0, &[], &[]),
            "card was in: no marker open (compute queue, command 0 of 1: Dispatch, last done none)"
        );
    }

    #[test]
    fn op_names() {
        assert_eq!(op_name(0), "SetMarker");
        assert_eq!(op_name(OP_BEGIN), "BeginEvent");
        assert_eq!(op_name(OP_END), "EndEvent");
        assert_eq!(op_name(42), "DispatchMesh");
        assert_eq!(op_name(45), "Barrier");
        assert_eq!(op_name(48), "SetProgram");
        assert_eq!(op_name(49), "an op of a later D3D12");
        assert_eq!(op_name(-1), "an op of a later D3D12");
    }
}

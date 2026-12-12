//! A small reserve of *unused* committed textures. Some views request the
//! very same description on many consecutive frames. With a reserve we can
//! pay the driver's creation cost on a worker before the next request.
//!
//! No used texture goes back in. The driver sees the very same creation call,
//! including the first layout, castable formats and clear bits. The object
//! is already in the memory account when it is taken. No name, view, layout
//! tracking or title contents follow it from any earlier user.
//!
//! Off by default. In report mode only measure which requests recur and
//! their summed caller times. In either mode the caller never waits for a
//! spare. One slow allocation cannot hold a lock the render thread needs.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

mod mix;
pub(super) mod strip;

pub(super) fn strip_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_TEXTURE_STRIP").is_ok_and(|v| v == "1"))
}

const MAX_SHAPES: usize = 64;
const MAX_SPARES: usize = 8;
const PER_SHAPE: usize = 2;
const MAX_SIZE: u64 = 8 << 20;
const MAX_AGE: u64 = 120;
const RECENT: u64 = 8;

#[derive(PartialEq, Debug, Clone, Copy)]
enum Mode {
    Off,
    Report,
    Prepare,
}

fn parse(raw: &str) -> Mode {
    match raw.trim() {
        "1" => Mode::Prepare,
        "report" => Mode::Report,
        _ => Mode::Off,
    }
}

static MODE: LazyLock<Mode> = LazyLock::new(|| parse(&std::env::var("LARP_TEXTURE_RESERVE").unwrap_or_default()));

pub(super) fn on() -> bool {
    *MODE != Mode::Off
}

/// Only the ordinary, fully committed, default heap path uses this type.
/// All the arguments that vary between two calls belong in the comparison.
/// The clear is the original five words, so +0, -0 and NaNs compare by bits.
#[derive(Clone, PartialEq)]
pub(super) struct Request {
    pub plain: D3D12_RESOURCE_DESC,
    pub state: u32,
    pub clear: Option<[u32; 5]>,
    pub formats: Vec<DXGI_FORMAT>,
}

pub(super) fn heap() -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }
}

impl Request {
    pub(super) fn description(&self) -> D3D12_RESOURCE_DESC1 {
        let d = self.plain;
        D3D12_RESOURCE_DESC1 {
            Dimension: d.Dimension,
            Alignment: d.Alignment,
            Width: d.Width,
            Height: d.Height,
            DepthOrArraySize: d.DepthOrArraySize,
            MipLevels: d.MipLevels,
            Format: d.Format,
            SampleDesc: d.SampleDesc,
            Layout: d.Layout,
            Flags: d.Flags,
            SamplerFeedbackMipRegion: D3D12_MIP_REGION::default(),
        }
    }

    pub(super) fn committed(&self, device: &ID3D12Device10) -> windows::core::Result<Option<ID3D12Resource>> {
        let mut texture = None;
        // SAFETY: a live device, the description and optional clear in the
        // host layout and an owned slice of formats, all live for the call.
        unsafe {
            device.CreateCommittedResource3(
                &heap(),
                D3D12_HEAP_FLAG_NONE,
                &self.description(),
                D3D12_BARRIER_LAYOUT(self.state as i32),
                self.clear.as_ref().map(|v| std::ptr::from_ref(v).cast()),
                None::<&ID3D12ProtectedResourceSession>,
                (!self.formats.is_empty()).then_some(self.formats.as_slice()),
                &mut texture,
            )
        }?;
        Ok(texture)
    }
}

/// Require demand on three nearby, distinct frames. A burst of hundreds of
/// the same texture at world entry alone must not trigger any preparation.
struct Seen {
    shape: Request,
    last: u64,
    frames: u8,
}

fn recurring(history: &mut Vec<Seen>, shape: &Request, now: u64) -> bool {
    if let Some(s) = history.iter_mut().find(|r| &r.shape == shape) {
        if now < s.last {
            return false;
        }
        if now - s.last > RECENT {
            s.frames = 1;
        } else if now > s.last {
            s.frames = s.frames.saturating_add(1);
        }
        s.last = now;
        return s.frames >= 3;
    }
    if history.len() == MAX_SHAPES {
        let oldest = history.iter().enumerate().min_by_key(|(_, s)| s.last).unwrap().0;
        history.swap_remove(oldest);
    }
    history.push(Seen { shape: shape.clone(), last: now, frames: 1 });
    false
}

struct Spare<T> {
    shape: Request,
    frame: u64,
    resource: T,
}

fn room<T>(stock: &[Spare<T>], shape: &Request) -> bool {
    stock.len() < MAX_SPARES && stock.iter().filter(|s| &s.shape == shape).count() < PER_SHAPE
}

fn pop<T>(stock: &mut Vec<Spare<T>>, key: &Request) -> Option<Spare<T>> {
    let index = stock.iter().position(|s| &s.shape == key)?;
    Some(stock.swap_remove(index))
}

static READY: Mutex<Vec<Spare<ID3D12Resource>>> = Mutex::new(Vec::new());
static HISTORY: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

#[derive(Default)]
struct Counts {
    made: AtomicU64,
    time: AtomicU64,
    repeats: AtomicU64,
    repeated_time: AtomicU64,
    taken: AtomicU64,
    skipped: AtomicU64,
    refused: AtomicU64,
    expired: AtomicU64,
    prepared: AtomicU64,
    worker_time: AtomicU64,
    failed: AtomicU64,
    history_busy: AtomicU64,
    ready_busy: AtomicU64,
}
static COUNT: LazyLock<Counts> = LazyLock::new(Counts::default);

/// Called only after the ordinary creation has succeeded.
pub(super) fn made(shape: Request, elapsed: Duration) {
    let us = elapsed.as_micros() as u64;
    COUNT.made.fetch_add(1, Relaxed);
    COUNT.time.fetch_add(us, Relaxed);
    let frame = crate::frame::current();
    if *MODE == Mode::Report {
        mix::record(&shape, frame, us);
    }
    let hot = match HISTORY.try_lock() {
        Ok(mut h) => recurring(&mut h, &shape, frame),
        Err(_) => {
            COUNT.history_busy.fetch_add(1, Relaxed);
            false
        }
    };
    if hot {
        COUNT.repeats.fetch_add(1, Relaxed);
        COUNT.repeated_time.fetch_add(us, Relaxed);
        if *MODE == Mode::Prepare {
            submit(shape, frame);
        }
    }
}

pub(super) fn take(shape: &Request) -> Option<ID3D12Resource> {
    if *MODE != Mode::Prepare {
        return None;
    }
    let s = match READY.try_lock() {
        Ok(mut stock) => pop(&mut stock, shape)?,
        Err(_) => {
            COUNT.ready_busy.fetch_add(1, Relaxed);
            return None;
        }
    };
    COUNT.taken.fetch_add(1, Relaxed);
    submit(s.shape, crate::frame::current());
    Some(s.resource)
}

fn submit(shape: Request, frame: u64) {
    static SEND: OnceLock<Option<SyncSender<(Request, u64)>>> = OnceLock::new();
    let send = SEND.get_or_init(|| {
        let (tx, rx) = sync_channel(16);
        match std::thread::Builder::new().name("larp-texture-reserve".into()).spawn(move || worker(rx)) {
            Ok(_) => Some(tx),
            Err(e) => {
                tracing::warn!(error = %e, "texture reserve: no worker, using ordinary creation");
                None
            }
        }
    });
    if send.as_ref().is_none_or(|tx| tx.try_send((shape, frame)).is_err()) {
        COUNT.skipped.fetch_add(1, Relaxed);
    }
}

/// The driver's allocation size is an estimate, just as in the texture
/// memory account. Leave at least 20% unused, even with a whole reserve
/// outstanding since the last budget sample. Missing figures disable it.
fn budget(bytes: u64, figures: Option<crate::cardmem::Figures>) -> bool {
    (1..=MAX_SIZE).contains(&bytes)
        && figures.is_some_and(|f| f.used.saturating_add(MAX_SIZE * MAX_SPARES as u64) <= f.budget / 10 * 8)
}

/// Move old resources out. A driver release under the lock can make a
/// concurrent request miss even if its own texture is ready.
fn prune<T>(stock: &mut Vec<Spare<T>>, now: u64, space: bool) -> Vec<Spare<T>> {
    let mut old = Vec::new();
    for i in (0..stock.len()).rev() {
        if !space || now.saturating_sub(stock[i].frame) >= MAX_AGE {
            old.push(stock.swap_remove(i));
        }
    }
    old
}

fn worker(rx: Receiver<(Request, u64)>) {
    // SAFETY: a priority hint on this thread only.
    unsafe {
        use windows::Win32::System::Threading::*;
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let Some(device) = crate::host::host().and_then(|h| h.device10()) else { return };
    let ready = || READY.lock().unwrap_or_else(|e| e.into_inner());
    let mut cooldown = 0;
    loop {
        let (shape, asked) = match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(work) => work,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let old = std::mem::take(&mut *ready());
                COUNT.expired.fetch_add(old.len() as u64, Relaxed);
                continue;
            }
        };
        let now = crate::frame::current();
        if now < cooldown || now.saturating_sub(asked) > RECENT {
            COUNT.skipped.fetch_add(1, Relaxed);
            continue;
        }
        let figures = crate::cardmem::held();
        let space = budget(1, figures);
        let (old, fits) = {
            let mut stock = ready();
            let old = prune(&mut stock, now, space);
            (old, room(&stock, &shape))
        };
        COUNT.expired.fetch_add(old.len() as u64, Relaxed);
        drop(old);
        if !fits {
            COUNT.skipped.fetch_add(1, Relaxed);
            continue;
        }
        if !space || !budget(super::host_bytes(shape.plain), figures) {
            COUNT.refused.fetch_add(1, Relaxed);
            continue;
        }
        let start = Instant::now();
        let made = shape.committed(device);
        COUNT.worker_time.fetch_add(start.elapsed().as_micros() as u64, Relaxed);
        let Ok(Some(resource)) = made else {
            COUNT.failed.fetch_add(1, Relaxed);
            cooldown = now.saturating_add(MAX_AGE);
            continue;
        };
        crate::hostmem::committed(crate::hostmem::Pool::Textures, &heap(), &resource);
        // One worker adds to stock. Callers can only remove from it.
        ready().push(Spare { shape, frame: now, resource });
        COUNT.prepared.fetch_add(1, Relaxed);
    }
}

pub(crate) fn report() {
    if strip_on() {
        strip::report();
    }
    if !on() {
        return;
    }
    if *MODE == Mode::Report {
        mix::report();
    }
    let c = &*COUNT;
    let get = |x: &AtomicU64| x.swap(0, Relaxed);
    let ms = |x: &AtomicU64| get(x) as f64 / 1000.0;
    tracing::info!(
        "texture reserve ({:?}), since last report: {} ordinary creations in {:.2} ms, {} recurring in {:.2} ms; \
         {} prepared in {:.2} worker ms, {} taken, {} expired, {} deferred or full, {} size or budget refusals, {} failed, \
         {} history checks and {} lookups missed while busy",
        *MODE,
        get(&c.made),
        ms(&c.time),
        get(&c.repeats),
        ms(&c.repeated_time),
        get(&c.prepared),
        ms(&c.worker_time),
        get(&c.taken),
        get(&c.expired),
        get(&c.skipped),
        get(&c.refused),
        get(&c.failed),
        get(&c.history_busy),
        get(&c.ready_busy)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(n: u64) -> Request {
        Request {
            plain: D3D12_RESOURCE_DESC { Width: n, Height: 128, MipLevels: 1, ..Default::default() },
            state: 8,
            clear: None,
            formats: vec![DXGI_FORMAT(28), DXGI_FORMAT(29)],
        }
    }

    fn spare(n: u64, frame: u64, id: u64) -> Spare<u64> {
        Spare { shape: shape(n), frame, resource: id }
    }

    #[test]
    fn only_explicit_prepare_makes_resources() {
        assert_eq!(parse("1"), Mode::Prepare);
        assert_eq!(parse(" report "), Mode::Report);
        for s in ["", "0", "on", "both", "2", "REPORT"] {
            assert_eq!(parse(s), Mode::Off);
        }
    }

    #[test]
    fn a_burst_of_requests_does_not_train_the_reserve_in_one_frame() {
        let mut h = vec![];
        for _ in 0..500 {
            assert!(!recurring(&mut h, &shape(80), 100));
        }
        assert!(!recurring(&mut h, &shape(80), 101));
        assert!(!recurring(&mut h, &shape(80), 99)); // a delayed caller
        assert!(!recurring(&mut h, &shape(81), 102));
        assert!(recurring(&mut h, &shape(80), 102));
        assert!(recurring(&mut h, &shape(80), 102));
        assert!(!recurring(&mut h, &shape(80), 103 + RECENT));
    }

    #[test]
    fn history_is_bounded_under_churn() {
        let mut h = vec![];
        for i in 1..1000 {
            assert!(!recurring(&mut h, &shape(i), i));
        }
        assert_eq!(h.len(), MAX_SHAPES);
        assert!(!h.iter().any(|s| s.last <= 999 - MAX_SHAPES as u64));
    }

    #[test]
    fn a_fresh_resource_can_only_be_consumed_once_and_only_by_its_description() {
        let mut s = vec![spare(512, 1, 32)];
        let key = shape(512);
        let mut other = key.clone();
        other.plain.MipLevels = 2;
        assert!(pop(&mut s, &other).is_none());
        let mut other = key.clone();
        other.plain.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        assert!(pop(&mut s, &other).is_none());
        let mut other = key.clone();
        other.state ^= 1;
        assert!(pop(&mut s, &other).is_none());
        let mut other = key.clone();
        other.formats.reverse();
        assert!(pop(&mut s, &other).is_none());
        let mut other = key.clone();
        other.clear = Some([0; 5]);
        assert!(pop(&mut s, &other).is_none());
        s[0].shape.clear = Some([0, 0, 0, 0, 0x8000_0000]);
        assert!(pop(&mut s, &other).is_none());
        other.clear = s[0].shape.clear;
        assert_eq!(pop(&mut s, &other).unwrap().resource, 32);
        assert!(pop(&mut s, &other).is_none());
    }

    #[test]
    fn spare_limits_and_aging() {
        let mut s = vec![spare(32, 100, 0), spare(32, 101, 1)];
        assert!(!room(&s, &shape(32)));
        assert!(room(&s, &shape(64)));
        for n in 2..MAX_SPARES as u64 {
            s.push(spare(64 + n, 102, n));
        }
        assert!(!room(&s, &shape(64)));
        let old = prune(&mut s, 100 + MAX_AGE, true);
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].resource, 0);
        assert!(room(&s, &shape(32)));
        assert_eq!(prune(&mut s, 101 + MAX_AGE, false).len(), MAX_SPARES - 1);
        assert!(s.is_empty());
    }

    #[test]
    fn eviction_hands_back_resources_for_release_outside_the_lock() {
        use std::sync::Arc;
        let token = Arc::new(());
        let mut stock = vec![
            Spare { shape: shape(16), frame: 1, resource: token.clone() },
            Spare { shape: shape(16), frame: 80, resource: token.clone() },
            Spare { shape: shape(80), frame: 2, resource: token.clone() },
        ];
        let old = prune(&mut stock, MAX_AGE + 2, true);
        assert_eq!(stock.len(), 1);
        assert_eq!(stock[0].frame, 80);
        assert_eq!(Arc::strong_count(&token), 4);
        drop(old);
        assert_eq!(Arc::strong_count(&token), 2);
    }

    #[test]
    fn no_budget_reading_no_reserve() {
        let cap = 1000 << 20;
        let fig = |used| Some(crate::cardmem::Figures { budget: cap, system: cap, used });
        assert!(!budget(1, None));
        assert!(!budget(0, fig(0)));
        assert!(!budget(MAX_SIZE + 1, fig(0)));
        assert!(budget(MAX_SIZE, fig(736 << 20)));
        assert!(!budget(1, fig((736 << 20) + 1)));
        assert!(!budget(1, fig(u64::MAX)));
    }
}

//! Intel XeSS frame generation: the third frame generator, beside DLSS's and
//! FSR's ([`crate::dlssfg`]), picked as the frame generator in the layer's
//! settings (Settings, Display in the launcher; `xess`, or 3, for the
//! generator) with the count of pictures (2x to 4x, within what Intel's runtime
//! offers on the card: 2x on cards other than Intel's). It is Intel's `libxess_fg.dll` with its latency
//! library `libxell.dll`, loaded from the folder XeSS upscaling's runtime is
//! looked for in ([`crate::xess`]: `xess\` beside `larp.exe`, `larp.exe`'s own
//! folder, or the folder `LARP_XESS_PATH` names) and only when the generator is
//! picked: a run that never picks it never touches Intel's runtime.
//!
//! Unlike DLSS's and FSR's, which this layer drives by hand and paces itself,
//! XeSS frame generation is a swap chain: Intel's proxy is made in place of
//! ours when the swap chain is made ([`swap_chain`], at the title's first
//! present) and generates and paces the pictures itself at each present. So the
//! generator is chosen for the run: picked later, it takes over at the next
//! start, and while Intel's swap chain presents, DLSS and FSR frame generation
//! stay off (one generator at a time). The count is taken while it runs: 0 lets
//! the proxy pass the title's frames through, 1 to 3 is given to it
//! (`xefgSwapChainSetNumInterpolatedFrames`) within its most.
//!
//! Each frame's inputs are the ones the layer's upscaler dispatch gives frame
//! generation ([`crate::dlssfg::dispatched`]: our copies of its depth and
//! motion vectors, its jitter and motion-vector scale, the camera), so it works
//! with any upscaler of the layer's (DLSS, FSR, XeSS), not with the title's
//! own. They are tagged on the list that copies the frame into the back buffer
//! ([`tag`]), at the point where the title's picture is in the back buffer and
//! none of its interface planes is over it yet: that back buffer is the picture
//! without the interface (the HUD-less colour), of the back buffer's size
//! whatever the picture's own (Intel's swap chain takes no other). Where the
//! interface is no plane, the colour [`crate::hudless`] copied in front of the
//! title's interface composite is the HUD-less colour where it has the back
//! buffer's format: as it is at the back buffer's size, else drawn scaled into
//! a texture of that size ([`scaled_hudless`]) the way the picture is drawn into
//! the back buffer; else none is tagged. UI composition stays off, as Intel's
//! guide advises first: the interface is interpolated.
//!
//! XeSS frame generation needs XeLL's latency reduction on ("Frame generation
//! will be disabled if XeLL is not initialized and enabled",
//! `xess_fg_developer_guide`): it is on while pictures are asked for, each
//! frame's id is given to `xellSleep` first, after the present on the
//! presenting thread, and XeLL's markers and the present carry the same id.
//! NVIDIA Reflex pauses meanwhile ([`crate::reflex`]): no second latency
//! reduction.
//!
//! Ported from larp-amd (github.com/iceboerg00/larp-amd, GPL-3.0, as larp):
//! its `crates/larp-gpu/src/xefg.rs` (commits e1a7de8a and d4dbf229), itself
//! ported from MrEikka/jaxe (GPL-3.0) `crates/jaxe-gpu/src/xefg.rs`, and
//! Not4Eric's fix there (53134c91, larp-amd pull request 288): the back buffer
//! as the HUD-less colour where the picture is drawn into it scaled. Changed
//! here: the generator and count come from the layer's settings, the runtime
//! from XeSS's folder, the swap chain is made only where the card takes it,
//! the HUD-less colour is always of the back buffer's size (scaled to it where
//! need be), and the title's frame time is given (`frameRenderTime`, with which
//! Intel's runtime checks its pacing on cards other than Intel's).

use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
    D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATES, ID3D12CommandQueue, ID3D12GraphicsCommandList,
    ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{DXGI_SWAP_CHAIN_DESC1, IDXGIFactory2, IDXGISwapChain3, IDXGISwapChain4};
use windows::core::{GUID, Interface};

type Handle = *mut c_void;
type LogFn = unsafe extern "C" fn(*const c_char, u32, *mut c_void);

const SUCCESS: i32 = 0;
// xefg_swapchain.h, xefg_swapchain_d3d12.h, xell.h (XeSS SDK 3.0.2).
const INIT_INVERTED_DEPTH: u32 = 1 << 0;
const INIT_HIGH_RES_MV: u32 = 1 << 2;
const INIT_JITTERED_MV: u32 = 1 << 4;
const RES_HUDLESS_COLOR: u32 = 0;
const RES_DEPTH: u32 = 1;
const RES_MOTION_VECTOR: u32 = 2;
const RV_ONLY_NOW: u32 = 1;
/// `XEFG_SWAPCHAIN_UI_MODE_AUTO`: what UI composition would use, by the inputs tagged; composition itself stays off
/// (the SDK's default), so the interface is interpolated.
const UI_MODE_AUTO: u32 = 0;
const LOG_WARNING: u32 = 2;
const XELL_SIMULATION_START: u32 = 0;
const XELL_SIMULATION_END: u32 = 1;
const XELL_RENDERSUBMIT_START: u32 = 2;
const XELL_RENDERSUBMIT_END: u32 = 3;
const XELL_PRESENT_START: u32 = 4;
const XELL_PRESENT_END: u32 = 5;
/// `XEFG_SWAPCHAIN_USE_MAX_SUPPORTED_INTERPOLATED_FRAMES`.
const MOST_SUPPORTED: u32 = u32::MAX;

/// The most pictures generated to one of the title's the settings ask (4x).
const MOST_ASKED: u32 = 3;

/// `xefg_swapchain_d3d12_init_params_t` (packed to 8).
#[repr(C)]
struct InitParams {
    application_swap_chain: *mut c_void,
    init_flags: u32,
    max_interpolated_frames: u32,
    creation_node_mask: u32,
    visible_node_mask: u32,
    temp_buffer_heap: *mut c_void,
    buffer_heap_offset: u64,
    temp_texture_heap: *mut c_void,
    texture_heap_offset: u64,
    pipeline_library: *mut c_void,
    ui_mode: u32,
}

/// `xefg_swapchain_d3d12_resource_data_t`.
#[repr(C)]
struct ResourceData {
    kind: u32,
    validity: u32,
    base: [u32; 2],
    size: [u32; 2],
    resource: *mut c_void,
    incoming_state: i32,
}

/// `xefg_swapchain_frame_constant_data_t`.
#[repr(C)]
struct FrameConstants {
    view: [f32; 16],
    projection: [f32; 16],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    reset_history: u32,
    frame_render_time: f32,
}

/// `xefg_swapchain_present_status_t`.
#[repr(C)]
#[derive(Default)]
struct PresentStatus {
    frames_presented: u32,
    frame_gen_result: i32,
    is_frame_gen_enabled: u32,
}

/// `xefg_swapchain_properties_t`.
#[repr(C)]
#[derive(Default)]
struct Properties {
    required_descriptor_count: u32,
    temp_buffer_heap_size: u64,
    temp_texture_heap_size: u64,
    constant_buffer_size: u64,
    max_supported_interpolations: u32,
}

/// `xefg_swapchain_version_t`.
#[repr(C)]
#[derive(Default)]
struct Version {
    major: u16,
    minor: u16,
    patch: u16,
    reserved: u16,
}

/// `xell_sleep_params_t`: the interval, then `bLowLatencyMode` (bit 0) and `bLowLatencyBoost` (bit 1).
#[repr(C)]
struct SleepParams {
    minimum_interval_us: u32,
    bits: u32,
}

const _: () = {
    assert!(size_of::<InitParams>() == 72);
    assert!(std::mem::offset_of!(InitParams, temp_buffer_heap) == 24);
    assert!(std::mem::offset_of!(InitParams, ui_mode) == 64);
    assert!(size_of::<ResourceData>() == 40);
    assert!(std::mem::offset_of!(ResourceData, resource) == 24);
    assert!(size_of::<FrameConstants>() == 152);
    assert!(size_of::<Properties>() == 40);
    assert!(std::mem::offset_of!(Properties, max_supported_interpolations) == 32);
    assert!(size_of::<PresentStatus>() == 12);
    assert!(size_of::<SleepParams>() == 8);
};

struct Api {
    create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    destroy: unsafe extern "C" fn(Handle) -> i32,
    set_logging: unsafe extern "C" fn(Handle, u32, LogFn, *mut c_void) -> i32,
    set_latency: unsafe extern "C" fn(Handle, Handle) -> i32,
    init_from_desc:
        unsafe extern "C" fn(Handle, HWND, *const DXGI_SWAP_CHAIN_DESC1, *const c_void, *mut c_void, *mut c_void, *const InitParams) -> i32,
    swap_chain_ptr: unsafe extern "C" fn(Handle, *const GUID, *mut *mut c_void) -> i32,
    properties: unsafe extern "C" fn(Handle, *mut Properties) -> i32,
    set_interpolated: unsafe extern "C" fn(Handle, u32) -> i32,
    set_enabled: unsafe extern "C" fn(Handle, u32) -> i32,
    tag_resource: unsafe extern "C" fn(Handle, *mut c_void, u32, *const ResourceData) -> i32,
    tag_constants: unsafe extern "C" fn(Handle, u32, *const FrameConstants) -> i32,
    set_present_id: unsafe extern "C" fn(Handle, u32) -> i32,
    last_status: unsafe extern "C" fn(Handle, *mut PresentStatus) -> i32,
    xell_create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    xell_destroy: unsafe extern "C" fn(Handle) -> i32,
    xell_sleep_mode: unsafe extern "C" fn(Handle, *const SleepParams) -> i32,
    xell_sleep: unsafe extern "C" fn(Handle, u32) -> i32,
    xell_marker: unsafe extern "C" fn(Handle, u32, u32) -> i32,
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();
static VERSION: OnceLock<String> = OnceLock::new();

/// The frame generation library's file name, and its latency library's.
pub(crate) const LIBRARY: &str = "libxess_fg.dll";
pub(crate) const LATENCY_LIBRARY: &str = "libxell.dll";

/// The folder of Intel's runtime: the one `LARP_XESS_PATH` names; without it, the first of `xess\` beside
/// `larp.exe` and `larp.exe`'s own folder that holds both libraries (as [`crate::xess`] looks for its own).
fn folder() -> Result<std::path::PathBuf, String> {
    if let Some(folder) = std::env::var("LARP_XESS_PATH").ok().filter(|p| !p.trim().is_empty()) {
        return Ok(std::path::PathBuf::from(folder.trim().trim_end_matches(['\\', '/'])));
    }
    let program = crate::ffx::program_folder();
    [program.as_ref().map(|p| p.join("xess")), program]
        .into_iter()
        .flatten()
        .find(|folder| folder.join(LIBRARY).is_file() && folder.join(LATENCY_LIBRARY).is_file())
        .ok_or_else(|| {
            format!("no {LIBRARY} and {LATENCY_LIBRARY} in xess\\ beside larp.exe or beside larp.exe, and LARP_XESS_PATH unset")
        })
}

// Each export is transmuted to the type of the `Api` field it fills, which the macro below leaves to inference.
#[allow(clippy::missing_transmute_annotations)]
fn load() -> Result<Api, String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
    let dir = folder()?;
    let open = |name: &str| -> Result<_, String> {
        let path = dir.join(name);
        let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
        // SAFETY: a terminated path.
        let module = unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if module.is_null() { Err(format!("{} did not load", path.display())) } else { Ok(module) }
    };
    // XeLL first: Intel's swap chain finds it loaded.
    let xell = open(LATENCY_LIBRARY)?;
    let fg = open(LIBRARY)?;
    let find = |m, name: &CStr| -> Result<usize, String> {
        // SAFETY: a loaded module and a terminated name.
        unsafe { GetProcAddress(m, name.as_ptr().cast()) }.map(|f| f as usize).ok_or_else(|| format!("no {}", name.to_string_lossy()))
    };
    macro_rules! f {
        ($m:expr, $n:literal) => {
            // SAFETY: the SDK's export of the field's signature (xefg_swapchain.h, xefg_swapchain_d3d12.h, xell.h,
            // xell_d3d12.h).
            unsafe { std::mem::transmute::<usize, _>(find($m, $n)?) }
        };
    }
    let mut v = Version::default();
    let get_version: unsafe extern "C" fn(*mut Version) -> i32 = f!(fg, c"xefgSwapChainGetVersion");
    // SAFETY: room for the answer.
    if unsafe { get_version(&mut v) } == SUCCESS {
        let _ = VERSION.set(format!("{}.{}.{}", v.major, v.minor, v.patch));
    }
    Ok(Api {
        create: f!(fg, c"xefgSwapChainD3D12CreateContext"),
        destroy: f!(fg, c"xefgSwapChainDestroy"),
        set_logging: f!(fg, c"xefgSwapChainSetLoggingCallback"),
        set_latency: f!(fg, c"xefgSwapChainSetLatencyReduction"),
        init_from_desc: f!(fg, c"xefgSwapChainD3D12InitFromSwapChainDesc"),
        swap_chain_ptr: f!(fg, c"xefgSwapChainD3D12GetSwapChainPtr"),
        properties: f!(fg, c"xefgSwapChainGetProperties"),
        set_interpolated: f!(fg, c"xefgSwapChainSetNumInterpolatedFrames"),
        set_enabled: f!(fg, c"xefgSwapChainSetEnabled"),
        tag_resource: f!(fg, c"xefgSwapChainD3D12TagFrameResource"),
        tag_constants: f!(fg, c"xefgSwapChainTagFrameConstants"),
        set_present_id: f!(fg, c"xefgSwapChainSetPresentId"),
        last_status: f!(fg, c"xefgSwapChainGetLastPresentStatus"),
        xell_create: f!(xell, c"xellD3D12CreateContext"),
        xell_destroy: f!(xell, c"xellDestroyContext"),
        xell_sleep_mode: f!(xell, c"xellSetSleepMode"),
        xell_sleep: f!(xell, c"xellSleep"),
        xell_marker: f!(xell, c"xellAddMarkerData"),
    })
}

fn api() -> Option<&'static Api> {
    API.get_or_init(load).as_ref().ok()
}

fn version() -> &'static str {
    VERSION.get().map_or("?", String::as_str)
}

/// `xefg_swapchain_result_t`, by its number.
fn result_name(code: i32) -> String {
    let name = match code {
        2 => "warning: old driver",
        3 => "warning: too few frames",
        4 => "warning: frame ids out of order",
        5 => "warning: no present status",
        6 => "warning: resource sizes differ between frames",
        0 => "success",
        -1 => "unsupported device",
        -2 => "unsupported driver",
        -3 => "uninitialized",
        -4 => "invalid argument",
        -5 => "device out of memory",
        -6 => "device error",
        -7 => "not implemented",
        -8 => "invalid context",
        -9 => "operation in progress",
        -10 => "unsupported",
        -11 => "cannot load library",
        -12 => "input resources do not fit the UI mode",
        -13 => "incorrect output resources",
        -14 => "incorrect input resources",
        -15 => "latency reduction unsupported",
        -16 => "latency reduction function missing",
        -17 => "a Windows call failed",
        -18 => "DXGI invalid call",
        -19 => "swap chain still in use",
        -20 => "invalid descriptor heap",
        -21 => "wrong call order",
        _ => "unknown",
    };
    format!("{code}, {name}")
}

/// The runtime's messages into the log: the first ones, then one in a thousand (a message for every frame says
/// the same thing each time).
unsafe extern "C" fn log(message: *const c_char, level: u32, _: *mut c_void) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    if message.is_null() {
        return;
    }
    let n = SAID.fetch_add(1, Relaxed);
    if n >= 32 && !n.is_multiple_of(1000) {
        return;
    }
    // SAFETY: the SDK passes a terminated message for the call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    if level >= 3 {
        tracing::error!(said = n + 1, "XeSS frame generation: {text}");
    } else {
        tracing::warn!(said = n + 1, "XeSS frame generation: {text}");
    }
}

/// A context handle of the runtime's, kept between the check and the swap chain.
struct Kept(Handle);
// SAFETY: used under its lock, one thread at a time.
unsafe impl Send for Kept {}

/// [`prepare`]'s answer: the most pictures the card generates to one of the title's (1 to 3), or why it is not
/// there; and the context the check made, for [`swap_chain`]. Whether [`prepare`] was called: the layer answers the
/// title's upscaler, whose dispatch gives the inputs.
static OFFERED: OnceLock<Result<u32, String>> = OnceLock::new();
static CHECKED: Mutex<Option<Kept>> = Mutex::new(None);
static PREPARED: AtomicBool = AtomicBool::new(false);

/// Why Intel's swap chain was not made where XeSS was the generator at the start, if it was not.
static NOT_MADE: Mutex<Option<String>> = Mutex::new(None);

/// Why generation is paused now while pictures are asked for (no inputs this frame, inputs of another kind, a
/// call refused), if it is.
static PAUSED_FOR: Mutex<Option<String>> = Mutex::new(None);

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Loads Intel's runtime and makes a context on the host device, which says whether the card takes XeSS frame
/// generation (`xefgSwapChainD3D12CreateContext` checks the device and driver) and how many pictures it generates at
/// most; for [`crate::dlssfg::prepare`], only where XeSS is the generator. The line to print; calling again returns
/// the first answer.
pub(crate) fn prepare() -> String {
    PREPARED.store(true, Relaxed);
    match OFFERED.get_or_init(check) {
        Ok(most) => format!(
            "frame generation by XeSS available: at most {most} generated to each frame of the title ({}x); XeSS-FG {} \
             at {}; its swap chain is made at the first present",
            most + 1,
            version(),
            folder().map_or_else(|_| "?".to_owned(), |f| f.display().to_string()),
        ),
        Err(why) => format!("frame generation by XeSS not there: {why}"),
    }
}

fn check() -> Result<u32, String> {
    let host = crate::host::host().ok_or("no host D3D12 device")?;
    let api = API.get_or_init(load).as_ref().map_err(Clone::clone)?;
    let mut fg = null_mut();
    // SAFETY: the host device and room for the handle.
    let code = unsafe { (api.create)(host.device.as_raw(), &mut fg) };
    if code < SUCCESS || fg.is_null() {
        return Err(format!("XeSS-FG {} takes no context on this card ({})", version(), result_name(code)));
    }
    let mut props = Properties::default();
    // SAFETY: a made context and room for the answer (before the swap chain only the most is said).
    let code = unsafe { (api.properties)(fg, &mut props) };
    if code < SUCCESS {
        // SAFETY: the context just made.
        unsafe { (api.destroy)(fg) };
        return Err(format!("XeSS-FG {} gave no properties ({})", version(), result_name(code)));
    }
    *locked(&CHECKED) = Some(Kept(fg));
    Ok(props.max_supported_interpolations.clamp(1, MOST_ASKED))
}

/// The running context: XeSS FG's and XeLL's, the present id both carry, the flags it was made with, the most it
/// generates, what is given to it now.
struct Running {
    fg: Handle,
    xell: Handle,
    id: u32,
    flags: u32,
    most: u32,
    /// The pictures asked for each of the title's (0: none; the proxy passes the frames through), and the number
    /// given to the runtime (within `most`).
    asked: u32,
    interpolated: u32,
    enabled: bool,
    /// XeLL's latency reduction is on.
    low_latency: bool,
    /// The frame id last given to `xellSleep`.
    slept: Option<u32>,
    /// When the title's last frame was tagged: the time between two is the frame time given to the runtime.
    tagged_at: Option<std::time::Instant>,
    meter: Meter,
}

// SAFETY: used under its lock (taken in the presenter's), one thread at a time.
unsafe impl Send for Running {}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// Intel's swap chain presents in this run; and the pictures it showed for each of the title's at the last present
/// while generating (0: not generating).
static PRESENTS: AtomicBool = AtomicBool::new(false);
static SHOWN_EACH: AtomicU32 = AtomicU32::new(0);
static GENERATED: AtomicU64 = AtomicU64::new(0);

/// Intel's swap chain presents in this run (made at the swap chain's making).
pub(crate) fn presents() -> bool {
    PRESENTS.load(Relaxed)
}

/// The pictures asked of XeSS now: the count asked for while XeSS is the generator (0 otherwise).
fn asked() -> u32 {
    crate::dlssfg::xess_asked().unwrap_or(0).min(MOST_ASKED)
}

/// The upscaler's dispatch gathers inputs for XeSS: its swap chain presents and pictures are asked for.
pub(crate) fn wants_inputs() -> bool {
    presents() && asked() > 0
}

/// For the panel (F9): XeSS-FG's version and the pictures shown for each of the title's while it generates.
pub(crate) fn status() -> Option<(&'static str, u32)> {
    let each = SHOWN_EACH.load(Relaxed);
    (each > 1).then(|| (version(), each))
}

/// For the settings menu (F10), where XeSS is the generator or its swap chain presents: how it stands. Empty with
/// nothing to say.
pub(crate) fn menu_status() -> String {
    let wanted = crate::dlssfg::xess_asked();
    if presents() {
        let Some(count) = wanted else {
            return "Intel XeSS frame generation's swap chain presents in this run, so DLSS and FSR frame generation \
                    start only when the game starts again; XeSS makes nothing meanwhile."
                .to_owned();
        };
        if count == 0 {
            return format!("Intel XeSS {} frame generation is ready: pick 2x or more.", version());
        }
        let most = OFFERED.get().and_then(|o| o.as_ref().ok().copied()).unwrap_or(1);
        let n = count.min(most);
        let mut said = match status() {
            Some((v, shown)) => format!("Intel XeSS {v} generates {} to each frame ({shown}x).", shown - 1),
            None => match locked(&PAUSED_FOR).clone() {
                Some(why) => format!("Intel XeSS {}: paused, {why}.", version()),
                None => format!("Intel XeSS {}: {n} to each frame ({}x), taken at the next present.", version(), n + 1),
            },
        };
        if count > most {
            said.push_str(&format!(" Its most on this card is {}x.", most + 1));
        }
        return said;
    }
    match wanted {
        None => String::new(),
        Some(_) => match (locked(&NOT_MADE).clone(), OFFERED.get()) {
            (Some(why), _) => format!("Intel XeSS frame generation is not running: {why}."),
            (None, Some(Err(why))) => format!("Not there: {why}."),
            _ => "Intel XeSS frame generation takes over when the game starts again: it is a swap chain of Intel's, \
                  made at the start. Until then no pictures are generated (one generator at a time)."
                .to_owned(),
        },
    }
}

/// Intel's proxy swap chain for `hwnd` in place of a plain one, where XeSS is the frame generator and the card takes
/// it; `None` leaves the plain one to the caller (and, where XeSS was the generator, says why in the log and the
/// menu). Made with depth inverted and motion vectors at the render size without jitter: the title's; a frame of
/// another kind is presented without generation.
pub(crate) fn swap_chain(
    factory: &IDXGIFactory2,
    device: *mut c_void,
    queue: &ID3D12CommandQueue,
    hwnd: HWND,
    desc: &DXGI_SWAP_CHAIN_DESC1,
) -> Option<IDXGISwapChain3> {
    if crate::dlssfg::xess_asked().is_none() || presents() {
        return None;
    }
    let not_made = |why: String| {
        tracing::warn!("XeSS frame generation: its swap chain is not made ({why}); frames are presented as they are");
        *locked(&NOT_MADE) = Some(why);
        None
    };
    let offered = PREPARED.load(Relaxed).then(|| OFFERED.get_or_init(check));
    let most = match offered {
        Some(Ok(most)) => *most,
        Some(Err(why)) => return not_made(why.clone()),
        None => {
            return not_made(
                "it needs the layer's upscaler (DLSS, FSR or XeSS) on at the game's start, whose dispatch gives the \
                 depth and motion vectors"
                    .to_owned(),
            );
        }
    };
    if desc.Format == DXGI_FORMAT_R16G16B16A16_FLOAT {
        return not_made("Intel's swap chain takes no half-float (scRGB) picture".to_owned());
    }
    let api = api()?;
    let mut xell = null_mut();
    // SAFETY: the host device and room for the handle.
    let code = unsafe { (api.xell_create)(device, &mut xell) };
    if code != SUCCESS || xell.is_null() {
        return not_made(format!("XeLL took no context on this card ({code})"));
    }
    let asked = asked();
    let low_latency = asked > 0;
    // SAFETY: a made XeLL context. Latency reduction (`bLowLatencyMode`, bit 0) on while pictures are asked for:
    // Intel's swap chain generates nothing while it is off.
    unsafe { (api.xell_sleep_mode)(xell, &SleepParams { minimum_interval_us: 0, bits: u32::from(low_latency) }) };
    let fg = match locked(&CHECKED).take() {
        Some(kept) => kept.0,
        None => {
            let mut fg = null_mut();
            // SAFETY: as above.
            let code = unsafe { (api.create)(device, &mut fg) };
            if code < SUCCESS || fg.is_null() {
                // SAFETY: the XeLL context just made, used by nothing.
                unsafe { (api.xell_destroy)(xell) };
                return not_made(format!("XeSS-FG took no context ({})", result_name(code)));
            }
            fg
        }
    };
    let flags = INIT_INVERTED_DEPTH;
    let params = InitParams {
        application_swap_chain: null_mut(),
        init_flags: flags,
        // The most the card offers (a fixed number past it is refused); the count asked is set below within it.
        max_interpolated_frames: MOST_SUPPORTED,
        creation_node_mask: 0,
        visible_node_mask: 0,
        temp_buffer_heap: null_mut(),
        buffer_heap_offset: 0,
        temp_texture_heap: null_mut(),
        texture_heap_offset: 0,
        pipeline_library: null_mut(),
        ui_mode: UI_MODE_AUTO,
    };
    let mut chain = null_mut();
    // SAFETY: live handles; the description, factory and queue outlive the call.
    let code = unsafe {
        (api.set_logging)(fg, LOG_WARNING, log, null_mut());
        (api.set_latency)(fg, xell);
        let code = (api.init_from_desc)(fg, hwnd, desc, null(), queue.as_raw(), factory.as_raw(), &params);
        if code == SUCCESS { (api.swap_chain_ptr)(fg, &IDXGISwapChain4::IID, &mut chain) } else { code }
    };
    if code != SUCCESS || chain.is_null() {
        // SAFETY: the contexts just made; XeSS-FG's first, as its guide asks.
        unsafe {
            (api.destroy)(fg);
            (api.xell_destroy)(xell);
        }
        return not_made(format!("XeSS-FG {} could not make it ({})", version(), result_name(code)));
    }
    // SAFETY: the SDK hands out an IDXGISwapChain4 with a reference for us.
    let Ok(chain) = unsafe { IDXGISwapChain4::from_raw(chain) }.cast::<IDXGISwapChain3>() else {
        return not_made("its swap chain is no IDXGISwapChain3".to_owned());
    };
    // SAFETY: a made context. Off until frames with inputs come ([`tag`]).
    unsafe { (api.set_enabled)(fg, 0) };
    let mut props = Properties::default();
    // SAFETY: a made context and room for the answer.
    let most = if unsafe { (api.properties)(fg, &mut props) } >= SUCCESS {
        props.max_supported_interpolations.clamp(1, MOST_ASKED)
    } else {
        most
    };
    let mut running = Running {
        fg,
        xell,
        id: 1,
        flags,
        most,
        asked: 0,
        interpolated: most,
        enabled: false,
        low_latency,
        slept: None,
        tagged_at: None,
        meter: Meter::new(),
    };
    running.ask(api, asked);
    tracing::info!(
        version = version(),
        generated_each_asked = asked,
        most = most,
        given = running.interpolated,
        format = desc.Format.0,
        "XeSS frame generation: its swap chain presents; one generator at a time (DLSS and FSR frame generation off \
         for the run)"
    );
    *locked(&RUNNING) = Some(running);
    *locked(&NOT_MADE) = None;
    SHOWN_EACH.store(0, Relaxed);
    PRESENTS.store(true, Relaxed);
    Some(chain)
}

impl Running {
    /// Takes the count asked for: none pauses generation and XeLL's latency reduction; a count is given within the
    /// most (a change may make the runtime build its pipelines again, so only on a change).
    fn ask(&mut self, api: &Api, asked: u32) {
        if asked == self.asked {
            return;
        }
        self.asked = asked;
        if asked == 0 {
            self.set_enabled(api, false, None);
            if self.low_latency {
                // SAFETY: a live XeLL context.
                unsafe { (api.xell_sleep_mode)(self.xell, &SleepParams { minimum_interval_us: 0, bits: 0 }) };
                self.low_latency = false;
            }
            tracing::info!("XeSS frame generation: off (none asked); the title's frames are presented as they are");
            return;
        }
        if !self.low_latency {
            // SAFETY: as above; on before generation is.
            unsafe { (api.xell_sleep_mode)(self.xell, &SleepParams { minimum_interval_us: 0, bits: 1 }) };
            self.low_latency = true;
        }
        let n = asked.min(self.most);
        if n != self.interpolated {
            // SAFETY: a made context; on the presenting thread, which alone makes and uses it.
            let code = unsafe { (api.set_interpolated)(self.fg, n) };
            if code < SUCCESS {
                tracing::warn!(n, result = %result_name(code), "XeSS frame generation: the count was refused");
            } else {
                self.interpolated = n;
            }
        }
        tracing::info!(
            asked = asked + 1,
            given = self.interpolated + 1,
            "XeSS frame generation: {} generated to each frame of the title",
            self.interpolated
        );
    }

    fn set_enabled(&mut self, api: &Api, on: bool, why: Option<String>) {
        if !on {
            *locked(&PAUSED_FOR) = why.filter(|_| self.asked > 0);
            SHOWN_EACH.store(0, Relaxed);
        } else {
            *locked(&PAUSED_FOR) = None;
        }
        if self.enabled != on {
            // SAFETY: a live context.
            unsafe { (api.set_enabled)(self.fg, u32::from(on)) };
            self.enabled = on;
            if !on && self.asked > 0 {
                self.meter.pauses += 1;
            }
        }
    }

    /// XeLL's wait before the frame of `self.id`, once per id, while latency reduction is on.
    fn sleep(&mut self, api: &Api) {
        if self.low_latency && self.slept != Some(self.id) {
            let started = std::time::Instant::now();
            // SAFETY: a live XeLL context.
            unsafe { (api.xell_sleep)(self.xell, self.id) };
            let ms = started.elapsed().as_secs_f32() * 1000.0;
            self.meter.sleep_ms += f64::from(ms);
            self.meter.sleep_longest_ms = self.meter.sleep_longest_ms.max(ms);
            self.slept = Some(self.id);
        }
    }
}

/// What a log line every 5 s says of the presents through Intel's swap chain while pictures are asked for: the
/// times between them, the pictures shown, XeLL's waits, and the frames generation paused for.
struct Meter {
    start: std::time::Instant,
    last: Option<std::time::Instant>,
    presents: u32,
    shown: u64,
    longest_ms: f32,
    over_50: u32,
    over_100: u32,
    untagged: u32,
    pauses: u32,
    sleep_ms: f64,
    sleep_longest_ms: f32,
}

impl Meter {
    fn new() -> Meter {
        Meter {
            start: std::time::Instant::now(),
            last: None,
            presents: 0,
            shown: 0,
            longest_ms: 0.0,
            over_50: 0,
            over_100: 0,
            untagged: 0,
            pauses: 0,
            sleep_ms: 0.0,
            sleep_longest_ms: 0.0,
        }
    }

    fn presented(&mut self, shown: u32, asked: bool) {
        let now = std::time::Instant::now();
        if let Some(last) = self.last {
            let ms = now.duration_since(last).as_secs_f32() * 1000.0;
            self.longest_ms = self.longest_ms.max(ms);
            self.over_50 += u32::from(ms > 50.0);
            self.over_100 += u32::from(ms > 100.0);
        }
        self.last = Some(now);
        self.presents += 1;
        self.shown += u64::from(shown.max(1));
        let secs = now.duration_since(self.start).as_secs_f64();
        if secs >= 5.0 {
            if asked {
                tracing::info!(
                    "XeSS frame generation: {:.1} presents a second, {:.1} pictures shown; between presents longest \
                     {:.1} ms, {} over 50 ms, {} over 100 ms; {} without inputs, {} paused; XeLL waited {:.1} ms a \
                     present, longest {:.1}",
                    f64::from(self.presents) / secs,
                    self.shown as f64 / secs,
                    self.longest_ms,
                    self.over_50,
                    self.over_100,
                    self.untagged,
                    self.pauses,
                    self.sleep_ms / f64::from(self.presents.max(1)),
                    self.sleep_longest_ms,
                );
            }
            let last = self.last;
            *self = Meter::new();
            self.last = last;
        }
    }
}

fn flat(m: [[f32; 4]; 4]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for (i, row) in m.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(row);
    }
    out
}

const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// `frameRenderTime`: the time between the title's last two frames in milliseconds, which Intel's runtime uses on
/// cards other than Intel's to check its pacing (`xess_fg_developer_guide`, Frame Constants); 0, "not available",
/// for the first frame and after a stop of more than a quarter of a second (a load, a pause).
fn frame_time_ms(since: Option<std::time::Duration>) -> f32 {
    match since.map(|d| d.as_secs_f32() * 1000.0) {
        Some(ms) if ms > 0.0 && ms <= 250.0 => ms,
        _ => 0.0,
    }
}

/// The init flags of a frame's inputs.
fn flags_of(depth_inverted: bool, vectors_jittered: bool, vectors_at_output: bool) -> u32 {
    (if depth_inverted { INIT_INVERTED_DEPTH } else { 0 })
        | (if vectors_jittered { INIT_JITTERED_MV } else { 0 })
        | (if vectors_at_output { INIT_HIGH_RES_MV } else { 0 })
}

/// Tags the frame about to be presented on `list` (the one that copies it into the back buffer of `size` and
/// `format`): its depth and motion vectors, its constants, and `hudless` (the picture without the interface, of the
/// back buffer's size and format, in the state given) if there is one. Without inputs (no dispatch of the layer's
/// upscaler this frame) generation pauses for the frame.
pub(crate) fn tag(
    list: &ID3D12GraphicsCommandList,
    hudless: Option<(&ID3D12Resource, D3D12_RESOURCE_STATES)>,
    size: [u32; 2],
    format: DXGI_FORMAT,
) {
    let mut running = locked(&RUNNING);
    let Some(r) = running.as_mut() else { return };
    let Some(api) = api() else { return };
    r.ask(api, asked());
    let id = r.id;
    let now = std::time::Instant::now();
    let render_ms = frame_time_ms(r.tagged_at.map(|at| now.duration_since(at)));
    r.tagged_at = Some(now);
    r.sleep(api);
    // SAFETY: a live XeLL context; markers of the frame's id.
    unsafe {
        for marker in [XELL_SIMULATION_START, XELL_SIMULATION_END, XELL_RENDERSUBMIT_START] {
            (api.xell_marker)(r.xell, id, marker);
        }
    }
    // The frame's inputs, taken whether or not they are used: a frame's are never given for a later one.
    let input = crate::dlssfg::take_for_xefg();
    if r.asked == 0 {
        return;
    }
    if format == DXGI_FORMAT_R16G16B16A16_FLOAT {
        r.set_enabled(api, false, Some("the picture is half-float (scRGB), which Intel's swap chain does not take".to_owned()));
        return;
    }
    let Some(input) = input else {
        r.meter.untagged += 1;
        r.set_enabled(
            api,
            false,
            Some("no frame of the layer's upscaler (DLSS, FSR or XeSS upscaling gives the depth and motion vectors)".to_owned()),
        );
        return;
    };
    let want = flags_of(input.depth_inverted, input.vectors_jittered, input.vectors_at_output);
    if want != r.flags {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                made = r.flags,
                frame = want,
                "XeSS frame generation: the frame's motion vectors or depth are of another kind than its swap chain \
                 was made for; presented as they are (said once)"
            );
        }
        r.set_enabled(api, false, Some("the frame's depth or motion vectors are of another kind".to_owned()));
        return;
    }
    let tag = |kind: u32, res: &ID3D12Resource, size: [u32; 2], state: D3D12_RESOURCE_STATES| ResourceData {
        kind,
        validity: RV_ONLY_NOW,
        base: [0, 0],
        size,
        resource: res.as_raw(),
        incoming_state: state.0,
    };
    let rest = crate::dlssfg::XEFG_INPUT_STATE;
    let (view, projection) = input.camera.map_or((IDENTITY, IDENTITY), |(v, p)| (flat(v), flat(p)));
    let constants = FrameConstants {
        view,
        projection,
        jitter: input.jitter,
        motion_scale: input.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v }),
        reset_history: u32::from(input.reset || !r.enabled),
        frame_render_time: render_ms,
    };
    let raw = list.as_raw();
    // SAFETY: a live context and an open list; the resources live until the list has run (the copies are held by
    // the list that made them and by the frame's next dispatch, the HUD-less picture by the caller).
    let code = unsafe {
        let mut code = (api.tag_resource)(r.fg, raw, id, &tag(RES_DEPTH, &input.depth, input.vectors_size, rest));
        if code >= SUCCESS {
            code = (api.tag_resource)(r.fg, raw, id, &tag(RES_MOTION_VECTOR, &input.vectors, input.vectors_size, rest));
        }
        if code >= SUCCESS
            && let Some((hudless, state)) = hudless
        {
            code = (api.tag_resource)(r.fg, raw, id, &tag(RES_HUDLESS_COLOR, hudless, size, state));
        }
        if code >= SUCCESS {
            code = (api.tag_constants)(r.fg, id, &constants);
        }
        code
    };
    if code < SUCCESS {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(result = %result_name(code), "XeSS frame generation: a frame could not be tagged; presented as it is (said once)");
        }
        r.set_enabled(api, false, Some(format!("a frame was refused ({})", result_name(code))));
        return;
    }
    r.set_enabled(api, true, None);
}

/// The texture of the back buffer's `size` and `format` the HUD-less colour is drawn into, scaled, where the title's
/// picture has another size than the window (an output size below the screen's; Intel's swap chain takes no HUD-less
/// colour of another size than its back buffer, larp-amd issue 339). Made at the first such frame, in
/// `RENDER_TARGET` and left there, and kept; made again for another size or format, when the one before is handed
/// back too, for the caller to keep until the lists that name it have run. `None` where none could be made.
pub(crate) fn scaled_hudless(size: [u32; 2], format: DXGI_FORMAT) -> (Option<ID3D12Resource>, Option<ID3D12Resource>) {
    static SCALED: Mutex<Option<(ID3D12Resource, [u32; 2], DXGI_FORMAT)>> = Mutex::new(None);
    let mut kept = locked(&SCALED);
    if let Some((texture, at, of)) = kept.as_ref()
        && (*at, *of) == (size, format)
    {
        return (Some(texture.clone()), None);
    }
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        ..Default::default()
    };
    let made = crate::dlssfg::texture(&desc, D3D12_RESOURCE_STATE_RENDER_TARGET);
    if made.is_some() {
        tracing::info!(
            width = size[0],
            height = size[1],
            format = format.0,
            "XeSS frame generation: the colour without the interface is drawn scaled to the window's size"
        );
    }
    let before = kept.take().map(|(texture, ..)| texture);
    *kept = made.clone().map(|texture| (texture, size, format));
    (made, before)
}

/// Right before the present call: the frame's id handed to the swap chain.
pub(crate) fn before_present() {
    let running = locked(&RUNNING);
    let Some(r) = running.as_ref() else { return };
    let Some(api) = api() else { return };
    // SAFETY: live contexts.
    unsafe {
        (api.xell_marker)(r.xell, r.id, XELL_RENDERSUBMIT_END);
        (api.set_present_id)(r.fg, r.id);
        (api.xell_marker)(r.xell, r.id, XELL_PRESENT_START);
    }
}

/// Right after the present call: what the present showed.
pub(crate) fn after_present() {
    let mut running = locked(&RUNNING);
    let Some(r) = running.as_mut() else { return };
    let Some(api) = api() else { return };
    let mut status = PresentStatus::default();
    // SAFETY: live contexts and room for the answer.
    unsafe {
        (api.xell_marker)(r.xell, r.id, XELL_PRESENT_END);
        (api.last_status)(r.fg, &mut status);
    }
    // Ids from 1, one a present (the runtime warns of an id of 0).
    r.id = r.id.wrapping_add(1).max(1);
    r.meter.presented(status.frames_presented, r.asked > 0);
    // The next frame starts here on the presenting thread: XeLL's wait for it.
    r.sleep(api);
    if r.enabled && status.frame_gen_result < SUCCESS {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(result = %result_name(status.frame_gen_result), "XeSS frame generation: generating failed; paused for the frame (said once)");
        }
        r.set_enabled(api, false, Some(format!("generating failed ({})", result_name(status.frame_gen_result))));
        return;
    }
    if r.enabled && status.frames_presented > 1 {
        if GENERATED.fetch_add(u64::from(status.frames_presented - 1), Relaxed) == 0 {
            tracing::info!(shown = status.frames_presented, "XeSS frame generation: generating");
        }
        SHOWN_EACH.store(status.frames_presented, Relaxed);
    } else if !r.enabled {
        SHOWN_EACH.store(0, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_s_inputs_are_the_kind_the_swap_chain_is_made_for() {
        // The title's: depth inverted, motion vectors at the render size without jitter.
        assert_eq!(flags_of(true, false, false), INIT_INVERTED_DEPTH);
        assert_eq!(flags_of(true, true, true), INIT_INVERTED_DEPTH | INIT_JITTERED_MV | INIT_HIGH_RES_MV);
        assert_eq!(flags_of(false, false, false), 0);
    }

    #[test]
    fn matrices_are_laid_out_by_rows() {
        let m = [[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0], [9.0, 10.0, 11.0, 12.0], [13.0, 14.0, 15.0, 16.0]];
        assert_eq!(flat(m), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0]);
    }

    #[test]
    fn the_frame_time_is_the_time_between_frames_or_none() {
        use std::time::Duration;
        assert_eq!(frame_time_ms(None), 0.0);
        assert!((frame_time_ms(Some(Duration::from_micros(16_667))) - 16.667).abs() < 0.01);
        assert_eq!(frame_time_ms(Some(Duration::from_millis(400))), 0.0);
        assert_eq!(frame_time_ms(Some(Duration::ZERO)), 0.0);
    }

    #[test]
    fn results_are_named() {
        assert_eq!(result_name(-12), "-12, input resources do not fit the UI mode");
        assert_eq!(result_name(0), "0, success");
        assert_eq!(result_name(-999), "-999, unknown");
    }
}

//! Native ultrawide output (`LARP_NATIVE_ULTRAWIDE=1` with an ultrawide
//! `LARP_RESOLUTION`): the title is asked for an output of the monitor's
//! own shape (3440x1440, 5120x1440 or 3840x1200) in place of a 16:9 one
//! drawn between black bars.
//!
//! Opt-in and checked at each step, never assumed:
//!
//! - At the start (`apps/larp` run.rs, `native_ultrawide`), the size is
//!   taken ([`accept`]) only for a Series X run of a build whose camera
//!   records and interface pool are known; otherwise it is refused and the
//!   run keeps the sizes it had before ([`refuse`]). Without the switch, or
//!   with a size that is not one of [`SIZES`], nothing here acts and the
//!   present path is the one it was ([`asked`] is `None`).
//! - While the title runs, the picture is shown filling the window only
//!   once it is known to be native ([`Verdict::Native`]): the title's
//!   picture has the size asked for ([`scene_plane`]) and its camera's
//!   projection has the output's shape, as read at an upscaler dispatch of
//!   DLSS, FSR or XeSS, which also says the size it upscales to
//!   ([`observed`]). Until then, and for good if either differs, the
//!   picture keeps the shape its projection has (16:9 when not read), with
//!   black bars: a stretched picture is never shown as native.
//! - The interface planes (the title's 4K interface layout, 16:9) always
//!   keep their own shape, centred over the picture ([`viewport`]).
//!
//! The mouse needs no change: the title is given raw counts (camera, its
//! own pointer in its interface space), never a position in the window.
//!
//! After upstream larp's native ultrawide path (larpcity/larp f20a792,
//! GPL-3.0-or-later; Darner's native output profile): the title's start-up
//! profile is ported in `apps/larp` hooks.rs (`native_output`), with the
//! fixed 4K interface layout only; this present side and its checks are
//! this tree's own.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;

/// The ultrawide sizes this path takes: 21:9 (3440x1440), 32:9 (5120x1440)
/// and 32:10 (3840x1200). Each side a multiple of 16, as the upscalers'
/// render sizes are taken.
pub const SIZES: [(u32, u32); 3] = [(3440, 1440), (5120, 1440), (3840, 1200)];

/// The shape of the title's own pictures and of its interface layout.
pub const SIXTEEN_NINE: f32 = 16.0 / 9.0;

/// How close two shapes must be to be called the same (1%, as the 16:9
/// bars' own check in `crate::planes`).
const SAME_SHAPE: f32 = 0.01;

/// Whether `(width, height)` is one of [`SIZES`].
pub fn is_ultrawide(width: u32, height: u32) -> bool {
    SIZES.contains(&(width, height))
}

/// `WxH` (any case of the `x`) as one of [`SIZES`]; `None` for any other text.
pub fn parse_size(text: &str) -> Option<(u32, u32)> {
    let t = text.trim();
    let (w, h) = t.split_once(['x', 'X'])?;
    let size = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    is_ultrawide(size.0, size.1).then_some(size)
}

/// The switch (`LARP_NATIVE_ULTRAWIDE=1`, read once) and the size
/// `LARP_RESOLUTION` asks for, if it is one of [`SIZES`]: what the start
/// is asked for, before [`accept`] or [`refuse`] answers it.
pub fn switched_size() -> Option<(u32, u32)> {
    static ON: OnceLock<bool> = OnceLock::new();
    let on = *ON.get_or_init(|| std::env::var("LARP_NATIVE_ULTRAWIDE").is_ok_and(|v| v.trim() == "1"));
    if !on {
        return None;
    }
    parse_size(&std::env::var("LARP_RESOLUTION").ok()?)
}

/// The size taken at the start; unset without the switch, or when refused.
static ASKED: OnceLock<(u32, u32)> = OnceLock::new();

/// Takes `size` (one of [`SIZES`]) for this run: the settings then give it
/// to the title, and the present path checks what comes back. Call once,
/// before the settings are loaded. False if `size` is not one of [`SIZES`].
pub fn accept(size: (u32, u32)) -> bool {
    if !is_ultrawide(size.0, size.1) {
        return false;
    }
    let taken = ASKED.set(size).is_ok() || ASKED.get() == Some(&size);
    if taken && std::env::var("LARP_STRETCH").is_ok_and(|v| v.trim() == "1") {
        tracing::info!("native ultrawide: LARP_STRETCH is not used; a picture that is not native keeps its shape between bars");
    }
    taken
}

/// Says in the log why native ultrawide is not used this run; the run
/// keeps the title's sizes and the 16:9 picture between bars.
pub fn refuse(size: (u32, u32), why: &str) {
    println!(
        "resolution     native ultrawide {}x{} not used: {why}; the game draws at its own size, shown at 16:9 between bars",
        size.0, size.1
    );
    tracing::warn!(width = size.0, height = size.1, why, "native ultrawide: refused at the start");
}

/// The native ultrawide size this run asked the title for, if any.
pub fn asked() -> Option<(u32, u32)> {
    ASKED.get().copied()
}

/// What is known of the title's picture under native ultrawide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Not known yet: shown at its projection's shape (16:9 when not read).
    Pending,
    /// Of the size asked for and drawn with a projection of its shape:
    /// shown filling the window.
    Native,
    /// Not native (another size, or a projection of another shape): shown
    /// at its projection's shape until a later dispatch confirms native output.
    Refused,
}

const PENDING: u8 = 0;
const NATIVE: u8 = 1;
const REFUSED: u8 = 2;

static VERDICT: AtomicU8 = AtomicU8::new(PENDING);
/// The projection's shape as last read at an upscaler dispatch (f32 bits;
/// 0 before one is read).
static PROJECTION: AtomicU32 = AtomicU32::new(0);
/// Presents while [`Verdict::Pending`], for the one line that says the
/// picture is not confirmed yet.
static UNCONFIRMED: AtomicU64 = AtomicU64::new(0);

/// The verdict so far.
pub fn verdict() -> Verdict {
    match VERDICT.load(Ordering::Acquire) {
        NATIVE => Verdict::Native,
        REFUSED => Verdict::Refused,
        _ => Verdict::Pending,
    }
}

fn same_shape(a: f32, b: f32) -> bool {
    a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0 && ((a - b) / b).abs() < SAME_SHAPE
}

/// Menus and cutscenes may present a different size or aspect. A later
/// matching dispatch can confirm native output again without restarting.
fn update_verdict(state: &AtomicU8, native: bool) -> bool {
    let next = if native { NATIVE } else { REFUSED };
    state.swap(next, Ordering::AcqRel) != next
}

fn settle(result: Result<(), String>) {
    if !update_verdict(&VERDICT, result.is_ok()) {
        return;
    }
    let (w, h) = asked().unwrap_or_default();
    match result {
        Ok(()) => {
            println!("resolution     native ultrawide {w}x{h}: the game draws at it with a projection of its shape; shown filling the window");
            tracing::info!(width = w, height = h, "native ultrawide: confirmed");
        }
        Err(why) => {
            println!("resolution     native ultrawide {w}x{h} not confirmed: {why}; shown at the projection's shape between bars");
            tracing::warn!(width = w, height = h, why = %why, "native ultrawide: refused while running");
        }
    }
}

/// What a projection of `aspect` and an upscale to `upscale` say of the
/// output `asked`: `Ok` when both are its, else why not.
fn judge_dispatch(asked: (u32, u32), aspect: f32, upscale: [u32; 2]) -> Result<(), String> {
    if upscale != [asked.0, asked.1] {
        return Err(format!("the upscaler's output is {}x{}", upscale[0], upscale[1]));
    }
    let want = asked.0 as f32 / asked.1 as f32;
    if !same_shape(aspect, want) {
        return Err(format!("the camera's projection is {aspect:.3} wide to 1 high, not {want:.3}"));
    }
    Ok(())
}

/// At an upscaler dispatch (on the thread that records it): the title's
/// camera projection's `aspect` (width over height) and the size the
/// dispatch upscales to. Nothing without native ultrawide.
pub(crate) fn observed(aspect: f32, upscale: [u32; 2]) {
    let Some(asked) = asked() else { return };
    let valid = aspect.is_finite() && aspect > 0.1 && aspect < 10.0;
    PROJECTION.store(if valid { aspect.to_bits() } else { 0 }, Ordering::Release);
    let matches = upscale == [asked.0, asked.1] && same_shape(aspect, asked.0 as f32 / asked.1 as f32);
    // Avoid formatting diagnostics every frame while the result is unchanged.
    if !matches!((verdict(), matches), (Verdict::Native, true) | (Verdict::Refused, false)) {
        settle(judge_dispatch(asked, aspect, upscale));
    }
}

/// At each present: `own`, the size of the title's picture (its first
/// plane). A size other than the one asked for refuses native at once,
/// even after a dispatch confirmed it.
pub(crate) fn scene_plane(own: (u32, u32)) {
    let Some(asked) = asked() else { return };
    match verdict() {
        Verdict::Pending | Verdict::Native if own != asked => {
            settle(Err(format!("the game's picture is {}x{}", own.0, own.1)));
        }
        Verdict::Pending => {
            if UNCONFIRMED.fetch_add(1, Ordering::Relaxed) == 600 {
                println!(
                    "resolution     native ultrawide {}x{} not confirmed yet: no upscaler dispatch of DLSS, FSR or XeSS read the \
                     camera; shown at 16:9 between bars until one does",
                    asked.0, asked.1
                );
            }
        }
        Verdict::Native | Verdict::Refused => {}
    }
}

/// The shape (width over height) a plane of `plane`'s size is shown at,
/// under native ultrawide output of size `asked`: the title's picture
/// (`first`) at its own when native; of the size asked for but not native,
/// at its projection's (16:9 when not read); of another size, at its own,
/// as every picture is shown without native ultrawide. An interface plane
/// at its own.
fn content_shape(verdict: Verdict, projection: Option<f32>, asked: (u32, u32), plane: [u32; 2], first: bool) -> f32 {
    let own = if plane[1] > 0 { plane[0] as f32 / plane[1] as f32 } else { SIXTEEN_NINE };
    if !first || plane != [asked.0, asked.1] {
        return own;
    }
    match verdict {
        Verdict::Native => own,
        Verdict::Pending | Verdict::Refused => projection.unwrap_or(SIXTEEN_NINE),
    }
}

/// The part of a buffer of size `buf`, shown in a window of size `win` (the
/// system stretches the buffer over the window), in which a picture of
/// shape `content` keeps its shape: as tall as the buffer with bars beside
/// it, or as wide with bars above and below. `None` when it fills the
/// buffer (within 1%).
pub(crate) fn fit(buf: [u32; 2], win: [u32; 2], content: f32) -> Option<D3D12_VIEWPORT> {
    if buf[0] == 0 || buf[1] == 0 || win[0] == 0 || win[1] == 0 || !(content > 0.0 && content.is_finite()) {
        return None;
    }
    let (bw, bh) = (buf[0] as f32, buf[1] as f32);
    let win_shape = win[0] as f32 / win[1] as f32;
    if same_shape(content, win_shape) {
        return None;
    }
    // The shape the part must have in buffer pixels for the window's
    // stretch to give it `content`.
    let part = content * (bw / bh) / win_shape;
    let (x, y, w, h) = if part < bw / bh {
        let w = bh * part;
        ((bw - w) * 0.5, 0.0, w, bh)
    } else {
        let h = bw / part;
        (0.0, (bh - h) * 0.5, bw, h)
    };
    Some(D3D12_VIEWPORT { TopLeftX: x, TopLeftY: y, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 })
}

/// Under native ultrawide, the viewport a plane of size `plane` is drawn
/// into in a back buffer of size `buf`: the title's picture (`first`) or an
/// interface plane over it. `None`: the whole buffer.
pub(crate) fn viewport(buf: [u32; 2], plane: [u32; 2], first: bool) -> Option<D3D12_VIEWPORT> {
    let asked = asked()?;
    let projection = match PROJECTION.load(Ordering::Acquire) {
        0 => None,
        bits => Some(f32::from_bits(bits)),
    };
    let win = crate::host::shown_client_size().unwrap_or(buf);
    fit(buf, win, content_shape(verdict(), projection, asked, plane, first))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.75
    }

    #[test]
    fn only_the_three_ultrawide_sizes_are_taken() {
        assert_eq!(parse_size("3440x1440"), Some((3440, 1440)));
        assert_eq!(parse_size(" 5120X1440 "), Some((5120, 1440)));
        assert_eq!(parse_size("3840x1200"), Some((3840, 1200)));
        for other in ["3840x2160", "2560x1440", "1920x1080", "2560x1080", "3440", "x1440", "wide", ""] {
            assert_eq!(parse_size(other), None, "{other}");
        }
        assert!(!accept((3840, 2160)));
        for (w, h) in SIZES {
            assert_eq!(w % 16, 0);
            assert_eq!(h % 16, 0);
        }
    }

    #[test]
    fn a_native_picture_fills_its_own_window() {
        for (w, h) in SIZES {
            let content = content_shape(Verdict::Native, Some(w as f32 / h as f32), (w, h), [w, h], true);
            assert!(fit([w, h], [w, h], content).is_none(), "{w}x{h}");
        }
    }

    #[test]
    fn the_interface_keeps_16_9_centred_over_a_native_picture() {
        // The 4K interface layout over 3440x1440: 2560 wide, 440 a side.
        let vp = fit([3440, 1440], [3440, 1440], content_shape(Verdict::Native, None, (3440, 1440), [3840, 2160], false)).unwrap();
        assert!(close(vp.Width, 2560.0) && close(vp.TopLeftX, 440.0) && vp.TopLeftY == 0.0 && close(vp.Height, 1440.0));
        // 5120x1440: 2560 wide, 1280 a side.
        let vp = fit([5120, 1440], [5120, 1440], content_shape(Verdict::Native, None, (5120, 1440), [3840, 2160], false)).unwrap();
        assert!(close(vp.Width, 2560.0) && close(vp.TopLeftX, 1280.0));
        // 3840x1200: 2133 wide.
        let vp = fit([3840, 1200], [3840, 1200], content_shape(Verdict::Native, None, (3840, 1200), [3840, 2160], false)).unwrap();
        assert!(close(vp.Width, 2133.33) && close(vp.TopLeftX, 853.33) && close(vp.Height, 1200.0));
    }

    #[test]
    fn a_picture_not_confirmed_or_refused_is_never_stretched() {
        let asked = (3440, 1440);
        // Pending, nothing read: 16:9 between bars, as the interface.
        let vp = fit([3440, 1440], [3440, 1440], content_shape(Verdict::Pending, None, asked, [3440, 1440], true)).unwrap();
        assert!(close(vp.Width, 2560.0) && close(vp.TopLeftX, 440.0));
        // Refused with a 16:9 projection on a 3440x1440 picture: shown 16:9.
        let vp = fit([3440, 1440], [3440, 1440], content_shape(Verdict::Refused, Some(SIXTEEN_NINE), asked, [3440, 1440], true)).unwrap();
        assert!(close(vp.Width, 2560.0));
        // Refused, the title drew at 3840x2160: 16:9 between bars.
        let vp = fit([3440, 1440], [3440, 1440], content_shape(Verdict::Refused, None, asked, [3840, 2160], true)).unwrap();
        assert!(close(vp.Width, 2560.0));
        // The same, after a native projection was read: the 16:9 picture is
        // still shown at its own shape, not widened.
        let vp = fit([3440, 1440], [3440, 1440], content_shape(Verdict::Refused, Some(3440.0 / 1440.0), asked, [3840, 2160], true)).unwrap();
        assert!(close(vp.Width, 2560.0));
    }

    #[test]
    fn the_window_stretch_is_allowed_for() {
        // A 3440x1440 buffer in a 2560x1080 window (also 21:9-ish, 2.370):
        // the native picture fills it within 1%.
        assert!(fit([3440, 1440], [2560, 1080], 3440.0 / 1440.0).is_none());
        // The same buffer in a 16:9 window: the 21:9 picture is letterboxed.
        let vp = fit([3440, 1440], [1920, 1080], 3440.0 / 1440.0).unwrap();
        assert_eq!(vp.TopLeftX, 0.0);
        assert!(close(vp.Width, 3440.0));
        // Shown: 1920 wide, 1920 / 2.389 = 803.7 of 1080 high, so 1071.6 of 1440.
        assert!(close(vp.Height, 1071.6) && close(vp.TopLeftY, 184.2));
    }

    #[test]
    fn a_menu_or_cutscene_does_not_disable_native_output_for_the_run() {
        let state = super::AtomicU8::new(super::PENDING);
        assert!(super::update_verdict(&state, false));
        assert!(super::update_verdict(&state, true));
        assert!(!super::update_verdict(&state, true));
        assert!(super::update_verdict(&state, false));
        assert!(super::update_verdict(&state, true));
        assert_eq!(state.load(super::Ordering::Acquire), super::NATIVE);
    }

    #[test]
    fn a_dispatch_confirms_only_the_size_and_shape_asked_for() {
        let asked = (3440, 1440);
        assert!(judge_dispatch(asked, 3440.0 / 1440.0, [3440, 1440]).is_ok());
        assert!(judge_dispatch(asked, SIXTEEN_NINE, [3440, 1440]).is_err());
        assert!(judge_dispatch(asked, 3440.0 / 1440.0, [3840, 2160]).is_err());
        assert!(judge_dispatch(asked, f32::NAN, [3440, 1440]).is_err());
        assert!(judge_dispatch((5120, 1440), 32.0 / 9.0, [5120, 1440]).is_ok());
        assert!(judge_dispatch((3840, 1200), 3.2, [3840, 1200]).is_ok());
    }
}

//! The keyboard and the mouse as a pad ([`KeyPad`]), by one of two
//! layouts: `pc`, the PC keys and the mouse (each action of [`ACTIONS`] on
//! the pad input that does it in the title's default control scheme), or
//! `pad`, each key a pad button (the stand-in pad larp had before). The
//! mouse turns the camera as the right stick ([`Look`]) in either. The
//! player changes the layout, the mouse and every action's keys in the
//! settings file, from the settings menu over the game (F10) or from the
//! launcher (`crate::settings`), which hands them here ([`update`]); the
//! poll thread takes a change at its next poll. With raw look on, in the
//! world the mouse turns the camera directly instead (`super::camera`), and
//! [`Look`] serves where that does not (menus, the weapon wheel). Keys push
//! the right stick too, in either layout, for what the title wants held one
//! way. The PC
//! layout's on-foot, vehicle and aircraft keys follow where the player
//! sits, on a build `apps/larp` reads that of on the title's thread
//! ([`seat_seen`]); its switch key changes them by hand. The pause map
//! temporarily uses its own keys, independent of the seat.
//!
//! Ported from our AMD VIctory fork (crates/victory-hle/src/modules/gameinput.rs:
//! `PC_LAYOUT`, `KeyPad`, `Look` with its curve, `FrameClock`, `Steer`,
//! `Wheel`), where the PC layout, the curve and the steering ease were
//! played in the world (2026-11-29 drive). The action table is also in the
//! launcher (`launcher/src/Controls.cs`); a test keeps the two the same.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP, VIEW, X,
    Y,
};

/// Virtual keys of the mouse's buttons, and two Windows leaves unassigned
/// that stand for wheel notches (each a short press, [`Wheel`]).
pub(super) const LMB: u8 = 0x01;
pub(super) const RMB: u8 = 0x02;
pub(super) const MMB: u8 = 0x04;
pub(super) const MOUSE4: u8 = 0x05;
pub(super) const MOUSE5: u8 = 0x06;
pub(super) const WHEEL_UP: u8 = 0x0E;
pub(super) const WHEEL_DOWN: u8 = 0x0F;
/// The mouse's buttons, in [`Mouse::buttons`]' bit order.
pub(super) const MOUSE_BUTTONS: [u8; 5] = [LMB, RMB, MMB, MOUSE4, MOUSE5];
const ESC: u8 = 0x1B;
const F9: u8 = 0x78;
const F10: u8 = 0x79;

/// Mouse buttons held (bit `n`: [`MOUSE_BUTTONS`]`[n]`) and the motion since
/// the last poll: raw counts (down positive) and wheel units (120 a notch,
/// forward positive). Nothing while another program's window has focus.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Mouse {
    pub(super) buttons: u8,
    pub(super) dx: i32,
    pub(super) dy: i32,
    pub(super) wheel: i32,
}

impl Mouse {
    /// The virtual keys of the buttons held.
    pub(super) fn held(&self) -> impl Iterator<Item = u8> + '_ {
        MOUSE_BUTTONS.iter().enumerate().filter(|(i, _)| self.buttons & (1 << i) != 0).map(|(_, &vk)| vk)
    }
}

// ---------------------------------------------------------------- key names

/// A key as the settings file writes it, and as the menu shows it.
pub(crate) struct Key {
    pub(crate) vk: u8,
    pub(crate) name: &'static str,
    pub(crate) shown: &'static str,
}

const fn k(vk: u8, name: &'static str, shown: &'static str) -> Key {
    Key { vk, name, shown }
}

/// Every key a binding may name (`;` and its like by name: `;` starts a
/// comment in the file). F9 and F10 are the layer's ([`reserved`]).
pub(crate) const KEYS: &[Key] = &[
    k(0x41, "A", "A"), k(0x42, "B", "B"), k(0x43, "C", "C"), k(0x44, "D", "D"), k(0x45, "E", "E"),
    k(0x46, "F", "F"), k(0x47, "G", "G"), k(0x48, "H", "H"), k(0x49, "I", "I"), k(0x4A, "J", "J"),
    k(0x4B, "K", "K"), k(0x4C, "L", "L"), k(0x4D, "M", "M"), k(0x4E, "N", "N"), k(0x4F, "O", "O"),
    k(0x50, "P", "P"), k(0x51, "Q", "Q"), k(0x52, "R", "R"), k(0x53, "S", "S"), k(0x54, "T", "T"),
    k(0x55, "U", "U"), k(0x56, "V", "V"), k(0x57, "W", "W"), k(0x58, "X", "X"), k(0x59, "Y", "Y"),
    k(0x5A, "Z", "Z"),
    k(0x30, "0", "0"), k(0x31, "1", "1"), k(0x32, "2", "2"), k(0x33, "3", "3"), k(0x34, "4", "4"),
    k(0x35, "5", "5"), k(0x36, "6", "6"), k(0x37, "7", "7"), k(0x38, "8", "8"), k(0x39, "9", "9"),
    k(0x70, "F1", "F1"), k(0x71, "F2", "F2"), k(0x72, "F3", "F3"), k(0x73, "F4", "F4"),
    k(0x74, "F5", "F5"), k(0x75, "F6", "F6"), k(0x76, "F7", "F7"), k(0x77, "F8", "F8"),
    k(0x7A, "F11", "F11"), k(0x7B, "F12", "F12"),
    k(0x0D, "Enter", "Enter"), k(0x1B, "Esc", "Esc"), k(0x09, "Tab", "Tab"), k(0x08, "Backspace", "Backspace"),
    k(0x20, "Space", "Space"),
    k(0x26, "Up", "Up"), k(0x28, "Down", "Down"), k(0x25, "Left", "Left"), k(0x27, "Right", "Right"),
    k(0xA0, "Shift", "Shift"), k(0xA1, "RShift", "Right Shift"), k(0xA2, "Ctrl", "Ctrl"),
    k(0xA3, "RCtrl", "Right Ctrl"), k(0xA4, "Alt", "Alt"), k(0xA5, "RAlt", "Right Alt"),
    k(0x14, "CapsLock", "Caps Lock"),
    k(0x2D, "Insert", "Insert"), k(0x2E, "Delete", "Delete"), k(0x24, "Home", "Home"), k(0x23, "End", "End"),
    k(0x21, "PageUp", "Page Up"), k(0x22, "PageDown", "Page Down"),
    k(0x60, "Num0", "Num 0"), k(0x61, "Num1", "Num 1"), k(0x62, "Num2", "Num 2"), k(0x63, "Num3", "Num 3"),
    k(0x64, "Num4", "Num 4"), k(0x65, "Num5", "Num 5"), k(0x66, "Num6", "Num 6"), k(0x67, "Num7", "Num 7"),
    k(0x68, "Num8", "Num 8"), k(0x69, "Num9", "Num 9"),
    k(0x6A, "NumMultiply", "Num *"), k(0x6B, "NumAdd", "Num +"), k(0x6D, "NumSubtract", "Num -"),
    k(0x6E, "NumDecimal", "Num ."), k(0x6F, "NumDivide", "Num /"),
    k(0xBA, "Semicolon", ";"), k(0xBB, "Equals", "="), k(0xBC, "Comma", ","), k(0xBD, "Minus", "-"),
    k(0xBE, "Period", "."), k(0xBF, "Slash", "/"), k(0xC0, "Backquote", "`"), k(0xDB, "LBracket", "["),
    k(0xDC, "Backslash", "\\"), k(0xDD, "RBracket", "]"), k(0xDE, "Quote", "'"),
    // The key beside the left Shift of a European (ISO) keyboard.
    k(0xE2, "IntlBackslash", "< >"),
    k(LMB, "LMB", "Left mouse"), k(RMB, "RMB", "Right mouse"), k(MMB, "MMB", "Middle mouse"),
    k(MOUSE4, "Mouse4", "Mouse 4"), k(MOUSE5, "Mouse5", "Mouse 5"),
    k(WHEEL_UP, "WheelUp", "Wheel up"), k(WHEEL_DOWN, "WheelDown", "Wheel down"),
];

/// Other names read for a key (earlier spellings).
const ALIASES: &[(&str, u8)] = &[("Back", 0x08), ("Caps", 0x14), ("X1", MOUSE4), ("X2", MOUSE5)];

/// Keys the layer keeps: F9 the performance panel, F10 the settings menu.
pub(crate) fn reserved(vk: u8) -> bool {
    vk == F9 || vk == F10
}

/// A key by its name (any case), an earlier name, or `0x01` to `0xFE`.
pub(crate) fn key_code(name: &str) -> Option<u8> {
    let name = name.trim();
    if let Some(key) = KEYS.iter().find(|k| k.name.eq_ignore_ascii_case(name)) {
        return Some(key.vk);
    }
    if let Some(&(_, vk)) = ALIASES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        return Some(vk);
    }
    let hex = name.strip_prefix("0x").or_else(|| name.strip_prefix("0X"))?;
    u8::from_str_radix(hex, 16).ok().filter(|&vk| vk != 0 && vk != 0xFF && !reserved(vk))
}

/// A key's name in the file: its own, else hex.
pub(crate) fn key_name(vk: u8) -> String {
    KEYS.iter().find(|k| k.vk == vk).map_or_else(|| format!("0x{vk:02X}"), |k| k.name.to_owned())
}

/// A key as the menu shows it.
pub(crate) fn key_shown(vk: u8) -> String {
    KEYS.iter().find(|k| k.vk == vk).map_or_else(|| format!("key 0x{vk:02X}"), |k| k.shown.to_owned())
}

/// Keys as the menu shows them: `Shift, X`; `no key` for none.
pub(crate) fn keys_shown(vks: &[u8]) -> String {
    if vks.is_empty() {
        return "no key".to_owned();
    }
    vks.iter().map(|&vk| key_shown(vk)).collect::<Vec<_>>().join(", ")
}

/// A binding's value in the file: `Some(None)` for `default`, `Some(keys)`
/// for `none` (no key) or a list (`, `, commas or spaces); `None` if a name
/// is not a key's (or is one the layer keeps).
pub(crate) fn parse_keys(text: &str) -> Option<Option<Vec<u8>>> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    if text.eq_ignore_ascii_case("none") {
        return Some(Some(Vec::new()));
    }
    let mut keys = Vec::new();
    for name in text.split([',', ' ', '\t']).filter(|n| !n.is_empty()) {
        let vk = key_code(name).filter(|&vk| !reserved(vk))?;
        if !keys.contains(&vk) {
            keys.push(vk);
        }
    }
    (!keys.is_empty()).then_some(Some(keys))
}

/// Keys as the file writes them: `Shift, X`, or `none`.
pub(crate) fn write_keys(vks: &[u8]) -> String {
    if vks.is_empty() {
        return "none".to_owned();
    }
    vks.iter().map(|&vk| key_name(vk)).collect::<Vec<_>>().join(", ")
}

// ---------------------------------------------------------------- actions

/// What a key presses on the pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Press {
    Button(u32),
    /// Both stick clicks together. Neither single-stick prompt describes this action.
    Focus,
    LeftTrigger,
    RightTrigger,
    /// A step of the left stick, x and y each -1, 0 or 1 (up positive).
    Left(i8, i8),
    /// A step of the right stick.
    Right(i8, i8),
    /// Switches the PC layout between on foot and in a vehicle; no pad
    /// input.
    Flip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    Pc,
    Pad,
}

impl Layout {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Layout::Pc => "pc",
            Layout::Pad => "pad",
        }
    }
}

/// When an action's keys press. Shared actions (`Both`) include menu
/// navigation and the keys for opening and closing the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Foot,
    /// At any vehicle's controls.
    Vehicle,
    Both,
    /// On foot with a key of the `aim` action held.
    Aiming,
    /// At the controls of a vehicle that does not fly (a car, a bike, a
    /// boat); of any vehicle where the seat is not read.
    Driving,
    /// At the controls of an aircraft (the seat read, [`Seat::Pilot`]).
    Flying,
    /// On the pause map, regardless of the seat.
    Map,
}

impl Mode {
    /// The mode as the launcher's table names it.
    #[cfg(test)]
    fn name(self) -> &'static str {
        match self {
            Mode::Foot => "foot",
            Mode::Vehicle => "vehicle",
            Mode::Both => "both",
            Mode::Aiming => "aiming",
            Mode::Driving => "driving",
            Mode::Flying => "flying",
            Mode::Map => "map",
        }
    }

    /// Whether a key held in both modes presses both actions (driving and
    /// flying never meet: one vehicle is one or the other).
    pub(crate) fn meets(self, other: Mode) -> bool {
        use Mode::*;
        matches!(
            (self, other),
            (Both, _)
                | (_, Both)
                | (Foot | Aiming, Foot | Aiming)
                | (Vehicle, Vehicle | Driving | Flying)
                | (Driving, Vehicle | Driving)
                | (Flying, Vehicle | Flying)
                | (Map, Map)
        )
    }
}

/// One thing the player does, its keys and what they press.
pub(crate) struct Action {
    /// The file's key is `key_<id>`.
    pub(crate) id: &'static str,
    pub(crate) layout: Layout,
    pub(crate) mode: Mode,
    /// At most 30 characters (the menu's column).
    pub(crate) label: &'static str,
    pub(crate) keys: &'static [u8],
    pub(super) press: Press,
}

const fn pc(id: &'static str, mode: Mode, label: &'static str, keys: &'static [u8], press: Press) -> Action {
    Action { id, layout: Layout::Pc, mode, label, keys, press }
}

const fn pad(id: &'static str, label: &'static str, keys: &'static [u8], press: Press) -> Action {
    Action { id, layout: Layout::Pad, mode: Mode::Both, label, keys, press }
}

const SHIFT: u8 = 0xA0;
const CTRL: u8 = 0xA2;
const ALT: u8 = 0xA4;
const CAPS: u8 = 0x14;
const SPACE: u8 = 0x20;
const ENTER: u8 = 0x0D;
const BACKSPACE: u8 = 0x08;
const TAB: u8 = 0x09;
const ARROW_UP: u8 = 0x26;
const ARROW_DOWN: u8 = 0x28;
const ARROW_LEFT: u8 = 0x25;
const ARROW_RIGHT: u8 = 0x27;

/// Every action, in the order of the menu, the file and the launcher.
///
/// `pc`: the keys of the PC game before this title (its default keyboard
/// and mouse layout), each on the pad input that does that action in this
/// title's default control scheme; sources: third-party control guides of
/// both games, no first-party list was found. The vehicle keys are in use
/// at a vehicle's controls and the on-foot keys elsewhere, by themselves
/// where the seat is read ([`seat_seen`]); Caps Lock switches between
/// them by hand (on another build, the only way) until the seat or the
/// character changes. At an aircraft's
/// controls W A S D are the left stick, the nose and the roll, as on foot
/// and as the title's prompts picture that stick (they are drawn once, of
/// the on-foot keys: with W and S the triggers there, as in a car, a
/// player told to pull the stick back pressed S and braked, 2026-12-07),
/// and Shift and Ctrl are the triggers, the throttle and the brake; the
/// rest of the vehicle keys stay. F only gets in and out
/// (it switched too, and a failed entry left the keys in a vehicle on foot:
/// the user's call). The right stick has keys of its own (I J K L, the
/// stand-in pad's): the title asks for it pushed one way and held (a
/// prompt of both sticks pushed together), which the mouse cannot do; a
/// mouse at rest is a stick at rest, and with raw look the mouse is no
/// stick at all in the world (players could not get past such a prompt).
///
/// Focus sends both stick clicks together. It starts unbound so custom layouts keep their keys.
/// The pause map uses W A S D for the left stick even in the driver's
/// seat. The wheel and mouse buttons work the triggers for zoom.
///
/// `pad`: the stand-in pad larp had before (Enter A, W A S D the left
/// stick, I J K L the right, Z and C the triggers).
pub(crate) const ACTIONS: &[Action] = {
    use Mode::*;
    use Press::*;
    &[
        pc("forward", Foot, "Move forward", b"W", Left(0, 1)),
        pc("back", Foot, "Move back", b"S", Left(0, -1)),
        pc("left", Foot, "Move left", b"A", Left(-1, 0)),
        pc("right", Foot, "Move right", b"D", Left(1, 0)),
        pc("sprint", Foot, "Run, again to sprint", &[SHIFT], Button(LEFT_STICK)),
        pc("jump", Foot, "Jump, climb", &[SPACE], Button(A)),
        pc("crouch", Foot, "Crouch", &[CTRL, b'X'], Button(B)),
        pc("shoot", Foot, "Shoot", &[LMB], RightTrigger),
        pc("aim", Foot, "Aim", &[RMB], LeftTrigger),
        pc("interact", Foot, "Interact", b"E", Button(Y)),
        pc("cover", Foot, "Cover", b"Q", Button(RIGHT_SHOULDER)),
        pc("camera", Foot, "Camera (hold)", b"V", Button(DOWN)),
        pc("swap_weapon", Aiming, "Swap weapon (while aiming)", &[WHEEL_UP, WHEEL_DOWN], Button(Y)),
        pc("accelerate", Driving, "Accelerate", b"W", RightTrigger),
        pc("brake", Driving, "Brake, reverse", b"S", LeftTrigger),
        pc("steer_left", Vehicle, "Steer left", b"A", Left(-1, 0)),
        pc("steer_right", Vehicle, "Steer right", b"D", Left(1, 0)),
        pc("lean_forward", Driving, "Lean forward", &[SHIFT], Left(0, 1)),
        pc("lean_back", Driving, "Lean back", &[CTRL], Left(0, -1)),
        pc("handbrake", Vehicle, "Handbrake", &[SPACE], Button(A)),
        pc("vehicle_shoot", Vehicle, "Shoot from the vehicle", &[LMB], Button(RIGHT_SHOULDER)),
        pc("sidearm", Vehicle, "Draw a sidearm", &[RMB], Button(LEFT_SHOULDER)),
        pc("horn", Vehicle, "Horn, nitrous", b"E", Button(LEFT_STICK)),
        pc("radio", Vehicle, "Radio (hold)", b"Q", Button(LEFT)),
        pc("headlights", Vehicle, "Headlights", b"H", Button(B)),
        pc("duck", Vehicle, "Duck", b"X", Button(B)),
        pc("vehicle_camera", Vehicle, "Camera (hold)", b"V", Button(LEFT)),
        pc("fly_nose_down", Flying, "Aircraft: nose down", b"W", Left(0, 1)),
        pc("fly_nose_up", Flying, "Aircraft: nose up", b"S", Left(0, -1)),
        pc("fly_throttle", Flying, "Aircraft: throttle", &[SHIFT], RightTrigger),
        pc("fly_brake", Flying, "Aircraft: brake", &[CTRL], LeftTrigger),
        pc("map_up", Map, "Pan map up", b"W", Left(0, 1)),
        pc("map_down", Map, "Pan map down", b"S", Left(0, -1)),
        pc("map_left", Map, "Pan map left", b"A", Left(-1, 0)),
        pc("map_right", Map, "Pan map right", b"D", Left(1, 0)),
        pc("map_zoom_in", Map, "Zoom map in", &[WHEEL_UP, LMB], RightTrigger),
        pc("map_zoom_out", Map, "Zoom map out", &[WHEEL_DOWN, RMB], LeftTrigger),
        pc("map_next_tab", Map, "Next menu tab", b"Q", Button(RIGHT_SHOULDER)),
        pc("map_recenter", Map, "Recenter map", &[SHIFT], Button(LEFT_STICK)),
        pc("enter_exit", Both, "Get in, get out", b"F", Button(Y)),
        pc("switch_mode", Both, "Switch on-foot/vehicle keys", &[CAPS], Flip),
        pc("reload", Both, "Reload, melee", b"R", Button(X)),
        pc("zoom", Both, "Zoom (while aiming)", &[MMB], Button(RIGHT_STICK)),
        pc("focus", Both, "Focus mode (L3 + R3)", &[], Focus),
        pc("look_behind", Both, "Look behind (hold)", b"C", Button(RIGHT_STICK)),
        pc("loadout", Both, "Loadout (hold), holster", &[TAB], Button(LEFT_SHOULDER)),
        pc("detonate", Both, "Detonate", b"G", Button(RIGHT)),
        pc("partner_menu", Both, "Partner menu (hold)", &[ALT], Button(RIGHT)),
        pc("hud", Both, "HUD and objective", b"Z", Button(DOWN)),
        pc("map", Both, "Map", b"MP", Button(VIEW)),
        pc("pause", Both, "Pause", &[ESC], Button(MENU)),
        pc("accept", Both, "Menus: accept", &[ENTER], Button(A)),
        pc("menu_back", Both, "Menus: back", &[BACKSPACE], Button(B)),
        pc("phone_up", Both, "Phone, D-pad up", &[ARROW_UP], Button(UP)),
        pc("phone_down", Both, "Phone, D-pad down", &[ARROW_DOWN], Button(DOWN)),
        pc("phone_left", Both, "Phone, D-pad left", &[ARROW_LEFT], Button(LEFT)),
        pc("phone_right", Both, "Phone, D-pad right", &[ARROW_RIGHT], Button(RIGHT)),
        pc("rs_up", Both, "Right stick up", b"I", Right(0, 1)),
        pc("rs_down", Both, "Right stick down", b"K", Right(0, -1)),
        pc("rs_left", Both, "Right stick left", b"J", Right(-1, 0)),
        pc("rs_right", Both, "Right stick right", b"L", Right(1, 0)),
        pad("pad_a", "A", &[ENTER], Button(A)),
        pad("pad_b", "B", &[BACKSPACE], Button(B)),
        pad("pad_x", "X", b"X", Button(X)),
        pad("pad_y", "Y", b"Y", Button(Y)),
        pad("pad_lb", "LB", b"Q", Button(LEFT_SHOULDER)),
        pad("pad_rb", "RB", b"E", Button(RIGHT_SHOULDER)),
        pad("pad_lt", "LT", b"Z", LeftTrigger),
        pad("pad_rt", "RT", b"C", RightTrigger),
        pad("pad_menu", "Menu", &[ESC], Button(MENU)),
        pad("pad_view", "View", &[TAB], Button(VIEW)),
        pad("pad_up", "D-pad up", &[ARROW_UP], Button(UP)),
        pad("pad_down", "D-pad down", &[ARROW_DOWN], Button(DOWN)),
        pad("pad_left", "D-pad left", &[ARROW_LEFT], Button(LEFT)),
        pad("pad_right", "D-pad right", &[ARROW_RIGHT], Button(RIGHT)),
        pad("pad_ls_up", "Left stick up", b"W", Left(0, 1)),
        pad("pad_ls_down", "Left stick down", b"S", Left(0, -1)),
        pad("pad_ls_left", "Left stick left", b"A", Left(-1, 0)),
        pad("pad_ls_right", "Left stick right", b"D", Left(1, 0)),
        pad("pad_rs_up", "Right stick up", b"I", Right(0, 1)),
        pad("pad_rs_down", "Right stick down", b"K", Right(0, -1)),
        pad("pad_rs_left", "Right stick left", b"J", Right(-1, 0)),
        pad("pad_rs_right", "Right stick right", b"L", Right(1, 0)),
        pad("pad_focus", "Focus mode (L3 + R3)", &[], Focus),
        pad("pad_l3", "Left stick click", b"F", Button(LEFT_STICK)),
        pad("pad_r3", "Right stick click", b"H", Button(RIGHT_STICK)),
    ]
};

/// The action whose file key is `key` (`key_<id>`), by its index.
pub(crate) fn action_of_key(key: &str) -> Option<usize> {
    let id = key.strip_prefix("key_")?;
    ACTIONS.iter().position(|a| a.id == id)
}

// ---------------------------------------------------------------- the controls in force

/// What the settings ask for (`crate::settings`); the defaults until they
/// say otherwise.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Controls {
    pub(crate) layout: Layout,
    pub(crate) mouse_look: bool,
    /// The mouse look turns the title's camera directly in the world
    /// (`super::camera`), as the right stick elsewhere; off, as the right
    /// stick everywhere.
    pub(crate) raw_look: bool,
    /// A factor on the look's speed, 0.05 to 10.
    pub(crate) sensitivity: f32,
    pub(crate) invert: bool,
    /// Milliseconds from the centre to full steering; 0 at once.
    pub(crate) steer_ms: u32,
    /// Milliseconds the throttle key takes from none to full throttle in
    /// a vehicle, and from full back to none; 0 at once.
    pub(crate) throttle_ms: u32,
    /// Per action of [`ACTIONS`]: its keys, `None` for its default.
    pub(crate) binds: Vec<Option<Vec<u8>>>,
}

impl Default for Controls {
    fn default() -> Controls {
        Controls {
            layout: Layout::Pc,
            mouse_look: true,
            raw_look: true,
            sensitivity: 1.0,
            invert: false,
            steer_ms: 200,
            throttle_ms: 0,
            binds: vec![None; ACTIONS.len()],
        }
    }
}

impl Controls {
    /// The keys of action `i` in force.
    pub(crate) fn keys_of(&self, i: usize) -> &[u8] {
        self.binds.get(i).and_then(Option::as_deref).unwrap_or(ACTIONS[i].keys)
    }

    /// The other actions of `i`'s layout that a key of `vk` also presses
    /// at the same time as `i`.
    pub(crate) fn also(&self, i: usize, vk: u8) -> Vec<usize> {
        let a = &ACTIONS[i];
        (0..ACTIONS.len())
            .filter(|&j| j != i && ACTIONS[j].layout == a.layout && ACTIONS[j].mode.meets(a.mode))
            .filter(|&j| self.keys_of(j).contains(&vk))
            .collect()
    }
}

static CONTROLS: LazyLock<Mutex<Controls>> = LazyLock::new(|| Mutex::new(Controls::default()));
/// One more at each change; the pad takes the controls again when it
/// differs from the one it took.
static VERSION: AtomicU64 = AtomicU64::new(1);
/// The poll asks this every time (the pointer is held while it is on).
static MOUSE_LOOK: AtomicBool = AtomicBool::new(true);
/// The PC layout's idea of whether the player is in a vehicle, and
/// whether at an aircraft's controls there (the aircraft keys).
static VEHICLE: AtomicBool = AtomicBool::new(false);
static FLYING: AtomicBool = AtomicBool::new(false);
static PAUSE_MENU: AtomicBool = AtomicBool::new(false);
/// This build's seat is read ([`seat_placed`]).
static SEAT_READ: AtomicBool = AtomicBool::new(false);
/// The last read, one word so that a poll never takes one read's seat with
/// another's player: the [`Seat`] + 1 in the top byte (0: none yet), the
/// player read with it ([`seat_seen`]) in [`PLAYER_BITS`]; and when (µs,
/// `super::now`).
static SEAT: AtomicU64 = AtomicU64::new(0);
static SEAT_AT: AtomicU64 = AtomicU64::new(0);
/// The bits of [`SEAT`] that hold the player.
const PLAYER_BITS: u64 = (1 << 56) - 1;
/// A read older than this is none: the title is not in play (a menu, a
/// pause, a load), and the keys stay as they are.
const SEAT_FRESH: u64 = 250_000;

/// `LARP_KEYS_TRACE=1` (off unless set, read once): each change of the PC
/// layout's seat read is logged, with whether it is of another character
/// and the keys in use (to tell after a stuck moment whether the seat was
/// read and which keys were in use). No key, button, stick or address.
fn trace() -> bool {
    static TRACE: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("LARP_KEYS_TRACE").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("keys trace: on (LARP_KEYS_TRACE): changes of the seat read are logged");
        }
        on
    });
    *TRACE
}

/// A seat read: the seat and the player it is of.
type SeatRead = (Seat, u64);

/// Where the local player sits, as the PC layout's keys care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    OnFoot,
    /// At the wheel of a car, bike or boat.
    Driver,
    /// At the controls of a plane, helicopter or blimp.
    Pilot,
    /// In a vehicle, not at its controls: the on-foot keys (the mouse's
    /// buttons aim and shoot from the seat).
    Passenger,
}

impl Seat {
    const ALL: [Seat; 4] = [Seat::OnFoot, Seat::Driver, Seat::Pilot, Seat::Passenger];

    /// The vehicle keys are the ones for it.
    fn at_the_controls(self) -> bool {
        matches!(self, Seat::Driver | Seat::Pilot)
    }
}

/// This build's seat is read: the PC layout's on-foot and vehicle keys
/// follow it ([`seat_seen`]). `apps/larp` calls it once, before the title
/// runs.
pub fn seat_placed() {
    if !SEAT_READ.swap(true, Ordering::Relaxed) {
        tracing::info!(
            "keyboard: the PC layout's keys follow the seat (the vehicle keys at a vehicle's controls, the aircraft keys at an aircraft's, the on-foot keys elsewhere)"
        );
    }
}

/// The pause menu (including the map), sampled on the title's thread.
/// A missing seat update alone can also mean a load or a slow frame.
pub fn pause_menu_seen(open: bool) {
    PAUSE_MENU.store(open, Ordering::Relaxed);
}

/// Where the player sits now, read on the title's own thread while it is
/// in play (`apps/larp`, after each look of its cameras), and who the
/// player is: `player`, the character the local player controls (its
/// object's address; the low 56 bits are kept), which a switch of
/// characters changes while the seat may stay the same.
pub fn seat_seen(seat: Seat, player: u64) {
    SEAT.store(((u64::from(seat as u8) + 1) << 56) | (player & PLAYER_BITS), Ordering::Relaxed);
    SEAT_AT.store(super::now().max(1), Ordering::Relaxed);
}

/// The seat last read and its player, if it is fresh at `now` (µs).
fn seat_now(now: u64) -> Option<SeatRead> {
    let at = SEAT_AT.load(Ordering::Relaxed);
    if !SEAT_READ.load(Ordering::Relaxed) || at == 0 || now.saturating_sub(at) >= SEAT_FRESH {
        return None;
    }
    let word = SEAT.load(Ordering::Relaxed);
    let seat = Seat::ALL.get(usize::try_from(word >> 56).ok()?.checked_sub(1)?).copied()?;
    Some((seat, word & PLAYER_BITS))
}

/// Changes the controls in force; the poll takes them at its next.
pub(crate) fn update(change: impl FnOnce(&mut Controls)) {
    let mut c = CONTROLS.lock().unwrap_or_else(|e| e.into_inner());
    change(&mut c);
    c.sensitivity = if c.sensitivity.is_finite() { c.sensitivity.clamp(0.05, 10.0) } else { 1.0 };
    MOUSE_LOOK.store(c.mouse_look, Ordering::Release);
    super::camera::set(c.mouse_look, c.raw_look, c.sensitivity, c.invert);
    VERSION.fetch_add(1, Ordering::AcqRel);
}

/// The controls in force.
pub(crate) fn controls() -> Controls {
    CONTROLS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Whether the mouse turns the camera (and is held in the window).
pub(super) fn mouse_look() -> bool {
    MOUSE_LOOK.load(Ordering::Acquire)
}

/// A line for the settings menu: which keys the PC layout uses now.
pub(crate) fn status() -> String {
    let c = controls();
    if c.layout != Layout::Pc {
        return String::new();
    }
    if PAUSE_MENU.load(Ordering::Relaxed) {
        return "Map keys are active. Close the map to resume the previous controls.".to_owned();
    }
    let flip = ACTIONS.iter().position(|a| a.press == Press::Flip).map(|i| c.keys_of(i).to_vec()).unwrap_or_default();
    let now = match (VEHICLE.load(Ordering::Relaxed), FLYING.load(Ordering::Relaxed)) {
        (true, true) => "aircraft",
        (true, false) => "vehicle",
        (false, _) => "on-foot",
    };
    match (SEAT_READ.load(Ordering::Relaxed), flip.first()) {
        (true, Some(&vk)) => format!(
            "The {now} keys now. They follow the seat: the vehicle keys at the wheel, the aircraft keys when flying, the on-foot keys on foot and as a passenger; {} switches by hand.",
            key_shown(vk)
        ),
        (true, None) => {
            format!("The {now} keys now. They follow the seat: the vehicle keys at the wheel, the aircraft keys when flying, the on-foot keys on foot and as a passenger.")
        }
        (false, Some(&vk)) => format!("The {now} keys now; {} switches.", key_shown(vk)),
        (false, None) => format!("The {now} keys now; no key switches them."),
    }
}

// ---------------------------------------------------------------- the mouse as the right stick

/// The mouse look's shape, from the environment once: `LARP_MOUSE_DEADZONE`
/// (0 to 0.9; 0.2 when unset), `LARP_MOUSE_FULL` (counts a second at full
/// deflection at sensitivity 1; 6000 when unset) and
/// `LARP_MOUSE_CURVE_POWER` (0.2 to 8; 2 when unset, 1 a straight line).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    deadzone: f32,
    full: f32,
    power: f32,
}

impl Shape {
    const DEFAULT: Shape = Shape { deadzone: 0.2, full: 6000.0, power: 2.0 };

    fn from_env() -> Shape {
        let number = |name: &str| {
            let text = std::env::var(name).ok()?;
            let v = text.trim().parse::<f32>().ok().filter(|v| v.is_finite());
            if v.is_none() {
                tracing::warn!("{name}={text} is not a number, not used");
            }
            v
        };
        let d = Shape::DEFAULT;
        let shape = Shape {
            deadzone: number("LARP_MOUSE_DEADZONE").map_or(d.deadzone, |v| v.clamp(0.0, 0.9)),
            full: number("LARP_MOUSE_FULL").filter(|&v| v >= 1.0).unwrap_or(d.full),
            power: number("LARP_MOUSE_CURVE_POWER").map_or(d.power, |v| v.clamp(0.2, 8.0)),
        };
        if shape != d {
            tracing::info!(?shape, "mouse look: shaped by the environment");
        }
        shape
    }
}

static SHAPE: LazyLock<Shape> = LazyLock::new(Shape::from_env);

/// Mouse motion as the right stick. A stick is a speed and the mouse a
/// distance: the stick is the mouse's speed over the last of the title's
/// frames (so each frame sees all the motion since the one before; at 20
/// frames a second a fixed 32 ms window missed a third of it), `full`
/// counts a second (times the sensitivity) at full deflection. The title
/// turns faster than in proportion to the stick, so the stick is the
/// speed's `power`-th root and the turn follows the mouse's speed; any
/// motion shows at least `deadzone` out, along its direction, to get past
/// the title's own dead zone.
#[derive(Clone, Debug)]
pub(super) struct Look {
    /// Sensitivity on x and y; y negative inverts.
    scale: (f32, f32),
    shape: Shape,
    moves: VecDeque<(u64, i32, i32)>,
}

impl Look {
    /// The window until a frame's length is known, and the bounds a
    /// frame's length is held to, in µs.
    const WINDOW: u64 = 32_000;
    const SHORTEST: u64 = 8_000;
    const LONGEST: u64 = 100_000;

    fn new(sensitivity: f32, invert: bool, shape: Shape) -> Look {
        Look { scale: (sensitivity, if invert { -sensitivity } else { sensitivity }), shape, moves: VecDeque::new() }
    }

    /// The right stick after `dx`, `dy` counts arrived at `now` (µs);
    /// `frame`: the title's frame length now (µs), if known.
    fn step(&mut self, dx: i32, dy: i32, now: u64, frame: Option<u64>) -> (f32, f32) {
        let window = frame.map_or(Self::WINDOW, |f| f.clamp(Self::SHORTEST, Self::LONGEST));
        if dx != 0 || dy != 0 {
            self.moves.push_back((now, dx, dy));
        }
        while self.moves.front().is_some_and(|&(at, ..)| at + window <= now) {
            self.moves.pop_front();
        }
        let (sx, sy) = self.moves.iter().fold((0i64, 0i64), |(x, y), &(_, dx, dy)| (x + i64::from(dx), y + i64::from(dy)));
        let per_second = 1e6 / window as f32;
        let x = sx as f32 * per_second * self.scale.0 / self.shape.full;
        let y = -(sy as f32) * per_second * self.scale.1 / self.shape.full;
        let out = x.hypot(y);
        if out == 0.0 {
            return (0.0, 0.0);
        }
        let shaped = if self.shape.power == 1.0 { out.min(1.0) } else { out.min(1.0).powf(self.shape.power.recip()) };
        let to = (self.shape.deadzone + (1.0 - self.shape.deadzone) * shaped) / out;
        ((x * to).clamp(-1.0, 1.0), (y * to).clamp(-1.0, 1.0))
    }
}

/// The title's frame length, from its frame count as polls see it change:
/// the mean of the last few frames, in µs.
#[derive(Default, Debug)]
struct FrameClock {
    seen: Option<(u64, u64)>,
    mean: Option<f32>,
}

impl FrameClock {
    /// Longer is a stall (loading), no frame length.
    const STALL: f32 = 250_000.0;

    /// After a poll at `now` (µs) saw `frames` begun: the frame length.
    fn step(&mut self, frames: u64, now: u64) -> Option<u64> {
        match self.seen {
            Some((before, at)) if frames > before => {
                let length = now.saturating_sub(at) as f32 / (frames - before) as f32;
                if length <= Self::STALL {
                    self.mean = Some(self.mean.map_or(length, |mean| mean + (length - mean) * 0.25));
                }
                self.seen = Some((frames, now));
            }
            Some((before, _)) if frames == before => {}
            _ => self.seen = Some((frames, now)),
        }
        self.mean.map(|mean| mean as u64)
    }
}

/// Keyboard steering eased in and out, as the PC game does it: in a
/// vehicle the left stick's x goes from the centre to full in `out` and
/// from full back to the centre in `back` (half of `out`), and from one
/// side to the other back through the centre first. On foot the keys stay
/// what they were: full at once.
#[derive(Clone, Debug)]
struct Steer {
    /// µs from the centre to full, and from full to the centre.
    out: f32,
    back: f32,
    x: f32,
    at: Option<u64>,
}

impl Steer {
    fn new(ms: u32) -> Steer {
        let out = (ms as f32 * 1000.0).max(1.0);
        Steer { out, back: (out / 2.0).max(1.0), x: 0.0, at: None }
    }

    /// The stick's x at `now` (µs), the keys asking for `target` (-1 to 1).
    fn step(&mut self, target: f32, now: u64) -> f32 {
        let mut left = self.at.map_or(0, |at| now.saturating_sub(at)) as f32;
        self.at = Some(now);
        // At most two legs: back to the centre, then out to the target.
        for _ in 0..2 {
            if self.x == target || left <= 0.0 {
                break;
            }
            let homeward = self.x != 0.0 && (target == 0.0 || target.signum() != self.x.signum());
            let (to, time) = if homeward {
                (if target.signum() == self.x.signum() { target } else { 0.0 }, self.back)
            } else {
                (target, self.out)
            };
            let distance = (to - self.x).abs();
            let reach = left / time;
            if reach >= distance {
                self.x = to;
                left -= distance * time;
            } else {
                self.x += reach * (to - self.x).signum();
                left = 0.0;
            }
        }
        self.x
    }

    /// Back at the centre (on foot), from `now`.
    fn rest(&mut self, now: u64) {
        self.x = 0.0;
        self.at = Some(now);
    }
}

/// The keyboard's throttle eased in and out, so it can be feathered: in a
/// vehicle the right trigger climbs from none to full over `full` while a
/// key that presses it is held, and falls back at the same rate when it is
/// let go, so tapping the key holds the trigger part-way (the title asks
/// for an engine revved and held inside a band; with the trigger at full
/// or nothing at once a player could not, 2026-12-08). On foot it is the
/// shot: at once.
#[derive(Clone, Debug)]
struct Throttle {
    /// µs from none to full, and from full to none.
    full: f32,
    level: f32,
    at: Option<u64>,
}

impl Throttle {
    fn new(ms: u32) -> Throttle {
        Throttle { full: (ms as f32 * 1000.0).max(1.0), level: 0.0, at: None }
    }

    /// The trigger at `now` (µs), the keys asking for `target` (0 to 1).
    fn step(&mut self, target: f32, now: u64) -> f32 {
        let elapsed = self.at.map_or(0, |at| now.saturating_sub(at)) as f32;
        self.at = Some(now);
        let reach = elapsed / self.full;
        self.level = if target > self.level { (self.level + reach).min(target) } else { (self.level - reach).max(target) };
        self.level
    }

    /// None (on foot), from `now`.
    fn rest(&mut self, now: u64) {
        self.level = 0.0;
        self.at = Some(now);
    }
}

/// Wheel notches as presses of [`WHEEL_UP`] and [`WHEEL_DOWN`], one after
/// another: each held `HOLD` (longer than a slow frame of the title's), a
/// `GAP` between.
#[derive(Default, Debug)]
struct Wheel {
    rest: i32,
    queue: VecDeque<u8>,
    held: Option<(u8, u64)>,
    gap_until: u64,
}

impl Wheel {
    const HOLD: u64 = 100_000;
    const GAP: u64 = 50_000;
    const QUEUE: usize = 4;

    /// The wheel key held at `now`, after `delta` wheel units arrived.
    fn step(&mut self, delta: i32, now: u64) -> Option<u8> {
        self.rest = self.rest.saturating_add(delta);
        while self.rest.unsigned_abs() >= 120 {
            let key = if self.rest > 0 { WHEEL_UP } else { WHEEL_DOWN };
            self.rest -= 120 * self.rest.signum();
            if self.queue.len() < Self::QUEUE {
                self.queue.push_back(key);
            }
        }
        if let Some((key, until)) = self.held {
            if now < until {
                return Some(key);
            }
            self.held = None;
            self.gap_until = now + Self::GAP;
        }
        if now < self.gap_until {
            return None;
        }
        let key = self.queue.pop_front()?;
        self.held = Some((key, now + Self::HOLD));
        Some(key)
    }
}

// ---------------------------------------------------------------- the pad

type Binding = (u8, Mode, Press);

/// The keyboard and the mouse as one pad, by the controls in force.
pub(super) struct KeyPad {
    /// The controls' version taken ([`VERSION`]); 0: none yet.
    version: u64,
    layout: Layout,
    bindings: Vec<Binding>,
    /// The keys of the `aim` action: held on foot, the `Aiming` bindings
    /// press.
    aim: Vec<u8>,
    /// The key that switches on foot / in a vehicle, for the notice.
    flip_key: Option<u8>,
    look: Option<Look>,
    /// Eased keyboard steering in a vehicle; none: at once.
    steer: Option<Steer>,
    /// Eased keyboard throttle in a vehicle; none: at once.
    throttle: Option<Throttle>,
    /// The layout's idea of whether the player is in a vehicle.
    vehicle: bool,
    /// Temporarily overrides the seat and manual switch in the PC layout.
    map: bool,
    /// The seat the keys follow now and the player it is of, and a new
    /// read seen since (µs), not yet held for [`KeyPad::SEAT_HOLD`].
    seat: Option<Seat>,
    player: Option<u64>,
    seat_new: Option<(SeatRead, u64)>,
    /// With [`trace`]: the last seat read logged (its seat, and whether it
    /// was of another character).
    traced_read: Option<Option<(Seat, bool)>>,
    /// Keys and buttons down at the last poll, for presses.
    held: Vec<u8>,
    /// The last switch (µs): a second press soon after it is the same one.
    flipped_at: Option<u64>,
    wheel: Wheel,
    frames: FrameClock,
    /// Until when (µs) the switch's notice shows.
    notice_until: Option<u64>,
}

impl KeyPad {
    const DOUBLE_TAP: u64 = 500_000;
    const NOTICE: u64 = 2_500_000;
    /// A seat held this long (µs) is followed: getting in, being pulled
    /// out or thrown can show another for a frame or two.
    const SEAT_HOLD: u64 = 200_000;

    pub(super) fn new() -> KeyPad {
        KeyPad {
            version: 0,
            layout: Layout::Pc,
            bindings: Vec::new(),
            aim: Vec::new(),
            flip_key: None,
            look: None,
            steer: None,
            throttle: None,
            vehicle: false,
            map: false,
            seat: None,
            player: None,
            seat_new: None,
            traced_read: None,
            held: Vec::new(),
            flipped_at: None,
            wheel: Wheel::default(),
            frames: FrameClock::default(),
            notice_until: None,
        }
    }

    /// Takes `c`: the layout's bindings, look, steering and throttle.
    fn take(&mut self, c: &Controls, shape: Shape) {
        self.bindings.clear();
        self.aim.clear();
        self.flip_key = None;
        for (i, a) in ACTIONS.iter().enumerate().filter(|(_, a)| a.layout == c.layout) {
            let keys = c.keys_of(i);
            if a.id == "aim" {
                self.aim.extend_from_slice(keys);
            }
            if a.press == Press::Flip {
                self.flip_key = keys.first().copied();
            }
            self.bindings.extend(keys.iter().map(|&vk| (vk, a.mode, a.press)));
        }
        if c.layout != self.layout || c.layout == Layout::Pad {
            self.set_vehicle(false);
            // (the PC layout follows the seat again from its next poll)
            (self.seat, self.player, self.seat_new) = (None, None, None);
        }
        self.layout = c.layout;
        self.look = c.mouse_look.then(|| Look::new(c.sensitivity, c.invert, shape));
        self.steer = (c.layout == Layout::Pc && c.steer_ms > 0).then(|| Steer::new(c.steer_ms));
        self.throttle = (c.layout == Layout::Pc && c.throttle_ms > 0).then(|| Throttle::new(c.throttle_ms));
        tracing::info!(
            layout = c.layout.name(),
            mouse_look = c.mouse_look,
            raw_look = c.raw_look,
            sensitivity = c.sensitivity,
            invert = c.invert,
            steering_ease_ms = c.steer_ms,
            throttle_ease_ms = c.throttle_ms,
            changed = c.binds.iter().filter(|b| b.is_some()).count(),
            "keyboard and mouse: the controls taken"
        );
    }

    fn set_vehicle(&mut self, vehicle: bool) {
        self.vehicle = vehicle;
        self.say();
    }

    /// The vehicle keys in use are the aircraft's: at an aircraft's
    /// controls by the seat. (Switched by hand with no seat read, they are
    /// the driving ones.)
    fn flying(&self) -> bool {
        self.vehicle && self.seat == Some(Seat::Pilot)
    }

    /// The keys in use, for [`status`].
    fn say(&self) {
        VEHICLE.store(self.vehicle, Ordering::Relaxed);
        FLYING.store(self.flying(), Ordering::Relaxed);
    }

    /// The PC layout's keys follow where the player sits, `read` at `now`
    /// (µs; none: not known now, the keys stay): when the seat or the
    /// player changes and holds for [`KeyPad::SEAT_HOLD`], the vehicle keys
    /// at a vehicle's controls (an aircraft's: the aircraft keys among
    /// them) and the on-foot keys elsewhere. The switch key changes them by
    /// hand until the next change; a switch to another character is one
    /// even in the same seat (the keys set by hand were for the character
    /// before).
    fn follow(&mut self, read: Option<SeatRead>, now: u64) {
        self.trace_read(read);
        let Some((seat, player)) = read.filter(|_| self.layout == Layout::Pc) else {
            self.seat_new = None;
            return;
        };
        if (Some(seat), Some(player)) == (self.seat, self.player) {
            self.seat_new = None;
            return;
        }
        match self.seat_new {
            Some((new, since)) if new == (seat, player) => {
                if now < since + Self::SEAT_HOLD {
                    return;
                }
            }
            _ => {
                self.seat_new = Some(((seat, player), now));
                return;
            }
        }
        let was = (self.vehicle, self.flying());
        let another = self.player.is_some_and(|p| p != player);
        (self.seat, self.player, self.seat_new) = (Some(seat), Some(player), None);
        // (the seat is the new one: `set_vehicle` says which keys)
        self.set_vehicle(seat.at_the_controls());
        if another {
            tracing::debug!(?seat, "keyboard: another character: the keys follow its seat");
        }
        if (self.vehicle, self.flying()) != was {
            let keys = match (self.vehicle, self.flying()) {
                (true, true) => "aircraft",
                (true, false) => "vehicle",
                (false, _) => "on-foot",
            };
            tracing::info!(?seat, "keyboard: the {keys} keys, by the seat");
            // A notice of a switch by hand is out of date now.
            if self.notice_until.take().is_some() {
                larp_gpu::overlay::hide_notice();
            }
        }
    }

    /// The pause map can open by keyboard or pad, and the title can close
    /// it itself. Keep the actual seat and any manual override intact.
    fn context(&mut self, paused: bool, seat: Option<SeatRead>, now: u64) {
        let map = self.layout == Layout::Pc && paused;
        if self.map != map {
            self.map = map;
            // Queued zoom notches must not reach the on-foot bindings.
            self.wheel = Wheel::default();
            tracing::info!(active = map, "keyboard: map keys");
        }
        self.follow(if map { None } else { seat }, now);
    }

    /// The pad of the keys held and the mouse at `now` (µs), by the
    /// controls in force.
    pub(super) fn pad(&mut self, keys: &[u8], mouse: &Mouse, now: u64) -> PadState {
        let version = VERSION.load(Ordering::Acquire);
        if version != self.version {
            self.version = version;
            let c = controls();
            self.take(&c, *SHAPE);
        }
        self.context(PAUSE_MENU.load(Ordering::Relaxed), seat_now(now), now);
        let pad = self.step(keys, mouse, now, larp_gpu::frame::current());
        if self.notice_until.is_some_and(|until| now >= until) {
            self.notice_until = None;
            larp_gpu::overlay::hide_notice();
        }
        pad
    }

    /// With [`trace`]: a line at each change of the seat read (none: out of
    /// play, or no read on this build): the seat, whether it is of another
    /// character than the keys follow, and the keys in use. No input and
    /// no address is logged.
    fn trace_read(&mut self, read: Option<SeatRead>) {
        if !trace() {
            return;
        }
        let another = read.is_some_and(|(_, p)| self.player.is_some_and(|q| q != p));
        let seen = read.map(|(seat, _)| (seat, another));
        if self.traced_read == Some(seen) {
            return;
        }
        self.traced_read = Some(seen);
        let keys = match (self.vehicle, self.flying()) {
            (true, true) => "aircraft",
            (true, false) => "vehicle",
            (false, _) => "on-foot",
        };
        tracing::info!(
            seat = ?seen.map(|(seat, _)| seat),
            another_character = another,
            followed = ?self.seat,
            in_use = keys,
            layout = self.layout.name(),
            "keys trace: the seat read changed"
        );
    }

    /// [`KeyPad::pad`] after the controls are taken: `frames`, the
    /// title's frames begun.
    fn step(&mut self, keys: &[u8], mouse: &Mouse, now: u64, frames: u64) -> PadState {
        let mut down: Vec<u8> = keys.to_vec();
        down.extend(mouse.held());
        down.extend(self.wheel.step(mouse.wheel, now));
        let flip = !self.map
            && self.bindings.iter().any(|&(key, _, press)| {
                press == Press::Flip && down.contains(&key) && !self.held.contains(&key)
            });
        if flip && self.flipped_at.is_none_or(|at| now >= at + Self::DOUBLE_TAP) {
            self.set_vehicle(!self.vehicle);
            self.flipped_at = Some(now);
            let keys = match (self.vehicle, self.flying()) {
                (true, true) => "aircraft",
                (true, false) => "vehicle",
                (false, _) => "on-foot",
            };
            tracing::info!(vehicle = self.vehicle, "keyboard: switched to the {keys} keys");
            self.notice(now);
        }
        let vehicle = !self.map && self.vehicle;
        let foot = !self.map && !self.vehicle;
        let aiming = foot && self.aim.iter().any(|k| down.contains(k));
        let flying = vehicle && self.flying();
        let mut pad = PadState::default();
        let (mut left, mut right) = ((0i32, 0i32), (0i32, 0i32));
        for &(key, when, press) in &self.bindings {
            let applies = match when {
                Mode::Both => true,
                Mode::Foot => foot,
                Mode::Vehicle => vehicle,
                Mode::Aiming => aiming,
                Mode::Driving => vehicle && !flying,
                Mode::Flying => flying,
                Mode::Map => self.map,
            };
            if !applies || !down.contains(&key) {
                continue;
            }
            match press {
                Press::Focus if !self.map => pad.buttons |= LEFT_STICK | RIGHT_STICK,
                Press::Button(bit) => pad.buttons |= bit,
                Press::LeftTrigger => pad.left_trigger = 1.0,
                Press::RightTrigger => pad.right_trigger = 1.0,
                Press::Left(x, y) => left = (left.0 + i32::from(x), left.1 + i32::from(y)),
                Press::Right(x, y) => right = (right.0 + i32::from(x), right.1 + i32::from(y)),
                Press::Focus | Press::Flip => {}
            }
        }
        let unit = |v: i32| v.clamp(-1, 1) as f32;
        let frame = self.frames.step(frames, now);
        let (look_x, look_y) = match &mut self.look {
            Some(look) => look.step(mouse.dx, mouse.dy, now, frame),
            None => (0.0, 0.0),
        };
        pad.left_x = match &mut self.steer {
            Some(steer) if vehicle => steer.step(unit(left.0), now),
            Some(steer) => {
                steer.rest(now);
                unit(left.0)
            }
            None => unit(left.0),
        };
        pad.left_y = unit(left.1);
        match &mut self.throttle {
            Some(throttle) if vehicle => pad.right_trigger = throttle.step(pad.right_trigger, now),
            Some(throttle) => throttle.rest(now),
            None => {}
        }
        pad.right_x = (unit(right.0) + look_x).clamp(-1.0, 1.0);
        pad.right_y = (unit(right.1) + look_y).clamp(-1.0, 1.0);
        self.held = down;
        pad
    }

    /// A notice at the bottom of the picture, for a while: which keys are
    /// in use now, and the key that switches them.
    fn notice(&mut self, now: u64) {
        use larp_gpu::overlay::{Band, Panel, Row, Span, Tone};
        let now_text = match (self.vehicle, self.flying()) {
            (true, true) => "Aircraft keys",
            (true, false) => "Vehicle keys",
            (false, _) => "On-foot keys",
        };
        let other = if self.vehicle { "on foot" } else { "in a vehicle" };
        let mut spans = vec![Span { column: 0, text: now_text.to_owned(), tone: Tone::Heading }];
        let mut columns = now_text.len() as u16;
        if let Some(vk) = self.flip_key {
            let hint = format!("{}: {other}", key_shown(vk));
            spans.push(Span { column: columns + 3, text: hint.clone(), tone: Tone::Dim });
            columns += 3 + hint.len() as u16;
        }
        larp_gpu::overlay::show_notice(Panel { columns, rows: vec![Row { band: Band::Plain, spans }] });
        self.notice_until = Some(now + Self::NOTICE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad_with(c: Controls) -> KeyPad {
        let mut p = KeyPad::new();
        p.take(&c, Shape::DEFAULT);
        p
    }

    fn pc() -> KeyPad {
        pad_with(Controls { mouse_look: false, steer_ms: 0, ..Controls::default() })
    }

    fn press(p: &mut KeyPad, keys: &[u8], now: u64) -> PadState {
        p.step(keys, &Mouse::default(), now, 0)
    }

    fn clicks(p: &mut KeyPad, buttons: u8, now: u64) -> PadState {
        p.step(&[], &Mouse { buttons, ..Mouse::default() }, now, 0)
    }

    /// Two characters the local player can control (their addresses).
    const ONE: u64 = 0x7FF6_1000_0000;
    const TWO: u64 = 0x7FF6_2000_0000;

    /// A seat read of the first character.
    fn sits(seat: Seat) -> Option<SeatRead> {
        Some((seat, ONE))
    }

    /// The quoted strings of the C# array `name` in `text`.
    fn cs_array(text: &str, name: &str) -> Vec<String> {
        let start = text.find(&format!("string[] {name} =")).unwrap_or_else(|| panic!("no {name} in Controls.cs"));
        let body = &text[start..];
        let body = &body[body.find('{').expect("{")..body.find("};").expect("};")];
        let mut out = Vec::new();
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            match c {
                '/' if chars.clone().next() == Some('/') => {
                    // A comment to the line's end.
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                '"' => {
                    let mut s = String::new();
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => s.push(chars.next().expect("an escaped character")),
                            '"' => break,
                            c => s.push(c),
                        }
                    }
                    out.push(s);
                }
                _ => {}
            }
        }
        out
    }

    /// The launcher's copy of the tables (launcher/src/Controls.cs) is
    /// this one's.
    #[test]
    fn the_launcher_has_the_same_tables() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../launcher/src/Controls.cs");
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let actions: Vec<String> = ACTIONS
            .iter()
            .map(|a| format!("{}|{}|{}|{}|{}", a.id, a.layout.name(), a.mode.name(), a.label, write_keys(a.keys)))
            .collect();
        assert_eq!(cs_array(&text, "Actions"), actions, "launcher/src/Controls.cs Actions");
        let keys: Vec<String> = KEYS.iter().map(|k| format!("{}|{:02X}|{}", k.name, k.vk, k.shown)).collect();
        assert_eq!(cs_array(&text, "Keys"), keys, "launcher/src/Controls.cs Keys");
    }

    #[test]
    fn the_table_is_sound() {
        for (i, a) in ACTIONS.iter().enumerate() {
            assert!(a.label.len() <= 30, "{}: label over 30 characters", a.id);
            assert_eq!(a.keys.is_empty(), a.press == Press::Focus, "{}", a.id);
            assert!(ACTIONS[..i].iter().all(|b| b.id != a.id), "{}: twice", a.id);
            assert!(a.id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_'), "{}", a.id);
            for &vk in a.keys {
                assert!(KEYS.iter().any(|k| k.vk == vk), "{}: default key {vk:#x} has no name", a.id);
            }
            assert_eq!(action_of_key(&format!("key_{}", a.id)), Some(i));
        }
        for (i, k) in KEYS.iter().enumerate() {
            assert!(KEYS[..i].iter().all(|o| o.vk != k.vk && !o.name.eq_ignore_ascii_case(k.name)), "{}", k.name);
            assert_eq!(key_code(k.name), Some(k.vk), "{}", k.name);
            assert!(!reserved(k.vk), "{}", k.name);
        }
    }

    #[test]
    fn key_lists_read_and_write() {
        assert_eq!(parse_keys("default"), Some(None));
        assert_eq!(parse_keys(" NONE "), Some(Some(vec![])));
        assert_eq!(parse_keys("Shift, X"), Some(Some(vec![0xA0, b'X'])));
        assert_eq!(parse_keys("m p,m"), Some(Some(vec![b'M', b'P'])));
        assert_eq!(parse_keys("caps, back, x1, X2, 0xC1"), Some(Some(vec![0x14, 0x08, 0x05, 0x06, 0xC1])));
        assert_eq!(parse_keys("F10"), None);
        assert_eq!(parse_keys("0x79"), None);
        assert_eq!(parse_keys("Hyper"), None);
        assert_eq!(parse_keys(""), None);
        assert_eq!(write_keys(&[0xA0, b'X']), "Shift, X");
        assert_eq!(write_keys(&[]), "none");
        assert_eq!(write_keys(&[0xC1]), "0xC1");
        assert_eq!(keys_shown(&[LMB, 0xDC, WHEEL_DOWN]), "Left mouse, \\, Wheel down");
        for k in KEYS {
            assert_eq!(parse_keys(&write_keys(&[k.vk])), Some(Some(vec![k.vk])));
        }
    }

    #[test]
    fn the_pad_layout_is_the_stand_in_pad_as_it_was() {
        let mut p = pad_with(Controls { layout: Layout::Pad, mouse_look: false, ..Controls::default() });
        let s = press(&mut p, &[ENTER, b'W', b'D', b'L', b'Z', ARROW_UP, b'H'], 0);
        assert_eq!(s.buttons, A | UP | RIGHT_STICK);
        assert_eq!((s.left_x, s.left_y, s.right_x, s.right_y), (1.0, 1.0, 1.0, 0.0));
        assert_eq!((s.left_trigger, s.right_trigger), (1.0, 0.0));
        // No mode switch in this layout: Caps Lock is no key of it.
        press(&mut p, &[CAPS], 1);
        assert!(!p.vehicle);
    }

    #[test]
    fn the_pc_layout_on_foot() {
        let mut p = pc();
        let s = press(&mut p, &[b'W', b'A', SHIFT, SPACE], 0);
        assert_eq!((s.left_x, s.left_y), (-1.0, 1.0));
        assert_eq!(s.buttons, LEFT_STICK | A);
        let s = clicks(&mut p, 0b11, 1);
        assert_eq!((s.left_trigger, s.right_trigger), (1.0, 1.0));
        let s = press(&mut p, &[CTRL, b'E', b'Q', b'F'], 2);
        assert_eq!(s.buttons, B | Y | RIGHT_SHOULDER);
        // Opposite keys cancel.
        let s = press(&mut p, b"AD", 3);
        assert_eq!(s.left_x, 0.0);
    }

    #[test]
    fn the_pc_layout_pushes_the_right_stick_by_keys_on_foot_and_in_a_vehicle() {
        let mut p = pc();
        // Both sticks pushed together, as the title asks for some things.
        let s = press(&mut p, b"DJ", 0);
        assert_eq!((s.left_x, s.right_x, s.right_y), (1.0, -1.0, 0.0));
        let s = press(&mut p, b"IL", 1);
        assert_eq!((s.right_x, s.right_y), (1.0, 1.0));
        assert_eq!(press(&mut p, b"K", 2).right_y, -1.0);
        // At a vehicle's wheel the same keys.
        press(&mut p, &[CAPS], 10_000);
        assert!(p.vehicle);
        let s = press(&mut p, b"DJ", 20_000);
        assert_eq!((s.left_x, s.right_x), (1.0, -1.0));
        // With the mouse looking, a key held is a stick held: the mouse at
        // rest adds nothing, and the stick stays out as long as the key.
        let mut p = pad_with(Controls { steer_ms: 0, ..Controls::default() });
        for now in [0, 100_000, 2_000_000] {
            assert_eq!(p.step(b"J", &Mouse::default(), now, 0).right_x, -1.0);
        }
    }

    #[test]
    fn the_keys_follow_the_seat_and_caps_lock_overrides_until_it_changes() {
        let mut p = pc();
        // A seat is followed once it has held for a while.
        p.follow(sits(Seat::Driver), 0);
        assert!(!p.vehicle);
        p.follow(sits(Seat::Driver), 100_000);
        assert!(!p.vehicle);
        p.follow(sits(Seat::Driver), 200_000);
        assert!(p.vehicle);
        let s = press(&mut p, b"W", 210_000);
        assert_eq!((s.right_trigger, s.left_y), (1.0, 0.0));
        // By hand back to the on-foot keys; the same seat keeps them.
        press(&mut p, &[], 220_000);
        press(&mut p, &[CAPS], 230_000);
        assert!(!p.vehicle);
        p.follow(sits(Seat::Driver), 500_000);
        assert!(!p.vehicle);
        // Not known (a pause): the keys stay, and a flicker is no change.
        p.follow(None, 600_000);
        p.follow(sits(Seat::OnFoot), 610_000);
        p.follow(sits(Seat::Driver), 650_000);
        p.follow(sits(Seat::Driver), 900_000);
        assert!(!p.vehicle);
        // Out, as a passenger: the on-foot keys (they ended the override).
        p.follow(sits(Seat::Passenger), 1_000_000);
        p.follow(sits(Seat::Passenger), 1_200_000);
        assert_eq!(p.seat, Some(Seat::Passenger));
        assert!(!p.vehicle);
        let s = press(&mut p, b"W", 1_210_000);
        assert_eq!((s.right_trigger, s.left_y), (0.0, 1.0));
        // A pilot flies on the aircraft keys (below).
        p.follow(sits(Seat::Pilot), 1_300_000);
        p.follow(sits(Seat::Pilot), 1_500_000);
        assert!(p.vehicle && p.flying());
        // The pad layout has no on-foot or vehicle keys.
        let mut pad = pad_with(Controls { layout: Layout::Pad, mouse_look: false, ..Controls::default() });
        pad.follow(sits(Seat::Driver), 0);
        pad.follow(sits(Seat::Driver), 300_000);
        assert!(!pad.vehicle);
    }

    /// A switch to another character ends a switch by hand even when the
    /// new character sits as the one before did: the keys set by hand were
    /// for that one (before, the vehicle keys set on foot stayed after a
    /// switch to a character on foot, W and S the triggers).
    #[test]
    fn a_switch_of_characters_ends_a_switch_by_hand_in_the_same_seat() {
        let mut p = pc();
        p.follow(sits(Seat::OnFoot), 0);
        p.follow(sits(Seat::OnFoot), 200_000);
        assert!(!p.vehicle);
        // The vehicle keys by hand, on foot.
        press(&mut p, &[CAPS], 210_000);
        assert!(p.vehicle);
        press(&mut p, &[], 220_000);
        // The same character on foot: the keys set by hand stay.
        p.follow(sits(Seat::OnFoot), 300_000);
        p.follow(sits(Seat::OnFoot), 600_000);
        assert!(p.vehicle);
        // The switch: out of play a while (no read), then another
        // character, on foot too.
        p.follow(None, 700_000);
        p.follow(None, 2_000_000);
        assert!(p.vehicle);
        p.follow(Some((Seat::OnFoot, TWO)), 2_100_000);
        // (held for a while first, as a seat is)
        assert!(p.vehicle);
        p.follow(Some((Seat::OnFoot, TWO)), 2_300_000);
        assert!(!p.vehicle);
        assert_eq!((p.seat, p.player), (Some(Seat::OnFoot), Some(TWO)));
        // W walks and the left button shoots again.
        let s = press(&mut p, b"W", 2_310_000);
        assert_eq!((s.left_y, s.right_trigger), (1.0, 0.0));
        assert_eq!(clicks(&mut p, 0b01, 2_320_000).right_trigger, 1.0);
        // A read of the other character for a frame or two is no switch.
        p.follow(Some((Seat::OnFoot, ONE)), 2_400_000);
        p.follow(Some((Seat::OnFoot, TWO)), 2_450_000);
        p.follow(Some((Seat::OnFoot, TWO)), 2_800_000);
        assert_eq!(p.player, Some(TWO));
        // At the wheel, the on-foot keys by hand, then a switch to a
        // character at a wheel: the vehicle keys again.
        p.follow(Some((Seat::Driver, TWO)), 3_000_000);
        p.follow(Some((Seat::Driver, TWO)), 3_200_000);
        assert!(p.vehicle);
        press(&mut p, &[], 3_210_000);
        press(&mut p, &[CAPS], 3_220_000);
        assert!(!p.vehicle);
        p.follow(Some((Seat::Driver, ONE)), 3_300_000);
        p.follow(Some((Seat::Driver, ONE)), 3_500_000);
        assert!(p.vehicle && !p.flying());
        // The switch key still switches by hand afterwards.
        press(&mut p, &[], 3_510_000);
        press(&mut p, &[CAPS], 4_100_000);
        assert!(!p.vehicle);
        // A change of layout forgets the character too.
        p.take(&Controls { layout: Layout::Pad, ..Controls::default() }, Shape::DEFAULT);
        assert_eq!((p.seat, p.player), (None, None));
    }

    /// The read is one word: its seat and its player come back as stored,
    /// and none when it is stale or the seat is not read on this build.
    #[test]
    fn the_seat_read_keeps_its_seat_and_its_player_together() {
        // (the only test that touches the statics; no other test asks
        // `seat_now`, as only `KeyPad::pad` does)
        seat_placed();
        for seat in Seat::ALL {
            for player in [0, 1, ONE, TWO, PLAYER_BITS] {
                seat_seen(seat, player);
                let at = SEAT_AT.load(Ordering::Relaxed);
                assert_eq!(seat_now(at), Some((seat, player)));
            }
        }
        // A player's bits above the kept ones never change the seat.
        seat_seen(Seat::OnFoot, u64::MAX);
        let at = SEAT_AT.load(Ordering::Relaxed);
        assert_eq!(seat_now(at), Some((Seat::OnFoot, PLAYER_BITS)));
        seat_seen(Seat::Passenger, TWO);
        let at = SEAT_AT.load(Ordering::Relaxed);
        assert_eq!(seat_now(at), Some((Seat::Passenger, TWO)));
        assert_eq!(seat_now(at + SEAT_FRESH), None);
        SEAT_READ.store(false, Ordering::Relaxed);
        assert_eq!(seat_now(at), None);
    }

    #[test]
    fn at_an_aircrafts_controls_w_a_s_d_are_the_stick_and_shift_and_ctrl_the_triggers() {
        let mut p = pc();
        p.follow(sits(Seat::Pilot), 0);
        p.follow(sits(Seat::Pilot), 200_000);
        assert!(p.vehicle && p.flying());
        // The nose and the roll on W A S D, as the title's prompts picture
        // the left stick; S pulls the nose up and does not brake.
        let s = press(&mut p, b"S", 210_000);
        assert_eq!((s.left_y, s.left_trigger, s.right_trigger), (-1.0, 0.0, 0.0));
        let s = press(&mut p, b"WD", 220_000);
        assert_eq!((s.left_x, s.left_y, s.right_trigger), (1.0, 1.0, 0.0));
        // The throttle with the nose up, and the brake.
        let s = press(&mut p, &[SHIFT, b'S'], 230_000);
        assert_eq!((s.right_trigger, s.left_y, s.buttons), (1.0, -1.0, 0));
        let s = press(&mut p, &[CTRL], 240_000);
        assert_eq!((s.left_trigger, s.left_y, s.buttons), (1.0, 0.0, 0));
        // The rest are the vehicle keys.
        let s = clicks(&mut p, 0b11, 250_000);
        assert_eq!(s.buttons, RIGHT_SHOULDER | LEFT_SHOULDER);
        assert_eq!(press(&mut p, &[SPACE, b'E'], 260_000).buttons, A | LEFT_STICK);
        // By hand to the on-foot keys and back: the aircraft keys again.
        press(&mut p, &[], 270_000);
        press(&mut p, &[CAPS], 280_000);
        assert!(!p.vehicle && !p.flying());
        press(&mut p, &[], 290_000);
        press(&mut p, &[CAPS], 1_000_000);
        assert!(p.flying());
        // Out and into a car: W and S are the triggers, Shift and Ctrl lean.
        p.follow(sits(Seat::OnFoot), 1_100_000);
        p.follow(sits(Seat::OnFoot), 1_300_000);
        assert!(!p.vehicle && !p.flying());
        p.follow(sits(Seat::Driver), 1_400_000);
        p.follow(sits(Seat::Driver), 1_600_000);
        assert!(p.vehicle && !p.flying());
        let s = press(&mut p, &[b'W', CTRL], 1_610_000);
        assert_eq!((s.right_trigger, s.left_y), (1.0, -1.0));
        // Straight from a car's wheel to an aircraft's controls.
        p.follow(sits(Seat::Pilot), 1_700_000);
        p.follow(sits(Seat::Pilot), 1_900_000);
        assert!(p.flying());
        assert_eq!(press(&mut p, b"W", 1_910_000).right_trigger, 0.0);
    }

    #[test]
    fn the_modes_that_meet() {
        use Mode::*;
        let all = [Foot, Vehicle, Both, Aiming, Driving, Flying, Map];
        for a in all {
            for b in all {
                assert_eq!(a.meets(b), b.meets(a), "{a:?} {b:?}");
            }
            assert!(a.meets(a) && a.meets(Both));
        }
        assert!(Foot.meets(Aiming) && !Foot.meets(Vehicle) && !Foot.meets(Driving) && !Aiming.meets(Flying));
        assert!(Vehicle.meets(Driving) && Vehicle.meets(Flying) && !Driving.meets(Flying));
        assert!(all.into_iter().all(|mode| Map.meets(mode) == matches!(mode, Map | Both)));
        // No default key presses two actions at once.
        for (i, a) in ACTIONS.iter().enumerate() {
            for b in &ACTIONS[i + 1..] {
                if a.layout == b.layout && a.mode.meets(b.mode) {
                    assert!(!a.keys.iter().any(|k| b.keys.contains(k)), "{} and {}", a.id, b.id);
                }
            }
        }
    }

    #[test]
    fn the_pause_map_uses_wasd_in_every_seat_and_restores_the_same_controls() {
        for seat in Seat::ALL {
            let mut p = pc();
            p.context(false, Some((seat, 1)), 0);
            p.context(false, Some((seat, 1)), 200_000);
            let before = press(&mut p, &[b'W', SHIFT], 210_000);
            p.context(true, None, 220_000);
            let up = press(&mut p, b"WD", 230_000);
            assert_eq!(up, PadState { left_x: 1.0, left_y: 1.0, ..PadState::default() });
            let down = press(&mut p, b"AS", 240_000);
            assert_eq!(down, PadState { left_x: -1.0, left_y: -1.0, ..PadState::default() });
            let recenter = press(&mut p, &[SHIFT, CTRL, b'Q'], 250_000);
            assert_eq!(recenter, PadState { buttons: LEFT_STICK | RIGHT_SHOULDER, ..PadState::default() });
            assert_eq!(press(&mut p, &[b'M', ENTER, BACKSPACE, ESC], 260_000).buttons, VIEW | A | B | MENU);
            p.context(false, None, 270_000);
            assert_eq!(press(&mut p, &[b'W', SHIFT], 280_000), before);
            assert_eq!(p.seat, Some(seat));
        }
    }

    #[test]
    fn the_map_bypasses_steering_and_throttle_and_keeps_a_manual_switch() {
        let mut p = pad_with(Controls { steer_ms: 200, throttle_ms: 400, ..Controls::default() });
        press(&mut p, &[CAPS], 0);
        let driving = press(&mut p, b"WD", 400_000);
        assert_eq!((driving.left_x, driving.right_trigger), (1.0, 1.0));
        p.context(true, None, 410_000);
        let pan = press(&mut p, b"WA", 410_000);
        assert_eq!((pan.left_x, pan.left_y, pan.right_trigger), (-1.0, 1.0, 0.0));
        assert_eq!(clicks(&mut p, 1, 420_000).right_trigger, 1.0);
        let zoom = p.step(&[], &Mouse { wheel: -240, ..Mouse::default() }, 430_000, 0);
        assert_eq!(zoom.left_trigger, 1.0);
        press(&mut p, &[CAPS], 700_000);
        p.context(false, None, 710_000);
        assert_eq!(press(&mut p, &[CAPS], 710_000), PadState::default());
        assert!(p.vehicle);
        let driving = press(&mut p, b"WD", 810_000);
        assert_eq!((driving.left_x, driving.left_y, driving.right_trigger), (0.5, 0.0, 0.25));
    }

    #[test]
    fn map_zoom_does_not_carry_over_to_another_binding() {
        let mut p = pc();
        p.context(true, None, 0);
        let zoom_in = p.step(&[], &Mouse { wheel: 240, ..Mouse::default() }, 10_000, 0);
        assert_eq!(zoom_in, PadState { right_trigger: 1.0, ..PadState::default() });
        // Both the held notch and the queued one expire when the map closes.
        p.context(false, None, 20_000);
        for now in [20_000, 120_000, 180_000] {
            assert_eq!(clicks(&mut p, 0b10, now), PadState { left_trigger: 1.0, ..PadState::default() });
        }
    }

    #[test]
    fn focus_is_optional_and_presses_both_sticks_for_one_layout() {
        for (layout, id) in [(Layout::Pc, "key_focus"), (Layout::Pad, "key_pad_focus")] {
            let mut c = Controls { layout, ..Controls::default() };
            let i = action_of_key(id).unwrap();
            assert!(c.keys_of(i).is_empty());
            c.binds[i] = parse_keys("U").unwrap();
            let mut p = pad_with(c.clone());
            assert_eq!(press(&mut p, b"U", 10_000).buttons, LEFT_STICK | RIGHT_STICK);
            assert_eq!(press(&mut p, b"", 20_000).buttons, 0);
            if layout == Layout::Pc {
                p.context(true, None, 30_000);
                assert_eq!(press(&mut p, b"U", 40_000).buttons, 0);
            }
            c.binds[i] = parse_keys("default").unwrap();
            assert!(c.keys_of(i).is_empty());
        }
    }

    #[test]
    fn map_rebindings_are_independent_and_pad_keys_stay_literal() {
        let mut c = Controls::default();
        let up = action_of_key("key_map_up").unwrap();
        assert!(c.also(up, b'W').is_empty());
        assert_eq!(c.also(up, ENTER), [action_of_key("key_accept").unwrap()]);
        c.binds[up] = Some(vec![b'T']);
        c.binds[action_of_key("key_map_down").unwrap()] = Some(vec![]);
        let mut p = pad_with(c);
        p.context(true, None, 0);
        assert_eq!(press(&mut p, b"W", 10_000), PadState::default());
        assert_eq!(press(&mut p, b"S", 20_000), PadState::default());
        assert_eq!(press(&mut p, b"T", 30_000).left_y, 1.0);
        p.context(false, None, 40_000);
        assert_eq!(press(&mut p, b"T", 50_000).left_y, 0.0);
        assert_eq!(press(&mut p, b"W", 60_000).left_y, 1.0);
        let mut pad = pad_with(Controls { layout: Layout::Pad, ..Controls::default() });
        pad.context(true, None, 0);
        assert!(!pad.map);
        assert_eq!(press(&mut pad, b"WZ", 10_000), PadState { left_y: 1.0, left_trigger: 1.0, ..PadState::default() });
    }

    #[test]
    fn caps_lock_switches_into_a_vehicle_and_out() {
        let mut p = pc();
        press(&mut p, &[CAPS], 0);
        assert!(p.vehicle);
        // Held: no second switch.
        press(&mut p, &[CAPS], 10_000);
        assert!(p.vehicle);
        let s = press(&mut p, &[b'W', SHIFT], 20_000);
        assert_eq!((s.right_trigger, s.left_y), (1.0, 1.0));
        assert_eq!(s.buttons, 0);
        let s = clicks(&mut p, 0b11, 30_000);
        assert_eq!(s.buttons, RIGHT_SHOULDER | LEFT_SHOULDER);
        assert_eq!((s.left_trigger, s.right_trigger), (0.0, 0.0));
        press(&mut p, &[], 40_000);
        // A second press soon after is the same switch (a double tap).
        press(&mut p, &[CAPS], 100_000);
        assert!(p.vehicle);
        press(&mut p, &[], 110_000);
        press(&mut p, &[CAPS], 700_000);
        assert!(!p.vehicle);
        // F gets in and out and never switches.
        press(&mut p, &[], 800_000);
        let s = press(&mut p, b"F", 1_500_000);
        assert_eq!(s.buttons, Y);
        assert!(!p.vehicle);
    }

    #[test]
    fn the_wheel_swaps_weapons_while_aiming_one_notch_at_a_time() {
        let mut p = pc();
        let aim = |wheel, now, p: &mut KeyPad| p.step(&[], &Mouse { buttons: 0b10, wheel, ..Mouse::default() }, now, 0);
        // Two notches: two presses of Y, apart.
        assert_eq!(aim(240, 0, &mut p).buttons & Y, Y);
        assert_eq!(aim(0, 99_000, &mut p).buttons & Y, Y);
        assert_eq!(aim(0, 100_000, &mut p).buttons & Y, 0);
        assert_eq!(aim(0, 149_000, &mut p).buttons & Y, 0);
        assert_eq!(aim(0, 150_000, &mut p).buttons & Y, Y);
        assert_eq!(aim(0, 260_000, &mut p).buttons & Y, 0);
        // Not aiming: the wheel presses nothing.
        let s = p.step(&[], &Mouse { wheel: 120, ..Mouse::default() }, 400_000, 0);
        assert_eq!(s.buttons, 0);
    }

    #[test]
    fn a_key_bound_again_presses_its_new_action() {
        let jump = ACTIONS.iter().position(|a| a.id == "jump").unwrap();
        let mut c = Controls { mouse_look: false, steer_ms: 0, ..Controls::default() };
        c.binds[jump] = Some(vec![MOUSE4]);
        assert_eq!(c.also(jump, MOUSE4), Vec::<usize>::new());
        let mut p = pad_with(c.clone());
        assert_eq!(press(&mut p, &[SPACE], 0).buttons, 0);
        assert_eq!(clicks(&mut p, 0b1000, 1).buttons, A);
        // Space still handbrakes in a vehicle (its own action).
        let handbrake = ACTIONS.iter().position(|a| a.id == "handbrake").unwrap();
        assert_eq!(c.keys_of(handbrake), &[SPACE]);
        // Aiming follows the aim action's keys.
        let aim = ACTIONS.iter().position(|a| a.id == "aim").unwrap();
        c.binds[aim] = Some(vec![b'T']);
        let mut p = pad_with(c.clone());
        let s = p.step(b"T", &Mouse { wheel: 120, ..Mouse::default() }, 0, 0);
        assert_eq!((s.left_trigger, s.buttons & Y), (1.0, Y));
        // A key on two actions of one mode is said.
        let crouch = ACTIONS.iter().position(|a| a.id == "crouch").unwrap();
        assert_eq!(c.also(crouch, CTRL), Vec::<usize>::new());
        c.binds[crouch] = Some(vec![SPACE]);
        c.binds[jump] = None;
        // Jump is on foot too; the handbrake (in a vehicle) never meets it.
        assert_eq!(c.also(crouch, SPACE), vec![jump]);
        assert_eq!(c.also(handbrake, SPACE), Vec::<usize>::new());
    }

    #[test]
    fn the_mouse_is_the_right_stick() {
        let mut p = pad_with(Controls { steer_ms: 0, ..Controls::default() });
        let s = p.step(&[], &Mouse { dx: 40, ..Mouse::default() }, 0, 0);
        assert!(s.right_x > 0.2 && s.right_y == 0.0, "{s:?}");
        // Mouse forward (dy negative) looks up, unless inverted.
        let s = p.step(&[], &Mouse { dy: -40, ..Mouse::default() }, 40_000, 0);
        assert!(s.right_y > 0.2, "{s:?}");
        // Still: back at rest once the window has passed.
        let s = p.step(&[], &Mouse::default(), 200_000, 0);
        assert_eq!((s.right_x, s.right_y), (0.0, 0.0));
        let mut p = pad_with(Controls { invert: true, ..Controls::default() });
        let s = p.step(&[], &Mouse { dy: -40, ..Mouse::default() }, 0, 0);
        assert!(s.right_y < -0.2, "{s:?}");
        // Off: the mouse moves nothing.
        let mut p = pad_with(Controls { mouse_look: false, ..Controls::default() });
        let s = p.step(&[], &Mouse { dx: 4000, ..Mouse::default() }, 0, 0);
        assert_eq!(s.right_x, 0.0);
    }

    #[test]
    fn the_look_follows_the_speed_and_the_sensitivity() {
        let shape = Shape::DEFAULT;
        let mut slow = Look::new(1.0, false, shape);
        let mut fast = Look::new(1.0, false, shape);
        let mut keen = Look::new(2.0, false, shape);
        // A frame of 33 ms: 60 counts is 1818 counts a second.
        let a = slow.step(20, 0, 0, Some(33_000)).0;
        let b = fast.step(80, 0, 0, Some(33_000)).0;
        let c = keen.step(20, 0, 0, Some(33_000)).0;
        assert!(a > shape.deadzone && a < b && b < 1.0 && a < c, "{a} {b} {c}");
        // Any motion gets past the dead zone; full speed is full deflection.
        let mut one = Look::new(1.0, false, shape);
        assert!(one.step(1, 0, 0, None).0 >= shape.deadzone);
        let mut all = Look::new(1.0, false, shape);
        assert!((all.step(1_000_000, 0, 0, None).0 - 1.0).abs() < 1e-6);
    }

    #[test]
    fn keyboard_steering_eases_in_a_vehicle_only() {
        let mut p = pad_with(Controls { mouse_look: false, steer_ms: 200, ..Controls::default() });
        assert_eq!(press(&mut p, b"D", 0).left_x, 1.0);
        press(&mut p, &[CAPS], 10_000);
        press(&mut p, &[], 20_000);
        let x = press(&mut p, b"D", 120_000).left_x;
        assert!((x - 0.5).abs() < 1e-3, "{x}");
        assert_eq!(press(&mut p, b"D", 220_000).left_x, 1.0);
        // Let go: back in half the time.
        let x = press(&mut p, &[], 270_000).left_x;
        assert!((x - 0.5).abs() < 1e-3, "{x}");
        assert_eq!(press(&mut p, &[], 320_000).left_x, 0.0);
    }

    #[test]
    fn keyboard_throttle_eases_in_a_vehicle_only() {
        let mut p = pad_with(Controls { mouse_look: false, steer_ms: 0, throttle_ms: 400, ..Controls::default() });
        // On foot the right trigger is the shot: at once.
        assert_eq!(clicks(&mut p, 1, 0).right_trigger, 1.0);
        press(&mut p, &[CAPS], 10_000);
        press(&mut p, &[], 20_000);
        // W at the wheel: a tenth of the way each 40 ms.
        let t = press(&mut p, b"W", 220_000).right_trigger;
        assert!((t - 0.5).abs() < 1e-3, "{t}");
        // Let go: back at the same rate.
        let t = press(&mut p, &[], 320_000).right_trigger;
        assert!((t - 0.25).abs() < 1e-3, "{t}");
        // Tapping holds it part-way: 100 ms held, 100 ms not.
        let mut now = 320_000;
        for _ in 0..20 {
            now += 100_000;
            press(&mut p, b"W", now);
            now += 100_000;
            let t = press(&mut p, &[], now).right_trigger;
            assert!((t - 0.25).abs() < 1e-3, "{t}");
        }
        press(&mut p, b"W", now + 1_000_000);
        assert_eq!(press(&mut p, b"W", now + 1_500_000).right_trigger, 1.0);
        // Out on foot it is none again, and the shot at once.
        press(&mut p, &[CAPS], now + 2_000_000);
        assert_eq!(clicks(&mut p, 1, now + 2_010_000).right_trigger, 1.0);
        press(&mut p, &[CAPS], now + 2_600_000);
        let t = press(&mut p, b"W", now + 2_640_000).right_trigger;
        assert!((t - 0.1).abs() < 1e-3, "{t}");
    }

    #[test]
    fn a_change_of_layout_starts_on_foot() {
        let mut p = pc();
        press(&mut p, &[CAPS], 0);
        assert!(p.vehicle);
        p.take(&Controls { layout: Layout::Pad, ..Controls::default() }, Shape::DEFAULT);
        assert!(!p.vehicle);
    }
}

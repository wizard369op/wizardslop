//! What the button prompts (`larp_game::prompts`) need from the input: the
//! keys in force on each pad control, for the key caps ([`prompt_keys`]),
//! and which pads are connected when the title starts, for the automatic
//! choice ([`Pads::now`]). Both are read once, before the title runs: the
//! title draws its button pictures once.
//!
//! The keys come from the bindings ([`super::keys`], read only here): a
//! control shows, first, the stand-in pad's key for it when that key still
//! presses it (Enter for A, the arrows for the direction pad), then the keys
//! of actions that press it in every mode, then on foot, while aiming, in a
//! vehicle, and at an aircraft's controls, each group in the table's order. The picture of a control
//! with no key, or one only the wheel presses, stays the pad's. The right
//! stick shows its keys while the mouse looks around too: where the title
//! pictures that stick it wants it pushed or turned, and in the world the
//! mouse turns the camera, not the stick (played 2026-12-07: a cap that
//! said the mouse could not be done with it).

use larp_core::pad::{PadControl, fallback_key};

use super::keys::{self, ACTIONS, Controls, Mode, Press};
use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP,
    VIEW, X, Y,
};

/// The pad control a key's press drives, if a prompt can picture it.
fn control_of(press: Press) -> Option<PadControl> {
    use PadControl as C;
    Some(match press {
        Press::Button(bit) => match bit {
            MENU => C::Menu,
            VIEW => C::View,
            A => C::A,
            B => C::B,
            X => C::X,
            Y => C::Y,
            UP => C::Up,
            DOWN => C::Down,
            LEFT => C::Left,
            RIGHT => C::Right,
            LEFT_SHOULDER => C::LeftShoulder,
            RIGHT_SHOULDER => C::RightShoulder,
            LEFT_STICK => C::LeftStick,
            RIGHT_STICK => C::RightStick,
            _ => return None,
        },
        Press::LeftTrigger => C::LeftTrigger,
        Press::RightTrigger => C::RightTrigger,
        Press::Left(0, 1) => C::LeftStickUp,
        Press::Left(0, -1) => C::LeftStickDown,
        Press::Left(-1, 0) => C::LeftStickLeft,
        Press::Left(1, 0) => C::LeftStickRight,
        Press::Right(0, 1) => C::RightStickUp,
        Press::Right(0, -1) => C::RightStickDown,
        Press::Right(-1, 0) => C::RightStickLeft,
        Press::Right(1, 0) => C::RightStickRight,
        Press::Left(..) | Press::Right(..) | Press::Flip | Press::Focus => return None,
    })
}

/// Each pad control's keys in force, first choice first (the module's
/// order), for `larp_game::prompts::use_bound_keys`. Call after the
/// settings are read.
pub fn prompt_keys() -> Vec<(PadControl, Vec<u8>)> {
    keys_for(&keys::controls())
}

fn keys_for(c: &Controls) -> Vec<(PadControl, Vec<u8>)> {
    PadControl::ALL
        .iter()
        .map(|&control| {
            // (rank, action, key): the stand-in pad's key first, then by mode.
            let mut found: Vec<(u8, usize, u8)> = Vec::new();
            for (i, action) in ACTIONS.iter().enumerate() {
                if action.layout != c.layout || control_of(action.press) != Some(control) {
                    continue;
                }
                let rank = match action.mode {
                    Mode::Both => 1,
                    Mode::Foot => 2,
                    Mode::Aiming => 3,
                    Mode::Vehicle | Mode::Driving => 4,
                    Mode::Flying => 5,
                    // The title draws a single set of prompts at startup.
                    // Map-only keys must not change the gameplay prompts.
                    Mode::Map => continue,
                };
                for &vk in c.keys_of(i) {
                    found.push((if vk == fallback_key(control) { 0 } else { rank }, i, vk));
                }
            }
            found.sort_by_key(|&(rank, i, _)| (rank, i));
            let mut keys: Vec<u8> = Vec::new();
            for (_, _, vk) in found {
                if !keys.contains(&vk) {
                    keys.push(vk);
                }
            }
            (control, keys)
        })
        .collect()
}

/// The pads connected at one moment, as the automatic prompts read them:
/// Windows' list of input devices and XInput's four slots, without opening
/// a device (SDL may not have started yet).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pads {
    /// A Sony gamepad's name (DualSense, DualShock 4), when one is there.
    pub playstation: Option<&'static str>,
    /// XInput's pads (Xbox pads, and others that act as one).
    pub xinput: usize,
    /// Other game controllers Windows lists (HID gamepads and joysticks).
    pub other: usize,
}

/// Sony's USB vendor id.
const SONY: u32 = 0x054C;

/// A Sony product's name, by its product id; any other Sony game controller
/// counts too, by its generic name.
fn sony_name(product: u32) -> &'static str {
    match product {
        0x05C4 | 0x09CC => "DualShock 4",
        0x0BA0 => "DualShock 4 (wireless adapter)",
        0x0CE6 => "DualSense",
        0x0DF2 => "DualSense Edge",
        _ => "PlayStation controller",
    }
}

impl Pads {
    /// The pads there now.
    pub fn now() -> Pads {
        let mut pads = Pads {
            xinput: host_pads::xinput(),
            ..Pads::default()
        };
        for (vendor, product) in host_pads::game_controllers() {
            if vendor == SONY {
                pads.playstation.get_or_insert(sony_name(product));
            } else {
                pads.other += 1;
            }
        }
        pads
    }

    /// Whether any pad is there.
    pub fn any(&self) -> bool {
        self.playstation.is_some() || self.xinput > 0 || self.other > 0
    }

    /// The pads in a few words, for the log.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(name) = self.playstation {
            parts.push(format!("a {name}"));
        }
        if self.xinput > 0 {
            parts.push(format!(
                "{} XInput pad{}",
                self.xinput,
                if self.xinput == 1 { "" } else { "s" }
            ));
        }
        if self.other > 0 {
            parts.push(format!(
                "{} other game controller{}",
                self.other,
                if self.other == 1 { "" } else { "s" }
            ));
        }
        if parts.is_empty() {
            "no pad".to_owned()
        } else {
            parts.join(", ")
        }
    }
}

mod host_pads {
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    use windows_sys::Win32::UI::Input::{
        GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RID_DEVICE_INFO,
        RIDI_DEVICEINFO, RIM_TYPEHID,
    };

    /// The HID usage page of generic desktop controls, and its joystick and
    /// gamepad usages.
    const GENERIC_DESKTOP: u16 = 0x01;
    const JOYSTICK: u16 = 0x04;
    const GAMEPAD: u16 = 0x05;

    /// XInput's connected slots.
    pub(super) fn xinput() -> usize {
        (0..4u32)
            .filter(|&slot| {
                let mut state = XINPUT_STATE::default();
                // SAFETY: a slot number and room for its state.
                (unsafe { XInputGetState(slot, &mut state) }) == 0
            })
            .count()
    }

    /// The vendor and product ids of the game controllers (HID gamepads and
    /// joysticks) Windows lists. Nothing is opened.
    pub(super) fn game_controllers() -> Vec<(u32, u32)> {
        let entry = size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut count = 0u32;
        // SAFETY: no list asks for the count.
        if unsafe { GetRawInputDeviceList(std::ptr::null_mut(), &mut count, entry) } != 0
            || count == 0
        {
            return Vec::new();
        }
        // A device may come between the two calls: room for a few more.
        let mut devices = vec![RAWINPUTDEVICELIST::default(); count as usize + 8];
        let mut room = devices.len() as u32;
        // SAFETY: room for `room` entries.
        let listed = unsafe { GetRawInputDeviceList(devices.as_mut_ptr(), &mut room, entry) };
        if listed == u32::MAX {
            return Vec::new();
        }
        devices.truncate(listed as usize);
        devices
            .iter()
            .filter(|device| device.dwType == RIM_TYPEHID)
            .filter_map(|device| {
                let mut size = size_of::<RID_DEVICE_INFO>() as u32;
                let mut info = RID_DEVICE_INFO {
                    cbSize: size,
                    ..Default::default()
                };
                // SAFETY: a listed device and room for its info, its size given.
                let got = unsafe {
                    GetRawInputDeviceInfoW(
                        device.hDevice,
                        RIDI_DEVICEINFO,
                        (&raw mut info).cast(),
                        &mut size,
                    )
                };
                if got == u32::MAX || got == 0 || info.dwType != RIM_TYPEHID {
                    return None;
                }
                // SAFETY: Windows says the info is a HID device's.
                let hid = unsafe { info.Anonymous.hid };
                (hid.usUsagePage == GENERIC_DESKTOP && matches!(hid.usUsage, JOYSTICK | GAMEPAD))
                    .then_some((hid.dwVendorId, hid.dwProductId))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The control's keys, by their names in the settings file.
    fn named(c: &Controls, control: PadControl) -> Vec<String> {
        keys_for(c)
            .into_iter()
            .find(|(k, _)| *k == control)
            .map(|(_, vks)| vks.into_iter().map(keys::key_name).collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_pc_layout_names_the_keys_that_press_each_control() {
        use PadControl as C;
        let c = Controls::default();
        let first = |control| named(&c, control).first().cloned().unwrap_or_default();
        // The stand-in pad's key where it still presses the control.
        assert_eq!(first(C::A), "Enter");
        assert_eq!(first(C::B), "Backspace");
        assert_eq!(first(C::Menu), "Esc");
        assert_eq!(first(C::Up), "Up");
        assert_eq!(first(C::Down), "Down");
        assert_eq!(first(C::Left), "Left");
        assert_eq!(first(C::Right), "Right");
        assert_eq!(first(C::LeftStickUp), "W");
        assert_eq!(first(C::LeftStickLeft), "A");
        // Then a key that presses it in every mode, before one on foot.
        assert_eq!(first(C::Y), "F");
        assert_eq!(first(C::X), "R");
        assert_eq!(first(C::View), "M");
        assert_eq!(first(C::LeftShoulder), "Tab");
        // On foot before in a vehicle; the mouse's buttons are keys too.
        assert_eq!(first(C::RightShoulder), "Q");
        assert_eq!(first(C::LeftTrigger), "RMB");
        assert_eq!(first(C::RightTrigger), "LMB");
        assert_eq!(first(C::LeftStick), "Shift");
        assert_eq!(named(&c, C::RightTrigger), ["LMB", "W", "Shift"]);
        // The left stick's keys on foot are an aircraft's too.
        assert_eq!(named(&c, C::LeftStickDown), ["S", "Ctrl"]);
        // The right stick's directions have keys, the mouse looking or not
        // (in the world the mouse is the camera's, not the stick's).
        assert!(c.mouse_look);
        assert_eq!(named(&c, C::RightStickUp), ["I"]);
        assert_eq!(named(&c, C::RightStickDown), ["K"]);
        assert_eq!(named(&c, C::RightStickLeft), ["J"]);
        assert_eq!(named(&c, C::RightStickRight), ["L"]);
    }

    #[test]
    fn the_pad_layout_is_the_stand_in_pad() {
        for mouse_look in [false, true] {
            let c = Controls {
                layout: keys::Layout::Pad,
                mouse_look,
                ..Controls::default()
            };
            for (control, vks) in keys_for(&c) {
                assert_eq!(vks, [fallback_key(control)], "{control:?}");
            }
        }
    }

    #[test]
    fn a_right_stick_direction_without_a_key_has_none() {
        let mut c = Controls::default();
        let left = ACTIONS.iter().position(|a| a.id == "rs_left").unwrap();
        c.binds[left] = Some(Vec::new());
        assert!(named(&c, PadControl::RightStickLeft).is_empty());
        assert_eq!(named(&c, PadControl::RightStickRight), ["L"]);
    }

    #[test]
    fn a_key_bound_again_is_the_one_named() {
        let mut c = Controls::default();
        let accept = ACTIONS.iter().position(|a| a.id == "accept").unwrap();
        c.binds[accept] = Some(vec![0x20]);
        // Enter no longer presses A anywhere: Space (accept, then jump) is first.
        assert_eq!(
            named(&c, PadControl::A).first().map(String::as_str),
            Some("Space")
        );
        let reload = ACTIONS.iter().position(|a| a.id == "reload").unwrap();
        c.binds[reload] = Some(Vec::new());
        // No key left on X: its picture stays the pad's.
        assert!(named(&c, PadControl::X).is_empty());
    }

    #[test]
    fn binding_focus_does_not_relabel_either_stick_click() {
        for layout in [keys::Layout::Pc, keys::Layout::Pad] {
            let mut c = Controls { layout, ..Controls::default() };
            let before = keys_for(&c);
            let focus = ACTIONS.iter().position(|a| a.layout == layout && a.press == Press::Focus).unwrap();
            c.binds[focus] = Some(vec![b'U']);
            assert_eq!(keys_for(&c), before);
        }
    }

    #[test]
    fn every_single_control_press_has_a_prompt() {
        for a in ACTIONS {
            assert_eq!(
                control_of(a.press).is_some(),
                !matches!(a.press, Press::Flip | Press::Focus),
                "{}",
                a.id
            );
        }
    }

    #[test]
    fn pads_are_described_for_the_log() {
        assert_eq!(Pads::default().describe(), "no pad");
        assert!(!Pads::default().any());
        let pads = Pads {
            playstation: Some("DualSense"),
            xinput: 2,
            other: 0,
        };
        assert_eq!(pads.describe(), "a DualSense, 2 XInput pads");
        assert!(pads.any());
        assert_eq!(sony_name(0x0CE6), "DualSense");
        assert_eq!(sony_name(0x09CC), "DualShock 4");
    }
}

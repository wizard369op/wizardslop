//! `LARP_*` switches that are on or off, and may change while the title
//! runs (ported from our AMD VIctory fork's `asked!` and `asked_on!`).
//!
//! A switch read with [`asked!`](crate::asked) is off unless its resolved
//! value is `1`. One read with [`asked_on!`](crate::asked_on) is on unless
//! its value is `0`. The catalog supplies automatic values for selected
//! switches. Either is read once, where it is first asked. In a build
//! with the `diagnostics` feature `LARP_AB` may name it (`crate::ab`): then
//! it does not go by its own variable any more, and is on and off by the
//! A/B's phases, read at every ask. So the code that asks must ask where it
//! acts (for every frame, draw or call), not once at its start.
//!
//! The macros work from any crate that depends on this one
//! (`larp_gpu::asked!("LARP_X")`): what differs between builds is inside
//! [`Switch::on`], compiled here, so the asking crate needs no feature of its
//! own.

use std::sync::OnceLock;

/// One place a switch is asked at: its name, its default, and what was
/// found out the first time.
pub struct Switch {
    name: &'static str,
    default_on: bool,
    /// The switch's number among `LARP_AB`'s, if that names it.
    #[cfg(feature = "diagnostics")]
    bit: OnceLock<Option<u32>>,
    /// Its explicit value or native default, resolved once.
    own: OnceLock<bool>,
}

impl Switch {
    /// For the macros: a switch named `name`, on by default or off.
    pub const fn new(name: &'static str, default_on: bool) -> Switch {
        Switch {
            name,
            default_on,
            #[cfg(feature = "diagnostics")]
            bit: OnceLock::new(),
            own: OnceLock::new(),
        }
    }

    /// Whether the switch is on now. Two loads when `LARP_AB` names it, one
    /// otherwise: it may be asked for every draw.
    #[inline]
    pub fn on(&self) -> bool {
        #[cfg(feature = "diagnostics")]
        if let Some(bit) = *self.bit.get_or_init(|| crate::ab::bit(self.name)) {
            return crate::ab::settled(bit);
        }
        *self
            .own
            .get_or_init(|| value_is_on(self.default_on, crate::tuning::value_os(self.name).as_deref()))
    }
}

/// What a variable's value makes of a switch: one off by default is on with
/// `1` alone, one on by default is off with `0` alone.
fn value_is_on(default_on: bool, value: Option<&std::ffi::OsStr>) -> bool {
    if default_on {
        value.is_none_or(|v| v != "0")
    } else {
        value.is_some_and(|v| v == "1")
    }
}

/// A switch that is off unless its resolved value is `1`, read once. With
/// `LARP_AB` naming it (diagnostics builds, `crate::ab`), on and off while
/// the title runs.
#[macro_export]
macro_rules! asked {
    ($name:literal) => {{
        static SWITCH: $crate::switch::Switch = $crate::switch::Switch::new($name, false);
        SWITCH.on()
    }};
}

/// [`asked!`] for a switch that is on by default: off only with `LARP_X=0`
/// (or in an A/B phase that turns it off).
#[macro_export]
macro_rules! asked_on {
    ($name:literal) => {{
        static SWITCH: $crate::switch::Switch = $crate::switch::Switch::new($name, true);
        SWITCH.on()
    }};
}

/// `LARP_AB_NOOP`: a switch that changes nothing, asked at every present of
/// a diagnostics build. A run with `LARP_AB=30,LARP_AB_NOOP` compares the
/// title with itself: the effect it reads is the measurement's own noise, and
/// one that is not 0 within its error says the phases themselves (their
/// order, the scene's drift) are not a fair comparison.
#[cfg(feature = "diagnostics")]
pub(crate) fn noop() {
    std::hint::black_box(crate::asked!("LARP_AB_NOOP"));
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::value_is_on;

    #[test]
    fn a_switch_off_by_default_is_on_with_one_alone() {
        assert!(!value_is_on(false, None));
        assert!(value_is_on(false, Some(OsStr::new("1"))));
        for value in ["", "0", "true", "yes", "2", " 1", "1 "] {
            assert!(!value_is_on(false, Some(OsStr::new(value))), "{value:?}");
        }
    }

    #[test]
    fn a_switch_on_by_default_is_off_with_zero_alone() {
        assert!(value_is_on(true, None));
        assert!(!value_is_on(true, Some(OsStr::new("0"))));
        for value in ["", "1", "false", "no", "00", " 0", "0 "] {
            assert!(value_is_on(true, Some(OsStr::new(value))), "{value:?}");
        }
    }

    /// A switch nothing names in `LARP_AB` goes by its own variable, read
    /// once: unset, its default, at every ask.
    #[test]
    fn the_macros_answer_their_defaults() {
        let (off, on) = (
            || crate::asked!("LARP_SWITCH_TEST_OFF"),
            || crate::asked_on!("LARP_SWITCH_TEST_ON"),
        );
        assert!(!off() && !off());
        assert!(on() && on());
    }
}

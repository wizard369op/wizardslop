//! Native defaults for the performance options in the catalog. This is an
//! input to the existing readers, never a mutation of the process environment.
//! The device comes from the queue's adapter, not the desktop monitor.

use std::ffi::OsString;
use std::sync::{LazyLock, OnceLock};

use crate::catalog;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// CPU recording, view lookups and thread scheduling.
    Runtime,
    /// Pipeline and shader changes for the automatic or opted-in GPU profile.
    Adapter,
    /// The adapter is supported and the host has room for spare heaps.
    Memory,
}

/// Only the rendering device can qualify. An XT preference carried to
/// another PC must never enable these defaults on a different GPU.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Adapter {
    #[default]
    Other,
    Xtx,
    Xt {
        matching_driver: bool,
    },
}

impl Adapter {
    pub(crate) fn detect(
        card: Option<(u32, u32)>,
        driver: &str,
        rdna: bool,
        byte_views: bool,
        dedicated: usize,
    ) -> Self {
        if card != Some((0x1002, 0x744c)) || !rdna || !byte_views {
            return Self::Other;
        }
        // XT, XTX and GRE share the device ID. Use dedicated memory,
        // never the changing budget. Keep in sync with the launcher.
        let mib = dedicated >> 20;
        let matching_driver = driver == "32.0.32029.2010";
        if matching_driver && mib.abs_diff(24 * 1024) <= 512 {
            Self::Xtx
        } else if mib.abs_diff(20 * 1024) <= 512 {
            Self::Xt { matching_driver }
        } else {
            Self::Other
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Device {
    adapter: Adapter,
    spare: bool,
}

static DEVICE: OnceLock<Device> = OnceLock::new();
static COMPATIBILITY: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("LARP_COMPATIBILITY").is_some_and(|v| v == "1"));

impl Device {
    fn select(adapter: Adapter, xt_requested: bool, free: Option<u64>) -> Self {
        if matches!(adapter, Adapter::Xt { .. }) && !xt_requested {
            return Self::default();
        }
        // The same low-memory boundary as the shorter system RAM cache
        // timeout. Seven 128 MiB upload heaps can be prepared on this path.
        let spare = adapter != Adapter::Other && free.is_some_and(|bytes| bytes >= 4 << 30);
        Self { adapter, spare }
    }

    // Only this driver reproduced NaN payloads in the arithmetic tests.
    // The host checks hardware support separately, even for manual overrides.
    fn native_pairs(self) -> bool {
        matches!(
            self.adapter,
            Adapter::Xtx
                | Adapter::Xt {
                    matching_driver: true
                }
        )
    }

    fn allows(self, scope: Scope) -> bool {
        match scope {
            Scope::Runtime => true,
            Scope::Adapter => self.adapter != Adapter::Other,
            Scope::Memory => self.spare,
        }
    }
}

/// Called once during device creation, before looking up shaders or
/// starting heap workers. Returns whether native half arithmetic may be
/// considered. If identification fails we keep portable defaults.
pub(crate) fn device(adapter: Adapter, free: Option<u64>) -> bool {
    let xt_requested = std::env::var_os("LARP_RX_7900_XT_TUNING").is_some_and(|v| v == "1");
    let d = *DEVICE.get_or_init(|| Device::select(adapter, xt_requested, free));
    if *COMPATIBILITY {
        tracing::info!(
            "performance: compatibility mode, automatic settings and their overrides disabled"
        );
    } else {
        tracing::info!(
            adapter = d.allows(Scope::Adapter),
            spare_heaps = d.spare,
            xt_requested,
            xt_active = matches!(d.adapter, Adapter::Xt { .. }),
            native_pairs_driver = d.native_pairs(),
            "performance: automatic CPU settings, adapter and memory defaults subject to manual overrides"
        );
    }
    d.native_pairs() && !*COMPATIBILITY
}

fn resolve(
    name: &str,
    manual: Option<OsString>,
    compatibility: bool,
    device: Device,
) -> Option<OsString> {
    // A manual opt-in to the old texture experiment can cause blinking
    // surfaces. Compatibility must also restore the conservative recheck.
    if compatibility && name == "LARP_SPLIT_READINESS" {
        return None;
    }
    let Some((scope, value)) = catalog::about(name).and_then(|s| s.tuning) else {
        return manual;
    };
    if compatibility {
        return None;
    }
    manual.or_else(|| device.allows(scope).then(|| OsString::from(value)))
}

/// Read only on initialization. Each hot path keeps its own cached value.
/// An explicit empty or zero value still reaches the normal parser.
pub(crate) fn value_os(name: &str) -> Option<OsString> {
    resolve(
        name,
        std::env::var_os(name),
        *COMPATIBILITY,
        DEVICE.get().copied().unwrap_or_default(),
    )
}

pub(crate) fn value(name: &str) -> Option<String> {
    value_os(name).and_then(|v| v.into_string().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAVI_31: Option<(u32, u32)> = Some((0x1002, 0x744c));
    const DRIVER: &str = "32.0.32029.2010";

    fn detect(mib: usize, driver: &str) -> Adapter {
        Adapter::detect(NAVI_31, driver, true, true, mib << 20)
    }

    #[test]
    fn adapter_and_memory_are_independent_from_runtime_options() {
        for (adapter, requested, matched) in [
            (Adapter::Other, true, false),
            (Adapter::Xtx, false, true),
            (Adapter::Xtx, true, true),
            (detect(20464, DRIVER), false, false),
            (detect(20464, DRIVER), true, true),
        ] {
            for free in [None, Some((4 << 30) - 1), Some(4 << 30), Some(32 << 30)] {
                let d = Device::select(adapter, requested, free);
                let enabled = |name| resolve(name, None, false, d).is_some();
                assert!(enabled("LARP_FEED_FAST"));
                assert_eq!(enabled("LARP_MESH_EXPORT_ONCE"), matched);
                assert_eq!(enabled("LARP_COPY_SLAB"), matched && free >= Some(4 << 30));
                assert_eq!(d.native_pairs(), matched);
            }
        }
    }

    #[test]
    fn dedicated_memory_distinguishes_the_xt_from_the_xtx_and_gre() {
        for mb in [0, 16384, 19967, 20993, 23552, 24063, 25089, 32768] {
            assert_eq!(detect(mb, DRIVER), Adapter::Other);
        }
        for mb in [19968, 20464, 20480, 20992] {
            assert_eq!(
                detect(mb, DRIVER),
                Adapter::Xt {
                    matching_driver: true
                }
            );
        }
        for mb in [24064, 24516, 24576, 25088] {
            assert_eq!(detect(mb, DRIVER), Adapter::Xtx);
        }
    }

    #[test]
    fn a_saved_opt_in_never_overrides_device_and_feature_checks() {
        for bytes in [20464usize << 20, 24516 << 20] {
            for card in [
                None,
                Some((0x1002, 0x7550)),
                Some((0x1002, 0x73bf)),
                Some((0x10de, 0x744c)),
            ] {
                assert_eq!(
                    Adapter::detect(card, DRIVER, true, true, bytes),
                    Adapter::Other
                );
            }
            assert_eq!(
                Adapter::detect(NAVI_31, DRIVER, false, true, bytes),
                Adapter::Other
            );
            assert_eq!(
                Adapter::detect(NAVI_31, DRIVER, true, false, bytes),
                Adapter::Other
            );
        }
        for driver in ["unknown", "", "32.0.32029.2011"] {
            assert_eq!(detect(24516, driver), Adapter::Other);
            let xt = Device::select(detect(20464, driver), true, Some(8 << 30));
            assert!(xt.allows(Scope::Adapter));
            assert!(!xt.native_pairs());
        }
    }

    #[test]
    fn opted_in_xt_uses_the_xtx_catalog_and_respects_overrides_and_compatibility() {
        for free in [None, Some((4 << 30) - 1), Some(4 << 30)] {
            let xtx = Device::select(detect(24516, DRIVER), false, free);
            let xt = Device::select(detect(20464, DRIVER), true, free);
            let off = Device::select(detect(20464, DRIVER), false, free);
            for (key, entry) in catalog::all() {
                let name = format!("LARP_{key}");
                assert_eq!(
                    resolve(&name, None, false, xt),
                    resolve(&name, None, false, xtx),
                    "{key}"
                );
                assert_eq!(
                    resolve(&name, None, false, off),
                    resolve(&name, None, false, Device::default()),
                    "{key}"
                );
                if entry.tuning.is_some() {
                    assert_eq!(
                        resolve(&name, Some("0".into()), false, xt),
                        Some("0".into())
                    );
                    assert_eq!(resolve(&name, Some("1".into()), true, xt), None);
                    assert_eq!(resolve(&name, None, true, xt), None);
                }
            }
        }
    }

    #[test]
    fn compatibility_restores_every_original_reader_even_with_saved_overrides() {
        let d = Device::select(Adapter::Xtx, false, Some(8 << 30));
        let mut counts = [0; 3];
        for (name, entry) in catalog::all() {
            let full = format!("LARP_{name}");
            let Some((scope, expected)) = entry.tuning else {
                let expected = (name != "SPLIT_READINESS").then(|| OsString::from("other"));
                assert_eq!(resolve(&full, Some("other".into()), true, d), expected);
                assert_eq!(resolve(&full, None, false, d), None);
                continue;
            };
            counts[scope as usize] += 1;
            assert_eq!(
                resolve(&full, None, false, d),
                Some(expected.into()),
                "{name}"
            );
            assert_eq!(resolve(&full, None, true, d), None);
            for v in ["", "0", "1", expected, "custom"] {
                assert_eq!(resolve(&full, Some(v.into()), false, d), Some(v.into()));
                assert_eq!(resolve(&full, Some(v.into()), true, d), None);
            }
        }
        assert_eq!(counts, [9, 6, 3]);
    }

    #[test]
    fn the_texture_experiment_is_manual_only_and_paused_in_compatibility_mode() {
        let d = Device::select(detect(20464, DRIVER), true, Some(8 << 30));
        let name = "LARP_SPLIT_READINESS";
        assert_eq!(resolve(name, None, false, d), None);
        assert_eq!(resolve(name, Some("1".into()), false, d), Some("1".into()));
        assert_eq!(resolve(name, Some("1".into()), true, d), None);
    }

    #[test]
    fn no_display_diagnostics_or_draw_skipping_defaults() {
        for name in [
            "LARP_RESOLUTION",
            "LARP_NATIVE_ULTRAWIDE",
            "LARP_UPSCALER",
            "LARP_UPSCALER_SCALE",
            "LARP_FRAME_RATE",
            "LARP_FRAME_GENERATION",
            "LARP_KEEP_GAME_TAA",
            "LARP_REFLECTION_QUALITY",
            "LARP_LOD_SCALE",
            "LARP_SHARPENING",
            "LARP_FRAME_SAMPLES",
            "LARP_HITCH_MS",
            "LARP_HEAP_STATS",
            "LARP_PIPELINE_SKIP_MS",
            "LARP_PIPELINE_WAIT_MS",
        ] {
            assert!(
                catalog::about(name).is_some_and(|s| s.tuning.is_none()),
                "{name}"
            );
        }
    }
}

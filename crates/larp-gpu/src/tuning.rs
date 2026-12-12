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
    /// Pipeline and shader changes validated on this adapter and driver.
    Adapter,
    /// The adapter is supported and the host has room for spare heaps.
    Memory,
}

#[derive(Clone, Copy, Default)]
struct Device {
    tested: bool,
    spare: bool,
}

static DEVICE: OnceLock<Device> = OnceLock::new();
static COMPATIBILITY: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("LARP_COMPATIBILITY").is_some_and(|v| v == "1"));

/// Native half arithmetic has the same device restriction even when
/// requested manually. The feature check itself remains in host creation.
pub(crate) fn tested(card: Option<(u32, u32)>, driver: &str, rdna: bool, dedicated: usize) -> bool {
    // The 7900 XT and GRE share the XTX's device ID. Match the launcher's
    // 24 GiB classification using dedicated memory, never the current budget.
    let mib = dedicated >> 20;
    rdna && card == Some((0x1002, 0x744c))
        && driver == "32.0.32029.2010"
        && (24 * 1024 - 512..=24 * 1024 + 512).contains(&mib)
}

impl Device {
    fn select(tested: bool, free: Option<u64>) -> Self {
        // The same low-memory boundary as the shorter system RAM cache
        // timeout. Seven 128 MiB upload heaps can be prepared on this path.
        let spare = tested && free.is_some_and(|bytes| bytes >= 4 << 30);
        Self { tested, spare }
    }

    fn allows(self, scope: Scope) -> bool {
        match scope {
            Scope::Runtime => true,
            Scope::Adapter => self.tested,
            Scope::Memory => self.spare,
        }
    }
}

/// Called once during device creation, before looking up shaders or
/// starting heap workers. If identification fails we keep portable defaults.
pub(crate) fn device(tested: bool, free: Option<u64>) {
    let d = *DEVICE.get_or_init(|| Device::select(tested, free));
    if *COMPATIBILITY {
        tracing::info!(
            "performance: compatibility mode, automatic settings and their overrides disabled"
        );
    } else {
        tracing::info!(
            adapter = d.tested,
            spare_heaps = d.spare,
            "performance: automatic CPU settings, adapter and memory defaults subject to manual overrides"
        );
    }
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

    #[test]
    fn adapter_and_memory_are_independent_from_runtime_options() {
        let amd = Some((0x1002, 0x744c));
        let version = "32.0.32029.2010";
        let xtx = 24516 << 20;
        assert!(tested(amd, version, true, xtx));
        assert!(!tested(amd, version, false, xtx));
        assert!(!tested(amd, "unknown", true, xtx));
        assert!(!tested(amd, "32.0.32029.2011", true, xtx));
        assert!(!tested(None, version, true, xtx));
        for card in [(0x1002, 0x7550), (0x1002, 0x73bf), (0x10de, 0x744c)] {
            assert!(!tested(Some(card), version, true, xtx));
        }
        for matched in [true, false] {
            for free in [None, Some((4 << 30) - 1), Some(4 << 30), Some(32 << 30)] {
                let d = Device::select(matched, free);
                let enabled = |name| resolve(name, None, false, d).is_some();
                assert!(enabled("LARP_FEED_FAST"));
                assert_eq!(enabled("LARP_MESH_EXPORT_ONCE"), matched);
                assert_eq!(enabled("LARP_COPY_SLAB"), matched && free >= Some(4 << 30));
            }
        }
    }

    #[test]
    fn cards_sharing_the_device_id_still_need_the_tested_memory_size() {
        let matches = |mb: usize| tested(Some((0x1002, 0x744c)), "32.0.32029.2010", true, mb << 20);
        for mb in [0, 16384, 20464, 23552, 24063, 25089, 32768] {
            assert!(!matches(mb));
        }
        for mb in [24064, 24516, 24576, 25088] {
            assert!(matches(mb));
        }
    }

    #[test]
    fn compatibility_restores_every_original_reader_even_with_saved_overrides() {
        let d = Device::select(true, Some(8 << 30));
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
        let d = Device::select(true, Some(8 << 30));
        let name = "LARP_SPLIT_READINESS";
        assert_eq!(resolve(name, None, false, d), None);
        assert_eq!(resolve(name, Some("1".into()), false, d), Some("1".into()));
        assert_eq!(resolve(name, Some("1".into()), true, d), None);
    }

    #[test]
    fn no_display_diagnostics_or_draw_skipping_defaults() {
        for name in [
            "LARP_RESOLUTION",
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

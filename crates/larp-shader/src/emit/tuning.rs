//! Effective shader choices are shared by translation and its cache key.
//! The GPU host supplies them before the first lookup. Tools that translate
//! without a device keep the original explicit switches.

use std::sync::{LazyLock, OnceLock};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Options {
    pub(super) table_offsets: bool,
    pub(super) raw_max: bool,
    pub(super) mesh_export_once: bool,
    pub(super) matrix_round: u8,
    pub(super) half_pairs: bool,
}

impl Options {
    fn read(read: impl Fn(&str) -> Option<String>) -> Self {
        let on = |name| read(name).as_deref() == Some("1");
        Self {
            table_offsets: on("LARP_TABLE_OFFSETS"),
            raw_max: on("LARP_RAW_MAX"),
            mesh_export_once: on("LARP_MESH_EXPORT_ONCE"),
            matrix_round: match read("LARP_MATRIX_ROUND").as_deref() {
                Some("1") => 1,
                Some("wide") => 2,
                _ => 0,
            },
            half_pairs: on("LARP_HALF_PAIRS"),
        }
    }

    // The two matrix rules are already in the affected programs' own keys
    // through rules_for. They must not evict the rest of the shader cache.
    fn global_key(self) -> [u8; 3] {
        [
            self.table_offsets as u8,
            self.raw_max as u8,
            self.mesh_export_once as u8,
        ]
    }
}

static HOST: OnceLock<Options> = OnceLock::new();

pub(super) fn options() -> &'static Options {
    static STANDALONE: LazyLock<Options> = LazyLock::new(|| {
        if std::env::var_os("LARP_COMPATIBILITY").is_some_and(|v| v == "1") {
            Options::default()
        } else {
            Options::read(|name| std::env::var(name).ok())
        }
    });
    HOST.get().unwrap_or_else(|| &STANDALONE)
}

/// The device has been identified. Return whether the host should check
/// native 16-bit arithmetic support before enabling the matrix rule.
pub fn configure_tuning(read: impl Fn(&str) -> Option<String>) -> bool {
    HOST.get_or_init(|| Options::read(read)).half_pairs
}

/// Global part of the key, including options selected without environment variables.
pub fn tuning_key() -> [u8; 3] {
    options().global_key()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_global_choice_separates_translations_and_local_rules_do_not() {
        let mut keys = std::collections::HashSet::new();
        let globals = [
            "LARP_TABLE_OFFSETS",
            "LARP_RAW_MAX",
            "LARP_MESH_EXPORT_ONCE",
        ];
        for mask in 0..8 {
            let enabled = |name: &str| {
                globals
                    .iter()
                    .enumerate()
                    .any(|(i, &n)| n == name && mask & (1 << i) != 0)
            };
            let plain = Options::read(|name| enabled(name).then(|| "1".into()));
            assert!(keys.insert(plain.global_key()));
            let matrix = Options::read(|name| match name {
                "LARP_HALF_PAIRS" => Some("1".into()),
                "LARP_MATRIX_ROUND" => Some("wide".into()),
                _ => enabled(name).then(|| "1".into()),
            });
            assert_ne!(matrix, plain);
            assert_eq!(matrix.global_key(), plain.global_key());
        }
    }

    #[test]
    fn explicit_switches_keep_their_original_spellings() {
        for word in ["", "0", "yes", "true", "all", " 1"] {
            assert_eq!(Options::read(|_| Some(word.into())), Options::default());
        }
        let all = Options::read(|_| Some("1".into()));
        assert_eq!(all.global_key(), [1, 1, 1]);
        assert_eq!(all.matrix_round, 1);
        assert!(all.half_pairs);
    }
}

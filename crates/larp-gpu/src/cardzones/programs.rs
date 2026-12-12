//! Opt-in, complete program costs from the marks already collected by
//! card times. Unlike the top list, a missing program can be distinguished
//! from work below its cutoff. One row for a whole graphics pipeline.
//! A draw gives no independent timings for its individual stages.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{DRAWS, Group, Sum};

static SERIAL: AtomicU64 = AtomicU64::new(0);
const CHUNK: usize = 8192;

// The optional names file can contain punctuation and very long names.
// Include only the existing stage and 64-bit program hash. Keep every
// interval in the totals even for unknown or unnamed programs.
fn stage(s: &str) -> Option<(&str, &str)> {
    let bare = s.strip_suffix(']').and_then(|s| s.rsplit_once('[')).map_or(s, |(_, x)| x);
    let (stage, hash) = bare.split_once(' ')?;
    if stage.is_empty() || stage.len() > 16 || !stage.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    (hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some((stage, hash))
}

fn entry(out: &mut String, name: &str, s: Sum) -> bool {
    let (prefix, names) = match Group::of(name) {
        Group::Draws => ('D', name.strip_prefix(DRAWS).unwrap_or("")),
        Group::Dispatches => ('C', name),
        _ => return false,
    };
    out.push(prefix);
    let start = out.len();
    for (i, piece) in names.split(" + ").enumerate() {
        let Some((which, hash)) = stage(piece).filter(|_| i < 8) else {
            out.truncate(start);
            out.push('?');
            break;
        };
        if i != 0 {
            out.push('+');
        }
        out.push_str(which);
        out.push('-');
        out.push_str(hash);
    }
    let _ = write!(out, ",{},{},{};", s.ticks, s.stretches, s.longest);
    true
}

pub(super) fn report(queue: usize, frames: u64, hz: u64, sums: &HashMap<String, Sum>) {
    static ON: OnceLock<bool> = OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("LARP_CARD_PROGRAMS").as_deref() == Ok("1")) {
        return;
    }
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let mut body = String::with_capacity(CHUNK + 384);
    let mut part = 0;
    let mut entries = 0;
    for (name, s) in sums {
        if entry(&mut body, name, *s) {
            entries += 1;
            if body.len() >= CHUNK {
                tracing::info!(serial, part, "GPU program rows {body}");
                part += 1;
                body.clear();
            }
        }
    }
    if !body.is_empty() {
        tracing::info!(serial, part, "GPU program rows {body}");
        part += 1;
    }
    tracing::info!(serial, parts = part, entries, queue, frames, hz, "GPU program totals (LARP_CARD_PROGRAMS)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draw_has_one_count_and_retains_each_stage() {
        let s = Sum { ticks: 645, stretches: 21, longest: 50 };
        let mut out = String::new();
        assert!(entry(&mut out, "draws: mesh 1111222233334444 + façade [pixel 9999aaaaeeeeffff]", s));
        assert!(entry(&mut out, "lighting [compute 00000000000000bf]", s));
        assert!(!entry(&mut out, "layer: texture uploads", s));
        assert_eq!(out, "Dmesh-1111222233334444+pixel-9999aaaaeeeeffff,645,21,50;Ccompute-00000000000000bf,645,21,50;");
    }

    #[test]
    fn preserve_unknown_cost_and_keep_invalid_names_out() {
        let mut out = String::new();
        for name in ["draws", "draws: mesh 1234123412341234 + a;b", "compute bad", "dispatches"] {
            assert!(entry(&mut out, name, Sum::default()));
        }
        assert_eq!(out, "D?,0,0,0;D?,0,0,0;C?,0,0,0;C?,0,0,0;");
    }
}

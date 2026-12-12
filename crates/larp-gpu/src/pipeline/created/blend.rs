//! A new blend state for an existing material can still cost a full
//! driver compile at the first draw. Look for switches between two
//! states that the title has already made on another material. Warm a
//! few more such pairs for their disk blobs only. Neither these guesses
//! nor their failures are title creations.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use larp_shader::{Container, FourCC};

use super::{Listed, ListedShaders};

const LIMIT: usize = 128;
const WIDE_LIMIT: usize = 384;
const MAX_BLENDS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Interface<'a> {
    output: &'a [u8],
    // Only pixel shaders need to match on input and program name. A
    // mesh shader always travels with its own, unchanged pixel shader.
    pixel: Option<(&'a [u8], &'a str)>,
}

fn interface<'a>(bytes: &'a [u8], pixel: bool) -> Option<Interface<'a>> {
    let c = Container::parse(bytes).ok()?;
    let output = c.part(FourCC::OSG1)?.data;
    let pixel = if pixel {
        let input = c.part(FourCC::ISG1)?.data;
        let name = super::super::make::entry_name(bytes)?;
        if input.is_empty() || name == "_Wrapped" {
            return None;
        }
        Some((input, name))
    } else {
        None
    };
    (!output.is_empty()).then_some(Interface { output, pixel })
}

// Accept only the single-sample, single-target mesh stream found in
// the list. Old records included four trailing alignment bytes after
// blend and sample descriptions. GraphicsState::read ignores them too.
fn state(s: &[(u32, Vec<u8>)]) -> Option<(&[u8], [&[u8]; 7])> {
    let [(8, blend), (9, mask), (10, raster), (21, depth), (17, samples), (14, topology), (15, color), (16, dsv)] = s
    else {
        return None;
    };
    if !matches!((blend.len(), samples.len()), (328, 8) | (332, 12))
        || (mask.len(), raster.len(), depth.len(), topology.len(), color.len(), dsv.len()) != (4, 44, 60, 4, 36, 4)
        || samples[..8] != 1u64.to_le_bytes()
        || color[32..] != 1u32.to_le_bytes()
    {
        return None;
    }
    Some((&blend[..328], [mask, raster, depth, &samples[..8], topology, color, dsv]))
}

type Pair<'a> = (&'a str, &'a str);
type Blends<'a> = BTreeMap<&'a [u8], BTreeMap<Pair<'a>, usize>>;

/// Require repeated transitions when pooling evidence across interpolators.
/// The two stages always stay together. The pixel program's entry name
/// and complete output signature still match. Inputs to the pixel program
/// do not select the blend, but limit the smaller, original search.
fn witnessed(source: &BTreeMap<Pair<'_>, usize>, target: &BTreeMap<Pair<'_>, usize>, wide: bool) -> bool {
    let mut pixels = BTreeSet::new();
    let mut both = 0;
    for pair in source.keys().filter(|p| target.contains_key(*p)) {
        if !wide {
            return true;
        }
        both += 1;
        pixels.insert(pair.1);
        if both >= 6 && pixels.len() >= 3 {
            return true;
        }
    }
    false
}

/// Only try a target already used with three different pixel shaders.
/// Require a witness for the exact transition in this family, a shader
/// pair actually seen with both blends. Cap the cross product as well
/// as the total jobs, even with a list from a different title.
fn propose(blends: &Blends<'_>, out: &mut Vec<(usize, usize)>, wide: bool) {
    let limit = if wide { WIDE_LIMIT } else { LIMIT };
    if !(2..=MAX_BLENDS).contains(&blends.len()) {
        return;
    }
    for (blend, target) in blends {
        let mut pixels = BTreeSet::new();
        if target.keys().filter(|(_, p)| pixels.insert(*p)).take(3).count() < 3 {
            continue;
        }
        let Some((_, &donor)) = target.first_key_value() else { continue };
        // A pair may occur in several source states.
        let mut chosen = BTreeSet::new();
        for (other, source) in blends {
            if other == blend || !witnessed(source, target, wide) {
                continue;
            }
            for (&pair, &index) in source {
                if out.len() >= limit {
                    return;
                }
                if !target.contains_key(&pair) && chosen.insert(pair) {
                    out.push((index, donor));
                }
            }
        }
    }
}

/// Each result names the record supplying both shaders and the record
/// supplying the complete graphics state. No state bytes are edited.
/// Order is deterministic, including which jobs survive the cap.
pub(crate) fn plan(
    list: &[Listed],
    stored: &ListedShaders<'_>,
    replaced: impl Fn(&str, &str) -> bool,
    wide: bool,
) -> Vec<(usize, usize)> {
    let mut signatures = HashMap::new();
    let mut get = |hash, stage| {
        *signatures.entry((hash, stage)).or_insert_with(|| {
            if replaced(hash, stage) {
                return None;
            }
            interface(stored.0.get(hash)?.1, stage == "pixel")
        })
    };
    let mut families = BTreeMap::new();
    let mut outputs = BTreeMap::new();
    for (index, entry) in list.iter().enumerate() {
        let [("mesh", mesh), ("pixel", pixel)] = entry.shaders.as_slice() else { continue };
        let Some((blend, rest)) = entry.state.as_deref().and_then(state) else { continue };
        let (Some(m), Some(p)) = (get(mesh, "mesh"), get(pixel, "pixel")) else { continue };
        let family = families.entry((m, p, rest)).or_insert_with(Blends::new);
        family.entry(blend).or_default().entry((mesh, pixel)).or_insert(index);
        if wide && let Some((_, name)) = p.pixel {
            let neighbors = outputs.entry((p.output, name, rest)).or_insert_with(Blends::new);
            neighbors.entry(blend).or_default().entry((mesh, pixel)).or_insert(index);
        }
    }
    let mut out = Vec::new();
    for family in families.values() {
        propose(family, &mut out, false);
        if out.len() == LIMIT {
            break;
        }
    }
    // Always prefer the original choices. A recipe reached in both
    // passes is queued only once, by its actual pipeline key.
    for neighbors in outputs.values() {
        propose(neighbors, &mut out, true);
        if out.len() >= WIDE_LIMIT {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_padding_is_ignored_but_other_bytes_and_stream_shape_must_match() {
        let mut s: Vec<_> = [(8, 328), (9, 4), (10, 44), (21, 60), (17, 8), (14, 4), (15, 36), (16, 4)]
            .into_iter()
            .map(|(kind, size)| (kind, vec![0u8; size]))
            .collect();
        s[4].1[0] = 1;
        s[6].1[32] = 1;
        let base = s.clone();
        let expected = state(&base).unwrap();
        s[0].1.extend([7; 4]);
        s[4].1.extend([8; 4]);
        assert_eq!(state(&s).unwrap(), expected);
        s[2].1[1] = 2;
        assert_ne!(state(&s).unwrap().1, expected.1);
        s[2].1[1] = 0;
        s[0].1[0] = 9;
        assert_eq!(state(&s).unwrap().1, expected.1);
        assert_ne!(state(&s).unwrap().0, expected.0);
        for (i, offset) in [(4, 0), (4, 4), (6, 32)] {
            let mut x = base.clone();
            x[i].1[offset] = 2;
            assert!(state(&x).is_none());
        }
        for i in 0..base.len() {
            let mut x = base.clone();
            x[i].1.pop();
            assert!(state(&x).is_none());
        }
        s.push((12, vec![]));
        assert!(state(&s).is_none());
    }

    #[test]
    fn only_missing_pairs_for_observed_transitions_and_popular_targets() {
        let mut b = Blends::new();
        b.insert(&[0], BTreeMap::from([(("a", "x"), 0), (("b", "y"), 1), (("c", "z"), 2)]));
        b.insert(&[1], BTreeMap::from([(("b", "y"), 3), (("d", "w"), 4)]));
        b.insert(&[2], BTreeMap::from([(("c", "z"), 5), (("d", "w"), 6)]));
        b.insert(&[3], BTreeMap::from([(("b", "z"), 7), (("e", "p"), 8)]));
        let mut out = vec![];
        propose(&b, &mut out, false);
        assert_eq!(out, vec![(4, 0)]);
        b.insert(&[0], BTreeMap::from([(("a", "y"), 0), (("b", "y"), 1), (("c", "z"), 2)]));
        out.clear();
        propose(&b, &mut out, false);
        assert!(out.is_empty());
    }

    #[test]
    fn wide_requires_repeated_pairs_and_distinct_pixel_programs() {
        let mut target = BTreeMap::from([
            (("m1", "a"), 1),
            (("m2", "a"), 2),
            (("m3", "b"), 3),
            (("m4", "b"), 4),
            (("m5", "a"), 5),
            (("m6", "b"), 6),
        ]);
        let mut source = target.clone();
        source.insert(("unseen", "x"), 7);
        assert!(witnessed(&source, &target, false));
        assert!(!witnessed(&source, &target, true));
        target.remove(&("m5", "a"));
        target.remove(&("m6", "b"));
        target.insert(("m8", "c"), 8);
        source.insert(("m8", "c"), 8);
        assert!(!witnessed(&source, &target, true));
        target.insert(("m6", "b"), 6);
        assert!(witnessed(&source, &target, true));
        let mut blends = Blends::new();
        blends.insert(&[0], target);
        blends.insert(&[1], source);
        let mut out = vec![(0, 0); WIDE_LIMIT - 1];
        propose(&blends, &mut out, true);
        propose(&blends, &mut out, true);
        assert_eq!(out.len(), WIDE_LIMIT);
        assert_eq!(out[WIDE_LIMIT - 1], (5, 1));
    }

    #[test]
    fn cap_is_global_and_pathological_families_are_skipped() {
        let mut b = Blends::new();
        b.insert(&[0], BTreeMap::from([(("a", "x"), 0), (("b", "y"), 1), (("c", "z"), 2)]));
        b.insert(&[1], BTreeMap::from([(("b", "y"), 3), (("d", "w"), 4), (("e", "w"), 5)]));
        let mut out = vec![(0, 0); LIMIT - 1];
        propose(&b, &mut out, false);
        propose(&b, &mut out, false);
        assert_eq!(out.len(), LIMIT);
        let extra: Vec<_> = (2..=MAX_BLENDS as u8).map(|i| [i]).collect();
        for key in &extra {
            b.insert(key, BTreeMap::new());
        }
        out.clear();
        propose(&b, &mut out, false);
        assert!(out.is_empty());
    }

    #[test]
    #[ignore = "read-only replay using LARP_LIST_BENCH_DIR with a private pipeline cache"]
    fn replay_blend_tail() {
        use super::super::{FILE, SHADERS_FILE, parse};
        let Some(dir) = std::env::var_os("LARP_LIST_BENCH_DIR").map(std::path::PathBuf::from) else { return };
        let list = parse(&std::fs::read(dir.join(FILE)).unwrap()).0;
        let bytes = std::fs::read(dir.join(SHADERS_FILE)).unwrap();
        let stored = ListedShaders::new(&bytes);
        for (count, wide) in [1, 2, 154, 0].into_iter().flat_map(|count| [(count, false), (count, true)]) {
            let Some(at) = list.len().checked_sub(count) else { continue };
            let (prefix, tail) = list.split_at(at);
            let now = std::time::Instant::now();
            let jobs = plan(prefix, &stored, |_, _| false, wide);
            let elapsed = now.elapsed();
            let keys: BTreeSet<_> = jobs
                .iter()
                .map(|&(pair, state)| {
                    let shaders = prefix[pair].shaders.clone();
                    let state = prefix[state].state.clone();
                    Listed { shaders, state }.key()
                })
                .collect();
            let hits: Vec<_> = tail
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    let key = item.key();
                    keys.contains(&key).then_some((at + i, key))
                })
                .collect();
            println!(
                "prefix {at}, wide {wide}, jobs {}, keys {}, plan {elapsed:?}, predicted {hits:?}",
                jobs.len(),
                keys.len()
            );
            assert!(jobs.len() <= if wide { WIDE_LIMIT } else { LIMIT });
            assert!(plan(prefix, &stored, |_, _| true, wide).is_empty());
            if wide {
                let exact = plan(prefix, &stored, |_, _| false, false);
                assert!(jobs.starts_with(&exact));
            }
        }
    }
}

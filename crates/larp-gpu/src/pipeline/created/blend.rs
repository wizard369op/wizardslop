//! A new blend state for an existing material can still cost a full
//! driver compile at the first draw. Look for switches between two
//! states that the title has already made on another material. Warm a
//! few more such pairs for their disk blobs only. Neither these guesses
//! nor their failures are title creations. The optional targets pass
//! uses remaining slots to anticipate a change of render targets.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use larp_shader::{Container, FourCC};

use super::{Listed, ListedShaders};

mod targets;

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

/// Keep today's searches unchanged. "family" can use spare slots in
/// the wide queue for a second entry name in the same shader family.
/// "targets" adds guesses for render target changes within that budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Search {
    Exact,
    Wide,
    Family,
    Targets,
}

impl Search {
    pub(crate) fn parse(value: Option<&str>) -> Option<Self> {
        match value {
            Some("1") => Some(Self::Exact),
            Some("wide") => Some(Self::Wide),
            Some("family") => Some(Self::Family),
            Some("targets") => Some(Self::Targets),
            _ => None,
        }
    }
}

type Outputs<'a> = BTreeMap<(&'a [u8], &'a str, [&'a [u8]; 7]), Blends<'a>>;
type Transitions<'a> = BTreeSet<(&'a [u8], &'a [u8])>;

/// Only remove a generated suffix. Different named programs stay apart,
/// including ones whose names differ by a trailing word or a digit.
fn stem(name: &str) -> Option<&str> {
    let (base, id) = name.strip_suffix("_Wrapped")?.rsplit_once('_')?;
    (base.starts_with("PS_") && base.len() > 3 && id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some(base)
}

/// One exact name must supply all six observations. Require the second
/// state to have been recorded later for those pairs. The order is a
/// prediction hint only. It never determines the state used by a draw.
fn later(source: &BTreeMap<Pair<'_>, usize>, target: &BTreeMap<Pair<'_>, usize>) -> bool {
    let mut pixels = BTreeSet::new();
    let mut count = 0;
    for (pair, first) in source {
        if target.get(pair).is_some_and(|second| second > first) {
            count += 1;
            pixels.insert(pair.1);
            if count >= 6 && pixels.len() >= 3 {
                return true;
            }
        }
    }
    false
}

/// Use the other name only to predict which two blends may co-occur.
/// Both states must already exist on the receiving name. The original
/// mesh and pixel pair stays together, and its output signature and
/// every non-blend state byte must match the donor.
fn extend(outputs: &Outputs<'_>, out: &mut Vec<(usize, usize)>) {
    let mut transfers = BTreeMap::new();
    for (&(signature, name, rest), blends) in outputs {
        let Some(base) = stem(name) else { continue };
        if !(2..=MAX_BLENDS).contains(&blends.len()) {
            continue;
        }
        for (&from, source) in blends {
            if source.len() < 6 {
                continue;
            }
            for (&to, target) in blends {
                if from != to && target.len() >= 6 && later(source, target) {
                    transfers.entry((signature, base, rest)).or_insert_with(Transitions::new).insert((from, to));
                }
            }
        }
    }
    for (&(signature, name, rest), blends) in outputs {
        if out.len() >= WIDE_LIMIT {
            return;
        }
        let Some(base) = stem(name) else { continue };
        if let Some(hints) = transfers.get(&(signature, base, rest)) {
            propose_with(blends, out, true, Some(hints));
        }
    }
}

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

fn propose(blends: &Blends<'_>, out: &mut Vec<(usize, usize)>, wide: bool) {
    propose_with(blends, out, wide, None);
}

/// Only try a target already used with three different pixel shaders.
/// Cap the cross product as well as the total jobs. The final pass
/// only tries transitions not covered by the wide search.
fn propose_with(blends: &Blends<'_>, out: &mut Vec<(usize, usize)>, wide: bool, hints: Option<&Transitions<'_>>) {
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
            if other == blend {
                continue;
            }
            if let Some(hints) = hints {
                if !hints.contains(&(*other, *blend)) || witnessed(source, target, true) {
                    continue;
                }
            } else if !witnessed(source, target, wide) {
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
    search: Search,
) -> Vec<(usize, usize)> {
    let wide = search != Search::Exact;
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
    if matches!(search, Search::Family | Search::Targets) {
        // Exact and wide often name the same recipe. Free that space
        // before the last pass, without changing the order or removing
        // any distinct job. The normal key check stays in queue_blends.
        let mut seen = BTreeSet::new();
        out.retain(|&(pair, donor)| {
            let s = list[donor].state.as_deref().and_then(state);
            seen.insert((&list[pair].shaders, s))
        });
        extend(&outputs, &mut out);
    }
    if search == Search::Targets {
        targets::extend(list, stored, replaced, &mut out);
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
    fn family_is_explicit_and_only_drops_a_generated_suffix() {
        assert_eq!(Search::parse(None), None);
        assert_eq!(Search::parse(Some("0")), None);
        assert_eq!(Search::parse(Some("1")), Some(Search::Exact));
        assert_eq!(Search::parse(Some("wide")), Some(Search::Wide));
        assert_eq!(Search::parse(Some("family")), Some(Search::Family));
        assert_eq!(Search::parse(Some("targets")), Some(Search::Targets));
        assert_eq!(Search::parse(Some("targets ")), None);
        assert_eq!(Search::parse(Some("wide ")), None);
        assert_eq!(stem("PS_Glass_2_0123abcd_Wrapped"), Some("PS_Glass_2"));
        for bad in [
            "_Wrapped",
            "PS__01234567_Wrapped",
            "MS_Glass_abcdef01_Wrapped",
            "PS_Glass_0123456_Wrapped",
            "PS_Glass_0aBcdefG_Wrapped",
            "PS_Glass_01234567",
        ] {
            assert_eq!(stem(bad), None);
        }
    }

    fn observed() -> Blends<'static> {
        let original = BTreeMap::from([
            (("m1", "p1"), 0),
            (("m2", "p1"), 1),
            (("m3", "p2"), 2),
            (("m4", "p2"), 3),
            (("m5", "p3"), 4),
            (("m6", "p3"), 5),
        ]);
        let later = original.iter().map(|(&p, &i)| (p, i + 6)).collect();
        let mut blends = Blends::new();
        blends.insert(&[0], original);
        blends.insert(&[1], later);
        blends
    }

    fn second_name() -> Blends<'static> {
        let mut blends = Blends::new();
        blends.insert(&[0], BTreeMap::from([(("a", "q0"), 12), (("b", "q1"), 13)]));
        blends.insert(&[1], BTreeMap::from([(("a", "q2"), 14), (("b", "q3"), 15), (("c", "q4"), 16)]));
        blends
    }

    #[test]
    fn one_name_must_supply_the_evidence_in_order() {
        let history = observed();
        let before = &history[&[0][..]];
        let after = &history[&[1][..]];
        assert!(later(before, after));
        assert!(!later(after, before));
        assert!(!later(before, before));
        let mut partial = after.clone();
        partial.insert(("m6", "p3"), 2);
        assert!(!later(before, &partial));

        let mut outputs = Outputs::new();
        let rest: [&[u8]; 7] = [&[1]; 7];
        outputs.insert((&[2], "PS_Lamps_11111111_Wrapped", rest), observed());
        outputs.insert((&[2], "PS_Lamps_22222222_Wrapped", rest), second_name());
        let mut out = Vec::new();
        extend(&outputs, &mut out);
        // Use the donor from the second name, never the first.
        assert_eq!(out, [(12, 14), (13, 14)]);
        out = vec![(0, 0); WIDE_LIMIT - 1];
        extend(&outputs, &mut out);
        assert_eq!(out.len(), WIDE_LIMIT);
        assert_eq!(out.last(), Some(&(12, 14)));
    }

    #[test]
    fn changing_the_signature_name_or_other_state_breaks_the_link() {
        let rest: [&[u8]; 7] = [&[1]; 7];
        let mut different = rest;
        different[4] = &[5];
        for (sig, name, state) in [
            ([9], "PS_Lamps_22222222_Wrapped", rest),
            ([2], "PS_Glass_22222222_Wrapped", rest),
            ([2], "PS_Lamps_22222222_Wrapped", different),
        ] {
            let mut outputs = Outputs::new();
            outputs.insert((&[2], "PS_Lamps_11111111_Wrapped", rest), observed());
            outputs.insert((&sig, name, state), second_name());
            let mut out = Vec::new();
            extend(&outputs, &mut out);
            assert!(out.is_empty());
        }
    }

    #[test]
    fn no_rare_targets_no_invented_states_and_no_existing_pairs() {
        let mut b = second_name();
        let hints = Transitions::from([(&[0][..], &[1][..])]);
        b.get_mut(&[1][..]).unwrap().remove(&("c", "q4"));
        let mut out = Vec::new();
        propose_with(&b, &mut out, true, Some(&hints));
        assert!(out.is_empty());
        let mut b = second_name();
        b.get_mut(&[1][..]).unwrap().insert(("b", "q1"), 17);
        propose_with(&b, &mut out, true, Some(&hints));
        assert_eq!(out, [(12, 14)]);
        b.remove(&[0][..]);
        out.clear();
        propose_with(&b, &mut out, true, Some(&hints));
        assert!(out.is_empty());
    }

    #[test]
    #[ignore = "read-only replay using LARP_LIST_BENCH_DIR with a private pipeline cache"]
    fn replay_blend_tail() {
        use super::super::{FILE, SHADERS_FILE, parse};
        let Some(dir) = std::env::var_os("LARP_LIST_BENCH_DIR").map(std::path::PathBuf::from) else { return };
        let list = parse(&std::fs::read(dir.join(FILE)).unwrap()).0;
        let bytes = std::fs::read(dir.join(SHADERS_FILE)).unwrap();
        let mut stored = ListedShaders::new(&bytes);
        let replacements = std::env::var_os("LARP_SHADER_REPLACE").is_some();
        if replacements {
            crate::shader_replace::open().unwrap();
        }
        let replaced = |hash: &str, stage: &str| replacements && crate::shader_replace::available(hash, stage);
        let keys: Vec<_> = list.iter().map(Listed::key).collect();
        for count in [1, 2, 3, 7, 32, 100, 154, 354, 0] {
            let Some(at) = list.len().checked_sub(count) else { continue };
            let prefix = &list[..at];
            let known: BTreeSet<_> = keys[..at].iter().collect();
            let mut previous = BTreeSet::new();
            for search in [Search::Exact, Search::Wide, Search::Family, Search::Targets] {
                let now = std::time::Instant::now();
                let jobs = plan(prefix, &stored, replaced, search);
                let elapsed = now.elapsed();
                let planned: BTreeSet<_> = jobs
                    .iter()
                    .filter_map(|&(pair, state)| {
                        let shaders: Vec<_> = prefix[pair]
                            .shaders
                            .iter()
                            .map(|(stage, hash)| stored.resolve(stage, hash))
                            .collect::<Option<_>>()?;
                        if crate::pipeline::skipped_shader(&shaders).is_some() {
                            return None;
                        }
                        let job = crate::pipeline::make::Pending::new(shaders, Some(prefix[state].graphics()?));
                        Some(job.key().to_owned())
                    })
                    .filter(|k| !known.contains(k))
                    .collect();
                let hits: Vec<_> = keys[at..]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, key)| planned.contains(key).then_some((at + i, key)))
                    .collect();
                println!(
                    "prefix {at}, search {search:?}, jobs {}, keys {}, plan {elapsed:?}, predicted {hits:?}",
                    jobs.len(),
                    planned.len()
                );
                let cap = match search {
                    Search::Exact => LIMIT,
                    Search::Wide | Search::Family | Search::Targets => WIDE_LIMIT,
                };
                assert!(jobs.len() <= cap);
                assert!(plan(prefix, &stored, |_, _| true, search).is_empty());
                assert!(planned.is_superset(&previous));
                previous = planned;
            }
        }
    }
}

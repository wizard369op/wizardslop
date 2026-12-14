//! Extra disk guesses for a material rendered first to several targets
//! and later to one. Both the shader pair and the complete target state
//! must have been recorded. Only the choice of which jobs to warm uses
//! these comparisons. The actual descriptors and their keys stay intact.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::{Listed, ListedShaders, Pair, interface, stem};
use crate::pipeline::make::entry_name;

const EXTRA: usize = 16;
const MAX_LAYOUTS: usize = 16;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
struct Fixed<'a> {
    blend: [u8; 328],
    rest: [&'a [u8]; 5],
    first: u32,
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
struct Targets<'a> {
    colors: &'a [u8],
    depth: &'a [u8],
}

impl Targets<'_> {
    fn single(&self) -> bool {
        self.colors.len() == 4
    }
}

/// Only the known, single-sample mesh stream. An old record has a
/// trailing dword after both the blend and sample description.
fn layout(s: &[(u32, Vec<u8>)]) -> Option<(Fixed<'_>, Targets<'_>)> {
    let [(8, blend), (9, mask), (10, raster), (21, depth), (17, samples), (14, topology), (15, color), (16, dsv)] = s
    else {
        return None;
    };
    if !matches!((blend.len(), samples.len()), (328, 8) | (332, 12))
        || (mask.len(), raster.len(), depth.len(), topology.len(), color.len(), dsv.len()) != (4, 44, 60, 4, 36, 4)
        || samples[..8] != 1u64.to_le_bytes()
        || dsv.as_slice() == [0; 4]
    {
        return None;
    }
    let n = u32::from_le_bytes(color[32..].try_into().ok()?) as usize;
    if !(1..=8).contains(&n) {
        return None;
    }
    let colors = &color[..4 * n];
    if colors.chunks_exact(4).any(|fmt| fmt == [0; 4]) || color[4 * n..32].iter().any(|&v| v != 0) {
        return None;
    }
    let first = u32::from_le_bytes(colors[..4].try_into().ok()?);
    let mut copy: [u8; 328] = blend[..328].try_into().ok()?;
    // D3D12_BLEND_DESC has two BOOLs then eight 40-byte
    // D3D12_RENDER_TARGET_BLEND_DESCs. RenderTargetWriteMask is
    // one byte at 36. The next three bytes are padding and can vary
    // between two recordings of exactly the same fields.
    for target in copy[8..].chunks_exact_mut(40) {
        target[37..].fill(0);
    }
    // D3D12_DEPTH_STENCIL_DESC1 pads the two stencil masks to
    // the next dword before the front face. Keep both masks. The
    // stream has a final dword after the 56-byte state.
    let fixed = Fixed { blend: copy, rest: [mask, raster, &depth[..18], &depth[20..56], topology], first };
    Some((fixed, Targets { colors, depth: dsv }))
}

fn mesh_name(name: &str) -> Option<&str> {
    let (base, id) = name.strip_suffix("_Wrapped")?.rsplit_once('_')?;
    let (prefix, program) = base.split_once('_')?;
    (prefix.starts_with("MS") && !program.is_empty() && id.len() == 8 && id.bytes().all(|c| c.is_ascii_hexdigit()))
        .then_some(base)
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
struct Program<'a> {
    name: &'a str,
    output: &'a [u8],
    input: &'a [u8],
}

fn program(bytes: &[u8], pixel: bool) -> Option<Program<'_>> {
    let info = interface(bytes, pixel)?;
    let (input, name) = match info.pixel {
        Some((input, name)) => (input, stem(name)?),
        None => ([].as_slice(), mesh_name(entry_name(bytes)?)?),
    };
    Some(Program { name, output: info.output, input })
}

type Entries<'a> = BTreeMap<Pair<'a>, usize>;
type Layouts<'a> = BTreeMap<Targets<'a>, Entries<'a>>;

/// Two independent examples of this transition, with different mesh
/// programs and different pixel programs. The first occurrence of
/// each pair on the smaller target must have come later.
fn witnessed(source: &Entries<'_>, target: &Entries<'_>) -> bool {
    let mut mesh = None;
    let mut pixel = None;
    let mut varied_mesh = false;
    let mut varied_pixel = false;
    for (&(m, p), &i) in source {
        if target.get(&(m, p)).is_some_and(|&j| j > i) {
            varied_mesh |= *mesh.get_or_insert(m) != m;
            varied_pixel |= *pixel.get_or_insert(p) != p;
            if varied_mesh && varied_pixel {
                return true;
            }
        }
    }
    false
}

/// Only use spare slots after every original request. A larger pair
/// gets priority because it can be slow to compile. Its container size
/// is a hint. No translation or driver call is needed to compare sizes.
#[derive(Default)]
struct Ranked(BTreeSet<(std::cmp::Reverse<usize>, usize, usize)>);

impl Ranked {
    fn add(&mut self, bytes: usize, source: usize, target: usize) {
        self.0.insert((std::cmp::Reverse(bytes), source, target));
        if self.0.len() > EXTRA {
            self.0.pop_last();
        }
    }

    fn append(self, out: &mut Vec<(usize, usize)>) {
        let spare = super::WIDE_LIMIT.saturating_sub(out.len());
        out.extend(self.0.into_iter().take(spare).map(|(_, i, j)| (i, j)));
    }
}

fn choices(layouts: &Layouts<'_>, consider: &mut impl FnMut(usize, usize)) {
    if !(2..=MAX_LAYOUTS).contains(&layouts.len()) {
        return;
    }
    for (_, target) in layouts.iter().filter(|(layout, _)| layout.single()) {
        let mut chosen = BTreeSet::new();
        let Some(&donor) = target.values().min() else { continue };
        for (_, source) in layouts.iter().filter(|(layout, _)| !layout.single()) {
            if !witnessed(source, target) {
                continue;
            }
            for (&pair, &index) in source {
                if !target.contains_key(&pair) && chosen.insert(pair) {
                    consider(index, donor);
                }
            }
        }
    }
}

pub(super) fn extend(
    list: &[Listed],
    stored: &ListedShaders<'_>,
    replaced: impl Fn(&str, &str) -> bool,
    out: &mut Vec<(usize, usize)>,
) {
    if out.len() >= super::WIDE_LIMIT {
        return;
    }
    let mut programs = HashMap::new();
    let mut get = |hash, stage| {
        *programs.entry((hash, stage)).or_insert_with(|| {
            if replaced(hash, stage) {
                return None;
            }
            program(stored.0.get(hash)?.1, stage == "pixel")
        })
    };
    let mut groups = BTreeMap::new();
    for (i, item) in list.iter().enumerate() {
        let [("mesh", mesh), ("pixel", pixel)] = item.shaders.as_slice() else { continue };
        let Some((fixed, targets)) = item.state.as_deref().and_then(layout) else { continue };
        let (Some(m), Some(p)) = (get(mesh.as_str(), "mesh"), get(pixel.as_str(), "pixel")) else { continue };
        let group = groups.entry((m, p, fixed)).or_insert_with(Layouts::new);
        group.entry(targets).or_default().entry((mesh, pixel)).or_insert(i);
    }
    let mut ranked = Ranked::default();
    for layouts in groups.values() {
        choices(layouts, &mut |source, donor| {
            let bytes = list[source].shaders.iter().map(|(_, hash)| stored.0[hash].1.len()).sum();
            ranked.add(bytes, source, donor);
        });
    }
    ranked.append(out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(n: u8) -> Vec<(u32, Vec<u8>)> {
        let mut parts: Vec<_> = [(8, 328), (9, 4), (10, 44), (21, 60), (17, 8), (14, 4), (15, 36), (16, 4)]
            .into_iter()
            .map(|(kind, size)| (kind, vec![0; size]))
            .collect();
        parts[4].1[0] = 1;
        parts[6].1[32] = n;
        for k in 0..usize::from(n).min(8) {
            parts[6].1[4 * k] = 29
        }
        parts[7].1[0] = 55;
        parts
    }

    #[test]
    fn compare_the_fields_the_existing_key_actually_reads() {
        use windows::Win32::Graphics::Direct3D12::{D3D12_BLEND_DESC, D3D12_RENDER_TARGET_BLEND_DESC};
        assert_eq!(std::mem::size_of::<D3D12_BLEND_DESC>(), 328);
        assert_eq!(std::mem::size_of::<D3D12_RENDER_TARGET_BLEND_DESC>(), 40);
        assert_eq!(std::mem::offset_of!(D3D12_BLEND_DESC, RenderTarget), 8);
        assert_eq!(std::mem::offset_of!(D3D12_RENDER_TARGET_BLEND_DESC, RenderTargetWriteMask), 36);
        use windows::Win32::Graphics::Direct3D12::D3D12_DEPTH_STENCIL_DESC1;
        assert_eq!(std::mem::size_of::<D3D12_DEPTH_STENCIL_DESC1>(), 56);
        assert_eq!(std::mem::offset_of!(D3D12_DEPTH_STENCIL_DESC1, StencilWriteMask), 17);
        assert_eq!(std::mem::offset_of!(D3D12_DEPTH_STENCIL_DESC1, FrontFace), 20);
        let key = |s: &[(u32, Vec<u8>)]| Listed { shaders: vec![], state: Some(s.to_owned()) }.key();
        let base = state(1);
        let expected = layout(&base).unwrap();
        let mut depth = base.clone();
        depth[3].1[18..20].fill(0x4e);
        depth[3].1[56..60].fill(0xad);
        assert!(layout(&depth).unwrap() == expected);
        assert_eq!(key(&base), key(&depth));
        for i in [16, 17, 20, 52] {
            depth[3].1[i] = 3;
            assert!(layout(&depth).unwrap() != expected);
            assert_ne!(key(&base), key(&depth));
            depth[3].1[i] = 0;
        }
        for i in 0..8 {
            let mut sample = base.clone();
            sample[0].1[45 + i * 40..48 + i * 40].fill(0x47);
            sample[0].1.extend([9; 4]);
            sample[4].1.extend([8; 4]);
            let before = sample.clone();
            assert!(layout(&sample).unwrap() == expected);
            assert_eq!(before, sample);
            assert_eq!(key(&base), key(&sample));
            sample[0].1[44 + i * 40] = 15;
            assert!(layout(&sample).unwrap() != expected);
            assert_ne!(key(&base), key(&sample));
        }
    }

    #[test]
    fn only_the_recorded_layout_can_vary() {
        let src = state(6);
        let (fixed, multi) = layout(&src).unwrap();
        let mut tgt = state(1);
        tgt[7].1[0] = 20;
        let (target, one) = layout(&tgt).unwrap();
        assert!(fixed == target && one.single() && !multi.single());
        for (p, b) in [(0, 0), (1, 1), (2, 0), (3, 2), (5, 0), (6, 0)] {
            let mut altered = tgt.clone();
            altered[p].1[b] ^= 1;
            assert!(layout(&altered).unwrap().0 != target);
        }
        let mut altered = tgt.clone();
        altered[7].1[0] = 55;
        assert!(layout(&altered).unwrap().1 != one);
        for n in [0, 9, u8::MAX] {
            assert!(layout(&state(n)).is_none())
        }
        for p in 0..tgt.len() {
            let mut bad = tgt.clone();
            bad[p].1.pop();
            assert!(layout(&bad).is_none());
        }
        for (p, b, v) in [(4, 0, 4), (4, 4, 1), (6, 0, 0), (6, 4, 28), (7, 0, 0)] {
            let mut bad = tgt.clone();
            bad[p].1[b] = v;
            assert!(layout(&bad).is_none());
        }
        let mut bad = src.clone();
        bad.swap(0, 1);
        assert!(layout(&bad).is_none());
        bad = src.clone();
        bad[6].1[4] = 0;
        assert!(layout(&bad).is_none());
    }

    #[test]
    fn only_accept_mesh_programs_with_the_generated_suffix() {
        assert_eq!(mesh_name("MS_VS_Foo_2_12ABCdef_Wrapped"), Some("MS_VS_Foo_2"));
        for name in [
            "PS_Foo_12345678_Wrapped",
            "MS__12345678_Wrapped",
            "_Wrapped",
            "MS_VS_Foo_g1234567_Wrapped",
            "MS_VS_Foo_12345678",
            "MS_VS_Foo_1_Wrapped",
        ] {
            assert!(mesh_name(name).is_none());
        }
    }

    #[test]
    fn repeated_transitions_need_two_independent_pairs_in_order() {
        let a = Entries::from([(("a", "A"), 1), (("b", "B"), 2), (("a", "C"), 3), (("d", "A"), 4)]);
        let b = Entries::from([(("a", "A"), 5), (("b", "B"), 6)]);
        assert!(witnessed(&a, &b));
        assert!(!witnessed(&b, &a));
        assert!(!witnessed(&a, &a));
        assert!(!witnessed(&a, &Entries::from([(("a", "A"), 5), (("b", "B"), 0)])));
        assert!(!witnessed(&a, &Entries::from([(("a", "A"), 5), (("a", "C"), 6)])));
        assert!(!witnessed(&a, &Entries::from([(("a", "A"), 5), (("d", "A"), 6)])));
    }

    #[test]
    fn guesses_always_keep_the_existing_pairs_and_the_whole_donor() {
        let a = state(4);
        let b = state(1);
        let c = state(6);
        let src = Entries::from([(("a", "A"), 1), (("b", "B"), 2), (("c", "C"), 3), (("d", "D"), 4)]);
        let dst = Entries::from([(("a", "A"), 6), (("b", "B"), 5)]);
        let mut sets = Layouts::from([(layout(&a).unwrap().1, src.clone()), (layout(&c).unwrap().1, src)]);
        let mut out = Vec::new();
        choices(&sets, &mut |i, j| out.push((i, j)));
        assert!(out.is_empty());
        sets.insert(layout(&b).unwrap().1, dst);
        choices(&sets, &mut |i, j| out.push((i, j)));
        assert_eq!(out, [(3, 5), (4, 5)]);
        let extra_states: Vec<_> = (0..MAX_LAYOUTS)
            .map(|i| {
                let mut s = state(1);
                s[7].1[0] = i as u8 + 1;
                s
            })
            .collect();
        let mut oversized = sets.clone();
        for s in &extra_states {
            oversized.insert(layout(s).unwrap().1, Entries::new());
        }
        choices(&oversized, &mut |_, _| panic!("oversized group"));
    }

    #[test]
    fn largest_pairs_use_spare_slots_and_never_displace_a_prior_job() {
        let ranked = || {
            let mut r = Ranked::default();
            for i in 0..100 {
                r.add(i, 100 + i, i);
            }
            r.add(99, 1, 1);
            r.add(99, 1, 1);
            assert_eq!(r.0.len(), EXTRA);
            r
        };
        let mut out = vec![(2, 3); super::super::WIDE_LIMIT - 2];
        ranked().append(&mut out);
        assert_eq!(out.len(), super::super::WIDE_LIMIT);
        assert!(out[..out.len() - 2].iter().all(|p| *p == (2, 3)));
        assert_eq!(out[out.len() - 2..], [(1, 1), (199, 99)]);
        ranked().append(&mut out);
        assert_eq!(out.len(), super::super::WIDE_LIMIT);
        out.clear();
        ranked().append(&mut out);
        assert_eq!(out.len(), EXTRA);
        assert_eq!(out.last(), Some(&(185, 85)));
    }
}

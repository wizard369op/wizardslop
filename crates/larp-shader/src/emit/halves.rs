//! Typed buffer accesses that move 16-bit halves.
//!
//! On the console a typed buffer access converts by its view's format, and
//! `_d16` only packs two 16-bit results a register: through a 16-bit
//! integer view (the title keeps the face network's tensors in
//! `R16G16B16A16_UINT` and `R16_UINT` buffers) each channel's 16 bits move
//! as they are, and the code reads them as halves. A format load of whole
//! dwords whose result the code reads only as one half float likewise
//! reads a 16-bit integer view (the head program's reads of the network's
//! output): through a float view it would get a converted float, which the
//! code does not take apart. Such accesses are lowered as unsigned integer
//! accesses through an unsigned handle, and the place their descriptor is
//! loaded from is named for the host ([`super::super::HostShader::half_views`]),
//! which shows a 16-bit float or signed view there as its unsigned twin.

use std::collections::{BTreeSet, HashSet};

use super::{Fields, Inst, Lower, Operand, Reg, Role, RootType, Source};
use crate::ir::Value;

impl<'a> Lower<'a> {
    /// The table descriptor `src` is, as (root parameter, dword in the
    /// table), when the code loads it from a fixed place in a table: the
    /// load's own place (the traced offset plus the first dword read), not
    /// the start of the range its used-resource entry describes. `None` for
    /// a descriptor picked at run time, built in the code, or chosen by
    /// control flow.
    pub(super) fn table_place(&self, src: &Source) -> Option<(u8, u32)> {
        let Source::Loaded { load, first } = src else {
            return None;
        };
        let a = self.scalar.get(load)?;
        let rp = self.x.native.layout.get(a.param)?;
        (rp.root == RootType::Table && a.dynamic.is_none())
            .then(|| (rp.slot, a.offset / 4 + u32::from(*first)))
    }
}

impl super::Readers {
    /// Whether every use of `value`, a typed buffer load's result, reads
    /// one 16-bit half of it as a half float: a `v_cvt_f32_f16` source, or
    /// a `v_fma_mix*` source whose `op_sel_hi` bit is set. A use is a read
    /// as an operand ([`crate::ir::operand_reads`]: a later write of the
    /// register under EXEC reads the old value only to keep it in the lanes
    /// it leaves alone); a phi carries the value on, and its own uses
    /// count. False without a use.
    fn read_only_as_halves(&self, p: &crate::ir::Program, value: Value) -> bool {
        let mut used = false;
        let mut seen = HashSet::from([value]);
        let mut todo = vec![value];
        while let Some(value) = todo.pop() {
            // The index includes implicit reads of a destination's previous
            // value under EXEC. Only explicit operands count below, as before.
            for &phi in self.phis.get(&value).into_iter().flatten() {
                if seen.insert(phi) {
                    todo.push(phi);
                }
            }
            for &(b, at) in self.insts.get(&value).into_iter().flatten() {
                let i = &p.blocks[b].insts[at];
                let operands = crate::ir::operand_reads(p, i);
                let regs: Vec<Reg> = i
                    .reads
                    .iter()
                    .filter(|r| r.1 == value && operands.contains(&r.0))
                    .map(|r| r.0)
                    .collect();
                if regs.is_empty() {
                    continue;
                }
                used = true;
                let Fields::Valu(v) = &i.fields else {
                    return false;
                };
                match i.name() {
                    "v_cvt_f32_f16" => {}
                    "v_fma_mix_f32" | "v_fma_mixlo_f16" | "v_fma_mixhi_f16" => {
                        let whole = v.src.iter().enumerate().any(|(k, op)| {
                            matches!(*op, Operand::Vector { reg, .. } if regs.contains(&Reg::V(reg)))
                                && v.opsel_hi >> k & 1 == 0
                        });
                        if whole {
                            return false;
                        }
                    }
                    _ => return false,
                }
            }
        }
        used
    }
}

impl Lower<'_> {
    /// Whether `inst` is a format load of whole dwords (not d16) whose
    /// every channel is read only as halves ([`super::Readers::read_only_as_halves`]).
    /// Not a `tbuffer` load: its format is the instruction's, not the
    /// view's, and it is lowered as a raw read with that format's
    /// conversion.
    pub(super) fn format_load_read_as_halves(&self, inst: &Inst) -> bool {
        let Fields::Buffer {
            data: Some(Operand::Vector { reg, .. }),
            ..
        } = inst.fields
        else {
            return false;
        };
        let count = match inst.name().strip_prefix("buffer_load_format_") {
            Some("x") => 1,
            Some("xy") => 2,
            Some("xyz") => 3,
            Some("xyzw") => 4,
            _ => return false,
        };
        (0..count).all(|k| {
            inst.write(Reg::V(reg + k))
                .is_some_and(|v| self.readers.read_only_as_halves(self.x.p, v))
        })
    }

    /// Whether `inst` moves 16-bit halves through its view: a d16 typed
    /// buffer access, or a format load read only as halves.
    pub(super) fn moves_halves(&self, inst: &Inst) -> bool {
        let name = inst.name();
        (name.starts_with("buffer_") && name.contains("_format_d16_"))
            || self.format_load_read_as_halves(inst)
    }

    /// The table places ([`Self::table_place`]) every access through which
    /// moves halves ([`Self::moves_halves`]). A place the program reaches
    /// otherwise too is left out (a format load of numbers beside one of
    /// halves, a raw or scalar load, a descriptor chosen by control flow),
    /// and so is every place of a table the program also picks from at run
    /// time: what the program makes of such a view is not halves alone.
    pub(super) fn places_read_as_halves(&self) -> BTreeSet<(u8, u32)> {
        let mut halves = BTreeSet::new();
        let mut other = BTreeSet::new();
        let mut picked = HashSet::new();
        for d in &self.x.res.descriptors {
            if d.role == Role::Sampler {
                continue;
            }
            let inst = self
                .x
                .p
                .blocks
                .get(d.site.0)
                .and_then(|b| b.insts.get(d.site.1));
            let half =
                matches!(d.source, Source::Loaded { .. }) && inst.is_some_and(|i| self.moves_halves(i));
            for leaf in d.source.leaves() {
                let Source::Loaded { load, .. } = leaf else {
                    continue;
                };
                let Some(a) = self.scalar.get(load) else {
                    continue;
                };
                if a.dynamic.is_some() {
                    if let Some(rp) = self.x.native.layout.get(a.param)
                        && rp.root == RootType::Table
                    {
                        picked.insert(rp.slot);
                    }
                } else if let Some(place) = self.table_place(leaf) {
                    if half {
                        halves.insert(place);
                    } else {
                        other.insert(place);
                    }
                }
            }
        }
        halves.retain(|p| !other.contains(p) && !picked.contains(&p.0));
        halves
    }

    /// The place `src`, read by `inst`, moves halves through, if it is one
    /// of [`Self::places_read_as_halves`] and `inst` moves halves.
    pub(super) fn half_place(&self, src: &Source, inst: &Inst) -> Option<(u8, u32)> {
        self.table_place(src)
            .filter(|p| self.halves_only.contains(p) && self.moves_halves(inst))
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Phi, Program};
    use crate::resource::Resources;

    // v_cvt_f32_f16 v1, v0, followed by the instruction supplied by the test.
    fn conversion(then: u32) -> Program {
        let words = [0x7e02_1700u32, then, 0xbf81_0000];
        let p = crate::ir::build(&words.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>(), false, 4).unwrap();
        assert_eq!(p.blocks[0].insts[0].name(), "v_cvt_f32_f16");
        p
    }

    #[test]
    fn old_destination_is_not_a_numeric_use() {
        let p = conversion(0x7e00_0302); // v_mov_b32 v0, v2
        let v = p.blocks[0].insts[0].read(Reg::V(0)).unwrap();
        let i = &p.blocks[0].insts[1];
        assert_eq!(i.read(Reg::V(0)), Some(v));
        let r = super::super::Readers::of(&p, &Resources::default());
        assert!(r.read_only_as_halves(&p, v));
        assert!(!r.read_only_as_halves(&p, i.write(Reg::V(0)).unwrap()));
    }

    #[test]
    fn follow_a_loop_join_once_and_check_every_consumer() {
        let mut p = conversion(0x7e04_0301); // v_mov_b32 v2, v1
        let v = p.blocks[0].insts[0].read(Reg::V(0)).unwrap();
        let arg = Value(100);
        p.blocks[0].phis.push(Phi { reg: Reg::V(0), value: v, args: vec![arg, v] });
        let r = super::super::Readers::of(&p, &Resources::default());
        assert!(r.read_only_as_halves(&p, arg));
        assert_eq!(r.phi_at[&v], (0, 0));
        let mut both = conversion(0x7e04_0300); // v_mov_b32 v2, v0
        let v = both.blocks[0].insts[0].read(Reg::V(0)).unwrap();
        both.blocks[0].phis.push(Phi { reg: Reg::V(0), value: v, args: vec![arg, v] });
        let r = super::super::Readers::of(&both, &Resources::default());
        assert!(!r.read_only_as_halves(&both, arg));
    }
}

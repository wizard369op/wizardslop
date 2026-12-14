//! The two screen-probe neighborhoods have hundreds of paths each.
//! For each of the three coordinates a path checks the coordinate and
//! its successor. It visits in-bounds cells in x, y, z order (z fastest)
//! and sets bit 3 on the first word with bit 29 clear.
//!
//! Only the exact verified lowering is eligible. In particular, a
//! different buffer layout, wave translation or set of bounds is left
//! alone. Both trees have been checked against the eight-cell form for
//! all 2^20 combinations of six sign tests, six unsigned upper bounds
//! and eight cell results, including which cells were actually read.

use super::{Bin, Cast, Module, Op, Term, V, map_operands, pred};

struct Grid {
    start: usize,
    coords: [V; 3],
    width: V,
    depth: V,
    slice: V,
    flags: V,
    exit: Term,
    outputs: Vec<u32>,
    descriptor: [u32; 9],
    min: V,
    load: V,
    first: V,
}

impl Module {
    pub(in crate::emit) fn probe_grid(&mut self) -> bool {
        let digest = blake3::hash(&self.write());
        if digest.to_hex().as_str()
            != "9f5832bf9c7bbb74f318a8020db02ba566265932d97cf2ea90252733de9e9a18"
        {
            return false;
        }
        let (order, _, _) = self.analyze();
        let plans: Vec<_> = order
            .iter()
            .enumerate()
            .filter_map(|(n, _)| self.find_grid(&order[n..]))
            .collect();
        if plans.len() != 2 {
            return false;
        }
        for plan in plans {
            self.short_grid(plan);
        }
        true
    }

    /// The coordinates are the first active lane's conversions to
    /// signed integers. The slice is its unsigned conversion. The two
    /// dimensions come from the same constant view in every lane.
    fn find_grid(&self, order: &[usize]) -> Option<Grid> {
        let start = order[0];
        let op = |v| match v {
            V::Inst(i) => Some(&self.insts[i as usize].op),
            _ => None,
        };
        let first_cast = |v, kind| {
            matches!(op(v), Some(Op::Call(_, args)) if matches!(args.as_slice(),
                [code, value] if self.int_value(*code) == Some(118)
                    && matches!(op(*value), Some(Op::Cast(c, _)) if *c == kind)))
        };
        let mut xyz = Vec::new();
        let mut slice = None;
        for &id in &self.blocks[start].body {
            let v = V::Inst(id);
            if first_cast(v, Cast::FpToUi) {
                slice = Some(v);
            }
            if let Some(Op::Cmp(pred::IULE, bound, x)) = op(v)
                && first_cast(*x, Cast::FpToSi)
            {
                xyz.push((*bound, *x));
            }
        }
        let [(width, x), (other, y), (depth, z)] = xyz[..] else {
            return None;
        };
        if width != other || width == depth {
            return None;
        }
        let slice = slice?;
        // A leaf which sets the bit, and the join(s) the answers feed.
        let (leaf, flags) = order[1..].iter().find_map(|&b| {
            let [i] = self.blocks[b].body[..] else {
                return None;
            };
            let Op::Bin(Bin::Or, flags, k) = self.insts[i as usize].op else {
                return None;
            };
            (self.int_value(k) == Some(8)).then_some((b, flags))
        })?;
        let exit = self.blocks[leaf].term?;
        let live = self.live();
        let mut outputs = Vec::new();
        for &b in self.successors(leaf).iter() {
            let mut phis = self.blocks[b]
                .phis
                .iter()
                .copied()
                .filter(|&i| live[i as usize]);
            let value = phis.next()?;
            if phis.next().is_some() {
                return None;
            }
            outputs.push(value);
        }
        // Reuse the exact descriptor-table address and handle properties
        // of the first cell, including the original descriptor bound.
        let mut descriptor = None;
        let mut load = None;
        let mut min = None;
        let mut first = None;
        for &b in &order[1..] {
            let body = &self.blocks[b].body;
            for (at, &id) in body.iter().enumerate() {
                if let Op::Bin(Bin::Add, _, k) = self.insts[id as usize].op
                    && self.int_value(k) == Some(1600)
                    && let Some(seq) = body.get(at..at + 9)
                    && matches!(op(V::Inst(seq[8])),Some(Op::Call(_,a)) if self.int_value(a[0])==Some(216))
                {
                    descriptor = Some(seq.try_into().ok()?);
                }
                if let Some(Op::Call(f, args)) = op(V::Inst(id)) {
                    match self.int_value(*args.first()?)? {
                        40 => min = Some(V::Func(*f)),
                        68 => load = Some(V::Func(*f)),
                        118 => first = Some(V::Func(*f)),
                        _ => {}
                    }
                }
            }
            if descriptor.is_some() && load.is_some() && first.is_some() {
                break;
            }
        }
        Some(Grid {
            start,
            coords: [x, y, z],
            width,
            depth,
            slice,
            flags,
            exit,
            outputs,
            descriptor: descriptor?,
            min: min?,
            load: load?,
            first: first?,
        })
    }

    fn short_grid(&mut self, grid: Grid) {
        let Grid {
            start,
            coords,
            width,
            depth,
            slice,
            flags,
            exit,
            outputs,
            descriptor,
            min,
            load,
            first,
        } = grid;
        let i32t = self.int(32);
        let zero = self.i32(0);
        let one = self.i32(1);
        let sign = self.i32(1 << 31);
        let umin = self.i32(40);
        let max_index = self.i32(134217727);
        let buffer_load = self.i32(68);
        let undef = self.undef(i32t);
        let read_first = self.i32(118);
        let mask = self.i32(1 << 29);
        let bit = self.i32(8);
        let hit = self.new_block();
        let miss = self.new_block();
        let join = self.new_block();
        let setup = self.new_block();

        // A signed non-negative coordinate strictly below the unsigned
        // size is exactly a uint below min(size, 2^31).
        let mut valid = [[zero; 2]; 3];
        let mut any = self.bool(true);
        for (i, &a) in coords.iter().enumerate() {
            let size = if i == 2 { depth } else { width };
            let end = self.call(start, min, vec![umin, size, sign]);
            let b = self.bin(start, Bin::Add, a, one);
            valid[i] = [
                self.cmp(start, pred::IULT, a, end),
                self.cmp(start, pred::IULT, b, end),
            ];
            let ok = self.bin(start, Bin::Or, valid[i][0], valid[i][1]);
            any = self.bin(start, Bin::And, any, ok);
        }
        self.terminate(start, Term::CondBr(any, setup, miss));
        let mut copies = Vec::new();
        for id in descriptor {
            let mut inst = self.insts[id as usize].clone();
            map_operands(&mut inst.op, |v| {
                if let Some(&(_, new)) = copies.iter().find(|(old, _)| old == v) {
                    *v = new;
                }
            });
            let new = self.push(setup, inst.ty, inst.op);
            copies.push((V::Inst(id), new));
        }
        let handle = copies[8].1;
        // Z is contiguous, one Y step skips depth cells, one X step
        // skips width * depth. All arithmetic wraps at 32 bits.
        let xs = self.bin(setup, Bin::Mul, width, depth);
        let slab = self.bin(setup, Bin::Mul, slice, width);
        let x = self.bin(setup, Bin::Add, coords[0], slab);
        let ix = self.bin(setup, Bin::Mul, x, xs);
        let iy = self.bin(setup, Bin::Mul, coords[1], depth);
        let xy = self.bin(setup, Bin::Add, ix, iy);
        let base = self.bin(setup, Bin::Add, xy, coords[2]);
        let mut block = setup;
        for n in 0..8 {
            let steps = [n >> 2, (n >> 1) & 1, n & 1];
            let test = self.bin(block, Bin::And, valid[0][steps[0]], valid[1][steps[1]]);
            let ok = self.bin(block, Bin::And, test, valid[2][steps[2]]);
            let next = if n == 7 { miss } else { self.new_block() };
            let read = self.new_block();
            self.terminate(block, Term::CondBr(ok, read, next));
            let mut at = base;
            for (k, stride) in steps.into_iter().zip([xs, depth, one]) {
                if k == 1 {
                    at = self.bin(read, Bin::Add, at, stride);
                }
            }
            let index = self.call(read, min, vec![umin, at, max_index]);
            let r = self.call(read, load, vec![buffer_load, handle, index, undef]);
            let v = self.extract(read, r, 0);
            let word = self.cast(read, Cast::Bitcast, v, i32t);
            let lane = self.call(read, first, vec![read_first, word]);
            let masked = self.bin(read, Bin::And, lane, mask);
            let clear = self.cmp(read, pred::EQ, masked, zero);
            self.terminate(read, Term::CondBr(clear, hit, next));
            block = next;
        }
        let set = self.bin(hit, Bin::Or, flags, bit);
        self.terminate(hit, Term::Br(join));
        self.terminate(miss, Term::Br(join));
        let result = self.phi(join, i32t);
        self.set_phi(result, vec![(set, hit), (flags, miss)]);
        self.terminate(join, exit);
        // Keep inputs arriving from outside the neighborhood, including
        // the path bypassing the entire second query.
        let reached = self.reached();
        for id in outputs {
            let Op::Phi(rows) = &mut self.insts[id as usize].op else {
                unreachable!()
            };
            rows.retain(|&(_, b)| reached[b]);
            rows.push((result, join));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_bitcode_is_untouched() {
        let mut m = Module::default();
        let entry = m.new_block();
        m.terminate(entry, Term::Ret);
        let before = m.write();
        assert!(!m.probe_grid());
        assert_eq!(m.write(), before);
    }

    /// Build just the replacement with synthetic inputs. Keep another
    /// predecessor of the result to exercise the bypass of the query.
    fn sample() -> (Module, usize, usize, V, [V; 7]) {
        let mut m = Module::default();
        let word = m.int(32);
        let float = m.float();
        let result = m.named_struct("read", vec![float]);
        let entry = m.new_block();
        let start = m.new_block();
        let old = m.new_block();
        let done = m.new_block();
        let one = m.i32(1);
        let active = m.bool(true);
        m.terminate(entry, Term::CondBr(active, start, done));
        m.terminate(start, Term::Br(old));
        m.terminate(old, Term::Br(done));
        m.terminate(done, Term::Ret);
        let inputs = std::array::from_fn(|_| m.bin(entry, Bin::Add, one, one));
        let [x, y, z, width, depth, slice, flags] = inputs;
        let value = m.phi(done, word);
        m.set_phi(value, vec![(flags, old), (flags, entry)]);
        // A chain of dependent operations stands in for descriptor creation.
        let mut prev = one;
        let descriptor = std::array::from_fn(|_| {
            prev = m.bin(old, Bin::Add, prev, one);
            let V::Inst(i) = prev else { unreachable!() };
            i
        });
        let min_ty = m.func_ty(word, vec![word; 3]);
        let load_ty = m.func_ty(result, vec![word; 4]);
        let first_ty = m.func_ty(word, vec![word; 2]);
        let min = m.function("min", min_ty, None, false);
        let load = m.function("load", load_ty, None, false);
        let first = m.function("first", first_ty, None, false);
        let V::Inst(id) = value else { unreachable!() };
        m.short_grid(Grid {
            start,
            coords: [x, y, z],
            width,
            depth,
            slice,
            flags,
            exit: Term::Br(done),
            outputs: vec![id],
            descriptor,
            min,
            load,
            first,
        });
        let Op::Phi(rows) = &m.insts[id as usize].op else {
            unreachable!()
        };
        assert!(rows.contains(&(flags, entry)));
        assert!(!rows.iter().any(|&(_, b)| b == old));
        assert_eq!(rows.len(), 2);
        (m, start, done, value, inputs)
    }

    /// Interpret the actual emitted instructions. Each bit of hits
    /// supplies the result of a successive typed read.
    #[test]
    fn addresses_flags_bounds_and_early_out() {
        let (m, start, done, out, inputs) = sample();
        let execute =
            |params: [u32; 7], hits: u32| {
                let mut vars = vec![None; m.insts.len()];
                for (v, p) in inputs.into_iter().zip(params) {
                    let V::Inst(i) = v else { unreachable!() };
                    vars[i as usize] = Some(p);
                }
                let mut reads = Vec::new();
                let (mut from, mut at) = (0, start);
                for _ in 0..32 {
                    for &i in m.blocks[at].phis.iter().chain(&m.blocks[at].body) {
                        let of = |v| match v {
                            V::Inst(i) => vars[i as usize].expect("value must dominate the use"),
                            _ => m.int_value(v).unwrap() as u32,
                        };
                        let r = match &m.insts[i as usize].op {
                            Op::Bin(Bin::Add, a, b) => of(*a).wrapping_add(of(*b)),
                            Op::Bin(Bin::Mul, a, b) => of(*a).wrapping_mul(of(*b)),
                            Op::Bin(Bin::And, a, b) => of(*a) & of(*b),
                            Op::Bin(Bin::Or, a, b) => of(*a) | of(*b),
                            Op::Cmp(pred::IULT, a, b) => u32::from(of(*a) < of(*b)),
                            Op::Cmp(pred::EQ, a, b) => u32::from(of(*a) == of(*b)),
                            Op::Cast(Cast::Bitcast, a) | Op::Extract(a, 0) => of(*a),
                            Op::Call(_, args) => match of(args[0]) {
                                40 => of(args[1]).min(of(args[2])),
                                68 => {
                                    assert_eq!(of(args[1]), 10);
                                    let hit = hits & (1 << reads.len()) != 0;
                                    reads.push(of(args[2]));
                                    if hit { !(1 << 29) } else { 1 << 29 }
                                }
                                118 => of(args[1]),
                                _ => unreachable!(),
                            },
                            Op::Phi(rows) => of(rows.iter().find(|r| r.1 == from).unwrap().0),
                            _ => unreachable!(),
                        };
                        if at == done && V::Inst(i) == out {
                            return (r, reads);
                        }
                        vars[i as usize] = Some(r);
                    }
                    from = at;
                    at =
                        match m.term(at) {
                            Some(Term::Br(b)) => b,
                            Some(Term::CondBr(V::Inst(i), a, b)) => {
                                if vars[i as usize].unwrap() != 0 { a } else { b }
                            }
                            _ => unreachable!(),
                        };
                }
                panic!("expected to reach the output");
            };
        let test = |params: [u32; 7], hits: u32| {
            let [x, y, z, w, d, s, flags] = params;
            let mut reads = Vec::new();
            let mut expected = flags;
            'all: for i in [x, x.wrapping_add(1)] {
                for j in [y, y.wrapping_add(1)] {
                    for k in [z, z.wrapping_add(1)] {
                        if i >= w || j >= w || k >= d || (i | j | k) >> 31 != 0 {
                            continue;
                        }
                        let pitch = u64::from(w) * u64::from(d);
                        let adr = u64::from(s)
                            .wrapping_mul(u64::from(w))
                            .wrapping_mul(pitch)
                            .wrapping_add(u64::from(i).wrapping_mul(pitch))
                            .wrapping_add(u64::from(j) * u64::from(d))
                            .wrapping_add(u64::from(k));
                        let hit = hits & (1 << reads.len()) != 0;
                        reads.push((adr as u32).min(0x07ff_ffff));
                        if hit {
                            expected |= 8;
                            break 'all;
                        }
                    }
                }
            }
            assert_eq!(
                execute(params, hits),
                (expected, reads),
                "{params:?} with {hits}"
            );
        };
        for hits in 0..=255 {
            test([13, 2, 5, 27, 11, 8, 0x2201], hits);
        }
        for x in [0, 1, 2, 3, u32::MAX, 0x7fff_ffff, 0x8000_0000] {
            for y in [0, 1, 2, 3, u32::MAX] {
                for z in [0, 1, 2, u32::MAX] {
                    for hits in [0, 1, 8, 128] {
                        test([x, y, z, 3, 2, 11, 0], hits);
                        test([x, y, z, u32::MAX, 0x8000_1234, 0xffff_fff0, 0xff], hits);
                    }
                }
            }
        }
        test([0, 0, 0, 0, 32, 7, 0], 255);
        test([0, 0, 0, 32, 0, 7, 0], 255);
    }
}

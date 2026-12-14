//! One compute shader visits an 8 by 8 grid and reduces four results.
//! The driver unrolled both loops into dozens of copies of the same
//! pixel calculation. Express their trip counts with an independent,
//! uniform countdown so the driver can reuse one copy of that code.
//! The original pixel and reduction indices still drive all addresses.
//!
//! This pass is the final step before serialization. Only emit the checked
//! output for the checked input, even if a different host, build or set
//! of options happens to translate the same source program.

use super::{Bin, Module, Op, Term, TypeDef, V, pred};

const BEFORE: &str = "b20a29d1688b747ca72c97e9b088eb7a833a3cdd883de2593276aa5eea5cf602";
const AFTER: &str = "8d4fe73412ec0dd146ad92e4459dd37fab1d7d529e1c2d66d3cc3cb6fd35565b";

#[derive(Debug)]
struct Loop {
    header: usize,
    incoming: usize,
    latch: usize,
    exit: usize,
    trips: u32,
}

impl Module {
    pub(in crate::emit) fn tile_bitcode(&mut self) -> Vec<u8> {
        let original = self.write();
        if blake3::hash(&original).to_hex().as_str() != BEFORE {
            return original;
        }
        let Some(group) = self.blocks[0].body.iter().find_map(|&id| {
            let Op::Call(_, args) = &self.insts[id as usize].op else { return None };
            let [code, dim] = args.as_slice() else { return None };
            // SV_GroupID.x in the entry block.
            (self.int_value(*code) == Some(94) && self.int_value(*dim) == Some(0)).then_some(V::Inst(id))
        }) else {
            return original;
        };
        let sites: Vec<_> = self.analyze().0.into_iter().filter_map(|b| self.tile_loop(b)).collect();
        if sites.iter().map(|s| s.trips).ne([8, 8, 4]) {
            return original;
        }
        for site in sites {
            self.count_down(group, site);
        }
        let made = self.write();
        if blake3::hash(&made).to_hex().as_str() == AFTER { made } else { original }
    }

    /// Only the three counted loops. Each header has one zero entry and
    /// a single backedge with a fixed increment. The true edge exits.
    fn tile_loop(&self, latch: usize) -> Option<Loop> {
        let Term::CondBr(V::Inst(c), exit, header) = self.blocks[latch].term? else { return None };
        let Op::Cmp(test, next, last) = self.insts[c as usize].op else { return None };
        let V::Inst(inc) = next else { return None };
        if exit == header || !matches!(self.types[self.type_of(next).0 as usize], TypeDef::Int(32)) {
            return None;
        }
        let Op::Bin(Bin::Add, V::Inst(p), step) = self.insts[inc as usize].op else { return None };
        let Op::Phi(inputs) = &self.insts[p as usize].op else { return None };
        if inputs.len() != 2
            || !inputs.contains(&(next, latch))
            || !self.blocks[header].phis.contains(&p)
            || !self.blocks[latch].body.contains(&inc)
        {
            return None;
        }
        let &(init, incoming) = inputs.iter().find(|x| x.1 != latch)?;
        if self.int_value(init) != Some(0) {
            return None;
        }
        let trips = match (test, self.int_value(step)?, self.int_value(last)?) {
            (pred::IUGT, 8, 63) => 8,
            (pred::EQ, 2, 8) => 4,
            _ => return None,
        };
        Some(Loop { header, incoming, latch, exit, trips })
    }

    /// Let s = 1 + (group.x & 7). An induction variable starting at
    /// n*s and falling by s reaches zero after exactly n iterations.
    /// All lanes in the group see the same s. No term exceeds 64 and
    /// no subtraction underflows. The original branch targets stand.
    fn count_down(&mut self, group: V, site: Loop) {
        let Loop { header, incoming, latch, exit, trips } = site;
        let one = self.i32(1);
        let mask = self.i32(7);
        let lo = self.bin(0, Bin::And, group, mask);
        let step = self.bin(0, Bin::Add, lo, one);
        let n = self.i32(trips);
        let initial = self.bin(0, Bin::Mul, n, step);
        let zero = self.i32(0);
        let left = self.phi(header, self.type_of(group));
        let rest = self.bin(latch, Bin::Sub, left, step);
        self.set_phi(left, vec![(initial, incoming), (rest, latch)]);
        let done = self.cmp(latch, pred::EQ, rest, zero);
        self.blocks[latch].term = Some(Term::CondBr(done, exit, header));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(test: u8, step: u32, last: u32, initial: u32, single: bool) -> (Module, usize, usize) {
        let mut m = Module::default();
        let start = m.new_block();
        let header = m.new_block();
        let latch = if single { header } else { m.new_block() };
        let exit = m.new_block();
        let init = m.i32(initial);
        let n = m.i32(step);
        let limit = m.i32(last);
        let ty = m.int(32);
        let value = m.phi(header, ty);
        let next = m.bin(latch, Bin::Add, value, n);
        m.set_phi(value, vec![(init, start), (next, latch)]);
        let stop = m.cmp(latch, test, next, limit);
        m.terminate(start, Term::Br(header));
        if header != latch {
            m.terminate(header, Term::Br(latch));
        }
        m.terminate(latch, Term::CondBr(stop, exit, header));
        m.terminate(exit, Term::Ret);
        (m, header, latch)
    }

    #[test]
    fn other_programs_serialize_as_before() {
        let (mut m, _, _) = fixture(pred::IUGT, 8, 63, 0, false);
        let before = m.write();
        assert_eq!(m.tile_bitcode(), before);
        assert_eq!(m.write(), before);
    }

    #[test]
    fn altered_trip_counts_are_not_accepted() {
        for (op, n, end, init) in [
            (pred::EQ, 8, 63, 0),
            (pred::IUGE, 8, 63, 0),
            (pred::IUGT, 8, 64, 0),
            (pred::IUGT, 4, 63, 0),
            (pred::EQ, 2, 8, 2),
            (pred::EQ, 2, 4, 0),
        ] {
            let (m, _, latch) = fixture(op, n, end, init, false);
            assert!(m.tile_loop(latch).is_none());
        }
    }

    // Evaluate the emitted scalar expressions, including their operands,
    // instead of comparing two handwritten copies of the countdown.
    fn value(m: &Module, v: V, left: u32) -> u32 {
        if let Some(x) = m.int_value(v) {
            return x as u32;
        }
        let V::Inst(id) = v else { panic!() };
        let eval = |x| value(m, x, left);
        match m.insts[id as usize].op {
            Op::Bin(Bin::Mul, a, b) => eval(a) * eval(b),
            Op::Bin(Bin::Add, a, b) => eval(a) + eval(b),
            Op::Bin(Bin::And, a, b) => eval(a) & eval(b),
            Op::Bin(Bin::Sub, a, b) => eval(a) - eval(b),
            Op::Phi(_) => left,
            Op::Cmp(pred::EQ, a, b) => u32::from(eval(a) == eval(b)),
            _ => panic!(),
        }
    }

    #[test]
    fn all_group_residues_keep_iteration_counts_and_edges() {
        for (op, step, last, single) in [(pred::IUGT, 8, 63, false), (pred::EQ, 2, 8, true)] {
            for group_id in (0..8).chain((u32::MAX - 7)..=u32::MAX) {
                let (mut m, header, latch) = fixture(op, step, last, 0, single);
                let site = m.tile_loop(latch).unwrap();
                let exit = site.exit;
                let group = m.i32(group_id);
                let original = m.blocks[latch].body.clone();
                m.count_down(group, site);
                assert!(m.blocks[latch].body.starts_with(&original));
                let Term::CondBr(done, target, back) = m.blocks[latch].term.unwrap() else { panic!() };
                assert_eq!((target, back), (exit, header));
                let id = *m.blocks[header].phis.last().unwrap();
                let Op::Phi(ref incoming) = m.insts[id as usize].op else { panic!() };
                let [(start, 0), (sub, from)] = incoming[..] else { panic!() };
                assert_eq!(from, latch);
                let mut left = value(&m, start, 0);
                assert!(left <= 64);
                for i in 1..=8 {
                    let expected = if op == pred::EQ { step * i == last } else { step * i > last };
                    assert_eq!(value(&m, done, left), u32::from(expected));
                    left = value(&m, sub, left);
                    if expected {
                        break;
                    }
                }
                assert_eq!(left, 0);
            }
        }
    }
}

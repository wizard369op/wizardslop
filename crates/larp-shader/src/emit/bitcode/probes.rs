//! Reshape the two wide decision trees of screen probe ray activation.
//!
//! Hundreds of leaves jump to the same two answers. The gfx1100 compiler
//! keeps a large set of flags and values across those jumps. Give nearby
//! leaves a local join, forwarding the original phi inputs. The only
//! operations moved are identical branch tests and integer ORs of values
//! already available above the tree. No memory, wave or loop operation
//! moves. This pass is opt-in and restricted to the one program.

use super::{Bin, Module, Op, Term, V};

const WIDE: usize = 100;
// Minimum number of exits under a dominator to join. A join for every
// pair used much more scratch on gfx1100. A group of 14 cut both the
// static program size and the number of scratch instructions.
const GROUP: usize = 14;

impl Module {
    pub(in crate::emit) fn probe_joins(&mut self) {
        let (order, preds, _) = self.analyze();
        let Some((cond, yes, no)) = order.iter().find_map(|&b| match self.blocks[b].term {
            Some(Term::CondBr(c, t, f)) if t != f && preds[b].len() >= WIDE => Some((c, t, f)),
            _ => None,
        }) else {
            return;
        };
        // One answer sets a flag, the other leaves it alone. Both go on
        // to exactly the same test. Give that test a block of its own,
        // forwarding each successor's phi inputs through it.
        let tails: Vec<_> = order
            .iter()
            .copied()
            .filter(|&b| match self.blocks[b].term {
                Some(Term::CondBr(c, t, f)) => b != yes && b != no && (c, t, f) == (cond, yes, no),
                _ => false,
            })
            .collect();
        if tails.len() < 2 {
            return;
        }
        // Every rewritten edge needs exactly one incoming value. Leave
        // other shapes (including two edges from a single block) alone.
        for &b in &order {
            let from = &preds[b];
            if from.windows(2).any(|w| w[0] == w[1]) {
                return;
            }
            if b == yes || b == no || from.len() >= WIDE {
                for &id in &self.blocks[b].phis {
                    let Op::Phi(rows) = &self.insts[id as usize].op else { return };
                    if rows.len() != from.len() || from.iter().any(|p| !rows.iter().any(|x| x.1 == *p)) {
                        return;
                    }
                }
            }
        }
        let test = self.new_block();
        for &tail in &tails {
            self.terminate(tail, Term::Br(test));
        }
        self.forward_inputs(yes, test, &tails);
        self.forward_inputs(no, test, &tails);
        self.terminate(test, Term::CondBr(cond, yes, no));
        self.fold_answers(test);
        self.group_exits();
    }

    /// Bypass an empty answer block or one that only sets a flag.
    /// Move its OR to the common dominator only if both operands are
    /// available there. When both arms now reach the same join, a select
    /// on the original condition carries the two different phi values.
    fn fold_answers(&mut self, test: usize) {
        let (order, preds, idom) = self.analyze();
        let mut defs = vec![usize::MAX; self.insts.len()];
        for &b in &order {
            let block = &self.blocks[b];
            for &id in block.phis.iter().chain(&block.body) {
                defs[id as usize] = b;
            }
        }
        let available = |v: V, mut b: usize| {
            let V::Inst(i) = v else { return true };
            while b != usize::MAX {
                if defs[i as usize] == b {
                    return true;
                }
                if b == 0 {
                    break;
                }
                b = idom[b];
            }
            false
        };
        for &h in &order {
            if h == 0 || (h != test && preds[h].len() < WIDE) || self.blocks[h].phis.is_empty() {
                continue;
            }
            let parent = idom[h];
            for &e in &preds[h] {
                if e == 0
                    || e == h
                    || e == parent
                    || !self.blocks[e].phis.is_empty()
                    || preds[e].contains(&h)
                    || !matches!(self.blocks[e].term, Some(Term::Br(t)) if t == h)
                {
                    continue;
                }
                if let [id] = self.blocks[e].body[..] {
                    let Op::Bin(Bin::Or, a, b) = self.insts[id as usize].op else { continue };
                    if !available(a, parent) || !available(b, parent) {
                        continue;
                    }
                    self.blocks[e].body.clear();
                    self.blocks[parent].body.push(id);
                } else if !self.blocks[e].body.is_empty() {
                    continue;
                }
                for id in self.blocks[h].phis.clone() {
                    let Op::Phi(rows) = &mut self.insts[id as usize].op else { unreachable!() };
                    let mut rows = std::mem::take(rows);
                    let pos = rows.iter().position(|x| x.1 == e).expect("incoming edge");
                    let (v, _) = rows.remove(pos);
                    for &b in &preds[e] {
                        if let Some((old, _)) = rows.iter_mut().find(|x| x.1 == b) {
                            let Some(Term::CondBr(c, t, _)) = self.blocks[b].term else { unreachable!() };
                            if *old != v {
                                *old = if t == e { self.select(b, c, v, *old) } else { self.select(b, c, *old, v) };
                            }
                        } else {
                            rows.push((v, b));
                        }
                    }
                    self.set_phi(V::Inst(id), rows);
                }
                for &b in &preds[e] {
                    self.redirect_exit(b, e, h);
                }
                self.terminate(e, Term::Ret);
            }
        }
    }

    /// Work up the dominator tree. At each node the pending edges are
    /// precisely the jumps to h from that subtree, including any smaller
    /// joins we have already made below it. Leave loop headers alone.
    fn group_exits(&mut self) {
        let (order, preds, idom) = self.analyze();
        let mut seen = vec![false; self.blocks.len()];
        for &h in &order {
            if preds[h].len() >= WIDE && preds[h].iter().all(|&p| seen[p]) {
                let mut pending = vec![Vec::new(); self.blocks.len()];
                for &e in &preds[h] {
                    pending[e].push(e);
                }
                for &b in order.iter().rev() {
                    if b == 0 || b == idom[h] || pending[b].is_empty() {
                        continue;
                    }
                    let mut part = std::mem::take(&mut pending[b]);
                    if part.len() >= GROUP {
                        let join = self.new_block();
                        self.forward_inputs(h, join, &part);
                        self.terminate(join, Term::Br(h));
                        for &e in &part {
                            self.redirect_exit(e, h, join);
                        }
                        part.clear();
                        part.push(join);
                    }
                    pending[idom[b]].append(&mut part);
                }
            }
            seen[h] = true;
        }
    }

    fn redirect_exit(&mut self, b: usize, from: usize, to: usize) {
        let dest = |x| if x == from { to } else { x };
        self.blocks[b].term = match self.blocks[b].term {
            Some(Term::Br(t)) => Some(Term::Br(dest(t))),
            Some(Term::CondBr(c, t, f)) if dest(t) != dest(f) => Some(Term::CondBr(c, dest(t), dest(f))),
            Some(Term::CondBr(_, t, _)) => Some(Term::Br(dest(t))),
            _ => unreachable!(),
        };
    }

    fn forward_inputs(&mut self, target: usize, join: usize, part: &[usize]) {
        for id in self.blocks[target].phis.clone() {
            let inst = &mut self.insts[id as usize];
            let Op::Phi(rows) = &mut inst.op else { unreachable!() };
            let (incoming, mut rest): (Vec<_>, Vec<_>) =
                std::mem::take(rows).into_iter().partition(|x| part.contains(&x.1));
            debug_assert_eq!(incoming.len(), part.len());
            let first = incoming[0].0;
            let value = if incoming.iter().all(|x| x.0 == first) {
                first
            } else {
                let ty = inst.ty;
                let phi = self.phi(join, ty);
                self.set_phi(phi, incoming);
                phi
            };
            rest.push((value, join));
            self.set_phi(V::Inst(id), rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emit::bitcode::pred;

    // A chain of independent questions. Each leaf can set a flag, then
    // both answers test another condition to pick the output block. The
    // result and a second, unchanged value pass through both sets of phis.
    fn tree(n: u32) -> (Module, [V; 3], [usize; 2]) {
        let mut m = Module::default();
        let i32t = m.int(32);
        let i1 = m.int(1);
        let head = m.new_block();
        let inputs = [m.undef(i32t), m.undef(i1), m.bool(true)];
        let first = m.new_block();
        let second = m.new_block();
        let ends = [m.new_block(), m.new_block()];
        let mut q = head;
        for j in 0..n {
            let leaf = m.new_block();
            if j + 1 == n {
                m.terminate(q, Term::Br(leaf));
            } else {
                let next = m.new_block();
                let index = m.i32(j);
                let hit = m.cmp(q, pred::EQ, inputs[0], index);
                m.terminate(q, Term::CondBr(hit, leaf, next));
                q = next;
            }
            let (x, y) = if j % 2 == 0 { (first, second) } else { (second, first) };
            m.terminate(leaf, Term::CondBr(inputs[1], x, y));
        }
        let flag = m.i32(0x10000);
        let marked = m.bin(first, Bin::Or, inputs[0], flag);
        for tail in [first, second] {
            m.terminate(tail, Term::CondBr(inputs[2], ends[0], ends[1]));
        }
        for end in ends {
            let result = m.phi(end, i32t);
            m.set_phi(result, vec![(marked, first), (inputs[0], second)]);
            let same = m.phi(end, i32t);
            m.set_phi(same, vec![(flag, first), (flag, second)]);
            m.terminate(end, Term::Ret);
        }
        (m, inputs, ends)
    }

    // Interpret the actual graph. A reference to any value before its
    // defining instruction is executed fails the test.
    fn run(m: &Module, inputs: [V; 3], args: [u32; 3]) -> (usize, u32, u32) {
        let mut regs = vec![None; m.insts.len()];
        let mut from = usize::MAX;
        let mut at = 0;
        for _ in 0..m.blocks.len() {
            let block = &m.blocks[at];
            let get = |v: V, regs: &[Option<u32>]| {
                if let Some(i) = inputs.iter().position(|&x| x == v) {
                    return args[i];
                }
                if let V::Inst(i) = v { regs[i as usize].unwrap() } else { m.int_value(v).unwrap() as u32 }
            };
            for &i in block.phis.iter().chain(&block.body) {
                let val = |v| get(v, &regs);
                let x = match &m.insts[i as usize].op {
                    Op::Phi(rows) => val(rows.iter().find(|q| q.1 == from).unwrap().0),
                    Op::Cmp(pred::EQ, a, b) => u32::from(val(*a) == val(*b)),
                    Op::Select(c, a, b) => val(if val(*c) != 0 { *a } else { *b }),
                    Op::Bin(Bin::Or, a, b) => val(*a) | val(*b),
                    _ => unreachable!(),
                };
                regs[i as usize] = Some(x);
            }
            from = at;
            at = match block.term.unwrap() {
                Term::Br(t) => t,
                Term::CondBr(c, t, f) => {
                    if get(c, &regs) != 0 {
                        t
                    } else {
                        f
                    }
                }
                Term::Ret => return (at, get(V::Inst(block.phis[0]), &regs), get(V::Inst(block.phis[1]), &regs)),
            };
        }
        panic!("unexpected cycle");
    }

    #[test]
    fn every_leaf_forwards_both_answers_and_the_same_final_test() {
        let n = 173;
        let (mut m, inputs, ends) = tree(n);
        let before = m.blocks.len();
        m.probe_joins();
        assert!(m.blocks.len() > before + 1);
        let (order, preds, _) = m.analyze();
        for b in order {
            assert!(preds[b].len() < WIDE);
            for &id in &m.blocks[b].phis {
                let Op::Phi(rows) = &m.insts[id as usize].op else { panic!() };
                assert_eq!(rows.len(), preds[b].len());
                assert!(preds[b].iter().all(|p| rows.iter().any(|r| r.1 == *p)));
            }
        }
        for i in 0..n {
            for set in 0..2 {
                for result in 0..2 {
                    let value = i | (set ^ (i % 2)) << 16;
                    assert_eq!(run(&m, inputs, [i, set, result]), (ends[1 - result as usize], value, 0x10000));
                }
            }
        }
    }

    #[test]
    fn dont_hoist_a_flag_that_needs_a_value_on_one_arm() {
        let mut m = Module::default();
        let i32t = m.int(32);
        let i1 = m.int(1);
        let choose = m.undef(i1);
        let input = m.undef(i32t);
        let flag = m.i32(0x10000);
        let head = m.new_block();
        let arm = m.new_block();
        let leaf = m.new_block();
        let join = m.new_block();
        m.terminate(head, Term::CondBr(choose, arm, join));
        let local = m.bin(arm, Bin::Or, input, flag);
        m.terminate(arm, Term::Br(leaf));
        let answer = m.bin(leaf, Bin::Or, input, local);
        m.terminate(leaf, Term::Br(join));
        let result = m.phi(join, i32t);
        m.set_phi(result, vec![(input, head), (answer, leaf)]);
        m.terminate(join, Term::Ret);
        m.fold_answers(join);
        assert!(m.blocks[head].body.is_empty());
        assert_eq!(m.blocks[leaf].body.len(), 1);
        assert!(matches!(m.blocks[leaf].term, Some(Term::Br(x)) if x == join));
    }

    #[test]
    fn leave_a_small_tree_alone() {
        let (mut m, _, _) = tree(WIDE as u32 - 1);
        let before = m.blocks.len();
        m.probe_joins();
        assert_eq!(m.blocks.len(), before);
    }
}

//! Clean-up of a finished module before it is written: the lowering emits
//! one instruction after another as the console code names them, and
//! nothing stands between it and the driver's compiler. Every pass here is
//! exact: the module computes the same values and has the same effects for
//! every input.
//!
//! - [`DEAD`]: instructions without an effect whose result nothing reads
//!   are left out (the lowering computes every dword of every register a
//!   console instruction writes; a guarded write reads the register's old
//!   value whether anything reads the new one or not).
//! - [`FOLD`]: integer arithmetic on constants is done here, and identities
//!   (`x + 0`, `x & -1`, a select between a value and itself, a cast there
//!   and back, a join of one value) give their operand. Float arithmetic is
//!   left alone: `x + 0.0` and `x * 1.0` are not `x` for every `x`.
//! - [`REUSE`]: an instruction without an effect whose operands are those
//!   of an earlier one that every path to it has run gives that one's
//!   result (a descriptor handle made again in each block, an index clamped
//!   again, a register read as a float again).
//! - [`FACTS`]: in the blocks only one side of a branch leads to, the
//!   branch's condition is that side's constant, and so is what the
//!   condition was made of (both terms of an `and` that held, the opposite
//!   comparison). The lowering branches on a lane's condition and then
//!   guards each instruction behind the branch with the same condition.
//! - [`LOADS`]: within a block, a read of the same place as an earlier read
//!   gives that one's result while no store, atomic, barrier or other call
//!   with an effect stands between them (another thread's unsynchronised
//!   store may fall between any two reads or before both: the title's code
//!   cannot tell which).
//! - [`FIXED`]: a read of a buffer the program cannot change gives the
//!   result of the same read in a block above it (one every path to it has
//!   run), as a value without an effect does: in a program that stores to
//!   no buffer, every buffer read; in any program, the reads of the host's
//!   own tables (the lists of view slots, the views' shifts and strides).
//!   The handles and bounds made from a slot so read are then one value
//!   for [`REUSE`]. A read whose first place is inside a branch or a loop
//!   stays there. Not by the view's kind alone: a program can hold a
//!   writable view of memory its read-only views lie in (one of the whole
//!   graphics heap, where its constants are).
//!
//! Which passes run is `emit::shader_opt()` (`LARP_SHADER_OPT`), part of
//! the translation and so of the shader cache's key.
//!
//! One more, for a few programs by hash (`emit::legacy_nonzero`,
//! `LARP_LEGACY_NONZERO`): [`Module::legacy_nonzero`] leaves out a legacy
//! product's zero guard whose compared factor is never zero, after the
//! passes above and before [`DEAD`]. Exact as well: the guard's select gives
//! the product it guards for every input.

use std::collections::HashMap;

use super::{
    Attr, Bin, Cast, Const, Func, MdDef, Module, Op, Term, Ty, TypeDef, V, for_each_operand, pred,
    successors,
};
use crate::emit::shader::{ROOT_CBV_SPACE, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES};

/// Dead-code elimination.
pub const DEAD: u32 = 1;
/// Constants folded, identities removed.
pub const FOLD: u32 = 2;
/// One instruction for one value.
pub const REUSE: u32 = 4;
/// What a branch taken says about its condition.
pub const FACTS: u32 = 8;
/// One read for one place within a block, while nothing is stored.
pub const LOADS: u32 = 16;
/// One read for one place of a buffer the program cannot change, over the
/// blocks above it.
pub const FIXED: u32 = 64;
/// Not a pass over the module: the lowering of a first-lane read in a
/// wave64 program run as two host waves skips the exchange that asks which
/// half has a lane where every lane is in EXEC (`lower.rs`,
/// `v_readfirstlane_b32`).
pub const FIRST: u32 = 32;
/// The passes over the module.
pub const MODULE: u32 = DEAD | FOLD | REUSE | FACTS | LOADS | FIXED;
/// Every pass.
pub const ALL: u32 = MODULE | FIRST;

/// [`Module::heap_index_kinds`]: the index of a heap handle that is not marked non-uniform.
const UNIFORM_INDEX: u8 = 1;
/// [`Module::heap_index_kinds`]: the index of a heap handle marked non-uniform.
const NON_UNIFORM_INDEX: u8 = 2;

/// What the instructions a module writes use, of the features a shader
/// declares by flag (the validator's "flags must match usage").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Usage {
    /// A wave or quad operation.
    pub wave_ops: bool,
    /// A 64-bit integer, as a result or an operand.
    pub int64: bool,
    pub half: bool,
    /// A typed load of several components from a UAV.
    pub typed_uav_loads: bool,
    /// A handle from the view heap.
    pub heap_views: bool,
    /// A handle from the sampler heap.
    pub heap_samplers: bool,
    /// A 64-bit atomic.
    pub atomic64: bool,
}

/// What makes two instructions without an effect the same value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Bin(u8, V, V),
    Cast(u8, Ty, V),
    Cmp(u8, V, V),
    Select(V, V, V),
    Extract(V, u32),
    Call(u32, Vec<V>),
    Gep(Ty, V, Vec<V>),
    Load(V),
}

/// The blocks reached from the entry, each after the blocks that dominate
/// it, and each block's children in the dominator tree.
struct Tree {
    order: Vec<usize>,
    children: Vec<Vec<usize>>,
    /// Per block: the reached blocks that branch to it, once per edge.
    preds: Vec<Vec<usize>>,
}

/// The comparison that holds exactly when `p` does not (floats 0-15,
/// integers 32-41).
fn opposite(p: u8) -> u8 {
    match p {
        0..=15 => 15 - p,
        pred::EQ => pred::NE,
        pred::NE => pred::EQ,
        pred::IUGT => pred::IULE,
        pred::IULE => pred::IUGT,
        pred::IUGE => pred::IULT,
        pred::IULT => pred::IUGE,
        pred::SGT => pred::SLE,
        pred::SLE => pred::SGT,
        pred::SGE => pred::SLT,
        _ => pred::SGE,
    }
}

/// What holds in the block being walked: values that are a known bit there,
/// and comparisons (by their operands) with a known outcome.
#[derive(Default)]
struct Facts {
    bits: HashMap<V, bool>,
    compares: HashMap<(u8, V, V), bool>,
}

/// The facts a block added, to forget when its part of the tree is done.
#[derive(Default)]
struct Learned {
    bits: Vec<V>,
    compares: Vec<(u8, V, V)>,
}

fn mask(bits: u32) -> u64 {
    if bits >= 64 { !0 } else { (1 << bits) - 1 }
}

/// `x` of `bits` bits as a signed number.
fn signed(bits: u32, x: u64) -> i64 {
    if bits < 64 && x >> (bits - 1) & 1 != 0 {
        (x | !mask(bits)) as i64
    } else {
        x as i64
    }
}

/// What `v` stands for after the replacements so far.
fn resolve(repl: &[Option<V>], mut v: V) -> V {
    while let V::Inst(i) = v {
        match repl[i as usize] {
            Some(r) => v = r,
            None => break,
        }
    }
    v
}

/// Replaces every value `op` reads by `f` of it.
fn map_operands(op: &mut Op, mut f: impl FnMut(V) -> V) {
    match op {
        Op::Bin(_, a, b) | Op::Cmp(_, a, b) | Op::Store(a, b) | Op::AtomicRmw(_, a, b) => {
            *a = f(*a);
            *b = f(*b);
        }
        Op::Cast(_, v) | Op::Extract(v, _) | Op::Load(v) => *v = f(*v),
        Op::Select(a, b, c) | Op::CmpXchg(a, b, c) => {
            *a = f(*a);
            *b = f(*b);
            *c = f(*c);
        }
        Op::Call(_, args) => args.iter_mut().for_each(|a| *a = f(*a)),
        Op::Phi(inc) => inc.iter_mut().for_each(|x| x.0 = f(x.0)),
        Op::Gep(_, p, idx) => {
            *p = f(*p);
            idx.iter_mut().for_each(|i| *i = f(*i));
        }
    }
}

/// What a call does besides returning its result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    /// Nothing, and the result depends on the arguments alone for the whole
    /// run of the shader (arithmetic, handles, inputs, constant buffers,
    /// resource sizes).
    Pure,
    /// Nothing, but the result depends on memory a store may change
    /// (buffer and texture reads).
    Reads,
    /// Nothing, but the result depends on which lanes run the instruction
    /// (wave and quad operations).
    Lanes,
    /// Stores, atomics, barriers, outputs, discards: always kept.
    Writes,
}

pub(super) fn effect(f: &Func) -> Effect {
    let name = f.name.strip_prefix("dx.op.").unwrap_or(&f.name);
    match f.attr {
        Some(Attr::ReadNone) => Effect::Pure,
        // A shader cannot write a constant buffer or resize a resource.
        Some(Attr::ReadOnly)
            if name.starts_with("cbufferLoadLegacy") || name.starts_with("getDimensions") =>
        {
            Effect::Pure
        }
        Some(Attr::ReadOnly) if name.starts_with("wave") => Effect::Lanes,
        Some(Attr::ReadOnly) => Effect::Reads,
        // Declared with the attribute of calls that have effects, and have
        // none: they read the other lanes' values.
        _ if name.starts_with("wave") || name.starts_with("quad") => Effect::Lanes,
        _ => Effect::Writes,
    }
}

impl Module {
    /// Runs the clean-up passes named in `passes` ([`ALL`]: every one), and
    /// with `legacy_nonzero` (`emit::legacy_nonzero` of the program, which
    /// asks for every pass) [`Module::legacy_nonzero`] before [`DEAD`].
    pub(crate) fn optimise(&mut self, passes: u32, legacy_nonzero: bool) {
        if passes & (FOLD | REUSE | FACTS | LOADS | FIXED) != 0 {
            // Values merged in one round can make two joins the same in
            // the next (a loop's registers that only go round), and a
            // branch that goes one way leaves blocks with one way in.
            for _ in 0..4 {
                let mut changed = self.merge(passes);
                if passes & FOLD != 0 {
                    changed |= self.prune();
                }
                if !changed {
                    break;
                }
            }
        }
        // (Before the dead code leaves: after it, the function table is
        // compacted and instructions out of their blocks keep stale numbers.)
        if legacy_nonzero {
            self.legacy_nonzero();
        }
        if passes & DEAD != 0 {
            self.drop_dead();
        }
    }

    /// The bits of a binary32 constant given as one (not as a cast).
    fn f32_bits(&self, v: V) -> Option<u32> {
        let V::Const(i) = v else { return None };
        match &self.consts[i as usize] {
            (ty, Const::Float(bits)) if self.types[ty.0 as usize] == TypeDef::Float => Some(*bits),
            _ => None,
        }
    }

    fn is_f32(&self, ty: Ty) -> bool {
        self.types[ty.0 as usize] == TypeDef::Float
    }

    /// Whether `v` is a 32-bit integer.
    fn is_i32(&self, v: V) -> bool {
        self.int_bits(self.type_of(v)) == Some(32)
    }

    /// Proof A of [`Module::legacy_nonzero`]: `x` is a byte decoded to
    /// [-1, 1] as the console's code writes it,
    ///
    /// ```text
    /// %u = and i32 %input, 255            ; either way round
    /// %f = uitofp i32 %u to float
    /// %x = call float @dx.op.tertiary.f32(i32 46, float 0x3F80101020000000, float %f, float -1.0)
    /// ```
    ///
    /// (FMad of binary32 `0x3c008081`, about 2/255, and `0xbf800000`).
    /// `%f` is one of the 256 whole numbers 0 to 255, each exact; for each,
    /// the result with one rounding (fused) and with two (product, then
    /// sum) is a normal number at least 0.0039 from zero: never zero, a
    /// denormal, an infinity or no number (the tests try all 512).
    fn byte_decoded(&self, x: V) -> bool {
        let V::Inst(xi) = x else { return false };
        let inst = &self.insts[xi as usize];
        let Op::Call(f, args) = &inst.op else { return false };
        let &[code, k, f_of_u, c] = &args[..] else { return false };
        if self.funcs[*f as usize].name != "dx.op.tertiary.f32"
            || !self.is_f32(inst.ty)
            || self.int_k(code) != Some((32, 46))
            || self.f32_bits(k) != Some(0x3c00_8081)
            || self.f32_bits(c) != Some(0xbf80_0000)
        {
            return false;
        }
        let V::Inst(fi) = f_of_u else { return false };
        let Op::Cast(Cast::UiToFp, u) = self.insts[fi as usize].op else { return false };
        if !self.is_f32(self.insts[fi as usize].ty) || !self.is_i32(u) {
            return false;
        }
        let V::Inst(ui) = u else { return false };
        let Op::Bin(Bin::And, p, q) = self.insts[ui as usize].op else { return false };
        self.int_k(p) == Some((32, 255)) || self.int_k(q) == Some((32, 255))
    }

    /// Proof B of [`Module::legacy_nonzero`]: `x` is a whole number plus
    /// one half,
    ///
    /// ```text
    /// %f = uitofp i32 %input to float
    /// %x = fadd float 5.000000e-01, %f     ; either way round
    /// ```
    ///
    /// Every unsigned 32-bit number converts to a finite binary32 number of
    /// at least 0, and +0.5 added to it gives a finite normal one of at
    /// least 0.5 (where rounding takes the half away, the sum is the number,
    /// 2^24 or more).
    fn half_offset(&self, x: V) -> bool {
        let V::Inst(xi) = x else { return false };
        let inst = &self.insts[xi as usize];
        let Op::Bin(Bin::Add, p, q) = inst.op else { return false };
        if !self.is_f32(inst.ty) {
            return false;
        }
        let whole = |v: V| {
            let V::Inst(i) = v else { return false };
            let Op::Cast(Cast::UiToFp, n) = self.insts[i as usize].op else { return false };
            self.is_f32(self.insts[i as usize].ty) && self.is_i32(n)
        };
        let half = |v: V| self.f32_bits(v) == Some(0x3f00_0000);
        (half(p) && whole(q)) || (half(q) && whole(p))
    }

    /// The product a legacy product's zero guard (`lower`'s `legacy_mul`,
    /// [`crate::emit::rdna::LEGACY`]) gives for every input, if instruction
    /// `i` is one whose compared factor is never zero:
    ///
    /// ```text
    /// %p = fmul float %a, %b
    /// %z = fcmp oeq float %x, 0.000000e+00  ; %x is %a or %b
    /// %r = select i1 %z, float 0.000000e+00, float %p
    /// ```
    ///
    /// with `%x` of [`Self::byte_decoded`] or [`Self::half_offset`]: `%z`
    /// never holds, so `%r` is `%p` whatever the other factor is (a zero of
    /// either sign, a denormal, an infinity, any NaN). Both zeros are +0
    /// (bits 0). The operands are read through `repl`.
    fn nonzero_guard(&self, repl: &[Option<V>], i: u32) -> Option<V> {
        let inst = &self.insts[i as usize];
        let Op::Select(z, zero, p) = inst.op else { return None };
        let (z, zero, p) = (resolve(repl, z), resolve(repl, zero), resolve(repl, p));
        if !self.is_f32(inst.ty) || self.f32_bits(zero) != Some(0) {
            return None;
        }
        let V::Inst(pi) = p else { return None };
        let product = &self.insts[pi as usize];
        let Op::Bin(Bin::Mul, a, b) = product.op else { return None };
        if !self.is_f32(product.ty) {
            return None;
        }
        let (a, b) = (resolve(repl, a), resolve(repl, b));
        let V::Inst(zi) = z else { return None };
        let Op::Cmp(pred::OEQ, x, k) = self.insts[zi as usize].op else { return None };
        let (x, k) = (resolve(repl, x), resolve(repl, k));
        if self.f32_bits(k) != Some(0) || !self.is_f32(self.type_of(x)) || (x != a && x != b) {
            return None;
        }
        (self.byte_decoded(x) || self.half_offset(x)).then_some(p)
    }

    /// Leaves out the zero guards of legacy products whose compared factor
    /// is never zero ([`Self::nonzero_guard`]): every use of such a guard's
    /// select, in the blocks reached from the entry (joins and branch
    /// conditions too), reads the guarded product instead. The selects and
    /// comparisons stay where they are for [`DEAD`] (a comparison something
    /// else reads stays). Returns whether anything changed.
    pub(super) fn legacy_nonzero(&mut self) -> bool {
        let reached = self.reached();
        let mut repl: Vec<Option<V>> = vec![None; self.insts.len()];
        let mut changed = false;
        for (b, blk) in self.blocks.iter().enumerate() {
            if !reached[b] {
                continue;
            }
            for &i in &blk.body {
                if let Some(p) = self.nonzero_guard(&repl, i) {
                    repl[i as usize] = Some(p);
                    changed = true;
                }
            }
        }
        if !changed {
            return false;
        }
        for (b, blk) in self.blocks.iter_mut().enumerate() {
            if !reached[b] {
                continue;
            }
            if let Some(Term::CondBr(c, t, f)) = blk.term {
                blk.term = Some(Term::CondBr(resolve(&repl, c), t, f));
            }
        }
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for (_, blk) in blocks.iter().enumerate().filter(|(b, _)| reached[*b]) {
            for &i in blk.phis.iter().chain(&blk.body) {
                map_operands(&mut insts[i as usize].op, |v| resolve(&repl, v));
            }
        }
        true
    }

    /// Per function: what a call of it does.
    pub(super) fn effects(&self) -> Vec<Effect> {
        self.funcs.iter().map(effect).collect()
    }

    /// The blocks reached from the entry.
    pub(super) fn reached(&self) -> Vec<bool> {
        let mut seen = vec![false; self.blocks.len()];
        if self.blocks.is_empty() {
            return seen;
        }
        let mut stack = vec![0usize];
        seen[0] = true;
        while let Some(b) = stack.pop() {
            for &s in successors(self.blocks[b].term).iter() {
                if !seen[s] {
                    seen[s] = true;
                    stack.push(s);
                }
            }
        }
        seen
    }

    fn dominator_tree(&self) -> Tree {
        let n = self.blocks.len();
        let succs = |b: usize| successors(self.blocks[b].term);
        // Reverse postorder, as `write` lays the blocks out.
        let mut seen = vec![false; n];
        let mut post = Vec::new();
        let mut stack = vec![(0usize, 0usize)];
        seen[0] = true;
        while let Some(top) = stack.last_mut() {
            let (b, k) = *top;
            top.1 += 1;
            match succs(b).get(k) {
                Some(&s) if !seen[s] => {
                    seen[s] = true;
                    stack.push((s, 0));
                }
                Some(_) => {}
                None => {
                    post.push(b);
                    stack.pop();
                }
            }
        }
        post.reverse();
        let order = post;
        let mut number = vec![usize::MAX; n];
        for (k, &b) in order.iter().enumerate() {
            number[b] = k;
        }
        let mut preds = vec![Vec::new(); n];
        for &b in &order {
            for &s in succs(b).iter() {
                preds[s].push(b);
            }
        }
        // Immediate dominators (Cooper, Harvey and Kennedy's iteration).
        let mut idom = vec![usize::MAX; n];
        idom[0] = 0;
        let mut changed = true;
        while changed {
            changed = false;
            for &b in &order[1..] {
                let mut new = usize::MAX;
                for &p in &preds[b] {
                    if idom[p] == usize::MAX {
                        continue;
                    }
                    if new == usize::MAX {
                        new = p;
                        continue;
                    }
                    let (mut x, mut y) = (p, new);
                    while x != y {
                        while number[x] > number[y] {
                            x = idom[x];
                        }
                        while number[y] > number[x] {
                            y = idom[y];
                        }
                    }
                    new = x;
                }
                if idom[b] != new {
                    idom[b] = new;
                    changed = true;
                }
            }
        }
        let mut children = vec![Vec::new(); n];
        for &b in &order[1..] {
            children[idom[b]].push(b);
        }
        Tree {
            order,
            children,
            preds,
        }
    }

    /// Notes that `v` (an i1) is `holds` in the block being walked, and what
    /// follows from it for the values `v` was made of.
    fn learn(&self, v: V, holds: bool, facts: &mut Facts, learned: &mut Learned, depth: u32) {
        let V::Inst(i) = v else { return };
        if facts.bits.contains_key(&v) {
            return;
        }
        facts.bits.insert(v, holds);
        learned.bits.push(v);
        if depth == 0 {
            return;
        }
        match self.insts[i as usize].op {
            // Both terms of an `and` that holds hold; neither of an `or`
            // that does not.
            Op::Bin(Bin::And, a, b) if holds => {
                self.learn(a, true, facts, learned, depth - 1);
                self.learn(b, true, facts, learned, depth - 1);
            }
            Op::Bin(Bin::Or, a, b) if !holds => {
                self.learn(a, false, facts, learned, depth - 1);
                self.learn(b, false, facts, learned, depth - 1);
            }
            Op::Bin(Bin::Xor, a, b) => {
                let (x, k) = match (self.int_k(a), self.int_k(b)) {
                    (None, Some((1, k))) => (a, k),
                    (Some((1, k)), None) => (b, k),
                    _ => return,
                };
                self.learn(x, holds != (k != 0), facts, learned, depth - 1);
            }
            // The opposite comparison of the same operands.
            Op::Cmp(p, a, b) => {
                let key = (opposite(p), a, b);
                if let std::collections::hash_map::Entry::Vacant(e) = facts.compares.entry(key) {
                    e.insert(!holds);
                    learned.compares.push(key);
                }
            }
            _ => {}
        }
    }

    fn int_bits(&self, ty: Ty) -> Option<u32> {
        match self.types[ty.0 as usize] {
            TypeDef::Int(bits) => Some(bits),
            _ => None,
        }
    }

    /// An integer constant's width and value (the bits of that width).
    fn int_k(&self, v: V) -> Option<(u32, u64)> {
        let V::Const(i) = v else { return None };
        let (ty, Const::Int(x)) = &self.consts[i as usize] else {
            return None;
        };
        let bits = self.int_bits(*ty)?;
        Some((bits, *x as u64 & mask(bits)))
    }

    /// The bits of a 32-bit float that is a constant, given as one or as a
    /// cast of an integer constant.
    pub(crate) fn float_k(&self, v: V) -> Option<f32> {
        let (v, cast) = match v {
            V::Inst(i) => match self.insts[i as usize].op {
                Op::Cast(Cast::Bitcast, x) => (x, true),
                _ => return None,
            },
            _ => (v, false),
        };
        let V::Const(i) = v else { return None };
        match &self.consts[i as usize].1 {
            Const::Float(bits) if !cast => Some(f32::from_bits(*bits)),
            Const::Int(_) if cast => {
                let (bits, x) = self.int_k(v)?;
                (bits == 32).then_some(f32::from_bits(x as u32))
            }
            _ => None,
        }
    }

    /// For a float that is a number and not an infinity whatever the program
    /// reads: a power of two its magnitude does not pass.
    pub(crate) fn bounded(&self, v: V, depth: u32) -> Option<f32> {
        if let Some(k) = self.float_k(v) {
            return k.is_finite().then(|| k.abs().max(1e-30).log2().ceil());
        }
        let V::Inst(i) = v else { return None };
        let depth = depth.checked_sub(1)?;
        let of = |v: V| self.bounded(v, depth);
        // (A power that overflows, or might with rounding, is no bound.)
        let held = |b: f32| (b < 126.0).then_some(b);
        match &self.insts[i as usize].op {
            Op::Cast(Cast::UiToFp | Cast::SiToFp, _) => Some(32.0),
            Op::Cast(Cast::Bitcast, x) => match *x {
                V::Inst(j) => match self.insts[j as usize].op {
                    Op::Cast(Cast::Bitcast, y) if self.type_of(y) == self.type_of(v) => of(y),
                    _ => None,
                },
                _ => None,
            },
            Op::Bin(Bin::Mul, a, b) => held(of(*a)? + of(*b)?),
            Op::Bin(Bin::Add | Bin::Sub, a, b) => held(of(*a)?.max(of(*b)?) + 1.0),
            Op::Select(_, a, b) => Some(of(*a)?.max(of(*b)?)),
            Op::Call(_, args) => {
                let (_, code) = self.int_k(*args.first()?)?;
                match (code, &args[1..]) {
                    // Saturated, a fraction, a cosine or sine (of a number).
                    (7, [_]) => Some(0.0),
                    (6, [x]) => of(*x),
                    (22 | 12 | 13, [x]) => of(*x).map(|_| 0.0),
                    (26..=29, [x]) => held(of(*x)? + 1.0),
                    // Of two numbers; or one of them the other way round: the
                    // minimum (36) of a constant and a maximum of another.
                    (35 | 36, [a, b]) => match (of(*a), of(*b)) {
                        (Some(x), Some(y)) => Some(x.max(y)),
                        _ => {
                            let other = if code == 35 { 36 } else { 35 };
                            let (inner, k) = if self.float_k(*b).is_some() { (*a, *b) } else { (*b, *a) };
                            let k = self.float_k(k).and_then(|_| of(k))?;
                            let V::Inst(j) = inner else { return None };
                            let Op::Call(_, inner) = &self.insts[j as usize].op else { return None };
                            let (_, code) = self.int_k(*inner.first()?)?;
                            let low = inner[1..].iter().find(|x| self.float_k(**x).is_some())?;
                            (code == other).then_some(())?;
                            Some(k.max(of(*low)?))
                        }
                    },
                    (46, [a, b, c]) => held((of(*a)? + of(*b)?).max(of(*c)?) + 1.0),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The constant `x` of the integer type `ty`, kept sign-extended as
    /// [`Module::i32`] and [`Module::bool`] keep theirs.
    fn k(&mut self, ty: Ty, bits: u32, x: u64) -> V {
        self.int_const(ty, signed(bits, x & mask(bits)))
    }

    /// The value instruction `i` is known to have without it, if any: a
    /// constant or an earlier value. May instead give `i` simpler operands
    /// (`changed` says so).
    fn simplify(&mut self, i: u32, changed: &mut bool) -> Option<V> {
        let ty = self.insts[i as usize].ty;
        match self.insts[i as usize].op {
            Op::Bin(op, a, b) => {
                // Floats: `x + 0.0`, `x * 1.0` and the like are not `x` for
                // every `x` (a negative zero, a signalling NaN).
                let bits = self.int_bits(ty)?;
                let (ka, kb) = (self.int_k(a).map(|k| k.1), self.int_k(b).map(|k| k.1));
                let all = mask(bits);
                if let (Some(x), Some(y)) = (ka, kb) {
                    // A shift by the width or more and a division by zero
                    // have no defined result: left as they are.
                    let amount = u32::try_from(y).ok().filter(|&y| y < bits);
                    let r = match op {
                        Bin::Add => x.wrapping_add(y),
                        Bin::Sub => x.wrapping_sub(y),
                        Bin::Mul => x.wrapping_mul(y),
                        Bin::And => x & y,
                        Bin::Or => x | y,
                        Bin::Xor => x ^ y,
                        Bin::Shl => x << amount?,
                        Bin::LShr => x >> amount?,
                        Bin::AShr => (signed(bits, x) >> amount?) as u64,
                        Bin::UDiv if y != 0 => x / y,
                        Bin::URem if y != 0 => x % y,
                        _ => return None,
                    };
                    return Some(self.k(ty, bits, r));
                }
                match (op, ka, kb) {
                    (
                        Bin::Add | Bin::Sub | Bin::Or | Bin::Xor | Bin::Shl | Bin::LShr | Bin::AShr,
                        _,
                        Some(0),
                    ) => Some(a),
                    (Bin::Add | Bin::Or | Bin::Xor, Some(0), _) => Some(b),
                    (Bin::Mul | Bin::UDiv, _, Some(1)) => Some(a),
                    (Bin::Mul, Some(1), _) => Some(b),
                    (Bin::Mul | Bin::And, _, Some(0)) => Some(b),
                    (Bin::Mul | Bin::And, Some(0), _) => Some(a),
                    (Bin::And, _, Some(m)) if m == all => Some(a),
                    (Bin::And, Some(m), _) if m == all => Some(b),
                    (Bin::Or, _, Some(m)) if m == all => Some(b),
                    (Bin::Or, Some(m), _) if m == all => Some(a),
                    (Bin::And | Bin::Or, _, _) if a == b => Some(a),
                    _ => None,
                }
            }
            Op::Cmp(p, a, b) if p <= pred::TRUE => {
                // Two float constants compare one way (`v_mul_legacy` asks
                // whether its constant factor is zero).
                let (V::Const(x), V::Const(y)) = (a, b) else {
                    return None;
                };
                let (Const::Float(x), Const::Float(y)) =
                    (&self.consts[x as usize].1, &self.consts[y as usize].1)
                else {
                    return None;
                };
                let (x, y) = (f32::from_bits(*x), f32::from_bits(*y));
                let unordered = x.is_nan() || y.is_nan();
                // Bits 0-2 of a predicate: equal, greater, less; bit 3:
                // or unordered.
                let holds = if unordered {
                    p & 8 != 0
                } else {
                    (p & 1 != 0 && x == y) || (p & 2 != 0 && x > y) || (p & 4 != 0 && x < y)
                };
                Some(self.bool(holds))
            }
            Op::Cmp(p, a, b) => {
                if !(pred::EQ..=pred::SLE).contains(&p) {
                    return None;
                }
                let holds = |x: u64, y: u64, bits: u32| {
                    let (sx, sy) = (signed(bits, x), signed(bits, y));
                    match p {
                        pred::EQ => x == y,
                        pred::NE => x != y,
                        pred::IUGT => x > y,
                        pred::IUGE => x >= y,
                        pred::IULT => x < y,
                        pred::IULE => x <= y,
                        pred::SGT => sx > sy,
                        pred::SGE => sx >= sy,
                        pred::SLT => sx < sy,
                        _ => sx <= sy,
                    }
                };
                if let (Some((bits, x)), Some((_, y))) = (self.int_k(a), self.int_k(b)) {
                    return Some(self.bool(holds(x, y, bits)));
                }
                if a == b {
                    return Some(self.bool(holds(0, 0, 32)));
                }
                // A bit widened and tested again is the bit.
                if p == pred::NE
                    && self.int_k(b).is_some_and(|k| k.1 == 0)
                    && let V::Inst(z) = a
                    && let Op::Cast(Cast::ZExt, x) = self.insts[z as usize].op
                    && self.type_of(x) == ty
                {
                    return Some(x);
                }
                None
            }
            Op::Select(c, mut t, mut f) => {
                if let Some((_, c)) = self.int_k(c) {
                    return Some(if c != 0 { t } else { f });
                }
                // Under the same condition an inner select is one of its
                // operands (two guarded writes of one register in a row).
                let mut inner = false;
                while let V::Inst(x) = t
                    && let Op::Select(c2, t2, _) = self.insts[x as usize].op
                    && c2 == c
                {
                    (t, inner) = (t2, true);
                }
                while let V::Inst(x) = f
                    && let Op::Select(c2, _, f2) = self.insts[x as usize].op
                    && c2 == c
                {
                    (f, inner) = (f2, true);
                }
                if t == f {
                    return Some(t);
                }
                if self.int_bits(ty) == Some(1)
                    && self.int_k(t).is_some_and(|k| k.1 == 1)
                    && self.int_k(f).is_some_and(|k| k.1 == 0)
                {
                    return Some(c);
                }
                if inner {
                    self.insts[i as usize].op = Op::Select(c, t, f);
                    *changed = true;
                }
                None
            }
            Op::Cast(op, x) => {
                let from = self.type_of(x);
                let through = match x {
                    V::Inst(y) => match self.insts[y as usize].op {
                        Op::Cast(op2, z) => Some((op2, z)),
                        _ => None,
                    },
                    _ => None,
                };
                match op {
                    Cast::Bitcast => {
                        if from == ty {
                            return Some(x);
                        }
                        // There and back: the bits are the same.
                        if let Some((Cast::Bitcast, z)) = through
                            && self.type_of(z) == ty
                        {
                            return Some(z);
                        }
                        let V::Const(c) = x else { return None };
                        let to_float = matches!(self.types[ty.0 as usize], TypeDef::Float);
                        match self.consts[c as usize].1 {
                            Const::Int(bits) if to_float && self.int_bits(from) == Some(32) => {
                                Some(self.f32(bits as u32))
                            }
                            Const::Float(bits) if self.int_bits(ty) == Some(32) => {
                                Some(self.int_const(ty, i64::from(bits as i32)))
                            }
                            _ => None,
                        }
                    }
                    Cast::ZExt | Cast::SExt | Cast::Trunc => {
                        let to = self.int_bits(ty)?;
                        if let Some((bits, k)) = self.int_k(x) {
                            let k = if op == Cast::SExt {
                                signed(bits, k) as u64
                            } else {
                                k
                            };
                            return Some(self.k(ty, to, k));
                        }
                        // Widened and narrowed again.
                        if op == Cast::Trunc
                            && let Some((Cast::ZExt | Cast::SExt, z)) = through
                            && self.type_of(z) == ty
                        {
                            return Some(z);
                        }
                        None
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// What kind of instruction `i` is for merging.
    fn class(&self, effects: &[Effect], i: u32) -> Effect {
        match &self.insts[i as usize].op {
            Op::Bin(..)
            | Op::Cast(..)
            | Op::Cmp(..)
            | Op::Select(..)
            | Op::Extract(..)
            | Op::Gep(..) => Effect::Pure,
            Op::Load(p) => {
                // A constant table reads the same whatever is stored.
                let base = match *p {
                    V::Inst(g) => match &self.insts[g as usize].op {
                        Op::Gep(_, base, _) => *base,
                        _ => *p,
                    },
                    _ => *p,
                };
                match base {
                    V::Global(g) if self.globals[g as usize].init.is_some() => Effect::Pure,
                    _ => Effect::Reads,
                }
            }
            Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => Effect::Writes,
            Op::Phi(_) => Effect::Lanes,
            Op::Call(f, _) => effects[*f as usize],
        }
    }

    /// Whether the program holds a store to a buffer or an atomic (texture
    /// stores change no buffer).
    fn stores_to_buffers(&self) -> bool {
        self.blocks.iter().flat_map(|blk| &blk.body).any(|&i| {
            let Op::Call(f, _) = &self.insts[i as usize].op else {
                return false;
            };
            let name = self.funcs[*f as usize].name.as_str();
            let name = name.strip_prefix("dx.op.").unwrap_or(name);
            name.starts_with("bufferStore") || name.starts_with("rawBufferStore") || name.starts_with("atomic")
        })
    }

    /// [`FIXED`]: whether `i` reads a buffer the program cannot change:
    /// any buffer read where the program stores to none (`every`), else a
    /// read of one of the host's own tables, which no view of the title's
    /// lies in.
    fn fixed_read(&self, i: u32, every: bool) -> bool {
        let call = |v: V, name: &str| -> Option<&[V]> {
            let V::Inst(a) = v else { return None };
            let Op::Call(f, args) = &self.insts[a as usize].op else {
                return None;
            };
            (self.funcs[*f as usize].name == name).then_some(&args[..])
        };
        let Op::Call(f, args) = &self.insts[i as usize].op else {
            return false;
        };
        let name = self.funcs[*f as usize].name.as_str();
        let name = name.strip_prefix("dx.op.").unwrap_or(name);
        if !(name.starts_with("rawBufferLoad") || name.starts_with("bufferLoad")) {
            return false;
        }
        if every {
            return true;
        }
        // The handle's binding: (first, last, space, class), class 0 an SRV.
        let binding = || -> Option<bool> {
            let annotated = call(*args.get(1)?, "dx.op.annotateHandle")?;
            let made = call(*annotated.get(1)?, "dx.op.createHandleFromBinding")?;
            let V::Const(bind) = *made.get(1)? else {
                return None;
            };
            let Const::Aggregate(fields) = &self.consts[bind as usize].1 else {
                return None;
            };
            let field = |n: usize| match self.consts[*fields.get(n)? as usize].1 {
                Const::Int(x) => Some(x as u64 & 0xffff_ffff),
                _ => None,
            };
            let tables = [SLOT_TABLES, SLOT_SHIFTS, SLOT_STRIDES].map(u64::from);
            Some(tables.contains(&field(0)?) && field(2)? == u64::from(ROOT_CBV_SPACE) && field(3)? == 0)
        };
        binding().unwrap_or(false)
    }

    fn key(&self, i: u32) -> Option<Key> {
        let inst = &self.insts[i as usize];
        Some(match &inst.op {
            Op::Bin(op, a, b) => {
                // Integer sums, products and bit operations whichever way
                // round; float ones as written (which NaN an operation of
                // two NaNs gives is the hardware's choice by operand).
                let commutes = matches!(op, Bin::Add | Bin::Mul | Bin::And | Bin::Or | Bin::Xor)
                    && self.int_bits(inst.ty).is_some();
                let (a, b) = if commutes && b < a {
                    (*b, *a)
                } else {
                    (*a, *b)
                };
                Key::Bin(*op as u8, a, b)
            }
            Op::Cast(op, v) => Key::Cast(*op as u8, inst.ty, *v),
            Op::Cmp(p, a, b) => Key::Cmp(*p, *a, *b),
            Op::Select(c, t, f) => Key::Select(*c, *t, *f),
            Op::Extract(a, n) => Key::Extract(*a, *n),
            Op::Call(f, args) => Key::Call(*f, args.clone()),
            Op::Gep(ty, p, idx) => Key::Gep(*ty, *p, idx.clone()),
            Op::Load(p) => Key::Load(*p),
            _ => return None,
        })
    }

    /// [`FOLD`], [`REUSE`], [`FACTS`], [`LOADS`] and [`FIXED`]: one walk over the
    /// dominator tree. Returns whether anything changed.
    /// Per instruction: how the handles `createHandleFromHeap` makes with it as their index
    /// take it, [`UNIFORM_INDEX`] and [`NON_UNIFORM_INDEX`] (0: none does).
    ///
    /// A buffer's size query gets a handle of its own with a non-uniform index on an RX 9000
    /// host (the lowering's `size_handle`: AMD's `amdxc64` crashes, null read at 0x8, when a
    /// `getDimensions` shares a uniform heap handle with the buffer's loads). Its index is
    /// computed apart from the loads' handle's, the same way: one value for both, after a merge
    /// of the two, crashes the same compiler again (upstream larp 1759379 and c17045a, GPL-3.0:
    /// 22 compute programs of the title on an RX 9070 XT). [`Self::merge`] keeps two such
    /// indices apart, and merges the later ones of each kind with the first of that kind.
    fn heap_index_kinds(&self) -> Vec<u8> {
        let mut kinds = vec![0u8; self.insts.len()];
        for inst in &self.insts {
            let Op::Call(f, args) = &inst.op else { continue };
            if !self.funcs[*f as usize].name.starts_with("dx.op.createHandleFromHeap") {
                continue;
            }
            // (opcode, index, samplerHeap, nonUniformIndex)
            let (Some(&V::Inst(index)), Some(&flag)) = (args.get(1), args.get(3)) else {
                continue;
            };
            kinds[index as usize] |= match self.int_k(flag) {
                Some((_, 0)) => UNIFORM_INDEX,
                _ => NON_UNIFORM_INDEX,
            };
        }
        kinds
    }

    fn merge(&mut self, passes: u32) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let mut index_kinds = self.heap_index_kinds();
        // Two values that index handles of different kinds stay two (see
        // `heap_index_kinds`); a merge makes the kept one index both kinds.
        let kinds_apart = |kinds: &[u8], i: u32, first: V| {
            let V::Inst(f) = first else { return false };
            let (a, b) = (kinds[i as usize], kinds[f as usize]);
            a != 0 && b != 0 && a != b
        };
        // A value kept apart from the first of its key (by kind) is the first of its own kind
        // for that key: later equal values of that kind merge into it. One map for `known`
        // (undone as the walk leaves a block, like `known`), one for the block's reads and one
        // for its joins (both cleared with theirs).
        let mut alt_known: HashMap<(u32, u8), u32> = HashMap::new();
        let mut alt_read: HashMap<(u32, u8), u32> = HashMap::new();
        let effects = self.effects();
        let tree = self.dominator_tree();
        let fixed = (passes & FIXED != 0).then(|| !self.stores_to_buffers());
        let mut repl: Vec<Option<V>> = vec![None; self.insts.len()];
        let mut changed = false;
        // Joins of one value: until none is left (one gone can leave
        // another with one value).
        if passes & FOLD != 0 {
            let mut again = true;
            while again {
                again = false;
                for &b in &tree.order {
                    for &p in &self.blocks[b].phis {
                        if repl[p as usize].is_some() {
                            continue;
                        }
                        let Op::Phi(incoming) = &self.insts[p as usize].op else {
                            continue;
                        };
                        let mut one = None;
                        let mut same = true;
                        for &(v, _) in incoming {
                            let v = resolve(&repl, v);
                            if v == V::Inst(p) {
                                continue;
                            }
                            match one {
                                None => one = Some(v),
                                Some(o) if o == v => {}
                                Some(_) => same = false,
                            }
                        }
                        if let (true, Some(v)) = (same, one) {
                            repl[p as usize] = Some(v);
                            again = true;
                            changed = true;
                        }
                    }
                }
            }
        }
        // The values every path to the block being walked has computed
        // (those of the blocks above it in the tree, and its own so far).
        let mut known: HashMap<Key, V> = HashMap::new();
        // The reads of the block being walked since its last store.
        let mut read: HashMap<Key, V> = HashMap::new();
        let mut facts = Facts::default();
        let (yes, no) = (self.bool(true), self.bool(false));
        enum Step {
            Enter(usize),
            Leave(Vec<Key>, Learned, Vec<(u32, u8)>),
        }
        let mut steps = vec![Step::Enter(0)];
        while let Some(step) = steps.pop() {
            let b = match step {
                Step::Enter(b) => b,
                Step::Leave(keys, learned, alts) => {
                    for k in keys {
                        known.remove(&k);
                    }
                    for k in alts {
                        alt_known.remove(&k);
                    }
                    for v in learned.bits {
                        facts.bits.remove(&v);
                    }
                    for k in learned.compares {
                        facts.compares.remove(&k);
                    }
                    continue;
                }
            };
            let mut added = Vec::new();
            let mut alt_added = Vec::new();
            // Reached from one block alone, by one side of its branch: the
            // condition is that side's, here and in every block below.
            let mut learned = Learned::default();
            if passes & FACTS != 0
                && let [p] = tree.preds[b][..]
                && let Some(Term::CondBr(c, t, f)) = self.blocks[p].term
                && t != f
            {
                self.learn(resolve(&repl, c), b == t, &mut facts, &mut learned, 8);
            }
            let known_bit = |facts: &Facts, v: V| match facts.bits.get(&v) {
                Some(true) => yes,
                Some(false) => no,
                None => v,
            };
            read.clear();
            alt_read.clear();
            // Two joins of the same values from the same blocks are one.
            if passes & REUSE != 0 && self.blocks[b].phis.len() > 1 {
                let mut joins: HashMap<Vec<(usize, V)>, V> = HashMap::new();
                let mut alt_joins: HashMap<(u32, u8), u32> = HashMap::new();
                for &p in &self.blocks[b].phis {
                    if repl[p as usize].is_some() {
                        continue;
                    }
                    let ty = self.insts[p as usize].ty;
                    let Op::Phi(incoming) = &self.insts[p as usize].op else {
                        continue;
                    };
                    let mut key: Vec<(usize, V)> = incoming
                        .iter()
                        .map(|&(v, from)| (from, resolve(&repl, v)))
                        .collect();
                    key.sort();
                    // The type too: an undefined value of one type is not
                    // that of another.
                    key.push((ty.0 as usize, V::Global(u32::MAX)));
                    match joins.get(&key) {
                        Some(&first) if !kinds_apart(&index_kinds, p, first) => {
                            if let V::Inst(f) = first {
                                index_kinds[f as usize] |= index_kinds[p as usize];
                            }
                            repl[p as usize] = Some(first);
                            changed = true;
                        }
                        Some(&first) => {
                            // Apart by kind: the first of this kind, if any.
                            let V::Inst(f) = first else { unreachable!() };
                            let slot = (f, index_kinds[p as usize]);
                            match alt_joins.get(&slot) {
                                Some(&r) => {
                                    repl[p as usize] = Some(V::Inst(r));
                                    changed = true;
                                }
                                None => {
                                    alt_joins.insert(slot, p);
                                }
                            }
                        }
                        None => {
                            joins.insert(key, V::Inst(p));
                        }
                    }
                }
            }
            let body = std::mem::take(&mut self.blocks[b].body);
            let mut kept = Vec::with_capacity(body.len());
            for i in body {
                map_operands(&mut self.insts[i as usize].op, |v| {
                    let v = resolve(&repl, v);
                    let bit = known_bit(&facts, v);
                    changed |= bit != v;
                    bit
                });
                if let Op::Cmp(p, x, y) = self.insts[i as usize].op
                    && let Some(&holds) = facts.compares.get(&(p, x, y))
                {
                    repl[i as usize] = Some(if holds { yes } else { no });
                    changed = true;
                    continue;
                }
                if passes & FOLD != 0
                    && let Some(v) = self.simplify(i, &mut changed)
                {
                    repl[i as usize] = Some(v);
                    changed = true;
                    continue;
                }
                let class = self.class(&effects, i);
                let unchanging = match class {
                    Effect::Pure => passes & REUSE != 0,
                    Effect::Reads => fixed.is_some_and(|every| self.fixed_read(i, every)),
                    _ => false,
                };
                if unchanging && let Some(key) = self.key(i) {
                    match known.get(&key) {
                        Some(&first) if !kinds_apart(&index_kinds, i, first) => {
                            if let V::Inst(f) = first {
                                index_kinds[f as usize] |= index_kinds[i as usize];
                            }
                            repl[i as usize] = Some(first);
                            changed = true;
                            continue;
                        }
                        Some(&first) => {
                            // Apart by kind: the first of this kind, if any.
                            let V::Inst(f) = first else { unreachable!() };
                            let slot = (f, index_kinds[i as usize]);
                            if let Some(&r) = alt_known.get(&slot) {
                                repl[i as usize] = Some(V::Inst(r));
                                changed = true;
                                continue;
                            }
                            alt_known.insert(slot, i);
                            alt_added.push(slot);
                        }
                        None => {
                            known.insert(key.clone(), V::Inst(i));
                            added.push(key);
                        }
                    }
                }
                // Reads of memory, and wave operations (the same lanes run
                // the whole block): the block's own earlier one.
                if passes & LOADS != 0
                    && matches!(class, Effect::Reads | Effect::Lanes)
                    && let Some(key) = self.key(i)
                {
                    match read.get(&key) {
                        Some(&first) if !kinds_apart(&index_kinds, i, first) => {
                            if let V::Inst(f) = first {
                                index_kinds[f as usize] |= index_kinds[i as usize];
                            }
                            repl[i as usize] = Some(first);
                            changed = true;
                            continue;
                        }
                        Some(&first) => {
                            // Apart by kind: the first of this kind, if any.
                            let V::Inst(f) = first else { unreachable!() };
                            let slot = (f, index_kinds[i as usize]);
                            if let Some(&r) = alt_read.get(&slot) {
                                repl[i as usize] = Some(V::Inst(r));
                                changed = true;
                                continue;
                            }
                            alt_read.insert(slot, i);
                        }
                        None => {
                            read.insert(key, V::Inst(i));
                        }
                    }
                }
                if class == Effect::Writes {
                    read.clear();
                    alt_read.clear();
                }
                kept.push(i);
            }
            self.blocks[b].body = kept;
            if let Some(Term::CondBr(c, t, f)) = self.blocks[b].term {
                let c = known_bit(&facts, resolve(&repl, c));
                self.blocks[b].term = Some(Term::CondBr(c, t, f));
            }
            steps.push(Step::Leave(added, learned, alt_added));
            for &c in tree.children[b].iter().rev() {
                steps.push(Step::Enter(c));
            }
        }
        if !changed {
            return false;
        }
        // Everything that read a replaced value reads its replacement
        // (joins read values from blocks walked after them).
        for blk in &mut self.blocks {
            blk.phis.retain(|&p| repl[p as usize].is_none());
            if let Some(Term::CondBr(c, t, f)) = blk.term {
                blk.term = Some(Term::CondBr(resolve(&repl, c), t, f));
            }
        }
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for blk in blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                map_operands(&mut insts[i as usize].op, |v| resolve(&repl, v));
            }
        }
        true
    }

    /// [`FOLD`]: a branch on a constant goes one way. The side not taken
    /// loses the branching block's values at its joins, and so do the joins
    /// of blocks that nothing reaches any more. Returns whether a branch
    /// changed.
    fn prune(&mut self) -> bool {
        let mut changed = false;
        for b in 0..self.blocks.len() {
            let Some(Term::CondBr(c, t, f)) = self.blocks[b].term else {
                continue;
            };
            // Both sides one block: two edges into it, left as they are.
            if t == f {
                continue;
            }
            let Some((_, k)) = self.int_k(c) else {
                continue;
            };
            let (taken, not) = if k != 0 { (t, f) } else { (f, t) };
            self.blocks[b].term = Some(Term::Br(taken));
            changed = true;
            for n in 0..self.blocks[not].phis.len() {
                let p = self.blocks[not].phis[n];
                if let Op::Phi(incoming) = &mut self.insts[p as usize].op {
                    incoming.retain(|&(_, from)| from != b);
                }
            }
        }
        if !changed {
            return false;
        }
        let reached = self.reached();
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for (_, blk) in blocks.iter().enumerate().filter(|(b, _)| reached[*b]) {
            for &p in &blk.phis {
                if let Op::Phi(incoming) = &mut insts[p as usize].op {
                    incoming.retain(|&(_, from)| reached[from]);
                }
            }
        }
        true
    }

    /// Whether instruction `i` must stay whatever reads it.
    fn has_effect(&self, effects: &[Effect], i: u32) -> bool {
        match &self.insts[i as usize].op {
            Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => true,
            Op::Call(f, _) => effects[*f as usize] == Effect::Writes,
            _ => false,
        }
    }

    /// [`DEAD`]: keeps the instructions with an effect, the branch
    /// conditions, and what they read, transitively; the rest leave their
    /// blocks. Blocks no branch reaches are emptied (they are not written).
    fn drop_dead(&mut self) {
        let effects = self.effects();
        let reached = self.reached();
        let mut live = vec![false; self.insts.len()];
        let mut work: Vec<u32> = Vec::new();
        let mark = |live: &mut [bool], work: &mut Vec<u32>, v: V| {
            if let V::Inst(i) = v
                && !live[i as usize]
            {
                live[i as usize] = true;
                work.push(i);
            }
        };
        for (b, blk) in self.blocks.iter().enumerate() {
            if !reached[b] {
                continue;
            }
            for &i in &blk.body {
                if self.has_effect(&effects, i) {
                    mark(&mut live, &mut work, V::Inst(i));
                }
            }
            if let Some(Term::CondBr(c, ..)) = blk.term {
                mark(&mut live, &mut work, c);
            }
        }
        while let Some(i) = work.pop() {
            for_each_operand(&self.insts[i as usize].op, |v| {
                mark(&mut live, &mut work, v)
            });
        }
        for (b, blk) in self.blocks.iter_mut().enumerate() {
            if reached[b] {
                blk.body.retain(|&i| live[i as usize]);
                blk.phis.retain(|&i| live[i as usize]);
            } else {
                blk.body.clear();
                blk.phis.clear();
            }
        }
        self.drop_unused_functions();
        self.drop_unused_tables();
    }

    /// See [`Usage`]: over the blocks reached from the entry.
    pub(crate) fn usage(&self) -> Usage {
        let mut u = Usage::default();
        let reached = self.reached();
        let wide = |ty: Ty| self.types[ty.0 as usize] == TypeDef::Int(64);
        // The first field of a handle's annotation: its kind, with the UAV
        // bit; the second: the component type and count.
        let annotation = |h: V| -> Option<(i64, i64)> {
            let V::Inst(a) = h else { return None };
            let Op::Call(f, args) = &self.insts[a as usize].op else {
                return None;
            };
            if self.funcs[*f as usize].name != "dx.op.annotateHandle" {
                return None;
            }
            let V::Const(props) = *args.get(2)? else {
                return None;
            };
            let Const::Aggregate(fields) = &self.consts[props as usize].1 else {
                return None;
            };
            match (
                &self.consts[fields[0] as usize].1,
                &self.consts[fields[1] as usize].1,
            ) {
                (Const::Int(kind), Const::Int(components)) => Some((*kind, *components)),
                _ => None,
            }
        };
        for (_, blk) in self.blocks.iter().enumerate().filter(|(b, _)| reached[*b]) {
            for &i in blk.phis.iter().chain(&blk.body) {
                let inst = &self.insts[i as usize];
                u.int64 |= wide(inst.ty);
                u.half |= self.types[inst.ty.0 as usize] == TypeDef::Half;
                for_each_operand(&inst.op, |v| u.int64 |= wide(self.type_of(v)));
                let Op::Call(f, args) = &inst.op else {
                    continue;
                };
                let name = self.funcs[*f as usize].name.as_str();
                let name = name.strip_prefix("dx.op.").unwrap_or(name);
                if name.starts_with("wave") || name.starts_with("quad") {
                    u.wave_ops = true;
                } else if name == "createHandleFromHeap" {
                    match args.get(2).and_then(|&s| self.int_k(s)) {
                        Some((_, 0)) => u.heap_views = true,
                        _ => u.heap_samplers = true,
                    }
                } else if name.starts_with("atomic") && name.ends_with(".i64") {
                    u.atomic64 = true;
                } else if name.starts_with("textureLoad") || name.starts_with("bufferLoad") {
                    u.typed_uav_loads |= args.get(1).and_then(|&h| annotation(h)).is_none_or(
                        |(kind, components)| kind & 0x1000 != 0 && components >> 8 & 0xff > 1,
                    );
                }
            }
        }
        u
    }

    /// A constant table no remaining load reads leaves the module (the
    /// validator refuses an internal declaration nothing uses). Shared
    /// memory stays declared whether it is read or not.
    fn drop_unused_tables(&mut self) {
        let mut used: Vec<bool> = self.globals.iter().map(|g| g.init.is_none()).collect();
        if used.iter().all(|&u| u) {
            return;
        }
        for blk in &self.blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Global(g) = v {
                        used[g as usize] = true;
                    }
                });
            }
        }
        for md in &self.mds {
            if let MdDef::Value(_, V::Global(g)) = md {
                used[*g as usize] = true;
            }
        }
        if used.iter().all(|&u| u) {
            return;
        }
        let mut new = vec![u32::MAX; used.len()];
        for (next, (old, _)) in used.iter().enumerate().filter(|u| *u.1).enumerate() {
            new[old] = next as u32;
        }
        let mut old = 0;
        self.globals.retain(|_| {
            old += 1;
            used[old - 1]
        });
        let renumber = |v: V| match v {
            V::Global(g) if used[g as usize] => V::Global(new[g as usize]),
            v => v,
        };
        for inst in &mut self.insts {
            map_operands(&mut inst.op, renumber);
        }
        for md in &mut self.mds {
            if let MdDef::Value(_, v) = md {
                *v = renumber(*v);
            }
        }
    }

    /// Declarations no remaining call names leave the module (the validator
    /// refuses an external function nothing uses); the others keep their
    /// order, so `main` stays function 0.
    fn drop_unused_functions(&mut self) {
        let mut used: Vec<bool> = self.funcs.iter().map(|f| f.body).collect();
        for blk in &self.blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                if let Op::Call(f, _) = self.insts[i as usize].op {
                    used[f as usize] = true;
                }
            }
        }
        for md in &self.mds {
            if let MdDef::Value(_, V::Func(f)) = md {
                used[*f as usize] = true;
            }
        }
        if used.iter().all(|&u| u) {
            return;
        }
        let mut new = vec![u32::MAX; used.len()];
        for (next, (old, _)) in used.iter().enumerate().filter(|u| *u.1).enumerate() {
            new[old] = next as u32;
        }
        let mut old = 0;
        self.funcs.retain(|_| {
            old += 1;
            used[old - 1]
        });
        self.func_ids = self
            .funcs
            .iter()
            .enumerate()
            .map(|(i, f)| (f.name.clone(), i as u32))
            .collect();
        // Instructions that left their block keep a stale number: nothing
        // reads them again.
        for inst in &mut self.insts {
            if let Op::Call(f, _) = &mut inst.op
                && used[*f as usize]
            {
                *f = new[*f as usize];
            }
        }
        for md in &mut self.mds {
            if let MdDef::Value(_, V::Func(f)) = md {
                *f = new[*f as usize];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A decoded byte as `lower` writes it, or with one detail off.
    #[derive(Clone, Copy)]
    struct Byte {
        mask: u32,
        /// The mask is the `and`'s first operand.
        mask_first: bool,
        cast: Cast,
        /// The width of the masked integer.
        bits: u32,
        name: &'static str,
        opcode: u32,
        coefficient: u32,
        add: u32,
    }

    const BYTE: Byte = Byte {
        mask: 255,
        mask_first: false,
        cast: Cast::UiToFp,
        bits: 32,
        name: "dx.op.tertiary.f32",
        opcode: 46,
        coefficient: 0x3c00_8081,
        add: 0xbf80_0000,
    };

    /// A whole number plus one half, or with one detail off.
    #[derive(Clone, Copy)]
    struct Half {
        cast: Cast,
        bits: u32,
        half: u32,
        /// The half is the sum's first operand.
        half_first: bool,
    }

    const HALF: Half = Half { cast: Cast::UiToFp, bits: 32, half: 0x3f00_0000, half_first: true };

    /// Where the compared factor comes from.
    #[derive(Clone, Copy)]
    enum Proof {
        Byte(Byte),
        Half(Half),
        /// A float the program reads, about which nothing is known.
        Plain,
    }

    /// A product's guard as `legacy_mul` writes it, or with one detail off.
    #[derive(Clone, Copy)]
    struct Guard {
        pred: u8,
        /// The bits of the zero compared with, and of the zero selected.
        compared: u32,
        selected: u32,
        /// The select's values the other way round.
        inverted: bool,
        /// The compared factor is the product's second.
        second: bool,
        /// Another value of the same kind is compared, not the factor.
        unrelated: bool,
    }

    const GUARD: Guard =
        Guard { pred: pred::OEQ, compared: 0, selected: 0, inverted: false, second: false, unrelated: false };

    struct Fixture {
        m: Module,
        entry: usize,
        f32t: Ty,
        /// The next input's number.
        next: u32,
    }

    impl Fixture {
        fn new() -> Self {
            let mut m = Module::default();
            let entry = m.new_block();
            let f32t = m.float();
            Fixture { m, entry, f32t, next: 0 }
        }

        fn declare(&mut self, name: &str, ret: Ty, params: Vec<Ty>, attr: Attr) -> V {
            let fty = self.m.func_ty(ret, params);
            self.m.ptr(fty);
            self.m.function(name, fty, Some(attr), false)
        }

        /// A value of type `ty` the program reads: each a different one.
        fn input(&mut self, block: usize, ty: Ty) -> V {
            let i32t = self.m.int(32);
            let f = self.declare(&format!("input.{}", ty.0), ty, vec![i32t], Attr::ReadOnly);
            let n = self.m.i32(self.next);
            self.next += 1;
            self.m.call(block, f, vec![n])
        }

        /// A call with an effect that reads `v`.
        fn sink(&mut self, block: usize, v: V) {
            let ty = self.m.type_of(v);
            let void = self.m.void();
            let f = self.declare(&format!("sink.{}", ty.0), void, vec![ty], Attr::NoUnwind);
            self.m.call(block, f, vec![v]);
        }

        /// (the integer input, the decoded byte)
        fn byte(&mut self, block: usize, d: Byte) -> (V, V) {
            let int = self.m.int(d.bits);
            let input = self.input(block, int);
            let mask = self.m.int_const(int, i64::from(d.mask));
            let (p, q) = if d.mask_first { (mask, input) } else { (input, mask) };
            let u = self.m.bin(block, Bin::And, p, q);
            let f32t = self.f32t;
            let f = self.m.cast(block, d.cast, u, f32t);
            let i32t = self.m.int(32);
            let fmad = self.declare(d.name, f32t, vec![i32t, f32t, f32t, f32t], Attr::ReadNone);
            let (code, k, c) = (self.m.i32(d.opcode), self.m.f32(d.coefficient), self.m.f32(d.add));
            (input, self.m.call(block, fmad, vec![code, k, f, c]))
        }

        /// (the integer input, the number plus a half)
        fn half(&mut self, block: usize, d: Half) -> (V, V) {
            let int = self.m.int(d.bits);
            let input = self.input(block, int);
            let f32t = self.f32t;
            let f = self.m.cast(block, d.cast, input, f32t);
            let h = self.m.f32(d.half);
            let x = if d.half_first {
                self.m.bin(block, Bin::Add, h, f)
            } else {
                self.m.bin(block, Bin::Add, f, h)
            };
            (input, x)
        }

        fn proof(&mut self, block: usize, p: Proof) -> (V, V) {
            match p {
                Proof::Byte(d) => self.byte(block, d),
                Proof::Half(d) => self.half(block, d),
                Proof::Plain => {
                    let t = self.f32t;
                    let x = self.input(block, t);
                    (x, x)
                }
            }
        }

        /// `x` times `other` and its guard: [product, comparison, select].
        fn guard(&mut self, block: usize, x: V, other: V, g: Guard, unrelated: V) -> [V; 3] {
            let (a, b) = if g.second { (other, x) } else { (x, other) };
            let p = self.m.bin(block, Bin::Mul, a, b);
            let compared = if g.unrelated { unrelated } else { x };
            let k = self.m.f32(g.compared);
            let z = self.m.cmp(block, g.pred, compared, k);
            let zero = self.m.f32(g.selected);
            let r = if g.inverted {
                self.m.select(block, z, p, zero)
            } else {
                self.m.select(block, z, zero, p)
            };
            [p, z, r]
        }
    }

    /// One guarded product, its result kept: the fixture, the compared
    /// factor's input, the other factor and [product, comparison, select].
    fn case(proof: Proof, g: Guard) -> (Fixture, V, V, [V; 3]) {
        let mut s = Fixture::new();
        let entry = s.entry;
        let (input, x) = s.proof(entry, proof);
        let t = s.f32t;
        let other = s.input(entry, t);
        let (_, unrelated) = s.proof(entry, proof);
        let guarded = s.guard(entry, x, other, g, unrelated);
        s.sink(entry, guarded[2]);
        s.m.terminate(entry, Term::Ret);
        (s, input, other, guarded)
    }

    /// What the calls with an effect read, in block order.
    fn sunk(m: &Module) -> Vec<V> {
        let reached = m.reached();
        m.blocks
            .iter()
            .enumerate()
            .filter(|(b, _)| reached[*b])
            .flat_map(|(_, blk)| &blk.body)
            .filter_map(|&i| match &m.insts[i as usize].op {
                Op::Call(f, args) if m.funcs[*f as usize].name.starts_with("sink.") => Some(args[0]),
                _ => None,
            })
            .collect()
    }

    /// The instructions left in the blocks reached.
    fn live(m: &Module) -> Vec<V> {
        let reached = m.reached();
        m.blocks
            .iter()
            .enumerate()
            .filter(|(b, _)| reached[*b])
            .flat_map(|(_, blk)| blk.phis.iter().chain(&blk.body))
            .map(|&i| V::Inst(i))
            .collect()
    }

    /// The bits of `v` for the inputs in `env`, an FMad with one rounding
    /// (`fused`) or two.
    fn eval(m: &Module, v: V, env: &HashMap<V, u32>, fused: bool) -> u32 {
        if let Some(&x) = env.get(&v) {
            return x;
        }
        let e = |v: V| eval(m, v, env, fused);
        let f = |v: V| f32::from_bits(eval(m, v, env, fused));
        match v {
            V::Const(i) => match &m.consts[i as usize].1 {
                Const::Int(x) => *x as u32,
                Const::Float(bits) => *bits,
                c => panic!("{c:?}"),
            },
            V::Inst(i) => {
                let inst = &m.insts[i as usize];
                let float = m.is_f32(inst.ty);
                match &inst.op {
                    Op::Bin(Bin::Mul, a, b) if float => (f(*a) * f(*b)).to_bits(),
                    Op::Bin(Bin::Add, a, b) if float => (f(*a) + f(*b)).to_bits(),
                    Op::Bin(Bin::And, a, b) => e(*a) & e(*b),
                    Op::Cast(Cast::UiToFp, x) => (e(*x) as f32).to_bits(),
                    Op::Cmp(pred::OEQ, a, b) => u32::from(f(*a) == f(*b)),
                    Op::Select(c, t, x) => {
                        if e(*c) & 1 != 0 {
                            e(*t)
                        } else {
                            e(*x)
                        }
                    }
                    // (the FMad: every other call is an input)
                    Op::Call(_, args) => {
                        let (a, b, c) = (f(args[1]), f(args[2]), f(args[3]));
                        (if fused { a.mul_add(b, c) } else { a * b + c }).to_bits()
                    }
                    op => panic!("{op:?}"),
                }
            }
            v => panic!("{v:?}"),
        }
    }

    /// The other factor: zeros of both signs, denormals, normals,
    /// infinities and NaNs of several encodings.
    const OTHERS: [u32; 16] = [
        0,
        0x8000_0000,
        1,
        0x8000_0001,
        0x007f_ffff,
        0x0080_0000,
        0x3f80_0000,
        0xbf80_0000,
        0x7f7f_ffff,
        0x7f80_0000,
        0xff80_0000,
        0x7fc0_0000,
        0x7f80_0001,
        0xffc0_0001,
        0x7fff_ffff,
        0xffff_ffff,
    ];

    fn step(x: u32) -> u32 {
        x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)
    }

    /// The edges of the conversion to binary32.
    const WHOLE: [u32; 10] =
        [0, 1, (1 << 23) - 1, 1 << 23, (1 << 24) - 1, 1 << 24, (1 << 24) + 1, 0x7fff_ffff, 0x8000_0000, u32::MAX];

    /// Inputs for each proof: every byte, with and without bits above it;
    /// the edges of the conversion and a deterministic spread.
    fn inputs(proof: Proof) -> Vec<u32> {
        match proof {
            Proof::Byte(_) => (0..=255u32).flat_map(|n| [n, n | 0xffff_ff00, n | 0x0001_2300]).collect(),
            _ => {
                let mut all = WHOLE.to_vec();
                let mut x = 0x2dc3_64dfu32;
                for _ in 0..512 {
                    x = step(x);
                    all.push(x);
                }
                all
            }
        }
    }

    #[test]
    fn decoded_bytes_are_normal_and_never_zero() {
        let k = f32::from_bits(0x3c00_8081);
        // As DXC prints the binary32 constant: in double precision.
        assert_eq!(f64::from(k).to_bits(), 0x3F80_1010_2000_0000);
        assert_eq!((-1.0f32).to_bits(), 0xbf80_0000);
        let mut least = f32::MAX;
        for n in 0..=255u32 {
            let f = n as f32;
            assert_eq!(f as u32, n);
            for x in [k.mul_add(f, -1.0), k * f - 1.0] {
                assert!(x.is_finite() && x.is_normal() && x != 0.0, "{n}: {x:e}");
                least = least.min(x.abs());
            }
        }
        assert!(least > 0.0039 && least < 0.004, "{least:e}");
        // The two nearest zero, either side of it.
        for (n, low, high) in [(127.0f32, -0.004f32, -0.0039f32), (128.0, 0.0039, 0.004)] {
            for x in [k.mul_add(n, -1.0), k * n - 1.0] {
                assert!(x > low && x < high && x.is_normal(), "{n}: {x:e}");
            }
        }
    }

    #[test]
    fn whole_numbers_plus_a_half_are_normal_and_never_zero() {
        assert_eq!(0.5f32.to_bits(), 0x3f00_0000);
        let check = |n: u32| {
            let x = n as f32 + 0.5;
            assert!(x.is_finite() && x.is_normal() && x >= 0.5, "{n:#x}: {x:e}");
        };
        for n in WHOLE {
            check(n);
        }
        let mut x = 0x940c_2635u32;
        for _ in 0..100_000 {
            x = step(x);
            check(x);
        }
    }

    #[test]
    fn both_proofs_are_found_with_the_factor_either_side() {
        let proofs = [
            Proof::Byte(BYTE),
            Proof::Byte(Byte { mask_first: true, ..BYTE }),
            Proof::Half(HALF),
            Proof::Half(Half { half_first: false, ..HALF }),
        ];
        for proof in proofs {
            for second in [false, true] {
                let (mut s, _, _, [p, z, r]) = case(proof, Guard { second, ..GUARD });
                assert!(s.m.legacy_nonzero());
                // The very product, and the guard left for the dead code.
                assert_eq!(sunk(&s.m), [p]);
                assert!(live(&s.m).contains(&r) && live(&s.m).contains(&z));
                s.m.drop_dead();
                let left = live(&s.m);
                assert!(left.contains(&p) && !left.contains(&r) && !left.contains(&z));
                assert_eq!(sunk(&s.m), [p]);
            }
        }
    }

    #[test]
    fn rewritten_guards_select_the_same_bits() {
        for proof in [Proof::Byte(BYTE), Proof::Half(HALF)] {
            for second in [false, true] {
                let (mut s, input, other, [p, _, r]) = case(proof, Guard { second, ..GUARD });
                assert!(s.m.legacy_nonzero());
                assert_eq!(sunk(&s.m), [p]);
                for n in inputs(proof) {
                    for y in OTHERS {
                        let env = HashMap::from([(input, n), (other, y)]);
                        for fused in [false, true] {
                            let product = eval(&s.m, p, &env, fused);
                            assert_eq!(eval(&s.m, r, &env, fused), product, "{n:#x} {y:#x} {fused}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn other_shapes_are_left_as_they_are() {
        let mut cases = Vec::new();
        for d in [
            Byte { mask: 127, ..BYTE },
            Byte { mask: 511, ..BYTE },
            Byte { mask: 0xff00, ..BYTE },
            Byte { cast: Cast::SiToFp, ..BYTE },
            Byte { bits: 16, ..BYTE },
            Byte { bits: 64, ..BYTE },
            Byte { coefficient: 0x3c00_8080, ..BYTE },
            Byte { coefficient: 0x3c00_8082, ..BYTE },
            Byte { coefficient: 0x3c00_8081 ^ 0x0040_0000, ..BYTE },
            Byte { coefficient: 0x3c80_8081, ..BYTE },
            Byte { name: "dx.op.binary.f32", ..BYTE },
            Byte { name: "dx.op.tertiary.f16", ..BYTE },
            Byte { opcode: 45, ..BYTE },
            Byte { opcode: 47, ..BYTE },
            Byte { add: 0x3f80_0000, ..BYTE },
            Byte { add: 0xbf80_0001, ..BYTE },
            Byte { add: 0x8000_0000, ..BYTE },
        ] {
            cases.push((Proof::Byte(d), GUARD));
        }
        for d in [
            Half { cast: Cast::SiToFp, ..HALF },
            Half { bits: 16, ..HALF },
            Half { bits: 64, ..HALF },
            Half { half: 0x3eff_ffff, ..HALF },
            Half { half: 0x3f00_0001, ..HALF },
            Half { half: 0xbf00_0000, ..HALF },
            Half { half: 0x3f80_0000, ..HALF },
        ] {
            cases.push((Proof::Half(d), GUARD));
        }
        for proof in [Proof::Byte(BYTE), Proof::Half(HALF)] {
            for g in [
                Guard { compared: 0x8000_0000, ..GUARD },
                Guard { selected: 0x8000_0000, ..GUARD },
                Guard { inverted: true, ..GUARD },
                Guard { pred: pred::UEQ, ..GUARD },
                Guard { pred: pred::OGE, ..GUARD },
                Guard { pred: pred::OLE, ..GUARD },
                Guard { pred: pred::UNE, ..GUARD },
                Guard { unrelated: true, ..GUARD },
                Guard { unrelated: true, second: true, ..GUARD },
            ] {
                cases.push((proof, g));
            }
        }
        cases.push((Proof::Plain, GUARD));
        cases.push((Proof::Plain, Guard { second: true, ..GUARD }));
        for (n, &(proof, g)) in cases.iter().enumerate() {
            let (mut s, _, _, [_, _, r]) = case(proof, g);
            let before = s.m.write();
            assert!(!s.m.legacy_nonzero(), "case {n}");
            assert_eq!(s.m.write(), before, "case {n}");
            assert_eq!(sunk(&s.m), [r], "case {n}");
            // The whole clean-up with and without the switch.
            let (mut with, ..) = case(proof, g);
            let (mut without, ..) = case(proof, g);
            with.m.optimise(MODULE, true);
            without.m.optimise(MODULE, false);
            assert_eq!(with.m.write(), without.m.write(), "case {n}");
        }
    }

    #[test]
    fn without_the_switch_the_clean_up_is_as_before() {
        /// `optimise` as it was before the switch.
        fn before(m: &mut Module, passes: u32) {
            if passes & (FOLD | REUSE | FACTS | LOADS | FIXED) != 0 {
                for _ in 0..4 {
                    let mut changed = m.merge(passes);
                    if passes & FOLD != 0 {
                        changed |= m.prune();
                    }
                    if !changed {
                        break;
                    }
                }
            }
            if passes & DEAD != 0 {
                m.drop_dead();
            }
        }
        for proof in [Proof::Byte(BYTE), Proof::Half(HALF), Proof::Plain] {
            for passes in [MODULE, DEAD, FOLD | DEAD, REUSE | FACTS | DEAD, LOADS | FIXED, 0] {
                for second in [false, true] {
                    let (mut a, ..) = case(proof, Guard { second, ..GUARD });
                    let (mut b, ..) = case(proof, Guard { second, ..GUARD });
                    a.m.optimise(passes, false);
                    before(&mut b.m, passes);
                    assert_eq!(a.m.write(), b.m.write(), "{passes}");
                }
            }
        }
        // With it, the guard alone goes.
        let (mut a, _, _, [p, _, r]) = case(Proof::Half(HALF), GUARD);
        let (mut b, ..) = case(Proof::Half(HALF), GUARD);
        a.m.optimise(MODULE, true);
        b.m.optimise(MODULE, false);
        assert_ne!(a.m.write(), b.m.write());
        assert_eq!(sunk(&a.m), [p]);
        assert_eq!(sunk(&b.m), [r]);
        assert!(!live(&a.m).contains(&r) && live(&b.m).contains(&r));
    }

    /// Guards with uses in several blocks, at joins and in a chain:
    /// (the fixture, [byte input, half input, other, other 2], the guarded
    /// products' values by name).
    struct Graph {
        s: Fixture,
        inputs: [V; 4],
        blocks: [usize; 3],
        p1: V,
        z1: V,
        r1: V,
        p1b: V,
        r1b: V,
        xh: V,
        p2: V,
        z2: V,
        r2: V,
        z3: V,
        r3: V,
        j1: V,
        j2: V,
    }

    fn graph() -> Graph {
        let mut s = Fixture::new();
        let t = s.f32t;
        let entry = s.entry;
        let [left, right, join] = [s.m.new_block(), s.m.new_block(), s.m.new_block()];
        let (byte_in, xa) = s.byte(entry, BYTE);
        let (half_in, xh) = s.half(entry, HALF);
        let (o1, o2, plain) = (s.input(entry, t), s.input(entry, t), s.input(entry, t));
        // Two guards on one comparison, which a call reads too.
        let [p1, z1, r1] = s.guard(entry, xa, o1, GUARD, xa);
        let p1b = s.m.bin(entry, Bin::Mul, o2, xa);
        let zero = s.m.f32(0);
        let r1b = s.m.select(entry, z1, zero, p1b);
        s.sink(entry, z1);
        // A guarded product of a guard's result.
        let p2 = s.m.bin(entry, Bin::Mul, r1, xh);
        let z2 = s.m.cmp(entry, pred::OEQ, xh, zero);
        let r2 = s.m.select(entry, z2, zero, p2);
        // A neighbouring guard whose factor may be zero; the branch reads its
        // comparison.
        let [_, z3, r3] = s.guard(entry, plain, o1, GUARD, plain);
        s.sink(entry, r1);
        s.sink(entry, r1b);
        s.m.terminate(entry, Term::CondBr(z3, left, right));
        // Uses in a block below, and at the join.
        s.sink(left, r1);
        s.sink(left, r2);
        s.m.terminate(left, Term::Br(join));
        s.m.terminate(right, Term::Br(join));
        let j1 = s.m.phi(join, t);
        s.m.set_phi(j1, vec![(r1, left), (r3, right)]);
        let j2 = s.m.phi(join, t);
        s.m.set_phi(j2, vec![(r2, left), (r1, right)]);
        s.sink(join, j1);
        s.sink(join, j2);
        s.m.terminate(join, Term::Ret);
        Graph {
            s,
            inputs: [byte_in, half_in, o1, o2],
            blocks: [left, right, join],
            p1,
            z1,
            r1,
            p1b,
            r1b,
            xh,
            p2,
            z2,
            r2,
            z3,
            r3,
            j1,
            j2,
        }
    }

    fn at(v: V) -> usize {
        let V::Inst(i) = v else { panic!("{v:?}") };
        i as usize
    }

    #[test]
    fn every_use_reads_the_product_and_the_rest_stays() {
        let original = graph();
        let mut g = graph();
        g.s.m.optimise(MODULE, true);
        let m = &g.s.m;
        let [left, right, _] = g.blocks;
        // Uses in the block, below it and at the joins; the comparison that
        // a call reads stays, as do the neighbouring guard and its branch.
        assert_eq!(sunk(m), [g.z1, g.p1, g.p1b, g.p1, g.p2, g.j1, g.j2]);
        let Op::Phi(rows) = &m.insts[at(g.j1)].op else { panic!() };
        assert_eq!(rows, &vec![(g.p1, left), (g.r3, right)]);
        let Op::Phi(rows) = &m.insts[at(g.j2)].op else { panic!() };
        assert_eq!(rows, &vec![(g.p2, left), (g.p1, right)]);
        assert!(matches!(m.insts[at(g.p2)].op, Op::Bin(Bin::Mul, a, b) if a == g.p1 && b == g.xh));
        assert!(matches!(m.term(g.s.entry), Some(Term::CondBr(c, l, r)) if c == g.z3 && l == left && r == right));
        let kept = live(m);
        for v in [g.p1, g.z1, g.p1b, g.p2, g.z3, g.r3, g.j1, g.j2] {
            assert!(kept.contains(&v), "{v:?}");
        }
        for v in [g.r1, g.r1b, g.r2, g.z2] {
            assert!(!kept.contains(&v), "{v:?}");
        }
        // The same bits as the program before, where the comparisons and
        // products can be evaluated (not the joins).
        let before = [original.z1, original.r1, original.r1b, original.r1, original.r2];
        let after = sunk(m);
        let after = &after[..5];
        let [byte_in, half_in, o1, o2] = g.inputs;
        assert_eq!(g.inputs, original.inputs);
        for n in [0, 1, 127, 128, 255, 0xffff_ff80] {
            for h in [0, 1, 1 << 24, u32::MAX] {
                for y in OTHERS {
                    for y2 in [0, 0x8000_0000, 0x7f80_0000, 0x7fc0_0001] {
                        let env = HashMap::from([(byte_in, n), (half_in, h), (o1, y), (o2, y2)]);
                        for fused in [false, true] {
                            for (&a, &b) in before.iter().zip(after) {
                                assert_eq!(
                                    eval(&original.s.m, a, &env, fused),
                                    eval(m, b, &env, fused),
                                    "{n:#x} {h:#x} {y:#x} {y2:#x}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

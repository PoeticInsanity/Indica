// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Bin, Effect, FIXED, Module, Op, REUSE, Term, Tree, V, for_each_operand};

const SHARE: usize = 20;
const ENOUGH: usize = 3000;

#[derive(Clone, Default)]
struct Readers {
    insts: Vec<u32>,
    ends: Vec<usize>,
    other_lanes: bool,
}

impl Module {
    pub(crate) fn place_values(&mut self, passes: u32) -> bool {
        self.place_values_from(passes, ENOUGH)
    }

    fn place_values_from(&mut self, passes: u32, enough: usize) -> bool {
        let before = self.count_live();
        if passes & REUSE == 0 || before < enough {
            return false;
        }
        let mut placed = self.clone();
        if !placed.move_values(passes) {
            return false;
        }
        let shared = before.saturating_sub(placed.count_live());
        if shared < enough || shared * 100 < before * SHARE {
            return false;
        }
        placed.merge(passes);
        placed.drop_dead();
        *self = placed;
        true
    }

    fn count_live(&self) -> usize {
        let reached = self.reached();
        let live = self.alive(&self.effects(), &reached);
        let bodies = self.blocks.iter().zip(&reached).filter(|(_, reached)| **reached);
        bodies.flat_map(|(block, _)| &block.body).filter(|&&i| live[i as usize]).count()
    }

    fn move_values(&mut self, passes: u32) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let tree = self.dominator_tree();
        let mut loops = vec![0u64; self.blocks.len()];
        for (k, lp) in self.natural_loops(&tree).iter().enumerate() {
            if k as u32 == u64::BITS {
                return false;
            }
            for (held, _) in loops.iter_mut().zip(&lp.inside).filter(|(_, inside)| **inside) {
                *held |= 1 << k;
            }
        }
        let raised = self.raise_values(&tree, &loops);
        if raised {
            self.merge(passes & (REUSE | FIXED));
        }
        self.lower_values(&tree, &loops) || raised
    }

    fn placeable(&self, tree: &Tree) -> Vec<bool> {
        let effects = self.effects();
        let mut free = vec![false; self.insts.len()];
        for &i in tree.order.iter().flat_map(|&b| &self.blocks[b].body) {
            let shift = matches!(self.insts[i as usize].op, Op::Bin(Bin::Shl | Bin::LShr | Bin::AShr, ..));
            free[i as usize] = shift || self.speculable(&effects, i);
        }
        free
    }

    fn made_in(&self, tree: &Tree) -> Vec<usize> {
        let mut made = vec![usize::MAX; self.insts.len()];
        for &b in &tree.order {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                made[i as usize] = b;
            }
        }
        made
    }

    fn raise_values(&mut self, tree: &Tree, loops: &[u64]) -> bool {
        let free = self.placeable(tree);
        let mut made = self.made_in(tree);
        let mut moved = false;
        for &b in &tree.order[1..] {
            let body = std::mem::take(&mut self.blocks[b].body);
            let mut kept = Vec::with_capacity(body.len());
            for i in body {
                let mut to: Option<usize> = None;
                let mut known = free[i as usize];
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(j) = v {
                        let at = made[j as usize];
                        known &= at != usize::MAX;
                        if known && to.is_none_or(|to| tree.depth[at] > tree.depth[to]) {
                            to = Some(at);
                        }
                    }
                });
                match to {
                    Some(to) if known && to != b && loops[to] & !loops[b] == 0 => {
                        made[i as usize] = to;
                        self.blocks[to].body.push(i);
                        moved = true;
                    }
                    _ => kept.push(i),
                }
            }
            self.blocks[b].body = kept;
        }
        moved
    }

    fn reads_its_lane(&self, effects: &[Effect], f: u32, args: &[V]) -> bool {
        let name = self.funcs[f as usize].name.strip_prefix("dx.op.").unwrap_or_default();
        match name.split('.').next().unwrap_or_default() {
            "" | "calculateLOD" | "quadOp" | "quadReadLaneAt" => false,
            "sample" | "sampleBias" | "sampleCmp" | "sampleCmpBias" => false,
            "waveReadLaneFirst" | "waveActiveOp" | "waveActiveBit" | "waveActiveAllEqual" | "waveActiveBallot"
            | "waveAllTrue" | "waveAnyTrue" | "waveAllOp" | "wavePrefixOp" => true,
            _ => effects[f as usize] != Effect::Lanes && !self.derivative(f, args),
        }
    }

    fn who_reads(&self, tree: &Tree) -> Vec<Readers> {
        let effects = self.effects();
        let mut readers = vec![Readers::default(); self.insts.len()];
        for &b in &tree.order {
            for &p in &self.blocks[b].phis {
                if let Op::Phi(incoming) = &self.insts[p as usize].op {
                    for &(v, from) in incoming {
                        if let V::Inst(j) = v
                            && tree.idom[from] != usize::MAX
                        {
                            readers[j as usize].ends.push(from);
                        }
                    }
                }
            }
            for &i in &self.blocks[b].body {
                let op = &self.insts[i as usize].op;
                let other_lanes = matches!(op, Op::Call(f, args) if !self.reads_its_lane(&effects, *f, args));
                for_each_operand(op, |v| {
                    if let V::Inst(j) = v {
                        readers[j as usize].insts.push(i);
                        readers[j as usize].other_lanes |= other_lanes;
                    }
                });
            }
            if let Some(Term::CondBr(V::Inst(c), ..)) = self.blocks[b].term {
                readers[c as usize].ends.push(b);
            }
        }
        readers
    }

    fn lower_values(&mut self, tree: &Tree, loops: &[u64]) -> bool {
        let free = self.placeable(tree);
        let readers = self.who_reads(tree);
        let mut made = self.made_in(tree);
        let mut moved = false;
        for &b in tree.order.iter().rev() {
            let body = std::mem::take(&mut self.blocks[b].body);
            let mut kept = Vec::with_capacity(body.len());
            for &i in body.iter().rev() {
                let to = if free[i as usize] {
                    lowest(tree, loops, b, &readers[i as usize], &made)
                } else {
                    b
                };
                if to == b {
                    kept.push(i);
                } else {
                    made[i as usize] = to;
                    self.blocks[to].body.insert(0, i);
                    moved = true;
                }
            }
            kept.reverse();
            self.blocks[b].body = kept;
        }
        moved
    }
}

fn lowest(tree: &Tree, loops: &[u64], from: usize, readers: &Readers, made: &[usize]) -> usize {
    let mut blocks = readers.insts.iter().map(|&r| made[r as usize]).chain(readers.ends.iter().copied());
    let Some(first) = blocks.next().filter(|_| !readers.other_lanes) else {
        return from;
    };
    let mut at = first;
    for b in blocks {
        at = tree.common(at, b);
    }
    let mut best = at;
    while at != from {
        at = tree.idom[at];
        if loops[at].count_ones() < loops[best].count_ones() {
            best = at;
        }
    }
    if loops[best] & !loops[from] == 0 { best } else { from }
}

#[cfg(test)]
mod tests {
    use super::super::tests::check_ssa;
    use super::super::{MODULE, REUSE};
    use crate::emit::bitcode::interp::{End, first_difference, run};
    use crate::emit::bitcode::{Attr, Bin, Cast, Module, Term, V, pred};

    struct Tree {
        m: Module,
        plus: [V; 2],
        product: V,
        quotient: V,
        outside: V,
        counted: V,
        blocks: [usize; 7],
    }

    fn tree(wide: u32) -> Tree {
        let mut m = Module::default();
        let i32t = m.int(32);
        let shared = m.global("shared", i32t, 3);
        let blocks = [(); 7].map(|_| m.new_block());
        let [entry, header, test, left, right, latch, exit] = blocks;
        let [zero, one, three, seven] = [0, 1, 3, 7].map(|k| m.i32(k));
        let x = m.load(entry, shared);
        m.terminate(entry, Term::Br(header));
        let i = m.phi(header, i32t);
        let more = m.cmp(header, pred::IULT, i, three);
        m.terminate(header, Term::CondBr(more, test, exit));
        let product = m.bin(test, Bin::Mul, i, seven);
        let low = m.bin(test, Bin::And, x, one);
        let odd = m.cmp(test, pred::NE, low, zero);
        m.terminate(test, Term::CondBr(odd, right, left));
        let plus = [left, right].map(|side| {
            let plus = m.bin(side, Bin::Add, x, one);
            for n in 0..wide {
                let step = m.i32(n + 2);
                let sum = m.bin(side, Bin::Add, x, step);
                let square = m.bin(side, Bin::Mul, sum, sum);
                m.store(side, shared, square);
            }
            plus
        });
        let of_left = m.bin(left, Bin::Add, plus[0], product);
        m.terminate(left, Term::Br(latch));
        let quotient = m.bin(right, Bin::UDiv, seven, x);
        let of_right = m.bin(right, Bin::Add, plus[1], quotient);
        m.terminate(right, Term::Br(latch));
        let joined = m.phi(latch, i32t);
        m.set_phi(joined, vec![(of_left, left), (of_right, right)]);
        let outside = m.bin(latch, Bin::Xor, x, three);
        let counted = m.bin(latch, Bin::Add, outside, i);
        let out = m.bin(latch, Bin::Add, joined, counted);
        m.store(latch, shared, out);
        let next = m.bin(latch, Bin::Add, i, one);
        m.terminate(latch, Term::Br(header));
        m.set_phi(i, vec![(zero, entry), (next, latch)]);
        m.store(exit, shared, i);
        m.terminate(exit, Term::Ret);
        Tree { m, plus, product, quotient, outside, counted, blocks }
    }

    fn home(m: &Module, v: V) -> Option<usize> {
        let V::Inst(i) = v else { return None };
        m.blocks.iter().position(|b| b.body.contains(&i))
    }

    fn moved(mut m: Module) -> Module {
        m.move_values(REUSE);
        m.merge(REUSE);
        m.drop_dead();
        check_ssa(&m);
        m
    }

    fn same(a: &Module, b: &Module) {
        for seed in 0..64 {
            let (a, b) = (run(a, seed), run(b, seed));
            assert_eq!(a.end, End::Ret);
            assert_eq!(first_difference(&a, &b), None, "seed {seed}");
        }
    }

    #[test]
    fn a_value_is_made_once_between_its_operands_and_its_readers() {
        let t = tree(0);
        let [entry, _, _, left, right, latch, _] = t.blocks;
        let m = moved(t.m);
        let mut plus = t.plus.map(|v| home(&m, v));
        plus.sort();
        assert_eq!(plus, [None, Some(entry)]);
        assert_eq!(home(&m, t.product), Some(left));
        assert_eq!(home(&m, t.quotient), Some(right));
        assert_eq!(home(&m, t.outside), Some(entry));
        assert_eq!(home(&m, t.counted), Some(latch));
    }

    #[test]
    fn placing_values_changes_nothing_a_program_writes() {
        for wide in [0, 6] {
            same(&tree(wide).m, &moved(tree(wide).m));
        }
        let mut kept = tree(6).m;
        assert!(kept.place_values_from(MODULE, 0));
        same(&tree(6).m, &kept);
    }

    #[test]
    fn a_program_that_shares_little_stays_as_it_was() {
        let placed = |wide, enough| {
            let mut m = tree(wide).m;
            let kept = m.place_values_from(MODULE, enough);
            assert_eq!(kept, m.write() != tree(wide).m.write());
            kept
        };
        assert!(placed(6, 13));
        assert!(!placed(6, 14));
        assert!(!placed(0, 0));
    }

    fn across(name: &str, code: u32, extra: usize) -> (Module, V, [usize; 2]) {
        let mut m = Module::default();
        let i32t = m.int(32);
        let shared = m.global("shared", i32t, 3);
        let ty = m.func_ty(i32t, vec![i32t; 2 + extra]);
        m.ptr(ty);
        let call = m.function(name, ty, Some(Attr::ReadOnly), false);
        let [entry, then, end] = [(); 3].map(|_| m.new_block());
        let [zero, one, seven, code] = [0, 1, 7, code].map(|k| m.i32(k));
        let x = m.load(entry, shared);
        let product = m.bin(entry, Bin::Mul, x, seven);
        let low = m.bin(entry, Bin::And, x, one);
        let odd = m.cmp(entry, pred::NE, low, zero);
        m.terminate(entry, Term::CondBr(odd, then, end));
        let mut args = vec![code, product];
        args.resize(2 + extra, zero);
        let read = m.call(then, call, args);
        m.store(then, shared, read);
        m.terminate(then, Term::Br(end));
        m.terminate(end, Term::Ret);
        (m, product, [entry, then])
    }

    #[test]
    fn what_another_lane_reads_stays_above_the_branch() {
        for (name, code, extra) in [
            ("dx.op.waveReadLaneAt.i32", 117, 1),
            ("dx.op.quadReadLaneAt.i32", 122, 1),
            ("dx.op.calculateLOD.f32", 81, 0),
            ("dx.op.sample.f32", 60, 0),
            ("dx.op.sampleBias.f32", 61, 0),
            ("dx.op.sampleCmp.f32", 64, 0),
            ("dx.op.unary.f32", 83, 0),
            ("dx.op.unary.f32", 86, 0),
        ] {
            let (m, product, [entry, _]) = across(name, code, extra);
            assert_eq!(home(&moved(m), product), Some(entry), "{name} {code}");
        }
        for (name, code) in [("dx.op.waveReadLaneFirst.i32", 118), ("dx.op.sampleLevel.f32", 62)] {
            let (m, product, [_, then]) = across(name, code, 0);
            assert_eq!(home(&moved(m), product), Some(then), "{name} {code}");
        }
    }

    #[test]
    fn a_value_goes_neither_up_nor_down_into_a_loop() {
        let mut m = Module::default();
        let i32t = m.int(32);
        let shared = m.global("shared", i32t, 3);
        let ty = m.func_ty(i32t, vec![i32t; 3]);
        m.ptr(ty);
        let lane_at = m.function("dx.op.waveReadLaneAt.i32", ty, Some(Attr::NoUnwind), false);
        let [entry, outer, between, inner, body, latch, exit] = [(); 7].map(|_| m.new_block());
        let [zero, one, three, seven, code] = [0, 1, 3, 7, 117].map(|k| m.i32(k));
        m.terminate(entry, Term::Br(outer));
        let i = m.phi(outer, i32t);
        let product = m.bin(outer, Bin::Mul, i, seven);
        let more = m.cmp(outer, pred::IULT, i, three);
        m.terminate(outer, Term::CondBr(more, between, exit));
        m.store(between, shared, i);
        m.terminate(between, Term::Br(inner));
        let j = m.phi(inner, i32t);
        let again = m.cmp(inner, pred::IULT, j, three);
        m.terminate(inner, Term::CondBr(again, body, latch));
        let sum = m.bin(body, Bin::Add, product, j);
        m.store(body, shared, sum);
        let next_j = m.bin(body, Bin::Add, j, one);
        m.terminate(body, Term::Br(inner));
        m.set_phi(j, vec![(zero, between), (next_j, body)]);
        let next_i = m.bin(latch, Bin::Add, i, one);
        m.terminate(latch, Term::Br(outer));
        m.set_phi(i, vec![(zero, entry), (next_i, latch)]);
        let last = m.bin(exit, Bin::Add, i, seven);
        let read = m.call(exit, lane_at, vec![code, last, zero]);
        m.store(exit, shared, read);
        m.terminate(exit, Term::Ret);
        let m = moved(m);
        assert_eq!(home(&m, product), Some(between));
        assert_eq!(home(&m, last), Some(exit));
    }

    #[test]
    fn reads_lanes_and_unsafe_casts_stay_where_they_run() {
        let mut m = Module::default();
        let (i32t, f32t) = (m.int(32), m.float());
        let shared = m.global("shared", i32t, 3);
        let of_int = m.func_ty(i32t, vec![i32t, i32t]);
        m.ptr(of_int);
        let first = m.function("dx.op.waveReadLaneFirst.i32", of_int, Some(Attr::ReadOnly), false);
        let of_float = m.func_ty(f32t, vec![i32t, f32t]);
        m.ptr(of_float);
        let unary = m.function("dx.op.unary.f32", of_float, Some(Attr::ReadNone), false);
        let blocks = [(); 4].map(|_| m.new_block());
        let [entry, then, other, end] = blocks;
        let [zero, lane_first, abs, slope] = [0, 118, 6, 83].map(|k| m.i32(k));
        let x = m.load(entry, shared);
        let real = m.cast(entry, Cast::Bitcast, x, f32t);
        let some = m.cmp(entry, pred::NE, x, zero);
        m.terminate(entry, Term::CondBr(some, then, other));
        let made = [then, other].map(|b| {
            let lane = m.call(b, first, vec![lane_first, x]);
            let whole = m.cast(b, Cast::FpToUi, real, i32t);
            let slope = m.call(b, unary, vec![slope, real]);
            let abs = m.call(b, unary, vec![abs, real]);
            let mut sum = m.bin(b, Bin::Add, lane, whole);
            for v in [slope, abs] {
                let bits = m.cast(b, Cast::Bitcast, v, i32t);
                sum = m.bin(b, Bin::Add, sum, bits);
            }
            m.store(b, shared, sum);
            m.terminate(b, Term::Br(end));
            [lane, whole, slope, abs]
        });
        m.terminate(end, Term::Ret);
        let m = moved(m);
        for (b, [lane, whole, slope, _]) in [then, other].into_iter().zip(made) {
            assert_eq!([lane, whole, slope].map(|v| home(&m, v)), [Some(b); 3]);
        }
        let mut abs = made.map(|[.., abs]| home(&m, abs));
        abs.sort();
        assert_eq!(abs, [None, Some(entry)]);
    }
}

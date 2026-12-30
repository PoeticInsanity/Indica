// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::{Bin, Effect, Module, Op, Term, Tree, V, for_each_operand, map_operands, resolve, successors};

const NOTHING: u32 = 0;
const NEVER: u32 = u32::MAX;
const DEPTH: u32 = 6;

fn fact(i: u32, holds: bool) -> u32 {
    i << 1 | u32::from(holds)
}

struct Sets {
    all: Vec<Box<[u32]>>,
    ids: HashMap<Box<[u32]>, u32>,
    joined: HashMap<(u32, u32), u32>,
    shared: HashMap<(u32, u32), u32>,
}

impl Sets {
    fn new() -> Sets {
        let nothing: Box<[u32]> = Box::default();
        Sets {
            all: vec![nothing.clone()],
            ids: HashMap::from([(nothing, NOTHING)]),
            joined: HashMap::new(),
            shared: HashMap::new(),
        }
    }

    fn of(&mut self, mut facts: Vec<u32>) -> u32 {
        facts.sort_unstable();
        facts.dedup();
        if facts.windows(2).any(|w| w[0] ^ 1 == w[1]) {
            return NEVER;
        }
        let facts = facts.into_boxed_slice();
        if let Some(&id) = self.ids.get(&facts) {
            return id;
        }
        let id = self.all.len() as u32;
        self.all.push(facts.clone());
        self.ids.insert(facts, id);
        id
    }

    fn has(&self, set: u32, fact: u32) -> bool {
        self.all[set as usize].binary_search(&fact).is_ok()
    }

    fn both(&mut self, a: u32, b: u32) -> u32 {
        match (a, b) {
            (NEVER, _) | (_, NEVER) => return NEVER,
            (NOTHING, x) | (x, NOTHING) => return x,
            _ if a == b => return a,
            _ => {}
        }
        let key = (a.min(b), a.max(b));
        if let Some(&id) = self.joined.get(&key) {
            return id;
        }
        let facts = [a, b].iter().flat_map(|&s| self.all[s as usize].iter().copied()).collect();
        let id = self.of(facts);
        self.joined.insert(key, id);
        id
    }

    fn common(&mut self, a: u32, b: u32) -> u32 {
        match (a, b) {
            (NEVER, x) | (x, NEVER) => return x,
            (NOTHING, _) | (_, NOTHING) => return NOTHING,
            _ if a == b => return a,
            _ => {}
        }
        let key = (a.min(b), a.max(b));
        if let Some(&id) = self.shared.get(&key) {
            return id;
        }
        let facts = self.all[a as usize].iter().copied().filter(|&f| self.has(b, f)).collect();
        let id = self.of(facts);
        self.shared.insert(key, id);
        id
    }
}

struct Demands<'a> {
    m: &'a Module,
    tree: &'a Tree,
    effects: Vec<Effect>,
    block: Vec<usize>,
    here: Vec<u32>,
    of: Vec<u32>,
    sets: Sets,
    implied: HashMap<u32, u32>,
    outlived: HashMap<(u32, usize), u32>,
}

impl Demands<'_> {
    fn bit(&self, v: V) -> Option<bool> {
        match self.m.int_k(v) {
            Some((1, k)) => Some(k == 1),
            _ => None,
        }
    }

    fn joins_masks(&self, i: u32) -> Option<(bool, V, V)> {
        let inst = &self.m.insts[i as usize];
        match inst.op {
            Op::Bin(op @ (Bin::And | Bin::Or), x, y) if self.m.int_bits(inst.ty) == Some(1) => Some((op == Bin::And, x, y)),
            _ => None,
        }
    }

    fn imply(&self, v: V, holds: bool, facts: &mut Vec<u32>) {
        let V::Inst(i) = v else { return };
        if facts.contains(&fact(i, holds)) {
            return;
        }
        facts.push(fact(i, holds));
        if let Some(x) = self.m.bool_not(v) {
            self.imply(x, !holds, facts);
        } else if let Some((and, x, y)) = self.joins_masks(i) {
            if and == holds {
                self.imply(x, holds, facts);
                self.imply(y, holds, facts);
            }
        } else if let Op::Select(c, yes, no) = self.m.insts[i as usize].op {
            let (yes_is, no_is) = (self.bit(yes), self.bit(no));
            if no_is == Some(!holds) {
                self.imply(c, true, facts);
                self.imply(yes, holds, facts);
            } else if yes_is == Some(!holds) {
                self.imply(c, false, facts);
                self.imply(no, holds, facts);
            }
        }
    }

    fn implied(&mut self, v: V, holds: bool) -> u32 {
        let V::Inst(i) = v else {
            return if self.bit(v) == Some(!holds) { NEVER } else { NOTHING };
        };
        if let Some(&set) = self.implied.get(&fact(i, holds)) {
            return set;
        }
        let mut facts = Vec::new();
        self.imply(v, holds, &mut facts);
        let set = self.sets.of(facts);
        self.implied.insert(fact(i, holds), set);
        set
    }

    fn known(&self, v: V, set: u32, depth: u32) -> Option<bool> {
        let V::Inst(i) = v else { return self.bit(v) };
        if self.sets.has(set, fact(i, true)) {
            return Some(true);
        }
        if self.sets.has(set, fact(i, false)) {
            return Some(false);
        }
        if depth == 0 {
            return None;
        }
        let known = |v| self.known(v, set, depth - 1);
        if let Some(x) = self.m.bool_not(v) {
            return known(x).map(|x| !x);
        }
        if let Some((and, x, y)) = self.joins_masks(i) {
            return match (known(x), known(y)) {
                (Some(x), _) if x != and => Some(!and),
                (_, Some(y)) if y != and => Some(!and),
                (Some(_), Some(_)) => Some(and),
                _ => None,
            };
        }
        let Op::Select(c, yes, no) = self.m.insts[i as usize].op else { return None };
        match known(c) {
            Some(true) => known(yes),
            Some(false) => known(no),
            None => known(yes).filter(|_| known(yes) == known(no)),
        }
    }

    fn over(&mut self, from: usize, to: usize) -> u32 {
        match self.m.blocks[from].term {
            Some(Term::CondBr(c, t, f)) if t != f => {
                let taken = self.implied(c, to == t);
                self.sets.both(self.here[from], taken)
            }
            _ => self.here[from],
        }
    }

    fn outlives(&mut self, set: u32, header: usize) -> u32 {
        if set == NEVER || set == NOTHING {
            return set;
        }
        if let Some(&id) = self.outlived.get(&(set, header)) {
            return id;
        }
        let before = |f: u32| {
            let b = self.block[(f >> 1) as usize];
            b != header && Module::dominates(&self.tree.idom, b, header)
        };
        let facts = self.sets.all[set as usize].iter().copied().filter(|&f| before(f)).collect();
        let id = self.sets.of(facts);
        self.outlived.insert((set, header), id);
        id
    }

    fn ask(&mut self, v: V, set: u32) -> bool {
        let V::Inst(i) = v else { return false };
        let was = self.of[i as usize];
        let now = self.sets.common(was, set);
        self.of[i as usize] = now;
        now != was
    }

    fn settled(&self, i: u32, set: u32) -> Option<Result<V, bool>> {
        if let Op::Select(c, yes, no) = self.m.insts[i as usize].op {
            return self.known(c, set, DEPTH).map(|taken| Ok(if taken { yes } else { no }));
        }
        let (and, x, y) = self.joins_masks(i)?;
        match (self.known(x, set, DEPTH), self.known(y, set, DEPTH)) {
            (Some(x), _) if x != and => Some(Err(!and)),
            (_, Some(y)) if y != and => Some(Err(!and)),
            (Some(_), Some(_)) => Some(Err(and)),
            (Some(_), None) => Some(Ok(y)),
            (None, Some(_)) => Some(Ok(x)),
            (None, None) => None,
        }
    }

    fn pass_on(&mut self, i: u32, b: usize) -> bool {
        let m = self.m;
        let (wanted, here) = (self.of[i as usize], self.here[b]);
        let op = &m.insts[i as usize].op;
        if let Op::Phi(arms) = op {
            let mut changed = false;
            for &(v, from) in arms.iter().filter(|_| wanted != NEVER) {
                if self.tree.idom[from] == usize::MAX {
                    continue;
                }
                let again = Module::dominates(&self.tree.idom, b, from);
                let wanted = if again { self.outlives(wanted, b) } else { wanted };
                let over = self.over(from, b);
                let set = self.sets.both(over, wanted);
                changed |= self.ask(v, set);
            }
            return changed;
        }
        let divides = matches!(op, Op::Bin(Bin::UDiv | Bin::SDiv | Bin::URem, ..));
        let acts = divides || m.has_effect(&self.effects, i);
        if wanted == NEVER && !acts {
            return false;
        }
        if acts || !m.speculable(&self.effects, i) {
            let mut changed = false;
            for_each_operand(op, |v| changed |= self.ask(v, here));
            return changed;
        }
        let set = self.sets.both(wanted, here);
        if set == NEVER {
            return false;
        }
        if let Some(by) = self.settled(i, set) {
            return by.is_ok_and(|v| self.ask(v, set));
        }
        if let Op::Select(c, yes, no) = *op {
            let sides = [true, false].map(|holds| {
                let side = self.implied(c, holds);
                self.sets.both(set, side)
            });
            return self.ask(c, set) | self.ask(yes, sides[0]) | self.ask(no, sides[1]);
        }
        if let Some((and, x, y)) = self.joins_masks(i) {
            let place = |v| if let V::Inst(i) = v { Some((self.tree.depth[self.block[i as usize]], i)) } else { None };
            let (first, then) = if place(x) <= place(y) { (x, y) } else { (y, x) };
            let side = self.implied(first, and);
            let side = self.sets.both(set, side);
            return self.ask(first, set) | self.ask(then, side);
        }
        let mut changed = false;
        for_each_operand(op, |v| changed |= self.ask(v, set));
        changed
    }
}

impl Module {
    pub(super) fn guarded_values(&mut self) -> bool {
        let tree = self.dominator_tree();
        let mut number = vec![usize::MAX; self.blocks.len()];
        for (k, &b) in tree.order.iter().enumerate() {
            number[b] = k;
        }
        let turns_back = |b: usize, s: usize| number[s] <= number[b];
        if tree.order.iter().any(|&b| {
            successors(self.blocks[b].term).iter().any(|&s| turns_back(b, s) && !Self::dominates(&tree.idom, s, b))
        }) {
            return false;
        }
        let mut block = vec![usize::MAX; self.insts.len()];
        for &b in &tree.order {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                block[i as usize] = b;
            }
        }
        let mut demands = Demands {
            m: self,
            tree: &tree,
            effects: self.effects(),
            block,
            here: vec![NOTHING; self.blocks.len()],
            of: vec![NEVER; self.insts.len()],
            sets: Sets::new(),
            implied: HashMap::new(),
            outlived: HashMap::new(),
        };
        for &b in &tree.order[1..] {
            demands.here[b] = match tree.preds[b][..] {
                [from] => demands.over(from, b),
                _ => demands.here[tree.idom[b]],
            };
        }
        loop {
            let mut changed = false;
            for &b in tree.order.iter().rev() {
                if let Some(Term::CondBr(c, ..)) = self.blocks[b].term {
                    let here = demands.here[b];
                    changed |= demands.ask(c, here);
                }
                for &i in self.blocks[b].body.iter().rev().chain(&self.blocks[b].phis) {
                    changed |= demands.pass_on(i, b);
                }
            }
            if !changed {
                break;
            }
        }
        let mut settled = Vec::new();
        for &b in &tree.order {
            for &i in &self.blocks[b].body {
                let (wanted, here) = (demands.of[i as usize], demands.here[b]);
                let set = demands.sets.both(wanted, here);
                if set != NEVER && self.speculable(&demands.effects, i) {
                    settled.extend(demands.settled(i, set).map(|by| (i, by)));
                }
            }
        }
        if settled.is_empty() {
            return false;
        }
        let mut replace = vec![None; self.insts.len()];
        for (i, by) in settled {
            replace[i as usize] = Some(by.unwrap_or_else(|holds| self.bool(holds)));
        }
        for b in &mut self.blocks {
            for &i in b.phis.iter().chain(&b.body) {
                map_operands(&mut self.insts[i as usize].op, |v| resolve(&replace, v));
            }
            if let Some(Term::CondBr(c, ..)) = &mut b.term {
                *c = resolve(&replace, *c);
            }
        }
        self.sweep();
        crate::emit::fired("GUARDED-VALUES");
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::emit::bitcode::interp::{End, first_difference, run};
    use crate::emit::bitcode::{Attr, Bin, Module, Op, Term, Ty, V, pred};

    struct Kit {
        m: Module,
        word: Ty,
        shared: V,
    }

    impl Kit {
        fn new() -> Kit {
            let mut m = Module::default();
            let word = m.int(32);
            let words = m.array(8, word);
            let shared = m.global("shared", words, 3);
            Kit { m, word, shared }
        }

        fn at(&mut self, block: usize, place: u32) -> V {
            let place = self.m.i32(place);
            self.m.element(block, self.shared, place)
        }

        fn read(&mut self, block: usize, place: u32) -> V {
            let at = self.at(block, place);
            self.m.load(block, at)
        }

        fn write(&mut self, block: usize, place: u32, value: V) {
            let at = self.at(block, place);
            self.m.store(block, at, value);
        }

        fn odd(&mut self, block: usize, v: V) -> V {
            let (one, none) = (self.m.i32(1), self.m.i32(0));
            let bit = self.m.bin(block, Bin::And, v, one);
            self.m.cmp(block, pred::NE, bit, none)
        }

        fn grown(&mut self, block: usize, v: V) -> V {
            let by = self.m.i32(0x9E37_79B1);
            self.m.bin(block, Bin::Mul, v, by)
        }

        fn selects(&self) -> usize {
            let body = self.m.blocks.iter().flat_map(|b| &b.body);
            body.filter(|&&i| matches!(self.m.insts[i as usize].op, Op::Select(..))).count()
        }

        fn left(mut self) -> usize {
            let before = self.m.clone();
            self.m.guarded_values();
            for seed in 0..64 {
                let (a, b) = (run(&before, seed), run(&self.m, seed));
                assert_eq!(a.end, End::Ret);
                assert_eq!(first_difference(&a, &b), None, "seed {seed}");
            }
            self.selects()
        }
    }

    fn kept_then_read(always: bool) -> usize {
        let mut k = Kit::new();
        let [entry, then, join] = [(); 3].map(|_| k.m.new_block());
        let (x, old) = (k.read(entry, 0), k.read(entry, 1));
        let mask = k.odd(entry, x);
        let made = k.grown(entry, x);
        let kept = k.m.select(entry, mask, made, old);
        let none = k.m.i32(0);
        let shown = k.m.cmp(entry, pred::NE, kept, none);
        let both = k.m.bin(entry, Bin::And, shown, mask);
        k.m.terminate(entry, Term::CondBr(both, then, join));
        k.write(then, 2, kept);
        k.m.terminate(then, Term::Br(join));
        if always {
            k.write(join, 3, kept);
        }
        k.m.terminate(join, Term::Ret);
        k.left()
    }

    #[test]
    fn a_value_kept_for_lanes_that_never_read_it_is_dropped() {
        assert_eq!([false, true].map(kept_then_read), [0, 1]);
    }

    #[test]
    fn a_value_kept_for_the_next_round_of_a_loop_stays() {
        let mut k = Kit::new();
        let [entry, header, then, latch, exit] = [(); 5].map(|_| k.m.new_block());
        let (x, first) = (k.read(entry, 0), k.read(entry, 1));
        k.m.terminate(entry, Term::Br(header));
        let word = k.word;
        let [round, kept] = [(); 2].map(|_| k.m.phi(header, word));
        let turned = k.m.bin(header, Bin::LShr, x, round);
        let mask = k.odd(header, turned);
        k.m.terminate(header, Term::CondBr(mask, then, latch));
        k.write(then, 2, kept);
        k.m.terminate(then, Term::Br(latch));
        let made = k.grown(latch, turned);
        let next = k.m.select(latch, mask, made, kept);
        let (one, last, none) = (k.m.i32(1), k.m.i32(6), k.m.i32(0));
        let after = k.m.bin(latch, Bin::Add, round, one);
        let more = k.m.cmp(latch, pred::IULT, after, last);
        k.m.terminate(latch, Term::CondBr(more, header, exit));
        k.m.set_phi(round, vec![(none, entry), (after, latch)]);
        k.m.set_phi(kept, vec![(first, entry), (next, latch)]);
        k.m.terminate(exit, Term::Ret);
        assert_eq!(k.left(), 1, "the mask of the next round is another one");
    }

    #[test]
    fn what_other_lanes_or_the_card_read_stays() {
        let read_by = |make: fn(&mut Kit, usize, V) -> V| {
            let mut k = Kit::new();
            let b = k.m.new_block();
            let (x, old) = (k.read(b, 0), k.read(b, 1));
            let mask = k.odd(b, x);
            let made = k.grown(b, x);
            let kept = k.m.select(b, mask, made, old);
            let seen = make(&mut k, b, kept);
            let shown = k.m.select(b, mask, seen, old);
            k.write(b, 2, shown);
            k.m.terminate(b, Term::Ret);
            k.left()
        };
        let own = read_by(|k, b, v| k.grown(b, v));
        let first_lane = read_by(|k, b, v| {
            let word = k.word;
            k.m.emit_dx_op(b, "waveReadLaneFirst.i32", Attr::ReadOnly, word, 118, &[v])
        });
        let place = read_by(|k, b, v| {
            let few = k.m.i32(7);
            let place = k.m.bin(b, Bin::And, v, few);
            let shared = k.shared;
            let at = k.m.element(b, shared, place);
            k.m.load(b, at)
        });
        assert_eq!([own, first_lane, place], [1, 2, 2]);
    }

    #[test]
    fn a_mask_known_from_both_its_sides_is_not_one_of_them() {
        let mut k = Kit::new();
        let [entry, off, join, then, end] = [(); 5].map(|_| k.m.new_block());
        let (x, y) = (k.read(entry, 0), k.read(entry, 1));
        let (mask, other, on) = (k.odd(entry, x), k.odd(entry, y), k.m.bool(true));
        let both = k.m.bin(entry, Bin::And, mask, other);
        let outside = k.m.bin(entry, Bin::Xor, mask, on);
        k.m.terminate(entry, Term::CondBr(outside, off, join));
        let none = k.m.bin(off, Bin::Or, mask, both);
        k.m.terminate(off, Term::Br(join));
        let bit = k.m.type_of(both);
        let shown = k.m.phi(join, bit);
        k.m.set_phi(shown, vec![(both, entry), (none, off)]);
        k.m.terminate(join, Term::CondBr(shown, then, end));
        k.write(then, 2, x);
        k.m.terminate(then, Term::Br(end));
        k.m.terminate(end, Term::Ret);
        k.left();
    }

    #[test]
    fn a_value_read_by_lanes_switched_on_again_stays() {
        let read_under = |joined: Bin| {
            let mut k = Kit::new();
            let [entry, then, join] = [(); 3].map(|_| k.m.new_block());
            let (x, old) = (k.read(entry, 0), k.read(entry, 1));
            let (mask, other) = (k.odd(entry, x), k.odd(entry, old));
            let made = k.grown(entry, x);
            let kept = k.m.select(entry, mask, made, old);
            let now = k.m.bin(entry, joined, mask, other);
            k.m.terminate(entry, Term::CondBr(now, then, join));
            k.write(then, 2, kept);
            k.m.terminate(then, Term::Br(join));
            k.m.terminate(join, Term::Ret);
            k.left()
        };
        assert_eq!([Bin::And, Bin::Or].map(read_under), [0, 1]);
    }

    fn read_where_a_loop_is_left(own_mask: bool, next_round_too: bool) -> usize {
        let mut k = Kit::new();
        let [entry, header, latch, out, end] = [(); 5].map(|_| k.m.new_block());
        let (x, first) = (k.read(entry, 0), k.read(entry, 1));
        let gate = k.odd(entry, first);
        k.m.terminate(entry, Term::Br(header));
        let word = k.word;
        let [round, kept] = [(); 2].map(|_| k.m.phi(header, word));
        let turned = k.m.bin(header, Bin::LShr, x, round);
        let leaves = k.odd(header, turned);
        let mixed = k.m.bin(header, Bin::Xor, turned, kept);
        let made = k.grown(header, mixed);
        let next = k.m.select(header, if own_mask { leaves } else { gate }, made, kept);
        k.m.terminate(header, Term::CondBr(leaves, out, latch));
        let (one, last, none) = (k.m.i32(1), k.m.i32(6), k.m.i32(0));
        let after = k.m.bin(latch, Bin::Add, round, one);
        let more = k.m.cmp(latch, pred::IULT, after, last);
        k.m.terminate(latch, Term::CondBr(more, header, end));
        k.m.set_phi(round, vec![(none, entry), (after, latch)]);
        k.m.set_phi(kept, vec![(first, entry), (if next_round_too { next } else { made }, latch)]);
        if own_mask {
            k.write(out, 2, next);
            k.m.terminate(out, Term::Br(end));
        } else {
            let read = k.m.new_block();
            k.m.terminate(out, Term::CondBr(gate, read, end));
            k.write(read, 2, next);
            k.m.terminate(read, Term::Br(end));
        }
        k.m.terminate(end, Term::Ret);
        k.left()
    }

    #[test]
    fn a_value_read_where_lanes_leave_a_loop_keeps_what_the_next_round_reads() {
        let mask_of_the_round = [false, true].map(|next| read_where_a_loop_is_left(true, next));
        let mask_from_before = [false, true].map(|next| read_where_a_loop_is_left(false, next));
        assert_eq!((mask_of_the_round, mask_from_before), ([0, 1], [0, 0]));
    }

    #[test]
    fn a_lane_the_card_removes_is_told_from_one_that_never_reads() {
        let read = |by_the_living: bool| {
            let mut k = Kit::new();
            let [entry, then, join] = [(); 3].map(|_| k.m.new_block());
            let (x, old) = (k.read(entry, 0), k.read(entry, 1));
            let live = k.odd(entry, x);
            let made = k.grown(entry, x);
            let kept = k.m.select(entry, live, made, old);
            let on = k.m.bool(true);
            let dead = k.m.bin(entry, Bin::Xor, live, on);
            let void = k.m.void();
            k.m.emit_dx_op(entry, "discard", Attr::NoUnwind, void, 82, &[dead]);
            let reads = if by_the_living { live } else { k.odd(entry, old) };
            k.m.terminate(entry, Term::CondBr(reads, then, join));
            k.write(then, 2, kept);
            k.m.terminate(then, Term::Br(join));
            k.m.terminate(join, Term::Ret);
            k.left()
        };
        assert_eq!([true, false].map(read), [0, 1]);
    }

    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> usize {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) % sides) as usize
        }
    }

    type Registers = [V; 7];

    fn joined(k: &mut Kit, block: usize, arms: [(usize, Registers); 2]) -> Registers {
        std::array::from_fn(|r| {
            let ty = k.m.type_of(arms[0].1[r]);
            let phi = k.m.phi(block, ty);
            k.m.set_phi(phi, arms.iter().map(|&(from, of)| (of[r], from)).collect());
            phi
        })
    }

    fn grow(k: &mut Kit, dice: &mut Dice, mut at: usize, mut now: Registers, depth: u32) -> (usize, Registers) {
        for _ in 0..4 + dice.roll(6) {
            let (a, x, y) = (dice.roll(4), now[dice.roll(4)], now[dice.roll(4)]);
            let (m, mask, other) = (4 + dice.roll(3), now[4 + dice.roll(3)], now[4 + dice.roll(3)]);
            match dice.roll(if depth == 0 { 9 } else { 13 }) {
                0..=2 => {
                    let made = k.grown(at, x);
                    let made = k.m.bin(at, Bin::Xor, made, y);
                    now[a] = k.m.select(at, mask, made, now[a]);
                }
                3 => now[m] = k.odd(at, x),
                4 | 5 => {
                    let own = k.odd(at, y);
                    let with = if dice.roll(2) == 0 { own } else { other };
                    now[m] = k.m.bin(at, if dice.roll(3) == 0 { Bin::Or } else { Bin::And }, mask, with);
                }
                6 => {
                    let on = k.m.bool(true);
                    now[m] = k.m.bin(at, Bin::Xor, mask, on);
                }
                7 => k.write(at, dice.roll(8) as u32, x),
                8 => {
                    let void = k.m.void();
                    k.m.emit_dx_op(at, "discard", Attr::NoUnwind, void, 82, &[mask]);
                }
                9..=11 => {
                    let [then, join] = [(); 2].map(|_| k.m.new_block());
                    let skipped = (at, now);
                    k.m.terminate(at, Term::CondBr(mask, then, join));
                    let ran = grow(k, dice, then, now, depth - 1);
                    k.m.terminate(ran.0, Term::Br(join));
                    now = joined(k, join, [skipped, ran]);
                    at = join;
                }
                _ => {
                    let [header, rest, exit] = [(); 3].map(|_| k.m.new_block());
                    let word = k.word;
                    k.m.terminate(at, Term::Br(header));
                    let round = k.m.phi(header, word);
                    let entered: Registers = std::array::from_fn(|r| {
                        let ty = k.m.type_of(now[r]);
                        k.m.phi(header, ty)
                    });
                    let left = grow(k, dice, header, entered, depth - 1);
                    k.m.terminate(left.0, Term::CondBr(left.1[4 + dice.roll(3)], rest, exit));
                    let turned = grow(k, dice, rest, left.1, 0);
                    let (one, last, none) = (k.m.i32(1), k.m.i32(4), k.m.i32(0));
                    let after = k.m.bin(turned.0, Bin::Add, round, one);
                    let more = k.m.cmp(turned.0, pred::IULT, after, last);
                    k.m.terminate(turned.0, Term::CondBr(more, header, exit));
                    k.m.set_phi(round, vec![(none, at), (after, turned.0)]);
                    for r in 0..now.len() {
                        k.m.set_phi(entered[r], vec![(now[r], at), (turned.1[r], turned.0)]);
                    }
                    now = joined(k, exit, [left, turned]);
                    at = exit;
                }
            }
        }
        (at, now)
    }

    #[test]
    fn programs_made_at_random_do_the_same() {
        let mut shorter = 0;
        for seed in 0..600 {
            let (mut k, mut dice) = (Kit::new(), Dice(seed));
            let [entry, then, join] = [(); 3].map(|_| k.m.new_block());
            let words: [V; 4] = std::array::from_fn(|r| k.read(entry, r as u32));
            let now = std::array::from_fn(|r| if r < 4 { words[r] } else { k.odd(entry, words[r - 4]) });
            let (at, now) = grow(&mut k, &mut dice, entry, now, 2);
            k.m.terminate(at, Term::CondBr(now[4], then, join));
            k.write(then, 0, now[0]);
            k.write(then, 1, now[1]);
            k.m.terminate(then, Term::Br(join));
            k.write(join, 2, now[2]);
            k.m.terminate(join, Term::Ret);
            k.m.drop_dead();
            let before = k.selects();
            shorter += usize::from(k.left() < before);
        }
        assert!(shorter > 200, "{shorter} of 600");
    }
}

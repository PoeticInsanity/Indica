// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::super::opt::{Effect, effect};
use super::super::{Bin, Cast, Const, Module, Op, Term, TypeDef, V, map_operands, successors};
use super::lanes::{Use, Uses};
use super::{Graph, code};

const DEEPEST: u32 = 64;
const ROUNDS: usize = 8;
const LOOKS: u32 = 512;
const LOW_HALF: u64 = 0xffff;
pub(super) const MEET_THE_QUAD: [i64; 10] = [60, 61, 64, 81, 83, 84, 85, 86, 222, 255];

enum Seen {
    As(V),
    Never,
    Join(u32, usize, Vec<(Seen, usize)>),
}

struct Ways<'m> {
    m: &'m Module,
    g: &'m Graph,
    home: Vec<usize>,
    looks: Cell<u32>,
}

impl<'m> Ways<'m> {
    fn new(m: &'m Module, g: &'m Graph) -> Self {
        let mut home = vec![usize::MAX; m.insts.len()];
        for &b in &g.rpo {
            m.blocks[b].phis.iter().chain(&m.blocks[b].body).for_each(|&i| home[i as usize] = b);
        }
        Ways { m, g, home, looks: Cell::new(0) }
    }

    fn onward(&self, from: usize, to: usize) -> bool {
        self.g.order[from] < self.g.order[to]
    }

    fn edge(&self, from: usize, to: usize) -> Vec<(V, bool)> {
        let mut known = self.m.conditions(self.g, from);
        if let Some(Term::CondBr(c, t, f)) = self.m.blocks[from].term
            && t != f
        {
            known.push((c, t == to));
        }
        known
    }

    fn clash(&self, some: &[(V, bool)], others: &[(V, bool)]) -> bool {
        let supposed = Supposed::new(self, some.to_vec());
        others.iter().any(|&(c, side)| supposed.truth(c) == Some(!side))
    }

    fn always_onward_to(&self, from: usize, to: usize) -> bool {
        let mut met = vec![from];
        let mut k = 0;
        while let Some(&b) = met.get(k) {
            k += 1;
            if b == to {
                continue;
            }
            for &next in successors(self.m.blocks[b].term).iter() {
                if !self.onward(b, next) {
                    return false;
                }
                if !met.contains(&next) {
                    met.push(next);
                }
            }
        }
        true
    }

    fn onward_since(&self, from: usize, to: usize) -> bool {
        let mut met = vec![to];
        let mut k = 0;
        while let Some(&b) = met.get(k) {
            k += 1;
            if b == from {
                continue;
            }
            for &before in &self.g.preds[b] {
                if !self.onward(before, b) {
                    return false;
                }
                if !met.contains(&before) {
                    met.push(before);
                }
            }
        }
        true
    }

    fn seen(&self, v: V, at: usize, known: &[(V, bool)], depth: u32) -> V {
        let V::Inst(p) = v else { return v };
        let op = &self.m.insts[p as usize].op;
        let home = self.home[p as usize];
        if depth > DEEPEST || !matches!(op, Op::Phi(_) | Op::Select(..)) || !self.onward_since(home, at) {
            return v;
        }
        let incoming = match op {
            Op::Phi(incoming) => incoming,
            Op::Select(c, a, b) => match Supposed::new(self, known.to_vec()).truth(*c) {
                Some(side) => return self.seen(if side { *a } else { *b }, at, known, depth + 1),
                None => return v,
            },
            _ => return v,
        };
        let mut only = None;
        for &(x, from) in incoming.iter().filter(|x| x.0 != v) {
            if !self.onward(from, home) {
                return v;
            }
            let way = self.edge(from, home);
            if self.clash(known, &way) || self.clash(&way, known) {
                continue;
            }
            let x = self.seen(x, from, &[known, &way].concat(), depth + 1);
            if only.is_some_and(|y| y != x) {
                return v;
            }
            only = Some(x);
        }
        let reaches = |x: &V| !matches!(x, V::Inst(i) if !self.g.dominates(self.home[*i as usize], at));
        only.filter(reaches).unwrap_or(v)
    }

    fn without_the_unseen(&self, v: V, at: usize, known: &[(V, bool)], carried: &[u32], depth: u32) -> Option<Seen> {
        let V::Inst(p) = v else { return None };
        let home = self.home[p as usize];
        let looks = self.looks.replace(self.looks.get() + 1);
        if depth > DEEPEST || looks > LOOKS || !carried.contains(&p) || !self.onward_since(home, at) {
            return None;
        }
        match &self.m.insts[p as usize].op {
            Op::Select(c, a, b) => {
                let side = Supposed::new(self, known.to_vec()).truth(*c)?;
                let x = if side { *a } else { *b };
                Some(self.without_the_unseen(x, at, known, carried, depth + 1).unwrap_or(Seen::As(x)))
            }
            Op::Phi(incoming) if incoming.iter().all(|x| self.onward(x.1, home)) => {
                let mut cut = false;
                let mut ways = Vec::new();
                for &(x, from) in incoming {
                    let way = self.edge(from, home);
                    let seen = if self.clash(known, &way) || self.clash(&way, known) {
                        matches!(x, V::Inst(i) if carried.contains(&i)).then_some(Seen::Never)
                    } else {
                        self.without_the_unseen(x, from, &[known, &way].concat(), carried, depth + 1)
                    };
                    cut |= seen.is_some();
                    ways.push((seen.unwrap_or(Seen::As(x)), from));
                }
                cut.then_some(Seen::Join(p, home, ways))
            }
            _ => None,
        }
    }
}

struct Supposed<'m> {
    ways: &'m Ways<'m>,
    known: Vec<(V, bool)>,
    seen: RefCell<HashMap<u32, Option<bool>>>,
}

impl<'m> Supposed<'m> {
    fn new(ways: &'m Ways<'m>, mut known: Vec<(V, bool)>) -> Self {
        let m = ways.m;
        let mut k = 0;
        while let Some(&(c, side)) = known.get(k) {
            k += 1;
            let V::Inst(i) = c else { continue };
            match m.insts[i as usize].op {
                Op::Bin(Bin::And, a, b) if side => known.extend([(a, true), (b, true)]),
                Op::Bin(Bin::Or, a, b) if !side => known.extend([(a, false), (b, false)]),
                Op::Bin(Bin::Xor, a, b) if m.int_value(b).is_some_and(|k| k & 1 != 0) => known.push((a, !side)),
                _ => {}
            }
        }
        Supposed { ways, known, seen: RefCell::default() }
    }

    fn truth(&self, v: V) -> Option<bool> {
        self.within(v, 0)
    }

    fn within(&self, v: V, depth: u32) -> Option<bool> {
        let m = self.ways.m;
        if let Some(k) = m.int_value(v) {
            return Some(k & 1 != 0);
        }
        if let Some(&(_, side)) = self.known.iter().find(|x| x.0 == v) {
            return Some(side);
        }
        let V::Inst(i) = v else { return None };
        if depth > DEEPEST {
            return None;
        }
        if let Some(&known) = self.seen.borrow().get(&i) {
            return known;
        }
        self.seen.borrow_mut().insert(i, None);
        let of = |v: V| self.within(v, depth + 1);
        let made = match &m.insts[i as usize].op {
            Op::Bin(Bin::And, a, b) => match (of(*a), of(*b)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            },
            Op::Bin(Bin::Or, a, b) => match (of(*a), of(*b)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            },
            Op::Bin(Bin::Xor, a, b) => of(*a).zip(of(*b)).map(|(a, b)| a ^ b),
            Op::Select(c, a, b) => match of(*c) {
                Some(true) => of(*a),
                Some(false) => of(*b),
                None => of(*a).filter(|&x| of(*b) == Some(x)),
            },
            Op::Phi(incoming) if incoming.iter().all(|x| self.ways.onward(x.1, self.ways.home[i as usize])) => {
                let first = incoming.first().and_then(|x| of(x.0));
                first.filter(|&x| incoming.iter().all(|y| of(y.0) == Some(x)))
            }
            &Op::Cmp(p, a, b) => self.known.iter().find_map(|&(c, side)| match c {
                V::Inst(k) => match m.insts[k as usize].op {
                    Op::Cmp(q, x, y) if (x, y) == (a, b) && q == p => Some(side),
                    Op::Cmp(q, x, y) if (x, y) == (a, b) && q == opposite(p) => Some(!side),
                    _ => None,
                },
                _ => None,
            }),
            _ => None,
        };
        self.seen.borrow_mut().insert(i, made);
        made
    }
}

fn opposite(p: u8) -> u8 {
    match p {
        0..=15 => 15 - p,
        32 | 33 => p ^ 1,
        34..=37 => 71 - p,
        _ => 79 - p,
    }
}

struct Unseen<'m> {
    ways: Ways<'m>,
    uses: &'m Uses,
    discards: Vec<(usize, V)>,
}

impl Unseen<'_> {
    fn holds(&self, s: &Supposed, block: usize, value: u32) -> bool {
        let g = self.ways.g;
        let meets = |b: usize| g.dominates(b, block) || (g.follows(b, block) && self.ways.always_onward_to(block, b));
        let thrown = self.discards.iter().any(|&(b, on)| meets(b) && s.truth(on) == Some(true));
        self.leaves_nothing(s, value, thrown)
    }

    fn leaves_nothing(&self, s: &Supposed, value: u32, thrown: bool) -> bool {
        let m = self.ways.m;
        let mut met = vec![value];
        let mut k = 0;
        while let Some(&t) = met.get(k) {
            k += 1;
            for &(user, block) in self.uses.of(t) {
                let next = match user {
                    Use::Branch => match m.blocks[block].term {
                        Some(Term::CondBr(c, ..)) if s.truth(c).is_some() => continue,
                        _ => return false,
                    },
                    Use::Join(p) if self.ways.onward(block, self.ways.home[p as usize]) => p,
                    Use::Join(_) => return false,
                    Use::Inst(i) => match m.insts[i as usize].op {
                        Op::Select(c, a, b) => match s.truth(c) {
                            Some(true) if a != V::Inst(t) => continue,
                            Some(false) if b != V::Inst(t) => continue,
                            _ => i,
                        },
                        _ => match m.op_code(i) {
                            Some(code::STORE_OUTPUT | code::DISCARD) if thrown => continue,
                            Some(c) if MEET_THE_QUAD.contains(&c) => return false,
                            _ if m.leaves_a_trace(i) || m.meets_other_lanes(i) => return false,
                            _ => i,
                        },
                    },
                };
                if !met.contains(&next) {
                    met.push(next);
                }
            }
        }
        true
    }
}

enum End {
    Select(u32, V),
    Edge(u32, usize),
}

type Place = (usize, u8);

#[derive(Clone, Copy, Default)]
struct Sum {
    of: Option<Place>,
    first: bool,
    by: [Option<usize>; 2],
}

impl Sum {
    fn with(self, other: Sum) -> Option<Sum> {
        let apart = !(self.first && other.first) && (0..2).all(|k| self.by[k].is_none() || other.by[k].is_none());
        (apart && self.of == other.of).then(|| Sum {
            of: self.of,
            first: self.first || other.first,
            by: [0, 1].map(|k| self.by[k].or(other.by[k])),
        })
    }

    fn whole(self) -> bool {
        self.first && self.by.iter().all(Option::is_some)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ordinary {
    pub(crate) input: usize,
    pub(crate) col: u8,
    pub(crate) weights: usize,
}

impl Module {
    pub(crate) fn input_reads(&self, wanted: i64) -> Vec<(u32, usize)> {
        let of = |i: u32| {
            let args = self.op_args(i);
            self.int_value(*args.get(1)?).and_then(|id| usize::try_from(id).ok()).map(|id| (i, id))
        };
        let all = self.blocks_in_order().into_iter().flat_map(|b| self.blocks[b].body.iter().copied());
        all.filter(|&i| self.op_code(i) == Some(wanted)).filter_map(of).collect()
    }

    fn meets_other_lanes(&self, i: u32) -> bool {
        matches!(&self.insts[i as usize].op, Op::Call(f, _) if effect(&self.funcs[*f as usize]) == Effect::Lanes)
    }

    pub(crate) fn settle_known_ways(&mut self, weights: &[usize], reads: &[u32]) {
        for _ in 0..ROUNDS {
            let g = self.graph();
            let uses = self.uses(&g);
            let found = self.known_ways(&Ways::new(self, &g), &uses, weights, reads);
            if found.is_empty() {
                return;
            }
            for (user, from, old, new) in found {
                let new = self.joined(new, old);
                match &mut self.insts[user as usize].op {
                    Op::Phi(incoming) => incoming.iter_mut().filter(|x| **x == (old, from)).for_each(|x| x.0 = new),
                    Op::Select(_, a, b) => [a, b].into_iter().filter(|side| **side == old).for_each(|side| *side = new),
                    op => map_operands(op, |v| {
                        if *v == old {
                            *v = new;
                        }
                    }),
                }
            }
            self.fold_same_selects();
        }
    }

    fn joined(&mut self, seen: Seen, old: V) -> V {
        match seen {
            Seen::As(v) => v,
            Seen::Never => match old {
                V::Inst(i) => self.nothing_like(i),
                v => v,
            },
            Seen::Join(p, home, ways) => {
                let phi = self.phi(home, self.insts[p as usize].ty);
                let incoming = ways.into_iter().map(|(way, from)| (self.joined(way, V::Inst(p)), from)).collect();
                self.set_phi(phi, incoming);
                phi
            }
        }
    }

    fn carriers(&self, uses: &Uses, weights: &[usize], reads: &[u32]) -> Vec<u32> {
        let mut carried = reads.to_vec();
        let mut k = 0;
        while let Some(&t) = carried.get(k) {
            k += 1;
            for &(user, _) in uses.of(t) {
                let next = match user {
                    Use::Join(p) => p,
                    Use::Inst(i) if self.carries(i, V::Inst(t), weights) => i,
                    _ => continue,
                };
                if !carried.contains(&next) {
                    carried.push(next);
                }
            }
        }
        carried
    }

    fn carries(&self, i: u32, old: V, weights: &[usize]) -> bool {
        match self.insts[i as usize].op {
            Op::Cast(Cast::Bitcast, _) => true,
            Op::Select(c, a, b) => a != b && c != old,
            _ => self.sum(V::Inst(i), weights, 0).is_some_and(|sum| !sum.whole()),
        }
    }

    fn known_ways(&self, ways: &Ways, uses: &Uses, weights: &[usize], reads: &[u32]) -> Vec<(u32, usize, V, Seen)> {
        let carried = self.carriers(uses, weights, reads);
        let mut out = Vec::new();
        for &t in &carried {
            let old = V::Inst(t);
            for &(user, block) in uses.of(t) {
                let (i, known) = match user {
                    Use::Branch => continue,
                    Use::Join(p) => (p, ways.edge(block, ways.home[p as usize])),
                    Use::Inst(i) => {
                        let mut known = self.conditions(ways.g, block);
                        if let Op::Select(c, a, b) = self.insts[i as usize].op
                            && a != b
                            && c != old
                        {
                            known.push((c, a == old));
                        }
                        (i, known)
                    }
                };
                let new = ways.seen(old, block, &known, 0);
                if new != old {
                    out.push((i, block, old, Seen::As(new)));
                    continue;
                }
                ways.looks.set(0);
                if let Some(new) = ways.without_the_unseen(old, block, &known, &carried, 0) {
                    out.push((i, block, old, new));
                }
            }
        }
        out
    }

    pub(crate) fn settle_unread_halves(&mut self, reads: &[u32]) {
        let g = self.graph();
        let uses = self.uses(&g);
        let user = |u: Use| match u {
            Use::Inst(i) | Use::Join(i) => Some(i),
            Use::Branch => None,
        };
        let through = |i: u32, t: u32, wanted: u64| match self.insts[i as usize].op {
            Op::Select(c, ..) if c == V::Inst(t) => None,
            Op::Phi(_) | Op::Select(..) | Op::Bin(Bin::Or | Bin::Xor, ..) => Some(wanted),
            Op::Cast(Cast::Bitcast | Cast::ZExt | Cast::Trunc, _) => Some(wanted),
            Op::Bin(Bin::And, a, b) => self.word_of(a).or(self.word_of(b)).map(|k| wanted & k),
            Op::Bin(Bin::Shl, _, n) => self.shift(n).map(|n| wanted >> n),
            Op::Bin(Bin::LShr, _, n) => self.shift(n).map(|n| wanted << n),
            _ => None,
        };
        let mut met = reads.to_vec();
        let mut k = 0;
        while let Some(&t) = met.get(k) {
            k += 1;
            for i in uses.of(t).iter().filter_map(|u| user(u.0)).filter(|&i| through(i, t, 0).is_some()) {
                if !met.contains(&i) {
                    met.push(i);
                }
            }
        }
        let mut wanted: HashMap<u32, u64> = met.iter().map(|&t| (t, 0)).collect();
        loop {
            let before = wanted.clone();
            for &t in met.iter().rev() {
                let of = |u: Use| match user(u).map(|i| (i, through(i, t, wanted.get(&i).copied().unwrap_or(u64::MAX)))) {
                    Some((_, Some(bits))) => bits,
                    Some((i, None)) if self.op_code(i) == Some(code::HALF_TO_FLOAT) => LOW_HALF,
                    _ => u64::MAX,
                };
                let all = uses.of(t).iter().fold(0, |all, u| all | of(u.0));
                wanted.insert(t, all & self.whole(V::Inst(t)));
            }
            if wanted == before {
                break;
            }
        }
        let (unread, read): (Vec<u32>, Vec<u32>) = met.into_iter().partition(|&t| wanted[&t] & self.possible(V::Inst(t)) == 0);
        let mut halves = Vec::new();
        for i in read.iter().flat_map(|&t| uses.of(t)).filter_map(|u| user(u.0)) {
            if self.op_code(i) == Some(code::HALF_TO_FLOAT) {
                halves.push((i, self.enough(self.op_args(i)[1], LOW_HALF)));
            }
        }
        for (i, half) in halves {
            if let Op::Call(_, args) = &mut self.insts[i as usize].op {
                args[1] = half;
            }
        }
        let with = unread.into_iter().map(|t| (t, self.nothing_like(t))).collect();
        self.replace_values(&with);
    }

    fn whole(&self, v: V) -> u64 {
        match self.types[self.type_of(v).0 as usize] {
            TypeDef::Int(bits) if bits < 64 => (1 << bits) - 1,
            TypeDef::Float => u32::MAX.into(),
            _ => u64::MAX,
        }
    }

    fn word_of(&self, v: V) -> Option<u64> {
        self.int_value(v).map(|k| k as u64 & self.whole(v))
    }

    fn shift(&self, v: V) -> Option<u64> {
        self.word_of(v).filter(|&n| n < 64)
    }

    fn possible(&self, v: V) -> u64 {
        let whole = self.whole(v);
        let V::Inst(i) = v else { return self.word_of(v).unwrap_or(whole) };
        whole
            & match self.insts[i as usize].op {
                Op::Bin(Bin::And, a, b) => self.word_of(a).or(self.word_of(b)).unwrap_or(whole),
                Op::Bin(Bin::Shl, _, n) => self.shift(n).map_or(whole, |n| whole << n),
                Op::Bin(Bin::LShr, _, n) => self.shift(n).map_or(whole, |n| whole >> n),
                Op::Cast(Cast::ZExt, x) => self.whole(x),
                _ => whole,
            }
    }

    fn enough(&self, v: V, wanted: u64) -> V {
        let V::Inst(i) = v else { return v };
        match self.insts[i as usize].op {
            Op::Bin(Bin::Or | Bin::Xor, a, b) if self.possible(a) & wanted == 0 => self.enough(b, wanted),
            Op::Bin(Bin::Or | Bin::Xor, a, b) if self.possible(b) & wanted == 0 => self.enough(a, wanted),
            _ => v,
        }
    }

    fn gives_a_float(&self, i: u32) -> bool {
        self.types[self.insts[i as usize].ty.0 as usize] == TypeDef::Float
    }

    fn nothing_like(&mut self, i: u32) -> V {
        let ty = self.insts[i as usize].ty;
        if matches!(self.types[ty.0 as usize], TypeDef::Int(_)) { self.int_const(ty, 0) } else { self.constant(ty, Const::Float(0)) }
    }

    pub(crate) fn settle_the_unseen(&mut self, weights: &[usize], reads: &[u32]) {
        let g = self.graph();
        let uses = self.uses(&g);
        let mut discards = Vec::new();
        for &b in &g.rpo {
            for &i in &self.blocks[b].body {
                if self.op_code(i) == Some(code::DISCARD) {
                    discards.push((b, self.op_args(i)[1]));
                }
            }
        }
        let mut starts = reads.to_vec();
        let of_sums = |t: u32| uses.of(t).iter().filter_map(|u| if let Use::Inst(i) = u.0 { Some(i) } else { None });
        let mut k = 0;
        while let Some(&t) = starts.get(k) {
            k += 1;
            for i in of_sums(t).filter(|&i| self.sum(V::Inst(i), weights, 0).is_some_and(|sum| !sum.whole())) {
                if !starts.contains(&i) {
                    starts.push(i);
                }
            }
        }
        let unseen = Unseen { ways: Ways::new(self, &g), uses: &uses, discards };
        let mut with = HashMap::new();
        let mut edges = Vec::new();
        for &start in &starts {
            for end in self.only_unseen(&unseen, weights, start).unwrap_or_default() {
                match end {
                    End::Select(i, other) => drop(with.insert(i, other)),
                    End::Edge(p, from) => edges.push((p, from)),
                }
            }
        }
        for (p, from) in edges {
            let zero = self.nothing_like(p);
            if let Op::Phi(incoming) = &mut self.insts[p as usize].op {
                incoming.iter_mut().filter(|x| x.1 == from).for_each(|x| x.0 = zero);
            }
        }
        self.replace_values(&with);
    }

    fn only_unseen(&self, unseen: &Unseen, weights: &[usize], start: u32) -> Option<Vec<End>> {
        let mut carried = vec![start];
        let mut out = Vec::new();
        let mut k = 0;
        while let Some(&t) = carried.get(k) {
            k += 1;
            for &(user, block) in unseen.uses.of(t) {
                let next = match user {
                    Use::Branch => return None,
                    Use::Join(p) => {
                        let to = unseen.ways.home[p as usize];
                        let known = || Supposed::new(&unseen.ways, unseen.ways.edge(block, to));
                        if unseen.ways.onward(block, to) && unseen.holds(&known(), to, p) {
                            out.push(End::Edge(p, block));
                            continue;
                        }
                        p
                    }
                    Use::Inst(i) => match self.insts[i as usize].op {
                        Op::Select(c, a, b) if c != V::Inst(t) && a != b => {
                            let side = a == V::Inst(t);
                            if unseen.holds(&Supposed::new(&unseen.ways, vec![(c, side)]), block, i) {
                                out.push(End::Select(i, if side { b } else { a }));
                                continue;
                            }
                            i
                        }
                        _ if self.sum(V::Inst(i), weights, 0).is_some() => continue,
                        _ if self.leaves_a_trace(i) || self.meets_other_lanes(i) => return None,
                        _ if self.op_code(i).is_some_and(|c| MEET_THE_QUAD.contains(&c)) => return None,
                        _ => i,
                    },
                };
                if !carried.contains(&next) {
                    carried.push(next);
                }
            }
        }
        Some(out)
    }

    pub(crate) fn ordinary_sums(&self, weights: &[usize]) -> HashMap<u32, Ordinary> {
        let mut out = HashMap::new();
        for i in self.blocks_in_order().into_iter().flat_map(|b| self.blocks[b].body.iter().copied()) {
            if matches!(self.insts[i as usize].op, Op::Cast(..)) || !self.gives_a_float(i) {
                continue;
            }
            let Some(Sum { of: Some((input, col)), first: true, by: [Some(a), Some(b)] }) = self.sum(V::Inst(i), weights, 0) else {
                continue;
            };
            if a == b {
                out.insert(i, Ordinary { input, col, weights: a });
            }
        }
        out
    }

    fn uncast(&self, mut v: V) -> V {
        while let V::Inst(i) = v
            && let Op::Cast(Cast::Bitcast, x) = self.insts[i as usize].op
        {
            v = x;
        }
        v
    }

    fn sum(&self, v: V, weights: &[usize], depth: u32) -> Option<Sum> {
        let V::Inst(i) = self.uncast(v) else { return None };
        if depth > 3 || !self.gives_a_float(i) {
            return None;
        }
        let sum = |v: V| self.sum(v, weights, depth + 1);
        let times = |a: V, b: V| self.share(a, b, weights).or_else(|| self.share(b, a, weights));
        match &self.insts[i as usize].op {
            Op::Bin(Bin::Mul, a, b) => times(*a, *b),
            Op::Bin(Bin::Add, a, b) => sum(*a)?.with(sum(*b)?),
            Op::Call(_, args) if self.op_code(i) == Some(code::MULTIPLY_ADD) => times(args[1], args[2])?.with(sum(args[3])?),
            Op::Call(..) => {
                let (of, corner) = self.corner(V::Inst(i))?;
                (corner == 0).then_some(Sum { of: Some(of), first: true, by: [None; 2] })
            }
            _ => None,
        }
    }

    fn share(&self, weight: V, apart: V, weights: &[usize]) -> Option<Sum> {
        let (V::Inst(w), V::Inst(d)) = (self.uncast(weight), self.uncast(apart)) else { return None };
        if self.op_code(w) != Some(code::LOAD_INPUT) {
            return None;
        }
        let args = self.op_args(w);
        let id = usize::try_from(self.int_value(args[1])?).ok().filter(|id| weights.contains(id))?;
        let k = self.int_value(args[3]).filter(|k| (1..3).contains(k))?;
        let Op::Bin(Bin::Sub, own, first) = self.insts[d as usize].op else { return None };
        if !self.gives_a_float(d) {
            return None;
        }
        let ((of, corner), (first, zero)) = (self.corner(own)?, self.corner(first)?);
        let mut by = [None; 2];
        by[k as usize - 1] = Some(id);
        (of == first && zero == 0 && corner == k).then_some(Sum { of: Some(of), first: false, by })
    }

    fn corner(&self, v: V) -> Option<(Place, i64)> {
        let V::Inst(i) = self.uncast(v) else { return None };
        if self.op_code(i) != Some(code::VERTEX_VALUE) {
            return None;
        }
        let args = self.op_args(i);
        let place = (usize::try_from(self.int_value(args[1])?).ok()?, self.int_value(args[3])? as u8);
        Some((place, self.int_value(args[4])?))
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use super::super::opt::{Effect, effect};
use super::super::{Bin, Cast, Module, Op, Term, TypeDef, V, for_each_operand, pred, successors};
use super::{Graph, WAVE, code};

const DEEPEST: u32 = 64;
const SAME_DEEPEST: u32 = 12;
const LONGEST_WAVE: i64 = 64;

struct Loop {
    header: usize,
    body: Vec<bool>,
    apart: bool,
}

pub(crate) struct Varying {
    pub(super) insts: Vec<bool>,
    home: Vec<usize>,
    loops: Vec<Loop>,
    pub(super) inside: Vec<Vec<usize>>,
}

impl Varying {
    pub(crate) fn at(&self, v: V, user: usize) -> bool {
        let V::Inst(i) = v else { return false };
        let home = self.home[i as usize];
        self.insts[i as usize]
            || (home != usize::MAX && self.inside[home].iter().any(|&l| self.loops[l].apart && !self.loops[l].body[user]))
    }

    fn left_apart(&self, i: u32, user: usize) -> bool {
        let home = self.home[i as usize];
        home == usize::MAX || self.inside[home].iter().any(|&l| self.loops[l].apart && !self.loops[l].body[user])
    }

    fn around(&self, b: usize) -> Option<&Loop> {
        self.inside[b].iter().map(|&l| &self.loops[l]).min_by_key(|l| l.body.iter().filter(|&&x| x).count())
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Lanes {
    pub(crate) threads: u32,
    pub(crate) wave: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Who {
    Itself,
    First,
    OfQuad(u32),
    Writer(usize),
}

#[derive(Debug, Clone)]
pub(crate) struct LaneRead {
    pub(crate) who: Who,
    pub(crate) read: u32,
    pub(crate) block: usize,
    pub(crate) from: Vec<(usize, u32)>,
}

impl LaneRead {
    pub(super) fn of(who: Who, read: u32, block: usize) -> Self {
        LaneRead { who, read, block, from: vec![(block, read)] }
    }
}

#[derive(Default)]
pub(super) struct Reads {
    pub(super) alike: Vec<(u32, V)>,
    pub(super) equal: Vec<(u32, V)>,
    pub(super) voted: Vec<(u32, bool)>,
    pub(super) left: Vec<LaneRead>,
}

impl Reads {
    pub(super) fn settled(&self) -> bool {
        self.alike.is_empty() && self.equal.is_empty()
    }
}

#[derive(Clone, Copy)]
pub(super) enum Use {
    Inst(u32),
    Join(u32),
    Branch,
}

pub(super) struct Uses(Vec<Vec<(Use, usize)>>);

impl Uses {
    pub(super) fn insts_of(&self, i: u32) -> Option<Vec<u32>> {
        self.of(i).iter().map(|(user, _)| if let Use::Inst(user) = user { Some(*user) } else { None }).collect()
    }

    pub(super) fn of(&self, i: u32) -> &[(Use, usize)] {
        &self.0[i as usize]
    }
}

struct Answers<K, T>(RefCell<HashMap<K, (u32, T)>>);

impl<K: Copy + Eq + Hash, T: Copy + PartialEq + Default> Answers<K, T> {
    fn new() -> Self {
        Answers(RefCell::new(HashMap::new()))
    }

    fn once(&self, asked: K, depth: u32, find: impl FnOnce() -> T) -> T {
        let known = self.0.borrow().get(&asked).copied();
        if let Some((from, answer)) = known
            && (answer != T::default() || from <= depth)
        {
            return answer;
        }
        let answer = find();
        self.0.borrow_mut().insert(asked, (depth, answer));
        answer
    }
}

struct Here<'m> {
    m: &'m Module,
    varying: &'m Varying,
    block: usize,
    known: Vec<(V, bool)>,
    truths: Answers<u32, Option<bool>>,
    likes: Answers<u32, bool>,
}

impl<'m> Here<'m> {
    fn at(m: &'m Module, g: &Graph, varying: &'m Varying, block: usize) -> Self {
        let mut known = m.conditions(g, block);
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
        Here { m, varying, block, known, truths: Answers::new(), likes: Answers::new() }
    }

    fn truth(&self, v: V, depth: u32) -> Option<bool> {
        if let Some(k) = self.m.int_value(v) {
            return Some(k & 1 != 0);
        }
        let V::Inst(i) = v else { return None };
        if depth > DEEPEST {
            return None;
        }
        self.truths.once(i, depth, || {
            if let Some(&(_, side)) = self.known.iter().find(|x| self.m.same_value(x.0, v, 0)) {
                return Some(side);
            }
            let of = |v: V| self.truth(v, depth + 1);
            match self.m.insts[i as usize].op {
                Op::Bin(Bin::And, a, b) => match (of(a), of(b)) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                },
                Op::Bin(Bin::Or, a, b) => match (of(a), of(b)) {
                    (Some(true), _) | (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                },
                Op::Bin(Bin::Xor, a, b) => Some(of(a)? ^ of(b)?),
                _ => None,
            }
        })
    }

    fn alike(&self, v: V, depth: u32) -> bool {
        let V::Inst(i) = v else { return true };
        if !self.varying.at(v, self.block) {
            return true;
        }
        if depth > DEEPEST || self.varying.left_apart(i, self.block) || self.m.own_to_a_lane(i) {
            return false;
        }
        self.likes.once(i, depth, || {
            if self.m.width(v) == Some(1) && self.truth(v, 0).is_some() {
                return true;
            }
            let alike = |v: V| self.alike(v, depth + 1);
            match &self.m.insts[i as usize].op {
                Op::Select(c, a, b) => match self.truth(*c, 0) {
                    Some(true) => alike(*a),
                    Some(false) => alike(*b),
                    None => alike(*c) && alike(*a) && alike(*b),
                },
                Op::Bin(Bin::And, a, b) if self.truth(*a, 0) == Some(true) => alike(*b),
                Op::Bin(Bin::And, a, b) if self.truth(*b, 0) == Some(true) => alike(*a),
                op @ (Op::Bin(..) | Op::Cast(..) | Op::Cmp(..) | Op::Extract(..) | Op::Call(..)) => {
                    let mut all = true;
                    for_each_operand(op, |x| all = all && alike(x));
                    all
                }
                _ => false,
            }
        })
    }
}

struct At<'m> {
    m: &'m Module,
    g: &'m Graph,
    varying: &'m Varying,
    block: usize,
    here: OnceCell<Here<'m>>,
    implied: Answers<(u32, bool), bool>,
}

impl At<'_> {
    fn truth(&self, v: V) -> Option<bool> {
        self.here.get_or_init(|| Here::at(self.m, self.g, self.varying, self.block)).truth(v, 0)
    }
}

struct Round<'m> {
    m: &'m Module,
    g: &'m Graph,
    lp: &'m Loop,
    uses: &'m Uses,
    compare: u32,
    own_turn: bool,
    bounded: Cell<bool>,
    taken: HashSet<(usize, usize)>,
    truths: Answers<u32, Option<bool>>,
    kept: Answers<(u32, u32), bool>,
}

#[derive(Default)]
struct Ways {
    back: Vec<usize>,
    out: bool,
    trace: bool,
}

impl<'m> Round<'m> {
    fn new(m: &'m Module, g: &'m Graph, lp: &'m Loop, uses: &'m Uses, compare: u32, own_turn: bool) -> Self {
        let (taken, truths, kept) = (HashSet::new(), Answers::new(), Answers::new());
        Round { m, g, lp, uses, compare, own_turn, bounded: Cell::new(false), taken, truths, kept }
    }

    fn ways(&mut self) -> Option<Ways> {
        let h = self.lp.header;
        let mut ways = Ways::default();
        for &b in &self.g.rpo[self.g.order[h]..] {
            if !self.lp.body[b] || (b != h && !self.g.preds[b].iter().any(|&p| self.taken.contains(&(p, b)))) {
                continue;
            }
            let blk = &self.m.blocks[b];
            ways.trace |= blk.body.iter().any(|&i| self.m.leaves_a_trace(i));
            let next = match blk.term {
                Some(Term::Br(t)) => [Some(t), None],
                Some(Term::CondBr(c, t, f)) => match self.truth(c, 0) {
                    Some(true) => [Some(t), None],
                    Some(false) => [Some(f), None],
                    None => [Some(t), Some(f)],
                },
                _ => return None,
            };
            for t in next.into_iter().flatten() {
                if t == h {
                    ways.back.push(b);
                } else if self.lp.body[t] {
                    self.taken.insert((b, t));
                } else {
                    ways.out = true;
                }
            }
        }
        Some(ways)
    }

    fn leaves(&mut self) -> bool {
        self.ways().is_some_and(|ways| ways.back.is_empty())
    }

    fn unchanged(&mut self) -> bool {
        let Some(Ways { back, out: false, trace: false }) = self.ways() else { return false };
        !back.is_empty()
            && self.m.blocks[self.lp.header].phis.iter().all(|&p| match &self.m.insts[p as usize].op {
                Op::Phi(incoming) => {
                    incoming.iter().filter(|x| back.contains(&x.1)).all(|x| self.stays(x.0, p, 0)) || self.counts_rounds(p)
                }
                _ => false,
            })
    }

    fn joined(&self, i: u32) -> Option<Vec<V>> {
        let b = self.g.rpo.iter().copied().find(|&b| self.m.blocks[b].phis.contains(&i))?;
        if b == self.lp.header || self.g.preds[b].iter().any(|&p| self.g.order[p] >= self.g.order[b]) {
            return None;
        }
        match &self.m.insts[i as usize].op {
            Op::Phi(incoming) => Some(incoming.iter().filter(|x| self.taken.contains(&(x.1, b))).map(|x| x.0).collect()),
            _ => None,
        }
    }

    fn truth(&self, v: V, depth: u32) -> Option<bool> {
        if let Some(k) = self.m.int_value(v) {
            return Some(k & 1 != 0);
        }
        let V::Inst(i) = v else { return None };
        if depth > DEEPEST {
            return None;
        }
        self.truths.once(i, depth, || {
            let of = |v: V| self.truth(v, depth + 1);
            match &self.m.insts[i as usize].op {
                Op::Cmp(p, ..) if i == self.compare => Some((*p == pred::EQ) == self.own_turn),
                Op::Cmp(..) => self.another_round(i),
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
                Op::Bin(Bin::Xor, a, b) => Some(of(*a)? ^ of(*b)?),
                Op::Select(c, a, b) => match of(*c) {
                    Some(true) => of(*a),
                    Some(false) => of(*b),
                    None => of(*a).filter(|&x| of(*b) == Some(x)),
                },
                Op::Phi(_) => {
                    let met = self.joined(i)?;
                    let first = of(*met.first()?)?;
                    met.iter().all(|&v| of(v) == Some(first)).then_some(first)
                }
                _ => None,
            }
        })
    }

    fn stays(&self, v: V, p: u32, depth: u32) -> bool {
        if v == V::Inst(p) {
            return true;
        }
        let V::Inst(i) = v else { return false };
        if depth > DEEPEST {
            return false;
        }
        self.kept.once((i, p), depth, || {
            let stays = |v: V| self.stays(v, p, depth + 1);
            match self.m.insts[i as usize].op {
                Op::Select(c, a, b) => match self.truth(c, 0) {
                    Some(true) => stays(a),
                    Some(false) => stays(b),
                    None => stays(a) && stays(b),
                },
                Op::Phi(_) => self.joined(i).is_some_and(|l| l.into_iter().all(stays)),
                _ => false,
            }
        })
    }

    fn another_round(&self, compare: u32) -> Option<bool> {
        let Op::Cmp(p @ (pred::IULT | pred::IUGE), V::Inst(next), most) = self.m.insts[compare as usize].op else { return None };
        let Op::Bin(Bin::Add, V::Inst(count), _) = self.m.insts[next as usize].op else { return None };
        let ours = self.m.round_limits.contains(&compare);
        let never_the_last = (ours || self.m.int_value(most).is_some_and(|k| k >= LONGEST_WAVE))
            && self.m.blocks[self.lp.header].phis.contains(&count)
            && self.starts_at_zero(count)
            && self.counts_rounds(count);
        self.bounded.set(self.bounded.get() || (never_the_last && !ours));
        never_the_last.then_some(p == pred::IULT)
    }

    fn starts_at_zero(&self, p: u32) -> bool {
        match &self.m.insts[p as usize].op {
            Op::Phi(incoming) => incoming.iter().filter(|x| !self.lp.body[x.1]).all(|x| self.m.int_value(x.0) == Some(0)),
            _ => false,
        }
    }

    fn counts_rounds(&self, p: u32) -> bool {
        let op = |i: u32| &self.m.insts[i as usize].op;
        self.uses.of(p).iter().all(|&(user, _)| {
            let Use::Inst(next) = user else { return false };
            matches!(*op(next), Op::Bin(Bin::Add, a, one) if a == V::Inst(p) && self.m.int_value(one) == Some(1))
                && self.uses.of(next).iter().all(|&(user, _)| match user {
                    Use::Join(q) => q == p,
                    Use::Inst(i) => match *op(i) {
                        Op::Cmp(pred::IULT | pred::IUGE, a, k) => a == V::Inst(next) && self.m.int_value(k).is_some(),
                        _ => false,
                    },
                    Use::Branch => false,
                })
        })
    }
}

impl Module {
    pub(crate) fn mark_round_limit(&mut self, v: V) {
        if let V::Inst(i) = v {
            self.round_limits.push(i);
        }
    }

    pub(crate) fn settle_lane_reads(&mut self, lanes: Lanes) -> Result<Vec<LaneRead>, &'static str> {
        loop {
            let g = self.graph();
            let varying = self.varying_in(&g);
            let reads = self.lane_reads(&g, &varying);
            if reads.settled() {
                let first = |r: &LaneRead| self.op_code(r.read) == Some(code::READ_LANE_FIRST);
                return if reads.left.iter().all(|r| first(r) && self.reached_with_the_first(&g, &varying, r.block, lanes)) {
                    Ok(reads.left)
                } else {
                    Err("a lane reads another lane's own value")
                };
            }
            let with = self.own_values(reads);
            self.replace_values(&with);
            self.fold_same_selects();
            self.settle_votes();
        }
    }

    pub(super) fn own_values(&mut self, Reads { alike, equal, voted, .. }: Reads) -> HashMap<u32, V> {
        let mut with: HashMap<u32, V> = alike.into_iter().chain(equal).collect();
        for (compare, on) in voted {
            with.insert(compare, self.bool(on));
        }
        with
    }

    pub(super) fn lane_reads(&self, g: &Graph, varying: &Varying) -> Reads {
        let mut reads = Reads::default();
        let mut uses = None;
        for &block in &g.rpo {
            for &read in &self.blocks[block].body {
                let Some(code::READ_LANE_FIRST | code::READ_LANE_AT) = self.op_code(read) else { continue };
                let value = self.op_args(read)[1];
                if !varying.at(value, block) || self.alike_there(g, varying, read, block) {
                    reads.alike.push((read, value));
                } else if let Some(voted) = self.equal_where_used(g, varying, uses.get_or_insert_with(|| self.uses(g)), read, value) {
                    reads.equal.push((read, value));
                    reads.voted.extend(voted);
                } else {
                    reads.left.push(LaneRead::of(Who::First, read, block));
                }
            }
        }
        reads
    }

    fn alike_there(&self, g: &Graph, varying: &Varying, read: u32, block: usize) -> bool {
        let args = self.op_args(read);
        let here = Here::at(self, g, varying, block);
        here.alike(args[1], 0) && args.get(2).is_none_or(|&lane| here.alike(lane, 0))
    }

    fn same_value(&self, a: V, b: V, depth: u32) -> bool {
        if a == b {
            return true;
        }
        let (V::Inst(i), V::Inst(j)) = (a, b) else { return false };
        if depth > SAME_DEEPEST || self.insts[i as usize].ty != self.insts[j as usize].ty {
            return false;
        }
        let same = |a: V, b: V| self.same_value(a, b, depth + 1);
        match (&self.insts[i as usize].op, &self.insts[j as usize].op) {
            (Op::Bin(p, a, b), Op::Bin(q, c, d)) => p == q && same(*a, *c) && same(*b, *d),
            (Op::Cast(p, a), Op::Cast(q, b)) => p == q && same(*a, *b),
            (Op::Cmp(p, a, b), Op::Cmp(q, c, d)) => p == q && same(*a, *c) && same(*b, *d),
            (Op::Select(a, b, c), Op::Select(d, e, f)) => same(*a, *d) && same(*b, *e) && same(*c, *f),
            (Op::Extract(a, p), Op::Extract(b, q)) => p == q && same(*a, *b),
            (Op::Call(f, a), Op::Call(g, b)) => {
                f == g
                    && effect(&self.funcs[*f as usize]) != Effect::Writes
                    && !self.own_to_a_lane(i)
                    && a.iter().zip(b).all(|(a, b)| same(*a, *b))
            }
            _ => false,
        }
    }

    pub(crate) fn settle_quad_reads(&mut self) -> Result<Vec<LaneRead>, &'static str> {
        let g = self.graph();
        let varying = self.varying_in(&g);
        let (mut with, mut left) = (HashMap::new(), Vec::new());
        for &block in &g.rpo {
            for &read in &self.blocks[block].body {
                if self.op_code(read) != Some(code::READ_QUAD_AT) {
                    continue;
                }
                let args = self.op_args(read);
                let (value, lane) = (args[1], self.int_value(args[2]).filter(|k| (0..4).contains(k)));
                if !varying.at(value, block) {
                    with.insert(read, value);
                } else if let Some(k) = lane.filter(|_| varying.inside[block].is_empty()) {
                    left.push(LaneRead::of(Who::OfQuad(k as u32), read, block));
                } else {
                    return Err("a lane reads its quad in a loop");
                }
            }
        }
        self.replace_values(&with);
        Ok(left)
    }

    pub(crate) fn given(&self, i: u32) -> V {
        match &self.insts[i as usize].op {
            Op::Store(_, v) => *v,
            Op::Call(_, args) => args[1],
            _ => V::Inst(i),
        }
    }

    pub(super) fn uses(&self, g: &Graph) -> Uses {
        let mut of = vec![Vec::new(); self.insts.len()];
        for &b in &g.rpo {
            let blk = &self.blocks[b];
            for &p in &blk.phis {
                if let Op::Phi(incoming) = &self.insts[p as usize].op {
                    for &(v, from) in incoming {
                        if let V::Inst(i) = v {
                            of[i as usize].push((Use::Join(p), from));
                        }
                    }
                }
            }
            for &i in &blk.body {
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(o) = v {
                        of[o as usize].push((Use::Inst(i), b));
                    }
                });
            }
            if let Some(Term::CondBr(V::Inst(c), ..)) = blk.term {
                of[c as usize].push((Use::Branch, b));
            }
        }
        Uses(of)
    }

    pub(super) fn leaves_a_trace(&self, i: u32) -> bool {
        match &self.insts[i as usize].op {
            Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => true,
            Op::Call(f, _) => effect(&self.funcs[*f as usize]) == Effect::Writes,
            _ => false,
        }
    }

    fn equal_where_used(&self, g: &Graph, varying: &Varying, uses: &Uses, read: u32, own: V) -> Option<Vec<(u32, bool)>> {
        let pair = (V::Inst(read), own);
        let at = |block: usize| At { m: self, g, varying, block, here: OnceCell::new(), implied: Answers::new() };
        let mut proven: Vec<usize> = Vec::new();
        for &b in &g.rpo {
            let Some(Term::CondBr(c, t, f)) = self.blocks[b].term else { continue };
            for (to, taken) in [(t, true), (f, false)] {
                if t != f && g.preds[to].len() == 1 && self.implies_equal(c, taken, pair, &at(b), 0) {
                    proven.push(to);
                }
            }
        }
        let covered = |b: usize| proven.iter().any(|&p| g.dominates(p, b));
        let (mut met, mut compared) = (vec![read], Vec::new());
        let mut k = 0;
        while let Some(&t) = met.get(k) {
            k += 1;
            for &(user, b) in uses.of(t) {
                if covered(b) {
                    continue;
                }
                let next = match user {
                    Use::Branch => return None,
                    Use::Join(p) => p,
                    Use::Inst(i) if self.compares(i, pair) => {
                        compared.push((i, b));
                        continue;
                    }
                    Use::Inst(i) if self.taken_when_equal(i, V::Inst(t), pair, &at(b)) => continue,
                    Use::Inst(i) if self.leaves_a_trace(i) => return None,
                    Use::Inst(i) => i,
                };
                if !met.contains(&next) {
                    met.push(next);
                }
            }
        }
        if compared.is_empty() && !uses.of(read).is_empty() {
            return None;
        }
        let mut voted = Vec::new();
        for (compare, b) in compared {
            let round = |lp, own_turn| Round::new(self, g, lp, uses, compare, own_turn);
            let a_turn_each = |lp| {
                let mut idle = round(lp, false);
                idle.unchanged() && (!idle.bounded.get() || round(lp, true).leaves())
            };
            if varying.around(b).is_some_and(a_turn_each) {
                continue;
            }
            if !self.only_votes(uses, compare) {
                return None;
            }
            let Op::Cmp(p, ..) = self.insts[compare as usize].op else { return None };
            voted.push((compare, p == pred::EQ));
        }
        Some(voted)
    }

    fn taken_when_equal(&self, i: u32, t: V, pair: (V, V), at: &At) -> bool {
        let Op::Select(c, a, b) = self.insts[i as usize].op else { return false };
        c != t && (a != t || self.implies_equal(c, true, pair, at, 0)) && (b != t || self.implies_equal(c, false, pair, at, 0))
    }

    fn compares(&self, i: u32, (read, own): (V, V)) -> bool {
        let Op::Cmp(pred::EQ | pred::NE, a, b) = self.insts[i as usize].op else { return false };
        let is = |v: V| v == own || self.same_value(v, own, 0);
        let these = |a: V, b: V| (a == read && is(b)) || (b == read && is(a));
        these(a, b)
            || self.two_words(a).zip(self.two_words(b)).is_some_and(|((low, high), (l, h))| these(low, l) || these(high, h))
    }

    fn two_words(&self, v: V) -> Option<(V, V)> {
        let op = |v: V| match v {
            V::Inst(i) => Some(&self.insts[i as usize].op),
            _ => None,
        };
        let word = |v: V| match *op(v)? {
            Op::Cast(Cast::ZExt, x) if self.width(x) == Some(32) && self.width(v) == Some(64) => Some(x),
            _ => None,
        };
        let above = |v: V| match *op(v)? {
            Op::Bin(Bin::Shl, x, k) if self.int_value(k) == Some(32) => word(x),
            _ => None,
        };
        match *op(v)? {
            Op::Bin(Bin::Or, a, b) => word(a).zip(above(b)).or_else(|| word(b).zip(above(a))),
            _ => None,
        }
    }

    fn implies_equal(&self, c: V, taken: bool, pair: (V, V), at: &At, depth: u32) -> bool {
        let V::Inst(i) = c else { return false };
        if depth > DEEPEST {
            return false;
        }
        at.implied.once((i, taken), depth, || {
            let implied = |c: V, taken: bool| self.implies_equal(c, taken, pair, at, depth + 1);
            match self.insts[i as usize].op {
                Op::Cmp(p, ..) if self.compares(i, pair) => (p == pred::EQ) == taken,
                Op::Cmp(p @ (pred::EQ | pred::NE), count, zero) if (p == pred::EQ) == taken && self.int_value(zero) == Some(0) => {
                    self.for_nobody_at_zero(count).is_some_and(|asked| implied(asked, false))
                }
                Op::Bin(Bin::And, a, b) if taken => implied(a, true) || implied(b, true),
                Op::Bin(Bin::Or, a, b) if !taken => implied(a, false) || implied(b, false),
                Op::Bin(Bin::Xor, a, b) if self.int_value(b).is_some_and(|k| k & 1 != 0) => implied(a, !taken),
                Op::Select(c, a, b) => {
                    let never = |v: V| self.int_value(v).map(|k| k & 1 != 0).or_else(|| at.truth(v)).is_some_and(|on| on != taken);
                    (never(b) && (implied(c, true) || implied(a, taken))) || (never(a) && (implied(c, false) || implied(b, taken)))
                }
                _ => false,
            }
        })
    }

    pub(super) fn reached_with_the_first(&self, g: &Graph, varying: &Varying, b: usize, lanes: Lanes) -> bool {
        varying.inside[b].is_empty()
            && g.rpo.iter().all(|&h| {
                let Some(Term::CondBr(c, t, f)) = self.blocks[h].term else { return true };
                if t == f || !varying.at(c, h) {
                    return true;
                }
                match (self.leads(g, h, t, b), self.leads(g, h, f, b)) {
                    (false, false) => true,
                    (true, true) => false,
                    (side, _) => self.holds_for_the_first(varying, h, c, side, lanes, 0),
                }
            })
    }

    pub(super) fn leads(&self, g: &Graph, h: usize, from: usize, to: usize) -> bool {
        let end = g.ipdom[h];
        let mut seen = vec![false; self.blocks.len()];
        let mut work = vec![from];
        while let Some(b) = work.pop() {
            if b == end || std::mem::replace(&mut seen[b], true) {
                continue;
            }
            if b == to {
                return true;
            }
            work.extend(successors(self.blocks[b].term).iter().copied());
        }
        false
    }

    fn holds_for_the_first(&self, varying: &Varying, b: usize, c: V, side: bool, lanes: Lanes, depth: u32) -> bool {
        let V::Inst(i) = c else { return true };
        if !varying.at(c, b) {
            return true;
        }
        if depth > DEEPEST {
            return false;
        }
        let holds = |c: V, side: bool| self.holds_for_the_first(varying, b, c, side, lanes, depth + 1);
        match self.insts[i as usize].op {
            Op::Bin(Bin::And | Bin::Or, x, y) => holds(x, side) && holds(y, side),
            Op::Bin(Bin::Xor, x, y) => self.int_value(y).is_some_and(|k| holds(x, side ^ (k & 1 != 0))),
            Op::Cmp(p, x, y) => {
                let low = match p {
                    pred::IULT | pred::IULE => side,
                    pred::IUGT | pred::IUGE => !side,
                    _ => return false,
                };
                match (varying.at(x, b), varying.at(y, b)) {
                    (true, false) => self.outermost_in_the_first(x, low, lanes),
                    (false, true) => self.outermost_in_the_first(y, !low, lanes),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn outermost_in_the_first(&self, v: V, low: bool, lanes: Lanes) -> bool {
        let of = |thread: u32| self.of_a_thread(v, Some(thread), &mut HashMap::new());
        (0..lanes.threads).step_by(lanes.wave as usize).all(|first| {
            let Some(own) = of(first) else { return false };
            (first..lanes.threads.min(first + lanes.wave)).all(|t| of(t).is_some_and(|x| if low { own <= x } else { own >= x }))
        })
    }

    fn width(&self, v: V) -> Option<u32> {
        match self.types[self.type_of(v).0 as usize] {
            TypeDef::Int(bits) => Some(bits),
            _ => None,
        }
    }

    pub(super) fn of_a_thread(&self, v: V, thread: Option<u32>, seen: &mut HashMap<u32, Option<u64>>) -> Option<u64> {
        let bits = self.width(v)?;
        let all = u64::MAX >> (64 - bits);
        let V::Inst(i) = v else { return self.int_value(v).map(|x| x as u64 & all) };
        if let Some(&known) = seen.get(&i) {
            return known;
        }
        seen.insert(i, None);
        let made = self.made_for_a_thread(i, bits, thread, seen).map(|x| x & all);
        seen.insert(i, made);
        made
    }

    fn made_for_a_thread(&self, i: u32, bits: u32, thread: Option<u32>, seen: &mut HashMap<u32, Option<u64>>) -> Option<u64> {
        let mut of = |v: V| self.of_a_thread(v, thread, seen);
        match &self.insts[i as usize].op {
            Op::Bin(op, a, b) => {
                let (x, y) = (of(*a)?, of(*b)?);
                let within = y < u64::from(bits);
                match op {
                    Bin::Add => Some(x.wrapping_add(y)),
                    Bin::Sub => Some(x.wrapping_sub(y)),
                    Bin::Mul => Some(x.wrapping_mul(y)),
                    Bin::UDiv => x.checked_div(y),
                    Bin::URem => x.checked_rem(y),
                    Bin::Shl => within.then(|| x << y),
                    Bin::LShr => within.then(|| x >> y),
                    Bin::And => Some(x & y),
                    Bin::Or => Some(x | y),
                    Bin::Xor => Some(x ^ y),
                    _ => None,
                }
            }
            Op::Cast(Cast::ZExt | Cast::Trunc, a) => of(*a),
            Op::Cmp(p @ (pred::EQ | pred::NE), a, b) if a == b && self.width(*a).is_some() => Some(u64::from(*p == pred::EQ)),
            Op::Cmp(p, a, b) => {
                let (x, y) = (of(*a)?, of(*b)?);
                let holds = match *p {
                    pred::EQ => x == y,
                    pred::NE => x != y,
                    pred::IUGT => x > y,
                    pred::IUGE => x >= y,
                    pred::IULT => x < y,
                    pred::IULE => x <= y,
                    _ => return None,
                };
                Some(u64::from(holds))
            }
            Op::Select(c, a, b) => {
                let taken = of(*c)? & 1 != 0;
                of(if taken { *a } else { *b })
            }
            Op::Call(_, args) => match self.op_code(i) {
                Some(code::FLAT_THREAD) => thread.map(u64::from),
                Some(code::THREAD_IN_GROUP) if self.int_value(args[1]) == Some(0) => thread.map(u64::from),
                Some(code::COUNT_BITS) => of(args[1]).map(|x| u64::from(x.count_ones())),
                _ => None,
            },
            _ => None,
        }
    }

    pub(crate) fn mark_unlike_indices(&mut self) {
        let g = self.graph();
        let varying = self.varying_in(&g);
        let mut unlike = Vec::new();
        for &b in &g.rpo {
            for &i in &self.blocks[b].body {
                let at = match self.op_code(i) {
                    Some(code::HANDLE_FROM_BINDING) => 2,
                    Some(code::HANDLE_FROM_HEAP) => 1,
                    _ => continue,
                };
                if varying.at(self.op_args(i)[at], b) {
                    unlike.push(i);
                }
            }
        }
        let yes = self.bool(true);
        for i in unlike {
            if let Op::Call(_, args) = &mut self.insts[i as usize].op
                && let Some(last) = args.last_mut()
            {
                *last = yes;
            }
        }
    }

    fn loops(&self, g: &Graph) -> Vec<Loop> {
        let mut out: Vec<Loop> = Vec::new();
        for &h in &g.rpo {
            let mut work: Vec<usize> = g.preds[h].iter().copied().filter(|&p| g.dominates(h, p)).collect();
            if work.is_empty() {
                continue;
            }
            let mut body = vec![false; self.blocks.len()];
            body[h] = true;
            while let Some(b) = work.pop() {
                if !std::mem::replace(&mut body[b], true) {
                    work.extend(g.preds[b].iter().copied());
                }
            }
            out.push(Loop { header: h, body, apart: false });
        }
        out
    }

    fn edges_out(&self, g: &Graph, body: &[bool]) -> Vec<(usize, usize)> {
        let mut ways = Vec::new();
        for &b in g.rpo.iter().filter(|&&b| body[b]) {
            ways.extend(successors(self.blocks[b].term).iter().filter(|&&s| !body[s]).map(|&s| (b, s)));
        }
        ways
    }

    fn joins_of(&self, g: &Graph, ways: &[(usize, usize)], end: usize) -> Vec<usize> {
        let mut label: HashMap<usize, usize> = HashMap::new();
        let mut round: HashMap<usize, usize> = HashMap::new();
        let mut joins = Vec::new();
        let reach = |label: &mut HashMap<usize, usize>, round: &mut HashMap<usize, usize>, joins: &mut Vec<usize>, from: usize, to: usize, with: usize| {
            let back = g.order[to] <= g.order[from];
            let seen = if back { round } else { label };
            match seen.get(&to) {
                None => {
                    seen.insert(to, with);
                }
                Some(&other) if other != with => {
                    seen.insert(to, to);
                    if !joins.contains(&to) {
                        joins.push(to);
                    }
                }
                Some(_) => {}
            }
        };
        for (k, &(from, to)) in ways.iter().enumerate() {
            reach(&mut label, &mut round, &mut joins, from, to, self.blocks.len() + k);
        }
        let first = ways.iter().map(|way| g.order[way.0] + 1).min().unwrap_or(g.rpo.len());
        for &x in g.rpo.iter().skip(first) {
            if x == end {
                break;
            }
            let Some(&with) = label.get(&x) else { continue };
            for &s in successors(self.blocks[x].term).iter() {
                reach(&mut label, &mut round, &mut joins, x, s, with);
            }
        }
        joins
    }

    pub(super) fn varying_in(&self, g: &Graph) -> Varying {
        let n = self.blocks.len();
        let mut home = vec![usize::MAX; self.insts.len()];
        for &b in &g.rpo {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                home[i as usize] = b;
            }
        }
        let loops = self.loops(g);
        let inside = (0..n).map(|b| (0..loops.len()).filter(|&l| loops[l].body[b]).collect()).collect();
        let mut v = Varying { insts: vec![false; self.insts.len()], home, loops, inside };
        let mut joined = vec![false; n];
        let mut split = vec![false; n];
        loop {
            let mut changed = false;
            for &b in &g.rpo {
                let blk = &self.blocks[b];
                for &i in blk.phis.iter().chain(&blk.body) {
                    if v.insts[i as usize] {
                        continue;
                    }
                    let op = &self.insts[i as usize].op;
                    let mut on = match op {
                        Op::Phi(_) => joined[b],
                        _ => self.own_to_a_lane(i),
                    };
                    match self.op_code(i) {
                        Some(code::READ_LANE_FIRST) => {}
                        Some(code::READ_LANE_AT) => on |= v.at(self.op_args(i)[2], b),
                        _ => for_each_operand(op, |x| on |= v.at(x, b)),
                    }
                    if on {
                        v.insts[i as usize] = true;
                        changed = true;
                    }
                }
                let Some(Term::CondBr(c, t, f)) = blk.term else { continue };
                if split[b] || t == f || !v.at(c, b) {
                    continue;
                }
                split[b] = true;
                changed = true;
                let end = g.ipdom[b];
                let mut joins = self.joins_of(g, &[(b, t), (b, f)], end);
                for l in v.inside[b].clone() {
                    if (end == n || !v.loops[l].body[end]) && !std::mem::replace(&mut v.loops[l].apart, true) {
                        joins.extend(self.joins_of(g, &self.edges_out(g, &v.loops[l].body), n));
                    }
                }
                joins.into_iter().for_each(|j| joined[j] = true);
            }
            if !changed {
                return v;
            }
        }
    }

    fn own_to_a_lane(&self, i: u32) -> bool {
        match &self.insts[i as usize].op {
            Op::AtomicRmw(..) | Op::CmpXchg(..) => true,
            Op::Load(p) => self.in_group_memory(*p),
            Op::Call(f, _) => match self.op_code(i) {
                Some(code::LOAD_INPUT | code::THREAD_ID | code::THREAD_IN_GROUP | code::FLAT_THREAD) => true,
                Some(code::LANE_COUNT | code::READ_LANE_FIRST | code::READ_LANE_AT) => false,
                Some(c) if WAVE.contains(&c) => true,
                _ => effect(&self.funcs[*f as usize]) == Effect::Writes,
            },
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{Attr, Ty};
    use super::*;

    const WHOLE: Lanes = Lanes { threads: 32, wave: 32 };

    struct Search {
        m: Module,
        word: Ty,
        thread: V,
        first: V,
        kept: V,
    }

    impl Search {
        fn new() -> Self {
            let mut m = Module::default();
            let (void, word) = (m.void(), m.int(32));
            let (main, one, two) = (m.func_ty(void, vec![]), m.func_ty(word, vec![word]), m.func_ty(word, vec![word, word]));
            for ty in [main, one, two] {
                m.ptr(ty);
            }
            m.function("main", main, None, true);
            let thread = m.function("dx.op.flattenedThreadIdInGroup.i32", one, Some(Attr::ReadNone), false);
            let first = m.function("dx.op.waveReadLaneFirst.i32", two, Some(Attr::NoUnwind), false);
            let kept = m.function("dx.op.bufferStore.i32", two, Some(Attr::NoUnwind), false);
            Search { m, word, thread, first, kept }
        }

        fn turns(&mut self, from: usize, head: usize, (met, missed): (usize, usize), own: bool) -> usize {
            let [body, next] = [(); 2].map(|_| self.m.new_block());
            let (zero, one, most, ask) = (self.m.i32(0), self.m.i32(1), self.m.i32(8), self.m.i32(code::FLAT_THREAD as u32));
            let sought = if own { self.m.call(from, self.thread, vec![ask]) } else { self.m.i32(5) };
            let turn = self.m.phi(head, self.word);
            let more = self.m.cmp(head, pred::IULT, turn, most);
            self.m.terminate(head, Term::CondBr(more, body, missed));
            let here = self.m.cmp(body, pred::EQ, turn, sought);
            self.m.terminate(body, Term::CondBr(here, met, next));
            let after = self.m.bin(next, Bin::Add, turn, one);
            self.m.terminate(next, Term::Br(head));
            self.m.set_phi(turn, vec![(zero, from), (after, next)]);
            body
        }

        fn chosen(&mut self, block: usize, ways: &[(u32, usize)]) -> V {
            let found = self.m.phi(block, self.word);
            let ways = ways.iter().map(|&(x, from)| (self.m.i32(x), from)).collect();
            self.m.set_phi(found, ways);
            found
        }

        fn reads_left(mut self, block: usize, found: V) -> usize {
            let (zero, ask) = (self.m.i32(0), self.m.i32(code::READ_LANE_FIRST as u32));
            let read = self.m.call(block, self.first, vec![ask, found]);
            self.m.call(block, self.kept, vec![zero, read]);
            self.m.terminate(block, Term::Ret);
            self.m.settle_lane_reads(WHOLE).expect("a read that the first thread answers").len()
        }
    }

    #[test]
    fn what_a_search_says_is_a_thread_s_own_when_the_threads_leave_it_in_different_rounds() {
        for own in [false, true] {
            let mut s = Search::new();
            let [start, head, out] = [(); 3].map(|_| s.m.new_block());
            s.m.terminate(start, Term::Br(head));
            let body = s.turns(start, head, (out, out), own);
            let found = s.chosen(out, &[(1, body), (0, head)]);
            assert_eq!(s.reads_left(out, found), usize::from(own));
        }
    }

    #[test]
    fn so_is_what_it_says_to_the_next_round_of_the_loop_around_it() {
        for own in [false, true] {
            let mut s = Search::new();
            let [start, around, head, met, missed, out] = [(); 6].map(|_| s.m.new_block());
            s.m.terminate(start, Term::Br(around));
            let found = s.chosen(around, &[(0, start), (1, met), (0, missed)]);
            let round = s.m.phi(around, s.word);
            let (zero, one, most) = (s.m.i32(0), s.m.i32(1), s.m.i32(4));
            let after = s.m.bin(around, Bin::Add, round, one);
            s.m.set_phi(round, vec![(zero, start), (after, met), (after, missed)]);
            let more = s.m.cmp(around, pred::IULT, round, most);
            s.m.terminate(around, Term::CondBr(more, head, out));
            s.turns(around, head, (met, missed), own);
            for b in [met, missed] {
                s.m.terminate(b, Term::Br(around));
            }
            assert_eq!(s.reads_left(out, found), usize::from(own));
        }
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use super::super::opt::{Effect, effect};
use super::super::{
    Bin, Cast, Const, Inst, Module, Op, Term, Ty, TypeDef, V, code, for_each_operand, map_operands, pred, successors,
};
use super::{NOWHERE, Why};

mod flow;
mod reach;
mod shape;

use flow::{ENDLESS, Flow};
use reach::Reach;
use shape::Shape;

const DRAW: u8 = 0;
const COPY: u8 = 1;
const OWN: u8 = 2;

const MATHS: std::ops::RangeInclusive<i64> = 6..=56;
const PRODUCT: i64 = 42;
const ROW: i64 = 59;
const TYPED_LOAD: i64 = 68;
const RAW_LOAD: i64 = 139;

const A_VALUE: u32 = 6;
const MOST_VALUES: usize = 250;
const MOST_KEYS: usize = 4;

pub(crate) const NO_LOOP: Why = "no single loop with every output";
pub(crate) const NO_COPY: Why = "nothing that depends on the copy alone";
pub(crate) const NO_PART: Why = "no part of the loop that opens with a test of the thread";
pub(crate) const TOO_LITTLE: Why = "too little work to keep";
pub(crate) const TOO_MANY: Why = "too many values to keep";
pub(crate) const NO_WAY_OUT: Why = "a loop with more than one way out";
pub(crate) const UNKEPT: Why = "a value that no register holds";
pub(crate) const UNSOUND: Why = "a program that no longer holds together";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kept {
    pub price: u32,
    pub spared: u32,
    pub reads: u32,
    pub values: u32,
    pub again: u32,
    pub keys: u32,
    pub blocks: u32,
    pub loops: u32,
    pub guard: u32,
}

struct Part {
    entry: usize,
    from: usize,
    blocks: Vec<usize>,
    inside: Vec<bool>,
    price: u32,
}

struct Choice {
    values: Vec<u32>,
    each: Vec<bool>,
    aside: Vec<bool>,
    moved: Vec<usize>,
}

struct Aside {
    guard: usize,
    end: usize,
    join: usize,
    twin: Vec<usize>,
    stays: Vec<usize>,
}

fn way(c: V, t: usize, f: usize) -> Term {
    if t == f { Term::Br(t) } else { Term::CondBr(c, t, f) }
}

impl Module {
    pub(in crate::emit) fn keep_by_copy(&self, least: u32) -> Result<(Module, Kept), Why> {
        let mut m = self.clone();
        m.fields_beside_their_source();
        let shape = m.main_round()?;
        let mut copies = m.copies(&shape);
        while !copies.is_empty() {
            let level = m.levels(&shape, &copies);
            let part = m.dearest_part(&shape, &level)?;
            let held = copies.len();
            copies.retain(|&i| !part.inside[shape.place[i as usize]]);
            if copies.len() != held {
                continue;
            }
            let shared = part.blocks.iter().flat_map(|&b| &m.blocks[b].body).filter(|&&i| level[i as usize] != OWN);
            if shared.map(|&i| m.price(i)).sum::<u32>() < least {
                return Err(TOO_LITTLE);
            }
            let choice = m.choose(&shape, &part, &level)?;
            let kept = m.keep(&shape, &part, &level, &choice)?;
            if kept.spared < least {
                return Err(TOO_LITTLE);
            }
            m.forget_unreached();
            m.forget_unused();
            return if m.holds_together() { Ok((m, kept)) } else { Err(UNSOUND) };
        }
        Err(NO_COPY)
    }

    fn fields_beside_their_source(&mut self) {
        let order = self.tree().order;
        let field = |m: &Module, i: u32| match m.insts[i as usize].op {
            Op::Extract(V::Inst(from), _) => Some(from),
            _ => None,
        };
        let mut fields: HashMap<u32, Vec<u32>> = HashMap::new();
        for &i in order.iter().flat_map(|&b| &self.blocks[b].body) {
            if let Some(from) = field(self, i) {
                fields.entry(from).or_default().push(i);
            }
        }
        for &b in &order {
            let (mut body, mut next) = (Vec::with_capacity(self.blocks[b].body.len()), Vec::new());
            for &i in self.blocks[b].body.iter().filter(|&&i| field(self, i).is_none()) {
                next.push(i);
                while let Some(i) = next.pop() {
                    body.push(i);
                    next.extend(fields.get(&i).into_iter().flatten().rev());
                }
            }
            self.blocks[b].body = body;
        }
    }

    fn copies(&self, shape: &Shape) -> HashSet<u32> {
        let level = self.levels(shape, &HashSet::new());
        let mut number = vec![false; self.insts.len()];
        for &b in &shape.tree.order {
            for &i in &self.blocks[b].phis {
                number[i as usize] = b == shape.header;
            }
            for &i in &self.blocks[b].body {
                let whole = match &self.insts[i as usize].op {
                    Op::Bin(..) | Op::Cmp(..) | Op::Select(..) | Op::Cast(..) | Op::Extract(..) => true,
                    Op::Call(..) => self.op_code(i).is_some_and(|c| MATHS.contains(&c)),
                    _ => false,
                };
                let (mut own, mut other) = (false, false);
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(j) = v {
                        own |= number[j as usize];
                        other |= !number[j as usize] && level[j as usize] != DRAW;
                    }
                });
                number[i as usize] = matches!(self.op_code(i), Some(code::FLAT_THREAD | code::THREAD_IN_GROUP))
                    || whole && own && !other;
            }
        }
        let numbered = |v: V| matches!(v, V::Inst(i) if number[i as usize]);
        let common = |v: V| matches!(v, V::Inst(i) if level[i as usize] == DRAW);
        let (mut quotients, mut below) = (HashSet::new(), HashSet::new());
        for &i in shape.tree.order.iter().filter(|&&b| shape.inside[b]).flat_map(|&b| &self.blocks[b].body) {
            let found = match self.insts[i as usize].op {
                Op::Bin(Bin::UDiv, a, by) => numbered(a) && common(by),
                Op::Extract(V::Inst(from), 0) if self.op_code(from) == Some(PRODUCT) => {
                    let args = self.op_args(from);
                    numbered(args[1]) && common(args[2]) || numbered(args[2]) && common(args[1])
                }
                Op::Select(_, V::Inst(up), V::Inst(down)) => {
                    let next = quotients.contains(&down) && self.one_more(up, V::Inst(down));
                    if next {
                        below.insert(down);
                    }
                    next
                }
                _ => false,
            };
            if found {
                quotients.insert(i);
            }
        }
        quotients.retain(|i| !below.contains(i));
        quotients
    }

    fn one_more(&self, i: u32, than: V) -> bool {
        matches!(self.insts[i as usize].op, Op::Bin(Bin::Add, a, b)
            if a == than && self.int_value(b) == Some(1) || b == than && self.int_value(a) == Some(1))
    }

    fn levels(&self, shape: &Shape, copies: &HashSet<u32>) -> Vec<u8> {
        let mut level = vec![DRAW; self.insts.len()];
        let mut mixed = vec![false; self.blocks.len()];
        let of = |v: V, level: &[u8]| match v {
            V::Inst(i) => level[i as usize],
            _ => DRAW,
        };
        loop {
            let mut changed = true;
            while changed {
                changed = false;
                for &b in &shape.tree.order {
                    for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                        let mut most = DRAW;
                        for_each_operand(&self.insts[i as usize].op, |v| most = most.max(of(v, &level)));
                        let now = match &self.insts[i as usize].op {
                            _ if copies.contains(&i) => COPY,
                            _ if mixed[b] => OWN,
                            Op::Phi(_) if b == shape.header => OWN,
                            Op::Phi(_) => shape.joined[b].iter().fold(most, |most, &d| match self.blocks[d].term {
                                Some(Term::CondBr(c, ..)) => most.max(of(c, &level)),
                                _ => most,
                            }),
                            Op::Load(p) if !self.in_a_constant_table(*p) => OWN,
                            Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => OWN,
                            Op::Call(f, _) => match self.op_code(i) {
                                Some(code::FLAT_THREAD | code::THREAD_IN_GROUP | code::THREAD_ID) => OWN,
                                Some(code::READ_LANE_FIRST) if most != DRAW => OWN,
                                Some(code::READ_LANE_FIRST) => DRAW,
                                _ => match effect(&self.funcs[*f as usize]) {
                                    Effect::Pure | Effect::Reads => most,
                                    Effect::Lanes | Effect::Writes => OWN,
                                },
                            },
                            _ => most,
                        };
                        if now > level[i as usize] {
                            level[i as usize] = now;
                            changed = true;
                        }
                    }
                }
            }
            let own = |b: usize| {
                let block = &self.blocks[b];
                block.phis.iter().chain(&block.body).any(|&i| level[i as usize] == OWN)
                    || matches!(block.term, Some(Term::CondBr(c, ..)) if of(c, &level) == OWN)
            };
            let parted: Vec<usize> = shape
                .inner
                .iter()
                .filter(|r| !mixed[r.header] && (0..mixed.len()).any(|b| r.inside[b] && own(b)))
                .flat_map(|r| (0..r.inside.len()).filter(|&b| r.inside[b]))
                .collect();
            if parted.is_empty() {
                for block in &self.blocks {
                    let asked = if let Some(Term::CondBr(c, ..)) = block.term { of(c, &level) } else { DRAW };
                    level.push(asked);
                }
                return level;
            }
            parted.into_iter().for_each(|b| mixed[b] = true);
        }
    }

    fn price(&self, i: u32) -> u32 {
        match &self.insts[i as usize].op {
            Op::Phi(_) | Op::Extract(..) | Op::Gep(..) | Op::Load(_) | Op::Cast(Cast::Bitcast, _) => 0,
            Op::Call(f, args) => match self.op_code(i) {
                _ if self.is_handle(i) => 0,
                Some(ROW) => 0,
                Some(RAW_LOAD) => 3 * args.get(4).and_then(|&k| self.int_value(k)).map_or(4, |k| (k & 15).count_ones()),
                Some(TYPED_LOAD) => 8,
                _ if effect(&self.funcs[*f as usize]) == Effect::Reads => 32,
                _ => 1,
            },
            _ => 1,
        }
    }

    fn dearest_part(&self, shape: &Shape, level: &[u8]) -> Result<Part, Why> {
        let own = |b: usize| level[self.insts.len() + b] == OWN;
        let mut best: Option<Part> = None;
        for &entry in shape.tree.order.iter().filter(|&&b| shape.inside[b] && b != shape.header) {
            let &[from] = &shape.tree.preds[entry][..] else { continue };
            if !own(from) || shape.inner.iter().any(|r| r.inside[entry]) {
                continue;
            }
            let below = |b: usize| shape.inside[b] && b != shape.latch && shape.tree.dominates(entry, b);
            let below: Vec<usize> = shape.tree.order.iter().copied().filter(|&b| below(b)).collect();
            let mut inside = vec![false; self.blocks.len()];
            below.iter().for_each(|&b| inside[b] = true);
            let mut work: Vec<usize> = below.iter().copied().filter(|&b| own(b)).collect();
            while let Some(d) = work.pop() {
                for &b in below.iter().filter(|&&b| shape.deciders[b].contains(&d)) {
                    if std::mem::replace(&mut inside[b], false) {
                        work.push(b);
                    }
                }
            }
            if !inside[entry] {
                continue;
            }
            let blocks: Vec<usize> = below.into_iter().filter(|&b| inside[b]).collect();
            let all = blocks.iter().flat_map(|&b| &self.blocks[b].body);
            let price = all.filter(|&&i| level[i as usize] == COPY).map(|&i| self.price(i)).sum();
            if best.as_ref().is_none_or(|p| p.price < price) {
                best = Some(Part { entry, from, blocks, inside, price });
            }
        }
        best.ok_or(NO_PART)
    }

    fn held(&self, i: u32) -> bool {
        let ty = &self.types[self.insts[i as usize].ty.0 as usize];
        matches!(ty, TypeDef::Int(_) | TypeDef::Half | TypeDef::Float)
    }

    fn needs(&self, shape: &Shape, unit: usize) -> Vec<usize> {
        let n = shape.place.len();
        let mut needs = Vec::new();
        let mut add = |v: V| {
            if let V::Inst(i) = v {
                needs.push(i as usize);
            }
        };
        let b = if unit < n {
            for_each_operand(&self.insts[unit].op, add);
            shape.place[unit]
        } else {
            if let Some(Term::CondBr(c, ..)) = self.blocks[unit - n].term {
                add(c);
            }
            unit - n
        };
        needs.extend(shape.deciders[b].iter().map(|d| n + d));
        if unit < n && matches!(self.insts[unit].op, Op::Phi(_)) {
            needs.extend(shape.joined[b].iter().map(|d| n + d));
        }
        needs
    }

    fn cut(&self, shape: &Shape, part: &Part, level: &[u8]) -> Result<(Vec<u32>, Vec<bool>), Why> {
        let (n, units) = (shape.place.len(), level.len());
        let place = |u: usize| if u < n { shape.place[u] } else { u - n };
        let ours: Vec<bool> = (0..units).map(|u| level[u] != OWN && part.inside.get(place(u)) == Some(&true)).collect();
        let (source, sink, rounds) = (2 * units, 2 * units + 1, 2 * units + 2);
        let round = |u: usize| Some(shape.round[place(u)]).filter(|&k| k != NOWHERE);
        let seat = |u: usize| round(u).map_or(u, |k| rounds + k);
        let mut flow = Flow::new(rounds + shape.inner.len());
        let mut asked = Vec::new();
        for &b in &shape.tree.order {
            let block = &self.blocks[b];
            for u in block.phis.iter().chain(&block.body).map(|&i| i as usize).chain([n + b]) {
                let needs = self.needs(shape, u).into_iter().filter(|&v| ours[v]);
                if !ours[u] {
                    asked.extend(needs);
                    continue;
                }
                let price = if u < n { self.price(u as u32) } else { 0 };
                flow.join(source, seat(u), if round(u).is_none() { price } else { ENDLESS });
                flow.join(seat(u), units + u, if u < n && self.held(u as u32) { A_VALUE } else { ENDLESS });
                for v in needs.filter(|&v| seat(v) != seat(u)) {
                    flow.join(units + v, seat(u), ENDLESS);
                }
            }
        }
        for &u in &asked {
            flow.join(units + u, sink, ENDLESS);
        }
        let aside = flow.fill(source, sink).ok_or(UNKEPT)?;
        let mut each: Vec<bool> = ours.iter().map(|ours| !ours).collect();
        let mut seen = vec![false; units];
        let mut values = Vec::new();
        while let Some(u) = asked.pop() {
            if std::mem::replace(&mut seen[u], true) {
                continue;
            }
            if aside[seat(u)] {
                values.push(u as u32);
            } else {
                each[u] = true;
                asked.extend(self.needs(shape, u).into_iter().filter(|&v| ours[v]));
            }
        }
        values.sort_unstable();
        Ok((values, each))
    }

    fn choose(&self, shape: &Shape, part: &Part, level: &[u8]) -> Result<Choice, Why> {
        let (values, each) = self.cut(shape, part, level)?;
        let (n, blocks) = (shape.place.len(), self.blocks.len());
        let mut aside = vec![false; n + blocks];
        let mut moved = vec![NOWHERE; blocks];
        let mut work: Vec<usize> = values.iter().map(|&i| i as usize).collect();
        while let Some(u) = work.pop() {
            let b = if u < n { shape.place[u] } else { u - n };
            if part.inside.get(b) != Some(&true) || std::mem::replace(&mut aside[u], true) {
                continue;
            }
            if level[u] == OWN {
                return Err(UNSOUND);
            }
            work.extend(self.needs(shape, u));
            let k = shape.round[b];
            if k != NOWHERE && moved[b] == NOWHERE {
                for x in (0..blocks).filter(|&x| shape.inner[k].inside[x]) {
                    moved[x] = k;
                    work.extend(self.blocks[x].phis.iter().chain(&self.blocks[x].body).map(|&i| i as usize));
                    work.push(n + x);
                }
            }
        }
        Ok(Choice { values, each, aside, moved })
    }

    fn make_twice(&mut self, part: &Part, choice: &Choice) -> HashMap<u32, V> {
        let mut with = HashMap::new();
        for &b in &part.blocks {
            let both = |i: &u32| choice.aside[*i as usize] && choice.each[*i as usize];
            for i in self.blocks[b].phis.clone().into_iter().filter(both) {
                let Inst { ty, op } = self.insts[i as usize].clone();
                let copy = self.phi(b, ty);
                if let Op::Phi(incoming) = op {
                    self.set_phi(copy, incoming);
                }
                with.insert(i, copy);
            }
            for i in std::mem::take(&mut self.blocks[b].body) {
                self.blocks[b].body.push(i);
                if both(&i) {
                    let Inst { ty, op } = self.insts[i as usize].clone();
                    let copy = self.push(b, ty, op);
                    if self.exact_fp.contains(&i) {
                        self.keep_exact(copy);
                    }
                    with.insert(i, copy);
                }
            }
        }
        with
    }

    fn keys(&self, shape: &Shape, part: &Part, level: &[u8], choice: &Choice) -> Result<Vec<u32>, Why> {
        let mut keys = Vec::new();
        for u in (0..choice.aside.len()).filter(|&u| choice.aside[u]) {
            for v in self.needs(shape, u) {
                let outside = v < shape.place.len() && part.inside.get(shape.place[v]) != Some(&true);
                if outside && level[v] != DRAW && !keys.contains(&(v as u32)) {
                    keys.push(v as u32);
                }
            }
        }
        let compared =
            |i: u32| matches!(self.types[self.insts[i as usize].ty.0 as usize], TypeDef::Int(_) | TypeDef::Float);
        if keys.iter().any(|&i| level[i as usize] != COPY || !compared(i)) {
            return Err(UNKEPT);
        }
        if keys.len() > MOST_KEYS { Err(TOO_MANY) } else { Ok(keys) }
    }

    fn put_aside(&mut self, shape: &Shape, part: &Part, choice: &Choice) -> Result<Aside, Why> {
        let Choice { each, aside, moved, .. } = choice;
        let n = shape.place.len();
        let stays = |b: usize| moved[b] == NOWHERE;
        let mut ways_out = Vec::new();
        for (k, round) in shape.inner.iter().enumerate().filter(|(k, _)| moved.contains(k)) {
            let mut out = Vec::new();
            for b in (0..moved.len()).filter(|&b| moved[b] == k) {
                out.extend(successors(self.blocks[b].term).iter().filter(|&&s| moved[s] != k).map(|&s| (b, s)));
            }
            let &[(from, to)] = &out[..] else { return Err(NO_WAY_OUT) };
            ways_out.push((round.header, from, to));
        }

        let (guard, end, join) = (self.new_block(), self.new_block(), self.new_block());
        let mut twin = vec![NOWHERE; self.blocks.len()];
        twin[part.from] = guard;
        for &b in &part.blocks {
            twin[b] = if stays(b) { self.new_block() } else { b };
        }
        let to = |mut t: usize| {
            while t != NOWHERE && t != shape.latch && !part.inside[t] && shape.tree.dominates(part.entry, t) {
                t = shape.after[t];
            }
            if t != NOWHERE && part.inside[t] { twin[t] } else { end }
        };
        let goes = |i: &u32| (*i as usize) < n && aside[*i as usize];
        let holds = |i: &u32| (*i as usize) >= n || each[*i as usize] && !aside[*i as usize];
        for &b in &part.blocks {
            let block = std::mem::take(&mut self.blocks[b]);
            let (phis, body): (Vec<u32>, Vec<u32>) =
                (block.phis.iter().copied().filter(goes).collect(), block.body.iter().copied().filter(goes).collect());
            for &i in &phis {
                if let Op::Phi(incoming) = &mut self.insts[i as usize].op {
                    incoming.iter_mut().for_each(|x| x.1 = twin[x.1]);
                }
            }
            let along = |t: usize| if stays(b) || moved[t] != moved[b] { to(t) } else { t };
            let term = match block.term {
                Some(Term::Br(t)) => Some(Term::Br(along(t))),
                Some(Term::CondBr(c, t, f)) if aside[n + b] => Some(way(c, along(t), along(f))),
                Some(Term::CondBr(..)) => Some(Term::Br(to(shape.after[b]))),
                other => other,
            };
            let there = &mut self.blocks[b];
            there.phis = block.phis.into_iter().filter(holds).collect();
            there.body = block.body.into_iter().filter(holds).collect();
            there.term = block.term;
            let there = &mut self.blocks[twin[b]];
            (there.phis, there.body, there.term) = (phis, body, term);
        }
        let sure = self.bool(true);
        self.terminate(guard, Term::CondBr(sure, twin[part.entry], join));
        self.terminate(end, Term::Br(join));
        self.terminate(join, Term::Br(part.entry));

        let hops: HashMap<usize, usize> = ways_out.iter().map(|&(header, ..)| (header, self.new_block())).collect();
        let on = |t: usize| hops.get(&t).copied().unwrap_or(t);
        let stays: Vec<usize> = shape.tree.order.iter().copied().filter(|&b| shape.inside[b] && stays(b)).collect();
        for &b in &stays {
            self.blocks[b].term = match self.blocks[b].term {
                Some(Term::Br(t)) => Some(Term::Br(on(t))),
                Some(Term::CondBr(c, t, f)) => Some(Term::CondBr(c, on(t), on(f))),
                other => other,
            };
        }
        for (header, from, to) in ways_out {
            self.terminate(hops[&header], Term::Br(on(to)));
            if moved[to] == NOWHERE {
                self.comes_from(to, from, hops[&header]);
            }
        }
        let entered = |t: usize| if t == part.entry { guard } else { t };
        self.blocks[part.from].term = match self.blocks[part.from].term {
            Some(Term::CondBr(c, t, f)) => Some(Term::CondBr(c, entered(t), entered(f))),
            other => other,
        };
        self.comes_from(part.entry, part.from, join);
        for &b in part.blocks.iter().filter(|&&b| moved[b] == NOWHERE && !each[n + b]) {
            self.blocks[b].term = Some(Term::Br(on(shape.after[b])));
        }
        Ok(Aside { guard, end, join, twin, stays })
    }

    fn comes_from(&mut self, b: usize, from: usize, instead: usize) {
        for i in self.blocks[b].phis.clone() {
            if let Op::Phi(incoming) = &mut self.insts[i as usize].op {
                incoming.iter_mut().filter(|x| x.1 == from).for_each(|x| x.1 = instead);
            }
        }
    }

    fn nothing_of(&mut self, ty: Ty) -> Result<V, Why> {
        let zero = match self.types[ty.0 as usize] {
            TypeDef::Int(_) => Const::Int(0),
            TypeDef::Half | TypeDef::Float => Const::Float(0),
            _ => return Err(UNKEPT),
        };
        Ok(self.constant(ty, zero))
    }

    fn keep(&mut self, shape: &Shape, part: &Part, level: &[u8], choice: &Choice) -> Result<Kept, Why> {
        let keys = self.keys(shape, part, level, choice)?;
        let values = &choice.values;
        if values.len() > MOST_VALUES {
            return Err(TOO_MANY);
        }
        let price = |i: usize| self.price(i as u32);
        let spared: u32 = (0..shape.place.len()).filter(|&i| choice.aside[i] && !choice.each[i]).map(price).sum();
        let spared = spared.saturating_sub(A_VALUE * values.len() as u32);
        let mut with = self.make_twice(part, choice);
        #[cfg(feature = "test-kernels")]
        super::probe::made_twice(&with);
        let again = with.len();
        let Aside { guard, end, join, twin, stays } = self.put_aside(shape, part, choice)?;
        let start = twin[part.entry];
        let kinds: Vec<Ty> = values.iter().map(|&i| self.insts[i as usize].ty).collect();
        let nothings = kinds.iter().map(|&ty| self.nothing_of(ty)).collect::<Result<Vec<V>, Why>>()?;
        let now: Vec<V> = kinds.iter().map(|&ty| self.phi(join, ty)).collect();
        with.extend(values.iter().copied().zip(now.iter().copied()));
        for b in stays {
            self.use_instead(b, &with);
        }

        let tree = self.tree();
        let mut among = vec![false; self.blocks.len()];
        part.blocks.iter().map(|&b| twin[b]).chain([end]).for_each(|b| among[b] = true);
        let mut made: HashMap<usize, Reach> = HashMap::new();
        let mut fresh = Vec::with_capacity(values.len());
        for (k, &i) in values.iter().enumerate() {
            let from = twin[shape.place[i as usize]];
            let reach = made.entry(from).or_insert_with(|| self.reach(&tree, &among, start, from));
            let there = reach.values(self, &tree.preds, kinds[k], nothings[k], V::Inst(i));
            fresh.push(*there.get(reach.at_end[end]).ok_or(UNSOUND)?);
        }

        let mut among = shape.inside.clone();
        among.resize(self.blocks.len(), true);
        let round = self.reach(&tree, &among, shape.header, join);
        let carry = |m: &mut Module, ty: Ty, first: V, made: V| -> Result<V, Why> {
            let held = m.phi(shape.header, ty);
            let there = round.values(m, &tree.preds, ty, held, made);
            let back = *there.get(round.at_end[shape.latch]).ok_or(UNSOUND)?;
            m.set_phi(held, vec![(first, shape.before), (back, shape.latch)]);
            Ok(held)
        };
        let (bit, word) = (self.int(1), self.int(32));
        let (yes, no) = (self.bool(true), self.bool(false));
        let mut need = carry(self, bit, yes, no)?;
        for &i in &keys {
            let ty = self.insts[i as usize].ty;
            let nothing = self.nothing_of(ty)?;
            let mut sides = [V::Inst(i), carry(self, ty, nothing, V::Inst(i))?];
            if matches!(self.types[ty.0 as usize], TypeDef::Float) {
                sides = sides.map(|v| self.cast(guard, Cast::Bitcast, v, word));
            }
            let other = self.cmp(guard, pred::NE, sides[0], sides[1]);
            need = self.bin(guard, Bin::Or, need, other);
        }
        self.terminate(guard, Term::CondBr(need, start, join));
        for (k, &x) in now.iter().enumerate() {
            let held = carry(self, kinds[k], nothings[k], x)?;
            self.set_phi(x, vec![(fresh[k], end), (held, guard)]);
        }

        let all = || part.blocks.iter().flat_map(|&b| &self.blocks[twin[b]].body);
        Ok(Kept {
            price: all().map(|&i| self.price(i)).sum(),
            spared,
            reads: all().filter(|&&i| self.reads_memory(i)).count() as u32,
            values: values.len() as u32,
            again: again as u32,
            keys: keys.len() as u32,
            blocks: part.blocks.len() as u32,
            loops: (0..shape.inner.len()).filter(|k| choice.moved.contains(k)).count() as u32,
            guard: guard as u32,
        })
    }

    fn use_instead(&mut self, b: usize, with: &HashMap<u32, V>) {
        let instead = |v: &mut V| {
            if let V::Inst(i) = v
                && let Some(&w) = with.get(i)
            {
                *v = w;
            }
        };
        for i in self.blocks[b].phis.iter().chain(&self.blocks[b].body).copied().collect::<Vec<_>>() {
            map_operands(&mut self.insts[i as usize].op, instead);
        }
        if let Some(Term::CondBr(c, ..)) = &mut self.blocks[b].term {
            instead(c);
        }
    }

    pub(super) fn holds_together(&self) -> bool {
        let tree = self.tree();
        let mut place = vec![(NOWHERE, 0); self.insts.len()];
        for &b in &tree.order {
            for &i in &self.blocks[b].phis {
                place[i as usize] = (b, 0);
            }
            for (k, &i) in self.blocks[b].body.iter().enumerate() {
                place[i as usize] = (b, k + 1);
            }
        }
        let there = |v: V, b: usize, at: usize| match v {
            V::Inst(i) => {
                let (from, k) = place[i as usize];
                from != NOWHERE && if from == b { k < at } else { tree.dominates(from, b) }
            }
            _ => true,
        };
        tree.order.iter().all(|&b| {
            let block = &self.blocks[b];
            let joins = block.phis.iter().all(|&i| match &self.insts[i as usize].op {
                Op::Phi(incoming) => {
                    incoming.len() == tree.preds[b].len()
                        && tree.preds[b].iter().all(|p| incoming.iter().any(|x| x.1 == *p))
                        && incoming.iter().all(|&(v, p)| tree.preds[b].contains(&p) && there(v, p, usize::MAX))
                }
                _ => false,
            });
            let body = block.body.iter().enumerate().all(|(k, &i)| {
                let mut all = !matches!(self.insts[i as usize].op, Op::Phi(_));
                for_each_operand(&self.insts[i as usize].op, |v| all &= there(v, b, k + 1));
                all
            });
            joins && body && !matches!(block.term, Some(Term::CondBr(c, ..)) if !there(c, b, usize::MAX))
        })
    }
}

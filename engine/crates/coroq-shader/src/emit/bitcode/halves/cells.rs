// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use super::super::interp::{self, Val, Worker};
use super::super::pairs::{
    FLAT_THREAD_ID, GROUP_SPACE, THREAD_ID, THREAD_ID_IN_GROUP, WAVE_ACTIVE_OP, WAVE_ALL, WAVE_ALL_BIT_COUNT, WAVE_ANY, WAVE_BALLOT,
    WAVE_IS_FIRST_LANE, WAVE_LANE_COUNT, WAVE_LANE_INDEX, WAVE_PREFIX_BIT_COUNT, WAVE_PREFIX_OP, WAVE_READ_AT, WAVE_READ_FIRST,
};
use super::super::{Bin, Module, Op, Rmw, Term, TypeDef, V, for_each_operand, pred};
use super::{Access, Numbers, SHARED, SUM_DEPTH, TURNS, Unit, Use};

const CONSOLE_WAVE: usize = 64;
const HALF: usize = 32;
const GROUP_ID: i64 = 94;
const TURNS_TRIED: u64 = 5;
const SHORT: usize = 400;
const LONG: usize = 3000;
const FAR: u64 = 1 << 14;
const GROUP_BITS: u32 = 8;
const ELEMENT_BYTES: [u64; 5] = [1, 2, 4, 8, 16];

#[derive(Clone, Copy)]
enum Listed {
    By(u64),
    First,
    Second,
    Far,
}

struct Sample {
    bits: u32,
    floats: bool,
    listed: Listed,
}

const fn sample(bits: u32, floats: bool, listed: Listed) -> Sample {
    Sample { bits, floats, listed }
}

const SAMPLES: [Sample; 8] = [
    sample(6, false, Listed::By(1)),
    sample(12, false, Listed::First),
    sample(14, false, Listed::Second),
    sample(12, false, Listed::By(4)),
    sample(14, false, Listed::Far),
    sample(6, true, Listed::First),
    sample(12, true, Listed::Second),
    sample(12, true, Listed::By(1)),
];

#[derive(Clone, Copy)]
pub(super) struct Group {
    pub size: [u32; 3],
    pub one_wave: bool,
}

#[derive(Clone, Copy)]
enum How {
    Lane(i64, usize),
    Group,
    Worked,
    Choice(V, V, V),
    Pick,
    Turn(usize, V, V),
    Wave(i64),
    Traded(V, V, V),
    Is(bool),
    Start,
    Listed,
    Handed,
    Unknown,
}

#[derive(Clone, Default)]
struct Sources {
    drawn: BTreeSet<u64>,
    lost: BTreeSet<u32>,
    listed: bool,
    lane: bool,
}

#[derive(Clone, Default)]
struct Row {
    of: Sources,
    at: Vec<Option<u64>>,
}

pub(super) struct Cells {
    place: Vec<Row>,
    values: Vec<Row>,
    runs: Vec<bool>,
    keys: Vec<Vec<(u64, usize)>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Meets {
    Never,
    Perhaps,
    Surely,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Sure {
    ListedTwice,
    Perhaps,
    AtTimes,
    Always,
}

pub(super) struct Meeting {
    pub halves: bool,
    pub sure: Sure,
    lanes: [usize; 2],
    drawn: u32,
    at: Vec<Option<u64>>,
}

impl fmt::Display for Meeting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at: Vec<String> = self.at.iter().map(|x| x.map_or("?".to_owned(), |x| x.to_string())).collect();
        write!(f, "lanes {} and {} at {}", self.lanes[0], self.lanes[1], at.join(","))?;
        if self.sure == Sure::Always { Ok(()) } else { write!(f, " in draws {:08b}", self.drawn.reverse_bits() >> 24) }
    }
}

pub(super) struct Lanes<'m, 'n> {
    m: &'m Module,
    group: Group,
    varies: Vec<bool>,
    preds: Vec<Vec<usize>>,
    idom: Vec<usize>,
    home: Vec<usize>,
    heads: Vec<bool>,
    rank: Vec<u32>,
    apart: [HashSet<usize>; 2],
    lds: i64,
    active: HashMap<usize, Vec<bool>>,
    worker: Worker<'m>,
    numbers: &'n mut Numbers<'m>,
}

fn drawn_group_id(axis: usize) -> u64 {
    u64::MAX - axis as u64
}

fn key(what: u64, leaf: u64, sample: usize) -> u64 {
    what.wrapping_mul(97).wrapping_add(leaf).wrapping_mul(SAMPLES.len() as u64).wrapping_add(sample as u64)
}

impl Module {
    fn view_start(&self, i: u32) -> bool {
        let op = |v: V| match v {
            V::Inst(i) => Some(&self.insts[i as usize].op),
            _ => None,
        };
        let is = |v: V, k: i64| self.int_value(v) == Some(k);
        let Op::Select(raw, start, _) = self.insts[i as usize].op else { return false };
        let (Some(&Op::Cmp(pred::NE, top, zero)), Some(&Op::Bin(Bin::Shl, slot, by))) = (op(raw), op(start)) else {
            return false;
        };
        let Some(&Op::Bin(Bin::LShr, of, bit)) = op(top) else { return false };
        of == slot && is(zero, 0) && is(by, 4) && is(bit, 31)
    }

    fn hands_out(&self, i: u32) -> bool {
        match (self.dx_code(i), &self.insts[i as usize].op) {
            (Some(70), _) | (None, Op::AtomicRmw(Rmw::Add, ..)) => true,
            (Some(78), Op::Call(_, args)) => self.int_value(args[2]) == Some(0),
            _ => false,
        }
    }

    fn reads_one_list(&self, i: u32) -> bool {
        let Op::Call(_, args) = &self.insts[i as usize].op else { return false };
        match self.dx_code(i) {
            Some(66 | 68 | 139) => self.read_only(args[1]),
            Some(70 | 78 | 79 | 110..=123 | 135 | 136 | 179..=215) | None => false,
            Some(_) => true,
        }
    }
}

impl Group {
    fn lanes(&self) -> usize {
        (self.size.iter().product::<u32>() as usize).min(CONSOLE_WAVE)
    }

    fn half(&self) -> usize {
        if self.one_wave { self.lanes().max(1) } else { HALF }
    }

    fn thread(&self, lane: usize) -> [u64; 3] {
        let [x, y, _] = self.size.map(|n| n.max(1) as usize);
        [lane % x, lane / x % y, lane / (x * y)].map(|k| k as u64)
    }
}

impl<'m, 'n> Lanes<'m, 'n> {
    pub(super) fn new(
        m: &'m Module,
        group: Group,
        apart: [HashSet<usize>; 2],
        lds: i64,
        numbers: &'n mut Numbers<'m>,
    ) -> Self {
        let (rpo, preds, idom) = m.analyze();
        let (mut rank, mut home) = (vec![u32::MAX; m.insts.len()], vec![0; m.insts.len()]);
        let body = rpo.iter().flat_map(|&b| m.blocks[b].phis.iter().chain(&m.blocks[b].body).map(move |&i| (i as usize, b)));
        for ((i, b), k) in body.zip(0..) {
            (rank[i], home[i]) = (k, b);
        }
        let mut heads = vec![false; m.blocks.len()];
        let mut passed = heads.clone();
        for &b in &rpo {
            heads[b] = preds[b].iter().any(|&p| !passed[p]);
            passed[b] = true;
        }
        let varies = m.varying(group.size.iter().product());
        let (active, worker) = (HashMap::new(), Worker::new(m));
        Self { m, group, varies, preds, idom, home, heads, rank, apart, lds, active, worker, numbers }
    }

    fn how_made(&mut self, i: u32) -> How {
        let m = self.m;
        if let Op::Phi(edges) = &m.insts[i as usize].op {
            if let Some((c, a, b)) = self.choice(i, edges) {
                return How::Choice(c, a, b);
            }
            return match self.counter(i, edges) {
                _ if !self.heads[self.home[i as usize]] => How::Pick,
                Some((first, step)) => How::Turn(self.home[i as usize], first, step),
                None => How::Unknown,
            };
        }
        if let &Op::Load(p) = &m.insts[i as usize].op
            && let Some((to, value, from)) = self.traded(i, p)
        {
            return How::Traded(to, value, from);
        }
        let axis = |args: &[V]| args.get(1).and_then(|&v| m.int_value(v)).map_or(0, |k| k.clamp(0, 2) as usize);
        match (m.dx_code(i), &m.insts[i as usize].op) {
            (Some(code @ (THREAD_ID | GROUP_ID | THREAD_ID_IN_GROUP)), Op::Call(_, args)) => How::Lane(code, axis(args)),
            (Some(code @ (FLAT_THREAD_ID | WAVE_LANE_INDEX | WAVE_LANE_COUNT)), _) => How::Lane(code, 0),
            (
                Some(
                    code @ (WAVE_IS_FIRST_LANE | WAVE_ANY | WAVE_ALL | WAVE_BALLOT | WAVE_READ_AT | WAVE_READ_FIRST | WAVE_ACTIVE_OP
                    | WAVE_PREFIX_OP | WAVE_ALL_BIT_COUNT | WAVE_PREFIX_BIT_COUNT),
                ),
                _,
            ) => How::Wave(code),
            (Some(code), _) if interp::arithmetic(code) => How::Worked,
            (None, Op::Select(..)) if m.view_start(i) => How::Start,
            (None, Op::Bin(..) | Op::Cast(..) | Op::Cmp(..) | Op::Select(..) | Op::Extract(..)) => How::Worked,
            _ => {
                let n = self.numbers.number(V::Inst(i));
                let from = self.numbers.from[n as usize];
                match () {
                    _ if !self.varies[i as usize] && from & (SHARED | TURNS) == 0 => How::Group,
                    _ if m.reads_one_list(i) => How::Listed,
                    _ if m.hands_out(i) => How::Handed,
                    _ => How::Unknown,
                }
            }
        }
    }

    fn traded(&self, i: u32, p: V) -> Option<(V, V, V)> {
        let (m, from) = (self.m, self.m.place_of(p)?);
        if m.lowest_of(from, SUM_DEPTH) < self.lds {
            return None;
        }
        let body = &m.blocks[self.home[i as usize]].body;
        let at = body.iter().position(|&x| x == i)?;
        let (to, value) = body[..at].iter().rev().find_map(|&x| match m.insts[x as usize].op {
            Op::Store(to, value) if m.space_of(to) == Some(GROUP_SPACE) => Some((to, value)),
            _ => None,
        })?;
        Some((m.place_of(to)?, value, from))
    }

    fn choice(&self, i: u32, edges: &[(V, usize)]) -> Option<(V, V, V)> {
        let (join, idom) = (self.home[i as usize], &self.idom);
        let Some(Term::CondBr(c, t, f)) = self.m.blocks[idom[join]].term else { return None };
        if t == f || self.heads[join] {
            return None;
        }
        let side = |p: usize| {
            let mut to = if p == idom[join] { join } else { p };
            while to != join && idom[to] != idom[join] {
                to = idom[to];
            }
            let alone = to == join || self.preds[to] == [idom[join]];
            [t, f].iter().position(|&x| alone && x == to)
        };
        let mut values = [None; 2];
        for &(v, p) in edges {
            let known = &mut values[side(p)?];
            if known.is_some_and(|k| k != v) {
                return None;
            }
            *known = Some(v);
        }
        Some((c, values[0]?, values[1]?))
    }

    fn counter(&mut self, i: u32, edges: &[(V, usize)]) -> Option<(V, V)> {
        let head = self.home[i as usize];
        let within = |mut b: usize| {
            while b != head && self.idom[b] != b {
                b = self.idom[b];
            }
            b == head
        };
        let mut values = [None; 2];
        for &(v, p) in edges {
            let known = &mut values[usize::from(within(p))];
            if known.is_some_and(|k| k != v) {
                return None;
            }
            *known = Some(v);
        }
        let (first, V::Inst(next)) = (values[0]?, values[1]?) else { return None };
        let step = match self.m.insts[next as usize].op {
            Op::Bin(Bin::Add, a, b) if a == V::Inst(i) => b,
            Op::Bin(Bin::Add, a, b) if b == V::Inst(i) => a,
            _ => return None,
        };
        if matches!(step, V::Inst(x) if self.rank[x as usize] > self.rank[i as usize]) {
            return None;
        }
        let n = self.numbers.number(step);
        (self.numbers.from[n as usize] & (SHARED | TURNS) == 0).then_some((first, step))
    }

    fn operands(&self, i: u32, how: How) -> Vec<V> {
        let op = &self.m.insts[i as usize].op;
        let mut all = Vec::new();
        match how {
            How::Worked | How::Pick | How::Wave(_) | How::Listed => for_each_operand(op, |v| all.push(v)),
            How::Choice(a, b, c) | How::Traded(a, b, c) => all.extend([a, b, c]),
            How::Turn(_, first, step) => all.extend([first, step]),
            _ => {}
        }
        all.retain(|v| matches!(v, V::Inst(_)));
        all
    }

    fn slice(&mut self, asked: &[V], when: &[(V, bool)]) -> Vec<(u32, How)> {
        let mut made: HashMap<u32, How> = HashMap::new();
        let mut work: Vec<V> = asked.to_vec();
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else { continue };
            if made.contains_key(&i) {
                continue;
            }
            let how = when.iter().find(|w| w.0 == v).map_or_else(|| self.how_made(i), |w| How::Is(w.1));
            made.insert(i, how);
            work.extend(self.operands(i, how));
        }
        let mut order: Vec<(u32, How)> = made.into_iter().collect();
        order.sort_unstable_by_key(|&(i, _)| self.rank[i as usize]);
        order
    }

    fn sources(&mut self, order: &[(u32, How)]) -> HashMap<u32, Sources> {
        let mut from: HashMap<u32, Sources> = HashMap::new();
        for &(i, how) in order {
            let mut own = Sources::default();
            if !matches!(how, How::Listed) {
                for v in self.operands(i, how) {
                    let V::Inst(x) = v else { continue };
                    let of = &from[&x];
                    own.drawn.extend(&of.drawn);
                    own.lost.extend(&of.lost);
                    own.listed |= of.listed;
                    own.lane |= of.lane;
                }
            }
            match how {
                How::Lane(code, axis) => {
                    own.drawn.extend(matches!(code, THREAD_ID | GROUP_ID).then(|| drawn_group_id(axis)));
                    own.lane = !matches!(code, GROUP_ID | WAVE_LANE_COUNT);
                }
                How::Wave(WAVE_IS_FIRST_LANE | WAVE_BALLOT) => own.lane = true,
                How::Group => own.drawn.extend([u64::from(self.numbers.number(V::Inst(i)))]),
                How::Listed | How::Handed | How::Unknown => {
                    own.lost.extend([self.numbers.number(V::Inst(i))]);
                    own.listed = self.varies[i as usize];
                }
                _ => {}
            }
            from.insert(i, own);
        }
        from
    }

    fn active(&mut self, block: usize) -> Vec<bool> {
        if let Some(known) = self.active.get(&block) {
            return known.clone();
        }
        let when = self.m.ways_to(block, &self.preds, &self.idom);
        let tests: Vec<V> = when.iter().map(|w| w.0).collect();
        let order = self.slice(&tests, &[]);
        if order.len() > LONG {
            let all = vec![true; self.group.lanes()];
            self.active.insert(block, all.clone());
            return all;
        }
        let rows = self.rows(&tests, &order, 0);
        let alone = |r: &Row| r.of.lane && r.of.drawn.is_empty() && r.of.lost.is_empty();
        let known: Vec<(&Row, bool)> = rows.iter().zip(&when).filter(|(r, _)| alone(r)).map(|(r, w)| (r, w.1)).collect();
        let runs = |l: usize| known.iter().all(|(r, so)| r.at[l].is_none_or(|x| (x & 1 != 0) == *so));
        let runs: Vec<bool> = (0..self.group.lanes()).map(runs).collect();
        self.active.insert(block, runs.clone());
        runs
    }

    fn rows(&mut self, asked: &[V], order: &[(u32, How)], fence: usize) -> Vec<Row> {
        let (m, lanes) = (self.m, self.group.lanes());
        let from = self.sources(order);
        let of = |v: &V| match v {
            V::Inst(i) => from.get(i).cloned().unwrap_or_default(),
            _ => Sources::default(),
        };
        let mut rows: Vec<Row> = asked.iter().map(|v| Row { of: of(v), at: Vec::new() }).collect();
        let index: HashMap<u32, usize> = order.iter().enumerate().map(|(k, &(i, _))| (i, k)).collect();
        let place = |v: V| match v {
            V::Inst(x) => index.get(&x).copied(),
            _ => None,
        };
        let needs: Vec<Vec<(u32, usize)>> = order
            .iter()
            .map(|&(i, how)| {
                let of = self.operands(i, how).into_iter();
                of.filter_map(|v| if let V::Inst(x) = v { Some((x, index[&x])) } else { None }).collect()
            })
            .collect();
        let active: HashMap<u32, Vec<bool>> = order
            .iter()
            .filter(|(_, how)| matches!(how, How::Wave(_) | How::Traded(..)))
            .map(|&(i, _)| (i, self.active(self.home[i as usize])))
            .collect();
        let numbers: Vec<u64> = order.iter().map(|&(i, _)| u64::from(self.numbers.number(V::Inst(i)))).collect();
        let mut vals: Vec<Option<Val>> = vec![None; order.len() * lanes];
        for (s, sample) in SAMPLES.iter().enumerate() {
            for (k, &(i, how)) in order.iter().enumerate() {
                let varies = self.varies[i as usize];
                let value = |worker: &Worker<'_>, v: V, l: usize| match place(v) {
                    Some(k) => vals[k * lanes + l].clone(),
                    None => worker.constant(v),
                };
                let bits = |worker: &Worker<'_>, v: V, l: usize| value(worker, v, l).as_ref().and_then(Val::bits);
                let mut made: Vec<Option<Val>> = Vec::with_capacity(lanes);
                for l in 0..lanes {
                    let whole = |x: u64| Some(Val::S(x));
                    made.push(match how {
                        How::Worked if let Op::Extract(_, field) = m.insts[i as usize].op => {
                            needs[k].first().and_then(|&(_, d)| match &vals[d * lanes + l] {
                                Some(Val::A(fields)) => fields.get(field as usize).cloned(),
                                _ => None,
                            })
                        }
                        How::Worked => self.worker.work(i, needs[k].iter().map(|&(x, d)| (x, vals[d * lanes + l].clone()))),
                        How::Lane(code, axis) => {
                            let thread = self.group.thread(l);
                            let group_id = interp::drawn(key(drawn_group_id(axis), 0, s), sample.bits.min(GROUP_BITS));
                            whole(match code {
                                THREAD_ID => group_id * u64::from(self.group.size[axis]) + thread[axis],
                                GROUP_ID => group_id,
                                THREAD_ID_IN_GROUP => thread[axis],
                                WAVE_LANE_INDEX => (l % self.group.half()) as u64,
                                WAVE_LANE_COUNT => self.group.half() as u64,
                                _ => l as u64,
                            })
                        }
                        How::Group => Some(self.made_up(i, numbers[k], s, 0)),
                        How::Choice(c, a, b) => {
                            let c = bits(&self.worker, c, l);
                            c.and_then(|c| value(&self.worker, if c & 1 != 0 { a } else { b }, l))
                        }
                        How::Pick => {
                            let Op::Phi(edges) = &m.insts[i as usize].op else { continue };
                            let by = if varies { l as u64 } else { 0 };
                            let edge = interp::drawn(key(numbers[k], by, s), 32) % edges.len() as u64;
                            value(&self.worker, edges[edge as usize].0, l)
                        }
                        How::Turn(head, first, step) => {
                            let by = if self.apart[fence].contains(&head) { l as u64 } else { 0 };
                            let turn = interp::drawn(key(head as u64 + FAR, by, s), 32) % TURNS_TRIED;
                            let of = [first, step].map(|v| bits(&self.worker, v, l));
                            let [first, step] = of;
                            first.zip(step).map(|(x, y)| Val::S(x.wrapping_add(y.wrapping_mul(turn)) & u64::from(u32::MAX)))
                        }
                        How::Wave(code) => {
                            let Op::Call(_, args) = &m.insts[i as usize].op else { continue };
                            self.over_the_wave(code, args, l, &active[&i], |v, l| value(&self.worker, v, l))
                        }
                        How::Traded(to, stored, from) => {
                            let from = bits(&self.worker, from, l);
                            let mut by = (0..lanes).filter(|&x| active[&i][x]);
                            let by = by.find(|&x| from.is_some() && bits(&self.worker, to, x) == from);
                            by.and_then(|x| value(&self.worker, stored, x))
                        }
                        How::Is(so) => whole(u64::from(so)),
                        How::Start => whole(0),
                        How::Listed => {
                            let same = |x: &usize| needs[k].iter().all(|&(_, d)| vals[d * lanes + x] == vals[d * lanes + l]);
                            let first = (0..l).find(same).unwrap_or(l);
                            Some(self.made_up(i, numbers[k], s, first as u64))
                        }
                        How::Handed => {
                            let base = interp::drawn(key(numbers[k], 0, s), sample.bits);
                            let far = if varies { l as u64 * FAR } else { 0 };
                            Some(self.worker.filled(i, |_, _| base + far))
                        }
                        How::Unknown => Some(self.made_up(i, numbers[k], s, if varies { l as u64 } else { 0 })),
                    });
                }
                made.resize(lanes, None);
                for (l, x) in made.into_iter().enumerate() {
                    vals[k * lanes + l] = x;
                }
            }
            for (row, &v) in rows.iter_mut().zip(asked) {
                let at = |l: usize| match place(v) {
                    Some(k) => vals[k * lanes + l].as_ref().and_then(Val::bits),
                    None => self.worker.constant(v).as_ref().and_then(Val::bits),
                };
                row.at.extend((0..lanes).map(at));
            }
        }
        rows
    }

    fn made_up(&self, i: u32, number: u64, s: usize, rank: u64) -> Val {
        let (sample, alone) = (&SAMPLES[s], self.worker.leaves(i) == 1);
        self.worker.filled(i, |leaf, float| {
            let base = interp::drawn(key(number, leaf, s), sample.bits) & !3;
            let apart = match sample.listed {
                Listed::By(n) => rank * n,
                Listed::First => rank * u64::from(leaf == 0),
                Listed::Second if alone => rank << 16,
                Listed::Second => rank * u64::from(leaf == 1),
                Listed::Far => rank * (FAR + 3),
            };
            let x = base + apart;
            if float && sample.floats { u64::from((x as f32).to_bits()) } else { x }
        })
    }

    fn over_the_wave(&self, code: i64, args: &[V], l: usize, active: &[bool], of: impl Fn(V, usize) -> Option<Val>) -> Option<Val> {
        let half = self.group.half();
        let start = l - l % half;
        let wave = start..(start + half).min(self.group.lanes());
        let on: Vec<usize> = wave.clone().filter(|&x| active[x]).collect();
        let before: Vec<usize> = on.iter().copied().filter(|&x| x < l).collect();
        let bits = |v: V, x: usize| of(v, x).as_ref().and_then(Val::bits);
        let ones = |lanes: &[usize]| {
            lanes.iter().try_fold(0u64, |mask, &x| Some(mask | (bits(args[1], x)? & 1) << (x - start)))
        };
        let number = |x: u64| Some(Val::S(x & u64::from(u32::MAX)));
        let total = |lanes: &[usize]| {
            let signed = self.m.int_value(args[3])? == 0;
            let of: Vec<u64> = lanes.iter().map(|&x| bits(args[1], x)).collect::<Option<_>>()?;
            let least = |x: &u64| if signed { i64::from(*x as u32 as i32) } else { *x as i64 };
            match self.m.int_value(args[2])? {
                0 => Some(of.iter().fold(0u64, |a, &x| a.wrapping_add(x))),
                2 => of.into_iter().min_by_key(least),
                3 => of.into_iter().max_by_key(least),
                _ => None,
            }
        };
        match code {
            WAVE_IS_FIRST_LANE => Some(Val::S(u64::from(on.first() == Some(&l)))),
            WAVE_ANY => Some(Val::S(u64::from(ones(&on)? != 0))),
            WAVE_ALL => Some(Val::S(u64::from(ones(&on)?.count_ones() as usize == on.len()))),
            WAVE_BALLOT => {
                let mask = ones(&on)?;
                Some(Val::A([mask & u64::from(u32::MAX), mask >> 32, 0, 0].map(Val::S).to_vec()))
            }
            WAVE_READ_AT => {
                let at = start + bits(args[2], l)? as usize;
                if wave.contains(&at) { of(args[1], at) } else { None }
            }
            WAVE_READ_FIRST => of(args[1], *on.first()?),
            WAVE_ALL_BIT_COUNT => number(u64::from(ones(&on)?.count_ones())),
            WAVE_PREFIX_BIT_COUNT => number(u64::from(ones(&before)?.count_ones())),
            WAVE_ACTIVE_OP | WAVE_PREFIX_OP if !self.whole_numbers(args[1]) => None,
            WAVE_ACTIVE_OP => number(total(&on)?),
            WAVE_PREFIX_OP if self.m.int_value(args[2]) == Some(0) => number(total(&before)?),
            _ => None,
        }
    }

    fn whole_numbers(&self, v: V) -> bool {
        matches!(self.m.types[self.m.type_of(v).0 as usize], TypeDef::Int(_))
    }

    pub(super) fn cells(&mut self, accesses: &[&Access]) -> Vec<Cells> {
        let mut asked: Vec<Vec<V>> = Vec::new();
        for a in accesses {
            let short = !a.values.is_empty() && self.slice(&a.values, &[]).len() <= SHORT;
            asked.push(if short { [&a.place[..], &a.values[..]].concat() } else { a.place.clone() });
        }
        let mut of_all: [HashMap<V, Row>; 2] = Default::default();
        for (fence, known) in of_all.iter_mut().enumerate() {
            let same = accesses.iter().zip(&asked).filter(|(a, _)| a.fence_index() == fence);
            let all: BTreeSet<V> = same.flat_map(|(_, asked)| asked.iter().copied()).collect();
            let all: Vec<V> = all.into_iter().collect();
            let order = self.slice(&all, &[]);
            known.extend(all.iter().copied().zip(self.rows(&all, &order, fence)));
        }
        let mut found = Vec::new();
        for same in accesses.chunk_by(|a, b| a.block == b.block && a.fence_index() == b.fence_index()) {
            let (fence, when, runs) = (same[0].fence_index(), &same[0].when, self.active(same[0].block));
            let asked = &asked[found.len()..][..same.len()];
            let all = asked.concat();
            let order = self.slice(&all, when);
            let forced = order.iter().any(|(_, how)| matches!(how, How::Is(_)));
            let rows = if forced {
                self.rows(&all, &order, fence)
            } else {
                all.iter().map(|v| of_all[fence][v].clone()).collect()
            };
            let mut rows = rows.into_iter();
            for (a, asked) in same.iter().zip(asked) {
                let place: Vec<Row> = rows.by_ref().take(a.place.len()).collect();
                let values = rows.by_ref().take(asked.len() - a.place.len()).collect();
                let keys = self.group.keys(&place, a.unit, &runs);
                found.push(Cells { place, values, runs: runs.clone(), keys });
            }
        }
        found
    }

    pub(super) fn group(&self) -> Group {
        self.group
    }

    pub(super) fn names(&self) -> HashMap<u32, String> {
        let name = |i: u32| match &self.m.insts[i as usize].op {
            Op::Call(f, _) => self.m.funcs[*f as usize].name.trim_start_matches("dx.op.").to_owned(),
            Op::Phi(_) => "a loop".to_owned(),
            Op::Load(_) => "group memory".to_owned(),
            _ => "a group atomic".to_owned(),
        };
        self.numbers.of.iter().map(|(&i, &n)| (n, name(i))).collect()
    }
}

impl Cells {
    pub(super) fn lost(&self) -> Option<u32> {
        self.place.iter().find_map(|r| r.of.lost.first().copied())
    }

    pub(super) fn known(&self) -> bool {
        self.place.iter().all(|r| r.at.iter().all(Option::is_some))
    }

    fn listed(&self) -> bool {
        self.place.iter().any(|r| r.of.listed)
    }

    fn listed_twice(&self, x: usize, y: usize) -> bool {
        self.listed() && self.place.iter().all(|r| r.at[x].is_some() && r.at[x] == r.at[y])
    }
}

fn share(a: &[(u64, usize)], b: &[(u64, usize)]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].0.cmp(&b[j].0) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                let k = a[i].0;
                let lanes = |of: &[(u64, usize)]| of.iter().take_while(|x| x.0 == k).map(|x| x.1).collect::<Vec<_>>();
                let (x, y) = (lanes(&a[i..]), lanes(&b[j..]));
                if x.iter().any(|p| y.iter().any(|q| p != q)) {
                    return true;
                }
                (i, j) = (i + x.len(), j + y.len());
            }
        }
    }
    false
}

impl Group {
    fn keys(&self, place: &[Row], unit: Unit, runs: &[bool]) -> Vec<Vec<(u64, usize)>> {
        let lanes = self.lanes();
        let mut all = Vec::new();
        for s in 0..SAMPLES.len() {
            let mut keys = Vec::new();
            for l in (0..lanes).filter(|&l| runs[l]) {
                let Some(at) = place.iter().map(|r| r.at[s * lanes + l]).collect::<Option<Vec<u64>>>() else { return Vec::new() };
                let (last, before) = at.split_last().map_or((0, &[][..]), |(last, before)| (*last, before));
                let before = before.iter().fold(0, |h, &x| interp::drawn(h ^ x.wrapping_add(1), 64));
                let (first, end) = match unit {
                    Unit::Cells => (last, last),
                    Unit::Bytes(n) => (last / 4, last.saturating_add(u64::from(n.max(1)) - 1) / 4),
                };
                keys.extend((first..=end).map(|x| (before.wrapping_add(x), l)));
            }
            keys.sort_unstable();
            all.push(keys);
        }
        all
    }

    pub(super) fn meet(&self, (a, at): (&Access, &Cells), (b, bt): (&Access, &Cells)) -> Option<Meeting> {
        let (lanes, half) = (self.lanes(), self.half());
        let shaped = a.place.len() == b.place.len() && (a.unit.spans() == b.unit.spans() || a.place.len() == 1);
        let same = |p: &Sources, q: &Sources| p.drawn == q.drawn && p.lost == q.lost;
        let alike = |x: &[Row], y: &[Row]| -> Vec<bool> { x.iter().zip(y).map(|(p, q)| same(&p.of, &q.of)).collect() };
        let known = alike(&at.place, &bt.place);
        let listed = at.listed() || bt.listed();
        let one_choice = a.chosen == b.chosen && a.unit == b.unit && a.from & TURNS == 0;
        let writes = a.what == Use::Write && b.what == Use::Write && a.unit == b.unit;
        let one_value = writes && !at.values.is_empty() && at.values.len() == bt.values.len() && alike(&at.values, &bt.values).iter().all(|&k| k);
        let bytes: &[u64] = match (a.unit, b.unit) {
            (Unit::Cells, Unit::Bytes(_)) if b.what == Use::Both => &ELEMENT_BYTES[2..3],
            (Unit::Bytes(_), Unit::Cells) if a.what == Use::Both => &ELEMENT_BYTES[2..3],
            (Unit::Cells, Unit::Bytes(_)) | (Unit::Bytes(_), Unit::Cells) => &ELEMENT_BYTES,
            _ => &ELEMENT_BYTES[..1],
        };
        let at_most = if listed || !shaped || known.iter().any(|&k| !k) { Sure::Perhaps } else { Sure::Always };
        let most = (lanes > half, at_most);
        let mut found: Option<Meeting> = None;
        let meets = |size: u64, x: usize, y: usize| {
            let mut meets = if shaped { Meets::Surely } else { Meets::Perhaps };
            for (k, (p, q)) in at.place.iter().zip(&bt.place).enumerate() {
                let last = k + 1 == at.place.len();
                let (true, true, Some(p), Some(q)) = (shaped, known[k], p.at[x], q.at[y]) else {
                    meets = Meets::Perhaps;
                    continue;
                };
                let [(p, m), (q, n)] = [(p, a.unit), (q, b.unit)].map(|(at, unit)| match unit {
                    Unit::Bytes(n) if last => (at, u64::from(n)),
                    Unit::Cells if last => (at.wrapping_mul(size), size),
                    _ => (at, 1),
                });
                if p >= q.saturating_add(n) || q >= p.saturating_add(m) {
                    return Meets::Never;
                }
            }
            meets
        };
        let rests = || Some(Meeting { halves: false, sure: Sure::ListedTwice, lanes: [0; 2], drawn: 0, at: Vec::new() });
        if listed && one_choice {
            return rests();
        }
        let sorted = at_most == Sure::Always && a.unit.spans() == b.unit.spans() && !at.keys.is_empty() && !bt.keys.is_empty();
        if sorted && !at.keys.iter().zip(&bt.keys).any(|(x, y)| share(x, y)) {
            return None;
        }
        for i in (0..lanes).filter(|&i| at.runs[i]) {
            for j in (0..lanes).filter(|&j| j != i && bt.runs[j]) {
                let halves = i / half != j / half;
                if found.as_ref().is_some_and(|f| (f.halves, f.sure) >= (halves, most.1)) {
                    continue;
                }
                let (mut hits, mut doubts) = (0u32, 0u32);
                for s in 0..SAMPLES.len() {
                    let [x, y] = [i, j].map(|l| s * lanes + l);
                    let same = |(p, q): (&Row, &Row)| p.at[x].is_some() && p.at[x] == q.at[y];
                    if one_value && at.values.iter().zip(&bt.values).all(same) {
                        continue;
                    }
                    let by_size: Vec<Meets> = bytes.iter().map(|&size| meets(size, x, y)).collect();
                    let (least, top) = (by_size.iter().min(), by_size.iter().max());
                    if at.listed_twice(x, s * lanes + j) || bt.listed_twice(s * lanes + i, y) {
                        continue;
                    }
                    hits |= u32::from(least == Some(&Meets::Surely)) << s;
                    doubts |= u32::from(least != top || top == Some(&Meets::Perhaps)) << s;
                }
                let sure = match (hits, doubts) {
                    (0, 0) => continue,
                    _ if listed || doubts != 0 => Sure::Perhaps,
                    (k, _) if k.count_ones() as usize == SAMPLES.len() => Sure::Always,
                    _ => Sure::AtTimes,
                };
                if found.as_ref().is_none_or(|f| (f.halves, f.sure) < (halves, sure)) {
                    let at = at.place.iter().map(|p| p.at[i]).collect();
                    found = Some(Meeting { halves, sure, lanes: [i, j], drawn: hits | doubts, at });
                }
                if found.as_ref().is_some_and(|f| (f.halves, f.sure) >= most) {
                    return found;
                }
            }
        }
        if found.is_none() && listed { rests() } else { found }
    }
}

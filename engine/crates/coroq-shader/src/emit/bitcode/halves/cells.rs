// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

use super::super::interp::{self, Val, Worker};
use super::super::pairs::{
    FLAT_THREAD_ID, GROUP_SPACE, THREAD_ID, THREAD_ID_IN_GROUP, WAVE_ACTIVE_OP, WAVE_ALL, WAVE_ALL_BIT_COUNT, WAVE_ANY, WAVE_BALLOT,
    WAVE_IS_FIRST_LANE, WAVE_LANE_COUNT, WAVE_LANE_INDEX, WAVE_PREFIX_BIT_COUNT, WAVE_PREFIX_OP, WAVE_READ_AT, WAVE_READ_FIRST,
};
use super::super::{Bin, Cast, Module, Op, Rmw, Term, TypeDef, V, for_each_operand, pred};
use super::{Access, HALF, Numbers, SHARED, TURNS, Tests, Unit, Use};

const GROUP_ID: i64 = 94;
const TURNS_TRIED: u64 = 5;
const SHORT: usize = 400;
const FAR: u64 = 1 << 14;
const GROUP_BITS: u32 = 8;
const HANDED_BITS: u32 = 26;
const HANDED_APART: u64 = 256;
const FIRST_GROUPS: u32 = 2;
const ELEMENT_BYTES: [u64; 5] = [1, 2, 4, 8, 16];
const TYPED_END: u64 = 0x07ff_ffff;
const RAW_END: u64 = 0x7fff_ffc0;
const DRAWN: u8 = 0;
const LOST: u8 = 1;
const COUNTED: u8 = 2;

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
    wide: bool,
}

const fn sample(bits: u32, floats: bool, listed: Listed, wide: bool) -> Sample {
    Sample { bits, floats, listed, wide }
}

const SAMPLES: [Sample; 8] = [
    sample(6, false, Listed::By(1), false),
    sample(12, false, Listed::First, true),
    sample(14, false, Listed::Second, false),
    sample(8, false, Listed::By(4), true),
    sample(14, false, Listed::Far, true),
    sample(6, true, Listed::First, false),
    sample(12, true, Listed::Second, false),
    sample(12, true, Listed::By(1), true),
];

#[derive(Clone, Copy)]
pub(super) struct Group {
    pub size: [u32; 3],
    pub one_wave: bool,
    pub wave: usize,
    pub next: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum How {
    Lane(i64, usize),
    Group,
    Worked,
    Choice(V, V, V),
    Same(V),
    Pick,
    Turn(usize, V, V),
    Wave(i64),
    Traded(V, V, V),
    Ticket,
    Is(bool),
    Start,
    Listed,
    Handed(Option<V>),
    Unknown,
}

type Leaves = BTreeSet<(u8, u64)>;

#[derive(Clone, Default)]
struct Sources {
    all: Rc<Leaves>,
    listed: bool,
    turns: bool,
}

#[derive(Default)]
struct Joined {
    met: HashSet<Rc<Leaves>>,
    known: HashMap<(usize, usize), Rc<Leaves>>,
}

struct Row {
    of: Sources,
    at: Vec<Option<u64>>,
    one: bool,
}

struct Alone {
    test: V,
    left: Vec<Option<u64>>,
}

pub(super) struct Cells {
    place: Vec<Row>,
    values: Vec<Row>,
    alone: Vec<Alone>,
    runs: Vec<bool>,
    past: Vec<bool>,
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
    Oddly,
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

type Vals = HashMap<u32, Vec<Option<Val>>>;

enum Of<'a> {
    Lanes(&'a [Option<Val>]),
    Same(Option<Val>),
}

impl Of<'_> {
    fn at(&self, l: usize) -> Option<&Val> {
        match self {
            Self::Lanes(all) => all[l].as_ref(),
            Self::Same(one) => one.as_ref(),
        }
    }

    fn bits(&self, l: usize) -> Option<u64> {
        self.at(l).and_then(Val::bits)
    }
}

#[derive(Clone, Copy)]
struct Draw {
    sample: usize,
    fence: usize,
}

struct Same {
    asked: Vec<V>,
    order: Vec<(u32, How)>,
    made: HashMap<u32, u32>,
    over: Vec<u32>,
    rows: Vec<Row>,
}

#[derive(Default)]
struct Once {
    known: HashMap<(u32, How, Vec<u32>), u32>,
    from: Vec<Sources>,
    last: Vec<usize>,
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
    apart: [&'n HashSet<usize>; 2],
    ways: &'n [Tests],
    lds: i64,
    counters: HashMap<u32, (u32, u64)>,
    read_as: HashMap<(u32, u32), [bool; 2]>,
    active: HashMap<usize, Vec<bool>>,
    made: HashMap<u32, How>,
    joined: Joined,
    undrawn: Vals,
    worker: RefCell<Worker<'m>>,
    numbers: &'n mut Numbers<'m>,
}

fn drawn_group_id(axis: usize) -> u64 {
    u64::MAX - axis as u64
}

fn past_the_end(first: &Row, unit: Unit) -> Vec<bool> {
    let end = if unit.spans() { RAW_END } else { TYPED_END };
    first.at.iter().map(|x| x.is_some_and(|x| x >= end)).collect()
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

    fn hands_out(&self, i: u32, numbers: &mut Numbers<'_>) -> Option<(Vec<u32>, Option<V>)> {
        match (self.dx_code(i), &self.insts[i as usize].op) {
            (Some(70), Op::Call(_, args)) => Some((vec![self.number_of_view(args[1], numbers)], None)),
            (None, &Op::AtomicRmw(Rmw::Add, p, by)) => Some((vec![numbers.number(p), u32::MAX], Some(by))),
            (Some(78), Op::Call(_, args)) if self.int_value(args[2]) == Some(0) => {
                let mut counter = vec![self.number_of_view(args[1], numbers)];
                counter.extend(args[3..6].iter().map(|&v| numbers.number(v)));
                Some((counter, Some(args[6])))
            }
            _ => None,
        }
    }

    fn only_one(&self, (test, so): (V, bool)) -> Option<(V, V)> {
        let V::Inst(i) = test else { return None };
        match self.insts[i as usize].op {
            Op::Cmp(p, a, b) if p == if so { pred::EQ } else { pred::NE } => Some((a, b)),
            _ => None,
        }
    }

    fn read_as(&self, rpo: &[usize], numbers: &mut Numbers<'_>) -> HashMap<(u32, u32), [bool; 2]> {
        let all: Vec<u32> = rpo.iter().flat_map(|&b| self.blocks[b].phis.iter().chain(&self.blocks[b].body).copied()).collect();
        let mut used = vec![[false; 2]; self.insts.len()];
        let mut grows = true;
        while grows {
            grows = false;
            for &i in all.iter().rev() {
                let op = &self.insts[i as usize].op;
                let own = used[i as usize];
                for_each_operand(op, |v| {
                    let V::Inst(x) = v else { return };
                    let handed_on = match *op {
                        Op::Phi(_) | Op::Cast(Cast::Bitcast, _) => true,
                        Op::Select(c, ..) => c != v,
                        _ => false,
                    };
                    let float = matches!(self.types[self.insts[x as usize].ty.0 as usize], TypeDef::Float);
                    let more = if handed_on { own } else { [!float, float] };
                    let known = &mut used[x as usize];
                    let now = [known[0] | more[0], known[1] | more[1]];
                    grows |= now != *known;
                    *known = now;
                });
            }
        }
        let mut read: HashMap<(u32, u32), [bool; 2]> = HashMap::new();
        for i in all {
            let (from, leaf) = match self.insts[i as usize].op {
                Op::Extract(from, leaf) => (from, leaf),
                _ if matches!(self.types[self.insts[i as usize].ty.0 as usize], TypeDef::Struct(..)) => continue,
                _ => (V::Inst(i), 0),
            };
            let known = read.entry((numbers.number(from), leaf)).or_default();
            *known = [0, 1].map(|k| known[k] | used[i as usize][k]);
        }
        read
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
    fn threads(&self) -> usize {
        self.size.iter().product::<u32>() as usize
    }

    fn last_wave(&self) -> usize {
        self.threads().saturating_sub(1) / self.wave * self.wave
    }

    fn lanes(&self) -> usize {
        if self.next { self.wave + self.threads().min(self.wave) } else { self.threads() - self.last_wave().saturating_sub(self.wave) }
    }

    fn real(&self, lane: usize) -> usize {
        match lane {
            _ if lane < self.wave => lane,
            _ if self.next => lane - self.wave,
            _ => self.last_wave() + lane - self.wave,
        }
    }

    fn half(&self) -> usize {
        if self.one_wave { self.wave } else { HALF }
    }

    fn thread(&self, lane: usize) -> [u64; 3] {
        let lane = self.real(lane);
        let [x, y, _] = self.size.map(|n| n.max(1) as usize);
        [lane % x, lane / x % y, lane / (x * y)].map(|k| k as u64)
    }
}

impl<'m, 'n> Lanes<'m, 'n> {
    pub(super) fn new(
        m: &'m Module,
        group: Group,
        apart: [&'n HashSet<usize>; 2],
        ways: &'n [Tests],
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
        let (mut counters, mut of) = (HashMap::new(), HashMap::<Vec<u32>, (u32, u64)>::new());
        for &i in rpo.iter().flat_map(|&b| &m.blocks[b].body) {
            if let Some((counter, _)) = m.hands_out(i, numbers) {
                let known = of.entry(counter).or_insert((numbers.number(V::Inst(i)), 0));
                counters.insert(i, *known);
                known.1 += 1;
            }
        }
        let read_as = m.read_as(&rpo, numbers);
        let (active, made, joined) = (HashMap::new(), HashMap::new(), Joined::default());
        let (undrawn, worker) = (Vals::new(), RefCell::new(Worker::new(m)));
        Self {
            m,
            group,
            varies,
            preds,
            idom,
            home,
            heads,
            rank,
            apart,
            ways,
            lds,
            counters,
            read_as,
            active,
            made,
            joined,
            undrawn,
            worker,
            numbers,
        }
    }

    fn how_made(&mut self, i: u32) -> How {
        if let Some(&known) = self.made.get(&i) {
            return known;
        }
        let how = self.how(i);
        self.made.insert(i, how);
        how
    }

    fn how(&mut self, i: u32) -> How {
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
        match m.insts[i as usize].op {
            Op::Load(p) => {
                if let Some((to, value, from)) = self.traded(i, p) {
                    return How::Traded(to, value, from);
                }
            }
            Op::AtomicRmw(Rmw::Add, p, _) if m.own_word(p, self.lds) => return How::Ticket,
            _ => {}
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
                    _ => m.hands_out(i, self.numbers).map_or(How::Unknown, |(_, by)| How::Handed(by)),
                }
            }
        }
    }

    fn traded(&self, i: u32, p: V) -> Option<(V, V, V)> {
        let (m, from) = (self.m, self.m.place_of(p)?);
        if !m.own_word(p, self.lds) {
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
            How::Same(v) | How::Handed(Some(v)) => all.push(v),
            How::Turn(_, first, step) => all.extend([first, step]),
            _ => {}
        }
        all.retain(|v| matches!(v, V::Inst(_)));
        all
    }

    fn slice(&mut self, asked: &[V], when: &[(V, bool)]) -> Vec<(u32, How)> {
        self.slice_under(asked, when, true)
    }

    fn slice_under(&mut self, asked: &[V], when: &[(V, bool)], tests_hold: bool) -> Vec<(u32, How)> {
        let mut made: HashMap<u32, How> = HashMap::new();
        let mut work: Vec<V> = asked.to_vec();
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else { continue };
            if made.contains_key(&i) {
                continue;
            }
            let known = |v: V| when.iter().find(|w| w.0 == v).map(|w| w.1);
            let how = match known(v).filter(|_| tests_hold).map_or_else(|| self.how_made(i), How::Is) {
                How::Choice(c, a, b) => known(c).map_or(How::Choice(c, a, b), |so| How::Same(if so { a } else { b })),
                how @ (How::Worked | How::Pick) => match &self.m.insts[i as usize].op {
                    &Op::Select(c, a, b) => known(c).map_or(how, |so| How::Same(if so { a } else { b })),
                    Op::Phi(edges) => self.only_edge(i, edges, when).map_or(how, How::Same),
                    _ => how,
                },
                how => how,
            };
            made.insert(i, how);
            work.extend(self.operands(i, how));
        }
        let mut order: Vec<(u32, How)> = made.into_iter().collect();
        order.sort_unstable_by_key(|&(i, _)| self.rank[i as usize]);
        order
    }

    fn is_short(&mut self, asked: &[V]) -> bool {
        let (mut seen, mut work): (HashSet<u32>, Vec<V>) = (HashSet::new(), asked.to_vec());
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else { continue };
            if seen.insert(i) {
                if seen.len() > SHORT {
                    return false;
                }
                let how = self.how_made(i);
                work.extend(self.operands(i, how));
            }
        }
        true
    }

    fn taken(&self, mut v: V, when: &[(V, bool)]) -> V {
        for _ in 0..SHORT {
            let V::Inst(i) = v else { break };
            let next = match &self.m.insts[i as usize].op {
                &Op::Select(c, a, b) => when.iter().find(|w| w.0 == c).map(|w| if w.1 { a } else { b }),
                Op::Phi(edges) => self.only_edge(i, edges, when),
                _ => None,
            };
            let Some(next) = next else { break };
            v = next;
        }
        v
    }

    fn only_edge(&self, i: u32, edges: &[(V, usize)], when: &[(V, bool)]) -> Option<V> {
        let join = self.home[i as usize];
        let against = |&(c, so): &(V, bool)| when.contains(&(c, !so));
        let mut left = edges.iter().filter(|&&(_, from)| {
            let last = match self.m.blocks[from].term {
                Some(Term::CondBr(c, t, f)) if t != f => Some((c, t == join)),
                _ => None,
            };
            !self.ways[from].iter().chain(&last).any(against)
        });
        let first = left.next()?.0;
        left.all(|edge| edge.0 == first).then_some(first)
    }

    fn changed(&mut self, asked: &[V], when: &[(V, bool)], tests_hold: bool) -> Vec<(u32, How)> {
        let mut order = self.slice_under(asked, when, tests_hold);
        let mut moved: HashSet<u32> = HashSet::new();
        order.retain(|&(i, how)| {
            let by = |v: &V| matches!(v, V::Inst(x) if moved.contains(x)) || !tests_hold && when.iter().any(|w| w.0 == *v);
            let moves = matches!(how, How::Is(_) | How::Same(_)) || self.operands(i, how).iter().any(by);
            if moves {
                moved.insert(i);
            }
            moves
        });
        order
    }

    fn sources(&mut self, order: &[(u32, How)]) -> HashMap<u32, Sources> {
        let mut from: HashMap<u32, Sources> = HashMap::new();
        for &(i, how) in order {
            let own = self.sources_of(i, how, &|x| &from[&x]);
            from.insert(i, own);
        }
        from
    }

    fn sources_of<'a>(&mut self, i: u32, how: How, look: &dyn Fn(u32) -> &'a Sources) -> Sources {
        let mut own = Sources { turns: matches!(how, How::Turn(..) | How::Pick), ..Sources::default() };
        if !matches!(how, How::Listed | How::Handed(_)) {
            for v in self.operands(i, how) {
                let of = look(super::inst_of(v));
                own.all = self.joined.both(&own.all, &of.all);
                own.listed |= of.listed;
                own.turns |= of.turns;
            }
        }
        let leaves = match how {
            How::Lane(THREAD_ID | GROUP_ID, axis) => vec![(DRAWN, drawn_group_id(axis))],
            How::Group => vec![(DRAWN, u64::from(self.numbers.number(V::Inst(i))))],
            How::Handed(_) => [LOST, COUNTED].map(|what| (what, u64::from(self.counters[&i].0))).to_vec(),
            How::Listed | How::Unknown => {
                own.listed = self.varies[i as usize];
                vec![(LOST, u64::from(self.numbers.number(V::Inst(i))))]
            }
            _ => return own,
        };
        let leaves = self.joined.once(leaves.into_iter().collect());
        own.all = self.joined.both(&own.all, &leaves);
        own
    }

    fn same(&mut self, asked: Vec<V>, when: &[(V, bool)], from: &HashMap<u32, Sources>, once: &mut Once, rank: usize) -> Same {
        let order = self.changed(&asked, when, true);
        let mut made: HashMap<u32, u32> = HashMap::with_capacity(order.len());
        for &(i, how) in &order {
            let numbered = |v: V| made.get(&super::inst_of(v)).map_or(u32::MAX - super::inst_of(v), |&n| n);
            let by: Vec<u32> = self.operands(i, how).into_iter().map(numbered).collect();
            let next = once.known.len() as u32;
            let n = *once.known.entry((i, how, by)).or_insert(next);
            if n == next {
                let own = self.sources_of(i, how, &|x| made.get(&x).map_or_else(|| &from[&x], |&n| &once.from[n as usize]));
                once.from.push(own);
                once.last.push(rank);
            }
            once.last[n as usize] = rank;
            made.insert(i, n);
        }
        let of = |v: &V| match v {
            V::Inst(i) => made.get(i).map(|&n| &once.from[n as usize]).or_else(|| from.get(i)).cloned().unwrap_or_default(),
            _ => Sources::default(),
        };
        let rows = asked.iter().map(|v| Row { of: of(v), at: Vec::new(), one: false }).collect();
        Same { asked, order, made, over: Vec::new(), rows }
    }

    fn active(&mut self, block: usize) -> Vec<bool> {
        if let Some(known) = self.active.get(&block) {
            return known.clone();
        }
        let when = &self.ways[block][..];
        let tests: Vec<V> = when.iter().map(|w| w.0).collect();
        for (i, how) in self.slice(&tests, &[]) {
            if !self.undrawn.contains_key(&i) {
                let on = self.waves_at(i, how);
                let made = self.all_lanes((i, how), !self.varies[i as usize], None, &on, &|x| self.undrawn.get(&x));
                self.undrawn.insert(i, made);
            }
        }
        let held = |&(v, so): &(V, bool)| (super::inst_of(v), vec![Some(Val::S(u64::from(so))); self.group.lanes()]);
        let held: Vals = when.iter().map(held).collect();
        let mut under = Vals::new();
        for (i, how) in self.changed(&tests, when, false) {
            let on = self.waves_at(i, how);
            let look = |x: u32| held.get(&x).or_else(|| under.get(&x)).or_else(|| self.undrawn.get(&x));
            let made = self.all_lanes((i, how), !self.varies[i as usize], None, &on, &look);
            under.insert(i, made);
        }
        let fits = |of: Option<&Val>, so: bool| of.and_then(Val::bits).is_none_or(|x| (x & 1 != 0) == so);
        let holds = |v: V, so: bool, l: usize| match v {
            V::Inst(i) => [&self.undrawn, &under].iter().filter_map(|all| all.get(&i)).all(|all| fits(all[l].as_ref(), so)),
            _ => fits(self.worker.borrow().constant(v).as_ref(), so),
        };
        let there = |l: usize| self.group.real(l) < self.group.threads();
        let runs = |l: usize| there(l) && when.iter().all(|&(v, so)| holds(v, so, l));
        let runs: Vec<bool> = (0..self.group.lanes()).map(runs).collect();
        self.active.insert(block, runs.clone());
        runs
    }

    fn waves_at(&mut self, i: u32, how: How) -> Vec<bool> {
        if matches!(how, How::Wave(_) | How::Traded(..)) { self.active(self.home[i as usize]) } else { Vec::new() }
    }

    fn settled(&self, i: u32, of: impl Fn(V) -> Option<Val>) -> Option<Val> {
        let bits = |v: V| of(v).as_ref().and_then(Val::bits);
        let either = |a: V, b: V, x: u64| (bits(a) == Some(x) || bits(b) == Some(x)).then_some(Val::S(x));
        let inst = &self.m.insts[i as usize];
        match inst.op {
            Op::Select(c, a, b) => side(bits(c), || of(a), || of(b)),
            Op::Bin(Bin::And | Bin::Mul, a, b) => either(a, b, 0),
            Op::Bin(Bin::Or, a, b) if matches!(self.m.types[inst.ty.0 as usize], TypeDef::Int(1)) => either(a, b, 1),
            _ => None,
        }
    }

    fn turn(&mut self, order: &[(u32, How)], from: &HashMap<u32, Sources>, draw: Draw) -> Vals {
        let mut own = Vals::with_capacity(order.len());
        for &(i, how) in order {
            let one = !self.varies[i as usize] && !from[&i].turns;
            let on = self.waves_at(i, how);
            let made = self.all_lanes((i, how), one, Some(draw), &on, &|x| own.get(&x));
            own.insert(i, made);
        }
        own
    }

    fn turn_again(&mut self, same: &Same, once: &Once, whole: &Vals, kept: &mut Vals, draw: Draw) {
        for &(i, how) in &same.order {
            let n = same.made[&i];
            if kept.contains_key(&n) {
                continue;
            }
            let one = !self.varies[i as usize] && !once.from[n as usize].turns;
            let on = self.waves_at(i, how);
            let look = |x: u32| same.made.get(&x).map_or_else(|| whole.get(&x), |n| kept.get(n));
            let made = self.all_lanes((i, how), one, Some(draw), &on, &look);
            kept.insert(n, made);
        }
    }

    fn all_lanes<'a>(
        &self,
        (i, how): (u32, How),
        one: bool,
        draw: Option<Draw>,
        on: &[bool],
        look: &dyn Fn(u32) -> Option<&'a Vec<Option<Val>>>,
    ) -> Vec<Option<Val>> {
        let lanes = self.group.lanes();
        let of = |v: V| match v {
            V::Inst(x) => look(x).map_or(Of::Same(None), |all| Of::Lanes(all)),
            _ => Of::Same(self.worker.borrow().constant(v)),
        };
        let alike = matches!(how, How::Worked | How::Choice(..) | How::Same(_) | How::Group | How::Is(_) | How::Start);
        let step = match one && alike {
            false => 1,
            true if self.group.next => self.group.wave,
            true => lanes.max(1),
        };
        let first: Vec<Option<Val>> = self.some_lanes((i, how), draw, on, &of, step);
        if step == 1 { first } else { (0..lanes).map(|l| first[l / step].clone()).collect() }
    }

    fn some_lanes<'a>(
        &self,
        (i, how): (u32, How),
        draw: Option<Draw>,
        on: &[bool],
        of: &dyn Fn(V) -> Of<'a>,
        step: usize,
    ) -> Vec<Option<Val>> {
        let (m, lanes) = (self.m, self.group.lanes());
        let each = || (0..lanes).step_by(step);
        let whole = |x: u64| Some(Val::S(x));
        let varies = self.varies[i as usize];
        let sample = draw.map_or(0, |d| d.sample);
        let number = u64::from(self.numbers.of[&i]);
        let made_up = |by: usize| draw.map(|d| self.made_up(i, number, d.sample, by as u64));
        let args = || match &m.insts[i as usize].op {
            Op::Call(_, args) => &args[..],
            _ => &[],
        };
        match how {
            How::Worked if let Op::Extract(from, field) = m.insts[i as usize].op => {
                let from = of(from);
                let field = |l: usize| match from.at(l) {
                    Some(Val::A(fields)) => fields.get(field as usize).cloned(),
                    _ => None,
                };
                each().map(field).collect()
            }
            How::Worked => {
                let needs: Vec<(u32, Of<'a>)> = self.operands(i, how).into_iter().map(|v| (super::inst_of(v), of(v))).collect();
                let work = |l: usize| {
                    let made = self.worker.borrow_mut().work(i, needs.iter().map(|(x, all)| (*x, all.at(l).cloned())));
                    made.or_else(|| self.settled(i, |v| of(v).at(l).cloned()))
                };
                each().map(work).collect()
            }
            How::Lane(THREAD_ID | GROUP_ID, _) | How::Turn(..) | How::Handed(_) if draw.is_none() => vec![None; lanes.div_ceil(step)],
            How::Lane(code, axis) => {
                let bits = if SAMPLES[sample].wide { FIRST_GROUPS } else { SAMPLES[sample].bits.min(GROUP_BITS) };
                let group_id = interp::drawn(key(drawn_group_id(axis), 0, sample), bits);
                let id = |l: usize| {
                    let next = self.group.next && axis == 0 && l >= self.group.wave;
                    let (thread, group_id) = (self.group.thread(l), group_id + u64::from(next));
                    whole(match code {
                        THREAD_ID => group_id * u64::from(self.group.size[axis]) + thread[axis],
                        GROUP_ID => group_id,
                        THREAD_ID_IN_GROUP => thread[axis],
                        WAVE_LANE_INDEX => (l % self.group.half()) as u64,
                        WAVE_LANE_COUNT => self.group.half() as u64,
                        _ => self.group.real(l) as u64,
                    })
                };
                each().map(id).collect()
            }
            How::Group => each().map(|_| made_up(0)).collect(),
            How::Choice(c, a, b) => {
                let [c, a, b] = [c, a, b].map(of);
                each().map(|l| side(c.bits(l), || a.at(l).cloned(), || b.at(l).cloned())).collect()
            }
            How::Same(v) => {
                let v = of(v);
                each().map(|l| v.at(l).cloned()).collect()
            }
            How::Pick => {
                let Op::Phi(edges) = &m.insts[i as usize].op else { return vec![None; lanes.div_ceil(step)] };
                let all: Vec<Of<'a>> = edges.iter().map(|e| of(e.0)).collect();
                let edge = |by: usize| interp::drawn(key(number, by as u64, sample), 32) as usize % edges.len();
                let pick = |l: usize| match draw {
                    _ if all.iter().all(|x| x.at(l) == all[0].at(l)) => all[0].at(l).cloned(),
                    None => None,
                    Some(_) => all[edge(if varies { l } else { 0 })].at(l).cloned(),
                };
                each().map(pick).collect()
            }
            How::Turn(head, first, step_by) => {
                let apart = draw.is_some_and(|d| self.apart[d.fence].contains(&head));
                let [first, step_by] = [first, step_by].map(of);
                let at = |l: usize| {
                    let by = if apart { l as u64 } else { 0 };
                    let turn = interp::drawn(key(head as u64 + FAR, by, sample), 32) % TURNS_TRIED;
                    first.bits(l).zip(step_by.bits(l)).and_then(|(x, y)| whole(x.wrapping_add(y.wrapping_mul(turn)) & u64::from(u32::MAX)))
                };
                each().map(at).collect()
            }
            How::Wave(code) => each().map(|l| self.over_the_wave(code, args(), l, on, of)).collect(),
            How::Traded(to, stored, from) => {
                let [to, stored, from] = [to, stored, from].map(of);
                let traded = |l: usize| {
                    let from = from.bits(l)?;
                    let by = (0..lanes).filter(|&x| on[x]).find(|&x| to.bits(x) == Some(from))?;
                    stored.at(by).cloned()
                };
                each().map(traded).collect()
            }
            How::Ticket => each().map(|l| whole((self.group.real(l) - l % self.group.half()) as u64)).collect(),
            How::Is(so) => each().map(|_| whole(u64::from(so))).collect(),
            How::Start => each().map(|_| whole(0)).collect(),
            How::Listed => {
                let by: Vec<Of<'a>> = self.operands(i, how).into_iter().map(of).collect();
                let first = |l: usize| (0..l).find(|&x| by.iter().all(|v| v.at(x) == v.at(l))).unwrap_or(l);
                each().map(|l| made_up(first(l))).collect()
            }
            How::Handed(by) => {
                let ((counter, before), by) = (self.counters[&i], by.map(of));
                let base = interp::drawn(key(u64::from(counter) | (before + 1) << 32, 0, sample), HANDED_BITS);
                let mut taken = Some(0u64);
                let mut handed = Vec::with_capacity(lanes);
                for l in 0..lanes {
                    let at = base + taken.unwrap_or(l as u64 * HANDED_APART);
                    handed.push(Some(self.worker.borrow().filled(i, |_, _| at)));
                    let own = by.as_ref().map_or(Some(1), |v| v.bits(l)).map(|n| n.max(1));
                    taken = taken.zip(own).and_then(|(n, x)| n.checked_add(x)).filter(|&n| n < FAR);
                }
                handed
            }
            How::Unknown => each().map(|l| made_up(if varies { l } else { 0 })).collect(),
        }
    }

    fn made_up(&self, i: u32, number: u64, s: usize, rank: u64) -> Val {
        let (sample, worker) = (&SAMPLES[s], self.worker.borrow());
        let alone = worker.leaves(i) == 1;
        worker.filled(i, |leaf, float| {
            let base = interp::drawn(key(number, leaf, s), sample.bits) & !3 | u64::from(sample.wide) << sample.bits;
            let apart = match sample.listed {
                Listed::By(n) => rank * n,
                Listed::First => rank * u64::from(leaf == 0),
                Listed::Second if alone => rank << 16,
                Listed::Second => rank * u64::from(leaf == 1),
                Listed::Far => rank * (FAR + 3),
            };
            let x = base + apart;
            let as_float = match self.read_as.get(&(number as u32, leaf as u32)) {
                Some([true, false]) => false,
                Some([false, true]) => true,
                Some([true, true]) => sample.floats,
                _ => float && sample.floats,
            };
            if as_float { u64::from((x as f32).to_bits()) } else { x }
        })
    }

    fn over_the_wave<'a>(&self, code: i64, args: &[V], l: usize, active: &[bool], look: &dyn Fn(V) -> Of<'a>) -> Option<Val> {
        let half = self.group.half();
        let start = l - l % half;
        let wave = start..(start + half).min(self.group.lanes());
        let on: Vec<usize> = wave.clone().filter(|&x| active[x]).collect();
        let before: Vec<usize> = on.iter().copied().filter(|&x| x < l).collect();
        let of = |v: V, x: usize| look(v).at(x).cloned();
        let bits = |v: V, x: usize| look(v).bits(x);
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

    pub(super) fn one_or_the_other(&self, a: &Access, b: &Access) -> bool {
        let one_for_the_group = |v: V| match v {
            V::Inst(i) => {
                let from = self.numbers.of.get(&i).map(|&n| self.numbers.from[n as usize]);
                !self.varies[i as usize] && from.is_some_and(|from| from & (SHARED | TURNS) == 0)
            }
            _ => false,
        };
        a.when.iter().any(|&(test, so)| b.when.contains(&(test, !so)) && one_for_the_group(test))
    }

    fn whole_numbers(&self, v: V) -> bool {
        matches!(self.m.types[self.m.type_of(v).0 as usize], TypeDef::Int(_))
    }

    pub(super) fn cells(&mut self, accesses: &[&Access]) -> Vec<Cells> {
        let m = self.m;
        let (mut asked, mut tests): (Vec<Vec<V>>, Vec<Vec<V>>) = Default::default();
        for a in accesses {
            let values: Vec<V> = a.values.iter().map(|&v| self.taken(v, &a.when)).collect();
            let short = !values.is_empty() && self.is_short(&values);
            asked.push(if short { [&a.place[..], &values].concat() } else { a.place.clone() });
            let one = a.when.iter().filter_map(|&w| Some((w.0, m.only_one(w)?)));
            let one: Vec<(V, (V, V))> = one.filter(|&(_, (x, y))| self.is_short(&[x, y])).collect();
            tests.push(one.iter().map(|w| w.0).collect());
            asked.last_mut().expect("the last one").extend(one.iter().flat_map(|w| [w.1.0, w.1.1]));
        }
        let mut found: Vec<Option<Cells>> = accesses.iter().map(|_| None).collect();
        for fence in 0..2 {
            let here: Vec<usize> = (0..accesses.len()).filter(|&k| accesses[k].fence_index() == fence).collect();
            let all: BTreeSet<V> = here.iter().flat_map(|&k| asked[k].iter().copied()).collect();
            let order = self.slice(&all.into_iter().collect::<Vec<V>>(), &[]);
            let from = self.sources(&order);
            let mut once = Once::default();
            let mut sames: Vec<(&[usize], Same)> = Vec::new();
            for same in here.chunk_by(|&a, &b| accesses[a].block == accesses[b].block) {
                let asked: Vec<V> = same.iter().flat_map(|&k| asked[k].iter().copied()).collect();
                let made = self.same(asked, &accesses[same[0]].when, &from, &mut once, sames.len());
                sames.push((same, made));
            }
            for (n, &rank) in (0..).zip(&once.last) {
                sames[rank].1.over.push(n);
            }
            for sample in 0..SAMPLES.len() {
                let draw = Draw { sample, fence };
                let (whole, mut kept) = (self.turn(&order, &from, draw), Vals::new());
                for (_, same) in &mut sames {
                    self.turn_again(same, &once, &whole, &mut kept, draw);
                    let worker = self.worker.borrow();
                    for (row, &v) in same.rows.iter_mut().zip(&same.asked) {
                        let made = |i: u32| same.made.get(&i).map_or_else(|| whole.get(&i), |n| kept.get(n));
                        let of = match v {
                            V::Inst(i) => made(i).map_or(Of::Same(None), |all| Of::Lanes(all)),
                            _ => Of::Same(worker.constant(v)),
                        };
                        row.at.extend((0..self.group.lanes()).map(|l| of.bits(l)));
                    }
                    for n in &same.over {
                        kept.remove(n);
                    }
                }
            }
            for (same, Same { mut rows, .. }) in sames {
                let runs = self.active(accesses[same[0]].block);
                for row in &mut rows {
                    row.one = row.at.chunks(self.group.lanes()).all(|at| at[0].is_some() && at.iter().all(|x| *x == at[0]));
                }
                let mut rows = rows.into_iter();
                for &k in same {
                    let (a, asked, tests) = (accesses[k], &asked[k], &tests[k]);
                    let place: Vec<Row> = rows.by_ref().take(a.place.len()).collect();
                    let values = rows.by_ref().take(asked.len() - a.place.len() - 2 * tests.len()).collect();
                    let sides: Vec<Row> = rows.by_ref().take(2 * tests.len()).collect();
                    let alone = tests.iter().zip(sides.chunks(2)).filter(|(_, two)| two.iter().all(|r| r.of.settled()));
                    let left = |(x, y): (&Option<u64>, &Option<u64>)| Some((*x)?.wrapping_sub((*y)?) & u64::from(u32::MAX));
                    let alone = alone.map(|(&test, two)| Alone { test, left: two[0].at.iter().zip(&two[1].at).map(left).collect() });
                    let alone = alone.collect();
                    let past = place.first().filter(|_| a.fence_index() == 0).map_or(Vec::new(), |x| past_the_end(x, a.unit));
                    let keys = self.group.keys(&place, a.unit, &runs, &past);
                    found[k] = Some(Cells { place, values, alone, runs: runs.clone(), past, keys });
                }
            }
        }
        found.into_iter().map(|c| c.expect("the cells of each access")).collect()
    }

    pub(super) fn shown(&mut self, a: &Access, meeting: &Meeting) -> Vec<String> {
        let sample = meeting.drawn.trailing_zeros() as usize;
        let order = self.slice(&[&a.place[..], &a.values[..]].concat(), &a.when);
        let from = self.sources(&order);
        let vals = self.turn(&order, &from, Draw { sample, fence: a.fence_index() });
        let lanes = meeting.lanes.map(|r| (0..self.group.lanes()).find(|&l| self.group.real(l) == r).unwrap_or(0));
        let tests: Vec<String> = a.when.iter().map(|w| format!("{:?} {}", w.0, w.1)).collect();
        let mut lines = vec![
            format!("{} by lanes {:?} in draw {sample}, under {}", a.name, meeting.lanes, tests.join(", ")),
            format!("  place {:?}, values {:?}", a.place, a.values),
        ];
        for (i, how) in order {
            let of = lanes.map(|l| vals[&i][l].as_ref().map_or("?".to_owned(), |x| format!("{x:?}")));
            let op = match &self.m.insts[i as usize].op {
                Op::Call(f, args) => format!("{} {args:?}", self.m.funcs[*f as usize].name.trim_start_matches("dx.op.")),
                op => format!("{op:?}"),
            };
            lines.push(format!("  {i} = {op}, {how:?}: {}", of.join(" | ")));
        }
        lines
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

impl Joined {
    fn once(&mut self, leaves: Leaves) -> Rc<Leaves> {
        if let Some(known) = self.met.get(&leaves) {
            return known.clone();
        }
        let leaves = Rc::new(leaves);
        self.met.insert(leaves.clone());
        leaves
    }

    fn both(&mut self, a: &Rc<Leaves>, b: &Rc<Leaves>) -> Rc<Leaves> {
        if Rc::ptr_eq(a, b) || b.is_empty() {
            return a.clone();
        }
        if a.is_empty() {
            return b.clone();
        }
        let key = [a, b].map(|x| Rc::as_ptr(x) as usize);
        let key = (key[0].min(key[1]), key[0].max(key[1]));
        if let Some(known) = self.known.get(&key) {
            return known.clone();
        }
        let all = self.once(&**a | &**b);
        self.known.insert(key, all.clone());
        all
    }
}

impl Sources {
    fn of(&self, what: u8) -> impl Iterator<Item = u32> + '_ {
        self.all.range((what, 0)..=(what, u64::MAX)).map(|x| x.1 as u32)
    }

    fn settled(&self) -> bool {
        self.of(LOST).next().is_none() && !self.listed && !self.turns
    }
}

impl Cells {
    fn never_both(&self, x: usize, other: &Cells, y: usize, lanes: usize) -> bool {
        self.alone.iter().any(|a| {
            let same = other.alone.iter().find(|b| b.test == a.test);
            let at = |of: &Alone, s: usize, l: usize| of.left[s * lanes + l];
            same.is_some_and(|b| (0..SAMPLES.len()).all(|s| at(a, s, x).zip(at(b, s, y)).is_some_and(|(p, q)| p != q)))
        })
    }

    pub(super) fn lost(&self) -> Option<u32> {
        self.place.iter().find_map(|r| r.of.of(LOST).next())
    }

    pub(super) fn counted_apart(&self, other: &Cells) -> bool {
        let [a, b] = [self, other].map(|x| x.place.iter().flat_map(|r| r.of.of(COUNTED)).collect::<BTreeSet<u32>>());
        !a.is_empty() && !b.is_empty() && a != b
    }

    pub(super) fn known(&self) -> bool {
        self.place.iter().all(|r| r.at.iter().all(Option::is_some))
    }

    fn listed(&self) -> bool {
        self.place.iter().any(|r| r.of.listed)
    }

    fn follows_the_group(&self) -> bool {
        self.place.iter().any(|r| (0..3).any(|axis| r.of.all.contains(&(DRAWN, drawn_group_id(axis)))))
    }

    fn listed_twice(&self, x: usize, y: usize) -> bool {
        self.listed() && self.place.iter().all(|r| r.at[x].is_some() && r.at[x] == r.at[y])
    }
}

fn side(c: Option<u64>, a: impl Fn() -> Option<Val>, b: impl Fn() -> Option<Val>) -> Option<Val> {
    match c {
        Some(c) if c & 1 != 0 => a(),
        Some(_) => b(),
        None => a().filter(|a| b().as_ref() == Some(a)),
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
    fn keys(&self, place: &[Row], unit: Unit, runs: &[bool], past: &[bool]) -> Vec<Vec<(u64, usize)>> {
        let lanes = self.lanes();
        let mut all = Vec::new();
        for s in 0..SAMPLES.len() {
            let mut keys = Vec::new();
            for l in (0..lanes).filter(|&l| runs[l] && past.get(s * lanes + l) != Some(&true)) {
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

    pub(super) fn meet(&self, a: (&Access, &Cells), b: (&Access, &Cells), read_last: bool) -> Option<Meeting> {
        let (lanes, half, pair) = (self.lanes(), self.half(), Pair::new(self, a, b));
        let rests = || Some(Meeting { halves: false, sure: Sure::ListedTwice, lanes: [0; 2], drawn: 0, at: Vec::new() });
        if pair.listed && pair.one_choice() {
            return rests();
        }
        if pair.always_apart() || pair.at_most == Sure::Always && pair.never_share() {
            return None;
        }
        let same_way = !read_last && a.0.block == b.0.block;
        let in_step = std::ptr::eq(a.0, b.0) || same_way && (0..lanes).any(|l| a.1.runs[l] && pair.may_be_one_cell(l));
        if in_step && self.one_wave {
            return None;
        }
        let rank = |halves: bool, sure: Sure| (sure != Sure::Oddly, halves, sure);
        let most = rank(!self.one_wave && lanes > half, pair.at_most);
        let mut found: Option<Meeting> = None;
        for i in (0..lanes).filter(|&i| a.1.runs[i]) {
            for j in (0..lanes).filter(|&j| j != i && j / self.wave == i / self.wave && b.1.runs[j]) {
                let halves = i / half != j / half;
                let known = found.as_ref().is_some_and(|f| rank(f.halves, f.sure) >= rank(halves, pair.at_most));
                if in_step && !halves || known || a.1.never_both(i, b.1, j, lanes) {
                    continue;
                }
                let Some((sure, drawn)) = pair.meets_in(i, j) else { continue };
                if found.as_ref().is_none_or(|f| rank(f.halves, f.sure) < rank(halves, sure)) {
                    let at = a.1.place.iter().map(|p| p.at[i]).collect();
                    found = Some(Meeting { halves, sure, lanes: [i, j].map(|l| self.real(l)), drawn, at });
                }
                if found.as_ref().is_some_and(|f| rank(f.halves, f.sure) >= most) {
                    return found;
                }
            }
        }
        if found.is_none() && pair.listed { rests() } else { found }
    }

    pub(super) fn meet_across(&self, a: (&Access, &Cells), b: (&Access, &Cells)) -> bool {
        let (lanes, pair) = (self.lanes(), Pair::new(self, a, b));
        let meet = |i: usize, j: usize| {
            let run = a.1.runs[i] && b.1.runs[j] && !a.1.never_both(i, b.1, j, lanes);
            run && pair.meets_in(i, j).is_some_and(|(sure, _)| sure >= Sure::AtTimes)
        };
        let many = !self.next || a.1.follows_the_group() && b.1.follows_the_group();
        many && (0..self.wave.min(lanes)).any(|i| (self.wave..lanes).any(|j| meet(i, j) || meet(j, i)))
    }
}

struct Pair<'a> {
    a: &'a Access,
    b: &'a Access,
    at: &'a Cells,
    bt: &'a Cells,
    lanes: usize,
    shaped: bool,
    known: Vec<bool>,
    listed: bool,
    one_value: bool,
    bytes: &'static [u64],
    at_most: Sure,
}

impl<'a> Pair<'a> {
    fn new(group: &Group, (a, at): (&'a Access, &'a Cells), (b, bt): (&'a Access, &'a Cells)) -> Self {
        let shaped = a.place.len() == b.place.len() && (a.unit.spans() == b.unit.spans() || a.place.len() == 1);
        let alike = |x: &[Row], y: &[Row]| -> Vec<bool> { x.iter().zip(y).map(|(p, q)| p.of.all == q.of.all).collect() };
        let known = alike(&at.place, &bt.place);
        let listed = at.listed() || bt.listed();
        let writes = a.what == Use::Write && b.what == Use::Write && a.unit == b.unit;
        let valued = writes && !at.values.is_empty() && at.values.len() == bt.values.len();
        let one_value = valued && alike(&at.values, &bt.values).iter().all(|&k| k);
        let bytes: &'static [u64] = match (a.unit, b.unit) {
            (Unit::Cells, Unit::Bytes(_)) if b.what == Use::Both => &ELEMENT_BYTES[2..3],
            (Unit::Bytes(_), Unit::Cells) if a.what == Use::Both => &ELEMENT_BYTES[2..3],
            (Unit::Cells, Unit::Bytes(_)) | (Unit::Bytes(_), Unit::Cells) => &ELEMENT_BYTES,
            _ => &ELEMENT_BYTES[..1],
        };
        let at_most = if listed || !shaped || known.iter().any(|&k| !k) { Sure::Perhaps } else { Sure::Always };
        Self { a, b, at, bt, lanes: group.lanes(), shaped, known, listed, one_value, bytes, at_most }
    }

    fn one_choice(&self) -> bool {
        self.a.chosen == self.b.chosen && self.a.unit == self.b.unit && self.a.from & TURNS == 0
    }

    fn never_share(&self) -> bool {
        let keyed = self.a.unit.spans() == self.b.unit.spans() && !self.at.keys.is_empty() && !self.bt.keys.is_empty();
        keyed && !self.at.keys.iter().zip(&self.bt.keys).any(|(x, y)| share(x, y))
    }

    fn meets(&self, size: u64, x: usize, y: usize) -> Meets {
        if self.at.past.get(x) == Some(&true) || self.bt.past.get(y) == Some(&true) {
            return Meets::Never;
        }
        let mut meets = if self.shaped { Meets::Surely } else { Meets::Perhaps };
        for (k, (p, q)) in self.at.place.iter().zip(&self.bt.place).enumerate() {
            let last = k + 1 == self.at.place.len();
            let (true, true, Some(p), Some(q)) = (self.shaped, self.known[k], p.at[x], q.at[y]) else {
                meets = Meets::Perhaps;
                continue;
            };
            if self.apart(last, size, p, q) {
                return Meets::Never;
            }
        }
        meets
    }

    fn apart(&self, last: bool, size: u64, p: u64, q: u64) -> bool {
        let [(p, m), (q, n)] = [(p, self.a.unit), (q, self.b.unit)].map(|(at, unit)| match unit {
            Unit::Bytes(n) if last => (at, u64::from(n)),
            Unit::Cells if last => (at.wrapping_mul(size), size),
            _ => (at, 1),
        });
        p >= q.saturating_add(n) || q >= p.saturating_add(m)
    }

    fn always_apart(&self) -> bool {
        let count = self.at.place.len();
        let apart = |k: usize| {
            let (p, q) = (&self.at.place[k], &self.bt.place[k]);
            let at = |s: usize| p.at[s * self.lanes].zip(q.at[s * self.lanes]);
            let here = |s: usize| at(s).is_some_and(|(p, q)| self.bytes.iter().all(|&size| self.apart(k + 1 == count, size, p, q)));
            self.known[k] && p.one && q.one && (0..SAMPLES.len()).all(here)
        };
        self.shaped && (0..count).any(apart)
    }

    fn may_be_one_cell(&self, l: usize) -> bool {
        (0..SAMPLES.len()).any(|s| self.meets(self.bytes[0], s * self.lanes + l, s * self.lanes + l) != Meets::Never)
    }

    fn meets_in(&self, i: usize, j: usize) -> Option<(Sure, u32)> {
        let (mut hits, mut doubts) = (0u32, 0u32);
        for s in 0..SAMPLES.len() {
            let [x, y] = [i, j].map(|l| s * self.lanes + l);
            let same = |(p, q): (&Row, &Row)| p.at[x].is_some() && p.at[x] == q.at[y];
            if self.one_value && self.at.values.iter().zip(&self.bt.values).all(same) {
                continue;
            }
            let by_size = self.bytes.iter().map(|&size| self.meets(size, x, y));
            let (least, top) = by_size.fold((Meets::Surely, Meets::Never), |(least, top), m| (least.min(m), top.max(m)));
            if top == Meets::Never || self.at.listed_twice(x, s * self.lanes + j) || self.bt.listed_twice(s * self.lanes + i, y) {
                continue;
            }
            hits |= u32::from(least == Meets::Surely) << s;
            doubts |= u32::from(least != top || top == Meets::Perhaps) << s;
        }
        let wide = |k: u32| SAMPLES.iter().enumerate().any(|(s, of)| of.wide && k >> s & 1 != 0);
        let sure = match (hits, doubts) {
            (0, 0) => return None,
            _ if !wide(hits | doubts) => Sure::Oddly,
            _ if self.listed || doubts != 0 => Sure::Perhaps,
            (k, _) if k.count_ones() as usize == SAMPLES.len() => Sure::Always,
            _ => Sure::AtTimes,
        };
        Some((sure, hits | doubts))
    }
}

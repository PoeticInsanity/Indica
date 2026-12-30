// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use super::{Bin, Cast, Effect, Module, Op, Term, TypeDef, V, for_each_operand, pred, successors};
use crate::emit::bitcode::{Rmw, code};
use crate::emit::by_hash::current_hash;
use crate::emit::tried::{self, FEWER_WAITS};

const GROUP_SPACE: u32 = 3;
const DEPTH: u32 = 24;
const ROOM: u32 = 256;
const MOST_THREADS: u32 = 1024;

const TEXTURE_LOAD: i64 = 66;
const TEXTURE_STORE: i64 = 67;
const BUFFER_LOAD: i64 = 68;
const BUFFER_STORE: i64 = 69;
const UPDATE_COUNTER: i64 = 70;
const ATOMIC_BIN_OP: i64 = 78;
const EXCHANGE: i64 = 8;
const ALONE: u8 = 32;
const WAVE_IS_FIRST: i64 = 110;
const WAVE_LANE: i64 = 111;
const WAVE_COUNT_BITS: i64 = 135;
const RAW_LOAD: i64 = 139;
const RAW_STORE: i64 = 140;
const RAY_QUERY: std::ops::RangeInclusive<i64> = 178..=215;

const KEEP_EVERY_WAIT: [u64; 1] = [0x070a_5e1b_3f1b_d670];

thread_local! {
    static EVERY_WAIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static NEEDED_WAITS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn with_every_wait<R>(f: impl FnOnce() -> R) -> R {
    crate::emit::held_while(&EVERY_WAIT, f)
}

pub(crate) fn with_needed_waits<R>(f: impl FnOnce() -> R) -> R {
    crate::emit::held_while(&NEEDED_WAITS, f)
}

pub(crate) fn fewer_waits_on() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let asked = || *ASKED.get_or_init(|| std::env::var(FEWER_WAITS).is_ok_and(|value| value.trim() == "1"));
    let wanted = || tried::takes(FEWER_WAITS) || !EVERY_WAIT.get() && (NEEDED_WAITS.get() || asked());
    !KEEP_EVERY_WAIT.contains(&current_hash()) && wanted()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Trade {
    pub stores: Vec<u32>,
    pub loads: Vec<u32>,
    pub first: u32,
    pub cells: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Waits {
    pub threads: [u32; 3],
    pub lanes: u32,
    pub ours: Vec<u32>,
    pub trades: Vec<Trade>,
    pub title_places: Vec<u32>,
    pub ticket: Option<u32>,
    pub title: u32,
    pub most: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fewer {
    pub before: usize,
    pub after: usize,
    pub joined: usize,
    pub dwords: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct By {
    lane: bool,
    thread: bool,
}

impl By {
    fn or(self, other: By) -> By {
        By { lane: self.lane || other.lane, thread: self.thread || other.thread }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Place {
    Cells { at: Vec<u32>, lane: bool },
    Title,
    Anywhere,
    Outside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Way {
    Read,
    Write,
    Atomic(Option<u8>),
}

struct Access {
    id: u32,
    kind: usize,
}

enum Mark {
    Wait(usize),
    Access(usize),
}

struct Threads<'m> {
    m: &'m Module,
    w: &'m Waits,
    entry: HashSet<u32>,
    title: HashSet<u32>,
    seen: HashMap<(u32, u32), Option<u32>>,
}

impl Threads<'_> {
    fn count(&self) -> u32 {
        self.w.threads.iter().product()
    }

    fn of(&mut self, v: V, thread: u32, depth: u32) -> Option<u32> {
        let i = match v {
            V::Const(_) => return self.m.int_value(v).map(|x| x as u32),
            V::Inst(i) => i,
            _ => return None,
        };
        if let Some(&known) = self.seen.get(&(i, thread)) {
            return known;
        }
        if depth == 0 {
            return None;
        }
        self.seen.insert((i, thread), None);
        let x = self.work(i, thread, depth - 1);
        self.seen.insert((i, thread), x);
        x
    }

    fn work(&mut self, i: u32, thread: u32, d: u32) -> Option<u32> {
        let m = self.m;
        let inst = &m.insts[i as usize];
        let fixed = self.w.lanes != 0;
        let first = thread - thread.checked_rem(self.w.lanes).unwrap_or(0);
        match &inst.op {
            Op::Bin(Bin::And, a, b) if fixed && m.int_bits(inst.ty) == Some(32) && self.first_lane_of(*a).is_some() => {
                let mask = self.of(*b, thread, d)?;
                self.word_of_the_first(*a, mask, thread, d)
            }
            Op::Bin(op, a, b) if m.int_bits(inst.ty) == Some(32) => {
                let (x, y) = (self.of(*a, thread, d)?, self.of(*b, thread, d)?);
                match op {
                    Bin::Add => Some(x.wrapping_add(y)),
                    Bin::Sub => Some(x.wrapping_sub(y)),
                    Bin::Mul => Some(x.wrapping_mul(y)),
                    Bin::And => Some(x & y),
                    Bin::Or => Some(x | y),
                    Bin::Xor => Some(x ^ y),
                    Bin::Shl => x.checked_shl(y),
                    Bin::LShr => x.checked_shr(y),
                    Bin::UDiv => x.checked_div(y),
                    Bin::URem => x.checked_rem(y),
                    Bin::SDiv | Bin::AShr => None,
                }
            }
            Op::Bin(op, a, b) if m.int_bits(inst.ty) == Some(1) => {
                let (x, y) = (self.of(*a, thread, d)? & 1, self.of(*b, thread, d)? & 1);
                match op {
                    Bin::And => Some(x & y),
                    Bin::Or => Some(x | y),
                    Bin::Xor => Some(x ^ y),
                    _ => None,
                }
            }
            Op::Cmp(p, a, b) if m.int_bits(m.type_of(*a)) == Some(32) => {
                let (x, y) = (self.of(*a, thread, d)?, self.of(*b, thread, d)?);
                let (sx, sy) = (x as i32, y as i32);
                Some(u32::from(match *p {
                    pred::EQ => x == y,
                    pred::NE => x != y,
                    pred::IUGT => x > y,
                    pred::IUGE => x >= y,
                    pred::IULT => x < y,
                    pred::IULE => x <= y,
                    pred::SGT => sx > sy,
                    pred::SGE => sx >= sy,
                    pred::SLT => sx < sy,
                    pred::SLE => sx <= sy,
                    _ => return None,
                }))
            }
            Op::Select(c, a, b) => match self.of(*c, thread, d) {
                Some(c) => self.of(if c & 1 != 0 { *a } else { *b }, thread, d),
                None => {
                    let x = self.of(*a, thread, d)?;
                    (self.of(*b, thread, d)? == x).then_some(x)
                }
            },
            Op::Cast(Cast::ZExt, a) if m.int_bits(inst.ty) == Some(32) => {
                let bits = m.int_bits(m.type_of(*a)).filter(|&bits| bits <= 32)?;
                self.of(*a, thread, d).map(|x| if bits < 32 { x & ((1 << bits) - 1) } else { x })
            }
            Op::Call(_, args) => {
                let [gx, gy, _] = self.w.threads;
                match m.op_code(i)? {
                    code::FLAT_THREAD => Some(thread),
                    code::THREAD_IN_GROUP => match m.int_value(args[1])? {
                        0 => Some(thread % gx),
                        1 => Some(thread / gx % gy),
                        2 => Some(thread / gx / gy),
                        _ => None,
                    },
                    WAVE_LANE => thread.checked_rem(self.w.lanes),
                    WAVE_IS_FIRST if fixed && self.entry.contains(&i) => Some(u32::from(thread == first)),
                    WAVE_COUNT_BITS if fixed && self.entry.contains(&i) => {
                        let every = m.int_value(args[1]).is_some_and(|on| on & 1 != 0);
                        every.then(|| self.w.lanes.min(self.count() - first))
                    }
                    code::READ_LANE_FIRST if fixed => self.word_of_the_first(V::Inst(i), u32::MAX, thread, d),
                    _ => None,
                }
            }
            Op::AtomicRmw(Rmw::Add, p, _) if fixed && thread == first && self.w.ticket.is_some() => {
                (m.int_value(m.group_index(*p)?) == self.w.ticket.map(i64::from)).then_some(first)
            }
            _ => None,
        }
    }

    fn first_lane_of(&self, v: V) -> Option<(u32, V)> {
        let V::Inst(i) = v else { return None };
        match &self.m.insts[i as usize].op {
            Op::Call(_, args) if self.m.op_code(i) == Some(code::READ_LANE_FIRST) => Some((i, args[1])),
            _ => None,
        }
    }

    fn word_of_the_first(&mut self, v: V, mask: u32, thread: u32, d: u32) -> Option<u32> {
        let (i, x) = self.first_lane_of(v)?;
        let first = thread - thread % self.w.lanes;
        let last = (first + self.w.lanes).min(self.count());
        let word = self.of(x, first, d)? & mask;
        let alike = (first..last).all(|t| self.of(x, t, d).is_some_and(|y| y & mask == word));
        (alike || self.entry.contains(&i) && !self.by(x, DEPTH).thread).then_some(word)
    }

    fn by(&self, v: V, depth: u32) -> By {
        let V::Inst(i) = v else { return By::default() };
        let m = self.m;
        match m.op_code(i) {
            Some(code::FLAT_THREAD | code::THREAD_IN_GROUP) => return By { thread: true, lane: false },
            Some(WAVE_LANE | WAVE_IS_FIRST) => return By { thread: false, lane: true },
            Some(code::READ_LANE_FIRST) if self.w.ticket.is_none() => return By::default(),
            _ => {}
        }
        if matches!(m.insts[i as usize].op, Op::AtomicRmw(..)) {
            return By { thread: false, lane: true };
        }
        if depth == 0 {
            return By { thread: true, lane: true };
        }
        let mut by = By::default();
        for_each_operand(&m.insts[i as usize].op, |v| by = by.or(self.by(v, depth - 1)));
        by
    }

    fn place(&mut self, pointer: V) -> Option<Place> {
        let index = self.m.group_index(pointer)?;
        let unknown = match pointer {
            V::Inst(i) if self.title.contains(&i) => Place::Title,
            _ => Place::Anywhere,
        };
        let at: Option<Vec<u32>> = (0..self.count()).map(|thread| self.of(index, thread, DEPTH)).collect();
        let Some(at) = at else { return Some(unknown) };
        if at.iter().all(|&x| x == at[0]) {
            return Some(Place::Cells { at, lane: false });
        }
        Some(match self.by(index, DEPTH) {
            By { lane: true, thread: true } => unknown,
            By { lane, .. } => Place::Cells { at, lane },
        })
    }
}

struct Reach {
    threads: HashMap<u32, Option<u32>>,
    lane: Option<bool>,
}

impl Reach {
    fn of(place: &Place) -> Option<Reach> {
        let Place::Cells { at, lane } = place else { return None };
        let mut threads = HashMap::new();
        for (thread, &cell) in (0..).zip(at) {
            threads.entry(cell).and_modify(|alone| *alone = None).or_insert(Some(thread));
        }
        let one = threads.len() == 1;
        Some(Reach { threads, lane: (!one).then_some(*lane) })
    }

    fn meets(&self, other: &Reach) -> bool {
        let alike = self.lane.is_none() || other.lane.is_none() || self.lane == other.lane;
        let (few, many) = if self.threads.len() <= other.threads.len() { (self, other) } else { (other, self) };
        let another = |x: Option<u32>, y: Option<u32>| !alike || x.is_none() || x != y;
        few.threads.iter().any(|(cell, &x)| many.threads.get(cell).is_some_and(|&y| another(x, y)))
    }
}

fn meet(a: (&Place, &Option<Reach>), b: (&Place, &Option<Reach>), title: u32) -> bool {
    match (a.0, b.0) {
        (Place::Outside, _) | (_, Place::Outside) => a.0 == b.0,
        (Place::Title, Place::Cells { at, .. }) | (Place::Cells { at, .. }, Place::Title) => at.iter().any(|&k| k < title),
        _ => match (a.1, b.1) {
            (Some(x), Some(y)) => x.meets(y),
            _ => true,
        },
    }
}

fn clash(a: Way, b: Way) -> bool {
    match (a, b) {
        (Way::Read, Way::Read) => false,
        (Way::Atomic(Some(x)), Way::Atomic(Some(y))) => x != y,
        _ => true,
    }
}

struct Flow {
    marks: Vec<Vec<Mark>>,
    preds: Vec<Vec<usize>>,
    next: Vec<Vec<usize>>,
    waits: Vec<(usize, usize)>,
    accesses: Vec<Access>,
    kinds: Vec<(Way, Place)>,
}

impl Flow {
    fn met(&self, start: (usize, usize), back: bool, open: impl Fn(usize) -> bool) -> Vec<usize> {
        let mut out = Vec::new();
        let mut seen = vec![false; self.marks.len()];
        let mut work = vec![start];
        while let Some((b, k)) = work.pop() {
            let marks = &self.marks[b];
            let mut pass = |mark: &Mark| match *mark {
                Mark::Access(a) => {
                    out.push(a);
                    true
                }
                Mark::Wait(w) => open(w),
            };
            let through = if back { marks[..k].iter().rev().all(&mut pass) } else { marks[k..].iter().all(&mut pass) };
            if !through {
                continue;
            }
            for &n in if back { &self.preds[b] } else { &self.next[b] } {
                if !std::mem::replace(&mut seen[n], true) {
                    work.push((n, if back { self.marks[n].len() } else { 0 }));
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn kinds_of(&self, met: &[usize]) -> Vec<usize> {
        let mut kinds: Vec<usize> = met.iter().map(|&a| self.accesses[a].kind).collect();
        kinds.sort_unstable();
        kinds.dedup();
        kinds
    }

    fn clashes(&self, title: u32) -> Vec<bool> {
        let n = self.kinds.len();
        let reach: Vec<Option<Reach>> = self.kinds.iter().map(|(_, place)| Reach::of(place)).collect();
        let whole = |k: usize| (&self.kinds[k].1, &reach[k]);
        let meets = |a: usize, b: usize| clash(self.kinds[a].0, self.kinds[b].0) && meet(whole(a), whole(b), title);
        (0..n * n).map(|k| meets(k / n, k % n)).collect()
    }
}

impl Module {
    pub(crate) fn group_waits(&self) -> usize {
        let meets = |&i: &u32| {
            let mode = || self.op_args(i).get(1).and_then(|&v| self.int_value(v));
            self.op_code(i) == Some(code::BARRIER) && mode().is_none_or(|mode| mode & 1 != 0)
        };
        let reached = self.reached();
        let live = self.blocks.iter().zip(reached).filter(|x| x.1);
        live.map(|(b, _)| b.body.iter().copied().filter(meets).count()).sum()
    }

    pub(crate) fn newest(&self) -> u32 {
        self.insts.len() as u32 - 1
    }

    pub(crate) fn fewer_waits(&mut self, w: &Waits, dwords: u32) -> Option<Fewer> {
        let threads: u32 = w.threads.iter().product();
        if w.ours.is_empty() || threads <= w.lanes || threads > MOST_THREADS || self.blocks.is_empty() {
            return None;
        }
        let global = self.only_group_memory()?;
        let before = self.waits_of(w).len();
        if before == 0 {
            return None;
        }
        let kept = self.clone();
        match self.with_fewer_waits(w, global, dwords) {
            Some(found) if found.after < before && kept.in_step_with(self, w, threads) => Some(Fewer { before, ..found }),
            _ => {
                *self = kept;
                None
            }
        }
    }

    fn in_step_with(&self, fewer: &Module, w: &Waits, threads: u32) -> bool {
        let left: HashSet<u32> = fewer.waits_of(w).into_iter().collect();
        let gone: HashSet<u32> = w.ours.iter().copied().filter(|i| !left.contains(i)).collect();
        let mut without = self.clone();
        for b in &mut without.blocks {
            b.body.retain(|i| !gone.contains(i));
        }
        let (found, ends) = (without.meetings(threads), self.meetings(threads).ends);
        let in_step = found.apart.is_empty() && found.ends.iter().all(|b| ends.contains(b));
        if !in_step {
            crate::emit::fired("WAITS-KEPT-IN-STEP");
        }
        in_step
    }

    fn with_fewer_waits(&mut self, w: &Waits, global: u32, dwords: u32) -> Option<Fewer> {
        let mut w = w.clone();
        self.drop_unread_trades(&mut w);
        let dwords = self.part_trades(&mut w, global, dwords);
        let joined = self.join_trades(&w);
        self.drop_waits(&w)?;
        let after = self.waits_of(&w).len();
        self.trades_hold(&w)?.then_some(Fewer { before: 0, after, joined, dwords })
    }

    fn only_group_memory(&self) -> Option<u32> {
        let mut all = self.globals.iter().enumerate().filter(|(_, g)| g.space == GROUP_SPACE);
        let (n, g) = all.next()?;
        let one = all.next().is_none() && g.init.is_none();
        let words = matches!(self.types[g.ty.0 as usize], TypeDef::Array(_, of) if self.int_bits(of) == Some(32));
        (one && words).then_some(n as u32)
    }

    fn group_index(&self, p: V) -> Option<V> {
        let V::Inst(i) = p else { return None };
        match &self.insts[i as usize].op {
            Op::Gep(_, V::Global(g), at) if at.len() == 2 && self.int_value(at[0]) == Some(0) => {
                (self.globals[*g as usize].space == GROUP_SPACE).then_some(at[1])
            }
            _ => None,
        }
    }

    fn pointer(&self, i: u32) -> Option<V> {
        match self.insts[i as usize].op {
            Op::Load(p) | Op::Store(p, _) | Op::AtomicRmw(_, p, _) | Op::CmpXchg(p, ..) => Some(p),
            _ => None,
        }
    }

    fn block_of_each(&self) -> HashMap<u32, usize> {
        let reached = self.reached();
        let live = (0..self.blocks.len()).filter(|&b| reached[b]);
        live.flat_map(|b| self.blocks[b].body.iter().map(move |&i| (i, b))).collect()
    }

    fn waits_of(&self, w: &Waits) -> Vec<u32> {
        let home = self.block_of_each();
        let mut all: Vec<u32> = w.ours.iter().copied().filter(|i| home.contains_key(i)).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    fn drop_unread_trades(&mut self, w: &mut Waits) {
        let home = self.block_of_each();
        for t in &mut w.trades {
            t.stores.retain(|i| home.contains_key(i));
            t.loads.retain(|i| home.contains_key(i));
        }
        if !self.each_trade_keeps_its_cells(w) {
            return;
        }
        let unread: HashSet<u32> = w.trades.iter().filter(|t| t.loads.is_empty()).flat_map(|t| &t.stores).copied().collect();
        w.trades.retain(|t| !t.loads.is_empty());
        for b in &mut self.blocks {
            b.body.retain(|i| !unread.contains(i));
        }
    }

    fn threads<'m>(&'m self, w: &'m Waits) -> Threads<'m> {
        Threads {
            m: self,
            w,
            entry: self.blocks[0].body.iter().copied().collect(),
            title: w.title_places.iter().copied().collect(),
            seen: HashMap::new(),
        }
    }

    fn each_trade_keeps_its_cells(&self, w: &Waits) -> bool {
        let owner: HashMap<u32, usize> = w
            .trades
            .iter()
            .enumerate()
            .flat_map(|(n, t)| t.stores.iter().chain(&t.loads).map(move |&i| (i, n)))
            .collect();
        let of = |t: &Trade| t.first..t.first + t.cells;
        let mut threads = self.threads(w);
        self.block_of_each().into_keys().all(|i| {
            let Some(place) = self.pointer(i).and_then(|p| threads.place(p)) else { return true };
            match (owner.get(&i), place) {
                (Some(&n), Place::Cells { at, .. }) => at.iter().all(|k| of(&w.trades[n]).contains(k)),
                (None, Place::Cells { at, .. }) => !w.trades.iter().any(|t| at.iter().any(|k| of(t).contains(k))),
                (None, Place::Title) => w.trades.iter().all(|t| t.first >= w.title),
                _ => false,
            }
        })
    }

    fn part_trades(&mut self, w: &mut Waits, global: u32, dwords: u32) -> u32 {
        if w.trades.len() < 2 || !self.each_trade_keeps_its_cells(w) {
            return dwords;
        }
        let order: HashMap<u32, usize> = {
            let (rpo, ..) = self.analyze();
            rpo.iter().flat_map(|&b| &self.blocks[b].body).enumerate().map(|(k, &i)| (i, k)).collect()
        };
        w.trades.sort_by_key(|t| t.loads.iter().filter_map(|i| order.get(i)).min().copied());
        let room = dwords.next_power_of_two().max(ROOM).min(w.most);
        let mut taken = HashSet::new();
        let mut next = dwords;
        for t in &mut w.trades {
            if taken.insert(t.first) || next + t.cells > room {
                continue;
            }
            let by = next - t.first;
            for &i in t.stores.iter().chain(&t.loads) {
                self.move_cells(i, by);
            }
            t.first = next;
            next += t.cells;
        }
        if next > dwords {
            self.resize_group_memory(global, next);
        }
        next
    }

    fn move_cells(&mut self, access: u32, by: u32) {
        let Some(V::Inst(old)) = self.pointer(access) else { return };
        let (Some(index), &Op::Gep(_, base, _)) = (self.group_index(V::Inst(old)), &self.insts[old as usize].op) else { return };
        let home = |b: usize| self.blocks[b].body.iter().position(|&i| i == access);
        let Some((block, k)) = (0..self.blocks.len()).find_map(|b| Some((b, home(b)?))) else { return };
        let rest = self.blocks[block].body.split_off(k);
        let moved = match self.int_value(index) {
            Some(x) => self.i32((x as u32).wrapping_add(by)),
            None => {
                let by = self.i32(by);
                self.bin(block, Bin::Add, index, by)
            }
        };
        let ptr = self.element(block, base, moved);
        if let Op::Load(p) | Op::Store(p, _) = &mut self.insts[access as usize].op {
            *p = ptr;
        }
        self.blocks[block].body.extend(rest);
    }

    fn resize_group_memory(&mut self, global: u32, dwords: u32) {
        let TypeDef::Array(_, of) = self.types[self.globals[global as usize].ty.0 as usize] else { return };
        let ty = self.array(dwords, of);
        let ptr = self.ptr_in(ty, GROUP_SPACE);
        let g = &mut self.globals[global as usize];
        (g.ty, g.ptr) = (ty, ptr);
        for inst in &mut self.insts {
            if let Op::Gep(from, V::Global(n), _) = &mut inst.op
                && *n == global
            {
                *from = ty;
            }
        }
    }

    fn may_go_first(&self, effects: &[Effect], i: u32) -> bool {
        match self.class(effects, i) {
            Effect::Pure => true,
            Effect::Lanes => !matches!(self.insts[i as usize].op, Op::Phi(_)),
            Effect::Reads => match &self.insts[i as usize].op {
                Op::Call(_, args) => self.op_code(i).is_some() && args.len() > 1 && self.read_only(args[1]),
                _ => false,
            },
            Effect::Writes => false,
        }
    }

    fn join_trades(&mut self, w: &Waits) -> usize {
        let effects = self.effects();
        let ours: HashSet<u32> = w.ours.iter().copied().collect();
        let owner: HashMap<u32, usize> = w.trades.iter().enumerate().flat_map(|(n, t)| t.stores.iter().map(move |&i| (i, n))).collect();
        let mut joined = 0;
        for b in 0..self.blocks.len() {
            let stores: Vec<u32> = self.blocks[b].body.iter().copied().filter(|i| owner.contains_key(i)).collect();
            for (k, &store) in stores.iter().enumerate().skip(1) {
                let trade = &w.trades[owner[&store]];
                let body = &self.blocks[b].body;
                if trade.stores.len() != 1 || !trade.loads.iter().all(|i| body.contains(i)) {
                    continue;
                }
                let at: HashMap<u32, usize> = body.iter().enumerate().map(|(p, &i)| (i, p)).collect();
                let apart = |i: &u32| {
                    let t = &w.trades[owner[i]];
                    t.first + t.cells <= trade.first || trade.first + trade.cells <= t.first
                };
                let earlier = (0..k).filter(|&n| w.trades[owner[&stores[n]]].stores.len() == 1 && stores[n..k].iter().all(apart));
                let found = earlier.into_iter().find_map(|n| {
                    let wait = (at[&stores[n]] + 1..at[&store]).find(|&p| ours.contains(&body[p]))?;
                    Some((wait, self.what_it_takes(&effects, &at, wait, store)?))
                });
                let Some((wait, going)) = found else { continue };
                let leaves: HashSet<u32> = going.iter().copied().collect();
                let mut new = Vec::with_capacity(body.len());
                for (p, &i) in body.iter().enumerate() {
                    if p == wait {
                        new.extend(&going);
                    }
                    if !leaves.contains(&i) {
                        new.push(i);
                    }
                }
                self.blocks[b].body = new;
                joined += 1;
            }
        }
        joined
    }

    fn what_it_takes(&self, effects: &[Effect], at: &HashMap<u32, usize>, wait: usize, store: u32) -> Option<Vec<u32>> {
        let mut going = vec![store];
        let mut k = 0;
        while k < going.len() {
            let mut asked = Vec::new();
            for_each_operand(&self.insts[going[k] as usize].op, |v| {
                if let V::Inst(x) = v {
                    asked.push(x);
                }
            });
            for x in asked {
                if at.get(&x).is_none_or(|&p| p < wait) || going.contains(&x) {
                    continue;
                }
                if !self.may_go_first(effects, x) {
                    return None;
                }
                going.push(x);
            }
            k += 1;
        }
        going.sort_unstable_by_key(|i| at[i]);
        Some(going)
    }

    fn drop_waits(&mut self, w: &Waits) -> Option<()> {
        let all = self.waits_of(w);
        let flow = self.flow_of_accesses(w, &all)?;
        let (n, clashes) = (flow.kinds.len(), flow.clashes(w.title));
        let needed = |wait: usize, gone: &[bool]| {
            let open = |k: usize| k == wait || gone.get(k) == Some(&true);
            let (b, p) = flow.waits[wait];
            let before = flow.kinds_of(&flow.met((b, p), true, open));
            let after = flow.kinds_of(&flow.met((b, p + 1), false, open));
            before.iter().any(|a| after.iter().any(|b| clashes[a * n + b]))
        };
        let mut gone = vec![false; all.len()];
        let mut free: Vec<usize> = (0..all.len()).filter(|&k| !needed(k, &gone)).collect();
        let depth = self.loop_depths();
        let order: HashMap<usize, usize> = self.analyze().0.into_iter().enumerate().map(|(k, b)| (b, k)).collect();
        free.sort_by_key(|&k| {
            let (b, p) = flow.waits[k];
            (std::cmp::Reverse(depth[b]), order.get(&b).copied(), p)
        });
        for k in free {
            if !needed(k, &gone) {
                gone[k] = true;
            }
        }
        let dead: HashSet<u32> = all.iter().zip(&gone).filter(|x| *x.1).map(|x| *x.0).collect();
        for b in &mut self.blocks {
            b.body.retain(|i| !dead.contains(i));
        }
        Some(())
    }

    fn trades_hold(&self, w: &Waits) -> Option<bool> {
        let flow = self.flow_of_accesses(w, &self.waits_of(w))?;
        let (n, clashes) = (flow.kinds.len(), flow.clashes(w.title));
        let stores: HashSet<u32> = w.trades.iter().flat_map(|t| &t.stores).copied().collect();
        let starts = flow.waits.iter().map(|&(b, p)| (b, p + 1)).chain([(0, 0)]);
        Some(starts.into_iter().all(|start| {
            let met = flow.met(start, false, |_| false);
            let ours = met.iter().filter(|&&a| stores.contains(&flow.accesses[a].id));
            ours.into_iter().all(|&a| {
                let kind = flow.accesses[a].kind;
                met.iter().all(|&b| a == b || !clashes[kind * n + flow.accesses[b].kind])
            })
        }))
    }

    fn flow_of_accesses(&self, w: &Waits, ours: &[u32]) -> Option<Flow> {
        let known: HashMap<u32, usize> = ours.iter().enumerate().map(|(k, &i)| (i, k)).collect();
        let tagged: HashSet<u32> = w.trades.iter().flat_map(|t| t.stores.iter().chain(&t.loads)).copied().collect();
        let used = self.used();
        let (rpo, preds, _) = self.analyze();
        let mut flow = Flow {
            marks: (0..self.blocks.len()).map(|_| Vec::new()).collect(),
            preds,
            next: self.blocks.iter().map(|b| successors(b.term).to_vec()).collect(),
            waits: vec![(0, 0); ours.len()],
            accesses: Vec::new(),
            kinds: Vec::new(),
        };
        let mut threads = self.threads(w);
        let mut ids: HashMap<(Way, Place), usize> = HashMap::new();
        for &b in &rpo {
            for &i in &self.blocks[b].body {
                let met = match &self.insts[i as usize].op {
                    Op::Call(_, args) => match self.op_code(i) {
                        Some(code::BARRIER) => {
                            if args.get(1).and_then(|&v| self.int_value(v)).is_none_or(|mode| mode & 1 != 0) {
                                let at = (b, flow.marks[b].len());
                                let k = known.get(&i).copied().unwrap_or(flow.waits.len());
                                match flow.waits.get_mut(k) {
                                    Some(place) => *place = at,
                                    None => flow.waits.push(at),
                                }
                                flow.marks[b].push(Mark::Wait(k));
                            }
                            None
                        }
                        Some(TEXTURE_LOAD | BUFFER_LOAD | RAW_LOAD) => {
                            (!self.read_only(args[1])).then_some((Way::Read, Place::Outside))
                        }
                        Some(TEXTURE_STORE | BUFFER_STORE | RAW_STORE) => Some((Way::Write, Place::Outside)),
                        Some(UPDATE_COUNTER) => Some((Way::Atomic(Some(u8::MAX)), Place::Outside)),
                        Some(ATOMIC_BIN_OP) => {
                            let op = args.get(2).and_then(|&v| self.int_value(v)).filter(|op| (0..EXCHANGE).contains(op));
                            Some((Way::Atomic(op.map(|op| ALONE + op as u8)), Place::Outside))
                        }
                        Some(op) if RAY_QUERY.contains(&op) => None,
                        _ => self.may_write(i).then_some((Way::Write, Place::Outside)),
                    },
                    op => match self.pointer(i) {
                        Some(p) if self.space_of(p) == Some(GROUP_SPACE) => {
                            let place = threads.place(p)?;
                            if tagged.contains(&i) && !matches!(place, Place::Cells { .. }) {
                                return None;
                            }
                            let way = match op {
                                Op::Load(_) => Way::Read,
                                Op::Store(..) => Way::Write,
                                Op::AtomicRmw(op, ..) if !used[i as usize] && *op != Rmw::Xchg => Way::Atomic(Some(*op as u8)),
                                _ => Way::Atomic(None),
                            };
                            Some((way, place))
                        }
                        _ => None,
                    },
                };
                if let Some(kind) = met {
                    let next = flow.kinds.len();
                    let id = *ids.entry(kind.clone()).or_insert(next);
                    if id == next {
                        flow.kinds.push(kind);
                    }
                    flow.marks[b].push(Mark::Access(flow.accesses.len()));
                    flow.accesses.push(Access { id: i, kind: id });
                }
            }
        }
        Some(flow)
    }

    fn may_write(&self, i: u32) -> bool {
        match self.insts[i as usize].op {
            Op::Call(f, _) => super::effect(&self.funcs[f as usize]) == Effect::Writes,
            _ => false,
        }
    }

    fn used(&self) -> Vec<bool> {
        let mut used = vec![false; self.insts.len()];
        let mut mark = |v: V| {
            if let V::Inst(i) = v {
                used[i as usize] = true;
            }
        };
        for b in &self.blocks {
            for &i in b.phis.iter().chain(&b.body) {
                for_each_operand(&self.insts[i as usize].op, &mut mark);
            }
            if let Some(Term::CondBr(c, ..)) = b.term {
                mark(c);
            }
        }
        used
    }

    fn loop_depths(&self) -> Vec<u32> {
        let (rpo, preds, idom) = self.analyze();
        let over = |a: usize, mut b: usize| loop {
            if a == b {
                return true;
            }
            if b == 0 || idom[b] == usize::MAX {
                return false;
            }
            b = idom[b];
        };
        let mut depth = vec![0; self.blocks.len()];
        for &head in &rpo {
            let mut on = vec![false; self.blocks.len()];
            let mut work: Vec<usize> = preds[head].iter().copied().filter(|&p| over(head, p)).collect();
            if work.is_empty() {
                continue;
            }
            on[head] = true;
            while let Some(b) = work.pop() {
                if !std::mem::replace(&mut on[b], true) {
                    work.extend(&preds[b]);
                }
            }
            (0..on.len()).filter(|&b| on[b]).for_each(|b| depth[b] += 1);
        }
        depth
    }
}

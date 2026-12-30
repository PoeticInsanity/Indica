// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeSet, HashMap, HashSet};

use super::super::{Module, Op, Rmw, Term, Ty, V, code, for_each_operand, successors};
use super::waves::{NOWHERE, after, again, enter};
use super::{End, Event, R, Run, Stop, Trace, Val, atomic, fault, first_difference, int_bits, mask, mix, sext};

#[cfg(test)]
mod first_lane_tests;

const STEPS: u64 = 3_000_000;
const FURTHER: u64 = STEPS + STEPS / 8;
const GROUP_SPACE: u32 = 3;
const UNSET: u64 = 0x5EED_CE11;
const PLACE: u64 = 0x6709_0009;
const ORDER: u64 = 0x0DE2_0F1A;
const WAY: u64 = 0x3A17_0D05;
const GROUPS: u64 = 64;
const QUAD: u32 = 4;
const WIDTHS: [u32; 3] = [32, 16, 8];

const VIEWS: i64 = 2 | 4;
const WRITTEN: i64 = 0x1000;
const UMIN: i64 = 40;
const TEXTURE_LOAD: i64 = 66;
const TEXTURE_STORE: i64 = 67;
const BUFFER_LOAD: i64 = 68;
const BUFFER_STORE: i64 = 69;
const RAW_LOAD: i64 = 139;
const RAW_STORE: i64 = 140;
const IS_FIRST: i64 = 110;
const LANE: i64 = 111;
const ANY: i64 = 113;
const ALL: i64 = 114;
const ALL_EQUAL: i64 = 115;
const ACTIVE_OP: i64 = 119;
const ACTIVE_BIT: i64 = 120;
const PREFIX_OP: i64 = 121;
const QUAD_OP: i64 = 123;
const COUNT_BITS: i64 = 135;
const PREFIX_BITS: i64 = 136;
const ANNOTATE: i64 = 216;
const IS_HELPER: i64 = 221;
const MEETS_THE_QUAD: [i64; 10] = [60, 61, 64, 81, 83, 84, 85, 86, 222, 255];
const PIXEL: u64 = 0x91E1_0D0E;
const HELPER: u64 = 0x4E1B_E201;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seats {
    InOrder,
    Quads,
    Threads,
    Pixels,
}

#[derive(Clone, Copy, Debug)]
struct Group {
    threads: [u32; 3],
    lanes: u32,
    last_first: bool,
    seats: Seats,
}

#[derive(Clone, Debug)]
pub(in crate::emit) struct Played {
    pub threads: Vec<Trace>,
    pub shared: BTreeSet<(u32, u64)>,
    pub waits: u32,
    pub early: bool,
    pub seen: Vec<bool>,
    pub crossed: bool,
    pub tied: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::emit) struct Compared {
    pub differs: Option<(u64, String)>,
    pub waits: [u64; 2],
    pub cut: u32,
    pub stopped: Option<String>,
    pub by_order: u32,
    pub shared: usize,
    pub runs: u32,
    pub seen: usize,
    pub ways: u32,
    pub astray: u32,
    pub early: u32,
    pub tied: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Touch {
    #[default]
    Nobody,
    One(u32),
    Several,
}

impl Touch {
    fn another(self, thread: u32) -> bool {
        match self {
            Touch::Nobody => false,
            Touch::One(t) => t != thread,
            Touch::Several => true,
        }
    }

    fn and(self, thread: u32) -> Touch {
        if self.another(thread) { Touch::Several } else { Touch::One(thread) }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Cell {
    value: u64,
    phase: u32,
    read: Touch,
    wrote: Touch,
    changed: Touch,
    by: Option<Rmw>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Texel {
    value: u64,
    read: Touch,
    wrote: Touch,
}

#[derive(Default)]
struct Memory {
    cells: HashMap<(u32, u64), Cell>,
    shared: BTreeSet<(u32, u64)>,
    seen: Vec<bool>,
    texels: HashMap<(u64, [u64; 3]), Texel>,
    crossed: bool,
    tied: bool,
    unset: u64,
    phase: u32,
    steps: u64,
    most: u64,
}

impl Memory {
    fn cell(&mut self, at: (u32, u64)) -> &mut Cell {
        let (phase, unset) = (self.phase, self.unset);
        let cell = self.cells.entry(at).or_insert(Cell { value: unset, phase, ..Cell::default() });
        if cell.phase != phase {
            *cell = Cell { value: cell.value, phase, ..Cell::default() };
        }
        cell
    }

    fn reach(&mut self, at: (u64, [u64; 3]), thread: u32, written: Option<u64>) {
        let texel = self.texels.entry(at).or_default();
        match written {
            Some(value) => {
                self.crossed |= texel.read.another(thread);
                self.tied |= texel.wrote.another(thread) && texel.value != value;
                (texel.value, texel.wrote) = (value, texel.wrote.and(thread));
            }
            None => {
                self.crossed |= texel.wrote.another(thread);
                texel.read = texel.read.and(thread);
            }
        }
    }

    fn note(&mut self, at: (u32, u64), clash: bool) {
        if clash {
            self.shared.insert(at);
        }
    }

    fn read(&mut self, at: (u32, u64), thread: u32) -> u64 {
        let cell = self.cell(at);
        let clash = cell.wrote.another(thread) || cell.changed.another(thread);
        cell.read = cell.read.and(thread);
        let value = cell.value;
        self.note(at, clash);
        value
    }

    fn write(&mut self, at: (u32, u64), thread: u32, value: u64) {
        let cell = self.cell(at);
        let clash = cell.read.another(thread)
            || cell.changed.another(thread)
            || cell.wrote.another(thread) && cell.value != value;
        cell.wrote = cell.wrote.and(thread);
        cell.value = value;
        self.note(at, clash);
    }

    fn change(&mut self, at: (u32, u64), thread: u32, by: Option<Rmw>, to: impl FnOnce(u64) -> Option<u64>) -> u64 {
        let cell = self.cell(at);
        let clash = cell.read.another(thread)
            || cell.wrote.another(thread)
            || cell.changed.another(thread) && (by.is_none() || cell.by != by);
        cell.changed = cell.changed.and(thread);
        cell.by = by;
        let old = cell.value;
        if let Some(new) = to(old) {
            cell.value = new;
        }
        self.note(at, clash);
        old
    }
}

struct Map {
    waits: Vec<u32>,
    decides: Vec<bool>,
    settled: Vec<bool>,
}

#[derive(Clone, Copy)]
struct Drawn<'a> {
    seed: u64,
    map: &'a Map,
}

impl Map {
    fn of(m: &Module) -> Map {
        let after = after(m);
        let waits: Vec<u32> = m.blocks.iter().map(|b| b.body.iter().filter(|&&i| meets(m, i).is_some()).count() as u32).collect();
        let decides = (0..m.blocks.len())
            .map(|b| {
                let mut seen = vec![false; m.blocks.len()];
                let mut work = successors(m.blocks[b].term).to_vec();
                while let Some(x) = work.pop() {
                    if x == after[b] || std::mem::replace(&mut seen[x], true) {
                        continue;
                    }
                    if waits[x] != 0 {
                        return true;
                    }
                    work.extend(successors(m.blocks[x].term).iter().copied());
                }
                false
            })
            .collect();
        let settled = m
            .blocks
            .iter()
            .map(|b| match b.term {
                Some(Term::CondBr(c, ..)) => by_place(m, c),
                _ => true,
            })
            .collect();
        Map { waits, decides, settled }
    }
}

fn by_place(m: &Module, c: V) -> bool {
    let (mut seen, mut work) = (HashSet::new(), vec![c]);
    while let Some(v) = work.pop() {
        let V::Inst(i) = v else { continue };
        if !seen.insert(i) {
            continue;
        }
        match (m.op_code(i), &m.insts[i as usize].op) {
            (Some(LANE | code::LANE_COUNT | code::THREAD_ID | code::GROUP_ID | code::THREAD_IN_GROUP | code::FLAT_THREAD), _) => {}
            (Some(code::READ_LANE_FIRST), op) => for_each_operand(op, |v| work.push(v)),
            (Some(_), _) | (None, Op::Call(..) | Op::Load(_) | Op::CmpXchg(..)) => return false,
            (None, Op::AtomicRmw(..)) => {}
            (None, op) => for_each_operand(op, |v| work.push(v)),
        }
    }
    true
}

struct Frame {
    block: usize,
    at: usize,
    until: usize,
    lanes: u64,
}

struct Wave<'a, 'm> {
    m: &'m Module,
    lanes: Vec<Run<'m>>,
    threads: Vec<u32>,
    from: Vec<usize>,
    stack: Vec<Frame>,
    alive: u64,
    after: &'a [usize],
    group: Group,
    number: [u32; 3],
    drawn: Option<Drawn<'a>>,
    clock: u32,
    passes: HashMap<usize, u32>,
}

fn active(lanes: u64) -> impl Iterator<Item = usize> {
    (0..64).filter(move |l| lanes >> l & 1 != 0)
}

fn order_of(all: u32, seed: u64, mixed: bool) -> Vec<u32> {
    let mut order: Vec<u32> = (0..all).collect();
    if mixed {
        for k in (1..order.len()).rev() {
            order.swap(k, (mix(seed ^ ORDER ^ k as u64) % (k as u64 + 1)) as usize);
        }
    }
    order
}

pub(in crate::emit) fn size(m: &Module) -> Option<([u32; 3], Option<u32>)> {
    super::group(m).map(|threads| (threads, super::wave(m)))
}

fn meets(m: &Module, i: u32) -> Option<i64> {
    if m.op_code(i) != Some(code::BARRIER) {
        return None;
    }
    let mode = m.op_args(i).get(1).and_then(|&v| m.int_value(v)).unwrap_or(1);
    (mode & 1 != 0).then_some(mode)
}

fn play(m: &Module, seed: u64, group: Group, drawn: Option<Drawn<'_>>, most: u64) -> Played {
    let after = after(m);
    let model = Run::new(m, seed);
    let count: u32 = group.threads.iter().product();
    let number = [0, 1, 2].map(|axis| (mix(seed ^ PLACE ^ axis) % GROUPS) as u32);
    let mut memory =
        Memory { unset: mix(seed ^ UNSET) & mask(32), seen: vec![false; m.blocks.len()], most, ..Memory::default() };
    let seats = order_of(count, seed, group.seats == Seats::Threads);
    let mut waves: Vec<Wave> = (0..count)
        .step_by(group.lanes as usize)
        .map(|first| {
            let n = group.lanes.min(count - first);
            let quads = order_of(n / QUAD, seed ^ u64::from(first), group.seats == Seats::Quads);
            let seat = |l: u32| quads.get((l / QUAD) as usize).map_or(first + l, |q| first + QUAD * q + l % QUAD);
            let thread = |l: u32| seats[seat(l) as usize];
            Wave {
                m,
                lanes: (0..n).map(|_| again(&model)).collect(),
                threads: (0..n).map(thread).collect(),
                from: vec![NOWHERE; n as usize],
                stack: vec![Frame { block: 0, at: 0, until: NOWHERE, lanes: u64::MAX }],
                alive: mask(n),
                after: &after,
                group,
                number,
                drawn,
                clock: 0,
                passes: HashMap::new(),
            }
        })
        .collect();
    let mut order: Vec<usize> = (0..waves.len()).collect();
    if group.last_first {
        order.reverse();
    }
    let (mut waits, mut early) = (0, false);
    let end = 'group: loop {
        let mut standing = 0;
        for &w in &order {
            match waves[w].go(&mut memory) {
                Ok(stands) => standing += usize::from(stands),
                Err(Stop::Running) => break 'group End::Running,
                Err(Stop::Fault(why)) => break 'group End::Fault(why),
            }
        }
        if standing == 0 {
            break End::Ret;
        }
        early |= standing < waves.len();
        waits += 1;
        memory.phase += 1;
    };
    let mut runs: Vec<(u32, Run)> = waves.into_iter().flat_map(|w| w.threads.into_iter().zip(w.lanes)).collect();
    runs.sort_unstable_by_key(|x| x.0);
    let threads = runs.into_iter().map(|(_, run)| Trace { events: run.events, end: end.clone() }).collect();
    let Memory { shared, seen, crossed, tied, .. } = memory;
    Played { threads, shared, waits, early, seen, crossed, tied }
}

fn helps(seed: u64, lane: usize) -> bool {
    mix(seed ^ HELPER ^ lane as u64).is_multiple_of(5)
}

pub(in crate::emit) fn quad(m: &Module, seed: u64) -> Vec<(bool, Trace)> {
    let group = Group { threads: [QUAD, 1, 1], lanes: QUAD, last_first: false, seats: Seats::Pixels };
    let pixels = play(m, seed, group, None, STEPS).threads;
    pixels.into_iter().enumerate().map(|(lane, run)| (helps(seed, lane), run)).collect()
}

fn parted(a: &Played, b: &Played) -> Option<String> {
    if let Some((_, cell)) = b.shared.difference(&a.shared).next() {
        return Some(format!("two threads reach word {cell} of the group with no wait between them"));
    }
    if b.early && !a.early {
        return Some("a wave ends before another one's wait".into());
    }
    apart(a, b)
}

fn apart(a: &Played, b: &Played) -> Option<String> {
    a.threads
        .iter()
        .zip(&b.threads)
        .enumerate()
        .find_map(|(t, (x, y))| first_difference(x, y).map(|first| format!("thread {t}: {first}")))
}

pub(in crate::emit) fn widths(fixed: &Module, free: &Module, seeds: u32) -> Option<Compared> {
    let (threads, Some(wave)) = size(fixed)? else { return None };
    Some(widths_as(fixed, free, [threads, size(free)?.0], wave, seeds))
}

pub(in crate::emit) fn widths_as(fixed: &Module, free: &Module, of: [[u32; 3]; 2], wave: u32, seeds: u32) -> Compared {
    let mut out = Compared::default();
    let mut seen = vec![false; free.blocks.len()];
    for seed in 0..u64::from(seeds) {
        let whole = play(fixed, seed, Group { threads: of[0], lanes: wave, last_first: false, seats: Seats::InOrder }, None, STEPS);
        for (lanes, last_first) in WIDTHS.into_iter().flat_map(|w| [(w, false), (w, true)]) {
            let narrow = play(free, seed, Group { threads: of[1], lanes, last_first, seats: Seats::Threads }, None, FURTHER);
            let ends = [&whole, &narrow].map(|p| p.threads.first().map(|t| t.end.clone()));
            narrow.seen.iter().zip(&mut seen).for_each(|(x, s)| *s |= x);
            out.runs += 1;
            out.cut += u32::from(ends.contains(&Some(End::Running)));
            for end in ends {
                if let Some(End::Fault(why)) = end {
                    out.stopped.get_or_insert(why);
                }
            }
            out.tied += u32::from(narrow.tied);
            let crossed = narrow.crossed.then(|| "a thread reads the place of a view another one writes".into());
            if let Some(first) = crossed.or_else(|| apart(&whole, &narrow)) {
                let turned = if last_first { ", last wave first" } else { "" };
                out.differs = Some((seed, format!("waves of {lanes}{turned}: {first}")));
                return out;
            }
        }
    }
    out.seen = seen.iter().filter(|x| **x).count();
    out
}

pub(in crate::emit) fn compared(a: &Module, b: &Module, seeds: u32, ways: u32) -> Option<Compared> {
    let (threads, wave) = size(a)?;
    Some(compared_as(a, b, threads, wave, seeds, ways))
}

pub(in crate::emit) fn compared_as(
    a: &Module,
    b: &Module,
    threads: [u32; 3],
    wave: Option<u32>,
    seeds: u32,
    ways: u32,
) -> Compared {
    let map = Map::of(a);
    let ways = if a.blocks.len() == b.blocks.len() { ways } else { 0 };
    let end = |p: &Played| p.threads.first().map(|t| t.end.clone());
    let count: u32 = threads.iter().product();
    let mut out = Compared::default();
    let mut seen = vec![false; b.blocks.len()];
    let mut usual = BTreeSet::new();
    let widths: Vec<u32> = wave.map_or_else(|| WIDTHS.to_vec(), |w| vec![w]);
    for seed in 0..u64::from(seeds) {
        let seats = if seed & 1 != 0 { Seats::Quads } else { Seats::InOrder };
        for &lanes in widths.iter().filter(|&&w| w <= 64 && count > w) {
            let mut before: Option<Played> = None;
            for last_first in [false, true] {
                let group = Group { threads, lanes, last_first, seats };
                let (x, y) = (play(a, seed, group, None, FURTHER), play(b, seed, group, None, STEPS));
                out.runs += 1;
                out.waits[0] += u64::from(x.waits);
                out.waits[1] += u64::from(y.waits);
                out.shared = out.shared.max(x.shared.len());
                y.seen.iter().zip(&mut seen).for_each(|(x, s)| *s |= x);
                let ends = [end(&x), end(&y)];
                out.early += u32::from(x.early);
                if ends.contains(&Some(End::Running)) {
                    out.cut += 1;
                }
                if let Some(End::Fault(why)) = &ends[0] {
                    out.stopped.get_or_insert_with(|| why.clone());
                }
                if let Some(first) = parted(&x, &y) {
                    let turned = if last_first { ", last wave first" } else { "" };
                    out.differs = Some((seed, format!("waves of {lanes}{turned}: {first}")));
                    return out;
                }
                if let Some(p) = &before
                    && x.threads.iter().zip(&p.threads).any(|(x, p)| first_difference(p, x).is_some())
                {
                    out.by_order += 1;
                }
                usual.extend(x.shared.iter().copied());
                before = Some(x);
            }
            for way in 0..ways {
                let drawn = Some(Drawn { seed: mix(seed ^ WAY ^ u64::from(way)), map: &map });
                let group = Group { threads, lanes, last_first: way & 1 != 0, seats };
                let x = play(a, seed, group, drawn, FURTHER);
                if matches!(end(&x), Some(End::Fault(_))) || !x.shared.is_subset(&usual) {
                    out.astray += 1;
                    continue;
                }
                let y = play(b, seed, group, drawn, STEPS);
                out.ways += 1;
                out.cut += u32::from(end(&x) == Some(End::Running) || end(&y) == Some(End::Running));
                y.seen.iter().zip(&mut seen).for_each(|(x, s)| *s |= x);
                if let Some(first) = parted(&x, &y) {
                    out.differs = Some((seed, format!("waves of {lanes}, drawn way {way}: {first}")));
                    return out;
                }
            }
        }
    }
    out.seen = seen.iter().filter(|x| **x).count();
    out
}

impl Wave<'_, '_> {
    fn go(&mut self, memory: &mut Memory) -> R<bool> {
        let m = self.m;
        while let Some(&Frame { block: b, at, until, lanes }) = self.stack.last() {
            let lanes = lanes & self.alive;
            if lanes == 0 || at == 0 && b == until {
                self.stack.pop();
                continue;
            }
            if at == 0 {
                memory.seen[b] = true;
                enter(m, &mut self.lanes, &self.from, b, lanes)?;
            }
            for (k, &i) in m.blocks[b].body.iter().enumerate().skip(at) {
                match meets(m, i) {
                    Some(mode) => {
                        if lanes != self.alive {
                            return fault(format!("a wait of the group in block {b} that part of a wave meets"));
                        }
                        self.order_views(mode, lanes)?;
                        self.stack.last_mut().into_iter().for_each(|top| top.at = k + 1);
                        return Ok(true);
                    }
                    None => self.one(i, lanes, memory)?,
                }
            }
            active(lanes).for_each(|l| self.from[l] = b);
            self.pass(b);
            let next = match m.blocks[b].term {
                Some(Term::Ret) => {
                    self.alive &= !lanes;
                    self.stack.pop();
                    continue;
                }
                Some(Term::Br(t)) => t,
                Some(Term::CondBr(c, t, f)) => {
                    let mut taken = 0u64;
                    for l in active(lanes) {
                        taken |= (self.lanes[l].scalar(c)? & 1) << l;
                    }
                    if self.turns(b) {
                        taken = lanes & !taken;
                    }
                    let other = lanes & !taken;
                    if other != 0 && taken != 0 {
                        self.part(b, [(f, other), (t, taken)], until);
                        continue;
                    }
                    if other == 0 { t } else { f }
                }
                None => return fault(format!("block {b} has no end")),
            };
            self.stack.last_mut().into_iter().for_each(|top| (top.block, top.at) = (next, 0));
        }
        if self.alive == 0 { Ok(false) } else { fault("a lane that never ends") }
    }

    fn part(&mut self, b: usize, ways: [(usize, u64); 2], until: usize) {
        let join = self.after[b];
        if join == NOWHERE {
            self.stack.pop();
        } else if let Some(top) = self.stack.last_mut() {
            (top.block, top.at) = (join, 0);
        }
        let until = if join == NOWHERE { until } else { join };
        self.stack.extend(ways.map(|(block, lanes)| Frame { block, at: 0, until, lanes }));
    }

    fn pass(&mut self, b: usize) {
        if let Some(drawn) = self.drawn
            && drawn.map.waits[b] != 0
        {
            self.clock += drawn.map.waits[b];
            self.passes.clear();
        }
    }

    fn turns(&mut self, b: usize) -> bool {
        let Some(drawn) = self.drawn else { return false };
        if drawn.map.settled[b] {
            return false;
        }
        let pass = self.passes.entry(b).or_insert(0);
        if !drawn.map.decides[b] {
            *pass += 1;
        }
        mix(mix(drawn.seed ^ mix((b as u64) << 32 | u64::from(self.clock))) ^ u64::from(*pass)) & 1 != 0
    }

    fn order_views(&mut self, mode: i64, lanes: u64) -> R<()> {
        if mode & VIEWS == 0 {
            return Ok(());
        }
        active(lanes).try_for_each(|l| {
            self.lanes[l].push(Event::Call { name: "views in order".into(), args: vec![Val::S((mode & VIEWS) as u64)] })
        })
    }

    fn one(&mut self, i: u32, lanes: u64, memory: &mut Memory) -> R<()> {
        let m = self.m;
        memory.steps += u64::from(lanes.count_ones());
        if memory.steps > memory.most {
            return Err(Stop::Running);
        }
        if let Some(c) = m.op_code(i)
            && self.answer(i, c, lanes, memory.unset)?
        {
            return Ok(());
        }
        let of_group = match m.insts[i as usize].op {
            Op::Load(p) | Op::Store(p, _) | Op::AtomicRmw(_, p, _) | Op::CmpXchg(p, ..) => m.space_of(p) == Some(GROUP_SPACE),
            _ => false,
        };
        for l in active(lanes) {
            let thread = self.threads[l];
            if let Some((at, written)) = texel(&self.lanes[l], i)? {
                memory.reach(at, thread, written);
            }
            let run = &mut self.lanes[l];
            let made = if of_group { shared(run, i, thread, memory)? } else { run.exec(i)? };
            if let Some(x) = made {
                run.vals[i as usize] = Some(x);
            }
        }
        Ok(())
    }

    fn place(&self, c: i64, axis: i64, l: usize) -> u64 {
        let [x, y, _] = self.group.threads;
        let thread = self.threads[l];
        let (k, inside) = match axis {
            0 => (0, thread % x),
            1 => (1, thread / x % y),
            _ => (2, thread / x / y),
        };
        u64::from(match c {
            code::THREAD_ID => self.number[k] * self.group.threads[k] + inside,
            code::GROUP_ID => self.number[k],
            code::THREAD_IN_GROUP => inside,
            _ => thread,
        })
    }

    fn pixel(&mut self, i: u32, c: i64, lanes: u64) -> R<bool> {
        let (m, seed) = (self.m, self.lanes[0].seed);
        let (args, ty) = (m.op_args(i), m.insts[i as usize].ty);
        let asked = |l: usize| args.iter().try_fold(0, |h, &v| self.lanes[l].get(v).map(|x| told(h, &x)));
        let here = |k: usize| if lanes >> k & 1 != 0 { asked(k) } else { Ok(UNSET) };
        let made = active(lanes).map(|l| -> R<(usize, Val)> {
            let around = match c {
                IS_HELPER => return Ok((l, Val::S(helps(seed, l).into()))),
                code::LOAD_INPUT if seed & 2 != 0 => l as u64,
                code::LOAD_INPUT => 0,
                _ => (0..QUAD as usize).try_fold(0, |h, k| here(k).map(|x| mix(h ^ x)))?,
            };
            Ok((l, self.lanes[l].input(mix(seed ^ PIXEL ^ asked(l)? ^ mix(around)), ty)))
        });
        for (l, x) in made.collect::<R<Vec<_>>>()? {
            self.lanes[l].vals[i as usize] = Some(x);
        }
        Ok(true)
    }

    fn is_heard(&self, l: usize) -> bool {
        self.group.seats != Seats::Pixels || !helps(self.lanes[0].seed, l)
    }

    fn answer(&mut self, i: u32, c: i64, lanes: u64, unset: u64) -> R<bool> {
        if self.group.seats == Seats::Pixels && (matches!(c, IS_HELPER | code::LOAD_INPUT) || MEETS_THE_QUAD.contains(&c)) {
            return self.pixel(i, c, lanes);
        }
        let m = self.m;
        let args = m.op_args(i);
        let ty = m.insts[i as usize].ty;
        let on: Vec<usize> = active(lanes).collect();
        let heard: Vec<usize> = on.iter().copied().filter(|&l| self.is_heard(l)).collect();
        if heard.is_empty() && matches!(c, code::READ_LANE_FIRST | ACTIVE_OP | ACTIVE_BIT) {
            on.iter().for_each(|&l| self.lanes[l].vals[i as usize] = Some(Val::S(unset)));
            return Ok(true);
        }
        let number = |k: usize| args.get(k).and_then(|&v| m.int_value(v)).unwrap_or(0);
        let bits = |k: usize| on.iter().map(|&l| self.lanes[l].scalar(args[k])).collect::<R<Vec<u64>>>();
        let said = || heard.iter().map(|&l| self.lanes[l].scalar(args[1])).collect::<R<Vec<u64>>>();
        let same = |x: u64| vec![Val::S(x); on.len()];
        let of = |from: usize| match lanes.checked_shr(from as u32).unwrap_or(0) & 1 {
            0 => Ok(Val::S(unset)),
            _ => self.lanes[from].get(args[1]),
        };
        let made: Vec<Val> = match c {
            code::BARRIER => {
                self.order_views(number(1), lanes)?;
                return Ok(true);
            }
            code::THREAD_ID | code::GROUP_ID | code::THREAD_IN_GROUP | code::FLAT_THREAD => {
                on.iter().map(|&l| Val::S(self.place(c, number(1), l))).collect()
            }
            IS_FIRST => on.iter().map(|l| Val::S(u64::from(heard.first() == Some(l)))).collect(),
            LANE => on.iter().map(|&l| Val::S(l as u64)).collect(),
            code::LANE_COUNT => same(self.group.lanes.into()),
            ANY => same(said()?.iter().any(|x| x & 1 != 0).into()),
            ALL => same(said()?.iter().all(|x| x & 1 != 0).into()),
            ALL_EQUAL => {
                let x = said()?;
                same(x.iter().all(|y| *y == x[0]).into())
            }
            code::BALLOT => {
                let mut words = [0u64; 4];
                heard.iter().zip(said()?).for_each(|(&l, x)| words[l / 32] |= (x & 1) << (l % 32));
                vec![Val::A(words.map(Val::S).to_vec()); on.len()]
            }
            code::READ_LANE_AT => bits(2)?.into_iter().map(|from| of(from as usize)).collect::<R<_>>()?,
            code::READ_LANE_FIRST => vec![self.lanes[heard[0]].get(args[1])?; on.len()],
            code::READ_QUAD_AT => {
                let at = bits(2)?;
                on.iter().zip(at).map(|(&l, k)| of(l & !3 | (k & 3) as usize)).collect::<R<_>>()?
            }
            QUAD_OP => {
                let across = [1, 2, 3][number(2).clamp(0, 2) as usize];
                on.iter().map(|&l| of(l ^ across)).collect::<R<_>>()?
            }
            ACTIVE_OP | ACTIVE_BIT => same(self.reduced(c, ty, number(2), number(3) != 0, &said()?)),
            PREFIX_OP => {
                let x = bits(1)?;
                (0..x.len()).map(|k| Val::S(self.reduced(ACTIVE_OP, ty, number(2), number(3) != 0, &x[..k]))).collect()
            }
            COUNT_BITS => same(said()?.iter().filter(|x| *x & 1 != 0).count() as u64),
            PREFIX_BITS => {
                let x = bits(1)?;
                (0..x.len()).map(|k| Val::S(x[..k].iter().filter(|x| *x & 1 != 0).count() as u64)).collect()
            }
            _ => return Ok(false),
        };
        for (&l, x) in on.iter().zip(made) {
            self.lanes[l].vals[i as usize] = Some(x);
        }
        Ok(true)
    }

    fn reduced(&self, c: i64, ty: Ty, op: i64, unsigned: bool, xs: &[u64]) -> u64 {
        let run = &self.lanes[0];
        let of = |start: u64, f: fn(u64, u64) -> u64| xs.iter().fold(start, |a, &x| f(a, x));
        match (int_bits(self.m, ty), c, op) {
            (Some(b), ACTIVE_BIT, 0) => of(mask(b), |a, x| a & x),
            (_, ACTIVE_BIT, 1) => of(0, |a, x| a | x),
            (_, ACTIVE_BIT, _) => of(0, |a, x| a ^ x),
            (Some(b), _, 0) => of(0, u64::wrapping_add) & mask(b),
            (Some(b), _, 1) => of(1, u64::wrapping_mul) & mask(b),
            (Some(b), _, _) => {
                let key = |x: &u64| if unsigned { i128::from(*x) } else { i128::from(sext(b, *x)) };
                let best = if op == 2 { xs.iter().min_by_key(|x| key(x)) } else { xs.iter().max_by_key(|x| key(x)) };
                best.copied().unwrap_or(0)
            }
            (None, _, _) => {
                let all = xs.iter().map(|&x| run.f32_in(x));
                run.f32_out(match op {
                    0 => all.sum(),
                    1 => all.product(),
                    2 => all.fold(f32::INFINITY, f32::min),
                    _ => all.fold(f32::NEG_INFINITY, f32::max),
                })
            }
        }
    }
}

type Reached = ((u64, [u64; 3]), Option<u64>);

fn texel(run: &Run<'_>, i: u32) -> R<Option<Reached>> {
    let m = run.m;
    let (at, values) = match m.op_code(i) {
        Some(TEXTURE_LOAD) => (3..6, None),
        Some(TEXTURE_STORE) => (2..5, Some(5)),
        Some(BUFFER_LOAD | RAW_LOAD) => (2..4, None),
        Some(BUFFER_STORE | RAW_STORE) => (2..4, Some(4)),
        _ => return Ok(None),
    };
    let args = m.op_args(i);
    let Some(at) = args.get(at) else { return Ok(None) };
    if m.view_kind(args[1]).is_some_and(|(kind, _)| kind & WRITTEN == 0) {
        return Ok(None);
    }
    let view = match args[1] {
        V::Inst(v) if m.op_code(v) == Some(ANNOTATE) => m.op_args(v)[1],
        view => view,
    };
    let mut place = [0; 3];
    for (x, &v) in place.iter_mut().zip(at) {
        *x = run.scalar(v)?;
    }
    let all = |vs: &[V]| vs.iter().try_fold(0, |h, &v| run.get(v).map(|x| told(h, &x)));
    let written = values.map(|from| all(&args[from..])).transpose()?;
    Ok(Some(((all(&[listed(m, view)])?, place), written)))
}

fn listed(m: &Module, view: V) -> V {
    let first = |v: V, code: i64| match v {
        V::Inst(i) if m.op_code(i) == Some(code) => Some(m.op_args(i)[1]),
        _ => None,
    };
    match first(view, code::HANDLE_FROM_HEAP) {
        Some(slot) => first(slot, UMIN).unwrap_or(slot),
        None => view,
    }
}

fn told(h: u64, x: &Val) -> u64 {
    match x {
        Val::S(x) => mix(h ^ mix(*x)),
        Val::A(xs) => xs.iter().fold(h, told),
    }
}

fn shared(run: &Run<'_>, i: u32, thread: u32, memory: &mut Memory) -> R<Option<Val>> {
    let m = run.m;
    let inst = &m.insts[i as usize];
    let size = |v: V| int_bits(m, m.type_of(v)).unwrap_or(32);
    let place = |p: V| run.at(run.scalar(p)?);
    Ok(match inst.op {
        Op::Load(p) => Some(Val::S(memory.read(place(p)?, thread) & mask(int_bits(m, inst.ty).unwrap_or(32)))),
        Op::Store(p, v) => {
            memory.write(place(p)?, thread, run.scalar(v)?);
            None
        }
        Op::AtomicRmw(op, p, v) => {
            let (bits, x) = (size(v), run.scalar(v)?);
            let by = (op != Rmw::Xchg).then_some(op);
            let old = memory.change(place(p)?, thread, by, |old| Some(atomic(op, bits, old & mask(bits), x)));
            Some(Val::S(old & mask(bits)))
        }
        Op::CmpXchg(p, c, n) => {
            let (bits, c, n) = (size(n), run.scalar(c)?, run.scalar(n)?);
            let met = |old: u64| old & mask(bits) == c & mask(bits);
            let old = memory.change(place(p)?, thread, None, |old| met(old).then_some(n));
            Some(Val::A(vec![Val::S(old & mask(bits)), Val::S(met(old).into())]))
        }
        _ => return fault(format!("%{i} reaches no memory of the group")),
    })
}

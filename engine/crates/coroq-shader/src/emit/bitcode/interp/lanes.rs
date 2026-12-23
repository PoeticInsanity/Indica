// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};

use super::super::emulated::code;
use super::super::mesh_fold::ASKED;
use super::super::{Module, Op, Term, successors};
use super::{OutputCell, R, Run, Stop, Val, fault};

const STEPS: u64 = 60_000;
const RAW_LOAD: i64 = 139;
const RAW_STORE: i64 = 140;
const NOWHERE: usize = usize::MAX;

#[derive(Debug, Clone, Copy)]
pub(in crate::emit) struct Group {
    pub threads: u32,
    pub lanes: u32,
    pub number: u32,
    pub loose: Option<usize>,
    pub served: Option<[u32; 4]>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::emit) struct Outputs {
    pub counts: Option<[u64; 2]>,
    pub cells: BTreeMap<OutputCell, u64>,
    pub triangles: BTreeMap<u64, [u64; 3]>,
    pub stored: BTreeMap<u64, u32>,
    pub asked: BTreeMap<u64, u64>,
    pub waves: u32,
    pub steps: u64,
    pub issued: u64,
    pub reads: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::emit) enum Stopped {
    Running,
    Fault(String),
}

struct Frame {
    block: usize,
    until: usize,
    lanes: u64,
}

struct Wave<'a, 'm> {
    m: &'m Module,
    lanes: Vec<Run<'m>>,
    from: Vec<usize>,
    counted: u64,
    after: &'a [usize],
    first: u32,
    group: Group,
    out: &'a mut Outputs,
}

pub(in crate::emit) fn run(m: &Module, seed: u64, group: Group) -> Result<Outputs, Stopped> {
    let mut out = Outputs::default();
    let after = after(m);
    let model = Run::new(m, seed);
    for first in (0..group.threads).step_by(group.lanes as usize) {
        let lanes = group.lanes.min(group.threads - first);
        out.waves += 1;
        let mut wave = Wave {
            m,
            lanes: (0..lanes).map(|_| again(&model)).collect(),
            from: vec![NOWHERE; lanes as usize],
            counted: 0,
            after: &after,
            first,
            group,
            out: &mut out,
        };
        match wave.go() {
            Ok(()) => {}
            Err(Stop::Running) => return Err(Stopped::Running),
            Err(Stop::Fault(why)) => return Err(Stopped::Fault(why)),
        }
    }
    Ok(out)
}

fn again<'m>(r: &Run<'m>) -> Run<'m> {
    Run {
        m: r.m,
        seed: r.seed,
        ftz: r.ftz,
        group: r.group,
        wave: r.wave,
        live: r.live.clone(),
        consts: r.consts.clone(),
        vals: r.vals.clone(),
        inits: r.inits.clone(),
        names: r.names.clone(),
        places: r.places.clone(),
        cells: HashMap::new(),
        events: Vec::new(),
        steps: 0,
        outputs: None,
    }
}

fn after(m: &Module) -> Vec<usize> {
    let (order, _, _) = m.analyze();
    let n = m.blocks.len();
    let words = (n + 1).div_ceil(64);
    let has = |set: &[u64], b: usize| set[b / 64] >> (b % 64) & 1 != 0;
    let mut sets = vec![vec![u64::MAX; words]; n];
    let mut changed = true;
    while changed {
        changed = false;
        for &b in order.iter().rev() {
            let next = successors(m.blocks[b].term);
            let mut set = if next.is_empty() { vec![0; words] } else { vec![u64::MAX; words] };
            for &s in next.iter() {
                set.iter_mut().zip(&sets[s]).for_each(|(a, b)| *a &= b);
            }
            set[b / 64] |= 1 << (b % 64);
            if set != sets[b] {
                sets[b] = set;
                changed = true;
            }
        }
    }
    let size = |b: usize| order.iter().filter(|&&p| has(&sets[b], p)).count();
    let sizes: HashMap<usize, usize> = order.iter().map(|&b| (b, size(b))).collect();
    (0..n)
        .map(|b| {
            order
                .iter()
                .copied()
                .filter(|&p| p != b && sizes.contains_key(&b) && has(&sets[b], p))
                .max_by_key(|p| sizes[p])
                .unwrap_or(NOWHERE)
        })
        .collect()
}

impl Wave<'_, '_> {
    fn go(&mut self) -> R<()> {
        let mut alive = if self.lanes.len() == 64 { u64::MAX } else { (1u64 << self.lanes.len()) - 1 };
        let mut stack = vec![Frame { block: 0, until: NOWHERE, lanes: alive }];
        while let Some(top) = stack.last_mut() {
            let (b, lanes) = (top.block, top.lanes & alive);
            if lanes == 0 || b == top.until {
                stack.pop();
                continue;
            }
            self.enter(b, lanes)?;
            for &i in &self.m.blocks[b].body {
                self.one(i, lanes)?;
            }
            for l in (0..64).filter(|l| lanes >> l & 1 != 0) {
                self.from[l] = b;
            }
            match self.m.blocks[b].term {
                Some(Term::Ret) => {
                    alive &= !lanes;
                    stack.pop();
                }
                Some(Term::Br(t)) => top.block = t,
                Some(Term::CondBr(c, t, f)) => {
                    let mut taken = 0u64;
                    for l in (0..64).filter(|l| lanes >> l & 1 != 0) {
                        taken |= (self.lanes[l].scalar(c)? & 1) << l;
                    }
                    let other = lanes & !taken;
                    if other == 0 || taken == 0 {
                        top.block = if other == 0 { t } else { f };
                        continue;
                    }
                    let join = self.after[b];
                    if join == NOWHERE || Some(join) == self.group.loose {
                        let until = top.until;
                        stack.pop();
                        stack.push(Frame { block: f, until, lanes: other });
                        stack.push(Frame { block: t, until, lanes: taken });
                    } else {
                        top.block = join;
                        stack.push(Frame { block: f, until: join, lanes: other });
                        stack.push(Frame { block: t, until: join, lanes: taken });
                    }
                }
                None => return fault(format!("block {b} has no end")),
            }
        }
        if alive == 0 { Ok(()) } else { fault("a lane that never ends") }
    }

    fn enter(&mut self, b: usize, lanes: u64) -> R<()> {
        for l in (0..64).filter(|l| lanes >> l & 1 != 0) {
            let run = &mut self.lanes[l];
            let mut joined = Vec::new();
            for &p in &self.m.blocks[b].phis {
                if !run.live[p as usize] {
                    continue;
                }
                let Op::Phi(incoming) = &self.m.insts[p as usize].op else {
                    return fault(format!("%{p}, a join, is no phi"));
                };
                let Some(&(v, _)) = incoming.iter().find(|x| x.1 == self.from[l]) else {
                    return fault(format!("%{p} has no value from block {}", self.from[l]));
                };
                joined.push((p, run.get(v)?));
            }
            for (p, x) in joined {
                run.vals[p as usize] = Some(x);
            }
        }
        Ok(())
    }

    fn one(&mut self, i: u32, lanes: u64) -> R<()> {
        let m = self.m;
        let active = || (0..64).filter(|l| lanes >> l & 1 != 0);
        self.out.steps += u64::from(lanes.count_ones());
        self.out.issued += 1;
        self.out.reads += u64::from(m.reads_memory(i));
        if self.out.steps > STEPS * 128 {
            return Err(Stop::Running);
        }
        let args = m.op_args(i);
        let axis = |k: usize| args.get(k).and_then(|&v| m.int_value(v));
        let set = |run: &mut Run<'_>, x: u64| run.vals[i as usize] = Some(Val::S(x));
        match m.op_code(i) {
            Some(code::FLAT_THREAD) => {
                for l in active() {
                    set(&mut self.lanes[l], u64::from(self.first) + l as u64);
                }
            }
            Some(code::THREAD_IN_GROUP) => {
                for l in active() {
                    set(&mut self.lanes[l], if axis(1) == Some(0) { u64::from(self.first) + l as u64 } else { 0 });
                }
            }
            Some(code::GROUP_ID) => {
                for l in active() {
                    set(&mut self.lanes[l], if axis(1) == Some(0) { u64::from(self.group.number) } else { 0 });
                }
            }
            Some(code::READ_LANE_FIRST) => {
                let Some(first) = active().next() else { return Ok(()) };
                let x = self.lanes[first].get(args[1])?;
                for l in active() {
                    self.lanes[l].vals[i as usize] = Some(x.clone());
                }
            }
            Some(code::MESH_INDICES | code::MESH_VERTEX | code::MESH_PRIMITIVE) if lanes & !self.counted != 0 => {
                return fault("an output of a thread before its counts");
            }
            Some(code::MESH_COUNTS) if axis(2) == Some(ASKED.into()) => {
                for l in active() {
                    self.out.asked.insert(u64::from(self.first) + l as u64, self.lanes[l].scalar(args[1])?);
                }
            }
            Some(code::MESH_COUNTS) => {
                if lanes & self.counted != 0 {
                    return fault("a thread sets the counts twice");
                }
                self.counted |= lanes;
                for l in active() {
                    let n = [self.lanes[l].scalar(args[1])?, self.lanes[l].scalar(args[2])?];
                    if *self.out.counts.get_or_insert(n) != n {
                        return fault("two threads set other counts");
                    }
                }
            }
            Some(code::MESH_INDICES) => {
                for l in active() {
                    let run = &self.lanes[l];
                    let at = run.scalar(args[1])?;
                    let corners = [run.scalar(args[2])?, run.scalar(args[3])?, run.scalar(args[4])?];
                    self.out.triangles.insert(at, corners);
                }
            }
            Some(c @ (code::MESH_VERTEX | code::MESH_PRIMITIVE)) => {
                for l in active() {
                    let run = &self.lanes[l];
                    let cell = [
                        c as u64,
                        run.scalar(args[1])?,
                        run.scalar(args[2])?,
                        run.scalar(args[3])?,
                        run.scalar(args[5])?,
                    ];
                    let x = run.scalar(args[4])?;
                    self.out.cells.insert(cell, x);
                }
            }
            Some(RAW_LOAD) if self.group.served.is_some() => {
                let served = self.group.served.unwrap_or_default();
                for l in active() {
                    let at = self.lanes[l].scalar(args[2])? as usize / 4;
                    let word = |k: usize| Val::S(served.get(at + k).copied().unwrap_or(0).into());
                    self.lanes[l].vals[i as usize] = Some(Val::A((0..5).map(word).collect()));
                }
            }
            Some(RAW_STORE) => {
                for l in active() {
                    let run = &self.lanes[l];
                    let (at, mask) = (run.scalar(args[2])?, run.scalar(args[8])?);
                    for k in (0..4).filter(|k| mask >> k & 1 != 0) {
                        self.out.stored.insert(at + 4 * k, run.scalar(args[4 + k as usize])? as u32);
                    }
                }
            }
            Some(c @ 110..=123) => return fault(format!("wave operation {c}")),
            _ => {
                for l in active() {
                    let run = &mut self.lanes[l];
                    if let Some(x) = run.exec(i)? {
                        run.vals[i as usize] = Some(x);
                    }
                    if !run.events.is_empty() {
                        return fault(format!("an effect: {}", run.events[0]));
                    }
                }
            }
        }
        Ok(())
    }
}

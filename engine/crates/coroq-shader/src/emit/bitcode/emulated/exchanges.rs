// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::HashMap;

use super::super::{Module, Op, V, successors};
use super::lanes::{LaneRead, Uses, Who};
use super::{Graph, code};

const GROUP_MEETS: i64 = 1;
const MOST_CASES: usize = 8;
const LARGEST_CLUSTER: u32 = 64;

type Why = &'static str;

const NO_PLACE: Why = "group memory at a place the thread's number does not give";
const NO_RULE: Why = "group memory read from threads without a rule";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rule {
    pub(crate) keep: u32,
    pub(crate) times: u32,
    pub(crate) more: u32,
}

impl Rule {
    fn of(self, thread: u32) -> u32 {
        (thread & self.keep).wrapping_mul(self.times).wrapping_add(self.more)
    }

    fn found(met: &[(u32, u32)]) -> Option<Rule> {
        let Some(&(first, writer)) = met.first() else { return Some(Rule { keep: 0, times: 0, more: 0 }) };
        let holds = |rule: &Rule| met.iter().all(|&(thread, writer)| rule.of(thread) == writer);
        let line = met.get(1).map_or(Some(0), |&(next, other)| {
            let (apart, by) = (i64::from(other) - i64::from(writer), i64::from(next - first));
            (apart % by == 0).then_some((apart / by) as u32)
        });
        let line = line.map(|times| Rule { keep: !0, times, more: writer.wrapping_sub(first.wrapping_mul(times)) });
        let clusters = (1..=LARGEST_CLUSTER.ilog2()).map(|bits| {
            let keep = !((1 << bits) - 1);
            Rule { keep, times: 1, more: writer.wrapping_sub(first & keep) }
        });
        line.into_iter().chain(clusters).find(holds)
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Exchanges {
    pub(crate) cases: Vec<u32>,
    pub(crate) writers: Vec<Vec<Rule>>,
    pub(crate) reads: Vec<LaneRead>,
}

struct Access {
    block: usize,
    at: usize,
    inst: u32,
    place: (u32, V),
}

struct Accesses {
    stores: Vec<Access>,
    loads: Vec<Access>,
    meets: Vec<(usize, usize)>,
}

struct Case<'m> {
    m: &'m Module,
    known: Option<(u32, u32)>,
    seen: RefCell<HashMap<u32, HashMap<u32, Option<u64>>>>,
}

impl Case<'_> {
    fn of(&self, v: V, thread: u32) -> Option<u64> {
        let mut seen = self.seen.borrow_mut();
        let seen = seen.entry(thread).or_insert_with(|| self.known.map(|(phi, x)| (phi, Some(u64::from(x)))).into_iter().collect());
        self.m.of_a_thread(v, Some(thread), seen)
    }

    fn may_hold(&self, conditions: &[(V, bool)], thread: u32) -> bool {
        conditions.iter().all(|&(c, side)| self.of(c, thread).is_none_or(|on| (on & 1 != 0) == side))
    }
}

impl Module {
    pub(crate) fn exchanges(&self, threads: u32) -> Result<Exchanges, Why> {
        let g = self.graph();
        let all = self.group_accesses(&g)?;
        if all.loads.is_empty() {
            return Ok(Exchanges::default());
        }
        for load in &all.loads {
            if !all.meets.iter().any(|&meet| self.parts(&g, meet, &all.stores, load)) {
                return Err("group memory read before the threads have all met");
            }
        }
        let uses = self.uses(&g);
        let mut why = None;
        for phi in std::iter::once(None).chain(self.few_cases(&g).into_iter().map(Some)) {
            match self.exchanged(&g, &uses, &all, threads, phi) {
                Ok(done) => return Ok(done),
                Err(other) => why = why.or(Some(other)),
            }
        }
        Err(why.unwrap_or(NO_RULE))
    }

    fn group_accesses(&self, g: &Graph) -> Result<Accesses, Why> {
        let mut all = Accesses { stores: Vec::new(), loads: Vec::new(), meets: Vec::new() };
        for &block in &g.rpo {
            for (at, &inst) in self.blocks[block].body.iter().enumerate() {
                match &self.insts[inst as usize].op {
                    Op::Load(p) | Op::Store(p, _) if self.in_group_memory(*p) => {
                        let place = self.place_in_the_group(*p).ok_or("a place of group memory that is not in its list")?;
                        let load = matches!(self.insts[inst as usize].op, Op::Load(_));
                        if load { &mut all.loads } else { &mut all.stores }.push(Access { block, at, inst, place });
                    }
                    Op::AtomicRmw(..) | Op::CmpXchg(..) => return Err("atomic operations on group memory"),
                    Op::Call(..) if self.op_code(inst) == Some(code::BARRIER) => {
                        if self.int_value(self.op_args(inst)[1]).is_some_and(|mode| mode & GROUP_MEETS != 0) {
                            all.meets.push((block, at));
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(all)
    }

    pub(super) fn place_in_the_group(&self, p: V) -> Option<(u32, V)> {
        let V::Inst(i) = p else { return None };
        match &self.insts[i as usize].op {
            Op::Gep(_, V::Global(n), at) if at.len() == 2 && self.int_value(at[0]) == Some(0) => Some((*n, at[1])),
            _ => None,
        }
    }

    fn parts(&self, g: &Graph, (block, at): (usize, usize), stores: &[Access], load: &Access) -> bool {
        let before = if load.block == block { at < load.at } else { g.dominates(block, load.block) };
        let mut seen = vec![false; self.blocks.len()];
        let mut work: Vec<usize> = successors(self.blocks[block].term).to_vec();
        while let Some(b) = work.pop() {
            if !std::mem::replace(&mut seen[b], true) {
                work.extend(successors(self.blocks[b].term).iter().copied());
            }
        }
        before && stores.iter().all(|s| !seen[s.block] && (s.block != block || s.at < at))
    }

    fn few_cases(&self, g: &Graph) -> Vec<(u32, usize)> {
        let varying = self.varying_in(g);
        let mut out = Vec::new();
        for &b in g.rpo.iter().filter(|&&b| varying.inside[b].is_empty()) {
            for &phi in &self.blocks[b].phis {
                if !varying.at(V::Inst(phi), b) && self.cases_of(phi).is_some() {
                    out.push((phi, b));
                }
            }
        }
        out
    }

    fn cases_of(&self, phi: u32) -> Option<Vec<u32>> {
        let Op::Phi(incoming) = &self.insts[phi as usize].op else { return None };
        let mut all: Vec<u32> = incoming.iter().map(|x| self.int_value(x.0).map(|x| x as u32)).collect::<Option<_>>()?;
        all.sort_unstable();
        all.dedup();
        (all.len() <= MOST_CASES).then_some(all)
    }

    fn exchanged(&self, g: &Graph, uses: &Uses, all: &Accesses, threads: u32, phi: Option<(u32, usize)>) -> Result<Exchanges, Why> {
        let cases = phi.and_then(|(phi, _)| self.cases_of(phi)).unwrap_or_default();
        let known: Vec<Option<(u32, u32)>> = match phi {
            Some((phi, _)) => cases.iter().map(|&x| Some((phi, x))).collect(),
            None => vec![None],
        };
        let mut rules: Vec<Vec<Rule>> = vec![Vec::new(); all.loads.len()];
        let mut from: Vec<Option<Vec<usize>>> = vec![None; all.loads.len()];
        let when: Vec<Vec<(V, bool)>> = all.stores.iter().map(|s| self.conditions(g, s.block)).collect();
        for known in known {
            let case = Case { m: self, known, seen: RefCell::default() };
            let mut written: HashMap<(u32, u64), Vec<(u32, usize)>> = HashMap::new();
            for (n, store) in all.stores.iter().enumerate() {
                for thread in (0..threads).filter(|&thread| case.may_hold(&when[n], thread)) {
                    let index = case.of(store.place.1, thread).ok_or(NO_PLACE)?;
                    written.entry((store.place.0, index)).or_default().push((thread, n));
                }
            }
            for (n, load) in all.loads.iter().enumerate() {
                let mut met: Vec<(u32, u32)> = Vec::new();
                for thread in (0..threads).filter(|&thread| self.used_by(uses, load.inst, &case, thread)) {
                    let index = case.of(load.place.1, thread).ok_or(NO_PLACE)?;
                    let Some(writers) = written.get(&(load.place.0, index)) else { continue };
                    let stores: Vec<usize> = writers.iter().map(|w| w.1).collect();
                    if writers.iter().any(|w| w.0 != writers[0].0) || from[n].as_ref().is_some_and(|known| *known != stores) {
                        return Err("group memory written by several threads at one place");
                    }
                    met.push((thread, writers[0].0));
                    from[n] = Some(stores);
                }
                rules[n].push(Rule::found(&met).ok_or(NO_RULE)?);
            }
        }
        let mut writers: Vec<Vec<Rule>> = Vec::new();
        let mut reads: Vec<LaneRead> = phi.map(|(phi, block)| LaneRead::of(Who::Itself, phi, block)).into_iter().collect();
        for ((load, rules), from) in all.loads.iter().zip(rules).zip(from) {
            let n = writers.iter().position(|w| *w == rules).unwrap_or_else(|| {
                writers.push(rules);
                writers.len() - 1
            });
            let from = from.unwrap_or_default().into_iter().map(|n| (all.stores[n].block, all.stores[n].inst)).collect();
            reads.push(LaneRead { who: Who::Writer(n), read: load.inst, block: load.block, from });
        }
        Ok(Exchanges { cases, writers, reads })
    }

    fn used_by(&self, uses: &Uses, load: u32, case: &Case, thread: u32) -> bool {
        let read = V::Inst(load);
        uses.insts_of(load).is_none_or(|all| {
            all.into_iter().any(|user| match self.insts[user as usize].op {
                Op::Select(c, a, b) if c != read && a != b => case.may_hold(&[(c, a == read)], thread),
                _ => true,
            })
        })
    }
}

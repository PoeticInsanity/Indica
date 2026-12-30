// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::opt::{Effect, effect};
use super::{Attr, Bin, Cast, Const, Module, Op, Term, TypeDef, V, code, for_each_operand, map_operands, pred, successors};

pub(in crate::emit) mod keep;
#[cfg(feature = "test-kernels")]
pub(in crate::emit) mod probe;

pub(crate) const LANES: u32 = 32;
pub(crate) const ASKED: u32 = 1 << 20;
const COUNT_BITS: u32 = 12;
const COUNT_DEPTH: u32 = 8;
const LEAST: i64 = 40;
const LIFTED: u32 = 24;
const FORKS: u32 = 8;
const BESIDE: usize = 64;
const NOWHERE: usize = usize::MAX;

pub(crate) type Why = &'static str;

pub(crate) const WRITES: Why = "a write to memory";
pub(crate) const GROUP_MEMORY: Why = "group memory";
pub(crate) const BARRIER: Why = "a barrier";
pub(crate) const EXCHANGE: Why = "an exchange between lanes";
pub(crate) const DISPATCH_THREAD: Why = "a thread number of the whole dispatch";
pub(crate) const THREAD_AXIS: Why = "a thread number of an axis known only at run time";
pub(crate) const COUNTS: Why = "not one place that sets the counts";
pub(crate) const COUNTS_ASIDE: Why = "counts not set once by every thread";
pub(crate) const COUNTS_PER_THREAD: Why = "counts a thread has of its own";
pub(crate) const EARLY_OUTPUT: Why = "an output before the counts";
pub(crate) const OTHER_PLACE: Why = "an output at another place than the thread's";
pub(crate) const FIRST_LANE_AFTER_END: Why = "a value of the first lane while other lanes have ended";
pub(crate) const NO_END: Why = "a program that never ends";
pub(crate) const ENTRY: Why = "an entry block in a loop";
pub(crate) const VALUE_KIND: Why = "a value that no join can carry";
pub(crate) const NOTHING: Why = "a program that never outputs anything";
pub(crate) const UNDEFINED: Why = "a value that is not always defined";

pub(crate) const NOT_ASKED: Why = "no single request for outputs";
pub(crate) const ASKED_TWICE: Why = "a request beside counts already computed";
pub(crate) const ASKED_ASIDE: Why = "a request that only some groups make";
pub(crate) const ASKED_BELOW: Why = "a request made where the threads have parted";
pub(crate) const ASKED_PER_THREAD: Why = "a request read from the first lane where the threads have parted";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Folded {
    pub ends: u32,
    pub latch: u32,
    pub first_lane: bool,
    pub common: u32,
    pub own: u32,
    pub apart: u32,
    pub lifted: u32,
    pub left: u32,
    pub fixed: Option<&'static str>,
    pub first_thread: bool,
    pub levelled: u32,
}

struct Tree {
    order: Vec<usize>,
    preds: Vec<Vec<usize>>,
    above: Vec<usize>,
}

impl Tree {
    fn dominates(&self, a: usize, mut b: usize) -> bool {
        loop {
            if a == b {
                return true;
            }
            if b == 0 || self.above[b] == NOWHERE {
                return false;
            }
            b = self.above[b];
        }
    }
}

struct Plan {
    tree: Tree,
    place: Vec<usize>,
    alike: Vec<bool>,
    region: Vec<usize>,
    home: usize,
    inside: Vec<bool>,
    numbers: Vec<u32>,
    zeros: Vec<u32>,
    ends: Vec<usize>,
    call: u32,
    first_lane: bool,
}

impl Plan {
    fn own(&self, i: u32) -> bool {
        self.alike.get(i as usize).is_some_and(|alike| !alike)
    }

    fn beside_home(&self, v: V) -> bool {
        let V::Inst(i) = v else { return false };
        self.place.get(i as usize).is_some_and(|&b| !self.inside[b] && !self.tree.dominates(b, self.home))
    }

    fn aside(&self, v: V) -> Option<u32> {
        let V::Inst(i) = v else { return None };
        (!self.own(i) && self.beside_home(v)).then_some(i)
    }
}

impl Module {
    pub(crate) fn fold_mesh_threads(&self, threads: u32, levels: bool) -> Result<(Module, Folded), Why> {
        let mut plain = self.clone();
        plain.forget_unreached();
        let fixed = match plain.take_requests()[..] {
            [word] => {
                let mut counted = plain.clone();
                match counted.fold_threads(threads, Some(word)) {
                    Ok(folded) => return Ok((counted, folded)),
                    Err(NOTHING) => return Err(NOTHING),
                    Err(why) => {
                        let (mut level, mut levelled) = (plain.clone(), 0);
                        let parted = levels && matches!(why, ASKED_BELOW | ASKED_PER_THREAD);
                        while parted && levelled < FORKS && level.level_a_fork() {
                            levelled += 1;
                            let mut counted = level.clone();
                            if let Ok(folded) = counted.fold_threads(threads, Some(word)) {
                                return Ok((counted, Folded { levelled, ..folded }));
                            }
                        }
                        why
                    }
                }
            }
            _ => NOT_ASKED,
        };
        let folded = plain.fold_threads(threads, None)?;
        Ok((plain, Folded { fixed: Some(fixed), ..folded }))
    }

    pub(crate) fn refused_once_folded(&self) -> Option<Why> {
        let sets_no_outputs = self.blocks.iter().flat_map(|b| &b.body).any(|&i| {
            self.op_code(i) == Some(code::MESH_COUNTS) && self.never_outputs(None, &self.op_args(i)[1..3])
        });
        if sets_no_outputs { Some(NOTHING) } else { self.takes_undefined().then_some(UNDEFINED) }
    }

    fn takes_undefined(&self) -> bool {
        let undefined = |v: V| matches!(v, V::Const(c) if matches!(self.consts[c as usize].1, Const::Undef));
        self.blocks.iter().zip(self.reached()).filter(|x| x.1).any(|(block, _)| {
            matches!(block.term, Some(Term::CondBr(c, ..)) if undefined(c))
                || block.phis.iter().chain(&block.body).any(|&i| match &self.insts[i as usize].op {
                    Op::Phi(incoming) => incoming.iter().any(|x| undefined(x.0)),
                    Op::Select(c, a, b) => [c, a, b].into_iter().any(|&v| undefined(v)),
                    _ => false,
                })
        })
    }

    pub(crate) fn drop_requests(&mut self) -> bool {
        !self.take_requests().is_empty()
    }

    fn fold_threads(&mut self, threads: u32, asked: Option<V>) -> Result<Folded, Why> {
        let plan = self.mesh_fold_plan(asked)?;
        if plan.first_lane && plan.ends.len() > 1 {
            return Err(FIRST_LANE_AFTER_END);
        }
        let folded = self.fold_as_planned(&plan, asked, threads)?;
        self.forget_unused();
        Ok(folded)
    }

    fn forget_unused(&mut self) {
        let mut used = vec![false; self.insts.len()];
        for &i in self.blocks.iter().flat_map(|b| b.phis.iter().chain(&b.body)) {
            used[i as usize] = true;
        }
        let zero = self.i32(0);
        for (inst, _) in self.insts.iter_mut().zip(used).filter(|(_, used)| !used) {
            inst.op = Op::Bin(Bin::Or, zero, zero);
        }
    }

    fn forget_unreached(&mut self) {
        let reached = self.reached();
        for (block, reachable) in self.blocks.iter_mut().zip(&reached) {
            if !reachable {
                block.phis.clear();
                block.body.clear();
            }
            for &p in &block.phis {
                if let Op::Phi(incoming) = &mut self.insts[p as usize].op {
                    incoming.retain(|x| reached[x.1]);
                }
            }
        }
    }

    fn take_requests(&mut self) -> Vec<V> {
        let mut asked = Vec::new();
        for b in 0..self.blocks.len() {
            let mut body = std::mem::take(&mut self.blocks[b].body);
            body.retain(|&i| {
                let args = if self.op_code(i) == Some(code::MESH_COUNTS) { self.op_args(i) } else { return true };
                let request = self.int_value(args[2]) == Some(ASKED.into());
                asked.extend(request.then_some(args[1]));
                !request
            });
            self.blocks[b].body = body;
        }
        asked
    }

    fn tree(&self) -> Tree {
        let (order, preds, above) = self.analyze();
        Tree { order, preds, above }
    }

    fn comes_back(&self, from: usize) -> bool {
        let mut seen = vec![false; self.blocks.len()];
        let mut work = successors(self.blocks[from].term).to_vec();
        while let Some(b) = work.pop() {
            if b == from {
                return true;
            }
            if !std::mem::replace(&mut seen[b], true) {
                work.extend(successors(self.blocks[b].term).iter());
            }
        }
        false
    }

    fn in_a_constant_table(&self, p: V) -> bool {
        match p {
            V::Global(g) => self.globals[g as usize].init.is_some(),
            V::Inst(i) => match self.insts[i as usize].op {
                Op::Gep(_, base, _) => self.in_a_constant_table(base),
                _ => false,
            },
            _ => false,
        }
    }

    fn any_operand(&self, i: u32, mut is: impl FnMut(u32) -> bool) -> bool {
        let mut any = false;
        for_each_operand(&self.insts[i as usize].op, |v| {
            if let V::Inst(j) = v {
                any |= is(j);
            }
        });
        any
    }

    fn bits(&self, v: V, depth: u32) -> u64 {
        if let Some(n) = self.int_value(v) {
            return n as u64 & u64::from(u32::MAX);
        }
        let (V::Inst(i), Some(depth)) = (v, depth.checked_sub(1)) else { return u64::from(u32::MAX) };
        let of = |v: V| self.bits(v, depth);
        let below = |n: u64| (n + 1).next_power_of_two() - 1;
        let bits = match &self.insts[i as usize].op {
            Op::Cmp(..) => 1,
            Op::Bin(Bin::And, a, b) => of(*a) & of(*b),
            Op::Bin(Bin::Or | Bin::Xor, a, b) => of(*a) | of(*b),
            Op::Bin(Bin::Shl, a, b) => match self.int_value(*b) {
                Some(by @ 0..32) => of(*a) << by,
                _ => u64::MAX,
            },
            Op::Bin(Bin::LShr, a, b) => match self.int_value(*b) {
                Some(by @ 0..32) => of(*a) >> by,
                _ => below(of(*a)),
            },
            Op::Select(_, a, b) => of(*a) | of(*b),
            Op::Cast(Cast::ZExt, a) => of(*a),
            Op::Call(_, args) if self.op_code(i) == Some(LEAST) => below(of(args[1]).min(of(args[2]))),
            _ => u64::MAX,
        };
        bits & u64::from(u32::MAX)
    }

    fn never_outputs(&self, asked: Option<V>, counts: &[V]) -> bool {
        let none = |v: V, from: u32| self.bits(v, COUNT_DEPTH) >> from & ((1 << COUNT_BITS) - 1) == 0;
        match asked {
            Some(word) => none(word, 0) || none(word, COUNT_BITS),
            None => counts.iter().any(|&n| none(n, 0)),
        }
    }

    fn mesh_fold_plan(&self, asked: Option<V>) -> Result<Plan, Why> {
        let tree = self.tree();
        if !tree.preds[0].is_empty() || !self.blocks[0].phis.is_empty() {
            return Err(ENTRY);
        }
        let (mut counts, mut outputs) = (Vec::new(), Vec::new());
        let (mut numbers, mut zeros) = (Vec::new(), Vec::new());
        let mut place = vec![NOWHERE; self.insts.len()];
        let mut first_lane = false;
        for &b in &tree.order {
            for &i in &self.blocks[b].phis {
                place[i as usize] = b;
            }
            for (at, &i) in self.blocks[b].body.iter().enumerate() {
                place[i as usize] = b;
                match &self.insts[i as usize].op {
                    Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => return Err(GROUP_MEMORY),
                    Op::Load(p) if !self.in_a_constant_table(*p) => return Err(GROUP_MEMORY),
                    Op::Call(f, args) => match self.op_code(i) {
                        Some(code::MESH_COUNTS) => counts.push((b, at, i)),
                        Some(code::MESH_INDICES) => outputs.push((b, at, args[1])),
                        Some(code::MESH_VERTEX | code::MESH_PRIMITIVE) => outputs.push((b, at, args[5])),
                        Some(code::FLAT_THREAD) => numbers.push(i),
                        Some(code::THREAD_IN_GROUP) => match self.int_value(args[1]) {
                            Some(0) => numbers.push(i),
                            Some(_) => zeros.push(i),
                            None => return Err(THREAD_AXIS),
                        },
                        Some(code::THREAD_ID) => return Err(DISPATCH_THREAD),
                        Some(code::BARRIER) => return Err(BARRIER),
                        Some(code::READ_LANE_FIRST) => first_lane = true,
                        _ => match effect(&self.funcs[*f as usize]) {
                            Effect::Pure | Effect::Reads => {}
                            Effect::Lanes => return Err(EXCHANGE),
                            Effect::Writes => return Err(WRITES),
                        },
                    },
                    _ => {}
                }
            }
        }
        let &[(set, at, call)] = &counts[..] else { return Err(COUNTS) };
        let ends: Vec<usize> =
            tree.order.iter().copied().filter(|&b| successors(self.blocks[b].term).is_empty()).collect();
        let for_all = |b: usize| ends.iter().all(|&e| tree.dominates(b, e));
        if !for_all(set) || self.comes_back(set) {
            return Err(COUNTS_ASIDE);
        }
        for &(b, k, thread) in &outputs {
            if !tree.dominates(set, b) || b == set && k < at {
                return Err(EARLY_OUTPUT);
            }
            if !matches!(thread, V::Inst(i) if numbers.contains(&i)) {
                return Err(OTHER_PLACE);
            }
        }
        let (alike, together) = self.alike_in_group(&tree);
        let home = tree.order.iter().copied().rfind(|&b| together[b] && for_all(b)).unwrap_or(0);
        let inside: Vec<bool> =
            (0..self.blocks.len()).map(|b| b != home && tree.above[b] != NOWHERE && tree.dominates(home, b)).collect();
        let region: Vec<usize> = tree.order.iter().copied().filter(|&b| !inside[b]).collect();
        if ends.is_empty() || region.iter().any(|&b| !together[b]) {
            return Err(NO_END);
        }
        let plan = Plan { tree, place, alike, region, home, inside, numbers, zeros, ends, call, first_lane };
        let args = self.op_args(call);
        if self.never_outputs(asked, &args[1..3]) {
            return Err(NOTHING);
        }
        let fixed = args[1..3].iter().all(|&n| self.int_value(n).is_some());
        match asked {
            Some(_) if !fixed => return Err(ASKED_TWICE),
            Some(word) if plan.beside_home(word) => return Err(ASKED_ASIDE),
            Some(word) => self.can_raise(word, &plan)?,
            None => {
                for &n in &args[1..3] {
                    if matches!(n, V::Inst(i) if plan.own(i)) || self.can_raise(n, &plan).is_err() {
                        return Err(COUNTS_PER_THREAD);
                    }
                }
            }
        }
        Ok(plan)
    }

    fn level_a_fork(&mut self) -> bool {
        let Some((b, on, sides, join)) = self.fork_to_level() else { return false };
        for side in sides.into_iter().filter(|&side| side != join) {
            let mut body = std::mem::take(&mut self.blocks[side].body);
            self.blocks[b].body.append(&mut body);
            self.blocks[side].term = Some(Term::Ret);
        }
        self.blocks[b].term = Some(Term::Br(join));
        let from = sides.map(|side| if side == join { b } else { side });
        for p in self.blocks[join].phis.clone() {
            let Op::Phi(mut incoming) = self.insts[p as usize].op.clone() else { continue };
            if let [Some(yes), Some(no)] = from.map(|from| incoming.iter().find(|x| x.1 == from).map(|x| x.0)) {
                let v = if yes == no { yes } else { self.select(b, on, yes, no) };
                incoming.retain(|x| !from.contains(&x.1));
                incoming.push((v, b));
                self.insts[p as usize].op = Op::Phi(incoming);
            }
        }
        true
    }

    fn fork_to_level(&self) -> Option<(usize, V, [usize; 2], usize)> {
        let tree = self.tree();
        let (alike, _) = self.alike_in_group(&tree);
        let (b, on, sides) = tree.order.iter().find_map(|&b| match self.blocks[b].term {
            Some(Term::CondBr(V::Inst(c), t, f)) if !alike[c as usize] => Some((b, V::Inst(c), [t, f])),
            _ => None,
        })?;
        let after = |side: usize| match self.blocks[side].term {
            Some(Term::Br(to)) if tree.preds[side] == [b] && self.blocks[side].phis.is_empty() => to,
            _ => NOWHERE,
        };
        let join = match sides.map(after) {
            [to, _] if to == sides[1] => to,
            [_, to] if to == sides[0] => to,
            [to, other] if to == other => to,
            _ => NOWHERE,
        };
        if join == NOWHERE || join == b {
            return None;
        }
        let kind = |i: u32| &self.types[self.insts[i as usize].ty.0 as usize];
        let plain = |i: u32| match &self.insts[i as usize].op {
            Op::Bin(Bin::UDiv | Bin::SDiv | Bin::URem, ..) => !matches!(kind(i), TypeDef::Int(_)),
            Op::Bin(..) | Op::Cast(..) | Op::Cmp(..) | Op::Select(..) | Op::Extract(..) => true,
            Op::Call(f, args) => match self.op_code(i) {
                Some(code::READ_LANE_FIRST) => !matches!(args[1], V::Inst(j) if !alike[j as usize]),
                _ => self.funcs[*f as usize].attr == Some(Attr::ReadNone) && !self.is_handle(i),
            },
            _ => false,
        };
        let beside: Vec<u32> =
            sides.iter().filter(|&&side| side != join).flat_map(|&side| self.blocks[side].body.iter().copied()).collect();
        let selects = |&p: &u32| !matches!(kind(p), TypeDef::Ptr(..) | TypeDef::Struct(..));
        let level = beside.len() <= BESIDE && beside.iter().all(|&i| plain(i)) && self.blocks[join].phis.iter().all(selects);
        level.then_some((b, on, sides, join))
    }

    fn alike_in_group(&self, tree: &Tree) -> (Vec<bool>, Vec<bool>) {
        let mut alike = vec![false; self.insts.len()];
        let mut together = vec![false; self.blocks.len()];
        for &b in &tree.order {
            together[b] = tree.preds[b].iter().all(|&p| {
                together[p] && !matches!(self.blocks[p].term, Some(Term::CondBr(V::Inst(c), ..)) if !alike[c as usize])
            });
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                let could = match &self.insts[i as usize].op {
                    Op::Phi(_) => together[b],
                    Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => false,
                    Op::Call(f, _) => match self.op_code(i) {
                        Some(code::FLAT_THREAD | code::THREAD_IN_GROUP | code::THREAD_ID) => false,
                        Some(code::READ_LANE_FIRST | code::MESH_COUNTS) => true,
                        _ => matches!(effect(&self.funcs[*f as usize]), Effect::Pure | Effect::Reads),
                    },
                    _ => true,
                };
                alike[i as usize] = could && !self.any_operand(i, |j| !alike[j as usize]);
            }
        }
        (alike, together)
    }

    fn can_raise(&self, v: V, plan: &Plan) -> Result<(), Why> {
        let mut seen = vec![false; self.insts.len()];
        let mut work = vec![v];
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else { continue };
            if std::mem::replace(&mut seen[i as usize], true) || plan.numbers.contains(&i) || plan.zeros.contains(&i) {
                continue;
            }
            let (below, own) = (plan.inside[plan.place[i as usize]], plan.own(i));
            if !below && !own {
                continue;
            }
            if below && matches!(self.insts[i as usize].op, Op::Phi(_)) {
                return Err(ASKED_BELOW);
            }
            if below && own && self.op_code(i) == Some(code::READ_LANE_FIRST) {
                return Err(ASKED_PER_THREAD);
            }
            for_each_operand(&self.insts[i as usize].op, |v| work.push(v));
        }
        Ok(())
    }

    fn raise(&mut self, v: V, plan: &Plan, done: &mut HashMap<u32, V>) -> V {
        let V::Inst(i) = v else { return v };
        if let Some(&w) = done.get(&i) {
            return w;
        }
        let (b, own) = (plan.place[i as usize], plan.own(i));
        let below = plan.inside[b];
        let w = if plan.numbers.contains(&i) || plan.zeros.contains(&i) {
            self.i32(0)
        } else if !own && !below {
            v
        } else if own && self.op_code(i) == Some(code::READ_LANE_FIRST) {
            self.raise(self.op_args(i)[1], plan, done)
        } else {
            let (ty, mut op) = (self.insts[i as usize].ty, self.insts[i as usize].op.clone());
            if let Op::Phi(incoming) = op {
                let phi = self.phi(b, ty);
                done.insert(i, phi);
                let incoming = incoming.into_iter().map(|(x, p)| (self.raise(x, plan, done), p)).collect();
                self.set_phi(phi, incoming);
                return phi;
            }
            let mut uses = Vec::new();
            for_each_operand(&op, |x| uses.push(x));
            let mut with = uses.into_iter().map(|x| self.raise(x, plan, done)).collect::<Vec<_>>().into_iter();
            if own {
                map_operands(&mut op, |x| *x = with.next().unwrap_or(*x));
                self.push(if below { plan.home } else { b }, ty, op)
            } else {
                self.blocks[b].body.retain(|&x| x != i);
                self.blocks[plan.home].body.push(i);
                v
            }
        };
        done.insert(i, w);
        w
    }

    fn least(&mut self, block: usize, a: V, b: V) -> V {
        let less = self.cmp(block, pred::IULT, a, b);
        self.select(block, less, a, b)
    }

    fn settle_counts(&mut self, plan: &Plan, asked: Option<V>, threads: u32) -> (V, bool) {
        let (home, set) = (plan.home, self.op_args(plan.call));
        self.blocks[plan.place[plan.call as usize]].body.retain(|&i| i != plan.call);
        let all = self.i32(threads);
        let mut done = HashMap::new();
        let known = [set[1], set[2]].map(|n| self.int_value(n));
        let (counts, limit, first_thread) = match (asked, known) {
            (Some(word), _) => {
                let first_thread = matches!(word, V::Inst(i) if plan.own(i));
                let word = self.raise(word, plan, &mut done);
                let [low, bits, part, whole] =
                    [(1 << COUNT_BITS) - 1, COUNT_BITS, LANES - 1, !(LANES - 1)].map(|k| self.i32(k));
                let v = self.bin(home, Bin::And, word, low);
                let p = self.bin(home, Bin::LShr, word, bits);
                let p = self.bin(home, Bin::And, p, low);
                let more = self.cmp(home, pred::IUGT, v, p);
                let most = self.select(home, more, v, p);
                let slots = self.bin(home, Bin::Add, most, part);
                let slots = self.bin(home, Bin::And, slots, whole);
                let limit = self.least(home, slots, all);
                let counts = [set[1], set[2]].map(|n| if n == all { limit } else { self.least(home, limit, n) });
                (counts, limit, first_thread)
            }
            (None, [Some(v), Some(p)]) => ([set[1], set[2]], self.i32((v.max(p) as u32).min(threads)), false),
            (None, _) => {
                let [v, p] = [set[1], set[2]].map(|n| self.raise(n, plan, &mut done));
                let more = self.cmp(home, pred::IUGT, v, p);
                let most = self.select(home, more, v, p);
                ([v, p], self.least(home, most, all), false)
            }
        };
        if let Op::Call(_, args) = &mut self.insts[plan.call as usize].op {
            args[1..3].copy_from_slice(&counts);
        }
        self.blocks[home].body.push(plan.call);
        (limit, first_thread)
    }

    fn fold_as_planned(&mut self, plan: &Plan, asked: Option<V>, threads: u32) -> Result<Folded, Why> {
        let home = plan.home;
        let word = self.int(32);
        let [zero, step] = [0, LANES].map(|k| self.i32(k));
        let (limit, first_thread) = self.settle_counts(plan, asked, threads);
        let rest = self.blocks[home].term;

        let (before, header, out) = (self.new_block(), self.new_block(), self.new_block());
        let enter = if self.int_value(limit).is_some_and(|n| n != 0) {
            Term::Br(before)
        } else {
            let any = self.cmp(home, pred::NE, limit, zero);
            Term::CondBr(any, before, out)
        };
        self.terminate(out, Term::Ret);
        let number = self.insts[plan.numbers.first().copied().ok_or(OTHER_PLACE)? as usize].op.clone();
        let lane = self.push(before, word, number);
        self.terminate(before, Term::Br(header));
        let base = self.phi(header, word);
        let thread = self.bin(header, Bin::Add, base, lane);

        let (last, own, apart) = self.part_threads(plan, header)?;
        self.terminate(home, enter);
        self.blocks[last].term = rest;
        for b in (0..plan.inside.len()).filter(|&b| plan.inside[b]) {
            for p in self.blocks[b].phis.clone() {
                if let Op::Phi(incoming) = &mut self.insts[p as usize].op {
                    for x in incoming.iter_mut().filter(|x| x.1 == home) {
                        x.1 = last;
                    }
                }
            }
        }

        let ends: Vec<usize> = plan.ends.iter().map(|&b| if b == home { last } else { b }).collect();
        let latch = match ends[..] {
            [one] => one,
            _ => {
                let latch = self.new_block();
                for &b in &ends {
                    self.terminate(b, Term::Br(latch));
                }
                latch
            }
        };
        let next = self.bin(latch, Bin::Add, base, step);
        let again = self.cmp(latch, pred::IULT, next, limit);
        self.terminate(latch, Term::CondBr(again, header, out));
        self.set_phi(base, vec![(zero, before), (next, latch)]);

        let with: HashMap<u32, V> =
            plan.numbers.iter().map(|&i| (i, thread)).chain(plan.zeros.iter().map(|&i| (i, zero))).collect();
        self.replace_values(&with);
        let (lifted, left) = self.lift_common_reads([before, header, latch], lane);
        Ok(Folded {
            ends: ends.len() as u32,
            latch: latch as u32,
            first_lane: plan.first_lane,
            common: plan.region.iter().map(|&b| self.blocks[b].body.len() as u32).sum(),
            own,
            apart,
            lifted,
            left,
            fixed: None,
            first_thread,
            levelled: 0,
        })
    }

    fn joins(&self, region: &[usize]) -> Vec<usize> {
        let mut rank = vec![NOWHERE; self.blocks.len()];
        for (n, &b) in region.iter().enumerate() {
            rank[b] = n;
        }
        let mut after = vec![NOWHERE; self.blocks.len()];
        for &b in region.iter().rev().skip(1) {
            let mut join = NOWHERE;
            for &s in successors(self.blocks[b].term).iter() {
                let mut other = if join == NOWHERE { join = s; s } else { s };
                while join != other {
                    if rank[join] < rank[other] {
                        join = after[join];
                    } else {
                        other = after[other];
                    }
                }
            }
            after[b] = join;
        }
        after
    }

    fn between(&self, from: usize, join: usize, region: &[usize]) -> Vec<usize> {
        let mut seen = vec![false; self.blocks.len()];
        let mut work = vec![from];
        while let Some(b) = work.pop() {
            for &s in successors(self.blocks[b].term).iter() {
                if s != join && !std::mem::replace(&mut seen[s], true) {
                    work.push(s);
                }
            }
        }
        region.iter().copied().filter(|&b| seen[b]).collect()
    }

    fn part_threads(&mut self, plan: &Plan, header: usize) -> Result<(usize, u32, u32), Why> {
        let after = self.joins(&plan.region);
        let mut twin = vec![NOWHERE; self.blocks.len()];
        let mut made = vec![header];
        let mut again = HashMap::new();
        let (mut at, mut b, mut moved, mut apart) = (header, 0, 0, 0);
        loop {
            twin[b] = at;
            moved += self.move_own(b, plan, &twin, None);
            if b == plan.home {
                break;
            }
            let join = after[b];
            let sides = self.between(b, join, &plan.region);
            let any_own = |m: &Module, b: usize| {
                m.blocks[b].phis.iter().chain(&m.blocks[b].body).any(|&i| plan.own(i))
            };
            if sides.iter().any(|&s| any_own(self, s)) || self.blocks[join].phis.iter().any(|&i| plan.own(i)) {
                apart += 1;
                let next = self.new_block();
                for &s in &sides {
                    twin[s] = self.new_block();
                    made.push(twin[s]);
                }
                made.push(next);
                let to = |t: usize| if t == join { next } else { twin[t] };
                for &s in [b].iter().chain(&sides) {
                    let term = match self.blocks[s].term {
                        Some(Term::Br(t)) => Term::Br(to(t)),
                        Some(Term::CondBr(c, t, f)) => Term::CondBr(c, to(t), to(f)),
                        _ => return Err(NO_END),
                    };
                    self.blocks[twin[s]].term = Some(term);
                }
                for &s in &sides {
                    moved += self.move_own(s, plan, &twin, Some(&mut again));
                }
                at = next;
            }
            b = join;
        }
        let mut carried = HashMap::new();
        for b in made {
            let insts: Vec<u32> = self.blocks[b].phis.iter().chain(&self.blocks[b].body).copied().collect();
            for i in insts {
                let mut op = self.insts[i as usize].op.clone();
                self.settle_uses(&mut op, plan, &again, &mut carried)?;
                self.insts[i as usize].op = op;
            }
            if let Some(Term::CondBr(c, t, f)) = self.blocks[b].term {
                let c = self.carry(c, plan, &mut carried)?;
                self.blocks[b].term = Some(Term::CondBr(c, t, f));
            }
        }
        Ok((at, moved, apart))
    }

    fn is_handle(&self, i: u32) -> bool {
        matches!(&self.types[self.insts[i as usize].ty.0 as usize], TypeDef::Struct(Some(name), _) if name == "dx.types.Handle")
    }

    fn move_own(&mut self, b: usize, plan: &Plan, twin: &[usize], mut again: Option<&mut HashMap<u32, V>>) -> u32 {
        let to = twin[b];
        let mut moved = 0;
        for i in std::mem::take(&mut self.blocks[b].phis) {
            if !plan.own(i) {
                self.blocks[b].phis.push(i);
                continue;
            }
            if let Op::Phi(incoming) = &mut self.insts[i as usize].op {
                for x in incoming {
                    x.1 = twin[x.1];
                }
            }
            self.blocks[to].phis.push(i);
            moved += 1;
        }
        for i in std::mem::take(&mut self.blocks[b].body) {
            if plan.own(i) {
                self.blocks[to].body.push(i);
                moved += 1;
                continue;
            }
            self.blocks[b].body.push(i);
            if let Some(again) = again.as_deref_mut().filter(|_| self.is_handle(i)) {
                let (ty, op) = (self.insts[i as usize].ty, self.insts[i as usize].op.clone());
                let copy = self.push(to, ty, op);
                again.insert(i, copy);
            }
        }
        moved
    }

    fn settle_uses(
        &mut self,
        op: &mut Op,
        plan: &Plan,
        again: &HashMap<u32, V>,
        carried: &mut HashMap<u32, V>,
    ) -> Result<(), Why> {
        let mut uses = Vec::new();
        for_each_operand(op, |v| uses.push(v));
        for v in &mut uses {
            *v = match *v {
                V::Inst(i) if again.contains_key(&i) => again[&i],
                other => self.carry(other, plan, carried)?,
            };
        }
        let mut uses = uses.into_iter();
        map_operands(op, |v| *v = uses.next().unwrap_or(*v));
        Ok(())
    }

    fn carry(&mut self, v: V, plan: &Plan, carried: &mut HashMap<u32, V>) -> Result<V, Why> {
        let Some(i) = plan.aside(v) else { return Ok(v) };
        if let Some(&w) = carried.get(&i) {
            return Ok(w);
        }
        let ty = self.insts[i as usize].ty;
        let zero = match self.types[ty.0 as usize] {
            TypeDef::Int(_) => Const::Int(0),
            TypeDef::Half | TypeDef::Float => Const::Float(0),
            _ => return Err(VALUE_KIND),
        };
        let from = plan.place[i as usize];
        let nothing = self.constant(ty, zero);
        let mut there = HashMap::from([(from, v)]);
        for &b in plan.region.iter().skip_while(|&&b| b != from).skip(1) {
            let came: Vec<(V, usize)> =
                plan.tree.preds[b].iter().map(|p| (there.get(p).copied().unwrap_or(nothing), *p)).collect();
            let w = if came.iter().all(|x| x.0 == came[0].0) {
                came[0].0
            } else {
                let phi = self.phi(b, ty);
                self.set_phi(phi, came);
                phi
            };
            there.insert(b, w);
        }
        let w = there.get(&plan.home).copied().unwrap_or(nothing);
        carried.insert(i, w);
        Ok(w)
    }

    fn same_in_every_round(&self, i: u32, same: &[bool]) -> bool {
        let kind = match &self.insts[i as usize].op {
            Op::Phi(_) | Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => false,
            Op::Call(f, _) => {
                self.op_code(i) == Some(code::READ_LANE_FIRST)
                    || matches!(effect(&self.funcs[*f as usize]), Effect::Pure | Effect::Reads)
            }
            _ => true,
        };
        kind && !self.any_operand(i, |j| !same[j as usize])
    }

    pub(super) fn reads_memory(&self, i: u32) -> bool {
        matches!(&self.insts[i as usize].op, Op::Call(f, _) if effect(&self.funcs[*f as usize]) == Effect::Reads)
    }

    fn lift_common_reads(&mut self, [before, header, latch]: [usize; 3], lane: V) -> (u32, u32) {
        let tree = self.tree();
        let mut same = vec![false; self.insts.len()];
        let mut place = vec![NOWHERE; self.insts.len()];
        let mut fields = vec![0u32; self.insts.len()];
        let (mut always, mut left) = (Vec::new(), 0);
        for &b in &tree.order {
            let blk = &self.blocks[b];
            let round = tree.dominates(header, b);
            for &i in blk.phis.iter().chain(&blk.body) {
                if let Op::Extract(V::Inst(r), k) = self.insts[i as usize].op {
                    fields[r as usize] |= 1 << k.min(31);
                }
                if !round {
                    same[i as usize] = V::Inst(i) != lane;
                    continue;
                }
                if !self.same_in_every_round(i, &same) {
                    continue;
                }
                same[i as usize] = true;
                place[i as usize] = b;
                if self.reads_memory(i) {
                    if tree.dominates(b, latch) {
                        always.push(i);
                    } else {
                        left += 1;
                    }
                }
            }
        }
        let (mut lifted, mut scalars) = (0, 0);
        for read in always {
            let width = fields[read as usize].count_ones().max(1);
            if scalars + width > LIFTED {
                left += 1;
                continue;
            }
            let mut group = Vec::new();
            self.gather(read, &place, &mut group);
            for &i in &group {
                let from = std::mem::replace(&mut place[i as usize], NOWHERE);
                self.blocks[from].body.retain(|&x| x != i);
                self.blocks[before].body.push(i);
            }
            lifted += 1;
            scalars += width;
        }
        (lifted, left)
    }

    fn gather(&self, i: u32, place: &[usize], into: &mut Vec<u32>) {
        if place[i as usize] == NOWHERE || into.contains(&i) {
            return;
        }
        for_each_operand(&self.insts[i as usize].op, |v| {
            if let V::Inst(j) = v {
                self.gather(j, place, into);
            }
        });
        into.push(i);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::licm::Loop;
use super::more::Places;
use super::{Effect, Tree};
use crate::emit::bitcode::{Bin, Module, Op, Term, V, for_each_operand, pred, successors};

#[cfg(test)]
#[path = "own_lights_tests.rs"]
mod tests;

pub(crate) const OWN_SWITCHES: &[&str] = &["COROQ_OWN_LIGHTS"];

const FIRST_BIT_LOW: u64 = 32;
const ANY_LANE: i64 = 1;
const MOST_LIGHTS: u64 = 64;

type Why = &'static str;

const UNION: Why = "OWN-LIGHTS-NOT-UNION";
const ENTRY: Why = "OWN-LIGHTS-NOT-ENTRY";
const TURNS: Why = "OWN-LIGHTS-NOT-TURNS";
const LEFT: Why = "OWN-LIGHTS-NOT-LEFT";
const WAYS_OUT: Why = "OWN-LIGHTS-NOT-WAYS-OUT";
const COUNT: Why = "OWN-LIGHTS-NOT-COUNT";
const OWN: Why = "OWN-LIGHTS-NOT-OWN";
const STATE: Why = "OWN-LIGHTS-NOT-STATE";
const LANES: Why = "OWN-LIGHTS-NOT-LANES";
const WRITES: Why = "OWN-LIGHTS-NOT-WRITES";

thread_local! {
    static HELD_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    static TEST_OWN_LIGHTS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn without_own_lights<T>(f: impl FnOnce() -> T) -> T {
    crate::emit::held_while(&HELD_OFF, f)
}

pub(crate) fn own_lights_on() -> bool {
    if HELD_OFF.get() || crate::emit::was::held() {
        return false;
    }
    #[cfg(test)]
    if let Some(on) = TEST_OWN_LIGHTS.get() {
        return on;
    }
    static SET: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    let set = *SET.get_or_init(|| match std::env::var("COROQ_OWN_LIGHTS").as_deref().map(str::trim) {
        Ok("0") => Some(false),
        Ok("1") => Some(true),
        _ => None,
    });
    set.unwrap_or_else(|| crate::emit::host_vendor() == crate::emit::Vendor::Nvidia)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    By(u32),
    Branch,
}

struct Seen<'a> {
    tree: &'a Tree,
    loops: &'a [Loop],
    places: &'a Places,
    alike: &'a [bool],
    effects: &'a [Effect],
    uses: &'a [Vec<Use>],
}

struct Walk {
    asked: u32,
    own: V,
    header: usize,
    has_light: bool,
    reads: Vec<(u32, V)>,
    handles: Vec<u32>,
}

struct Turns<'a> {
    lp: &'a Loop,
    before: usize,
    header: usize,
    joins: usize,
    latch: usize,
    leaves: usize,
    without: usize,
    exit: usize,
    over: V,
}

impl Module {
    pub(super) fn own_lights(&mut self) -> bool {
        let Some(&union) = self.func_ids.get("dx.op.waveActiveBit.i32") else {
            return false;
        };
        let tree = self.dominator_tree();
        let asked: Vec<u32> = (tree.order.iter().flat_map(|&b| &self.blocks[b].body).copied())
            .filter(|&i| match &self.insts[i as usize].op {
                Op::Call(f, args) => *f == union && args.get(2).and_then(|&k| self.int_value(k)) == Some(ANY_LANE),
                _ => false,
            })
            .collect();
        if asked.is_empty() {
            return false;
        }
        let see = Seen {
            tree: &tree,
            loops: &self.natural_loops(&tree),
            places: &self.places(),
            alike: &self.wave_uniform_set_with(true),
            effects: &self.effects(),
            uses: &self.uses_in(&tree),
        };
        let mut walks = Vec::new();
        for i in asked {
            match self.own_walk(&see, i) {
                Ok(walk) => walks.push(walk),
                Err(why) => crate::emit::fired(why),
            }
        }
        if walks.is_empty() {
            return false;
        }
        let mut repl: Vec<Option<V>> = vec![None; self.insts.len()];
        let apart = self.bool(true);
        for walk in walks {
            repl[walk.asked as usize] = Some(walk.own);
            for (read, v) in walk.reads {
                repl[read as usize] = Some(v);
            }
            for handle in walk.handles {
                if let Op::Call(_, args) = &mut self.insts[handle as usize].op {
                    args[3] = apart;
                }
            }
            if let Some(Term::CondBr(_, t, f)) = self.blocks[walk.header].term {
                let c = self.bool(walk.has_light);
                self.blocks[walk.header].term = Some(Term::CondBr(c, t, f));
            }
        }
        self.rewrite_values(&repl);
        crate::emit::fired("OWN-LIGHTS");
        true
    }

    fn uses_in(&self, tree: &Tree) -> Vec<Vec<Use>> {
        let mut uses = vec![Vec::new(); self.insts.len()];
        for &b in &tree.order {
            let blk = &self.blocks[b];
            for &i in blk.phis.iter().chain(&blk.body) {
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(u) = v
                        && !uses[u as usize].contains(&Use::By(i))
                    {
                        uses[u as usize].push(Use::By(i));
                    }
                });
            }
            if let Some(Term::CondBr(V::Inst(c), ..)) = blk.term {
                uses[c as usize].push(Use::Branch);
            }
        }
        uses
    }

    fn arm(&self, phi: u32, from: usize) -> Option<V> {
        let Op::Phi(arms) = &self.insts[phi as usize].op else {
            return None;
        };
        arms.iter().find(|a| a.1 == from).map(|a| a.0)
    }

    fn nought(&self, v: V) -> bool {
        self.int_k(v) == Some((32, 0))
    }

    fn own_walk(&self, see: &Seen, asked: u32) -> Result<Walk, Why> {
        let at = see.places.block_of(asked);
        let Op::Call(_, args) = &self.insts[asked as usize].op else {
            return Err(UNION);
        };
        let own = args[1];
        if self.uniform_at(see.alike, see.places, own, at) {
            return Err(UNION);
        }
        let (mut left, mut none) = (None, None);
        for &u in &see.uses[asked as usize] {
            let Use::By(i) = u else { return Err(UNION) };
            match self.insts[i as usize].op {
                Op::Phi(_) if left.is_none() => left = Some(i),
                Op::Cmp(pred::EQ | pred::NE, a, b) if none.is_none() && (self.nought(a) || self.nought(b)) => none = Some(i),
                _ => return Err(UNION),
            }
        }
        let (Some(left), Some(none)) = (left, none) else {
            return Err(UNION);
        };
        let turns = self.turns_on_lights(see, at, left, none)?;
        if self.arm(left, turns.before) != Some(V::Inst(asked)) {
            return Err(LEFT);
        }
        let mut lights = vec![left];
        for &u in &see.uses[left as usize] {
            if let Use::By(i) = u
                && self.wave_rlf_arg(V::Inst(i)) == Some(V::Inst(left))
            {
                lights.push(i);
            }
        }
        let (light, guard) = self.lowest_light(see, &turns, left, &lights)?;
        let count = match guard {
            Some(guard) => Some(self.turn_count(see, &turns, guard).ok_or(COUNT)?),
            None => None,
        };
        let (has_light, skips) = self.own_light_test(see, &turns, light, own).ok_or(OWN)?;
        self.kept_without_light(see, &turns, skips, left, count)?;
        if count.is_some_and(|count| !self.goes_on_without_light(see, &turns, skips, count)) {
            return Err(COUNT);
        }
        let reads = self.lane_reads_of_lights(see, &turns, &lights)?;
        let handles = self.handles_by_light(see, &turns, &lights);
        Ok(Walk { asked, own, header: turns.header, has_light, reads, handles })
    }

    fn past_empty(&self, see: &Seen, mut from: usize, mut to: usize) -> (usize, usize) {
        while let Some(Term::Br(next)) = self.blocks[to].term
            && self.blocks[to].phis.is_empty()
            && self.blocks[to].body.is_empty()
            && see.tree.preds[to] == [from]
        {
            (from, to) = (to, next);
        }
        (from, to)
    }

    fn turns_on_lights<'a>(&self, see: &Seen<'a>, at: usize, left: u32, none: u32) -> Result<Turns<'a>, Why> {
        let Some(Term::CondBr(c, t, f)) = self.blocks[at].term else {
            return Err(ENTRY);
        };
        if c != V::Inst(none) || see.uses[none as usize] != [Use::Branch] || t == f {
            return Err(ENTRY);
        }
        let (exit, enter) = match self.insts[none as usize].op {
            Op::Cmp(pred::EQ, ..) => (t, f),
            _ => (f, t),
        };
        let header = see.places.block_of(left);
        let lp = see.loops.iter().find(|l| l.header == header).ok_or(TURNS)?;
        let (mut before, mut b) = (at, enter);
        while b != header {
            let plain = |&i: &u32| match self.class(see.effects, i) {
                Effect::Pure => true,
                Effect::Reads => !self.level_by_neighbours(i),
                Effect::Lanes | Effect::Writes => false,
            };
            let blk = &self.blocks[b];
            let Some(Term::Br(next)) = blk.term else {
                return Err(ENTRY);
            };
            if lp.inside[b] || see.tree.preds[b] != [before] || !blk.phis.is_empty() || !blk.body.iter().all(plain) {
                return Err(ENTRY);
            }
            (before, b) = (b, next);
        }
        let latch = match see.tree.preds[header][..] {
            [x, y] if x == before => y,
            [x, y] if y == before => x,
            _ => return Err(TURNS),
        };
        let mut joins = latch;
        while let ([from], true) = (&see.tree.preds[joins][..], matches!(self.blocks[joins].term, Some(Term::Br(_))))
            && self.past_empty(see, *from, joins) == (latch, header)
        {
            joins = *from;
        }
        let (without, exit) = self.past_empty(see, at, exit);
        if lp.inside[before] || !lp.inside[joins] || lp.inside[exit] {
            return Err(TURNS);
        }
        let Some(Term::CondBr(over, out, back)) = self.blocks[joins].term else {
            return Err(WAYS_OUT);
        };
        let (leaves, out) = self.past_empty(see, joins, out);
        if out != exit || self.past_empty(see, joins, back) != (latch, header) {
            return Err(WAYS_OUT);
        }
        for (b, _) in lp.inside.iter().enumerate().filter(|x| *x.1) {
            if b != joins && successors(self.blocks[b].term).iter().any(|&s| !lp.inside[s]) {
                return Err(WAYS_OUT);
            }
        }
        Ok(Turns { lp, before, header, joins, latch, leaves, without, exit, over })
    }

    fn lowest_light(&self, see: &Seen, turns: &Turns, left: u32, lights: &[u32]) -> Result<(V, Option<V>), Why> {
        let next = self.arm(left, turns.latch).ok_or(LEFT)?;
        let named = |v: V| matches!(v, V::Inst(i) if lights.contains(&i));
        let light = match self.op_of(next) {
            Some(&Op::Bin(Bin::Xor, a, b)) if named(a) => b,
            Some(&Op::Bin(Bin::Xor, a, b)) if named(b) => a,
            _ => return Err(LEFT),
        };
        if !self.lowest_bit(light, &named) {
            return Err(LEFT);
        }
        let last = |v: V| match self.op_of(v) {
            Some(&Op::Cmp(pred::EQ, a, b)) => {
                (named(a) && b == light) || (named(b) && a == light) || (a == next && self.nought(b)) || (b == next && self.nought(a))
            }
            _ => false,
        };
        let (over, guard) = match self.op_of(turns.over) {
            Some(&Op::Bin(Bin::Or, a, b)) if last(a) => (a, Some(b)),
            Some(&Op::Bin(Bin::Or, a, b)) if last(b) => (b, Some(a)),
            _ if last(turns.over) => (turns.over, None),
            _ => return Err(WAYS_OUT),
        };
        let only = |v: V, used: Use| matches!(v, V::Inst(i) if see.uses[i as usize] == [used]);
        let told = match turns.over {
            V::Inst(either) if over != turns.over => only(over, Use::By(either)),
            _ => true,
        };
        if !told || !only(turns.over, Use::Branch) {
            return Err(LEFT);
        }
        let known = |i: u32| lights.contains(&i) || V::Inst(i) == next || V::Inst(i) == over || self.first_bit(V::Inst(i), &named);
        for &l in lights {
            if see.uses[l as usize].iter().any(|&u| !matches!(u, Use::By(i) if known(i))) {
                return Err(LEFT);
            }
        }
        if let V::Inst(n) = next
            && see.uses[n as usize].iter().any(|&u| u != Use::By(left) && !matches!(u, Use::By(i) if V::Inst(i) == over))
        {
            return Err(LEFT);
        }
        Ok((light, guard))
    }

    fn first_bit(&self, v: V, named: &impl Fn(V) -> bool) -> bool {
        self.call_of(v).is_some_and(|(name, args)| {
            name == "dx.op.unaryBits.i32"
                && matches!(args, &[op, x] if self.int_k(op) == Some((32, FIRST_BIT_LOW)) && named(x))
        })
    }

    fn lowest_bit(&self, v: V, named: &impl Fn(V) -> bool) -> bool {
        let Some(&Op::Bin(Bin::Shl, one, by)) = self.op_of(v) else {
            return false;
        };
        let by = match self.op_of(by) {
            Some(&Op::Bin(Bin::And, a, m)) if self.int_k(m) == Some((32, 31)) => a,
            Some(&Op::Bin(Bin::And, m, a)) if self.int_k(m) == Some((32, 31)) => a,
            _ => by,
        };
        self.int_k(one) == Some((32, 1)) && self.first_bit(by, named)
    }

    fn turn_count(&self, see: &Seen, turns: &Turns, guard: V) -> Option<u32> {
        let Some(&Op::Cmp(pred::IUGE, more, most)) = self.op_of(guard) else {
            return None;
        };
        let (32, most @ MOST_LIGHTS..) = self.int_k(most)? else {
            return None;
        };
        let Some(&Op::Bin(Bin::Add, counted, one)) = self.op_of(more) else {
            return None;
        };
        if self.int_k(one) != Some((32, 1)) {
            return None;
        }
        let (mut count, mut chain, mut work) = (None, Vec::new(), vec![counted]);
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else {
                if self.int_k(v)?.1 + 1 < most {
                    return None;
                }
                continue;
            };
            if chain.contains(&i) {
                continue;
            }
            chain.push(i);
            let b = see.places.block_of(i);
            if !turns.lp.inside[b] {
                return None;
            }
            match &self.insts[i as usize].op {
                Op::Phi(_) if b == turns.header => {
                    if count.replace(i).is_some_and(|c| c != i) {
                        return None;
                    }
                }
                Op::Phi(arms) => work.extend(arms.iter().map(|a| a.0)),
                Op::Select(_, a, b) => work.extend([*a, *b]),
                _ => return None,
            }
        }
        let count = count?;
        if !self.nought(self.arm(count, turns.before)?) || self.arm(count, turns.latch)? != more {
            return None;
        }
        let V::Inst(m) = more else { return None };
        let inside = |u: &Use, own: &[u32]| matches!(u, Use::By(i) if own.contains(i) || V::Inst(*i) == guard);
        let closed = chain.iter().all(|&i| see.uses[i as usize].iter().all(|u| *u == Use::By(m) || inside(u, &chain)));
        (closed && see.uses[m as usize].iter().all(|u| inside(u, &[count]))).then_some(count)
    }

    fn goes_on_without_light(&self, see: &Seen, turns: &Turns, skips: usize, count: u32) -> bool {
        let Some(&Op::Bin(_, counted, _)) = self.arm(count, turns.latch).and_then(|more| self.op_of(more)) else {
            return false;
        };
        let counted = match counted {
            V::Inst(i) if see.places.block_of(i) == turns.joins => self.arm(i, skips),
            _ => Some(counted),
        };
        counted == Some(V::Inst(count))
    }

    fn own_light_test(&self, see: &Seen, turns: &Turns, light: V, own: V) -> Option<(bool, usize)> {
        let Some(Term::CondBr(c, t, f)) = self.blocks[turns.header].term else {
            return None;
        };
        let (from_t, to_t) = self.past_empty(see, turns.header, t);
        let (from_f, to_f) = self.past_empty(see, turns.header, f);
        let (has_light, skips) = match (to_t == turns.joins, to_f == turns.joins) {
            (false, true) => (true, from_f),
            (true, false) => (false, from_t),
            _ => return None,
        };
        let Some(&Op::Cmp(p, a, b)) = self.op_of(c) else {
            return None;
        };
        let bit = if self.nought(b) { a } else { b };
        if p != if has_light { pred::NE } else { pred::EQ } || !self.nought(a) && !self.nought(b) {
            return None;
        }
        match self.op_of(bit) {
            Some(&Op::Bin(Bin::And, a, b)) if (a, b) == (light, own) || (b, a) == (light, own) => Some((has_light, skips)),
            _ => None,
        }
    }

    fn kept_without_light(&self, see: &Seen, turns: &Turns, skips: usize, left: u32, count: Option<u32>) -> Result<(), Why> {
        let states: Vec<u32> =
            self.blocks[turns.header].phis.iter().copied().filter(|&q| q != left && Some(q) != count).collect();
        for &q in &states {
            let kept = match self.arm(q, turns.latch).ok_or(STATE)? {
                v if v == V::Inst(q) => true,
                V::Inst(n) => see.places.block_of(n) == turns.joins && self.arm(n, skips) == Some(V::Inst(q)),
                _ => false,
            };
            if !kept {
                return Err(STATE);
            }
        }
        for &e in &self.blocks[turns.exit].phis {
            let (Some(without), Some(after)) = (self.arm(e, turns.without), self.arm(e, turns.leaves)) else {
                return Err(STATE);
            };
            let start = match states.iter().find(|&&q| self.arm(q, turns.latch) == Some(after)) {
                Some(&q) => self.arm(q, turns.before),
                None => Some(after).filter(|&v| !matches!(v, V::Inst(i) if turns.lp.inside[see.places.block_of(i)])),
            };
            if start != Some(without) {
                return Err(STATE);
            }
        }
        for &b in &see.tree.order {
            if !turns.lp.inside[b] {
                continue;
            }
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                let leaves = |&u: &Use| match u {
                    Use::By(j) => {
                        let to = see.places.block_of(j);
                        !turns.lp.inside[to] && !(to == turns.exit && matches!(self.insts[j as usize].op, Op::Phi(_)))
                    }
                    Use::Branch => false,
                };
                if see.uses[i as usize].iter().any(leaves) {
                    return Err(STATE);
                }
            }
        }
        Ok(())
    }

    fn lane_reads_of_lights(&self, see: &Seen, turns: &Turns, lights: &[u32]) -> Result<Vec<(u32, V)>, Why> {
        let mut reads = Vec::new();
        for &b in see.tree.order.iter().filter(|&&b| turns.lp.inside[b]) {
            for &i in &self.blocks[b].body {
                match self.class(see.effects, i) {
                    Effect::Pure => {}
                    Effect::Reads if self.level_by_neighbours(i) => return Err(LANES),
                    Effect::Reads => {}
                    Effect::Lanes => match self.wave_rlf_arg(V::Inst(i)) {
                        Some(v) if lights.contains(&i) || self.uniform_at(see.alike, see.places, v, b) => reads.push((i, v)),
                        _ => return Err(LANES),
                    },
                    Effect::Writes => return Err(WRITES),
                }
            }
        }
        Ok(reads)
    }

    fn level_by_neighbours(&self, i: u32) -> bool {
        self.call_of(V::Inst(i)).is_some_and(|(name, _)| {
            let name = name.strip_prefix("dx.op.").unwrap_or(name);
            matches!(name.split('.').next(), Some("sample" | "sampleBias" | "sampleCmp" | "sampleCmpBias" | "calculateLOD"))
        })
    }

    fn handles_by_light(&self, see: &Seen, turns: &Turns, lights: &[u32]) -> Vec<u32> {
        let mut by_light = vec![false; self.insts.len()];
        for &l in lights {
            by_light[l as usize] = true;
        }
        let mut handles = Vec::new();
        for &b in see.tree.order.iter().filter(|&&b| turns.lp.inside[b]) {
            for &p in &self.blocks[b].phis {
                by_light[p as usize] = true;
            }
            for &i in &self.blocks[b].body {
                let mut found = by_light[i as usize];
                for_each_operand(&self.insts[i as usize].op, |v| found |= matches!(v, V::Inst(u) if by_light[u as usize]));
                by_light[i as usize] = found;
                let Some((name, args)) = self.call_of(V::Inst(i)) else {
                    continue;
                };
                let index = match name {
                    "dx.op.createHandleFromHeap" => args.get(1),
                    "dx.op.createHandleFromBinding" => args.get(2),
                    _ => None,
                };
                if let Some(&V::Inst(index)) = index
                    && by_light[index as usize]
                    && args.get(3).is_some_and(|&apart| self.int_k(apart) == Some((1, 0)))
                {
                    handles.push(i);
                }
            }
        }
        handles
    }
}

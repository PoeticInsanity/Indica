// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::pairs::{
    FLAT_THREAD_ID, GROUP_SPACE, THREAD_ID, THREAD_ID_IN_GROUP, WAVE_ACTIVE_BIT, WAVE_ACTIVE_OP, WAVE_ALL, WAVE_ALL_BIT_COUNT,
    WAVE_ANY, WAVE_BALLOT, WAVE_IS_FIRST_LANE, WAVE_LANE_INDEX, WAVE_PREFIX_BIT_COUNT, WAVE_PREFIX_OP, WAVE_READ_AT, idoms,
};
use super::{Attr, Bin, Module, Op, Term, V, for_each_operand, successors};

#[cfg(test)]
#[path = "meetings_tests.rs"]
mod tests;

const CONSOLE_WAVE: u32 = 64;
const SYNC_MODE: u32 = 1 | 8;
const LOADS: [i64; 3] = [66, 68, 139];
const UPDATE_COUNTER: i64 = 70;
const ATOMIC_BIN_OP: i64 = 78;
const ATOMIC_COMPARE_EXCHANGE: i64 = 79;
const RAY_QUERY: std::ops::RangeInclusive<i64> = 179..=215;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Meetings {
    pub syncs: usize,
    pub ends: Vec<usize>,
    pub apart: Vec<Apart>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Apart {
    pub block: usize,
    pub syncs: usize,
    pub from: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Count {
    Any,
    Is(usize),
    Apart,
}

impl Count {
    fn with(self, other: Count) -> Count {
        match (self, other) {
            (Count::Any, x) | (x, Count::Any) => x,
            (a, b) if a == b => a,
            _ => Count::Apart,
        }
    }
}

struct Waits {
    of: Vec<usize>,
    next: Vec<Vec<usize>>,
    ipdom: Vec<usize>,
}

struct Group<'m> {
    of: Vec<usize>,
    next: Vec<Vec<usize>>,
    spread: Spread<'m>,
}

#[derive(Clone, Copy)]
enum Why {
    Itself,
    From(u32),
    Path(usize),
}

struct Spread<'m> {
    m: &'m Module,
    threads: u32,
    rpo: Vec<usize>,
    preds: Vec<Vec<usize>>,
    ipdom: Vec<usize>,
    home: Vec<usize>,
    uses: Vec<Vec<u32>>,
    tests: Vec<Vec<usize>>,
    why: Vec<Option<Why>>,
    work: Vec<u32>,
    paths: Vec<Option<(u32, Vec<bool>)>>,
}

impl Module {
    pub(crate) fn meetings(&self, threads: u32) -> Meetings {
        let Some(Group { of, next, spread }) = self.group(threads) else { return Meetings::default() };
        let mut found = Meetings { syncs: of.iter().sum(), ..Default::default() };
        let waits = Waits::left(of, &next, &spread.rpo);
        for &b in &spread.rpo {
            let Some((c, on)) = &spread.paths[b] else { continue };
            let again: Vec<usize> = next[b].iter().copied().filter(|&x| waits.reached(x)).collect();
            let syncs = (0..on.len()).filter(|&x| on[x]).map(|x| waits.of[x]).sum();
            if let [on] = again[..] {
                found.ends.extend((!self.a_lane_goes_on(b, on, &spread.preds)).then_some(b));
            } else if again.len() > 1 && waits.after(b) == Count::Apart {
                found.apart.push(Apart { block: b, syncs, from: spread.source(*c) });
            }
        }
        found
    }

    pub(crate) fn even_syncs(&mut self, threads: u32) -> usize {
        let mut added = 0;
        for _ in 0..self.blocks.len() {
            let Some((from, to, syncs)) = self.uneven(threads) else { break };
            self.sync_between(from, to, syncs);
            added += syncs;
        }
        added
    }

    pub(crate) fn wait_to_the_end(&mut self, threads: u32) -> usize {
        if !self.meetings(threads).apart.is_empty() {
            return 0;
        }
        let mut held = 0;
        for _ in 0..self.blocks.len() {
            let Some((from, out, syncs)) = self.leaving(threads) else { break };
            self.wait_before_leaving(from, out, syncs);
            held += 1;
        }
        held
    }

    fn leaving(&self, threads: u32) -> Option<(usize, usize, usize)> {
        let Group { of, next, spread } = self.group(threads)?;
        let waits = Waits::left(of, &next, &spread.rpo);
        let mut inside = vec![false; next.len()];
        for &b in &spread.rpo {
            if spread.paths[b].is_some() && waits.next[b].len() > 1 && !self.voted(b) {
                waits.between(b).into_iter().for_each(|x| inside[x] = true);
            }
        }
        spread.rpo.iter().find_map(|&b| {
            spread.paths[b].as_ref()?;
            let &[x, y] = &next[b][..] else { return None };
            let (out, on) = match [x, y].map(|x| waits.reached(x)) {
                [false, true] => (x, y),
                [true, false] => (y, x),
                _ => return None,
            };
            if inside[b] || self.a_lane_goes_on(b, on, &spread.preds) || !self.only_ends(out) {
                return None;
            }
            match waits.until(on, next.len(), &mut vec![None; next.len()]) {
                Count::Is(syncs) => Some((b, out, syncs)),
                _ => None,
            }
        })
    }

    fn only_ends(&self, from: usize) -> bool {
        let mut seen = vec![false; self.blocks.len()];
        let mut stack = vec![from];
        while let Some(b) = stack.pop() {
            if std::mem::replace(&mut seen[b], true) {
                continue;
            }
            if self.blocks[b].body.iter().any(|&i| self.effect(i)) {
                return false;
            }
            stack.extend(successors(self.blocks[b].term).iter());
        }
        true
    }

    fn voted(&self, b: usize) -> bool {
        matches!(self.blocks[b].term, Some(Term::CondBr(V::Inst(c), ..))
            if matches!(self.dx_code(c), Some(WAVE_ANY | WAVE_ALL)) && self.blocks[b].body.contains(&c))
    }

    fn a_lane_goes_on(&self, b: usize, on: usize, preds: &[Vec<usize>]) -> bool {
        let (&[p], Some(Term::CondBr(c, t, _))) = (&preds[b][..], self.blocks[b].term) else { return false };
        let Some(Term::CondBr(V::Inst(vote), some, _)) = self.blocks[p].term else { return false };
        if some != b || !self.voted(p) || self.dx_code(vote) != Some(WAVE_ANY) {
            return false;
        }
        let Op::Call(_, args) = &self.insts[vote as usize].op else { return false };
        if t == on {
            return args[1] == c;
        }
        let V::Inst(i) = args[1] else { return false };
        let Op::Bin(Bin::Xor, x, one) = self.insts[i as usize].op else { return false };
        x == c && self.int_value(one).is_some_and(|k| k & 1 == 1)
    }

    fn wait_before_leaving(&mut self, b: usize, out: usize, syncs: usize) {
        let (Some((f, code)), Some(Term::CondBr(c, x, y))) = (self.a_sync(), self.blocks[b].term) else { return };
        let (go, wait) = (self.new_block(), self.new_block());
        let stays = if x == out {
            let one = self.bool(true);
            self.bin(b, Bin::Xor, c, one)
        } else {
            c
        };
        let (bit, any) = (self.type_of(c), self.i32(WAVE_ANY as u32));
        let vote = self.dx_func("waveAnyTrue", Attr::NoUnwind, bit, &[bit]);
        let some = self.call(b, V::Func(vote), vec![any, stays]);
        let mode = self.i32(SYNC_MODE);
        for _ in 0..syncs {
            self.call(wait, V::Func(f), vec![code, mode]);
        }
        self.terminate(b, Term::CondBr(some, go, wait));
        self.terminate(go, Term::CondBr(c, x, y));
        self.terminate(wait, Term::Br(out));
        for to in [x, y] {
            for p in self.blocks[to].phis.clone() {
                let Op::Phi(edges) = &mut self.insts[p as usize].op else { continue };
                let from: Vec<V> = edges.iter().filter(|e| e.1 == b).map(|e| e.0).collect();
                edges.iter_mut().filter(|e| e.1 == b).for_each(|e| e.1 = go);
                if to == out {
                    edges.extend(from.into_iter().map(|v| (v, wait)));
                }
            }
        }
    }

    fn a_sync(&self) -> Option<(u32, V)> {
        self.blocks.iter().flat_map(|b| &b.body).find_map(|&i| match &self.insts[i as usize].op {
            Op::Call(f, args) if self.group_sync(i) => Some((*f, args[0])),
            _ => None,
        })
    }

    fn uneven(&self, threads: u32) -> Option<(usize, usize, usize)> {
        let Group { of, next, spread } = self.group(threads)?;
        let rpo = &spread.rpo;
        let waits = Waits::left(of, &next, rpo);
        let fewer = |b: usize| {
            let &[x, y] = &waits.next[b][..] else { return None };
            let count = |to| waits.until(to, waits.ipdom[b], &mut vec![None; waits.next.len()]);
            match (count(x), count(y)) {
                (Count::Is(m), Count::Is(n)) if m != n => Some((b, if m < n { x } else { y }, m.abs_diff(n))),
                _ => None,
            }
        };
        rpo.iter().find_map(|&b| {
            let (_, on) = spread.paths[b].as_ref()?;
            let loops = |&x: &usize| on[x] && waits.of[x] != 0 && waits.turns(x, waits.ipdom[b]);
            if waits.after(b) != Count::Apart || rpo.iter().any(loops) {
                return None;
            }
            fewer(b).or_else(|| rpo.iter().rev().filter(|&&x| on[x]).find_map(|&x| fewer(x)))
        })
    }

    fn sync_between(&mut self, from: usize, to: usize, syncs: usize) {
        let (Some((f, code)), Some(Term::CondBr(c, x, y))) = (self.a_sync(), self.blocks[from].term) else { return };
        let between = self.new_block();
        let mode = self.i32(SYNC_MODE);
        for _ in 0..syncs {
            self.call(between, V::Func(f), vec![code, mode]);
        }
        self.terminate(between, Term::Br(to));
        for p in self.blocks[to].phis.clone() {
            if let Op::Phi(edges) = &mut self.insts[p as usize].op {
                edges.iter_mut().filter(|e| e.1 == from).for_each(|e| e.1 = between);
            }
        }
        let [x, y] = [x, y].map(|b| if b == to { between } else { b });
        self.terminate(from, Term::CondBr(c, x, y));
    }

    fn group(&self, threads: u32) -> Option<Group<'_>> {
        let (rpo, preds, _) = self.analyze();
        let mut of = vec![0usize; self.blocks.len()];
        for &b in &rpo {
            of[b] = self.blocks[b].body.iter().filter(|&&i| self.group_sync(i)).count();
        }
        if of.iter().all(|&k| k == 0) {
            return None;
        }
        let next = self.blocks.iter().map(|b| successors(b.term).to_vec()).collect();
        Some(Group { of, next, spread: self.spread(threads, rpo, preds) })
    }

    pub(super) fn varying(&self, threads: u32) -> Vec<bool> {
        let (rpo, preds, _) = self.analyze();
        self.spread(threads, rpo, preds).why.iter().map(Option::is_some).collect()
    }

    fn spread(&self, threads: u32, rpo: Vec<usize>, preds: Vec<Vec<usize>>) -> Spread<'_> {
        let (n, count) = (self.blocks.len(), self.insts.len());
        let next: Vec<Vec<usize>> = self.blocks.iter().map(|b| successors(b.term).to_vec()).collect();
        let back = backward(&next, &rpo, |b| next[b].is_empty());
        let mut s = Spread {
            m: self,
            threads,
            rpo,
            preds,
            ipdom: idoms(&back, n),
            home: vec![usize::MAX; count],
            uses: vec![Vec::new(); count],
            tests: vec![Vec::new(); count],
            why: vec![None; count],
            work: Vec::new(),
            paths: vec![None; n],
        };
        for b in s.rpo.clone() {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                s.home[i as usize] = b;
                if threads > CONSOLE_WAVE
                    && let Some(value) = self.halves_traded(&self.blocks[b].body, i)
                {
                    if let V::Inst(x) = value {
                        s.uses[x as usize].push(i);
                    }
                    continue;
                }
                let mut k = 0;
                for_each_operand(&self.insts[i as usize].op, |v| {
                    let lane = self.dx_code(i) == Some(WAVE_READ_AT) && k == 2;
                    k += 1;
                    if let V::Inst(x) = v
                        && !lane
                    {
                        s.uses[x as usize].push(i);
                    }
                });
            }
            if let Some(Term::CondBr(V::Inst(c), t, f)) = self.blocks[b].term
                && t != f
            {
                s.tests[c as usize].push(b);
            }
        }
        for b in s.rpo.clone() {
            for &i in &self.blocks[b].body {
                if s.of_a_lane(i) {
                    s.mark(i, Why::Itself);
                }
            }
        }
        while let Some(i) = s.work.pop() {
            for u in std::mem::take(&mut s.uses[i as usize]) {
                s.mark(u, Why::From(i));
            }
            for b in std::mem::take(&mut s.tests[i as usize]) {
                s.part(b, i);
            }
        }
        s
    }

    fn halves_traded(&self, body: &[u32], load: u32) -> Option<V> {
        let Op::Load(from) = self.insts[load as usize].op else { return None };
        let slot = self.place_of(from)?;
        let at = body.iter().position(|&i| i == load)?;
        let (to, value) = body[..at].iter().rev().find_map(|&i| match self.insts[i as usize].op {
            Op::Store(to, value) if self.space_of(to) == Some(GROUP_SPACE) => Some((to, value)),
            _ => None,
        })?;
        let parts = |v: V| match v {
            V::Inst(i) => match self.insts[i as usize].op {
                Op::Bin(op, a, b) => Some((op, a, b)),
                _ => None,
            },
            _ => None,
        };
        let (Bin::Add, own, half) = parts(self.place_of(to)?)? else { return None };
        if slot != own && !matches!(parts(slot), Some((Bin::Add, x, one)) if x == own && self.int_value(one) == Some(1)) {
            return None;
        }
        let is = |v: V, op: Bin, k: i64| parts(v).and_then(|(o, x, y)| (o == op && self.int_value(y) == Some(k)).then_some(x));
        let (Bin::Add, _, pair) = parts(own)? else { return None };
        let lane = is(is(pair, Bin::Shl, 1)?, Bin::LShr, 6)?;
        (is(is(half, Bin::LShr, 5)?, Bin::And, 63)? == lane).then_some(value)
    }

    pub(super) fn place_of(&self, ptr: V) -> Option<V> {
        let V::Inst(i) = ptr else { return None };
        match &self.insts[i as usize].op {
            Op::Gep(_, _, at) if self.space_of(ptr) == Some(GROUP_SPACE) => at.last().copied(),
            _ => None,
        }
    }

    fn group_sync(&self, i: u32) -> bool {
        self.dx_code(i) == Some(super::pairs::BARRIER) && self.barrier_waits(i)
    }
}

fn backward(next: &[Vec<usize>], rpo: &[usize], ends: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let n = next.len();
    let mut back: Vec<Vec<usize>> = vec![Vec::new(); n + 1];
    for &b in rpo {
        if ends(b) {
            back[n].push(b);
        }
        for &t in &next[b] {
            back[t].push(b);
        }
    }
    back
}

impl Waits {
    fn left(of: Vec<usize>, next: &[Vec<usize>], rpo: &[usize]) -> Self {
        let mut on: Vec<bool> = of.iter().map(|&k| k != 0).collect();
        let mut more = true;
        while std::mem::take(&mut more) {
            for &b in rpo.iter().rev() {
                if !on[b] && next[b].iter().any(|&t| on[t]) {
                    on[b] = true;
                    more = true;
                }
            }
        }
        let live: Vec<usize> = rpo.iter().copied().filter(|&b| on[b]).collect();
        let left: Vec<Vec<usize>> = (0..next.len())
            .map(|b| if on[b] { next[b].iter().copied().filter(|&t| on[t]).collect() } else { Vec::new() })
            .collect();
        let back = backward(&left, &live, |b| left[b].is_empty() || left[b].len() < next[b].len());
        let ipdom = idoms(&back, next.len());
        Self { of, next: left, ipdom }
    }

    fn reached(&self, b: usize) -> bool {
        self.of[b] != 0 || !self.next[b].is_empty()
    }

    fn after(&self, b: usize) -> Count {
        let stop = self.ipdom[b];
        let mut seen = vec![None; self.next.len()];
        self.next[b].iter().fold(Count::Any, |k, &t| k.with(self.until(t, stop, &mut seen)))
    }

    fn until(&self, b: usize, stop: usize, seen: &mut Vec<Option<Count>>) -> Count {
        if b == stop {
            return Count::Is(0);
        }
        if let Some(k) = seen[b] {
            return k;
        }
        seen[b] = Some(Count::Any);
        if self.of[b] != 0 && self.turns(b, stop) {
            seen[b] = Some(Count::Apart);
            return Count::Apart;
        }
        let rest = match &self.next[b][..] {
            [] => Count::Is(0),
            next => next.iter().fold(Count::Any, |k, &t| k.with(self.until(t, stop, seen))),
        };
        let k = match rest {
            Count::Is(k) => Count::Is(k + self.of[b]),
            other => other,
        };
        seen[b] = Some(k);
        k
    }

    fn between(&self, b: usize) -> Vec<usize> {
        let stop = self.ipdom[b];
        let mut on = vec![false; self.next.len()];
        let (mut found, mut stack) = (Vec::new(), self.next[b].clone());
        while let Some(x) = stack.pop() {
            if x != stop && !std::mem::replace(&mut on[x], true) {
                found.push(x);
                stack.extend(self.next[x].iter().copied());
            }
        }
        found
    }

    fn turns(&self, b: usize, stop: usize) -> bool {
        let mut on = vec![false; self.next.len()];
        let mut stack = self.next[b].clone();
        while let Some(x) = stack.pop() {
            if x == b {
                return true;
            }
            if x != stop && !std::mem::replace(&mut on[x], true) {
                stack.extend(self.next[x].iter().copied());
            }
        }
        false
    }
}

impl Spread<'_> {
    fn of_a_lane(&self, i: u32) -> bool {
        match (self.m.dx_code(i), &self.m.insts[i as usize].op) {
            (
                Some(
                    THREAD_ID | THREAD_ID_IN_GROUP | FLAT_THREAD_ID | WAVE_IS_FIRST_LANE | WAVE_LANE_INDEX | WAVE_PREFIX_OP
                    | WAVE_PREFIX_BIT_COUNT | UPDATE_COUNTER | ATOMIC_BIN_OP | ATOMIC_COMPARE_EXCHANGE,
                ),
                _,
            ) => true,
            (Some(code), Op::Call(_, args)) if LOADS.contains(&code) => !self.m.read_only(args[1]),
            (Some(code), _) => RAY_QUERY.contains(&code),
            (None, Op::AtomicRmw(..) | Op::CmpXchg(..)) => true,
            (None, &Op::Load(p)) => self.m.space_of(p) != Some(GROUP_SPACE),
            _ => false,
        }
    }

    fn one_console_wave(&self, i: u32) -> bool {
        let Op::Bin(Bin::LShr, V::Inst(x), k) = self.m.insts[i as usize].op else { return false };
        let lane = |v: V| matches!(v, V::Inst(x) if self.m.dx_code(x) == Some(WAVE_LANE_INDEX));
        let in_group = match self.m.insts[x as usize].op {
            Op::Bin(Bin::Add, a, b) => lane(a) || lane(b),
            _ => self.m.dx_code(x) == Some(FLAT_THREAD_ID),
        };
        in_group && self.m.int_value(k).is_some_and(|k| (0..32).contains(&k) && self.threads <= 1 << k)
    }

    fn mark(&mut self, i: u32, why: Why) {
        if self.why[i as usize].is_none() && !self.one_console_wave(i) {
            self.why[i as usize] = Some(why);
            self.work.push(i);
        }
    }

    fn part(&mut self, b: usize, by: u32) {
        if self.paths[b].is_some() {
            return;
        }
        let m = self.m;
        let stop = self.ipdom[b];
        let mut on = vec![false; m.blocks.len()];
        let mut stack: Vec<usize> = successors(m.blocks[b].term).to_vec();
        while let Some(x) = stack.pop() {
            if x != stop && !on[x] {
                on[x] = true;
                stack.extend(successors(m.blocks[x].term).iter().copied());
            }
        }
        self.paths[b] = Some((by, on.clone()));
        let turns = on[b];
        for x in self.joins(b, &on) {
            for &i in &m.blocks[x].phis {
                let Op::Phi(edges) = &m.insts[i as usize].op else { continue };
                let mut values = edges.iter().filter(|&&(_, p)| p == b || on[p]).map(|&(v, _)| v);
                let first = values.next();
                if values.any(|v| Some(v) != first) {
                    self.mark(i, Why::Path(b));
                }
            }
        }
        for x in (0..on.len()).filter(|&x| on[x]) {
            for &i in &m.blocks[x].body {
                if matches!(m.dx_code(i), Some(WAVE_BALLOT | WAVE_ACTIVE_OP | WAVE_ACTIVE_BIT | WAVE_ALL_BIT_COUNT)) {
                    self.mark(i, Why::Path(b));
                }
            }
            if !turns {
                continue;
            }
            for &i in m.blocks[x].phis.iter().chain(&m.blocks[x].body) {
                let outside: Vec<u32> = self.uses[i as usize].iter().copied().filter(|&u| !on[self.home[u as usize]]).collect();
                for u in outside {
                    self.mark(u, Why::Path(b));
                }
                let tested: Vec<usize> = self.tests[i as usize].iter().copied().filter(|&t| !on[t]).collect();
                for t in tested {
                    self.part(t, i);
                }
            }
        }
    }

    fn joins(&self, b: usize, on: &[bool]) -> Vec<usize> {
        let within: Vec<usize> = self.rpo.iter().copied().filter(|&x| on[x] || x == self.ipdom[b]).collect();
        let mut way: Vec<Option<usize>> = vec![None; on.len()];
        let come = |x: usize, way: &[Option<usize>]| {
            let mut ways = self.preds[x].iter().filter_map(|&p| if p == b { Some(x) } else { way[p].filter(|_| on[p]) });
            let first = ways.next();
            (first, ways.any(|w| Some(w) != first))
        };
        for _ in 0..=within.len() {
            let mut more = false;
            for &x in &within {
                let (first, meet) = come(x, &way);
                let new = if meet { Some(x) } else { first };
                more |= std::mem::replace(&mut way[x], new) != new;
            }
            if !more {
                return within.into_iter().filter(|&x| come(x, &way).1).collect();
            }
        }
        within
    }

    fn source(&self, mut i: u32) -> String {
        for _ in 0..self.why.len() {
            let next = match self.why[i as usize] {
                _ if matches!(self.m.dx_code(i), Some(WAVE_IS_FIRST_LANE..=WAVE_PREFIX_OP)) => None,
                Some(Why::From(x)) => Some(x),
                Some(Why::Path(b)) => self.paths[b].as_ref().map(|p| p.0),
                Some(Why::Itself) | None => None,
            };
            let Some(next) = next else { break };
            i = next;
        }
        let what = match &self.m.insts[i as usize].op {
            Op::Call(f, _) => self.m.funcs[*f as usize].name.clone(),
            op => format!("{op:?}"),
        };
        format!("{what} in block {}", self.home[i as usize])
    }
}

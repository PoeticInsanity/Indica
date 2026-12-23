// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};

use super::pairs::{BARRIER, GROUP_SPACE};
use super::{Module, Op, Rmw, V, for_each_operand, successors};

#[cfg(test)]
#[path = "halves_tests.rs"]
mod tests;

const LANE: u8 = 1;
const GROUP: u8 = 2;
const MEMORY: u8 = 4;
const EXCHANGE: i64 = 8;
const GROUP_ATOMICS: i64 = 100;
const COUNTERS: i64 = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Read,
    Write,
    Both,
}

type Sum = (Vec<u32>, i64);

struct Access {
    block: usize,
    at: usize,
    name: &'static str,
    what: Use,
    joins: Option<i64>,
    view: u32,
    place: Vec<Sum>,
    from: u8,
}

struct Numbers<'m> {
    m: &'m Module,
    of: HashMap<u32, u32>,
    known: HashMap<Vec<u64>, u32>,
    from: Vec<u8>,
}

impl Numbers<'_> {
    fn fresh(&mut self, key: Vec<u64>, from: u8) -> u32 {
        let next = self.from.len() as u32;
        match self.known.entry(key) {
            std::collections::hash_map::Entry::Occupied(n) => *n.get(),
            std::collections::hash_map::Entry::Vacant(n) => {
                n.insert(next);
                self.from.push(from);
                next
            }
        }
    }

    fn number(&mut self, v: V) -> u32 {
        let i = match v {
            V::Const(c) => return self.fresh(vec![0, u64::from(c)], 0),
            V::Global(g) => return self.fresh(vec![1, u64::from(g)], 0),
            V::Func(f) => return self.fresh(vec![2, u64::from(f)], 0),
            V::Inst(i) => i,
        };
        if let Some(&n) = self.of.get(&i) {
            return n;
        }
        let op = &self.m.insts[i as usize].op;
        let code = self.m.dx_code(i);
        let own = match code {
            Some(93 | 95 | 96) => LANE,
            Some(94) => GROUP,
            Some(110 | 111 | 121 | 136) => LANE,
            Some(66 | 68 | 139 | 70 | 78 | 79) => MEMORY,
            _ => 0,
        };
        let alone = match op {
            Op::Phi(_) | Op::Load(_) | Op::AtomicRmw(..) | Op::CmpXchg(..) | Op::Store(..) => true,
            Op::Call(_, args) => match code {
                Some(66 | 68 | 139) => !self.m.read_only(args[1]),
                Some(70 | 78 | 79) => true,
                None => true,
                _ => false,
            },
            _ => false,
        };
        if matches!(op, Op::Phi(_)) {
            let n = self.fresh(vec![3, u64::from(i)], 0);
            self.of.insert(i, n);
            let mut from = 0;
            let mut values = Vec::new();
            for_each_operand(op, |v| values.push(v));
            for v in values {
                let k = self.number(v);
                from |= self.from[k as usize];
            }
            self.from[n as usize] |= from;
            return n;
        }
        let mut key = vec![4, std::mem::discriminant(op).hash_of(), code.unwrap_or(-1) as u64];
        match op {
            Op::Bin(b, ..) => key.push(*b as u64),
            Op::Cast(c, _) => key.push(*c as u64),
            Op::Cmp(p, ..) => key.push(u64::from(*p)),
            Op::Extract(_, k) => key.push(u64::from(*k)),
            Op::Call(f, _) => key.push(u64::from(*f)),
            _ => {}
        }
        if alone {
            key.push(u64::from(i) | 1 << 40);
        }
        let mut values = Vec::new();
        for_each_operand(op, |v| values.push(v));
        let mut from = own;
        for v in values {
            let k = self.number(v);
            from |= self.from[k as usize];
            key.push(u64::from(k));
        }
        if matches!(op, Op::Load(_) | Op::AtomicRmw(..) | Op::CmpXchg(..)) {
            from |= MEMORY;
        }
        let n = self.fresh(key, from);
        self.of.insert(i, n);
        n
    }

    fn split(&mut self, v: V) -> Sum {
        if let Some(k) = self.m.int_value(v) {
            return (Vec::new(), k);
        }
        if let V::Inst(i) = v
            && let Op::Bin(op, a, b) = self.m.insts[i as usize].op
        {
            let known = self.m.int_value(a).is_some() || self.m.int_value(b).is_some();
            if matches!(op, super::Bin::Add) || matches!(op, super::Bin::Or) && known {
                let ((mut parts, j), (more, k)) = (self.split(a), self.split(b));
                parts.extend(more);
                parts.sort_unstable();
                return (parts, j.wrapping_add(k));
            }
        }
        (vec![self.number(v)], 0)
    }
}

trait HashOf {
    fn hash_of(&self) -> u64;
}

impl<T: std::hash::Hash> HashOf for T {
    fn hash_of(&self) -> u64 {
        use std::hash::Hasher;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut h);
        h.finish()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Halves {
    pub told: Vec<String>,
    pub two_views: usize,
}

struct Reach {
    from: (usize, usize),
    until: usize,
    heads: Vec<bool>,
}

impl Reach {
    fn has(&self, to: &Access, first: &[usize]) -> bool {
        let later = to.block == self.from.0 && to.at > self.from.1 && to.at < self.until;
        later || self.heads[to.block] && to.at < first[to.block]
    }
}

impl Module {
    pub(crate) fn halves(&self, one_wave: bool, lds: u32) -> Halves {
        let (rpo, _, _) = self.analyze();
        let mut numbers = Numbers { m: self, of: HashMap::new(), known: HashMap::new(), from: Vec::new() };
        let mut found: Vec<Access> = Vec::new();
        for &b in &rpo {
            for (at, &i) in self.blocks[b].body.iter().enumerate() {
                let group = |p: V| match p {
                    V::Inst(g) if self.space_of(p) == Some(GROUP_SPACE) => match &self.insts[g as usize].op {
                        Op::Gep(_, base, to) => Some((*base, &to[..])),
                        _ => None,
                    },
                    _ => None,
                };
                let (name, what, view, place) = match (self.dx_code(i), &self.insts[i as usize].op) {
                    (Some(66), Op::Call(_, args)) => ("texture read", Use::Read, args[1], &args[3..6]),
                    (Some(68), Op::Call(_, args)) => ("buffer read", Use::Read, args[1], &args[2..4]),
                    (Some(139), Op::Call(_, args)) => ("raw read", Use::Read, args[1], &args[2..4]),
                    (Some(67), Op::Call(_, args)) => ("texture write", Use::Write, args[1], &args[2..5]),
                    (Some(69), Op::Call(_, args)) => ("buffer write", Use::Write, args[1], &args[2..4]),
                    (Some(140), Op::Call(_, args)) => ("raw write", Use::Write, args[1], &args[2..4]),
                    (Some(78), Op::Call(_, args)) => ("atomic", Use::Both, args[1], &args[3..6]),
                    (Some(79), Op::Call(_, args)) => ("exchange", Use::Both, args[1], &args[2..5]),
                    (Some(70), Op::Call(_, args)) => ("counter", Use::Both, args[1], &args[0..0]),
                    (None, op) => {
                        let (name, what, p) = match *op {
                            Op::Load(p) => ("group read", Use::Read, p),
                            Op::Store(p, _) => ("group write", Use::Write, p),
                            Op::AtomicRmw(_, p, _) | Op::CmpXchg(p, ..) => ("group atomic", Use::Both, p),
                            _ => continue,
                        };
                        let Some((base, to)) = group(p) else { continue };
                        (name, what, base, to)
                    }
                    _ => continue,
                };
                if name.ends_with("read") && !name.starts_with("group") && self.read_only(view) {
                    continue;
                }
                let view = match view {
                    V::Inst(h) => match &self.insts[h as usize].op {
                        Op::Call(_, a) if self.dx_code(h) == Some(216) => numbers.number(a[1]),
                        _ => numbers.number(view),
                    },
                    v => numbers.number(v),
                };
                let place: Vec<Sum> = place.iter().map(|&v| numbers.split(v)).collect();
                if name.starts_with("group") && place.last().is_some_and(|p| p.1 >= i64::from(lds)) {
                    continue;
                }
                let from = place.iter().flat_map(|p| &p.0).fold(0, |f, &p| f | numbers.from[p as usize]);
                let joins = match (self.dx_code(i), &self.insts[i as usize].op) {
                    (Some(78), Op::Call(_, args)) => self.int_value(args[2]).filter(|&k| k != EXCHANGE),
                    (Some(70), _) => Some(COUNTERS),
                    (None, Op::AtomicRmw(op, ..)) if *op != Rmw::Xchg => Some(GROUP_ATOMICS + *op as i64),
                    _ => None,
                };
                found.push(Access { block: b, at, name, what, joins, view, place, from });
            }
        }
        let first: Vec<usize> = (0..self.blocks.len()).map(|b| self.sync_after(b, 0, one_wave)).collect();
        let reach: Vec<Reach> = found.iter().map(|a| self.unsynced(a, &first, one_wave)).collect();
        let mut lines: BTreeMap<String, usize> = BTreeMap::new();
        let mut two_views = 0;
        for (i, a) in found.iter().zip(&reach).enumerate() {
            for b in found.iter().zip(&reach).skip(i) {
                let ((r, from_r), (w, from_w)) = if b.0.what == Use::Read { (b, a) } else { (a, b) };
                if w.what == Use::Read || r.joins.is_some() && r.joins == w.joins {
                    continue;
                }
                let (after, before) = (from_w.has(r, &first), from_r.has(w, &first));
                if !after && !before {
                    continue;
                }
                if r.view != w.view {
                    two_views += 1;
                    continue;
                }
                let same = r.place == w.place;
                let near = !same && r.place.iter().zip(&w.place).all(|(x, y)| x.0 == y.0);
                let from = |f: u8| {
                    let all = [(LANE, "lane"), (GROUP, "group"), (MEMORY, "memory")];
                    let parts: Vec<&str> = all.iter().filter(|p| f & p.0 != 0).map(|p| p.1).collect();
                    if parts.is_empty() { "one place".to_owned() } else { parts.join("+") }
                };
                let line = format!(
                    "{}, {} {} {} ({} / {})",
                    match (r.what, after, before) {
                        (Use::Read, true, true) => "read after write and before",
                        (Use::Read, true, _) => "read after write",
                        (Use::Read, ..) => "write after read",
                        _ => "write after write",
                    },
                    r.name,
                    w.name,
                    if same { "same place" } else if near { "a constant apart" } else { "elsewhere" },
                    from(r.from),
                    from(w.from),
                );
                *lines.entry(line).or_default() += 1;
            }
        }
        Halves { told: lines.into_iter().map(|(l, n)| format!("{n} x {l}")).collect(), two_views }
    }

    fn sync_after(&self, b: usize, start: usize, any: bool) -> usize {
        let body = self.blocks[b].body.iter().enumerate().skip(start);
        let mut syncs = body.filter(|&(_, &i)| self.dx_code(i) == Some(BARRIER) && (any || self.barrier_waits(i)));
        syncs.next().map_or(usize::MAX, |(at, _)| at)
    }

    fn unsynced(&self, a: &Access, first: &[usize], any: bool) -> Reach {
        let until = self.sync_after(a.block, a.at + 1, any);
        let mut heads = vec![false; self.blocks.len()];
        let mut work = if until == usize::MAX { vec![a.block] } else { Vec::new() };
        while let Some(b) = work.pop() {
            for &t in successors(self.blocks[b].term).iter() {
                if !std::mem::replace(&mut heads[t], true) && first[t] == usize::MAX {
                    work.push(t);
                }
            }
        }
        Reach { from: (a.block, a.at), until, heads }
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::opt::{Effect, effect};
use super::{Bin, Module, Op, Term, V, for_each_operand, map_operands, successors};

#[cfg(feature = "test-kernels")]
mod alone;
#[cfg(feature = "test-kernels")]
mod bare;
mod exchanges;
mod lanes;
mod votes;
mod weights;

#[cfg(feature = "test-kernels")]
pub(crate) use bare::Plan;
pub(crate) use exchanges::{Exchanges, Rule};
pub(crate) use lanes::{LaneRead, Lanes, Who};
pub(crate) use weights::Ordinary;

pub(crate) mod code {
    pub const LOAD_INPUT: i64 = 4;
    pub const STORE_OUTPUT: i64 = 5;
    pub const MULTIPLY_ADD: i64 = 46;
    pub const COUNT_BITS: i64 = 31;
    pub const THREAD_ID: i64 = 93;
    pub const GROUP_ID: i64 = 94;
    pub const THREAD_IN_GROUP: i64 = 95;
    pub const FLAT_THREAD: i64 = 96;
    pub const BARRIER: i64 = 80;
    pub const DISCARD: i64 = 82;
    pub const HALF_TO_FLOAT: i64 = 131;
    pub const LANE_COUNT: i64 = 112;
    pub const BALLOT: i64 = 116;
    pub const READ_LANE_AT: i64 = 117;
    pub const READ_LANE_FIRST: i64 = 118;
    pub const READ_QUAD_AT: i64 = 122;
    pub const VERTEX_VALUE: i64 = 137;
    pub const MESH_COUNTS: i64 = 168;
    pub const MESH_INDICES: i64 = 169;
    pub const MESH_VERTEX: i64 = 171;
    pub const MESH_PRIMITIVE: i64 = 172;
    pub const HANDLE_FROM_BINDING: i64 = 217;
    pub const HANDLE_FROM_HEAP: i64 = 218;
}

const WAVE: std::ops::RangeInclusive<i64> = 110..=123;
const GROUP_MEMORY: u32 = 3;

pub(crate) struct Graph {
    rpo: Vec<usize>,
    order: Vec<usize>,
    preds: Vec<Vec<usize>>,
    idom: Vec<usize>,
    ipdom: Vec<usize>,
}

impl Graph {
    fn dominates(&self, a: usize, mut b: usize) -> bool {
        loop {
            if a == b {
                return true;
            }
            if b == 0 || self.idom[b] == usize::MAX {
                return false;
            }
            b = self.idom[b];
        }
    }

    fn follows(&self, b: usize, mut from: usize) -> bool {
        while from + 1 < self.ipdom.len() && from != b {
            from = self.ipdom[from];
        }
        from == b
    }
}

impl Module {
    pub(crate) fn op_code(&self, i: u32) -> Option<i64> {
        match &self.insts[i as usize].op {
            Op::Call(f, args) if self.funcs[*f as usize].name.starts_with("dx.op.") => {
                args.first().and_then(|&a| self.int_value(a))
            }
            _ => None,
        }
    }

    pub(crate) fn op_args(&self, i: u32) -> Vec<V> {
        match &self.insts[i as usize].op {
            Op::Call(_, args) => args.clone(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn blocks_in_order(&self) -> Vec<usize> {
        self.analyze().0
    }

    pub(crate) fn take_body(&mut self, block: usize) -> Vec<u32> {
        std::mem::take(&mut self.blocks[block].body)
    }

    pub(crate) fn put_back(&mut self, block: usize, i: u32) {
        self.blocks[block].body.push(i);
    }

    pub(crate) fn writes_memory(&self) -> bool {
        self.analyze().0.iter().flat_map(|&b| &self.blocks[b].body).any(|&i| match &self.insts[i as usize].op {
            Op::Store(p, _) | Op::AtomicRmw(_, p, _) | Op::CmpXchg(p, ..) => !self.in_group_memory(*p),
            Op::Call(f, _) => {
                effect(&self.funcs[*f as usize]) == Effect::Writes
                    && !matches!(
                        self.op_code(i),
                        Some(code::BARRIER | code::MESH_COUNTS | code::MESH_INDICES | code::MESH_VERTEX | code::MESH_PRIMITIVE)
                    )
            }
            _ => false,
        })
    }

    pub(crate) fn has_group_memory(&self) -> bool {
        self.globals.iter().any(|g| g.space == GROUP_MEMORY)
    }

    pub(crate) fn first_wave_op(&self) -> Option<i64> {
        self.analyze()
            .0
            .iter()
            .flat_map(|&b| &self.blocks[b].body)
            .filter_map(|&i| self.op_code(i))
            .find(|c| WAVE.contains(c))
    }

    pub(crate) fn replace_values(&mut self, with: &HashMap<u32, V>) {
        if with.is_empty() {
            return;
        }
        let settle = |mut v: V| {
            for _ in 0..=with.len() {
                let V::Inst(i) = v else { break };
                match with.get(&i) {
                    Some(&w) => v = w,
                    None => break,
                }
            }
            v
        };
        for inst in &mut self.insts {
            map_operands(&mut inst.op, |v| *v = settle(*v));
        }
        for blk in &mut self.blocks {
            if let Some(Term::CondBr(c, ..)) = &mut blk.term {
                *c = settle(*c);
            }
            blk.phis.retain(|i| !with.contains_key(i));
            blk.body.retain(|i| !with.contains_key(i));
        }
    }

    #[cfg(feature = "test-kernels")]
    pub(crate) fn keep_all_exact(&mut self) {
        self.exact_fp = (0..self.insts.len() as u32).collect();
    }

    pub(crate) fn copied(&mut self, body: &[usize]) -> Vec<(usize, usize)> {
        let blocks: Vec<(usize, usize)> = body.iter().map(|&b| (b, self.new_block())).collect();
        let block: HashMap<usize, usize> = blocks.iter().copied().collect();
        let mut again: HashMap<u32, u32> = HashMap::new();
        for &(b, _) in &blocks {
            for i in self.blocks[b].phis.iter().chain(&self.blocks[b].body).copied().collect::<Vec<_>>() {
                again.insert(i, self.insts.len() as u32);
                self.insts.push(self.insts[i as usize].clone());
            }
        }
        let value = |v: V| match v {
            V::Inst(i) => V::Inst(again.get(&i).copied().unwrap_or(i)),
            v => v,
        };
        for &n in again.values() {
            let op = &mut self.insts[n as usize].op;
            map_operands(op, |v| *v = value(*v));
            if let Op::Phi(incoming) = op {
                incoming.iter_mut().for_each(|x| x.1 = block[&x.1]);
            }
        }
        for &(from, to) in &blocks {
            let mut copy = self.blocks[from].clone();
            copy.phis.iter_mut().chain(&mut copy.body).for_each(|i| *i = again[i]);
            copy.term = copy.term.map(|t| match t {
                Term::Br(b) => Term::Br(block[&b]),
                Term::CondBr(c, t, f) => Term::CondBr(value(c), block[&t], block[&f]),
                Term::Ret => Term::Ret,
            });
            self.blocks[to] = copy;
        }
        for kept in [&mut self.exact_fp, &mut self.loop_guards, &mut self.round_limits] {
            let more: Vec<u32> = kept.iter().filter_map(|i| again.get(i).copied()).collect();
            kept.extend(more);
        }
        blocks
    }

    pub(crate) fn twin(&self, copies: &[(usize, usize)], block: usize, i: u32) -> Option<u32> {
        let &(_, again) = copies.iter().find(|c| c.0 == block)?;
        let of = |b: usize| self.blocks[b].phis.iter().chain(&self.blocks[b].body).copied();
        of(block).zip(of(again)).find(|x| x.0 == i).map(|x| x.1)
    }

    pub(crate) fn twins(&self, copies: &[(usize, usize)], block: usize) -> Vec<(u32, u32)> {
        let phis = |b: usize| self.blocks[b].phis.iter().copied();
        copies.iter().find(|c| c.0 == block).map(|&(_, again)| phis(block).zip(phis(again)).collect()).unwrap_or_default()
    }

    pub(crate) fn forget_the_dropped(&mut self) {
        let mut placed = vec![false; self.insts.len()];
        for blk in &self.blocks {
            blk.phis.iter().chain(&blk.body).for_each(|&i| placed[i as usize] = true);
        }
        let (word, zero) = (self.int(32), self.i32(0));
        for (inst, _) in self.insts.iter_mut().zip(placed).filter(|x| !x.1) {
            (inst.ty, inst.op) = (word, Op::Bin(Bin::Or, zero, zero));
        }
    }

    pub(crate) fn drop_unneeded(&mut self) {
        let g = self.graph();
        let end = self.blocks.len();
        let mut home = vec![end; self.insts.len()];
        let mut deciders: Vec<Vec<usize>> = vec![Vec::new(); end];
        let mut work: Vec<u32> = Vec::new();
        for &b in &g.rpo {
            let blk = &self.blocks[b];
            blk.phis.iter().chain(&blk.body).for_each(|&i| home[i as usize] = b);
            work.extend(blk.body.iter().filter(|&&i| self.leaves_a_trace(i)));
            match blk.term {
                Some(Term::CondBr(V::Inst(c), t, f)) if t == f => work.push(c),
                Some(Term::CondBr(_, t, f)) => {
                    for mut x in [t, f] {
                        while x != g.ipdom[b] && x != end {
                            deciders[x].push(b);
                            x = g.ipdom[x];
                        }
                    }
                }
                _ => {}
            }
        }
        let mut needed = vec![false; self.insts.len()];
        let (mut reached, mut decided) = (vec![false; end], vec![false; end]);
        let mut places: Vec<usize> = Vec::new();
        loop {
            let deciding = |b: usize| matches!(self.blocks[b].term, Some(Term::CondBr(_, t, f)) if t != f);
            let mut decide = |b: usize, work: &mut Vec<u32>, places: &mut Vec<usize>| {
                if deciding(b) && !std::mem::replace(&mut decided[b], true) {
                    if let Some(Term::CondBr(V::Inst(c), ..)) = self.blocks[b].term {
                        work.push(c);
                    }
                    places.push(b);
                }
            };
            if let Some(i) = work.pop() {
                if std::mem::replace(&mut needed[i as usize], true) {
                    continue;
                }
                places.push(home[i as usize]);
                if let Op::Phi(incoming) = &self.insts[i as usize].op {
                    for &(_, from) in incoming {
                        places.push(from);
                        decide(from, &mut work, &mut places);
                    }
                }
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(o) = v {
                        work.push(o);
                    }
                });
            } else if let Some(b) = places.pop() {
                if b != end && !std::mem::replace(&mut reached[b], true) {
                    for &h in &deciders[b] {
                        decide(h, &mut work, &mut places);
                    }
                }
            } else {
                break;
            }
        }
        for &b in &g.rpo {
            if matches!(self.blocks[b].term, Some(Term::CondBr(_, t, f)) if t != f) && !decided[b] {
                self.blocks[b].term = Some(if g.ipdom[b] == end { Term::Ret } else { Term::Br(g.ipdom[b]) });
            }
        }
        for blk in &mut self.blocks {
            blk.phis.retain(|&i| needed[i as usize]);
            blk.body.retain(|&i| needed[i as usize]);
        }
    }

    pub(crate) fn fold_same_selects(&mut self) {
        loop {
            let mut with = HashMap::new();
            for blk in &self.blocks {
                for &i in &blk.body {
                    if let Op::Select(_, a, b) = self.insts[i as usize].op
                        && a == b
                    {
                        with.insert(i, a);
                    }
                }
                for &i in &blk.phis {
                    if let Op::Phi(incoming) = &self.insts[i as usize].op {
                        let mut others = incoming.iter().map(|x| x.0).filter(|&v| v != V::Inst(i));
                        if let Some(first) = others.next()
                            && others.all(|v| v == first)
                        {
                            with.insert(i, first);
                        }
                    }
                }
            }
            if with.is_empty() {
                return;
            }
            self.replace_values(&with);
        }
    }

    fn conditions(&self, g: &Graph, block: usize) -> Vec<(V, bool)> {
        let mut out = Vec::new();
        for &b in &g.rpo {
            let Some(Term::CondBr(c, t, f)) = self.blocks[b].term else { continue };
            for (to, side) in [(t, true), (f, false)] {
                if t != f && g.preds[to].len() == 1 && g.dominates(to, block) {
                    out.push((c, side));
                }
            }
        }
        out
    }

    pub(super) fn graph(&self) -> Graph {
        let (rpo, preds, idom) = self.analyze();
        let n = self.blocks.len();
        let mut order = vec![usize::MAX; n];
        for (k, &b) in rpo.iter().enumerate() {
            order[b] = k;
        }
        let ends: Vec<usize> = rpo.iter().copied().filter(|&b| matches!(self.blocks[b].term, Some(Term::Ret) | None)).collect();
        let mut seen = vec![false; n];
        let mut post = Vec::new();
        for &end in &ends {
            if seen[end] {
                continue;
            }
            seen[end] = true;
            let mut stack = vec![(end, 0usize)];
            while let Some(top) = stack.last_mut() {
                let (b, k) = *top;
                top.1 += 1;
                match preds[b].get(k) {
                    Some(&p) if !seen[p] => {
                        seen[p] = true;
                        stack.push((p, 0));
                    }
                    Some(_) => {}
                    None => {
                        post.push(b);
                        stack.pop();
                    }
                }
            }
        }
        let mut place = vec![0usize; n + 1];
        for (k, &b) in post.iter().enumerate() {
            place[b] = k;
        }
        place[n] = post.len();
        let mut ipdom = vec![usize::MAX; n + 1];
        ipdom[n] = n;
        let mut changed = true;
        while changed {
            changed = false;
            for &b in post.iter().rev() {
                let mut new = usize::MAX;
                let next = successors(self.blocks[b].term);
                let ends = [n];
                let after: &[usize] = if next.is_empty() { &ends } else { &next };
                for &s in after {
                    if ipdom[s] == usize::MAX {
                        continue;
                    }
                    new = if new == usize::MAX {
                        s
                    } else {
                        let (mut x, mut y) = (s, new);
                        while x != y {
                            while place[x] < place[y] {
                                x = ipdom[x];
                            }
                            while place[y] < place[x] {
                                y = ipdom[y];
                            }
                        }
                        x
                    };
                }
                if new != usize::MAX && new != ipdom[b] {
                    ipdom[b] = new;
                    changed = true;
                }
            }
        }
        for d in &mut ipdom {
            if *d == usize::MAX {
                *d = n;
            }
        }
        Graph { rpo, order, preds, idom, ipdom }
    }

    fn in_group_memory(&self, p: V) -> bool {
        match p {
            V::Global(n) => self.globals[n as usize].space == GROUP_MEMORY,
            V::Inst(i) => match &self.insts[i as usize].op {
                Op::Gep(_, base, _) => self.in_group_memory(*base),
                _ => true,
            },
            _ => true,
        }
    }

    pub(crate) fn settled_at_the_ends(&mut self, first: &[V], sets: &[(usize, usize, V)]) -> Vec<(usize, Vec<V>)> {
        #[derive(Clone, Copy, PartialEq)]
        enum At {
            Open,
            Is(V),
            Join,
        }
        let (rpo, preds, _) = self.analyze();
        let (n, vars) = (self.blocks.len(), first.len());
        let mut left: Vec<Vec<Option<V>>> = vec![vec![None; vars]; n];
        for &(b, var, v) in sets {
            left[b][var] = Some(v);
        }
        let mut into = vec![vec![At::Open; vars]; n];
        for var in 0..vars {
            into[0][var] = At::Is(first[var]);
        }
        let join = |b: usize, var: usize| V::Inst(u32::MAX - (b * vars + var) as u32);
        loop {
            let mut changed = false;
            for &b in rpo.iter().skip(1) {
                for var in 0..vars {
                    if into[b][var] == At::Join {
                        continue;
                    }
                    let mut met = At::Open;
                    for &p in &preds[b] {
                        let out = match (left[p][var], into[p][var]) {
                            (Some(v), _) => At::Is(v),
                            (None, At::Join) => At::Is(join(p, var)),
                            (None, at) => at,
                        };
                        met = match (met, out) {
                            (x, At::Open) => x,
                            (At::Open, x) => x,
                            (x, y) if x == y => x,
                            _ => At::Join,
                        };
                    }
                    if met != into[b][var] {
                        into[b][var] = met;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let mut made: HashMap<(usize, usize), V> = HashMap::new();
        for &b in &rpo {
            for var in 0..vars {
                if into[b][var] == At::Join {
                    let ty = self.type_of(first[var]);
                    let phi = self.phi(b, ty);
                    made.insert((b, var), phi);
                }
            }
        }
        let name = |v: V| match v {
            V::Inst(i) if i > u32::MAX - (n * vars) as u32 => {
                let k = (u32::MAX - i) as usize;
                made[&(k / vars, k % vars)]
            }
            v => v,
        };
        let out = |b: usize, var: usize| match (left[b][var], into[b][var]) {
            (Some(v), _) | (None, At::Is(v)) => name(v),
            (None, At::Join) => made[&(b, var)],
            (None, At::Open) => first[var],
        };
        let fills: Vec<(V, Vec<(V, usize)>)> = made
            .iter()
            .map(|(&(b, var), &phi)| {
                let mut from = preds[b].clone();
                from.sort_unstable();
                from.dedup();
                (phi, from.into_iter().map(|p| (out(p, var), p)).collect())
            })
            .collect();
        let ends = rpo
            .iter()
            .copied()
            .filter(|&b| matches!(self.blocks[b].term, Some(Term::Ret)))
            .map(|b| (b, (0..vars).map(|var| out(b, var)).collect()))
            .collect();
        for (phi, incoming) in fills {
            self.set_phi(phi, incoming);
        }
        ends
    }
}

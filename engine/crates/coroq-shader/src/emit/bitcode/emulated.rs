// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::opt::{Effect, effect};
use super::{Module, Op, Term, V, for_each_operand, map_operands, pred, successors};

pub(crate) mod code {
    pub const LOAD_INPUT: i64 = 4;
    pub const THREAD_ID: i64 = 93;
    pub const GROUP_ID: i64 = 94;
    pub const THREAD_IN_GROUP: i64 = 95;
    pub const FLAT_THREAD: i64 = 96;
    pub const BARRIER: i64 = 80;
    pub const LANE_COUNT: i64 = 112;
    pub const READ_LANE_AT: i64 = 117;
    pub const READ_LANE_FIRST: i64 = 118;
    pub const VERTEX_VALUE: i64 = 137;
    pub const MESH_COUNTS: i64 = 168;
    pub const MESH_INDICES: i64 = 169;
    pub const MESH_VERTEX: i64 = 171;
    pub const MESH_PRIMITIVE: i64 = 172;
}

const WAVE: std::ops::RangeInclusive<i64> = 110..=123;
const GROUP_MEMORY: u32 = 3;

struct Loop {
    body: Vec<bool>,
    apart: bool,
}

pub(crate) struct Varying {
    insts: Vec<bool>,
    home: Vec<usize>,
    loops: Vec<Loop>,
    inside: Vec<Vec<usize>>,
}

impl Varying {
    pub(crate) fn at(&self, v: V, user: usize) -> bool {
        let V::Inst(i) = v else { return false };
        let home = self.home[i as usize];
        self.insts[i as usize]
            || (home != usize::MAX && self.inside[home].iter().any(|&l| self.loops[l].apart && !self.loops[l].body[user]))
    }
}

struct Graph {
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

    pub(crate) fn drop_unneeded(&mut self) {
        let mut needed = vec![false; self.insts.len()];
        let mut work: Vec<u32> = Vec::new();
        for b in self.analyze().0 {
            let blk = &self.blocks[b];
            for &i in &blk.body {
                let root = match &self.insts[i as usize].op {
                    Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => true,
                    Op::Call(f, _) => effect(&self.funcs[*f as usize]) == Effect::Writes,
                    _ => false,
                };
                if root {
                    work.push(i);
                }
            }
            if let Some(Term::CondBr(V::Inst(c), ..)) = blk.term {
                work.push(c);
            }
        }
        while let Some(i) = work.pop() {
            if std::mem::replace(&mut needed[i as usize], true) {
                continue;
            }
            for_each_operand(&self.insts[i as usize].op, |v| {
                if let V::Inst(o) = v {
                    work.push(o);
                }
            });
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

    pub(crate) fn settle_lane_reads(&mut self) -> Result<(), &'static str> {
        loop {
            let (with, left) = self.lane_reads();
            if with.is_empty() {
                return if left == 0 { Ok(()) } else { Err("a lane reads another lane's own value") };
            }
            self.replace_values(&with);
            self.fold_same_selects();
        }
    }

    fn lane_reads(&self) -> (HashMap<u32, V>, usize) {
        let g = self.graph();
        let varying = self.varying_in(&g);
        let (mut with, mut left) = (HashMap::new(), 0);
        for &b in &g.rpo {
            for &i in &self.blocks[b].body {
                let Some(code::READ_LANE_FIRST | code::READ_LANE_AT) = self.op_code(i) else { continue };
                let x = self.op_args(i)[1];
                if varying.at(x, b) && !self.read_where_equal(&g, i, x) {
                    left += 1;
                } else {
                    with.insert(i, x);
                }
            }
        }
        (with, left)
    }

    fn read_where_equal(&self, g: &Graph, read: u32, x: V) -> bool {
        let r = V::Inst(read);
        let mut proven: Vec<usize> = Vec::new();
        for &b in &g.rpo {
            let Some(Term::CondBr(c, t, f)) = self.blocks[b].term else { continue };
            for (to, taken) in [(t, true), (f, false)] {
                if g.preds[to].len() == 1 && self.implies_equal(c, taken, r, x, 0) {
                    proven.push(to);
                }
            }
        }
        g.rpo.iter().all(|&b| {
            let blk = &self.blocks[b];
            let covered = |b: usize| proven.iter().any(|&p| g.dominates(p, b));
            let body = blk.body.iter().all(|&i| {
                let mut uses = false;
                for_each_operand(&self.insts[i as usize].op, |v| uses |= v == r);
                !uses || covered(b) || self.compares(i, r, x)
            });
            let joins = blk.phis.iter().all(|&i| match &self.insts[i as usize].op {
                Op::Phi(incoming) => incoming.iter().all(|&(v, from)| v != r || covered(from)),
                _ => true,
            });
            body && joins
        })
    }

    fn compares(&self, i: u32, r: V, x: V) -> bool {
        matches!(self.insts[i as usize].op, Op::Cmp(pred::EQ | pred::NE, a, b) if (a, b) == (r, x) || (a, b) == (x, r))
    }

    fn implies_equal(&self, c: V, taken: bool, r: V, x: V, depth: u32) -> bool {
        let V::Inst(i) = c else { return false };
        if depth > 32 {
            return false;
        }
        match self.insts[i as usize].op {
            Op::Cmp(p, ..) if self.compares(i, r, x) => (p == pred::EQ) == taken,
            Op::Bin(super::Bin::And, a, b) if taken => {
                self.implies_equal(a, true, r, x, depth + 1) || self.implies_equal(b, true, r, x, depth + 1)
            }
            Op::Bin(super::Bin::Or, a, b) if !taken => {
                self.implies_equal(a, false, r, x, depth + 1) || self.implies_equal(b, false, r, x, depth + 1)
            }
            Op::Bin(super::Bin::Xor, a, b) if self.int_value(b).is_some_and(|k| k & 1 != 0) => {
                self.implies_equal(a, !taken, r, x, depth + 1)
            }
            _ => false,
        }
    }

    fn graph(&self) -> Graph {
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

    fn loops(&self, g: &Graph) -> Vec<Loop> {
        let mut out: Vec<Loop> = Vec::new();
        for &h in &g.rpo {
            let mut work: Vec<usize> = g.preds[h].iter().copied().filter(|&p| g.dominates(h, p)).collect();
            if work.is_empty() {
                continue;
            }
            let mut body = vec![false; self.blocks.len()];
            body[h] = true;
            while let Some(b) = work.pop() {
                if !std::mem::replace(&mut body[b], true) {
                    work.extend(g.preds[b].iter().copied());
                }
            }
            out.push(Loop { body, apart: false });
        }
        out
    }

    fn joins_of(&self, g: &Graph, b: usize) -> Vec<usize> {
        let end = g.ipdom[b];
        let mut label: HashMap<usize, usize> = HashMap::new();
        let mut round: HashMap<usize, usize> = HashMap::new();
        let mut joins = Vec::new();
        let reach = |label: &mut HashMap<usize, usize>, round: &mut HashMap<usize, usize>, joins: &mut Vec<usize>, from: usize, to: usize, with: usize| {
            let back = g.order[to] <= g.order[from];
            let seen = if back { round } else { label };
            match seen.get(&to) {
                None => {
                    seen.insert(to, with);
                }
                Some(&other) if other != with => {
                    seen.insert(to, to);
                    if !joins.contains(&to) {
                        joins.push(to);
                    }
                }
                Some(_) => {}
            }
        };
        for &s in successors(self.blocks[b].term).iter() {
            reach(&mut label, &mut round, &mut joins, b, s, s);
        }
        for &x in g.rpo.iter().skip(g.order[b] + 1) {
            if x == end {
                break;
            }
            let Some(&with) = label.get(&x) else { continue };
            for &s in successors(self.blocks[x].term).iter() {
                reach(&mut label, &mut round, &mut joins, x, s, with);
            }
        }
        joins
    }

    fn varying_in(&self, g: &Graph) -> Varying {
        let n = self.blocks.len();
        let mut home = vec![usize::MAX; self.insts.len()];
        for &b in &g.rpo {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                home[i as usize] = b;
            }
        }
        let loops = self.loops(g);
        let inside = (0..n).map(|b| (0..loops.len()).filter(|&l| loops[l].body[b]).collect()).collect();
        let mut v = Varying { insts: vec![false; self.insts.len()], home, loops, inside };
        let mut joined = vec![false; n];
        let mut split = vec![false; n];
        loop {
            let mut changed = false;
            for &b in &g.rpo {
                let blk = &self.blocks[b];
                for &i in blk.phis.iter().chain(&blk.body) {
                    if v.insts[i as usize] {
                        continue;
                    }
                    let op = &self.insts[i as usize].op;
                    let mut on = match op {
                        Op::Phi(_) => joined[b],
                        _ => self.own_to_a_lane(i),
                    };
                    match self.op_code(i) {
                        Some(code::READ_LANE_AT) => on |= v.at(self.op_args(i)[1], b),
                        _ => for_each_operand(op, |x| on |= v.at(x, b)),
                    }
                    if on {
                        v.insts[i as usize] = true;
                        changed = true;
                    }
                }
                let Some(Term::CondBr(c, t, f)) = blk.term else { continue };
                if split[b] || t == f || !v.at(c, b) {
                    continue;
                }
                split[b] = true;
                changed = true;
                for j in self.joins_of(g, b) {
                    joined[j] = true;
                }
                let end = g.ipdom[b];
                for l in v.inside[b].clone() {
                    if end == n || !v.loops[l].body[end] {
                        v.loops[l].apart = true;
                    }
                }
            }
            if !changed {
                return v;
            }
        }
    }

    fn own_to_a_lane(&self, i: u32) -> bool {
        match &self.insts[i as usize].op {
            Op::AtomicRmw(..) | Op::CmpXchg(..) => true,
            Op::Load(p) => self.in_group_memory(*p),
            Op::Call(f, _) => match self.op_code(i) {
                Some(code::THREAD_ID | code::THREAD_IN_GROUP | code::FLAT_THREAD) => true,
                Some(code::LANE_COUNT | code::READ_LANE_FIRST | code::READ_LANE_AT) => false,
                Some(c) if WAVE.contains(&c) => true,
                _ => effect(&self.funcs[*f as usize]) == Effect::Writes,
            },
            _ => false,
        }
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

    #[cfg(feature = "test-kernels")]
    pub(crate) fn read_own_values_and_note(&mut self) {
        let mut with = HashMap::new();
        let mut kept = Vec::new();
        for b in self.analyze().0 {
            for at in 0..self.blocks[b].body.len() {
                let i = self.blocks[b].body[at];
                let Some(code::READ_LANE_FIRST) = self.op_code(i) else { continue };
                let x = self.op_args(i)[1];
                let Op::Call(f, _) = self.insts[i as usize].op else { continue };
                let (ty, attr) = (self.funcs[f as usize].ty, self.funcs[f as usize].attr);
                let V::Func(own) = self.function(&format!("dx.op.waveRead.{}", with.len()), ty, attr, false) else { continue };
                if let Op::Call(f, _) = &mut self.insts[i as usize].op {
                    *f = own;
                }
                with.insert(i, x);
                kept.push((b, at, i));
            }
        }
        self.replace_values(&with);
        for (b, at, i) in kept {
            let at = at.min(self.blocks[b].body.len());
            self.blocks[b].body.insert(at, i);
        }
    }

    #[cfg(feature = "test-kernels")]
    pub(crate) fn call_named(&self, wanted: i64) -> Vec<(u32, Vec<V>)> {
        self.analyze()
            .0
            .into_iter()
            .flat_map(|b| self.blocks[b].body.iter())
            .filter(|&&i| self.op_code(i) == Some(wanted))
            .map(|&i| (i, self.op_args(i)))
            .collect()
    }
}

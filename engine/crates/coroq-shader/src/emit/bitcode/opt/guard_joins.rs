use std::collections::HashSet;

use super::licm::Loop;
use super::{Tree, map_operands};
use crate::emit::bitcode::{Const, Module, Op, Term, Ty, TypeDef, V, for_each_operand, successors};

pub(crate) fn loop_guard_join() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_LOOP_GUARD_JOIN.get() {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("COROQ_LOOP_GUARD_JOIN").is_none_or(|v| v.to_str().map(str::trim) != Some("0"))
    })
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_LOOP_GUARD_JOIN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy)]
struct GuardEdge {
    block: usize,
    cond: V,
    abort: usize,
    stay: usize,
    abort_taken: bool,
}

#[derive(Clone, Copy)]
enum Site {
    Inst(u32),
    Incoming(u32, usize),
    Cond(usize),
}

fn site_block(site: Site, def_block: &[usize]) -> usize {
    match site {
        Site::Inst(id) => def_block[id as usize],
        Site::Incoming(_, q) | Site::Cond(q) => q,
    }
}

fn dominates_in(tree: &Tree, a: usize, b: usize) -> bool {
    a < tree.idom.len()
        && b < tree.idom.len()
        && tree.idom[a] != usize::MAX
        && tree.idom[b] != usize::MAX
        && Module::dominates(&tree.idom, a, b)
}

fn reverse_postorder(succ: &[Vec<usize>], root: usize, seen: &mut [bool]) -> Vec<usize> {
    let mut stack = vec![(root, 0)];
    let mut order = Vec::new();
    seen[root] = true;
    while let Some((b, next)) = stack.last_mut() {
        if let Some(&s) = succ[*b].get(*next) {
            *next += 1;
            if !std::mem::replace(&mut seen[s], true) {
                stack.push((s, 0));
            }
        } else {
            order.push(*b);
            stack.pop();
        }
    }
    order.reverse();
    order
}

fn immediate_dominators(order: &[usize], preds: &[Vec<usize>]) -> Vec<usize> {
    let mut number = vec![usize::MAX; preds.len()];
    for (rank, &b) in order.iter().enumerate() {
        number[b] = rank;
    }
    let mut idom = vec![usize::MAX; preds.len()];
    idom[order[0]] = order[0];
    loop {
        let mut changed = false;
        for &b in &order[1..] {
            let mut known = preds[b].iter().copied().filter(|&p| idom[p] != usize::MAX);
            let Some(mut common) = known.next() else {
                continue;
            };
            for mut other in known {
                while common != other {
                    if number[common] > number[other] {
                        common = idom[common];
                    } else {
                        other = idom[other];
                    }
                }
            }
            changed |= std::mem::replace(&mut idom[b], common) != common;
        }
        if !changed {
            return idom;
        }
    }
}

fn common_post_dominator(ipdom: &[usize], blocks: &[usize]) -> Option<usize> {
    let exit = ipdom.len() - 1;
    let mut common = *blocks.first()?;
    for &b in &blocks[1..] {
        let mut on = vec![false; ipdom.len()];
        let mut x = common;
        loop {
            on[x] = true;
            let up = ipdom[x];
            if up == usize::MAX || up == x {
                break;
            }
            x = up;
        }
        let mut y = b;
        common = loop {
            if on[y] {
                break y;
            }
            let up = ipdom[y];
            if up == usize::MAX || up == y {
                return None;
            }
            y = up;
        };
    }
    (common != exit).then_some(common)
}

impl Module {
    pub(crate) fn mark_loop_guard(&mut self, v: V) {
        if let V::Inst(i) = v {
            self.loop_guards.push(i);
        }
    }

    pub(crate) fn mark_limited_loop(&mut self, header: usize) {
        self.limited_loops.push(header);
    }

    pub(crate) fn mark_limit_exit(&mut self) {
        self.limit_exits += 1;
    }

    pub(crate) fn join_loop_guards(&mut self) -> bool {
        if self.blocks.is_empty() || self.loop_guards.is_empty() {
            return false;
        }
        let guards: HashSet<u32> = self.loop_guards.iter().copied().collect();
        let mut skipped: HashSet<usize> = HashSet::new();
        let mut changed = false;
        for _ in 0..self.blocks.len() {
            let abort: Vec<bool> = (0..self.blocks.len()).map(|b| self.pure_abort(b)).collect();
            if !(0..self.blocks.len()).any(|b| self.guard_edge(b, &guards, &abort).is_some()) {
                break;
            }
            let tree = self.dominator_tree();
            if !self.reducible(&tree) {
                break;
            }
            let loops = self.natural_loops(&tree);
            let edges: Vec<GuardEdge> =
                tree.order.iter().filter_map(|&b| self.guard_edge(b, &guards, &abort)).collect();
            let cut: HashSet<(usize, usize)> = edges.iter().map(|e| (e.block, e.abort)).collect();
            let limited = |lp: &Loop| self.limited_loops.contains(&lp.header) && !skipped.contains(&lp.header);
            let owner = |e: &GuardEdge| {
                let around = |lp: &Loop| lp.inside[e.block] && lp.inside[e.stay];
                loops.iter().rposition(|lp| around(lp) && limited(lp)).or_else(|| loops.iter().position(around))
            };
            let picked = (0..loops.len()).filter(|&at| !skipped.contains(&loops[at].header)).find_map(|at| {
                let owned: Vec<GuardEdge> = edges.iter().filter(|e| owner(e) == Some(at)).copied().collect();
                (!owned.is_empty()).then_some((at, owned))
            });
            let Some((at, owned)) = picked else {
                break;
            };
            if self.join_guarded_loop(&tree, &loops, at, &owned, &cut, &abort) {
                changed = true;
            } else {
                skipped.insert(loops[at].header);
            }
        }
        if changed {
            crate::emit::fired("MV-LOOP-GUARD-JOIN");
        }
        changed
    }

    fn pure_abort(&self, b: usize) -> bool {
        let blk = &self.blocks[b];
        if !blk.phis.is_empty() || !matches!(blk.term, Some(Term::Ret)) {
            return false;
        }
        match *blk.body.as_slice() {
            [] => true,
            [id] => self.call_of(V::Inst(id)).is_some_and(|(name, args)| {
                name == "dx.op.discard"
                    && matches!(args, &[op, kill] if self.int_k(op) == Some((32, 82)) && self.int_k(kill) == Some((1, 1)))
            }),
            _ => false,
        }
    }

    fn guard_edge(&self, b: usize, guards: &HashSet<u32>, abort: &[bool]) -> Option<GuardEdge> {
        let Some(Term::CondBr(cond @ V::Inst(cid), t, f)) = self.blocks[b].term else {
            return None;
        };
        if !guards.contains(&cid) || !matches!(self.insts[cid as usize].op, Op::Cmp(..)) {
            return None;
        }
        match (abort[t], abort[f]) {
            (true, false) => Some(GuardEdge { block: b, cond, abort: t, stay: f, abort_taken: true }),
            (false, true) => Some(GuardEdge { block: b, cond, abort: f, stay: t, abort_taken: false }),
            _ => None,
        }
    }

    fn reducible(&self, tree: &Tree) -> bool {
        let mut color = vec![0u8; self.blocks.len()];
        let mut stack: Vec<(usize, usize)> = Vec::new();
        for &start in &tree.order {
            if color[start] != 0 {
                continue;
            }
            color[start] = 1;
            stack.push((start, 0));
            while let Some((b, next)) = stack.last_mut() {
                let u = *b;
                let succs = successors(self.blocks[u].term);
                if *next < succs.len() {
                    let v = succs[*next];
                    *next += 1;
                    if Self::dominates(&tree.idom, v, u) {
                        continue;
                    }
                    match color[v] {
                        0 => {
                            color[v] = 1;
                            stack.push((v, 0));
                        }
                        1 => return false,
                        _ => {}
                    }
                } else {
                    color[u] = 2;
                    stack.pop();
                }
            }
        }
        true
    }

    fn join_guarded_loop(
        &mut self,
        tree: &Tree,
        loops: &[Loop],
        at: usize,
        owned: &[GuardEdge],
        cut: &HashSet<(usize, usize)>,
        abort: &[bool],
    ) -> bool {
        let lp = &loops[at];
        let mut rank = vec![usize::MAX; self.blocks.len()];
        for (k, &b) in tree.order.iter().enumerate() {
            rank[b] = k;
        }
        let mut exits: Vec<usize> = Vec::new();
        for &u in tree.order.iter().filter(|&&u| lp.inside[u]) {
            for &s in successors(self.blocks[u].term).iter() {
                if !lp.inside[s] && !cut.contains(&(u, s)) && !exits.contains(&s) {
                    exits.push(s);
                }
            }
        }
        exits.sort_by_key(|&s| rank[s]);
        let Some(&first) = exits.first() else {
            return false;
        };
        let target = if exits.len() == 1 {
            first
        } else {
            let ipdom = self.post_dominators_without(tree, cut);
            common_post_dominator(&ipdom, &exits)
                .filter(|&m| !lp.inside[m] && !abort[m])
                .or_else(|| exits.iter().copied().find(|&s| !abort[s]))
                .unwrap_or(first)
        };
        if owned.iter().any(|e| e.abort == target)
            || Self::dominates(&tree.idom, target, lp.header)
            || loops.iter().any(|o| o.inside[target] && target != o.header && !o.inside[lp.header])
        {
            return false;
        }

        let saved: Vec<(usize, Option<Term>)> = owned.iter().map(|e| (e.block, self.blocks[e.block].term)).collect();
        let join = self.new_block();
        self.terminate(join, Term::Br(target));
        for e in owned {
            let term = if e.abort_taken {
                Term::CondBr(e.cond, join, e.stay)
            } else {
                Term::CondBr(e.cond, e.stay, join)
            };
            self.blocks[e.block].term = Some(term);
        }
        let after = self.dominator_tree();
        let def_block = self.def_blocks();
        let broken = self.broken_uses(tree, &after, &def_block);
        let fallbacks: Vec<(u32, Option<V>)> = self.blocks[target]
            .phis
            .iter()
            .map(|&pid| (pid, self.exit_fallback(pid, lp, &exits, &after, &def_block, join)))
            .collect();
        let repairable = broken.iter().all(|&(d, site)| {
            dominates_in(&after, target, site_block(site, &def_block)) && self.zero_kind(self.insts[d as usize].ty)
        });
        let phis_ok = fallbacks.iter().all(|&(pid, v)| v.is_some() || self.zero_kind(self.insts[pid as usize].ty));
        if !repairable || !phis_ok {
            for (b, term) in saved {
                self.blocks[b].term = term;
            }
            self.blocks.pop();
            return false;
        }

        for (pid, fallback) in fallbacks {
            let v = match fallback {
                Some(v) => v,
                None => {
                    let ty = self.insts[pid as usize].ty;
                    self.zero_of(ty)
                }
            };
            if let Op::Phi(incoming) = &mut self.insts[pid as usize].op {
                incoming.push((v, join));
            }
        }
        let mut defs: Vec<u32> = broken.iter().map(|&(d, _)| d).collect();
        defs.sort_unstable();
        defs.dedup();
        for d in defs {
            let ty = self.insts[d as usize].ty;
            let zero = self.zero_of(ty);
            let repair = self.phi(target, ty);
            let db = def_block[d as usize];
            let incoming = after.preds[target]
                .iter()
                .map(|&q| {
                    let v = if q != join && dominates_in(&after, db, q) {
                        V::Inst(d)
                    } else if q != join && dominates_in(&after, target, q) {
                        repair
                    } else {
                        zero
                    };
                    (v, q)
                })
                .collect();
            self.set_phi(repair, incoming);
            for &(_, site) in broken.iter().filter(|&&(bd, _)| bd == d) {
                self.rewrite_use(site, V::Inst(d), repair);
            }
        }
        true
    }

    pub(super) fn post_dominators_without(&self, tree: &Tree, cut: &HashSet<(usize, usize)>) -> Vec<usize> {
        let exit = self.blocks.len();
        let mut reverse = vec![Vec::new(); exit + 1];
        let mut forward = vec![Vec::new(); exit + 1];
        for &b in &tree.order {
            for &s in successors(self.blocks[b].term).iter().filter(|&&s| !cut.contains(&(b, s))) {
                reverse[s].push(b);
                forward[b].push(s);
            }
            if forward[b].is_empty() {
                reverse[exit].push(b);
                forward[b].push(exit);
            }
        }
        let mut seen = vec![false; exit + 1];
        let mut order = reverse_postorder(&reverse, exit, &mut seen);
        let stuck: Vec<usize> = tree.order.iter().copied().filter(|&b| !seen[b]).collect();
        if !stuck.is_empty() {
            for b in stuck {
                reverse[exit].push(b);
                forward[b].push(exit);
            }
            seen.fill(false);
            order = reverse_postorder(&reverse, exit, &mut seen);
        }
        immediate_dominators(&order, &forward)
    }

    fn def_blocks(&self) -> Vec<usize> {
        let mut def_block = vec![usize::MAX; self.insts.len()];
        for (b, blk) in self.blocks.iter().enumerate() {
            for &id in blk.phis.iter().chain(&blk.body) {
                def_block[id as usize] = b;
            }
        }
        def_block
    }

    fn broken_uses(&self, before: &Tree, after: &Tree, def_block: &[usize]) -> Vec<(u32, Site)> {
        let mut broken = Vec::new();
        let mut check = |v: V, at: usize, site: Site| {
            let V::Inst(d) = v else { return };
            let db = def_block[d as usize];
            if db != usize::MAX && dominates_in(before, db, at) && !dominates_in(after, db, at) {
                broken.push((d, site));
            }
        };
        for &b in &after.order {
            let blk = &self.blocks[b];
            for &id in &blk.phis {
                if let Op::Phi(incoming) = &self.insts[id as usize].op {
                    for &(v, q) in incoming {
                        check(v, q, Site::Incoming(id, q));
                    }
                }
            }
            for &id in &blk.body {
                for_each_operand(&self.insts[id as usize].op, |v| check(v, b, Site::Inst(id)));
            }
            if let Some(Term::CondBr(c, _, _)) = blk.term {
                check(c, b, Site::Cond(b));
            }
        }
        broken
    }

    fn rewrite_use(&mut self, site: Site, old: V, new: V) {
        match site {
            Site::Inst(id) => map_operands(&mut self.insts[id as usize].op, |v| if v == old { new } else { v }),
            Site::Incoming(phi, q) => {
                if let Op::Phi(incoming) = &mut self.insts[phi as usize].op {
                    for (v, from) in incoming.iter_mut() {
                        if *from == q && *v == old {
                            *v = new;
                        }
                    }
                }
            }
            Site::Cond(b) => {
                if let Some(Term::CondBr(c, _, _)) = &mut self.blocks[b].term
                    && *c == old
                {
                    *c = new;
                }
            }
        }
    }

    fn exit_fallback(
        &self,
        pid: u32,
        lp: &Loop,
        exits: &[usize],
        after: &Tree,
        def_block: &[usize],
        join: usize,
    ) -> Option<V> {
        let Op::Phi(incoming) = &self.insts[pid as usize].op else {
            return None;
        };
        let usable = |v: V| match v {
            V::Inst(d) => {
                let db = def_block[d as usize];
                db != usize::MAX && dominates_in(after, db, join)
            }
            V::Const(i) => !matches!(self.consts[i as usize].1, Const::Undef),
            _ => true,
        };
        let from_loop = |q: usize| lp.inside.get(q).copied().unwrap_or(false) || exits.contains(&q);
        incoming
            .iter()
            .find(|&&(v, q)| from_loop(q) && usable(v))
            .or_else(|| incoming.iter().find(|&&(v, _)| usable(v)))
            .map(|&(v, _)| v)
    }

    fn zero_kind(&self, ty: Ty) -> bool {
        matches!(self.types[ty.0 as usize], TypeDef::Int(_) | TypeDef::Float | TypeDef::Half)
    }

    fn zero_of(&mut self, ty: Ty) -> V {
        let zero = match self.types[ty.0 as usize] {
            TypeDef::Float | TypeDef::Half => Const::Float(0),
            _ => Const::Int(0),
        };
        self.constant(ty, zero)
    }
}

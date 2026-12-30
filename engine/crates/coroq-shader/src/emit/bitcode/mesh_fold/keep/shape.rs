// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::{Module, Term, code, successors};
use super::super::{NOWHERE, Tree, Why};
use super::NO_LOOP;

pub(super) struct Round {
    pub(super) header: usize,
    pub(super) inside: Vec<bool>,
}

pub(super) struct Shape {
    pub(super) tree: Tree,
    pub(super) after: Vec<usize>,
    pub(super) deciders: Vec<Vec<usize>>,
    pub(super) joined: Vec<Vec<usize>>,
    pub(super) round: Vec<usize>,
    pub(super) place: Vec<usize>,
    pub(super) before: usize,
    pub(super) header: usize,
    pub(super) latch: usize,
    pub(super) inside: Vec<bool>,
    pub(super) inner: Vec<Round>,
}

impl Module {
    fn after_all(&self, tree: &Tree) -> Vec<usize> {
        let n = self.blocks.len();
        let mut after = vec![NOWHERE; n];
        let ends: Vec<usize> =
            tree.order.iter().copied().filter(|&b| successors(self.blocks[b].term).is_empty()).collect();
        let &[end] = &ends[..] else { return after };
        let mut seen = vec![false; n];
        let mut order = Vec::new();
        let mut stack = vec![(end, 0usize)];
        seen[end] = true;
        while let Some(top) = stack.last_mut() {
            let (b, k) = *top;
            top.1 += 1;
            match tree.preds[b].get(k) {
                Some(&p) if !seen[p] => {
                    seen[p] = true;
                    stack.push((p, 0));
                }
                Some(_) => {}
                None => {
                    order.push(b);
                    stack.pop();
                }
            }
        }
        order.reverse();
        let mut rank = vec![NOWHERE; n];
        order.iter().enumerate().for_each(|(k, &b)| rank[b] = k);
        after[end] = end;
        let mut changed = true;
        while changed {
            changed = false;
            for &b in order.iter().skip(1) {
                let mut join = NOWHERE;
                for &s in successors(self.blocks[b].term).iter().filter(|&&s| after[s] != NOWHERE) {
                    let mut other = s;
                    if join == NOWHERE {
                        join = s;
                    }
                    while join != other {
                        if rank[join] < rank[other] {
                            other = after[other];
                        } else {
                            join = after[join];
                        }
                    }
                }
                changed |= std::mem::replace(&mut after[b], join) != join;
            }
        }
        after[end] = NOWHERE;
        after
    }

    fn rounds_in(&self, tree: &Tree) -> Vec<Round> {
        let mut rounds = Vec::new();
        for &header in &tree.order {
            let back = |&p: &usize| tree.dominates(header, p);
            let mut work: Vec<usize> = tree.preds[header].iter().copied().filter(back).collect();
            if work.is_empty() {
                continue;
            }
            let mut inside = vec![false; self.blocks.len()];
            inside[header] = true;
            while let Some(b) = work.pop() {
                if !std::mem::replace(&mut inside[b], true) {
                    work.extend(&tree.preds[b]);
                }
            }
            rounds.push(Round { header, inside });
        }
        rounds
    }

    pub(super) fn main_round(&self) -> Result<Shape, Why> {
        let tree = self.tree();
        let output =
            |i: &u32| matches!(self.op_code(*i), Some(code::MESH_INDICES | code::MESH_VERTEX | code::MESH_PRIMITIVE));
        let outputs: Vec<usize> =
            tree.order.iter().copied().filter(|&b| self.blocks[b].body.iter().any(output)).collect();
        let mut inner = self.rounds_in(&tree);
        let main = inner.iter().position(|r| outputs.iter().all(|&b| r.inside[b])).ok_or(NO_LOOP)?;
        let Round { header, inside } = inner.remove(main);
        let (back, ahead): (Vec<usize>, Vec<usize>) = tree.preds[header].iter().partition(|&&p| inside[p]);
        let (&[latch], &[before], false) = (&back[..], &ahead[..], outputs.is_empty()) else { return Err(NO_LOOP) };
        inner.retain(|r| inside[r.header]);
        let after = self.after_all(&tree);
        let mut deciders = vec![Vec::new(); self.blocks.len()];
        for &b in &tree.order {
            let Some(Term::CondBr(_, t, f)) = self.blocks[b].term else { continue };
            for s in [t, f] {
                let mut x = s;
                while x != NOWHERE && x != after[b] {
                    if !deciders[x].contains(&b) {
                        deciders[x].push(b);
                    }
                    x = after[x];
                }
            }
        }
        let size = |k: usize| inner[k].inside.iter().filter(|&&x| x).count();
        let round = |b: usize| (0..inner.len()).filter(|&k| inner[k].inside[b]).max_by_key(|&k| size(k));
        let round: Vec<usize> = (0..self.blocks.len()).map(|b| round(b).unwrap_or(NOWHERE)).collect();
        let mut place = vec![NOWHERE; self.insts.len()];
        let mut joined = vec![Vec::new(); self.blocks.len()];
        for &b in &tree.order {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                place[i as usize] = b;
            }
            if !self.blocks[b].phis.is_empty() {
                joined[b] = self.deciding(&tree, &deciders, b);
            }
        }
        Ok(Shape { tree, after, deciders, joined, round, place, before, header, latch, inside, inner })
    }

    fn deciding(&self, tree: &Tree, deciders: &[Vec<usize>], b: usize) -> Vec<usize> {
        let mut between = vec![false; self.blocks.len()];
        between[tree.above[b]] = true;
        let mut work = tree.preds[b].clone();
        while let Some(x) = work.pop() {
            if !std::mem::replace(&mut between[x], true) {
                work.extend(&tree.preds[x]);
            }
        }
        let mut work = tree.preds[b].clone();
        let mut out: Vec<usize> =
            work.iter().copied().filter(|&p| matches!(self.blocks[p].term, Some(Term::CondBr(..)))).collect();
        while let Some(x) = work.pop() {
            for &d in deciders[x].iter().filter(|&&d| between[d]) {
                if !out.contains(&d) {
                    out.push(d);
                    work.push(d);
                }
            }
        }
        out
    }
}

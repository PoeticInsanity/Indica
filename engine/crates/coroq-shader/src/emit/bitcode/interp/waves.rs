// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::super::{Module, Op, successors};
use super::{R, Run, fault};

pub(super) const NOWHERE: usize = usize::MAX;

pub(super) fn again<'m>(r: &Run<'m>) -> Run<'m> {
    Run {
        m: r.m,
        seed: r.seed,
        ftz: r.ftz,
        group: r.group,
        wave: r.wave,
        first_lane: r.first_lane,
        lane_reads: r.lane_reads,
        lanes_alike: r.lanes_alike,
        more_lights: r.more_lights,
        tells_reads: r.tells_reads,
        likely: r.likely,
        most: r.most,
        live: r.live.clone(),
        consts: r.consts.clone(),
        vals: r.vals.clone(),
        inits: r.inits.clone(),
        names: r.names.clone(),
        wild: r.wild.clone(),
        places: r.places.clone(),
        cells: HashMap::new(),
        events: Vec::new(),
        steps: 0,
        outputs: None,
        words: r.words.clone(),
        bound: r.bound.clone(),
        views: r.views.clone(),
        lists: r.lists,
        listed: r.listed.clone(),
    }
}

pub(super) fn after(m: &Module) -> Vec<usize> {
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

pub(super) fn enter(m: &Module, runs: &mut [Run<'_>], from: &[usize], b: usize, lanes: u64) -> R<()> {
    for l in (0..64).filter(|l| lanes >> l & 1 != 0) {
        let run = &mut runs[l];
        let mut joined = Vec::new();
        for &p in &m.blocks[b].phis {
            if !run.live[p as usize] {
                continue;
            }
            let Op::Phi(incoming) = &m.insts[p as usize].op else {
                return fault(format!("%{p}, a join, is no phi"));
            };
            let Some(&(v, _)) = incoming.iter().find(|x| x.1 == from[l]) else {
                return fault(format!("%{p} has no value from block {}", from[l]));
            };
            joined.push((p, run.get(v)?));
        }
        for (p, x) in joined {
            run.vals[p as usize] = Some(x);
        }
    }
    Ok(())
}

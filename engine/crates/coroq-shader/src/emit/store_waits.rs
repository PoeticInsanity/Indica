// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::OnceLock;

use super::{all_lane_blocks, own_loop_tests, writes_a_uav};
use crate::gfx10::Fields;
use crate::ir::{Inst, Program};
use crate::structure::Structured;

const VIEWS: u32 = 2;
pub(super) const GROUP_MEETS: u32 = 1 | VIEWS | 8;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_STORE_WAITS").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

fn touches_a_view(inst: &Inst) -> bool {
    let loads = inst.name().contains("load")
        && match inst.fields {
            Fields::Image { .. } | Fields::Buffer { .. } => true,
            Fields::Flat { .. } => inst.name().starts_with("global_"),
            _ => false,
        };
    loads || writes_a_uav(inst)
}

fn met(from: usize, count: usize, step: impl Fn(usize) -> Vec<usize>) -> Vec<bool> {
    let mut met = vec![false; count];
    let mut work = step(from);
    while let Some(b) = work.pop() {
        if !std::mem::replace(&mut met[b], true) {
            work.extend(step(b));
        }
    }
    met
}

pub(super) fn kept(p: &Program, st: &Structured) -> HashMap<(usize, usize), u32> {
    let mut found = HashMap::new();
    if p.store_waits.is_empty() || !on() {
        return found;
    }
    let count = p.blocks.len();
    let mut starts: Vec<usize> = p.blocks.iter().map(|b| b.offset).collect();
    starts.sort_unstable();
    let any = |blocks: Vec<bool>, what: fn(&Inst) -> bool| {
        p.blocks.iter().zip(blocks).any(|(block, met)| met && block.insts.iter().any(what))
    };
    let together = all_lane_blocks(st).zip(own_loop_tests(st));
    for (b, block) in p.blocks.iter().enumerate() {
        let end = starts.get(starts.partition_point(|&at| at <= block.offset)).copied().unwrap_or(usize::MAX);
        for &at in p.store_waits.iter().filter(|&&at| (block.offset..end).contains(&at)) {
            let i = block.insts.iter().position(|x| x.machine.offset > at).unwrap_or(block.insts.len());
            let (before, after) = block.insts.split_at(i);
            let written = before.iter().any(writes_a_uav) || any(met(b, count, |b| p.blocks[b].preds.clone()), writes_a_uav);
            let touched = after.iter().any(touches_a_view) || any(met(b, count, |b| p.blocks[b].exit.successors()), touches_a_view);
            if written && touched {
                let every = together.as_ref().is_some_and(|(all, tests)| all[b] && !tests[b]);
                found.insert((b, i), if every { GROUP_MEETS } else { VIEWS });
            }
        }
    }
    found
}

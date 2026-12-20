// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::gfx10::{Fields, Operand, Valu};
use crate::ir::{Exit, Program, Reg, Value};
use crate::structure::{Atom, Bool, Bools, LaneExit, Structured};
use std::borrow::Cow;
use std::collections::HashMap;

fn plain(v: &Valu) -> bool {
    v.abs == 0
        && v.neg == 0
        && v.opsel == 0
        && !v.clamp
        && v.omod == 0
        && v.sdwa.is_none()
        && v.dpp.is_none()
}

fn immediate(op: Operand) -> Option<u32> {
    match op {
        Operand::Const(c) => crate::resource::inline(c),
        Operand::Literal(n) => Some(n),
        _ => None,
    }
}

pub(super) fn constant_edges(p: &Program, st: &Structured) -> Vec<(usize, usize, usize)> {
    let mut constants = HashMap::new();
    for (b, block) in p.blocks.iter().enumerate() {
        for (i, inst) in block.insts.iter().enumerate() {
            if inst.name() == "v_mov_b32"
                && st.guards[b][i].is_none()
                && let Fields::Valu(v) = &inst.fields
                && plain(v)
                && let [src] = v.src.as_slice()
                && let Some(word) = immediate(*src)
                && let [(_, dst)] = inst.writes.as_slice()
            {
                constants.insert(*dst, word);
            }
        }
    }
    let mut edges = Vec::new();
    for (join, block) in p.blocks.iter().enumerate() {
        let LaneExit::Branch {
            when,
            taken,
            not_taken,
        } = st.exits[join]
        else {
            continue;
        };
        if when == Bool::TRUE || when == Bool::FALSE {
            continue;
        }
        if !block.insts.iter().all(|i| match &i.fields {
            Fields::Sop { .. } => true,
            Fields::Sopp { .. } => i.name().starts_with("s_cbranch_"),
            Fields::Valu(_) => i.name().starts_with("v_cmp_"),
            _ => false,
        }) {
            continue;
        }
        let [a, b] = block.preds.as_slice() else {
            continue;
        };
        let arm_from = |arm: usize| match p.blocks[arm].preds.as_slice() {
            &[fork] if p.blocks[arm].exit == Exit::Jump(join) => Some(fork),
            _ => None,
        };
        let fork = match (arm_from(*a), arm_from(*b)) {
            (Some(f), Some(g)) if f == g => f,
            (_, Some(f)) if f == *a => f,
            (Some(f), _) if f == *b => f,
            _ => continue,
        };
        if fork == join || a == b {
            continue;
        }
        let LaneExit::Branch { when: entry, .. } = st.exits[fork] else {
            continue;
        };
        if !st
            .bools
            .support(entry)
            .iter()
            .all(|a| matches!(a, Atom::Uniform(_)))
        {
            continue;
        }
        for (edge, &pred) in block.preds.iter().enumerate() {
            let value = |v: Value| {
                let input = block
                    .phis
                    .iter()
                    .find(|p| p.value == v)
                    .map_or(v, |p| p.args[edge]);
                constants.get(&input).copied()
            };
            let known = |id: Value| {
                let inst = block
                    .insts
                    .iter()
                    .find(|i| i.writes.iter().any(|&(_, v)| v == id))?;
                let Fields::Valu(v) = &inst.fields else { return None };
                let [left, right] = v.src.as_slice() else { return None };
                let operand = |op| match op {
                    Operand::Vector { reg, dwords: 1 } => value(inst.read(Reg::V(reg))?),
                    _ => immediate(op),
                };
                let (x, y) = (operand(*left)?, operand(*right)?);
                if !plain(v) {
                    return None;
                }
                match inst.name() {
                    "v_cmp_eq_u32" | "v_cmp_eq_i32" => Some(x == y),
                    "v_cmp_ne_u32" | "v_cmp_ne_i32" => Some(x != y),
                    _ => None,
                }
            };
            if let Some(yes) = decided(&st.bools, when, known) {
                edges.push((pred, join, if yes { taken } else { not_taken }));
                break;
            }
        }
    }
    edges
}

fn decided(bools: &Bools, when: Bool, known: impl Fn(Value) -> Option<bool>) -> Option<bool> {
    let (mut bools, mut cond) = (Cow::Borrowed(bools), when);
    while let Some(first @ Atom::Lane(id)) = bools.support(cond).first().copied() {
        cond = bools.to_mut().with(cond, first, known(id)?);
    }
    match cond {
        Bool::TRUE => Some(true),
        Bool::FALSE => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir;
    use crate::structure;

    #[test]
    fn a_branch_is_decided_alike_in_either_order() {
        for mut b in Bools::in_both_orders() {
            let [x, y] = [0, 1].map(|n| b.atom(Atom::Lane(Value(n)), n as usize));
            let both = b.and(x, y);
            let only = |n: u32, yes: bool| move |v: Value| (v == Value(n)).then_some(yes);
            assert_eq!(decided(&b, both, only(0, false)), Some(false));
            assert_eq!(decided(&b, both, only(1, false)), None);
            assert_eq!(decided(&b, both, only(0, true)), None);
            assert_eq!(decided(&b, both, |_| Some(true)), Some(true));
        }
    }

    const WORDS: [u32; 19] = [
        0xbe810380, 0xf4080200, 0xfa000000, 0xf4080300, 0xfa000020, 0x7e020280, 0xbf068002,
        0xbf850003, 0xf4200204, 0xfa00000c, 0x7e020281, 0x7d840280, 0xbf870002, 0x7e060208,
        0xbf820001, 0x7e060293, 0xe0700000, 0x80030300, 0xbf810000,
    ];

    fn program(words: &[u32]) -> Program {
        ir::build(
            &words
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect::<Vec<_>>(),
            false,
            4,
        )
        .unwrap()
    }

    #[test]
    fn only_the_buffer_load_reaches_the_numeric_read() {
        let p = program(&WORDS);
        let st = structure::structure(&p).unwrap();
        let edges = constant_edges(&p, &st);
        assert_eq!(edges, [(0, 2, 4)]);
        let p = ir::thread_edges(&p, &edges).unwrap();
        let load = &p.blocks[1].insts[0];
        assert_eq!(p.blocks[3].insts[0].read(Reg::S(8)), load.write(Reg::S(8)));
        assert_eq!(
            p.blocks[0].exit,
            Exit::Branch {
                taken: 6,
                not_taken: 1
            }
        );
        assert_eq!(p.blocks[6].exit, Exit::Jump(4));
        assert_eq!(p.blocks[6].insts.len(), p.blocks[2].insts.len());
    }

    #[test]
    fn leaves_unknown_flags_and_divergent_forks_alone() {
        let mut words = WORDS;
        words[5] = 0x7e020202;
        words[10] = 0x7e020203;
        let p = program(&words);
        assert!(constant_edges(&p, &structure::structure(&p).unwrap()).is_empty());
        let mut words = WORDS;
        words[6] = 0x7d840080;
        words[7] = 0xbf870003;
        let p = program(&words);
        assert!(constant_edges(&p, &structure::structure(&p).unwrap()).is_empty());
    }
}

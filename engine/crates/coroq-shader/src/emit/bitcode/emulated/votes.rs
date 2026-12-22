// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use super::super::{Bin, Module, Op, Term, V, successors};
use super::code;
use super::lanes::Uses;

const PARTS_OF_A_WAVE: [u32; 2] = [0, 1];

impl Module {
    pub(super) fn only_votes(&self, uses: &Uses, compare: u32) -> bool {
        let mut met = vec![compare];
        let mut k = 0;
        while let Some(&i) = met.get(k) {
            k += 1;
            let Some(users) = uses.insts_of(i) else { return false };
            for user in users {
                match self.insts[user as usize].op {
                    Op::Select(..) | Op::Bin(Bin::And | Bin::Or | Bin::Xor, ..) if !met.contains(&user) => met.push(user),
                    Op::Select(..) | Op::Bin(Bin::And | Bin::Or | Bin::Xor, ..) => {}
                    Op::Call(..) if self.op_code(user) == Some(code::BALLOT) => {}
                    _ => return false,
                }
            }
        }
        true
    }

    pub(super) fn for_nobody_at_zero(&self, count: V) -> Option<V> {
        let mut parts = Vec::new();
        let asked = self.counted(count, &mut parts)?;
        PARTS_OF_A_WAVE.iter().all(|part| parts.contains(part)).then_some(asked)
    }

    fn counted(&self, v: V, parts: &mut Vec<u32>) -> Option<V> {
        let V::Inst(i) = v else { return None };
        match &self.insts[i as usize].op {
            Op::Bin(Bin::Or, a, b) => self.both(*a, *b, parts),
            Op::Bin(Bin::Add, a, b) if self.counts_bits(*a).is_some() && self.counts_bits(*b).is_some() => self.both(*a, *b, parts),
            Op::Call(..) => self.counted(self.counts_bits(v)?, parts),
            Op::Extract(V::Inst(vote), part) if self.op_code(*vote) == Some(code::BALLOT) => {
                parts.push(*part);
                self.op_args(*vote).get(1).copied()
            }
            _ => None,
        }
    }

    fn both(&self, a: V, b: V, parts: &mut Vec<u32>) -> Option<V> {
        let (a, b) = (self.counted(a, parts)?, self.counted(b, parts)?);
        (a == b).then_some(a)
    }

    fn counts_bits(&self, v: V) -> Option<V> {
        let V::Inst(i) = v else { return None };
        (self.op_code(i) == Some(code::COUNT_BITS)).then(|| self.op_args(i)[1])
    }

    pub(crate) fn settle_votes(&mut self) {
        let nobody: HashSet<u32> = self
            .blocks_in_order()
            .into_iter()
            .flat_map(|b| self.blocks[b].body.iter().copied())
            .filter(|&i| self.op_code(i) == Some(code::BALLOT) && self.of_any_thread(self.op_args(i)[1]) == Some(0))
            .collect();
        if nobody.is_empty() {
            return;
        }
        let zero = self.i32(0);
        let of_nobody = |op: &Op| matches!(op, Op::Extract(V::Inst(vote), _) if nobody.contains(vote));
        let with = (0..self.insts.len() as u32).filter(|&i| of_nobody(&self.insts[i as usize].op)).map(|i| (i, zero)).collect();
        for blk in &mut self.blocks {
            blk.body.retain(|i| !nobody.contains(i));
        }
        self.replace_values(&with);
        while self.settle_branches() {
            self.fold_same_selects();
        }
    }

    fn of_any_thread(&self, v: V) -> Option<u64> {
        self.of_a_thread(v, None, &mut HashMap::new())
    }

    fn settle_branches(&mut self) -> bool {
        let mut settled = false;
        for b in self.blocks_in_order() {
            let Some(Term::CondBr(c, t, f)) = self.blocks[b].term else { continue };
            if let Some(on) = self.of_any_thread(c).filter(|_| t != f) {
                self.blocks[b].term = Some(Term::Br(if on & 1 != 0 { t } else { f }));
                settled = true;
            }
        }
        if settled {
            let order = self.blocks_in_order();
            let next: Vec<Vec<usize>> = (0..self.blocks.len())
                .map(|b| if order.contains(&b) { successors(self.blocks[b].term).to_vec() } else { Vec::new() })
                .collect();
            for b in order {
                for phi in self.blocks[b].phis.clone() {
                    if let Op::Phi(incoming) = &mut self.insts[phi as usize].op {
                        incoming.retain(|x| next[x.1].contains(&b));
                    }
                }
            }
        }
        settled
    }
}

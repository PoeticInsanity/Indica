// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashMap;

use super::{Bin, Cast, Module, Op, RANGE_DEPTH, V};
use crate::emit::bitcode::Inst;

#[cfg(test)]
#[path = "lane_reads_tests.rs"]
mod tests;

const HALF: u64 = 0xFFFF;
const HALF_BITS: u32 = 16;
const HALF_SIGN: u64 = 1 << (HALF_BITS - 1);
const CHOICES: u32 = 4;

const READS: [(&str, i64); 4] = [
    ("dx.op.waveReadLaneAt.i32", 117),
    ("dx.op.waveReadLaneFirst.i32", 118),
    ("dx.op.quadReadLaneAt.i32", 122),
    ("dx.op.quadOp.i32", 123),
];

thread_local! {
    static HELD_OFF: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn with_halves_read_as_they_are<T>(f: impl FnOnce() -> T) -> T {
    crate::emit::held_while(&HELD_OFF, f)
}

impl Module {
    fn half_read(&self, i: u32) -> Option<V> {
        let Op::Call(f, args) = &self.insts[i as usize].op else { return None };
        let &[code, value, ..] = &args[..] else { return None };
        let name = self.funcs[*f as usize].name.as_str();
        let reads = READS.iter().any(|read| read.0 == name && self.int_value(code) == Some(read.1));
        (reads && !self.a_choice_of_numbers(value, CHOICES) && self.range(value, RANGE_DEPTH).max <= HALF).then_some(value)
    }

    fn a_choice_of_numbers(&self, value: V, choices: u32) -> bool {
        let V::Inst(i) = value else {
            return matches!(value, V::Const(_)) && !self.int_k(value).is_some_and(|(_, k)| (HALF_SIGN..=HALF).contains(&k));
        };
        match &self.insts[i as usize].op {
            Op::Cast(Cast::ZExt, from) => self.int_bits(self.type_of(*from)) == Some(1),
            Op::Select(_, yes, no) => choices > 0 && [yes, no].into_iter().all(|&v| self.a_choice_of_numbers(v, choices - 1)),
            _ => false,
        }
    }

    fn whole_beneath(&self, mut value: V) -> Option<(V, u32)> {
        let mut kept = u32::MAX;
        while let V::Inst(i) = value {
            let under = match &self.insts[i as usize].op {
                Op::Bin(Bin::And, a, b) => match (self.int_k(*a), self.int_k(*b)) {
                    (_, Some((_, k))) => Some((*a, k as u32)),
                    (Some((_, k)), _) => Some((*b, k as u32)),
                    _ => None,
                },
                Op::Bin(Bin::LShr, V::Inst(shifted), by) => match (&self.insts[*shifted as usize].op, self.int_k(*by)) {
                    (Op::Bin(Bin::Shl, a, up), Some((_, k))) if self.int_k(*up).map(|up| up.1) == Some(k) && k < 32 => {
                        Some((*a, u32::MAX >> k))
                    }
                    _ => None,
                },
                Op::Call(f, args) if self.umin(*f, args) => match self.int_k(args[2]) {
                    Some((_, k)) if self.range(args[1], RANGE_DEPTH).max <= k => Some((args[1], u32::MAX)),
                    _ => None,
                },
                _ => None,
            };
            let Some((under, mask)) = under else { break };
            (value, kept) = (under, kept & mask);
        }
        (self.range(value, RANGE_DEPTH).max > HALF).then_some((value, kept))
    }

    pub(crate) fn whole_lane_reads(&mut self) -> usize {
        if HELD_OFF.get() {
            return 0;
        }
        let reached = self.reached();
        let bodies = self.blocks.iter().zip(&reached).filter(|(_, reached)| **reached);
        let halves: Vec<(u32, V)> =
            bodies.flat_map(|(block, _)| &block.body).filter_map(|&i| Some((i, self.half_read(i)?))).collect();
        if halves.is_empty() {
            return 0;
        }
        let word = self.int(32);
        let mut before: HashMap<u32, Vec<u32>> = HashMap::with_capacity(halves.len());
        for (i, value) in halves {
            let mut made = Vec::with_capacity(2);
            let (asked, bin, k) = match self.whole_beneath(value) {
                Some((under, kept)) => (under, Bin::And, kept),
                None => {
                    let k = self.i32(HALF_BITS);
                    let raised = self.insts.len() as u32;
                    made.push(raised);
                    self.insts.push(Inst { ty: word, op: Op::Bin(Bin::Shl, value, k) });
                    (V::Inst(raised), Bin::LShr, HALF_BITS)
                }
            };
            let mut read = self.insts[i as usize].op.clone();
            if let Op::Call(_, args) = &mut read {
                args[1] = asked;
            }
            let whole = self.insts.len() as u32;
            made.push(whole);
            self.insts.push(Inst { ty: word, op: read });
            let k = self.i32(k);
            self.insts[i as usize].op = Op::Bin(bin, V::Inst(whole), k);
            before.insert(i, made);
        }
        for block in &mut self.blocks {
            if block.body.iter().any(|i| before.contains_key(i)) {
                let body = std::mem::take(&mut block.body);
                for i in body {
                    block.body.extend(before.get(&i).into_iter().flatten());
                    block.body.push(i);
                }
            }
        }
        before.len()
    }
}

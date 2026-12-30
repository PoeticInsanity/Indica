// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Module, Op, Term, Ty, TypeDef, V, for_each_operand};

struct Crossing {
    numbers: Vec<u32>,
    values: Vec<u32>,
}

impl Crossing {
    fn number(&mut self, value: u32) -> u32 {
        let known = &mut self.numbers[value as usize];
        if *known == u32::MAX {
            *known = self.values.len() as u32;
            self.values.push(value);
        }
        *known
    }
}

impl Module {
    fn dwords(&self, t: Ty) -> u32 {
        match &self.types[t.0 as usize] {
            TypeDef::Void | TypeDef::Func(..) => 0,
            TypeDef::Int(1) => 0,
            TypeDef::Int(bits) => bits.div_ceil(32),
            TypeDef::Double => 2,
            TypeDef::Half | TypeDef::Float | TypeDef::Ptr(..) => 1,
            TypeDef::Struct(_, fields) => fields.iter().map(|&f| self.dwords(f)).sum(),
            TypeDef::Array(n, e) | TypeDef::Vector(n, e) => n * self.dwords(*e),
        }
    }

    pub(crate) fn peak_live(&self) -> u32 {
        let reached = self.reached();
        let used = self.live();
        let n = self.insts.len();
        let weight: Vec<u32> = (0..n).map(|i| if used[i] { self.dwords(self.insts[i].ty) } else { 0 }).collect();
        let counted = |v: V| match v {
            V::Inst(j) if weight[j as usize] > 0 => Some(j),
            _ => None,
        };
        let blocks = self.blocks.len();
        let mut crossing = Crossing { numbers: vec![u32::MAX; n], values: Vec::new() };
        let mut reads: Vec<Vec<u32>> = vec![Vec::new(); blocks];
        let mut joins: Vec<Vec<u32>> = vec![Vec::new(); blocks];
        let mut made = vec![usize::MAX; n];
        for b in (0..blocks).filter(|&b| reached[b]) {
            let blk = &self.blocks[b];
            for &p in &blk.phis {
                made[p as usize] = b;
                if let Op::Phi(incoming) = &self.insts[p as usize].op
                    && used[p as usize]
                {
                    for &(v, from) in incoming.iter().filter(|(_, from)| *from < blocks) {
                        joins[from].extend(counted(v).map(|j| crossing.number(j)));
                    }
                }
            }
            for &i in &blk.body {
                for_each_operand(&self.insts[i as usize].op, |v| {
                    reads[b].extend(counted(v).filter(|&j| made[j as usize] != b).map(|j| crossing.number(j)));
                });
                made[i as usize] = b;
            }
            if let Some(Term::CondBr(c, ..)) = blk.term {
                reads[b].extend(counted(c).filter(|&j| made[j as usize] != b).map(|j| crossing.number(j)));
            }
        }
        let words = crossing.values.len().div_ceil(64);
        let mut live_in = vec![0u64; blocks * words];
        let after = |live_in: &[u64], b: usize, row: &mut Vec<u64>| {
            row.clear();
            row.resize(words, 0);
            let next = match self.blocks[b].term {
                Some(Term::Br(t)) => [Some(t), None],
                Some(Term::CondBr(_, t, f)) => [Some(t), Some(f)],
                Some(Term::Ret) | None => [None; 2],
            };
            for s in next.into_iter().flatten() {
                row.iter_mut().zip(&live_in[s * words..][..words]).for_each(|(a, b)| *a |= b);
            }
            for &k in &joins[b] {
                row[k as usize / 64] |= 1 << (k % 64);
            }
        };
        let mut row = Vec::with_capacity(words);
        let mut changed = true;
        while changed {
            changed = false;
            for b in (0..blocks).rev().filter(|&b| reached[b]) {
                after(&live_in, b, &mut row);
                let blk = &self.blocks[b];
                for &i in blk.phis.iter().chain(&blk.body) {
                    let k = crossing.numbers[i as usize];
                    if k != u32::MAX {
                        row[k as usize / 64] &= !(1 << (k % 64));
                    }
                }
                for &k in &reads[b] {
                    row[k as usize / 64] |= 1 << (k % 64);
                }
                let held = &mut live_in[b * words..][..words];
                if *held != row[..] {
                    held.copy_from_slice(&row);
                    changed = true;
                }
            }
        }
        let mut peak = 0u32;
        let mut live = vec![usize::MAX; n];
        for b in (0..blocks).filter(|&b| reached[b]) {
            let blk = &self.blocks[b];
            let mut total = 0u32;
            after(&live_in, b, &mut row);
            for (w, &word) in row.iter().enumerate() {
                let mut left = word;
                while left != 0 {
                    let j = crossing.values[w * 64 + left.trailing_zeros() as usize] as usize;
                    left &= left - 1;
                    live[j] = b;
                    total += weight[j];
                }
            }
            let read = |v: V, live: &mut Vec<usize>, total: &mut u32| {
                if let Some(j) = counted(v)
                    && live[j as usize] != b
                {
                    live[j as usize] = b;
                    *total += weight[j as usize];
                }
            };
            if let Some(Term::CondBr(c, ..)) = blk.term {
                read(c, &mut live, &mut total);
            }
            for &i in blk.body.iter().rev() {
                peak = peak.max(total);
                if live[i as usize] == b {
                    live[i as usize] = usize::MAX;
                    total -= weight[i as usize];
                }
                for_each_operand(&self.insts[i as usize].op, |v| read(v, &mut live, &mut total));
            }
            peak = peak.max(total);
        }
        peak
    }
}

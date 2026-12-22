// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::super::{Attr, Cast, Module, Op, V};
use super::lanes::LaneRead;
use super::code;

const MERGES: [i64; 2] = [119, 120];

impl Module {
    pub(crate) fn read_own_values_and_note(&mut self) -> Vec<LaneRead> {
        loop {
            let g = self.graph();
            let varying = self.varying_in(&g);
            let mut reads = self.lane_reads(&g, &varying);
            if reads.settled() {
                return reads.left;
            }
            let alike = if reads.voted.is_empty() { std::mem::take(&mut reads.alike) } else { Vec::new() };
            let others: Vec<(u32, V)> = self.own_values(reads).into_iter().collect();
            self.note("noted", &alike, &others);
            self.fold_same_selects();
            self.settle_votes();
        }
    }

    pub(crate) fn alone_in_its_wave(&mut self, votes_say_apart: bool) -> bool {
        let mut voted = false;
        loop {
            let g = self.graph();
            let varying = self.varying_in(&g);
            let mut reads = self.lane_reads(&g, &varying);
            if reads.settled() {
                break;
            }
            for (_, equal) in &mut reads.voted {
                voted = true;
                *equal ^= votes_say_apart;
            }
            let with = self.own_values(reads);
            self.replace_values(&with);
            self.fold_same_selects();
        }
        let merged: Vec<(u32, V)> = MERGES.into_iter().flat_map(|c| self.call_named(c)).map(|(i, args)| (i, args[1])).collect();
        self.note("merged", &merged, &[]);
        let mut with: HashMap<u32, V> = HashMap::new();
        let (int, zero) = (self.int(32), self.i32(0));
        for (vote, args) in self.call_named(code::BALLOT) {
            let block = (0..self.blocks.len()).find(|&b| self.blocks[b].body.contains(&vote)).expect("a vote in a block");
            let place = self.blocks[block].body.iter().position(|&i| i == vote).expect("a vote in its block");
            let mine = self.cast(block, Cast::ZExt, args[1], int);
            let made = self.blocks[block].body.pop().expect("made above");
            self.blocks[block].body.insert(place, made);
            for i in 0..self.insts.len() as u32 {
                if let Op::Extract(V::Inst(of), part) = self.insts[i as usize].op
                    && of == vote
                {
                    with.insert(i, if part == 0 { mine } else { zero });
                }
            }
        }
        self.replace_values(&with);
        voted
    }

    pub(crate) fn note(&mut self, name: &str, noted: &[(u32, V)], others: &[(u32, V)]) {
        let with: HashMap<u32, V> = noted.iter().chain(others).copied().collect();
        let mut kept: Vec<(usize, u32)> = Vec::new();
        for (b, blk) in self.blocks.iter().enumerate() {
            kept.extend(blk.body.iter().filter(|i| noted.iter().any(|a| a.0 == **i)).map(|&i| (b, i)));
        }
        for &(_, i) in &kept {
            let Op::Call(f, _) = self.insts[i as usize].op else { continue };
            let (ty, attr) = (self.funcs[f as usize].ty, self.funcs[f as usize].attr);
            let V::Func(own) = self.function(&format!("{name}.{i}"), ty, attr, false) else { continue };
            if let Op::Call(f, _) = &mut self.insts[i as usize].op {
                *f = own;
            }
        }
        let mut order: Vec<Vec<u32>> = self.blocks.iter().map(|b| b.body.clone()).collect();
        self.replace_values(&with);
        for (b, _) in &kept {
            let body = std::mem::take(&mut order[*b]);
            if !body.is_empty() {
                let stays = |i: &u32| !with.contains_key(i) || kept.contains(&(*b, *i));
                self.blocks[*b].body = body.into_iter().filter(stays).collect();
            }
        }
    }

    pub(crate) fn like(&mut self, i: u32, bits: u32) -> V {
        if self.type_of(V::Inst(i)) == self.float() { self.f32(bits) } else { self.i32(bits) }
    }

    pub(crate) fn read_whole(&mut self) {
        let all = self.i8(15);
        for (i, _) in self.call_named(139) {
            if let Op::Call(_, args) = &mut self.insts[i as usize].op {
                args[4] = all;
            }
        }
    }

    pub(crate) fn call_named(&self, wanted: i64) -> Vec<(u32, Vec<V>)> {
        self.analyze()
            .0
            .into_iter()
            .flat_map(|b| self.blocks[b].body.iter())
            .filter(|&&i| self.op_code(i) == Some(wanted))
            .map(|&i| (i, self.op_args(i)))
            .collect()
    }

    pub(crate) fn note_group_loads(&mut self) -> Vec<u32> {
        let mut out = Vec::new();
        for i in self.analyze().0.into_iter().flat_map(|b| self.blocks[b].body.clone()).collect::<Vec<_>>() {
            let Op::Load(p) = self.insts[i as usize].op else { continue };
            let Some((_, place)) = Some(p).filter(|&p| self.in_group_memory(p)).and_then(|p| self.place_in_the_group(p)) else { continue };
            let ty = self.insts[i as usize].ty;
            let zero = self.i32(0);
            let V::Func(f) = self.function(&format!("place.{i}"), ty, Some(Attr::NoUnwind), false) else { continue };
            self.insts[i as usize].op = Op::Call(f, vec![zero, place]);
            out.push(i);
        }
        out
    }
}

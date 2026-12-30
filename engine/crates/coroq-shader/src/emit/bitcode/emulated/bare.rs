// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::ops::RangeInclusive;

use super::super::{Attr, Bin, Cast, Const, Module, Op, Term, V, pred, successors};
use super::weights::MEET_THE_QUAD;
use super::{Graph, WAVE, code};

const TURNS: u32 = 24;
const LARGEST: u32 = 7;
const LARGEST_OF_A_MESH: u32 = u32::MAX;
const LARGEST_OF_A_LIST: u32 = 3 << 20 | 3;
const ACTIVE_OP: i64 = 119;
const LEAST: i64 = 2;
const STEPS: u32 = 1023;
const OF_THE_PROGRAM: [RangeInclusive<i64>; 6] = [4..=56, 82..=92, 101..=102, 110..=138, 162..=167, 219..=222];
const OF_A_MESH: [RangeInclusive<i64>; 3] =
    [code::BARRIER..=code::BARRIER, code::THREAD_ID..=code::FLAT_THREAD, code::MESH_COUNTS..=code::MESH_PRIMITIVE];
const COUNTED_LANES: RangeInclusive<i64> = 135..=136;
const SINE: u32 = 13;
const ACROSS: u32 = 83;
const DOWN: u32 = 84;

fn mixed(x: u32) -> u32 {
    let x = x.wrapping_mul(0x9e37_79b1);
    let x = (x ^ x >> 15).wrapping_mul(0x85eb_ca77);
    x ^ x >> 13
}

#[derive(Clone, Copy)]
struct Asked {
    number: V,
    place: Option<V>,
}

pub(crate) struct Plan {
    by_all: HashSet<u32>,
    floats: HashSet<(u32, Option<u32>)>,
    pub(crate) lists: bool,
}

impl Module {
    pub(crate) fn mix(&mut self, b: usize, x: V) -> V {
        let mut x = x;
        for (by, shift) in [(0x9e37_79b1, 15), (0x85eb_ca77, 13)] {
            let (by, shift) = (self.i32(by), self.i32(shift));
            x = self.bin(b, Bin::Mul, x, by);
            let high = self.bin(b, Bin::LShr, x, shift);
            x = self.bin(b, Bin::Xor, x, high);
        }
        x
    }

    fn unary(&mut self, b: usize, code: u32, x: V) -> V {
        let (word, float) = (self.int(32), self.float());
        let ty = self.func_ty(float, vec![word, float]);
        let f = self.function("dx.op.unary.f32", ty, Some(Attr::ReadNone), false);
        let code = self.i32(code);
        self.call(b, f, vec![code, x])
    }

    fn scaled(&mut self, b: usize, x: V, scale: f32, more: f32) -> V {
        let (scale, more) = (self.f32(scale.to_bits()), self.f32(more.to_bits()));
        let x = self.bin(b, Bin::Mul, x, scale);
        self.bin(b, Bin::Add, x, more)
    }

    fn number_of(&self, constant: u32) -> u32 {
        match &self.consts[constant as usize].1 {
            Const::Int(n) => *n as u32,
            Const::Float(bits) => *bits,
            Const::Undef => 0,
            Const::Aggregate(fields) => fields.iter().fold(1, |n, &field| mixed(n ^ self.number_of(field))),
        }
    }

    fn asked(&mut self, b: usize, i: u32, known: &HashMap<u32, Asked>, (seed, by_all): (u32, bool)) -> Result<Asked, String> {
        let code = self.op_code(i).unwrap_or(0);
        let (word, bit, wide, float) = (self.int(32), self.int(1), self.int(64), self.float());
        let mut fixed = mixed(code as u32 ^ seed << 16);
        let mut number: Option<V> = None;
        let mut place: Option<V> = None;
        for (at, &arg) in self.op_args(i).iter().enumerate().skip(1) {
            let part = match arg {
                V::Const(c) => {
                    fixed = mixed(fixed ^ self.number_of(c).wrapping_add(at as u32));
                    continue;
                }
                V::Inst(from) if known.contains_key(&from) => known[&from].number,
                V::Inst(_) if self.type_of(arg) == word => arg,
                V::Inst(_) if self.type_of(arg) == bit => self.cast(b, Cast::ZExt, arg, word),
                V::Inst(_) if self.type_of(arg) == wide => {
                    let half = self.int_const(wide, 32);
                    let high = self.bin(b, Bin::LShr, arg, half);
                    let [low, high] = [arg, high].map(|half| self.cast(b, Cast::Trunc, half, word));
                    let low = self.mix(b, low);
                    self.bin(b, Bin::Xor, low, high)
                }
                V::Inst(_) if self.type_of(arg) == float => {
                    let own = self.scaled(b, arg, 1.1 + 0.6 * at as f32, 0.0);
                    place = Some(place.map_or(own, |place| self.bin(b, Bin::Add, place, own)));
                    continue;
                }
                _ => return Err(format!("operation {code} with a value of another type")),
            };
            let next = number.map_or(part, |number| self.bin(b, Bin::Xor, number, part));
            number = Some(self.mix(b, next));
        }
        if let Some(x) = place.filter(|_| by_all && MEET_THE_QUAD.contains(&code)) {
            let [across, down] = [ACROSS, DOWN].map(|code| self.unary(b, code, x));
            let sum = self.bin(b, Bin::Add, across, down);
            let sum = self.scaled(b, sum, 0.5, 0.0);
            place = Some(self.bin(b, Bin::Add, x, sum));
        }
        let fixed = self.i32(fixed);
        let number = number.map_or(fixed, |number| self.bin(b, Bin::Xor, number, fixed));
        Ok(Asked { number, place })
    }

    fn answer(&mut self, b: usize, asked: Asked, part: u32, (i, as_float, largest): (u32, bool, u32)) -> Result<V, String> {
        let ty = self.insts[i as usize].ty;
        let (word, bit, wide, float) = (self.int(32), self.int(1), self.int(64), self.float());
        let own = self.i32(part.wrapping_mul(7919).wrapping_add(1));
        let own = self.bin(b, Bin::Add, asked.number, own);
        let own = self.mix(b, own);
        if ty == bit {
            let one = self.i32(1);
            let low = self.bin(b, Bin::And, own, one);
            return Ok(self.cmp(b, pred::EQ, low, one));
        }
        if ty == wide {
            return Ok(self.cast(b, Cast::ZExt, own, wide));
        }
        if ty != word && ty != float {
            return Err("an answer that is neither a word nor a float".to_owned());
        }
        if ty == word && !as_float {
            let most = self.i32(largest);
            return Ok(self.bin(b, Bin::And, own, most));
        }
        let most = self.i32(STEPS);
        let own = self.bin(b, Bin::And, own, most);
        let own = self.cast(b, Cast::UiToFp, own, float);
        let value = match asked.place {
            None => self.scaled(b, own, 1.0 / STEPS as f32, 0.0),
            Some(place) => {
                let phase = self.scaled(b, own, TAU / STEPS as f32, 0.0);
                let sum = self.bin(b, Bin::Add, place, phase);
                let wave = self.unary(b, SINE, sum);
                self.scaled(b, wave, 0.5, 0.5)
            }
        };
        Ok(if ty == word { self.cast(b, Cast::Bitcast, value, word) } else { value })
    }

    pub(crate) fn plan_of_answers(&mut self) -> Plan {
        let (g, float) = (self.graph(), self.float());
        let mut plan = Plan { by_all: HashSet::new(), floats: HashSet::new(), lists: false };
        for &b in &g.rpo {
            let by_all = g.follows(b, 0);
            for &i in &self.blocks[b].body {
                if by_all {
                    plan.by_all.insert(i);
                }
                if let Op::Cast(Cast::Bitcast, V::Inst(of)) = self.insts[i as usize].op
                    && self.insts[i as usize].ty == float
                {
                    plan.floats.insert(match self.insts[of as usize].op {
                        Op::Extract(V::Inst(of), part) => (of, Some(part)),
                        _ => (of, None),
                    });
                }
            }
        }
        plan
    }

    pub(crate) fn answer_by_itself(&mut self, plan: &Plan, of_a_mesh: bool, seed: u32) -> Result<bool, String> {
        let ends = self.end_every_loop();
        let largest = match (of_a_mesh, plan.lists) {
            (true, _) => LARGEST_OF_A_MESH,
            (_, true) => LARGEST_OF_A_LIST,
            _ => LARGEST,
        };
        let g = self.graph();
        let mut parts: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for &i in g.rpo.iter().flat_map(|&b| &self.blocks[b].body) {
            if let Op::Extract(V::Inst(of), part) = self.insts[i as usize].op {
                parts.entry(of).or_default().push((i, part));
            }
        }
        let void = self.void();
        let mut known: HashMap<u32, Asked> = HashMap::new();
        let mut with: HashMap<u32, V> = HashMap::new();
        for &b in &g.rpo {
            for i in self.take_body(b) {
                if matches!(self.insts[i as usize].op, Op::Extract(V::Inst(of), _) if known.contains_key(&of)) {
                    continue;
                }
                let of_lanes = |code| of_a_mesh && (WAVE.contains(&code) || COUNTED_LANES.contains(&code));
                let own = |code| {
                    let one_of = |all: &[RangeInclusive<i64>]| all.iter().any(|own| own.contains(&code));
                    one_of(&OF_THE_PROGRAM) || of_a_mesh && one_of(&OF_A_MESH)
                };
                if self.op_code(i).is_some_and(of_lanes) {
                    if self.op_code(i) != Some(code::READ_LANE_FIRST) {
                        return Err("a program that asks the other lanes".to_owned());
                    }
                    with.insert(i, self.op_args(i)[1]);
                    continue;
                }
                if self.op_code(i).is_none_or(own) {
                    self.put_back(b, i);
                    continue;
                }
                if self.insts[i as usize].ty == void {
                    continue;
                }
                let asked = self.asked(b, i, &known, (seed, plan.by_all.contains(&i)))?;
                known.insert(i, asked);
                if let Some(parts) = parts.get(&i) {
                    for &(place, part) in parts {
                        let value = self.answer(b, asked, part, (place, plan.floats.contains(&(i, Some(part))), largest))?;
                        with.insert(place, value);
                    }
                } else if self.is_a_number(i) {
                    let value = self.answer(b, asked, 0, (i, plan.floats.contains(&(i, None)), largest))?;
                    with.insert(i, value);
                }
            }
        }
        self.replace_values(&with);
        Ok(ends)
    }

    pub(crate) fn end_lists_at_once(&mut self) {
        let nobody = self.i32(u32::MAX);
        let least = |args: &[V]| self.int_value(args[2]) == Some(LEAST) && self.int_value(args[3]) == Some(1);
        let votes = self.call_named(ACTIVE_OP);
        let with = votes.into_iter().filter(|(_, args)| least(args)).map(|(vote, _)| (vote, nobody)).collect();
        self.replace_values(&with);
    }

    fn is_a_number(&mut self, i: u32) -> bool {
        let ty = self.insts[i as usize].ty;
        [self.int(32), self.int(1), self.int(64), self.float()].contains(&ty)
    }

    fn turns(&self, g: &Graph, header: usize, latches: &[usize]) -> Vec<usize> {
        let mut inside = vec![header];
        let mut work: Vec<usize> = latches.to_vec();
        while let Some(b) = work.pop() {
            if !inside.contains(&b) {
                inside.push(b);
                work.extend(&g.preds[b]);
            }
        }
        inside
    }

    fn end_every_loop(&mut self) -> bool {
        let g = self.graph();
        let mut all = true;
        for &header in &g.rpo {
            let latches: Vec<usize> = g.preds[header].iter().copied().filter(|&from| g.dominates(header, from)).collect();
            if latches.is_empty() {
                continue;
            }
            let inside = self.turns(&g, header, &latches);
            let leaves = |b: usize| {
                let Some(Term::CondBr(c, t, f)) = self.blocks[b].term else { return None };
                let out = [t, f].map(|to| !inside.contains(&to));
                (out[0] != out[1] && latches.iter().all(|&latch| g.dominates(b, latch))).then_some((b, c, t, f, out[0]))
            };
            let Some((exit, c, t, f, on_true)) = g.rpo.iter().filter(|b| inside.contains(b)).find_map(|&b| leaves(b)) else {
                all = false;
                continue;
            };
            let word = self.int(32);
            let (zero, one, most) = (self.i32(0), self.i32(1), self.i32(TURNS));
            let turn = self.phi(header, word);
            let next = self.bin(header, Bin::Add, turn, one);
            let incoming = g.preds[header].iter().map(|&from| (if latches.contains(&from) { next } else { zero }, from)).collect();
            self.set_phi(turn, incoming);
            let c = if on_true {
                let done = self.cmp(exit, pred::IUGE, turn, most);
                self.bin(exit, Bin::Or, c, done)
            } else {
                let more = self.cmp(exit, pred::IULT, turn, most);
                self.bin(exit, Bin::And, c, more)
            };
            self.terminate(exit, Term::CondBr(c, t, f));
        }
        debug_assert!(g.rpo.iter().all(|&b| successors(self.blocks[b].term).iter().all(|&to| to < self.blocks.len())));
        all
    }
}

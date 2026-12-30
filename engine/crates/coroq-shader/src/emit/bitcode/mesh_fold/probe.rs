// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::super::opt::{Effect, effect};
use super::super::{Attr, Bin, Cast, Const, Module, Op, Term, Ty, TypeDef, V, code, for_each_operand, opt, pred, successors};
use super::{Folded, Why};

const SPREAD: u32 = 0x9e37_79b1;
const SIZES: [u32; 4] = [0xffff, 4095, 63, 63];
const FIELDS: u32 = 0x0020_4081;
const PACKED: [u32; 4] = [127 * FIELDS, 127 * FIELDS, 63 * FIELDS, 31 * FIELDS];
const LOOSE: u32 = 0x83ff_ffff;
const QUARTER: u32 = 0x3e80_0000;
const ROUNDS: u32 = 7;
const MATHS: std::ops::RangeInclusive<i64> = 6..=56;
pub(crate) const WINDOW: u32 = 8192;

thread_local! {
    static TWICE: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) };
}

pub(in crate::emit) fn made_twice(with: &HashMap<u32, V>) {
    let copy = |(&i, &with): (&u32, &V)| if let V::Inst(copy) = with { Some((i, copy)) } else { None };
    TWICE.set(with.iter().filter_map(copy).collect());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Number,
    Word,
    Rounds,
}

#[derive(Debug, Clone)]
pub(crate) struct Served {
    pub kept: Range<u32>,
    pub low: Option<(u32, V)>,
    pub zeros: (V, V),
    pub salt: u32,
}

impl Module {
    pub(crate) fn made(&self) -> u32 {
        self.insts.len() as u32
    }

    pub(crate) fn is_constant(&self, v: V) -> bool {
        matches!(v, V::Const(_))
    }

    pub(crate) fn counts_known(&self) -> Option<([(bool, Option<i64>); 2], u32)> {
        let placed: Vec<u32> =
            self.blocks_in_order().into_iter().flat_map(|b| self.blocks[b].body.iter().copied()).collect();
        let call = placed.iter().find(|&&i| self.op_code(i) == Some(code::MESH_COUNTS))?;
        let args = self.op_args(*call);
        let written = |&&i: &&u32| {
            matches!(self.op_code(i), Some(code::MESH_INDICES | code::MESH_VERTEX | code::MESH_PRIMITIVE))
        };
        let known = [args[1], args[2]].map(|v| (self.known(v, &mut HashSet::new()), self.int_value(v)));
        Some((known, placed.iter().filter(written).count() as u32))
    }

    fn known(&self, v: V, seen: &mut HashSet<u32>) -> bool {
        let V::Inst(i) = v else { return self.is_constant(v) };
        if !seen.insert(i) {
            return true;
        }
        let op = &self.insts[i as usize].op;
        let mut known = match op {
            Op::Call(f, _) => {
                effect(&self.funcs[*f as usize]) == Effect::Pure && self.op_code(i).is_some_and(|c| MATHS.contains(&c))
            }
            Op::Load(_) | Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => false,
            _ => true,
        };
        if known {
            for_each_operand(op, |v| known &= matches!(v, V::Func(_)) || self.known(v, seen));
        }
        known
    }

    pub(crate) fn call_again(&mut self, b: usize, i: u32, args: Vec<V>) {
        if let Op::Call(f, _) = self.insts[i as usize].op {
            self.call(b, V::Func(f), args);
        }
    }

    pub(crate) fn load_word(&mut self, b: usize, from: V, at: V) -> V {
        self.load_words(b, from, at, 1)[0]
    }

    pub(crate) fn load_words(&mut self, b: usize, from: V, at: V, count: u32) -> Vec<V> {
        let word = self.int(32);
        let ret = self.named_struct("dx.types.ResRet.i32", vec![word; 5]);
        let args = vec![self.i32(139), from, at, self.undef(word), self.i8((1 << count) - 1), self.i32(4)];
        let params = args.iter().map(|&a| self.type_of(a)).collect();
        let ty = self.func_ty(ret, params);
        self.ptr(ty);
        let f = self.function("dx.op.rawBufferLoad.i32", ty, Some(Attr::ReadOnly), false);
        let r = self.call(b, f, args);
        (0..count).map(|k| self.extract(b, r, k)).collect()
    }

    pub(crate) fn swept(&mut self) {
        self.forget_unused();
        self.optimise_in(opt::DEAD, false);
    }

    pub(crate) fn unlooped(&mut self, folded: &Folded) -> Result<(), Why> {
        let latch = folded.latch as usize;
        let Some(Term::CondBr(V::Inst(again), header, out)) = self.blocks[latch].term else { return Err("no loop") };
        let Op::Cmp(_, _, limit) = self.insts[again as usize].op else { return Err("no limit") };
        let before = (0..self.blocks.len())
            .find(|&b| matches!(self.blocks[b].term, Some(Term::Br(to)) if to == header) && b != latch)
            .ok_or("no way in")?;
        let zero = self.i32(0);
        let base = std::mem::take(&mut self.blocks[header].phis);
        self.replace_values(&base.into_iter().map(|p| (p, zero)).collect());
        let lane = self.blocks[before].body.iter().copied().find(|&i| self.is_thread(i)).ok_or("no thread")?;
        let within = self.cmp(before, pred::IULT, V::Inst(lane), limit);
        self.blocks[before].term = Some(Term::CondBr(within, header, out));
        self.blocks[latch].term = Some(Term::Br(out));
        Ok(())
    }

    fn is_thread(&self, i: u32) -> bool {
        matches!(self.op_code(i), Some(code::FLAT_THREAD | code::THREAD_IN_GROUP))
    }

    pub(crate) fn fold_mesh_threads_anyway(&mut self, threads: u32) -> Result<Folded, Why> {
        self.take_requests();
        let plan = self.mesh_fold_plan(None)?;
        self.fold_as_planned(&plan, None, threads)
    }

    pub(crate) fn blind_to_the_copy(&mut self, guard: u32) {
        let no = self.bool(false);
        for i in self.blocks[guard as usize].body.clone() {
            let op = &mut self.insts[i as usize].op;
            if matches!(op, Op::Cmp(..)) {
                *op = Op::Bin(Bin::And, no, no);
            }
        }
    }

    pub(crate) fn has_loops(&self) -> bool {
        self.analyze().0.into_iter().any(|b| self.comes_back(b))
    }

    pub(crate) fn hide_reads(&mut self, served: &Served) -> Result<u32, Why> {
        let opaque = |m: &Module, t: Ty| match &m.types[t.0 as usize] {
            TypeDef::Struct(Some(name), _) => name == "dx.types.Handle",
            _ => false,
        };
        let hidden: Vec<bool> = self
            .funcs
            .iter()
            .map(|f| match &self.types[f.ty.0 as usize] {
                TypeDef::Func(ret, params) => params.iter().chain([ret]).any(|&t| opaque(self, t)),
                _ => false,
            })
            .collect();
        let uses = self.what_reads_are_for();
        let mut words: HashMap<u32, V> = HashMap::new();
        let mut with: HashMap<u32, V> = HashMap::new();
        let mut count = 0;
        for b in self.blocks_in_order() {
            for i in self.take_body(b) {
                match self.insts[i as usize].op.clone() {
                    _ if served.kept.contains(&i) => self.put_back(b, i),
                    Op::Extract(V::Inst(r), k) if words.contains_key(&r) => {
                        let k = self.i32(k.wrapping_add(1).wrapping_mul(0x85eb_ca6b));
                        let h = self.mixed(b, words[&r], k);
                        let v = self.typed(b, h, self.insts[i as usize].ty, uses[i as usize], served)?;
                        with.insert(i, v);
                    }
                    Op::Call(f, args) if hidden[f as usize] => {
                        count += 1;
                        let name = self.funcs[f as usize].name.bytes().fold(7u32, |h, c| h.wrapping_mul(31) ^ u32::from(c));
                        let mut h = self.i32(name ^ served.salt);
                        for a in args {
                            let w = self.word_for(b, a, &words)?;
                            h = self.mixed(b, h, w);
                        }
                        let (ty, (from, base)) = (self.insts[i as usize].ty, served.zeros);
                        if !opaque(self, ty) {
                            let window = self.i32(WINDOW - 4);
                            let at = self.bin(b, Bin::And, h, window);
                            let at = self.bin(b, Bin::Add, at, base);
                            let nothing = self.load_word(b, from, at);
                            h = self.bin(b, Bin::Xor, h, nothing);
                        }
                        if matches!(self.types[ty.0 as usize], TypeDef::Struct(..)) {
                            words.insert(i, h);
                        } else {
                            let v = self.typed(b, h, ty, uses[i as usize], served)?;
                            with.insert(i, v);
                        }
                    }
                    _ => self.put_back(b, i),
                }
            }
        }
        self.replace_values(&with);
        Ok(count)
    }

    fn what_reads_are_for(&self) -> Vec<Use> {
        let passes = |i: u32| matches!(self.insts[i as usize].op, Op::Cast(Cast::Bitcast, _) | Op::Phi(_) | Op::Select(..));
        let mut uses = vec![Use::Number; self.insts.len()];
        let mut work = Vec::new();
        let seen = |uses: &mut Vec<Use>, work: &mut Vec<u32>, v: V, now: Use| {
            if let V::Inst(j) = v
                && uses[j as usize] < now
            {
                uses[j as usize] = now;
                work.push(j);
            }
        };
        for &i in self.blocks.iter().flat_map(|b| b.phis.iter().chain(&b.body)).filter(|&&i| !passes(i)) {
            for_each_operand(&self.insts[i as usize].op, |v| {
                if matches!(v, V::Inst(j) if matches!(self.types[self.insts[j as usize].ty.0 as usize], TypeDef::Int(_))) {
                    seen(&mut uses, &mut work, v, Use::Word);
                }
            });
        }
        self.ends_of_rounds().into_iter().for_each(|v| seen(&mut uses, &mut work, v, Use::Rounds));
        let scales = |i: u32| match self.insts[i as usize].op {
            Op::Bin(Bin::And, _, by) => self.int_value(by).is_some_and(|mask| !(0..64).contains(&mask)),
            Op::Bin(Bin::Add | Bin::Mul | Bin::Shl | Bin::LShr, _, by) => self.is_constant(by),
            _ => false,
        };
        while let Some(i) = work.pop() {
            let now = uses[i as usize];
            if passes(i) || now == Use::Rounds && scales(i) {
                for_each_operand(&self.insts[i as usize].op, |v| seen(&mut uses, &mut work, v, now));
            }
        }
        for (i, copy) in TWICE.take().into_iter().filter(|x| (x.1 as usize) < self.insts.len()) {
            let most = uses[i as usize].max(uses[copy as usize]);
            (uses[i as usize], uses[copy as usize]) = (most, most);
        }
        uses
    }

    fn ends_of_rounds(&self) -> Vec<V> {
        let tree = self.tree();
        let after = |v: V| match v {
            V::Inst(i) => match self.insts[i as usize].op {
                Op::Bin(Bin::Add, from, by) if self.int_value(by) == Some(1) => Some(from),
                _ => None,
            },
            _ => None,
        };
        let counter = |v: V| match v {
            V::Inst(i) => match &self.insts[i as usize].op {
                Op::Phi(from) => from.iter().any(|&(next, _)| after(next) == Some(v)),
                _ => false,
            },
            _ => false,
        };
        let counts = |v: V| counter(v) || after(v).is_some_and(counter);
        let mut ends = Vec::new();
        for &last in &tree.order {
            for &first in successors(self.blocks[last].term).iter().filter(|&&b| tree.dominates(b, last)) {
                let mut inside = vec![false; self.blocks.len()];
                inside[first] = true;
                let mut work = vec![last];
                while let Some(b) = work.pop() {
                    if !std::mem::replace(&mut inside[b], true) {
                        work.extend(&tree.preds[b]);
                    }
                }
                let mut asked: Vec<V> = Vec::new();
                for b in (0..inside.len()).filter(|&b| inside[b]) {
                    if let Some(Term::CondBr(c, t, f)) = self.blocks[b].term {
                        asked.extend((inside[t] != inside[f]).then_some(c));
                    }
                }
                while let Some(v) = asked.pop() {
                    let V::Inst(i) = v else { continue };
                    match self.insts[i as usize].op {
                        Op::Bin(Bin::Or | Bin::And, x, y) => asked.extend([x, y]),
                        Op::Cmp(_, x, y) if counts(x) => ends.push(y),
                        Op::Cmp(_, x, y) if counts(y) => ends.push(x),
                        _ => {}
                    }
                }
            }
        }
        ends
    }

    fn mixed(&mut self, b: usize, h: V, w: V) -> V {
        let (spread, down) = (self.i32(SPREAD), self.i32(15));
        let x = self.bin(b, Bin::Xor, h, w);
        let x = self.bin(b, Bin::Mul, x, spread);
        let y = self.bin(b, Bin::LShr, x, down);
        self.bin(b, Bin::Xor, x, y)
    }

    fn word_for(&mut self, b: usize, v: V, words: &HashMap<u32, V>) -> Result<V, Why> {
        if let V::Const(c) = v {
            let word = self.constant_word(c);
            return Ok(self.i32(word));
        }
        let V::Inst(i) = v else { return Err("a value of another kind") };
        if let Some(&w) = words.get(&i) {
            return Ok(w);
        }
        let word = self.int(32);
        match self.types[self.type_of(v).0 as usize] {
            TypeDef::Int(32) => Ok(v),
            TypeDef::Int(n) if n < 32 => Ok(self.cast(b, Cast::ZExt, v, word)),
            TypeDef::Float => Ok(self.cast(b, Cast::Bitcast, v, word)),
            _ => Err("a value of another width"),
        }
    }

    fn constant_word(&self, c: u32) -> u32 {
        match &self.consts[c as usize].1 {
            Const::Int(x) => *x as u32,
            Const::Float(x) => *x,
            Const::Undef => 0,
            Const::Aggregate(ids) => ids.iter().fold(ids.len() as u32, |h, &i| h.wrapping_mul(SPREAD) ^ self.constant_word(i)),
        }
    }

    fn typed(&mut self, b: usize, h: V, ty: Ty, used: Use, served: &Served) -> Result<V, Why> {
        match self.types[ty.0 as usize] {
            TypeDef::Int(32) if used == Use::Rounds && served.low.is_none() => {
                let few = self.i32(ROUNDS);
                Ok(self.bin(b, Bin::And, h, few))
            }
            TypeDef::Int(32) => {
                let (down, three) = (self.i32(30), self.i32(3));
                let which = self.bin(b, Bin::LShr, h, down);
                let which = self.bin(b, Bin::And, which, three);
                let sizes = if served.low.is_some() { SIZES } else { PACKED };
                let mut mask = self.i32(sizes[0]);
                for (k, size) in sizes.into_iter().enumerate().skip(1) {
                    let (k, size) = (self.i32(k as u32), self.i32(size));
                    let here = self.cmp(b, pred::EQ, which, k);
                    mask = self.select(b, here, size, mask);
                }
                let v = self.bin(b, Bin::And, h, mask);
                let Some((fixed, low)) = served.low else { return Ok(v) };
                let loose = self.i32(!fixed);
                let v = self.bin(b, Bin::And, v, loose);
                Ok(self.bin(b, Bin::Or, v, low))
            }
            TypeDef::Float => {
                let Some((fixed, given)) = served.low else {
                    if used != Use::Number {
                        let word = self.int(32);
                        let v = self.typed(b, h, word, used, served)?;
                        return Ok(self.cast(b, Cast::Bitcast, v, ty));
                    }
                    let (loose, quarter) = (self.i32(LOOSE), self.i32(QUARTER));
                    let v = self.bin(b, Bin::And, h, loose);
                    let v = self.bin(b, Bin::Add, v, quarter);
                    return Ok(self.cast(b, Cast::Bitcast, v, ty));
                };
                let low = self.i32(0xffff);
                let low = self.bin(b, Bin::And, h, low);
                let x = self.cast(b, Cast::UiToFp, low, ty);
                let (scale, half) = (self.f32((1.0f32 / 256.0).to_bits()), self.f32((-128.0f32).to_bits()));
                let x = self.bin(b, Bin::Mul, x, scale);
                let x = self.bin(b, Bin::Add, x, half);
                let word = self.int(32);
                let (loose, v) = (self.i32(!fixed), self.cast(b, Cast::Bitcast, x, word));
                let v = self.bin(b, Bin::And, v, loose);
                let v = self.bin(b, Bin::Or, v, given);
                Ok(self.cast(b, Cast::Bitcast, v, ty))
            }
            _ => Err("a read of another width"),
        }
    }
}

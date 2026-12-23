use super::{Bin, Cast, Const, Module, Op, Term, TypeDef, V, for_each_operand, successors};
use std::collections::HashMap;

const UAV: i64 = 1 << 12;
const COHERENT: i64 = 1 << 14;

const DISCARD: i64 = 82;
const MEMORY_WRITES: [i64; 5] = [67, 69, 78, 79, 140];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dropped {
    Never,
    Always,
    When(V),
}

impl Module {
    fn intrinsic(&self, value: V) -> Option<(i64, &[V])> {
        let V::Inst(i) = value else { return None };
        let Op::Call(_, args) = &self.insts[i as usize].op else {
            return None;
        };
        Some((self.int_value(*args.first()?)?, &args[1..]))
    }

    pub(super) fn lane_bit(&self, i: u32) -> bool {
        let inst = &self.insts[i as usize];
        matches!(inst.op, Op::Bin(Bin::And | Bin::Or | Bin::Xor, ..))
            && matches!(self.types[inst.ty.0 as usize], TypeDef::Int(1))
    }

    pub(crate) fn vector_slot(&self, index: V) -> bool {
        if matches!(index, V::Const(_)) || matches!(self.intrinsic(index), Some((118, _))) {
            return false;
        }
        let mut todo = vec![index];
        let mut seen = std::collections::HashSet::new();
        while let Some(v) = todo.pop() {
            let V::Inst(i) = v else { continue };
            if !seen.insert(i) {
                continue;
            }
            match self.intrinsic(v) {
                Some((139, _)) => return true,
                Some((118, _)) => continue,
                _ => for_each_operand(&self.insts[i as usize].op, |arg| todo.push(arg)),
            }
        }
        false
    }

    pub(super) fn properties(&self, handle: V) -> Option<(i64, V)> {
        let (216, [_, V::Const(p)]) = self.intrinsic(handle)? else {
            return None;
        };
        let Const::Aggregate(fields) = &self.consts[*p as usize].1 else {
            return None;
        };
        Some((self.int_value(V::Const(fields[0]))?, V::Const(fields[1])))
    }

    pub(super) fn read_only(&self, handle: V) -> bool {
        self.properties(handle).is_some_and(|(kind, _)| kind & UAV == 0)
    }

    fn shares_uavs(&self) -> bool {
        let mut entry = vec![None; self.blocks.len()];
        let mut work = vec![(0, 0u8)];
        while let Some((b, mut state)) = work.pop() {
            if entry[b].is_some_and(|old| old >= state) {
                continue;
            }
            entry[b] = Some(state);
            for &i in &self.blocks[b].body {
                match self.intrinsic(V::Inst(i)) {
                    Some((67 | 69 | 140, _)) => state = state.max(1),
                    Some((78 | 79, _)) => {
                        if state == 2 {
                            return true;
                        }
                        state = 1;
                    }
                    Some((80, [mode]))
                        if state == 1
                            && self
                                .int_value(*mode)
                                .is_some_and(|m| m & 1 != 0 && m & 6 != 0) =>
                    {
                        state = 2;
                    }
                    Some((66 | 68 | 139, [h, ..]))
                        if state == 2 && self.properties(*h).is_some_and(|(k, _)| k & UAV != 0) =>
                    {
                        return true;
                    }
                    _ => {}
                }
            }
            for &next in successors(self.blocks[b].term).iter() {
                work.push((next, state));
            }
        }
        false
    }

    pub(crate) fn coherent_uavs(&mut self) -> bool {
        if !self.func_ids.contains_key("dx.op.barrier") || !self.shares_uavs() {
            return false;
        }
        for i in 0..self.insts.len() {
            let Some((kind, info)) = self.properties(V::Inst(i as u32)) else {
                continue;
            };
            if kind & UAV == 0 {
                continue;
            }
            let Some((_, [_, properties])) = self.intrinsic(V::Inst(i as u32)) else {
                continue;
            };
            let ty = self.type_of(*properties);
            let word = self.i32((kind | COHERENT) as u32);
            let updated = self.aggregate(ty, &[word, info]);
            if let Op::Call(_, args) = &mut self.insts[i].op {
                args[2] = updated;
            }
        }
        true
    }

    pub(crate) fn guard_buffer_dimensions(&mut self) -> bool {
        let reached = self.reached();
        let mut heaps: Vec<u32> = Vec::new();
        for (b, block) in self.blocks.iter().enumerate() {
            if !reached[b] {
                continue;
            }
            for &i in &block.body {
                let Some((72, [handle, ..])) = self.intrinsic(V::Inst(i)) else {
                    continue;
                };
                let Some((kind, _)) = self.properties(*handle) else {
                    continue;
                };
                if !matches!(kind & 0xff, 10..=12) {
                    continue;
                }
                let Some((216, [made, _])) = self.intrinsic(*handle) else {
                    continue;
                };
                let V::Inst(made) = *made else { continue };
                let Some((218, [index, sampler, different])) = self.intrinsic(V::Inst(made)) else {
                    continue;
                };
                if self.int_value(*sampler) != Some(0) || self.int_value(*different) != Some(0) {
                    continue;
                }
                let first = |v: V| matches!(self.intrinsic(v), Some((118, _)));
                let scalar = first(*index)
                    || matches!(self.intrinsic(*index), Some((40, [value, _])) if first(*value))
                    || matches!(index, V::Const(_));
                if !scalar && !heaps.contains(&made) {
                    heaps.push(made);
                }
            }
        }
        if heaps.is_empty() {
            return false;
        }
        let i32t = self.int(32);
        let fty = self.func_ty(i32t, vec![i32t, i32t]);
        let V::Func(lane_first) = self.function("dx.op.waveReadLaneFirst.i32", fty, Some(super::Attr::NoUnwind), false)
        else {
            unreachable!("a function")
        };
        let opcode = self.i32(118);
        let mut before: HashMap<u32, u32> = HashMap::with_capacity(heaps.len());
        for made in heaps {
            let Op::Call(_, args) = &self.insts[made as usize].op else {
                continue;
            };
            let index = args[1];
            let first = self.insts.len() as u32;
            self.insts.push(super::Inst { ty: i32t, op: Op::Call(lane_first, vec![opcode, index]) });
            if let Op::Call(_, args) = &mut self.insts[made as usize].op {
                args[1] = V::Inst(first);
            }
            before.insert(made, first);
        }
        for block in &mut self.blocks {
            if !block.body.iter().any(|i| before.contains_key(i)) {
                continue;
            }
            let body = std::mem::take(&mut block.body);
            for i in body {
                if let Some(&first) = before.get(&i) {
                    block.body.push(first);
                }
                block.body.push(i);
            }
        }
        true
    }

    fn after(&self, block: usize) -> Vec<bool> {
        let mut seen = vec![false; self.blocks.len()];
        let mut work = vec![block];
        while let Some(b) = work.pop() {
            for &next in successors(self.blocks[b].term).iter() {
                if !std::mem::replace(&mut seen[next], true) {
                    work.push(next);
                }
            }
        }
        seen
    }

    pub(crate) fn take_drops(&mut self) -> Option<Vec<(usize, Dropped)>> {
        let reached = self.reached();
        let mut kills: Vec<(usize, V)> = Vec::new();
        for (b, block) in self.blocks.iter().enumerate().filter(|&(b, _)| reached[b]) {
            for &i in &block.body {
                match self.intrinsic(V::Inst(i)) {
                    Some((DISCARD, &[when])) => kills.push((b, when)),
                    Some((op, _)) if MEMORY_WRITES.contains(&op) => return None,
                    _ => {}
                }
            }
        }
        if kills.is_empty() {
            return None;
        }
        let ends: Vec<usize> =
            (0..self.blocks.len()).filter(|&b| reached[b] && matches!(self.blocks[b].term, Some(Term::Ret))).collect();
        let mut whens = vec![Vec::new(); ends.len()];
        for (at, when) in kills {
            let (after, without) = (self.after(at), self.reached_avoiding(at));
            if after[at] {
                return None;
            }
            for (&end, whens) in ends.iter().zip(&mut whens) {
                match (at == end || after[end], !without[end]) {
                    (true, true) if !whens.contains(&when) => whens.push(when),
                    (true, false) => return None,
                    _ => {}
                }
            }
        }
        for b in 0..self.blocks.len() {
            let mut body = std::mem::take(&mut self.blocks[b].body);
            body.retain(|&i| !matches!(self.intrinsic(V::Inst(i)), Some((DISCARD, _))));
            self.blocks[b].body = body;
        }
        let dropped = ends.into_iter().zip(whens).map(|(end, whens)| {
            let mut when = None;
            for v in whens {
                match self.int_value(v) {
                    Some(0) => {}
                    Some(_) => return (end, Dropped::Always),
                    None => when = Some(when.map_or(v, |w| self.bin(end, Bin::Or, w, v))),
                }
            }
            (end, when.map_or(Dropped::Never, Dropped::When))
        });
        Some(dropped.collect())
    }

    pub(crate) fn finite_below(&self, v: V, depth: u32) -> Option<i32> {
        if let Some(bits) = self.float_bits(v) {
            let k = f32::from_bits(bits);
            return k.is_finite().then(|| ((bits >> 23) & 0xFF) as i32 - 126);
        }
        let V::Inst(i) = v else { return None };
        let depth = depth.checked_sub(1)?;
        let inst = &self.insts[i as usize];
        if self.types[inst.ty.0 as usize] != TypeDef::Float {
            return None;
        }
        let of = |x: V| self.finite_below(x, depth);
        let held = |e: i32| (e <= 126).then_some(e);
        match &inst.op {
            Op::Cast(Cast::UiToFp | Cast::SiToFp, x) => match self.types[self.type_of(*x).0 as usize] {
                TypeDef::Int(bits) if bits <= 64 => Some(bits as i32),
                _ => None,
            },
            Op::Cast(Cast::Bitcast, V::Inst(j)) => match self.insts[*j as usize].op {
                Op::Cast(Cast::Bitcast, x) if self.types[self.type_of(x).0 as usize] == TypeDef::Float => of(x),
                _ => None,
            },
            Op::Bin(Bin::Mul, a, b) => held(of(*a)? + of(*b)?),
            Op::Bin(Bin::Add | Bin::Sub, a, b) => held(of(*a)?.max(of(*b)?) + 1),
            Op::Select(_, a, b) => Some(of(*a)?.max(of(*b)?)),
            Op::Call(_, _) => match self.call_of(v)? {
                ("dx.op.unary.f32", [code, x]) => match self.int_value(*code)? {
                    6 => of(*x),
                    7 => Some(0),
                    12 | 13 | 22 => of(*x).map(|_| 0),
                    26..=29 => of(*x).map(|e| e.max(0)),
                    _ => None,
                },
                ("dx.op.binary.f32", [code, a, b]) if matches!(self.int_value(*code)?, 35 | 36) => {
                    Some(of(*a)?.max(of(*b)?))
                }
                ("dx.op.tertiary.f32", [code, a, b, c]) if self.int_value(*code)? == 46 => {
                    let product = held(of(*a)? + of(*b)?)?;
                    held(product.max(of(*c)?) + 1)
                }
                _ => None,
            },
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn uav_properties(&self) -> Vec<i64> {
        self.blocks
            .iter()
            .flat_map(|b| &b.body)
            .filter_map(|&i| self.properties(V::Inst(i)).map(|p| p.0))
            .filter(|kind| kind & UAV != 0)
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn first_lane_before_limit(&self) -> bool {
        self.blocks.iter().flat_map(|b| &b.body).any(|&i| {
            let Some((218, [index, sampler, different])) = self.intrinsic(V::Inst(i)) else {
                return false;
            };
            if self.int_value(*sampler) != Some(0) || self.int_value(*different) != Some(0) {
                return false;
            }
            let Some((40, [value, limit])) = self.intrinsic(*index) else {
                return false;
            };
            if self.int_value(*limit) != Some(4095) {
                return false;
            }
            let value = *value;
            matches!(self.intrinsic(value), Some((118, [slot])) if self.vector_slot(*slot))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emit::amd::{an_rdna2_card, on};
    use crate::emit::bitcode::{Attr, Term, interp, opt, pred};

    const NUMBERS: [u32; 18] = [
        0, 0x8000_0000, 0x3F80_0000, 0xC020_0000, 0x3EAA_AAAB, 0xBE80_0000, 0x7F80_0000, 0xFF80_0000, 0x7FC0_0000, 0x7F80_0001, 1,
        0x8000_0001, 0x0080_0000, 0x8080_0000, 0x7F7F_FFFF, 0xFF7F_FFFF, 0x4B80_0000, 0xB3D0_0000,
    ];

    #[test]
    fn a_value_said_to_be_finite_stays_within_its_bound_for_every_number() {
        let mut said = 0;
        for (code, x) in [6, 7, 12, 13, 22, 26, 27, 28, 29].iter().flat_map(|&code| NUMBERS.map(|x| (code, x))) {
            let mut m = Module::default();
            let (i32t, f32t, b) = (m.int(32), m.float(), m.new_block());
            let out = m.global("out", f32t, 3);
            let fty = m.func_ty(f32t, vec![i32t, f32t]);
            let unary = m.function("dx.op.unary.f32", fty, Some(Attr::ReadNone), false);
            let args = vec![m.i32(code), m.f32(x)];
            let made = m.call(b, unary, args);
            m.store(b, out, made);
            m.terminate(b, Term::Ret);
            let interp::Event::Shared { value, .. } = interp::run(&m, 0).events.remove(0) else { panic!("no store") };
            let value = f32::from_bits(value as u32);
            assert!(code != 7 || m.finite_below(made, 2).is_some(), "saturation is always finite");
            if let Some(bound) = m.finite_below(made, 2) {
                assert!(value.abs() <= 2f32.powi(bound), "operation {code} of {x:08x} gives {value}, said to be within 2^{bound}");
                said += 1;
            }
        }
        assert_eq!(said, 18 + 8 * 14);
    }

    fn copies_left(rdna2: bool) -> [usize; 3] {
        let mut m = Module::default();
        let [entry, then, end] = [(); 3].map(|_| m.new_block());
        let i32t = m.int(32);
        let ptr = m.global("varying", i32t, 3);
        let (zero, seven) = (m.i32(0), m.i32(7));
        let (x, y) = (m.load(entry, ptr), m.load(entry, ptr));
        let bits = [x, y].map(|v| m.cmp(entry, pred::NE, v, zero));
        let made = |m: &mut Module, block: usize| {
            let lane = m.bin(block, Bin::And, bits[0], bits[1]);
            let word = m.bin(block, Bin::And, x, y);
            (lane, word)
        };
        let (first, first_word) = made(&mut m, entry);
        m.terminate(entry, Term::CondBr(first, then, end));
        let copies = [(); 2].map(|_| made(&mut m, then));
        for (lane, word) in copies.into_iter().chain([(first, first_word)]) {
            let kept = m.select(then, lane, word, seven);
            m.store(then, ptr, kept);
        }
        m.terminate(then, Term::Br(end));
        m.terminate(end, Term::Ret);
        let card = if rdna2 { an_rdna2_card() } else { Default::default() };
        on(card, || m.optimise(opt::REUSE));
        let ands = |m: &Module, block: usize, bit: bool| {
            let holds = |&&i: &&u32| matches!(m.insts[i as usize].op, Op::Bin(Bin::And, ..)) && m.lane_bit(i) == bit;
            m.blocks[block].body.iter().filter(holds).count()
        };
        [ands(&m, entry, true), ands(&m, then, true), ands(&m, then, false)]
    }

    #[test]
    fn a_lane_bit_is_shared_within_its_block_alone_on_rdna2() {
        assert_eq!(copies_left(false), [1, 0, 0]);
        assert_eq!(copies_left(true), [1, 1, 0]);
    }
}

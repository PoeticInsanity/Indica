// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::ranges::{TEST_BY_BITS, URange, eval_ucmp_range};
use super::{DEAD, FACTS, FOLD, LOADS, RANGES, REUSE};
use crate::emit::bitcode::{Attr, Bin, Module, Op, Term, Ty, V, pred};

const BASE: u32 = DEAD | FOLD | REUSE | FACTS | LOADS | RANGES;

fn module() -> (Module, usize, Ty) {
    let mut m = Module::default();
    let void = m.void();
    let main = m.func_ty(void, vec![]);
    m.ptr(main);
    m.function("main", main, None, true);
    let b = m.new_block();
    let i32t = m.int(32);
    (m, b, i32t)
}

fn asks(m: &mut Module, name: &str, arity: usize) -> V {
    let i32t = m.int(32);
    let ty = m.func_ty(i32t, vec![i32t; arity]);
    m.ptr(ty);
    m.function(name, ty, Some(Attr::ReadOnly), false)
}

fn kept(m: &Module, wanted: impl Fn(&Op) -> bool) -> usize {
    m.blocks.iter().flat_map(|b| &b.body).filter(|&&i| wanted(&m.insts[i as usize].op)).count()
}

fn compares(m: &Module) -> usize {
    kept(m, |op| matches!(op, Op::Cmp(p, ..) if *p >= pred::EQ))
}

fn both_ways(test: impl Fn(bool)) {
    for on in [false, true] {
        TEST_BY_BITS.set(Some(on));
        test(on);
    }
    TEST_BY_BITS.set(None);
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.roll() % n
    }

    fn word(&mut self) -> u64 {
        let bits = self.below(33) as u32;
        self.roll() & ((1u64 << bits) - 1)
    }

    fn around(&mut self, x: u64) -> URange {
        let (lo, hi) = match self.below(4) {
            0 => (x, x),
            1 => (0, u64::from(u32::MAX)),
            _ => (x - x.min(self.word()), (x + self.word()).min(u64::from(u32::MAX))),
        };
        let known = self.word() & self.word();
        URange::interval(32, lo, hi).with_bits(!x & known & u64::from(u32::MAX), x & known)
    }
}

#[test]
fn a_range_holds_every_answer_of_its_operation() {
    let (mut m, b, _) = module();
    let ask = asks(&mut m, "dx.op.bufferLoad.i32", 1);
    let (zero, one) = (m.i32(0), m.i32(1));
    let operands = [m.call(b, ask, vec![zero]), m.call(b, ask, vec![one])];
    let shifts = [Bin::Shl, Bin::LShr, Bin::AShr];
    let ops = [Bin::Add, Bin::Sub, Bin::Mul, Bin::And, Bin::Or, Bin::Xor, Bin::UDiv, Bin::URem];
    let asked: Vec<(Bin, u32)> = (ops.into_iter().chain(shifts))
        .map(|op| match m.bin(b, op, operands[0], operands[1]) {
            V::Inst(i) => (op, i),
            _ => unreachable!(),
        })
        .collect();
    let same = vec![None; m.insts.len()];
    TEST_BY_BITS.set(Some(true));
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let mut narrow = 0;
    for turn in 0..200_000 {
        let (op, i) = asked[turn % asked.len()];
        let x = dice.word();
        let y = match (matches!(op, Bin::Shl | Bin::LShr | Bin::AShr), dice.below(3)) {
            (true, _) => dice.below(32),
            (_, 0) => 1 << dice.below(32),
            _ => dice.word().max(1),
        };
        let ranges = HashMap::from([(operands[0], dice.around(x)), (operands[1], dice.around(y))]);
        let (a, c) = (x as u32, y as u32);
        let said = match op {
            Bin::Add => a.wrapping_add(c),
            Bin::Sub => a.wrapping_sub(c),
            Bin::Mul => a.wrapping_mul(c),
            Bin::And => a & c,
            Bin::Or => a | c,
            Bin::Xor => a ^ c,
            Bin::Shl => a << c,
            Bin::LShr => a >> c,
            Bin::AShr => (a as i32 >> c) as u32,
            Bin::UDiv => a / c,
            _ => a % c,
        };
        let r = m.compute_inst_range(i, 32, &same, &ranges, None, 32);
        assert!(r.holds(u64::from(said)), "{op:?} of {x:#x} and {y:#x} is {said:#x}, not in {r:?} ({ranges:?})");
        narrow += usize::from(!r.holds(u64::from(!said)));
    }
    TEST_BY_BITS.set(None);
    assert!(narrow > 20_000, "{narrow} ranges leave something out");
}

#[test]
fn a_sum_keeps_the_bits_both_sides_know() {
    both_ways(|on| {
        let wave = URange::full(32).with_bits(63, 0);
        let lane = URange::interval(32, 32, 63);
        let other = URange::interval(32, 0, 31).plus(URange::constant(32, 32));
        let there = wave.plus(other);
        assert_eq!(eval_ucmp_range(pred::EQ, there, URange::constant(32, 0)), Some(false));
        assert_eq!(eval_ucmp_range(pred::EQ, there, URange::constant(32, 64)), on.then_some(false));
        assert_eq!(eval_ucmp_range(pred::EQ, lane, URange::constant(32, 0)), Some(false));
        assert_eq!(eval_ucmp_range(pred::EQ, there, URange::constant(32, 96)), None);
    });
}

fn second_lane_of_a_pair(m: &mut Module, b: usize) -> V {
    let first = asks(m, "dx.op.waveReadLaneFirst.i32", 2);
    let index = asks(m, "dx.op.waveGetLaneIndex", 1);
    let word = asks(m, "dx.op.bufferLoad.i32", 1);
    let (zero, code, read) = (m.i32(0), m.i32(111), m.i32(118));
    let counted = m.call(b, word, vec![zero]);
    let base = m.call(b, first, vec![read, counted]);
    let (whole, half, all) = (m.i32(64u32.wrapping_neg()), m.i32(32), m.i32(256));
    let base = m.bin(b, Bin::And, base, whole);
    let lane = m.call(b, index, vec![code]);
    let lane = m.bin(b, Bin::Add, lane, half);
    let lane = m.bin(b, Bin::Add, base, lane);
    m.bin(b, Bin::URem, lane, all)
}

#[test]
fn the_second_lane_of_a_pair_is_never_the_first_of_the_group() {
    both_ways(|on| {
        let (mut m, b, i32t) = module();
        let out = m.array(4, i32t);
        let out = m.global("lds", out, 3);
        let lane = second_lane_of_a_pair(&mut m, b);
        let (zero, one, seven) = (m.i32(0), m.i32(1), m.i32(7));
        let first = m.cmp(b, pred::EQ, zero, lane);
        let said = m.select(b, first, seven, one);
        let place = m.element(b, out, zero);
        m.store(b, place, said);
        m.terminate(b, Term::Ret);
        m.set_group(Some([256, 1, 1]), Some(32));
        m.optimise(BASE);
        assert_eq!(compares(&m), usize::from(!on));
        m.write();
    });
}

#[derive(Clone, Copy)]
struct Turns {
    start: u32,
    step: u32,
    end: u32,
    test: u8,
    after: bool,
}

fn clamps_left(size: u32, t: Turns) -> usize {
    let (mut m, before, i32t) = module();
    let ty = m.array(size, i32t);
    let lds = m.global("lds", ty, 3);
    let word = asks(&mut m, "dx.op.bufferLoad.i32", 1);
    let [head, body, latch, exit] = std::array::from_fn(|_| m.new_block());
    m.terminate(before, Term::Br(head));
    let (turn, guard) = (m.phi(head, i32t), m.phi(head, i32t));
    let [zero, one, limit, last] = [0, 1, size, size - 1].map(|k| m.i32(k));
    let (step, end) = (m.i32(t.step), m.i32(t.end));
    m.terminate(head, Term::Br(body));
    let inside = m.cmp(body, pred::IULT, turn, limit);
    let at = m.select(body, inside, turn, last);
    let place = m.element(body, lds, at);
    let value = m.call(body, word, vec![turn]);
    m.store(body, place, value);
    let next = m.bin(body, Bin::Add, turn, step);
    let counted = m.bin(body, Bin::Add, guard, one);
    let most = m.i32(4096);
    let stop = m.cmp(body, pred::IUGE, counted, most);
    let done = m.cmp(body, t.test, if t.after { next } else { turn }, end);
    let leave = m.bin(body, Bin::Or, done, stop);
    m.terminate(body, Term::CondBr(leave, exit, latch));
    m.terminate(latch, Term::Br(head));
    let start = m.i32(t.start);
    m.set_phi(turn, vec![(start, before), (next, latch)]);
    m.set_phi(guard, vec![(zero, before), (counted, latch)]);
    m.terminate(exit, Term::Ret);
    m.set_group(Some([64, 1, 1]), Some(32));
    m.optimise(BASE);
    m.write();
    kept(&m, |op| matches!(op, Op::Select(..)))
}

#[test]
fn a_loop_that_a_guard_can_also_end_keeps_its_places_inside() {
    let counts = Turns { start: 0, step: 4, end: 64, test: pred::EQ, after: true };
    both_ways(|on| assert_eq!(clamps_left(64, counts), usize::from(!on)));
    TEST_BY_BITS.set(Some(true));
    let left = |size, t| clamps_left(size, t);
    assert_eq!(left(60, counts), 1);
    assert_eq!(left(61, counts), 0);
    assert_eq!(left(64, Turns { end: 62, ..counts }), 1);
    assert_eq!(left(64, Turns { end: 63, test: pred::IUGE, ..counts }), 0);
    assert_eq!(left(64, Turns { end: 63, test: pred::SGE, ..counts }), 0);
    assert_eq!(left(64, Turns { end: 66, test: pred::IUGE, ..counts }), 1);
    assert_eq!(left(64, Turns { end: 60, test: pred::IUGT, ..counts }), 0);
    assert_eq!(left(64, Turns { end: 60, test: pred::EQ, after: false, ..counts }), 0);
    assert_eq!(left(64, Turns { end: 64, test: pred::EQ, after: false, ..counts }), 1);
    assert_eq!(left(64, Turns { end: 57, test: pred::IUGE, after: false, ..counts }), 0);
    assert_eq!(left(64, Turns { end: 61, test: pred::IUGE, after: false, ..counts }), 1);
    assert_eq!(left(64, Turns { start: 62, end: 63, test: pred::IUGE, ..counts }), 0);
    assert_eq!(left(64, Turns { start: 0, end: 0x8000_0001, test: pred::SGE, ..counts }), 1);
    let down = Turns { start: 32, step: 16u32.wrapping_neg(), end: 63, test: pred::IUGE, after: true };
    assert_eq!(left(64, down), 1);
    TEST_BY_BITS.set(None);
}

#[test]
fn a_place_a_loop_passes_on_is_followed_around_it() {
    both_ways(|on| {
        let (mut m, before, i32t) = module();
        let ty = m.array(64, i32t);
        let lds = m.global("lds", ty, 3);
        let word = asks(&mut m, "dx.op.bufferLoad.i32", 1);
        let [head, exit] = std::array::from_fn(|_| m.new_block());
        let zero = m.i32(0);
        let mine = m.call(before, word, vec![zero]);
        let mine = m.cmp(before, pred::EQ, mine, zero);
        m.terminate(before, Term::Br(head));
        let (turn, place) = (m.phi(head, i32t), m.phi(head, i32t));
        let [one, end, limit, last] = [1, 16, 64, 63].map(|k| m.i32(k));
        let read = m.call(head, word, vec![turn]);
        let low = m.bin(head, Bin::And, read, last);
        let moved = m.select(head, mine, low, place);
        let inside = m.cmp(head, pred::IULT, moved, limit);
        let at = m.select(head, inside, moved, last);
        let to = m.element(head, lds, at);
        m.store(head, to, read);
        let next = m.bin(head, Bin::Add, turn, one);
        m.set_phi(turn, vec![(zero, before), (next, head)]);
        m.set_phi(place, vec![(zero, before), (moved, head)]);
        let done = m.cmp(head, pred::EQ, next, end);
        m.terminate(head, Term::CondBr(done, exit, head));
        m.terminate(exit, Term::Ret);
        m.set_group(Some([64, 1, 1]), Some(32));
        m.optimise(BASE);
        assert_eq!(kept(&m, |op| matches!(op, Op::Cmp(pred::IULT, ..))), usize::from(!on));
        m.write();
    });
}

#[test]
fn a_place_that_grows_around_a_loop_keeps_its_test() {
    TEST_BY_BITS.set(Some(true));
    let (mut m, before, i32t) = module();
    let ty = m.array(64, i32t);
    let lds = m.global("lds", ty, 3);
    let word = asks(&mut m, "dx.op.bufferLoad.i32", 1);
    let [head, exit] = std::array::from_fn(|_| m.new_block());
    let zero = m.i32(0);
    m.terminate(before, Term::Br(head));
    let (turn, place) = (m.phi(head, i32t), m.phi(head, i32t));
    let [one, end, limit, last] = [1, 16, 64, 63].map(|k| m.i32(k));
    let read = m.call(head, word, vec![turn]);
    let low = m.bin(head, Bin::And, read, one);
    let moved = m.bin(head, Bin::Add, place, low);
    let inside = m.cmp(head, pred::IULT, moved, limit);
    let at = m.select(head, inside, moved, last);
    let to = m.element(head, lds, at);
    m.store(head, to, read);
    let next = m.bin(head, Bin::Add, turn, one);
    m.set_phi(turn, vec![(zero, before), (next, head)]);
    m.set_phi(place, vec![(zero, before), (moved, head)]);
    let done = m.cmp(head, pred::EQ, next, end);
    m.terminate(head, Term::CondBr(done, exit, head));
    m.terminate(exit, Term::Ret);
    m.set_group(Some([64, 1, 1]), Some(32));
    m.optimise(BASE);
    assert_eq!(kept(&m, |op| matches!(op, Op::Cmp(pred::IULT, ..))), 1);
    TEST_BY_BITS.set(None);
}

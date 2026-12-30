// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::tests::check_ssa;
use crate::emit::bitcode::interp::{End, Event, run};
use crate::emit::bitcode::{Attr, Bin, Cast, Module, Term, V, pred};

const ODD: [u32; 12] = [
    0,
    0x8000_0000,
    0x7F80_0000,
    0xFF80_0000,
    0x7FC0_0000,
    0x3F80_0000,
    0xBF80_0000,
    0x7F7F_FFFF,
    0x0080_0000,
    0x4640_E400,
    0x3EAA_AAAB,
    0xC2F6_E979,
];

struct Trial {
    m: Module,
    b: usize,
    given: V,
    kept: V,
    next: u32,
    written: u32,
}

impl Trial {
    fn new() -> Self {
        let mut m = Module::default();
        let (i32t, b) = (m.int(32), m.new_block());
        let words = m.array(64, i32t);
        let (given, kept) = (m.global("given", words, 3), m.global("kept", words, 3));
        Self { m, b, given, kept, next: 0, written: 0 }
    }

    fn read(&mut self) -> V {
        let place = self.m.i32(self.next);
        self.next += 1;
        let at = self.m.element(self.b, self.given, place);
        let word = self.m.load(self.b, at);
        let sixteen = self.m.i32(16);
        let which = self.m.bin(self.b, Bin::URem, word, sixteen);
        let mut value = word;
        for (k, bits) in ODD.into_iter().enumerate() {
            let (k, bits) = (self.m.i32(k as u32), self.m.i32(bits));
            let met = self.m.cmp(self.b, pred::EQ, which, k);
            value = self.m.select(self.b, met, bits, value);
        }
        let float = self.m.float();
        self.m.cast(self.b, Cast::Bitcast, value, float)
    }

    fn product(&mut self, x: V, y: V) -> V {
        let (b, zero) = (self.b, self.m.f32(0));
        let made = self.m.bin(b, Bin::Mul, x, y);
        let tests = [x, y].map(|v| self.m.cmp(b, pred::OEQ, v, zero));
        let either = self.m.bin(b, Bin::Or, tests[0], tests[1]);
        self.m.select(b, either, zero, made)
    }

    fn product_under_one_test(&mut self, x: V, y: V) -> V {
        let (b, zero) = (self.b, self.m.f32(0));
        let made = self.m.bin(b, Bin::Mul, x, y);
        let sizes = [x, y].map(|v| self.one(6, v));
        let least = self.two(36, sizes[0], sizes[1]);
        let met = self.m.cmp(b, pred::OEQ, least, zero);
        self.m.select(b, met, zero, made)
    }

    fn product_that_tests_its_first(&mut self, x: V, y: V) -> V {
        let (b, zero) = (self.b, self.m.f32(0));
        let made = self.m.bin(b, Bin::Mul, x, y);
        let met = self.m.cmp(b, pred::OEQ, x, zero);
        self.m.select(b, met, zero, made)
    }

    fn one(&mut self, code: u32, x: V) -> V {
        let float = self.m.float();
        self.m.emit_dx_op(self.b, "unary.f32", Attr::ReadNone, float, code, &[x])
    }

    fn two(&mut self, code: u32, x: V, y: V) -> V {
        let float = self.m.float();
        self.m.emit_dx_op(self.b, "binary.f32", Attr::ReadNone, float, code, &[x, y])
    }

    fn write(&mut self, x: V) {
        let whole = self.m.int(32);
        let bits = self.m.cast(self.b, Cast::Bitcast, x, whole);
        self.keep(bits);
    }

    fn keep(&mut self, word: V) {
        let place = self.m.i32(self.written);
        self.written += 1;
        let at = self.m.element(self.b, self.kept, place);
        self.m.store(self.b, at, word);
    }

    fn send(&mut self, x: V) {
        let (void, place) = (self.m.void(), self.m.i32(self.written));
        self.written += 1;
        self.m.emit_dx_op(self.b, "storeOutput.f32", Attr::NoUnwind, void, 5, &[place, place, place, x]);
    }

    fn relaxed(mut self) -> (Module, Module) {
        self.m.terminate(self.b, Term::Ret);
        let whole = self.m.clone();
        self.m.drop_proved_zero_tests();
        self.m.drop_dead();
        check_ssa(&self.m);
        (whole, self.m)
    }
}

fn tests(m: &Module) -> usize {
    m.blocks.iter().flat_map(|b| &b.body).filter(|&&i| matches!(m.insts[i as usize].op, super::Op::Cmp(pred::OEQ, ..))).count()
}

fn same(a: &Module, b: &Module) {
    let alike = |x: u64| {
        let bits = x as u32;
        if f32::from_bits(bits).is_nan() {
            f32::NAN.to_bits()
        } else if bits << 1 == 0 {
            0
        } else {
            bits
        }
    };
    for seed in 0..4096 {
        let (x, y) = (run(a, seed), run(b, seed));
        assert_eq!((&x.end, &y.end), (&End::Ret, &End::Ret));
        assert_eq!(x.events.len(), y.events.len());
        for (p, q) in x.events.iter().zip(&y.events) {
            match (p, q) {
                (Event::Shared { value: v, .. }, Event::Shared { value: w, .. }) => {
                    assert_eq!(alike(*v), alike(*w), "seed {seed}: {p}, {q}");
                }
                _ => assert_eq!(p, q, "seed {seed}"),
            }
        }
    }
}

#[test]
fn a_product_of_two_bounded_values_needs_no_test() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (x, y) = (t.one(7, x), t.one(22, y));
    let y = t.one(7, y);
    let p = t.product(x, y);
    t.write(p);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (2, 0));
    same(&whole, &left);
}

#[test]
fn a_value_that_was_read_keeps_the_test_of_the_other_factor() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let kept = t.product(x, y);
    t.write(kept);
    let bounded = t.one(7, x);
    let one = t.product(bounded, y);
    t.write(one);
    let two = t.m.f32(2.0f32.to_bits());
    let far = t.two(35, bounded, two);
    let none = t.product(far, y);
    t.write(none);
    let itself = t.product(y, y);
    t.write(itself);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (8, 3));
    same(&whole, &left);
}

#[test]
fn a_product_held_between_nothing_and_one_needs_no_test() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let p = t.product(x, y);
    let held = t.one(7, p);
    t.write(held);
    let zero = t.m.f32(0);
    let q = t.product(y, x);
    let least = t.two(35, q, zero);
    t.write(least);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (4, 0));
    same(&whole, &left);

    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let below = t.m.f32((-1.0f32).to_bits());
    let p = t.product(x, y);
    let least = t.two(35, p, below);
    t.write(least);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (2, 2));
    same(&whole, &left);
}

#[test]
fn a_value_carried_round_a_loop_is_not_taken_for_bounded() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (float, i32t) = (t.m.float(), t.m.int(32));
    let start = t.one(7, x);
    let entry = t.b;
    let (turn, end) = (t.m.new_block(), t.m.new_block());
    t.m.terminate(entry, Term::Br(turn));
    let (count, grown) = (t.m.phi(turn, i32t), t.m.phi(turn, float));
    t.b = turn;
    let far = t.m.f32(1e9f32.to_bits());
    let next = t.m.bin(turn, Bin::Mul, grown, far);
    let p = t.product(grown, y);
    let (one, nine, zero) = (t.m.i32(1), t.m.i32(9), t.m.i32(0));
    let after = t.m.bin(turn, Bin::Add, count, one);
    let again = t.m.cmp(turn, pred::NE, after, nine);
    t.m.terminate(turn, Term::CondBr(again, turn, end));
    t.m.set_phi(count, vec![(zero, entry), (after, turn)]);
    t.m.set_phi(grown, vec![(start, entry), (next, turn)]);
    t.b = end;
    t.write(p);
    let near = t.product(start, next);
    t.write(near);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (4, 3));
    same(&whole, &left);
}

#[test]
fn with_the_switch_held_off_every_test_stays() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (x, y) = (t.one(7, x), t.one(7, y));
    let p = t.product(x, y);
    t.write(p);
    t.m.terminate(t.b, Term::Ret);
    assert!(!super::with_every_zero_test(|| t.m.drop_proved_zero_tests()));
    assert_eq!(tests(&t.m), 2);
    assert!(t.m.drop_proved_zero_tests());
}

#[test]
fn the_sign_of_a_zero_is_kept_where_something_reads_it() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (x, y) = (t.one(22, x), t.one(22, y));
    let (x, y) = (t.one(7, x), t.one(7, y));
    let minus = t.m.f32(0x8000_0000);
    let below = t.m.bin(t.b, Bin::Sub, minus, x);
    let p = t.product(below, y);
    let one = t.m.f32(1.0f32.to_bits());
    let far = t.m.bin(t.b, Bin::SDiv, one, p);
    t.write(far);
    let q = t.product(y, below);
    let half = t.m.f32(0.5f32.to_bits());
    let q = t.m.bin(t.b, Bin::Add, q, half);
    let near = t.m.bin(t.b, Bin::SDiv, one, q);
    t.write(near);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (4, 2));
    same(&whole, &left);
}

#[test]
fn the_sign_of_a_zero_is_kept_where_a_packed_word_is_compared() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (x, y) = (t.one(7, x), t.one(7, y));
    let minus = t.m.f32(0x8000_0000);
    let below = t.m.bin(t.b, Bin::Sub, minus, x);
    let packed = |t: &mut Trial, p: V| {
        let (whole, sixteen) = (t.m.int(32), t.m.i32(16));
        let half = t.m.emit_dx_op(t.b, "legacyF32ToF16", Attr::ReadNone, whole, 130, &[p]);
        let high = t.m.bin(t.b, Bin::Shl, half, sixteen);
        t.m.bin(t.b, Bin::Or, high, half)
    };
    let p = t.product(below, y);
    let word = packed(&mut t, p);
    let (zero, one) = (t.m.i32(0), t.m.i32(1));
    let any = t.m.cmp(t.b, pred::NE, word, zero);
    let any = t.m.select(t.b, any, one, zero);
    t.keep(any);
    let (first, left) = t.relaxed();
    assert_eq!((tests(&first), tests(&left)), (2, 2));
    same(&first, &left);

    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (x, y) = (t.one(6, x), t.one(6, y));
    let (x, y) = (t.one(7, x), t.one(7, y));
    let p = t.product(x, y);
    let word = packed(&mut t, p);
    t.keep(word);
    let (first, left) = t.relaxed();
    assert_eq!((tests(&first), tests(&left)), (2, 0));
    same(&first, &left);
}

#[test]
fn a_zero_that_leaves_the_program_keeps_its_sign() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (x, y) = (t.one(7, x), t.one(7, y));
    let (minus, half) = (t.m.f32(0x8000_0000), t.m.f32(0.5f32.to_bits()));
    let below = t.m.bin(t.b, Bin::Sub, minus, x);
    let p = t.product(below, y);
    t.send(p);
    let q = t.product(y, below);
    let far = t.m.bin(t.b, Bin::Add, q, half);
    t.send(far);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (4, 2));
    same(&whole, &left);
}

#[test]
fn a_value_too_small_for_the_card_may_be_nothing() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (tiny, large) = (t.m.f32(1e-30f32.to_bits()), t.m.f32(1e30f32.to_bits()));
    let x = t.one(7, x);
    let x = t.two(35, x, tiny);
    let lost = t.m.bin(t.b, Bin::Mul, x, x);
    let back = t.m.bin(t.b, Bin::Mul, lost, large);
    let p = t.product(back, y);
    t.write(p);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (2, 1));
    same(&whole, &left);
}

#[test]
fn the_sign_of_a_zero_is_followed_through_the_group_s_memory() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (x, y) = (t.one(7, x), t.one(7, y));
    let (minus, one, float) = (t.m.f32(0x8000_0000), t.m.f32(1.0f32.to_bits()), t.m.float());
    let below = t.m.bin(t.b, Bin::Sub, minus, x);
    let p = t.product(below, y);
    let place = t.m.i32(t.written);
    t.write(p);
    let at = t.m.element(t.b, t.kept, place);
    let back = t.m.load(t.b, at);
    let back = t.m.cast(t.b, Cast::Bitcast, back, float);
    let far = t.m.bin(t.b, Bin::SDiv, one, back);
    t.write(far);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (2, 2));
    same(&whole, &left);
}

#[test]
fn the_sign_of_a_zero_is_followed_into_the_factor_that_has_no_test() {
    let mut t = Trial::new();
    let [x, y, z] = [(); 3].map(|_| t.read());
    let [x, y, z] = [x, y, z].map(|v| t.one(7, v));
    let (minus, half) = (t.m.f32(0x8000_0000), t.m.f32(0.5f32.to_bits()));
    let below = t.m.bin(t.b, Bin::Sub, minus, x);
    let p = t.product(below, y);
    let sent = t.product_that_tests_its_first(z, p);
    t.send(sent);
    let q = t.product(y, below);
    let added = t.product_that_tests_its_first(z, q);
    let added = t.m.bin(t.b, Bin::Add, added, half);
    t.send(added);
    let r = t.product(below, z);
    let square = t.product(r, r);
    t.send(square);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (10, 3));
    same(&whole, &left);
}

fn smaller_sizes(m: &Module) -> usize {
    m.blocks.iter().flat_map(|b| &b.body).filter(|&&i| m.op_code(i) == Some(36)).count()
}

#[test]
fn one_test_of_both_factors_goes_or_keeps_the_factor_that_matters() {
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (near, close) = (t.one(7, x), t.one(7, y));
    let none = t.product_under_one_test(near, close);
    t.write(none);
    for (a, b) in [(near, y), (x, near), (none, y)] {
        let one = t.product_under_one_test(a, b);
        t.write(one);
    }
    let both = t.product_under_one_test(x, y);
    t.write(both);
    let (whole, left) = t.relaxed();
    assert_eq!((tests(&whole), tests(&left)), (5, 3));
    assert_eq!((smaller_sizes(&whole), smaller_sizes(&left)), (5, 1));
    same(&whole, &left);
}

#[test]
fn a_radeon_loses_the_proved_tests_too() {
    let was = crate::emit::profile::TEST_VENDOR.replace(Some(crate::emit::Vendor::Amd));
    let mut t = Trial::new();
    let (x, y) = (t.read(), t.read());
    let (near, close) = (t.one(7, x), t.one(7, y));
    let made = [t.product(near, close), t.product_under_one_test(close, near)];
    made.into_iter().for_each(|p| t.write(p));
    let (whole, left) = t.relaxed();
    crate::emit::profile::TEST_VENDOR.set(was);
    assert_eq!((tests(&whole), tests(&left)), (3, 0));
    same(&whole, &left);
}

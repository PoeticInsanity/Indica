// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};

use super::bitcode::{Attr, Bin, Cast, Module, Term, V, pred};
use super::shader::Shader;

static ORDERED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HERE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub fn set_host_zeros_ordered(on: bool) {
    ORDERED.store(on, Ordering::Relaxed);
}

pub fn host_zeros_ordered() -> bool {
    HERE.get().unwrap_or_else(|| ORDERED.load(Ordering::Relaxed))
}

pub(super) fn with<T>(ordered: bool, f: impl FnOnce() -> T) -> T {
    let was = HERE.replace(Some(ordered));
    let r = f();
    HERE.set(was);
    r
}

pub(super) fn held_under_one(m: &Module, max: bool, a: V, b: V) -> Option<V> {
    let one = |v: V| m.float_bits(v) == Some(ONE);
    let held = |v: V| {
        let least = m.call_of(m.before_casts(v));
        matches!(least, Some(("dx.op.binary.f32", [op, x, y])) if m.int_value(*op) == Some(36) && (one(*x) || one(*y)))
    };
    let above = |zero: V, v: V| max && m.float_bits(zero) == Some(0) && held(v);
    if above(b, a) {
        Some(a)
    } else {
        above(a, b).then_some(b)
    }
}

const SIGN: u32 = 0x8000_0000;
const EXPONENT: u32 = 0x7F80_0000;
const ONE: u32 = 0x3F80_0000;
const VALUES: [u32; 8] = [0, SIGN, 1, SIGN | 1, ONE, SIGN | ONE, 0x7FC0_0000, SIGN | EXPONENT];
const FORMS: [&str; 24] = [
    "max(a, b)",
    "min(a, b)",
    "max(a, +0)",
    "min(a, +0)",
    "max(a, -0)",
    "min(a, -0)",
    "max(+0, a)",
    "min(-0, a)",
    "min(max(a, +0), 1)",
    "max(min(a, 1), +0) with the zero put in order",
    "max(min(a, b), +0)",
    "-max(-a, b)",
    "max(a * one, b * one) * one",
    "min(a * one, +0) * one",
    "min(max(a * one, +0), 1)",
    "max(min(a * one, 1), +0) with the zero put in order",
    "min(max(a + b, +0), 1)",
    "min(max(a * one + b, +0), 1)",
    "max(+0, -0)",
    "min(+0, -0)",
    "max(-0, +0)",
    "min(-0, +0)",
    "max(a, b) with the zeros put in order",
    "min(a, b) with the zeros put in order",
];
const WRITTEN_ALIKE: &str = "+0) with the zero put in order";
pub const WORDS: usize = FORMS.len();

trait Numbers {
    type V: Copy;
    fn number(&mut self, bits: u32) -> Self::V;
    fn extreme(&mut self, max: bool, a: Self::V, b: Self::V) -> Self::V;
    fn product(&mut self, a: Self::V, b: Self::V) -> Self::V;
    fn sum(&mut self, a: Self::V, b: Self::V) -> Self::V;
    fn product_and_sum(&mut self, a: Self::V, b: Self::V, c: Self::V) -> Self::V;
    fn opposite(&mut self, a: Self::V) -> Self::V;
    fn kept_above(&mut self, a: Self::V, least: Self::V) -> Self::V;
    fn in_order(&mut self, max: bool, a: Self::V, b: Self::V) -> Self::V;
}

fn forms<N: Numbers>(n: &mut N, a: N::V, b: N::V, one: N::V) -> [N::V; WORDS] {
    let [zero, below, unit] = [0, SIGN, ONE].map(|bits| n.number(bits));
    let low_first = n.extreme(true, a, zero);
    let low_first = n.extreme(false, low_first, unit);
    let high_first = n.extreme(false, a, unit);
    let high_first = n.kept_above(high_first, zero);
    let least = n.extreme(false, a, b);
    let least = n.extreme(true, least, zero);
    let turned = n.opposite(a);
    let turned = n.extreme(true, turned, b);
    let turned = n.opposite(turned);
    let [made_a, made_b] = [a, b].map(|v| n.product(v, one));
    let made = n.extreme(true, made_a, made_b);
    let made = n.product(made, one);
    let low = n.extreme(false, made_a, zero);
    let low = n.product(low, one);
    let sum = n.sum(a, b);
    let both = n.product_and_sum(a, one, b);
    let [held, held_sum, held_both] = [made_a, sum, both].map(|v| {
        let v = n.extreme(true, v, zero);
        n.extreme(false, v, unit)
    });
    let held_last = n.extreme(false, made_a, unit);
    let held_last = n.kept_above(held_last, zero);
    [
        n.extreme(true, a, b),
        n.extreme(false, a, b),
        n.extreme(true, a, zero),
        n.extreme(false, a, zero),
        n.extreme(true, a, below),
        n.extreme(false, a, below),
        n.extreme(true, zero, a),
        n.extreme(false, below, a),
        low_first,
        high_first,
        least,
        turned,
        made,
        low,
        held,
        held_last,
        held_sum,
        held_both,
        n.extreme(true, zero, below),
        n.extreme(false, zero, below),
        n.extreme(true, below, zero),
        n.extreme(false, below, zero),
        n.in_order(true, a, b),
        n.in_order(false, a, b),
    ]
}

fn flushed(bits: u32) -> u32 {
    if bits & EXPONENT == 0 { bits & SIGN } else { bits }
}

struct Console;

impl Numbers for Console {
    type V = u32;

    fn number(&mut self, bits: u32) -> u32 {
        bits
    }

    fn extreme(&mut self, max: bool, a: u32, b: u32) -> u32 {
        let (a, b) = (flushed(a), flushed(b));
        let (x, y) = (f32::from_bits(a), f32::from_bits(b));
        let order = x.total_cmp(&y);
        let first = !x.is_nan() && (y.is_nan() || if max { order.is_ge() } else { order.is_le() });
        if first { a } else { b }
    }

    fn product(&mut self, a: u32, b: u32) -> u32 {
        flushed((f32::from_bits(flushed(a)) * f32::from_bits(flushed(b))).to_bits())
    }

    fn sum(&mut self, a: u32, b: u32) -> u32 {
        flushed((f32::from_bits(flushed(a)) + f32::from_bits(flushed(b))).to_bits())
    }

    fn product_and_sum(&mut self, a: u32, b: u32, c: u32) -> u32 {
        let [a, b, c] = [a, b, c].map(|bits| f32::from_bits(flushed(bits)));
        flushed(a.mul_add(b, c).to_bits())
    }

    fn opposite(&mut self, a: u32) -> u32 {
        a ^ SIGN
    }

    fn kept_above(&mut self, a: u32, least: u32) -> u32 {
        self.extreme(true, a, least)
    }

    fn in_order(&mut self, max: bool, a: u32, b: u32) -> u32 {
        self.extreme(max, a, b)
    }
}

struct Program<'a>(&'a mut Shader);

impl Numbers for Program<'_> {
    type V = V;

    fn number(&mut self, bits: u32) -> V {
        self.0.m.f32(bits)
    }

    fn extreme(&mut self, max: bool, a: V, b: V) -> V {
        let (c, float) = (self.0.entry, self.0.t.f32);
        self.0.op(c, "binary.f32", Attr::ReadNone, float, if max { 35 } else { 36 }, &[a, b])
    }

    fn product(&mut self, a: V, b: V) -> V {
        self.0.m.bin(self.0.entry, Bin::Mul, a, b)
    }

    fn sum(&mut self, a: V, b: V) -> V {
        self.0.m.bin(self.0.entry, Bin::Add, a, b)
    }

    fn product_and_sum(&mut self, a: V, b: V, c: V) -> V {
        let (at, float) = (self.0.entry, self.0.t.f32);
        self.0.op(at, "tertiary.f32", Attr::ReadNone, float, 46, &[a, b, c])
    }

    fn opposite(&mut self, a: V) -> V {
        let below = self.0.m.f32(SIGN);
        self.0.m.bin(self.0.entry, Bin::Sub, below, a)
    }

    fn kept_above(&mut self, a: V, least: V) -> V {
        let above = self.0.m.cmp(self.0.entry, pred::OGT, a, least);
        self.0.m.select(self.0.entry, above, a, least)
    }

    fn in_order(&mut self, max: bool, a: V, b: V) -> V {
        let found = self.extreme(max, a, b);
        let (c, word, float) = (self.0.entry, self.0.t.i32, self.0.t.f32);
        let m = &mut self.0.m;
        let [x, y] = [a, b].map(|v| m.cast(c, Cast::Bitcast, v, word));
        let [zero, sign, exponent] = [0, SIGN, EXPONENT].map(|bits| m.i32(bits));
        let either = m.bin(c, Bin::Or, x, y);
        let either = m.bin(c, Bin::And, either, exponent);
        let zeros = m.cmp(c, pred::EQ, either, zero);
        let signs = m.bin(c, if max { Bin::And } else { Bin::Or }, x, y);
        let signs = m.bin(c, Bin::And, signs, sign);
        let ordered = m.cast(c, Cast::Bitcast, signs, float);
        m.select(c, zeros, ordered, found)
    }
}

fn cases() -> impl Iterator<Item = [u32; 2]> {
    VALUES.into_iter().flat_map(|a| VALUES.map(|b| [a, b]))
}

pub fn probe() -> (Vec<u8>, Vec<[u32; WORDS]>) {
    let mut shader = Shader::new(false);
    shader.flush_denormals();
    shader.threads = Some([1, 1, 1]);
    let c = shader.entry;
    let (word, float, void) = (shader.t.i32, shader.t.f32, shader.t.void);
    let table = shader.m.array(VALUES.len() as u32, word);
    let values = VALUES.map(|bits| shader.m.i32(bits));
    let values = shader.m.aggregate(table, &values);
    let values = shader.m.constant_global("values", values);
    let zero = shader.m.i32(0);
    let lane = shader.op(c, "threadId.i32", Attr::ReadNone, word, 93, &[zero]);
    let [three, last, six, four] = [3, VALUES.len() as u32 - 1, 6, 4].map(|n| shader.m.i32(n));
    let first = shader.m.bin(c, Bin::LShr, lane, three);
    let past = shader.m.bin(c, Bin::LShr, lane, six);
    let unit = shader.m.bin(c, Bin::Or, past, four);
    let [a, b, one] = [first, lane, unit].map(|place| {
        let place = shader.m.bin(c, Bin::And, place, last);
        let at = shader.m.element(c, values, place);
        let bits = shader.m.load(c, at);
        shader.m.cast(c, Cast::Bitcast, bits, float)
    });
    let written = forms(&mut Program(&mut shader), a, b, one).map(|v| shader.m.cast(c, Cast::Bitcast, v, word));
    let target = shader.root_uav_handle(0);
    let size = shader.m.i32((WORDS * size_of::<u32>()) as u32);
    let row = shader.m.bin(c, Bin::Mul, lane, size);
    let undef = shader.m.undef(word);
    let mask = shader.m.i8(15);
    for (i, words) in written.chunks_exact(4).enumerate() {
        let place = shader.m.i32(16 * i as u32);
        let at = shader.m.bin(c, Bin::Add, row, place);
        let args = [target, at, undef, words[0], words[1], words[2], words[3], mask, four];
        shader.op(c, "rawBufferStore.i32", Attr::NoUnwind, void, 140, &args);
    }
    shader.m.terminate(c, Term::Ret);
    (shader.finish(), cases().map(|[a, b]| forms(&mut Console, a, b, ONE)).collect())
}

pub fn apart(written: &[[u32; WORDS]], expected: &[[u32; WORDS]]) -> Vec<String> {
    let nan = |bits: u32| f32::from_bits(bits).is_nan();
    let mut found = Vec::new();
    for (([a, b], written), expected) in cases().zip(written).zip(expected) {
        for ((form, &got), &want) in FORMS.iter().zip(written).zip(expected) {
            let says_nothing = nan(a) && form.ends_with(WRITTEN_ALIKE);
            if got != want && !says_nothing && !(nan(got) && nan(want)) {
                found.push(format!("{form} of {a:#010x} and {b:#010x}: {got:#010x}, expected {want:#010x}"));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tied {
        first: bool,
    }

    impl Numbers for Tied {
        type V = u32;

        fn number(&mut self, bits: u32) -> u32 {
            bits
        }

        fn extreme(&mut self, max: bool, a: u32, b: u32) -> u32 {
            let (a, b) = (flushed(a), flushed(b));
            match (a | b) & !SIGN {
                0 if self.first => a,
                0 => b,
                _ => Console.extreme(max, a, b),
            }
        }

        fn product(&mut self, a: u32, b: u32) -> u32 {
            Console.product(a, b)
        }

        fn sum(&mut self, a: u32, b: u32) -> u32 {
            Console.sum(a, b)
        }

        fn product_and_sum(&mut self, a: u32, b: u32, c: u32) -> u32 {
            Console.product_and_sum(a, b, c)
        }

        fn opposite(&mut self, a: u32) -> u32 {
            Console.opposite(a)
        }

        fn kept_above(&mut self, a: u32, least: u32) -> u32 {
            Console.kept_above(a, least)
        }

        fn in_order(&mut self, max: bool, a: u32, b: u32) -> u32 {
            Console.extreme(max, a, b)
        }
    }

    #[test]
    fn the_console_puts_the_lower_zero_below() {
        for (a, b) in [(0, SIGN), (SIGN, 0), (1, SIGN | 1), (SIGN | 1, 1)] {
            assert_eq!([Console.extreme(true, a, b), Console.extreme(false, a, b)], [0, SIGN], "{a:#x} {b:#x}");
        }
        for (a, b) in [(ONE, SIGN | ONE), (SIGN | ONE, ONE)] {
            assert_eq!([Console.extreme(true, a, b), Console.extreme(false, a, b)], [ONE, SIGN | ONE]);
        }
        for (a, b) in [(0x7FC0_0000, ONE), (ONE, 0x7FC0_0000)] {
            assert_eq!([Console.extreme(true, a, b), Console.extreme(false, a, b)], [ONE; 2]);
        }
    }

    #[test]
    fn a_card_that_returns_the_first_or_the_second_of_two_zeros_is_told() {
        let (_, expected) = probe();
        assert_eq!(expected.len(), VALUES.len() * VALUES.len());
        assert_eq!(apart(&expected, &expected), Vec::<String>::new());
        let [first, second] = [true, false].map(|first| {
            let written: Vec<_> = cases().map(|[a, b]| forms(&mut Tied { first }, a, b, ONE)).collect();
            apart(&written, &expected)
        });
        assert!(!first.is_empty() && !second.is_empty());
        for form in FORMS {
            let told = first.iter().chain(&second).any(|line| line.starts_with(&format!("{form} of")));
            assert_eq!(told, !form.ends_with("in order"), "{form}");
        }
    }

    #[test]
    fn a_clamp_made_a_saturate_says_nothing_of_the_zeros() {
        let (_, expected) = probe();
        let alike: Vec<usize> = (0..WORDS).filter(|&i| FORMS[i].ends_with(WRITTEN_ALIKE)).collect();
        assert_eq!(alike.len(), 2);
        let with_words = |of: fn(u32) -> bool, word: u32| {
            let mut written = expected.clone();
            for ([a, _], words) in cases().zip(&mut written).filter(|([a, _], _)| of(*a)) {
                assert_ne!(words[alike[0]], word, "{a:#x}");
                alike.iter().for_each(|&i| words[i] = word);
            }
            apart(&written, &expected).len()
        };
        assert_eq!(with_words(|a| f32::from_bits(a).is_nan(), 0), 0);
        assert_eq!(with_words(|a| a == SIGN, SIGN), alike.len() * VALUES.len());
    }

    #[test]
    fn a_maximum_with_zero_of_a_minimum_with_one_is_told_from_the_others() {
        let mut shader = Shader::new(false);
        let (c, word, float) = (shader.entry, shader.t.i32, shader.t.f32);
        let place = shader.m.i32(0);
        let x = shader.op(c, "threadId.i32", Attr::ReadNone, word, 93, &[place]);
        let x = shader.m.cast(c, Cast::UiToFp, x, float);
        let [zero, below, one, two] = [0, SIGN, ONE, 0x4000_0000].map(|bits| shader.m.f32(bits));
        let mut p = Program(&mut shader);
        let [least, turned, higher, most] = [(false, x, one), (false, one, x), (false, x, two), (true, x, one)]
            .map(|(max, a, b)| p.extreme(max, a, b));
        let kept = shader.m.cast(c, Cast::Bitcast, least, word);
        let kept = shader.m.cast(c, Cast::Bitcast, kept, float);
        for v in [least, turned, kept] {
            assert_eq!(held_under_one(&shader.m, true, v, zero), Some(v));
            assert_eq!(held_under_one(&shader.m, true, zero, v), Some(v));
            assert_eq!(held_under_one(&shader.m, false, v, zero), None);
            assert_eq!(held_under_one(&shader.m, true, v, below), None);
        }
        for v in [higher, most, x] {
            assert_eq!(held_under_one(&shader.m, true, v, zero), None);
        }
    }

    #[test]
    fn the_answer_of_the_card_holds_for_the_translation_that_asks_for_it() {
        for ordered in [true, false] {
            assert_eq!(with(ordered, || with(!ordered, host_zeros_ordered)), !ordered);
            assert_eq!(with(ordered, host_zeros_ordered), ordered);
        }
    }

    #[test]
    fn the_answer_of_the_card_is_part_of_the_key() {
        use super::super::key::{effective_settings, signature_of};
        let [ordered, not] = [true, false].map(|on| with(on, effective_settings));
        assert_ne!(signature_of(&ordered), signature_of(&not));
        assert_eq!(super::super::key::EffectiveSettings { zeros_ordered: false, ..ordered }, not);
    }

    #[test]
    fn a_nan_of_any_kind_is_taken_and_a_denormal_left_as_it_is_is_told() {
        let (_, expected) = probe();
        assert!(expected.iter().flatten().all(|&bits| bits == flushed(bits)));
        let mut written = expected.clone();
        for word in written.iter_mut().flatten().filter(|bits| f32::from_bits(**bits).is_nan()) {
            *word = 0x7FFF_FFFF;
        }
        assert_eq!(apart(&written, &expected), Vec::<String>::new());
        written[0][0] = SIGN;
        written[1][1] |= 1;
        assert_eq!(apart(&written, &expected).len(), 2);
    }

    #[test]
    fn the_probe_flushes_the_denormals_as_the_programs_of_the_title_do() {
        use super::super::shader::TEST_FP32_FTZ;
        let was = TEST_FP32_FTZ.get();
        let [flushed, any] = [true, false].map(|ftz| {
            TEST_FP32_FTZ.set(Some(ftz));
            probe().0
        });
        TEST_FP32_FTZ.set(was);
        assert_ne!(flushed, any);
    }

    #[test]
    fn the_probe_is_a_program_the_validator_takes() {
        use super::super::validator::Validator;
        let (mut code, _) = probe();
        if let Ok(mut validator) = Validator::load(Validator::default_path().as_deref()) {
            validator.validate(&mut code).unwrap();
        }
    }
}

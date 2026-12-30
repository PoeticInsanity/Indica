// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::with_halves_read_as_they_are;
use crate::emit::bitcode::interp::{first_difference, run_with_lanes_alike};
use crate::emit::bitcode::{Attr, Bin, Cast, Module, Op, Term, V, pred};

type Word = fn(&mut Module, usize, V) -> V;

fn masked(m: &mut Module, b: usize, x: V) -> V {
    let k = m.i32(0xFFFF);
    m.bin(b, Bin::And, x, k)
}

fn index_in(m: &mut Module, b: usize, x: V) -> V {
    let (low, five) = (masked(m, b, x), m.i32(5));
    let bytes = m.bin(b, Bin::Shl, low, five);
    m.bin(b, Bin::LShr, bytes, five)
}

fn high(m: &mut Module, b: usize, x: V) -> V {
    let k = m.i32(16);
    m.bin(b, Bin::LShr, x, k)
}

fn at_most(m: &mut Module, b: usize, x: V) -> V {
    let (word, k) = (m.int(32), m.i32(4095));
    m.emit_dx_op(b, "binary.i32", Attr::ReadNone, word, 40, &[x, k])
}

fn one_more_bit(m: &mut Module, b: usize, x: V) -> V {
    let k = m.i32(0x1_FFFF);
    m.bin(b, Bin::And, x, k)
}

fn is_set(m: &mut Module, b: usize, x: V, bit: u32) -> V {
    let (k, zero) = (m.i32(bit), m.i32(0));
    let kept = m.bin(b, Bin::And, x, k);
    m.cmp(b, pred::NE, kept, zero)
}

fn yes_or_no(m: &mut Module, b: usize, x: V) -> V {
    let (set, word) = (is_set(m, b, x, 1), m.int(32));
    m.cast(b, Cast::ZExt, set, word)
}

fn one_of_three(m: &mut Module, b: usize, x: V) -> V {
    let (one, other) = (is_set(m, b, x, 1), is_set(m, b, x, 2));
    let [low, middle, high] = [3, 255, 0x7FFF].map(|k| m.i32(k));
    let upper = m.select(b, other, middle, high);
    m.select(b, one, low, upper)
}

fn one_with_the_sign_of_a_half(m: &mut Module, b: usize, x: V) -> V {
    let one = is_set(m, b, x, 1);
    let [low, high] = [3, 0x8000].map(|k| m.i32(k));
    m.select(b, one, low, high)
}

fn all_the_bits_of_a_half(m: &mut Module, b: usize, x: V) -> V {
    let (one, other) = (is_set(m, b, x, 1), is_set(m, b, x, 2));
    let [low, middle, high] = [0, 7, 0xFFFF].map(|k| m.i32(k));
    let upper = m.select(b, other, high, middle);
    m.select(b, one, low, upper)
}

fn half_or_number(m: &mut Module, b: usize, x: V) -> V {
    let (one, low, k) = (is_set(m, b, x, 1), masked(m, b, x), m.i32(3));
    m.select(b, one, low, k)
}

fn read_from_a_lane(of: Word) -> Module {
    let mut m = Module::default();
    let (void, word) = (m.void(), m.int(32));
    let main = m.func_ty(void, vec![]);
    m.ptr(main);
    m.function("main", main, None, true);
    let b = m.new_block();
    let kept = m.array(4, word);
    let (from, to) = (m.global("from", word, 3), m.global("to", kept, 3));
    let x = m.load(b, from);
    let (value, lane, across) = (of(&mut m, b, x), m.i32(2), m.i8(0));
    let reads: [(&str, u32, &[V]); 4] = [
        ("waveReadLaneFirst.i32", 118, &[value]),
        ("waveReadLaneAt.i32", 117, &[value, lane]),
        ("quadReadLaneAt.i32", 122, &[value, lane]),
        ("quadOp.i32", 123, &[value, across]),
    ];
    for (n, (name, code, args)) in reads.into_iter().enumerate() {
        let read = m.emit_dx_op(b, name, Attr::NoUnwind, word, code, args);
        let n = m.i32(n as u32);
        let place = m.element(b, to, n);
        m.store(b, place, read);
    }
    m.terminate(b, Term::Ret);
    m
}

#[test]
fn a_half_word_is_asked_whole_from_a_lane_and_comes_back_the_same() {
    let halves: [Word; 7] =
        [masked, index_in, high, at_most, half_or_number, one_with_the_sign_of_a_half, all_the_bits_of_a_half];
    for of in halves {
        let before = read_from_a_lane(of);
        let mut m = before.clone();
        assert_eq!(m.whole_lane_reads(), 4);
        for seed in 0..32 {
            let apart = first_difference(&run_with_lanes_alike(&before, seed), &run_with_lanes_alike(&m, seed));
            assert!(apart.is_none(), "{apart:?}");
        }
        let lanes = |m: &Module| -> Vec<(u32, Vec<V>)> {
            let calls = m.blocks[0].body.iter().filter_map(|&i| match &m.insts[i as usize].op {
                Op::Call(f, args) if args.len() > 1 && m.func_ids["dx.op.waveReadLaneFirst.i32"] <= *f => Some((*f, args[2..].to_vec())),
                _ => None,
            });
            calls.collect()
        };
        assert_eq!(lanes(&before), lanes(&m), "the lane asked is another");
        assert_eq!(m.whole_lane_reads(), 0, "a half word is still read as it is");
        m.write();
    }
}

#[test]
fn a_whole_word_and_a_choice_of_numbers_are_read_from_a_lane_as_they_were() {
    let number: Word = |m, _, _| m.i32(7);
    for of in [|_, _, x| x, one_more_bit, number, yes_or_no, one_of_three] as [Word; 5] {
        let mut m = read_from_a_lane(of);
        let was = m.clone().write();
        assert_eq!(m.whole_lane_reads(), 0);
        assert_eq!(m.write(), was);
    }
    let mut m = read_from_a_lane(masked);
    assert_eq!(with_halves_read_as_they_are(|| m.whole_lane_reads()), 0);
}

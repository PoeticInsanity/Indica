// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Lists, first_difference, run, with_lists, with_lists_of};
use crate::emit::bitcode::{Attr, Bin, Cast, Module, Term, V, pred};
use crate::emit::shader::{SLOT_SHIFTS, SLOT_STRIDES_COUNT, SLOT_TABLES, Shader, TABLE_SLOT_MASK};

const WORDS: u32 = 4;

fn read(s: &mut Shader, list: u8, byte: V, words: u32) -> V {
    let (block, h) = (s.entry, s.root_srv_handle(list));
    let (iu, mask, align) = (s.m.undef(s.t.i32), s.m.i8((1 << words) - 1), s.m.i32(4));
    let res = s.t.res_ret;
    s.op(block, "rawBufferLoad.f32", Attr::ReadOnly, res, 139, &[h, byte, iu, mask, align])
}

fn word_of(s: &mut Shader, read: V, at: u32) -> V {
    let (block, i32t) = (s.entry, s.t.i32);
    let f = s.m.extract(block, read, at);
    s.m.cast(block, Cast::Bitcast, f, i32t)
}

fn shifts_kept(from_the_words: bool) -> Module {
    let mut s = Shader::new(false);
    let (block, void) = (s.entry, s.t.void);
    let [zero, two, twelve, bits, last, slots] =
        [0, 2, 12, 26, SLOT_STRIDES_COUNT - 1, TABLE_SLOT_MASK].map(|k| s.m.i32(k));
    let to = s.heap_handle(block, zero, false, false, (11 | 0x1000, 0));
    for row in 0..4 {
        let byte = s.m.i32(16 * row);
        let words = read(&mut s, SLOT_TABLES, byte, WORDS);
        for at in 0..WORDS {
            let word = word_of(&mut s, words, at);
            let in_heap = s.m.cmp(block, pred::SLT, word, zero);
            let shift = if from_the_words {
                let high = s.m.bin(block, Bin::LShr, word, bits);
                s.m.bin(block, Bin::And, high, twelve)
            } else {
                let slot = s.m.bin(block, Bin::And, word, slots);
                let i32t = s.t.i32;
                let slot = s.op(block, "binary.i32", Attr::ReadNone, i32t, 40, &[slot, last]);
                let byte = s.m.bin(block, Bin::Shl, slot, two);
                let shift = read(&mut s, SLOT_SHIFTS, byte, 1);
                word_of(&mut s, shift, 0)
            };
            let shift = s.m.select(block, in_heap, zero, shift);
            let place = s.m.i32(256 + 16 * row + 4 * at);
            let (iu, mask, align) = (s.m.undef(s.t.i32), s.m.i8(1), s.m.i32(4));
            s.op(block, "rawBufferStore.i32", Attr::NoUnwind, void, 140, &[to, place, iu, shift, iu, iu, iu, mask, align]);
        }
    }
    s.m.terminate(block, Term::Ret);
    s.m
}

#[test]
fn a_shift_from_the_word_of_a_list_is_the_one_of_the_table_only_while_the_two_agree() {
    let (table, words) = (shifts_kept(false), shifts_kept(true));
    let apart = |lists| (0..64).filter(|&seed| with_lists(lists, || first_difference(&run(&table, seed), &run(&words, seed))).is_some()).count();
    assert_eq!(apart(Lists::Agreeing), 0);
    assert_eq!(apart(Lists::Apart), 64, "a word that says another shift than the table is not seen");
    assert!(apart(Lists::Drawn) > 32, "lists drawn like any other buffer agree by chance alone");
}

#[test]
fn a_form_that_reads_the_table_is_given_lists_without_shifts() {
    let (table, words) = (shifts_kept(false), shifts_kept(true));
    let given = |lists, packed, m: &Module, seed| with_lists(lists, || with_lists_of(packed, || run(m, seed)));
    for lists in [Lists::Agreeing, Lists::Apart] {
        let differs = |packed, seed| {
            first_difference(&given(lists, false, &table, seed), &given(lists, packed, &words, seed)).is_some()
        };
        let apart = |packed: bool| (0..64).filter(|&seed| differs(packed, seed)).count();
        assert_eq!(apart(true), if lists == Lists::Agreeing { 0 } else { 64 }, "{lists:?}");
        assert_eq!(apart(false), 64, "{lists:?}: a word without its shift passes for one that has it");
    }
}

#[test]
fn the_lists_that_agree_name_every_shift_and_the_heap() {
    let shifts = shifts_kept(true);
    let kept: Vec<String> = with_lists(Lists::Agreeing, || (0..8).flat_map(|seed| run(&shifts, seed).events).map(|e| e.to_string()).collect());
    for shift in ["0x0", "0x4", "0x8", "0xc"] {
        assert!(kept.iter().any(|event| event.contains(&format!(", {shift}, "))), "{shift}: {:?}", kept.first());
    }
}

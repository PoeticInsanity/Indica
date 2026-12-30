// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::tests::check_ssa;
use crate::emit::bitcode::interp::{End, first_difference, run};
use crate::emit::bitcode::{Attr, Bin, Cast, Module, Term, V, pred};
use crate::emit::shader::{SLOT_SHIFTS, SLOT_STRIDES, SLOT_STRIDES_COUNT, SLOT_TABLES, Shader};

const SIZE: i64 = 72;
const WORD: i64 = 139;

fn picture(s: &mut Shader) -> V {
    let slot = s.m.i32(7);
    s.heap_handle(s.entry, slot, false, false, (2, 0x409))
}

fn width(s: &mut Shader, block: usize, picture: V, level: u32) -> V {
    let i32t = s.t.i32;
    let dims = s.m.named_struct("dx.types.Dimensions", vec![i32t; 4]);
    let level = s.m.i32(level);
    let d = s.op(block, "getDimensions", Attr::ReadOnly, dims, 72, &[picture, level]);
    s.m.extract(block, d, 0)
}

fn word(s: &mut Shader, block: usize, from: V, byte: V) -> V {
    let (iu, mask, align) = (s.m.undef(s.t.i32), s.m.i8(1), s.m.i32(4));
    let r = s.op(block, "rawBufferLoad.f32", Attr::ReadOnly, s.t.res_ret, 139, &[from, byte, iu, mask, align]);
    let f = s.m.extract(block, r, 0);
    s.m.cast(block, Cast::Bitcast, f, s.t.i32)
}

fn same(a: &Module, b: &Module) {
    for seed in 0..256 {
        let (x, y) = (run(a, seed), run(b, seed));
        assert_eq!(x.end, End::Ret);
        assert_eq!(first_difference(&x, &y), None, "seed {seed}");
    }
}

fn asks(m: &Module, code: i64) -> Vec<(usize, usize)> {
    let ask = |&i: &u32| m.op_code(i) == Some(code);
    let count = |b: usize| (b, m.blocks[b].body.iter().filter(|i| ask(i)).count());
    (0..m.blocks.len()).map(count).filter(|x| x.1 > 0).collect()
}

fn write(s: &mut Shader, block: usize, x: V) {
    let nine = s.m.i32(9);
    let out = s.heap_handle(block, nine, false, false, (11 | 0x1000, 0));
    let (void, iu) = (s.t.void, s.m.undef(s.t.i32));
    let (mask, align) = (s.m.i8(1), s.m.i32(4));
    s.op(block, "rawBufferStore.i32", Attr::NoUnwind, void, 140, &[out, nine, iu, x, iu, iu, iu, mask, align]);
}

fn once(m: &Module) -> Module {
    let mut m = m.clone();
    m.ask_sizes_once();
    check_ssa(&m);
    m
}

fn branched(sides: [Option<u32>; 2], after: bool) -> (Module, [usize; 4]) {
    let mut s = Shader::new(false);
    let entry = s.entry;
    let i32t = s.t.i32;
    let picture = picture(&mut s);
    let zero = s.m.i32(0);
    let group = s.op(entry, "groupId.i32", Attr::ReadNone, i32t, 94, &[zero]);
    let odd = s.m.cmp(entry, pred::NE, group, zero);
    let blocks = [entry, s.m.new_block(), s.m.new_block(), s.m.new_block()];
    let [_, left, right, end] = blocks;
    s.m.terminate(entry, Term::CondBr(odd, left, right));
    let mut met = Vec::new();
    for (b, level) in [left, right].into_iter().zip(sides) {
        let x = match level {
            Some(level) => width(&mut s, b, picture, level),
            None => zero,
        };
        let plus = s.m.i32(b as u32);
        met.push((s.m.bin(b, Bin::Add, x, plus), b));
        s.m.terminate(b, Term::Br(end));
    }
    let x = s.m.phi(end, i32t);
    s.m.set_phi(x, met);
    let y = if after { width(&mut s, end, picture, 0) } else { zero };
    let sum = s.m.bin(end, Bin::Mul, x, y);
    let sum = s.m.bin(end, Bin::Xor, sum, x);
    write(&mut s, end, sum);
    s.m.terminate(end, Term::Ret);
    (s.m, blocks)
}

#[test]
fn a_size_every_way_asks_for_is_asked_once_before_the_ways_part() {
    for after in [false, true] {
        let (plain, [entry, ..]) = branched([Some(0), Some(0)], after);
        let m = once(&plain);
        assert_eq!(asks(&m, SIZE), [(entry, 1)]);
        same(&plain, &m);
    }
}

#[test]
fn a_size_one_way_asks_for_stays_on_that_way() {
    let (plain, [_, left, ..]) = branched([Some(0), None], false);
    let m = once(&plain);
    assert_eq!(asks(&m, SIZE), [(left, 1)]);
    let (plain, [entry, ..]) = branched([Some(0), None], true);
    let m = once(&plain);
    assert_eq!(asks(&m, SIZE), [(entry, 1)], "asked after the ways meet, so on both");
    same(&plain, &m);
}

#[test]
fn the_sizes_of_two_levels_stay_two_questions() {
    let (plain, [_, left, right, _]) = branched([Some(0), Some(1)], false);
    let m = once(&plain);
    assert_eq!(asks(&m, SIZE), [(left, 1), (right, 1)]);
    same(&plain, &m);
}

#[test]
fn a_size_asked_at_each_turn_of_a_loop_leaves_it() {
    let mut s = Shader::new(false);
    let entry = s.entry;
    let i32t = s.t.i32;
    let picture = picture(&mut s);
    let (header, end) = (s.m.new_block(), s.m.new_block());
    let [zero, one, three] = [0, 1, 3].map(|k| s.m.i32(k));
    s.m.terminate(entry, Term::Br(header));
    let n = s.m.phi(header, i32t);
    let x = width(&mut s, header, picture, 0);
    let y = width(&mut s, header, picture, 0);
    let sum = s.m.bin(header, Bin::Add, x, y);
    let sum = s.m.bin(header, Bin::Add, sum, n);
    write(&mut s, header, sum);
    let next = s.m.bin(header, Bin::Add, n, one);
    let more = s.m.cmp(header, pred::IULT, next, three);
    s.m.terminate(header, Term::CondBr(more, header, end));
    s.m.set_phi(n, vec![(zero, entry), (next, header)]);
    s.m.terminate(end, Term::Ret);
    let m = once(&s.m);
    assert_eq!(asks(&m, SIZE), [(entry, 1)]);
    same(&s.m, &m);
}

fn table_word(s: &mut Shader, block: usize, table: u8, slot: V, held: bool) -> V {
    let i32t = s.t.i32;
    let last = s.m.i32(SLOT_STRIDES_COUNT - 1);
    let slot = if held { s.op(block, "binary.i32", Attr::ReadNone, i32t, 40, &[slot, last]) } else { slot };
    let two = s.m.i32(2);
    let byte = s.m.bin(block, Bin::Shl, slot, two);
    let from = s.root_srv_handle(table);
    word(s, block, from, byte)
}

fn behind_two_branches(table: u8, held: bool, known_late: bool) -> (Module, [usize; 3]) {
    let mut s = Shader::new(false);
    let entry = s.entry;
    let i32t = s.t.i32;
    let zero = s.m.i32(0);
    let group = s.op(entry, "groupId.i32", Attr::ReadNone, i32t, 94, &[zero]);
    let [outer, inner, end] = [(); 3].map(|()| s.m.new_block());
    let some = s.m.cmp(entry, pred::NE, group, zero);
    s.m.terminate(entry, Term::CondBr(some, outer, end));
    let four = s.m.i32(4);
    let place = s.m.bin(outer, Bin::Mul, group, four);
    let seven = s.m.i32(7);
    let data = s.heap_handle(entry, seven, false, false, (11, 0));
    let slot = if known_late { word(&mut s, outer, data, place) } else { group };
    let more = s.m.cmp(outer, pred::IUGT, group, four);
    s.m.terminate(outer, Term::CondBr(more, inner, end));
    let stride = table_word(&mut s, inner, table, slot, held);
    write(&mut s, inner, stride);
    s.m.terminate(inner, Term::Br(end));
    s.m.terminate(end, Term::Ret);
    (s.m, [entry, outer, inner])
}

fn early(m: &Module) -> Module {
    let mut m = m.clone();
    m.ask_tables_early();
    check_ssa(&m);
    m
}

#[test]
fn a_table_word_is_asked_as_soon_as_its_slot_is_known() {
    for (table, held) in [(SLOT_STRIDES, true), (SLOT_SHIFTS, true), (SLOT_TABLES, false)] {
        let (plain, [entry, _, inner]) = behind_two_branches(table, held, false);
        assert_eq!(asks(&plain, WORD), [(inner, 1)]);
        let m = early(&plain);
        assert_eq!(asks(&m, WORD), [(entry, 1)]);
        same(&plain, &m);
        let (plain, [_, outer, _]) = behind_two_branches(table, held, true);
        let m = early(&plain);
        assert_eq!(asks(&m, WORD), [(outer, 2)]);
        same(&plain, &m);
    }
}

#[test]
fn a_word_whose_place_may_leave_the_table_stays_behind_its_branch() {
    for table in [SLOT_STRIDES, SLOT_SHIFTS] {
        let (plain, [_, _, inner]) = behind_two_branches(table, false, false);
        let m = early(&plain);
        assert_eq!(asks(&m, WORD), [(inner, 1)], "table {table}");
        same(&plain, &m);
    }
}

#[test]
fn a_table_word_leaves_a_loop_and_never_enters_one() {
    let mut s = Shader::new(false);
    let entry = s.entry;
    let i32t = s.t.i32;
    let [zero, one, three] = [0, 1, 3].map(|k| s.m.i32(k));
    let group = s.op(entry, "groupId.i32", Attr::ReadNone, i32t, 94, &[zero]);
    let (header, end) = (s.m.new_block(), s.m.new_block());
    s.m.terminate(entry, Term::Br(header));
    let n = s.m.phi(header, i32t);
    let fixed = table_word(&mut s, header, SLOT_STRIDES, group, true);
    let moving = table_word(&mut s, header, SLOT_STRIDES, n, true);
    let sum = s.m.bin(header, Bin::Add, fixed, moving);
    write(&mut s, header, sum);
    let next = s.m.bin(header, Bin::Add, n, one);
    let more = s.m.cmp(header, pred::IULT, next, three);
    s.m.terminate(header, Term::CondBr(more, header, end));
    s.m.set_phi(n, vec![(zero, entry), (next, header)]);
    let after = table_word(&mut s, end, SLOT_SHIFTS, n, true);
    write(&mut s, end, after);
    s.m.terminate(end, Term::Ret);
    let m = early(&s.m);
    assert_eq!(asks(&m, WORD), [(entry, 1), (header, 1), (end, 1)]);
    same(&s.m, &m);
}

#[test]
fn only_as_many_words_are_kept_early_as_registers_allow() {
    let mut s = Shader::new(false);
    let i32t = s.t.i32;
    let mut at = s.entry;
    let zero = s.m.i32(0);
    let group = s.op(at, "groupId.i32", Attr::ReadNone, i32t, 94, &[zero]);
    let mut sum = group;
    for k in 0..200 {
        let (side, join) = (s.m.new_block(), s.m.new_block());
        let some = s.m.cmp(at, pred::NE, sum, zero);
        s.m.terminate(at, Term::CondBr(some, side, join));
        let slot = s.m.i32(k);
        let x = table_word(&mut s, side, SLOT_STRIDES, slot, true);
        let more = s.m.bin(side, Bin::Add, sum, x);
        s.m.terminate(side, Term::Br(join));
        let met = s.m.phi(join, i32t);
        s.m.set_phi(met, vec![(more, side), (sum, at)]);
        (sum, at) = (met, join);
    }
    write(&mut s, at, sum);
    s.m.terminate(at, Term::Ret);
    let m = early(&s.m);
    assert!(m.peak_live() <= 56, "{}", m.peak_live());
    let (first, all) = (asks(&m, WORD)[0], asks(&m, WORD).iter().map(|x| x.1).sum::<usize>());
    assert!(first.0 == s.entry && (30..200).contains(&first.1), "{first:?}");
    assert_eq!(all, 200);
    same(&s.m, &m);
}

#[test]
fn a_program_that_asks_once_and_early_is_left_as_it_is() {
    let mut s = Shader::new(false);
    let entry = s.entry;
    let zero = s.m.i32(0);
    let group = s.op(entry, "groupId.i32", Attr::ReadNone, s.t.i32, 94, &[zero]);
    let picture = picture(&mut s);
    let x = width(&mut s, entry, picture, 0);
    let y = table_word(&mut s, entry, SLOT_STRIDES, group, true);
    let sum = s.m.bin(entry, Bin::Add, x, y);
    write(&mut s, entry, sum);
    s.m.terminate(entry, Term::Ret);
    let before = s.m.write();
    assert!(!s.m.ask_tables_early() && !s.m.ask_sizes_once());
    assert_eq!(s.m.write(), before);
}

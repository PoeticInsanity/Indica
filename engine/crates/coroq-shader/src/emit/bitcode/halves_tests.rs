// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::pairs::WAVE_LANE_INDEX;
use super::super::{Attr, Cast, pred};
use super::*;

const FENCE: u32 = 8;
const WAIT: u32 = 1 | 8;

fn op(m: &mut Module, b: usize, name: &str, code: u32, ret: Ty, args: &[V]) -> V {
    let types: Vec<Ty> = args.iter().map(|&a| m.type_of(a)).collect();
    let f = m.dx_func(name, Attr::NoUnwind, ret, &types);
    let code = m.i32(code);
    m.call(b, V::Func(f), [&[code], args].concat())
}

fn barrier(m: &mut Module, b: usize, mode: u32) {
    let (void, mode) = (m.void(), m.i32(mode));
    op(m, b, "barrier", BARRIER as u32, void, &[mode]);
}

fn told(m: &Module, one_wave: bool, lds: u32) -> Vec<String> {
    let found = m.halves(one_wave, lds).told;
    found.iter().map(|l| l.split_once("; lanes ").map_or(l.as_str(), |l| l.0).to_owned()).collect()
}

fn first_lane_writes(m: &mut Module, order: Option<u32>) {
    let i32t = m.int(32);
    let arr = m.array(8, i32t);
    let lds = m.global("lds", arr, GROUP_SPACE);
    let [entry, under, join] = [0; 3].map(|_| m.new_block());
    let lane = op(m, entry, "waveGetLaneIndex", WAVE_LANE_INDEX as u32, i32t, &[]);
    let k0 = m.i32(0);
    let first = m.cmp(entry, pred::EQ, lane, k0);
    m.terminate(entry, Term::CondBr(first, under, join));
    let cell = m.element(under, lds, k0);
    m.store(under, cell, lane);
    m.terminate(under, Term::Br(join));
    if let Some(mode) = order {
        barrier(m, join, mode);
    }
    let cell = m.element(join, lds, k0);
    m.load(join, cell);
    m.terminate(join, Term::Ret);
}

fn sized(m: &mut Module, size: [u32; 3]) {
    let [x, y, z, tag] = [size[0], size[1], size[2], 4].map(|k| {
        let k = m.i32(k);
        Some(m.md_value(k))
    });
    let size = Some(m.md_node(vec![x, y, z]));
    let props = Some(m.md_node(vec![tag, size]));
    let entry = m.md_node(vec![None, None, None, None, props]);
    m.named_md("dx.entryPoints", vec![entry]);
}

#[test]
fn a_cell_one_lane_writes_and_the_others_read_is_told_until_the_two_are_ordered() {
    let line = |waves, lanes| format!("1 x read after write, group read group write, {waves} (one place / one place; lanes {lanes} at 0)");
    let [one, two] = [vec![line("one wave", "1 and 0")], vec![line("two waves", "0 and 32")]];
    for (order, one_wave, two_waves) in [(None, &one, &two), (Some(FENCE), &vec![], &two), (Some(WAIT), &vec![], &vec![])] {
        let mut m = Module::default();
        first_lane_writes(&mut m, order);
        assert_eq!(&m.halves(true, 8).told, one_wave, "{order:?}");
        assert_eq!(&m.halves(false, 8).told, two_waves, "{order:?}");
    }
}

#[test]
fn the_words_the_waves_exchange_are_not_the_titles() {
    let mut m = Module::default();
    first_lane_writes(&mut m, None);
    assert_eq!(m.halves(false, 0), Halves::default());
}

const TYPED: u32 = 1 << 12 | 10;
const WRITTEN: u32 = 1 << 12 | 11;

fn view(m: &mut Module, b: usize, kind: u32) -> V {
    view_at(m, b, kind, 0)
}

fn view_at(m: &mut Module, b: usize, kind: u32, slot: u32) -> V {
    let i32t = m.int(32);
    let [kind, k0, slot] = [kind, 0, slot].map(|k| m.i32(k));
    let two = m.named_struct("dx.types.ResourceProperties", vec![i32t; 2]);
    let what = m.aggregate(two, &[kind, k0]);
    let raw = op(m, b, "createHandleFromHeap", 218, i32t, &[slot]);
    op(m, b, "annotateHandle", 216, i32t, &[raw, what])
}

fn id(m: &mut Module, b: usize, group: bool) -> V {
    let (i32t, k0) = (m.int(32), m.i32(0));
    let (name, code) = if group { ("groupId.i32", 94) } else { ("threadId.i32", 93) };
    op(m, b, name, code, i32t, &[k0])
}

fn moved(m: &mut Module, b: usize, at: V, by: Bin, k: u32) -> V {
    let k = m.i32(k);
    m.bin(b, by, at, k)
}

fn stored(m: &mut Module, b: usize, view: V, at: V, v: V) {
    let [k0, k1, k4] = [0, 1, 4].map(|k| m.i32(k));
    let void = m.void();
    op(m, b, "rawBufferStore.i32", 140, void, &[view, at, k0, v, v, v, v, k1, k4]);
}

fn loaded(m: &mut Module, b: usize, view: V, at: V, mask: u32) -> V {
    let [k0, k4, mask] = [0, 4, mask].map(|k| m.i32(k));
    let i32t = m.int(32);
    op(m, b, "rawBufferLoad.i32", 139, i32t, &[view, at, k0, mask, k4])
}

#[test]
fn a_cell_read_then_written_in_one_view_is_told_when_two_lanes_share_it() {
    for (kind, group, lines) in [
        (WRITTEN, true, &["1 x several lanes at once, raw write raw write", "1 x write after read, raw read raw write"][..]),
        (WRITTEN, false, &[]),
        (11, true, &[]),
    ] {
        let mut m = Module::default();
        let b = m.new_block();
        let (view, at) = (view(&mut m, b, kind), id(&mut m, b, group));
        let at = moved(&mut m, b, at, Bin::Shl, 2);
        let read = loaded(&mut m, b, view, at, 1);
        stored(&mut m, b, view, at, read);
        m.terminate(b, Term::Ret);
        let lines: Vec<String> = lines.iter().map(|l| format!("{l}, two waves (group / group")).collect();
        assert_eq!(told(&m, false, 0), lines, "{kind} {group}");
    }
}

#[test]
fn a_lane_that_reads_the_cell_of_its_neighbour_in_any_group_is_only_counted() {
    for (by, mask, lines) in [(4, 1, 1), (4, 0, 1), (0, 3, 1), (0, 1, 0), (256, 1, 0)] {
        let mut m = Module::default();
        let b = m.new_block();
        let (view, at) = (view(&mut m, b, WRITTEN), id(&mut m, b, false));
        let at = moved(&mut m, b, at, Bin::Shl, 2);
        stored(&mut m, b, view, at, at);
        let next = moved(&mut m, b, at, Bin::Add, by);
        loaded(&mut m, b, view, next, mask);
        m.terminate(b, Term::Ret);
        let found = m.halves(false, 0);
        assert_eq!((found.told.len(), found.between_waves), (0, lines), "{by} {mask}");
    }
}

#[test]
fn a_lane_that_reads_the_cell_of_a_neighbour_of_its_group_is_told() {
    for (within, lines, counted) in [(true, 1, 0), (false, 0, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let b = m.new_block();
        let [k1, k2, k6, k63] = [1, 2, 6, 63].map(|k| m.i32(k));
        let v = view(&mut m, b, WRITTEN);
        let group = id(&mut m, b, true);
        let lane = op(&mut m, b, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let next = m.bin(b, Bin::Add, lane, k1);
        let next = if within { m.bin(b, Bin::And, next, k63) } else { next };
        let start = m.bin(b, Bin::Shl, group, k6);
        let [own, next] = [lane, next].map(|l| {
            let at = m.bin(b, Bin::Add, start, l);
            m.bin(b, Bin::Shl, at, k2)
        });
        stored(&mut m, b, v, own, lane);
        loaded(&mut m, b, v, next, 1);
        m.terminate(b, Term::Ret);
        let found = m.halves(false, 0);
        assert_eq!((found.told.len(), found.between_waves), (lines, counted), "{:?}", found.told);
    }
}

#[test]
fn a_cell_a_list_names_is_told_when_another_choice_may_name_it() {
    for (next, lines, listed) in [(false, 0, 1), (true, 1, 0)] {
        let mut m = Module::default();
        let b = m.new_block();
        let (view, at) = (view(&mut m, b, WRITTEN), id(&mut m, b, false));
        let named = loaded(&mut m, b, view, at, 1);
        let other = if next { moved(&mut m, b, named, Bin::Add, 4) } else { named };
        let read = loaded(&mut m, b, view, other, 1);
        stored(&mut m, b, view, named, read);
        m.terminate(b, Term::Ret);
        let from = "lane+memory";
        let doubt = |r: &str| format!("1 x write after read, raw read raw write, two waves perhaps by rawBufferLoad.i32 ({r} / {from}");
        let both = [doubt("lane"), doubt(from)];
        assert_eq!(told(&m, false, 0), both[..1 + lines], "{next}");
        assert_eq!(m.halves(false, 0).listed, listed, "{next}");
    }
}

#[test]
fn two_writes_of_one_cell_are_told_unless_their_order_does_not_count() {
    let mut m = Module::default();
    let b = m.new_block();
    let (v, at) = (view(&mut m, b, WRITTEN), id(&mut m, b, true));
    let (at, k1) = (moved(&mut m, b, at, Bin::Shl, 2), m.i32(1));
    stored(&mut m, b, v, at, k1);
    stored(&mut m, b, v, at, at);
    m.terminate(b, Term::Ret);
    assert_eq!(told(&m, false, 0), ["1 x write after write, raw write raw write, two waves (group / group"]);
    let [at_once, after] = ["several lanes at once", "write after write"].map(|o| format!("{o}, atomic atomic, two waves (group / group"));
    let [one, two] = [format!("1 x {after}"), format!("2 x {at_once}")];
    for (kinds, lines) in [([0, 0], vec![]), ([0, 7], vec![one.clone()]), ([8, 8], vec![two, one])] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let b = m.new_block();
        let (view, at) = (view(&mut m, b, WRITTEN), id(&mut m, b, true));
        let (at, k0) = (moved(&mut m, b, at, Bin::Shl, 2), m.i32(0));
        for kind in kinds {
            let kind = m.i32(kind);
            op(&mut m, b, "atomicBinOp.i32", 78, i32t, &[view, kind, at, k0, k0, at]);
        }
        m.terminate(b, Term::Ret);
        assert_eq!(told(&m, false, 0), lines, "{kinds:?}");
    }
}

#[test]
fn a_cell_chosen_under_a_test_is_the_one_an_access_under_that_test_uses() {
    for (guarded, lines) in [(true, 0), (false, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, under, join] = [0; 3].map(|_| m.new_block());
        let [k0, k1, k12, k16] = [0, 1, 12, 16].map(|k| m.i32(k));
        let v = view(&mut m, entry, WRITTEN);
        let old = loaded(&mut m, entry, v, k12, 1);
        let asks = m.cmp(entry, pred::IUGT, old, k0);
        let cell = m.select(entry, asks, k16, old);
        m.terminate(entry, if guarded { Term::CondBr(asks, under, join) } else { Term::Br(under) });
        op(&mut m, under, "atomicBinOp.i32", 78, i32t, &[v, k0, cell, k0, k0, k1]);
        m.terminate(under, Term::Br(join));
        m.terminate(join, Term::Ret);
        assert_eq!(told(&m, false, 0).len(), lines, "{guarded}");
    }
}

#[test]
fn a_cell_a_known_test_leaves_out_does_not_count() {
    for (joined, guarded) in [(false, true), (true, true), (false, false), (true, false)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, under, beside, last, join, late, out] = [0; 7].map(|_| m.new_block());
        let [k2, k7, k9] = [2, 7, 9].map(|k| m.i32(k));
        let (v, list) = (view(&mut m, entry, WRITTEN), view_at(&mut m, entry, 11, 1));
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let at = m.bin(entry, Bin::Shl, lane, k2);
        let named = loaded(&mut m, entry, list, at, 1);
        let [early, middle] = [k7, k9].map(|k| m.cmp(entry, pred::IULT, lane, k));
        let chosen = m.select(entry, early, at, named);
        m.terminate(entry, Term::CondBr(early, under, beside));
        m.terminate(under, Term::Br(join));
        m.terminate(beside, Term::CondBr(middle, last, join));
        m.terminate(last, Term::Br(join));
        let cell = m.phi(join, i32t);
        m.set_phi(cell, vec![(at, under), (named, beside), (lane, last)]);
        m.terminate(join, if guarded { Term::CondBr(early, late, out) } else { Term::Br(late) });
        for _ in 0..2 {
            stored(&mut m, late, v, if joined { cell } else { chosen }, lane);
        }
        m.terminate(late, Term::Br(out));
        m.terminate(out, Term::Ret);
        let found = m.halves(false, 0);
        assert_eq!(found.listed == 0 && found.told.is_empty(), guarded, "{joined}: {found:?}");
    }
}

#[test]
fn a_cell_two_ways_join_on_is_worked_out_from_the_test_that_parts_them() {
    for (other, lines) in [(8, 0), (0, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, under, join] = [0; 3].map(|_| m.new_block());
        let [k0, k4, k31, read_at] = [0, 4, 31, other].map(|k| m.i32(k));
        let v = view(&mut m, entry, WRITTEN);
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let upper = m.cmp(entry, pred::IUGT, lane, k31);
        m.terminate(entry, Term::CondBr(upper, under, join));
        m.terminate(under, Term::Br(join));
        let cell = m.phi(join, i32t);
        m.set_phi(cell, vec![(k4, under), (k0, entry)]);
        stored(&mut m, join, v, cell, lane);
        loaded(&mut m, join, v, read_at, 1);
        m.terminate(join, Term::Ret);
        let found = told(&m, false, 0);
        assert_eq!(found.iter().filter(|l| l.contains("read after write")).count(), lines, "{other}: {found:?}");
    }
}

#[test]
fn a_wait_that_orders_group_memory_alone_leaves_the_views_unordered() {
    for (mode, lines) in [(1 | 8, 1), (1 | 2 | 8, 0), (2 | 8, 1)] {
        let mut m = Module::default();
        let b = m.new_block();
        let k4 = m.i32(4);
        let v = view(&mut m, b, WRITTEN);
        stored(&mut m, b, v, k4, k4);
        barrier(&mut m, b, mode);
        loaded(&mut m, b, v, k4, 1);
        m.terminate(b, Term::Ret);
        assert_eq!(told(&m, false, 0).len(), lines, "{mode}");
    }
}

#[test]
fn a_cell_read_before_a_wait_of_the_group_and_written_after_it_is_only_counted() {
    for (mode, read_after, lines, counted) in [(1 | 8, false, 0, 1), (8, false, 1, 0), (1 | 8, true, 1, 0), (1 | 2 | 8, false, 0, 0)] {
        let mut m = Module::default();
        let b = m.new_block();
        let k4 = m.i32(4);
        let v = view(&mut m, b, WRITTEN);
        if read_after {
            stored(&mut m, b, v, k4, k4);
        } else {
            loaded(&mut m, b, v, k4, 1);
        }
        barrier(&mut m, b, mode);
        if read_after {
            loaded(&mut m, b, v, k4, 1);
        } else {
            stored(&mut m, b, v, k4, k4);
        }
        m.terminate(b, Term::Ret);
        let found = m.halves(false, 0);
        assert_eq!((found.told.len(), found.read_first), (lines, counted), "{mode} {read_after}");
    }
}

#[test]
fn a_view_read_by_elements_and_counted_in_by_bytes_is_compared_from_its_start() {
    for (element, byte, lines) in [(3, 0, 0), (3, 12, 1), (3, 16, 0), (0, 0, 1)] {
        let mut m = Module::default();
        let (i32t, f32t) = (m.int(32), m.float());
        let b = m.new_block();
        let [k0, k4, k31, cell, offset] = [0, 4, 31, element, byte].map(|k| m.i32(k));
        let slot = op(&mut m, b, "cbufferLoad.i32", 58, i32t, &[k0, k0, k4]);
        let top = m.bin(b, Bin::LShr, slot, k31);
        let raw = m.cmp(b, pred::NE, top, k0);
        let by_slot = m.bin(b, Bin::Shl, slot, k4);
        let of_table = op(&mut m, b, "rawBufferLoad.f32", 139, f32t, &[k0, slot, k0, k4, k4]);
        let of_table = m.cast(b, Cast::Bitcast, of_table, i32t);
        let start = m.select(b, raw, by_slot, of_table);
        let at = m.bin(b, Bin::Add, start, offset);
        let [typed, bytes] = [TYPED, WRITTEN].map(|kind| view(&mut m, b, kind));
        op(&mut m, b, "bufferLoad.i32", 68, i32t, &[typed, cell, k0]);
        op(&mut m, b, "atomicBinOp.i32", 78, i32t, &[bytes, k0, at, k0, k0, k4]);
        m.terminate(b, Term::Ret);
        assert_eq!(told(&m, false, 0).len(), lines, "{element} {byte}");
    }
}

#[test]
fn the_number_a_wave_draws_for_itself_tells_its_lanes_from_the_others() {
    for (counter, apart, lines) in [("lds", 0, 0), ("lds", 32, 1), (PAIRS_COUNTER, 0, 0), (PAIRS_COUNTER, 32, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [words, one] = [65, 1].map(|n| m.array(n, i32t));
        let lds = m.global("lds", words, GROUP_SPACE);
        let b = m.new_block();
        let [k0, k32, own, apart] = [0, 32, 64, apart].map(|k| m.i32(k));
        let lane = op(&mut m, b, "waveGetLaneIndex", WAVE_LANE_INDEX as u32, i32t, &[]);
        let first = m.cmp(b, pred::EQ, lane, k0);
        let by = m.select(b, first, k32, k0);
        let word = if counter == PAIRS_COUNTER {
            let alone = m.global(counter, one, GROUP_SPACE);
            m.element(b, alone, k0)
        } else {
            m.element(b, lds, own)
        };
        m.store(b, word, k0);
        let drawn = m.atomic(b, Rmw::Add, word, by);
        let base = op(&mut m, b, "waveReadLaneFirst.i32", 118, i32t, &[drawn]);
        let mine = m.bin(b, Bin::Add, base, lane);
        let cell = m.element(b, lds, mine);
        m.store(b, cell, lane);
        let read = m.bin(b, Bin::Xor, mine, apart);
        let cell = m.element(b, lds, read);
        m.load(b, cell);
        m.terminate(b, Term::Ret);
        assert_eq!(told(&m, false, 64).len(), lines, "{counter} {lines}");
    }
}

#[test]
fn a_cell_two_ways_join_on_is_that_of_the_way_an_access_is_on() {
    for (read_on, kept) in [false, true].into_iter().flat_map(|on| (0..5).map(move |kept| (on, kept))) {
        let mut m = Module::default();
        let (i32t, i1t) = (m.int(32), m.int(1));
        let [entry, under, join, late, out] = [0; 5].map(|_| m.new_block());
        let [k0, k2, k7, all] = [0, 2, 7, u32::MAX].map(|k| m.i32(k));
        let [no, yes] = [false, true].map(|k| m.bool(k));
        let v = view(&mut m, entry, WRITTEN);
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let at = m.bin(entry, Bin::Shl, lane, k2);
        let early = m.cmp(entry, pred::IULT, lane, k7);
        let (chosen, wide) = (m.select(entry, early, all, k0), m.cast(entry, Cast::SExt, early, i32t));
        m.terminate(entry, Term::CondBr(early, under, join));
        let read = loaded(&mut m, under, v, at, 1);
        m.terminate(under, Term::Br(join));
        let [cell, number, bit] = [i32t, i32t, i1t].map(|t| m.phi(join, t));
        m.set_phi(cell, vec![(at, entry), (read, under)]);
        m.set_phi(number, vec![(k0, entry), (all, under)]);
        m.set_phi(bit, vec![(no, entry), (yes, under)]);
        let on = match kept {
            0 => early,
            1 => m.cmp(join, pred::EQ, all, number),
            2 => bit,
            3 => m.cmp(join, pred::NE, chosen, k0),
            _ => m.cmp(join, pred::EQ, wide, all),
        };
        m.terminate(join, if read_on { Term::CondBr(on, late, out) } else { Term::CondBr(on, out, late) });
        stored(&mut m, late, v, cell, lane);
        m.terminate(late, Term::Br(out));
        m.terminate(out, Term::Ret);
        let found = told(&m, false, 0);
        assert_eq!(found.is_empty(), !read_on, "{kept}: {found:?}");
    }
}

#[test]
fn a_lane_stays_out_only_where_no_word_of_memory_can_bring_it_in() {
    for (held, lines) in [(true, 0), (false, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, under, join] = [0; 3].map(|_| m.new_block());
        let [k0, k4, all] = [0, 4, u32::MAX].map(|k| m.i32(k));
        let v = view(&mut m, entry, WRITTEN);
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let first = m.cmp(entry, pred::EQ, lane, k0);
        let read = loaded(&mut m, entry, v, k4, 1);
        let kept = if held { m.select(entry, first, read, k0) } else { read };
        let mark = m.select(entry, first, all, kept);
        let runs = m.cmp(entry, pred::EQ, mark, all);
        m.terminate(entry, Term::CondBr(runs, under, join));
        stored(&mut m, under, v, k0, lane);
        m.terminate(under, Term::Br(join));
        m.terminate(join, Term::Ret);
        let found = told(&m, false, 0);
        assert_eq!(found.len(), lines, "{found:?}");
    }
}

#[test]
fn a_turn_of_a_loop_keeps_no_lane_out() {
    let mut m = Module::default();
    let i32t = m.int(32);
    let [entry, head, under, next, out] = [0; 5].map(|_| m.new_block());
    let [k0, k1, k64] = [0, 1, 64].map(|k| m.i32(k));
    let v = view(&mut m, entry, WRITTEN);
    let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
    m.terminate(entry, Term::Br(head));
    let turn = m.phi(head, i32t);
    let mine = m.cmp(head, pred::EQ, lane, turn);
    m.terminate(head, Term::CondBr(mine, under, next));
    stored(&mut m, under, v, k0, lane);
    m.terminate(under, Term::Br(next));
    let after = m.bin(next, Bin::Add, turn, k1);
    let again = m.cmp(next, pred::IULT, after, k64);
    m.terminate(next, Term::CondBr(again, head, out));
    m.set_phi(turn, vec![(k0, entry), (after, next)]);
    m.terminate(out, Term::Ret);
    let found = told(&m, false, 0);
    assert!(found.iter().any(|l| l.starts_with("1 x several lanes at once, raw write raw write, two waves")), "{found:?}");
}

#[test]
fn numbers_one_counter_hands_out_are_never_the_same_cell() {
    for (one_counter, two_lists) in [(true, 0), (false, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let b = m.new_block();
        let [k0, k1, k2, other] = [0, 1, 2, if one_counter { 0 } else { 4 }].map(|k| m.i32(k));
        let [v, list] = [0, 1].map(|slot| view_at(&mut m, b, WRITTEN, slot));
        for counter in [k0, other] {
            let mine = op(&mut m, b, "atomicBinOp.i32", 78, i32t, &[v, k0, counter, k0, k0, k1]);
            let at = m.bin(b, Bin::Shl, mine, k2);
            stored(&mut m, b, list, at, mine);
        }
        m.terminate(b, Term::Ret);
        assert_eq!(m.halves(false, 0), Halves { two_lists, two_views: 4, ..Halves::default() });
    }
}

#[test]
fn a_place_past_the_end_of_every_view_is_no_cell() {
    for (most, lines) in [(0x7fff_ffc0, 0), (0x10_0000, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let b = m.new_block();
        let [k0, k1, most] = [0, 1, most].map(|k| m.i32(k));
        let [v, list] = [0, 1].map(|slot| view_at(&mut m, b, WRITTEN, slot));
        let mine = op(&mut m, b, "atomicBinOp.i32", 78, i32t, &[v, k0, k0, k0, k0, k1]);
        let at = moved(&mut m, b, mine, Bin::Mul, 48);
        let at = op(&mut m, b, "binary.i32", 40, i32t, &[at, most]);
        stored(&mut m, b, list, at, mine);
        m.terminate(b, Term::Ret);
        let found = told(&m, false, 0);
        assert_eq!(found.len(), lines, "{found:?}");
    }
}

#[test]
fn a_constant_the_program_reads_as_a_float_is_drawn_as_one() {
    for alone in [true, false] {
        let mut m = Module::default();
        let (i32t, f32t) = (m.int(32), m.float());
        let four = m.named_struct("dx.types.CBufRet.i32", vec![i32t; 4]);
        let b = m.new_block();
        let [k0, k4] = [0, 4].map(|k| m.i32(k));
        let v = view(&mut m, b, WRITTEN);
        let scale = if alone {
            op(&mut m, b, "cbufferLoad.i32", 58, i32t, &[k0, k0, k4])
        } else {
            let row = op(&mut m, b, "cbufferLoadLegacy.i32", 59, four, &[k0, k0]);
            m.extract(b, row, 0)
        };
        let lane = op(&mut m, b, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let every = m.cmp(b, pred::IUGE, lane, k0);
        let scale = m.select(b, every, scale, k4);
        let scale = m.cast(b, Cast::Bitcast, scale, f32t);
        let lane_f = m.cast(b, Cast::UiToFp, lane, f32t);
        let at = m.bin(b, Bin::Mul, lane_f, scale);
        let at = m.cast(b, Cast::FpToUi, at, i32t);
        let at = moved(&mut m, b, at, Bin::Shl, 2);
        stored(&mut m, b, v, at, lane);
        m.terminate(b, Term::Ret);
        let found = told(&m, false, 0);
        assert!(found.iter().all(|l| l.contains("two waves with odd constants")), "{alone}: {found:?}");
    }
}

#[test]
fn lanes_that_write_one_constant_to_a_cell_leave_it_the_same() {
    for (one, lines) in [(true, 0), (false, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, under, join] = [0; 3].map(|_| m.new_block());
        let [k0, k9, all] = [0, 9, u32::MAX].map(|k| m.i32(k));
        let v = view(&mut m, entry, WRITTEN);
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let group = id(&mut m, entry, true);
        let some = m.cmp(entry, pred::ULT, group, k9);
        let mut long = lane;
        for k in 0..500 {
            long = moved(&mut m, entry, long, if k % 2 == 0 { Bin::Xor } else { Bin::Add }, k);
        }
        let mark = if one { m.select(entry, some, all, long) } else { m.select(entry, some, long, all) };
        m.terminate(entry, Term::CondBr(some, under, join));
        stored(&mut m, under, v, k0, mark);
        m.terminate(under, Term::Br(join));
        m.terminate(join, Term::Ret);
        let found = told(&m, false, 0);
        assert_eq!(found.len(), lines, "{found:?}");
    }
}

#[test]
fn a_lane_a_test_leaves_out_under_the_others_stays_out() {
    for (kept, lines) in [(true, 0), (false, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let arr = m.array(64, i32t);
        let lds = m.global("lds", arr, GROUP_SPACE);
        let [entry, under, join] = [0; 3].map(|_| m.new_block());
        let [k0, k9] = [0, 9].map(|k| m.i32(k));
        let yes = m.bool(true);
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let group = id(&mut m, entry, true);
        let within = m.cmp(entry, pred::ULT, group, k9);
        let without = m.bin(entry, Bin::Xor, within, yes);
        let again = m.bin(entry, Bin::Xor, without, yes);
        let mine = m.select(entry, again, if kept { lane } else { k0 }, k9);
        let first = m.cmp(entry, pred::EQ, mine, k0);
        let both = m.bin(entry, Bin::And, first, within);
        m.terminate(entry, Term::CondBr(both, under, join));
        let cell = m.element(under, lds, k0);
        m.store(under, cell, lane);
        m.terminate(under, Term::Br(join));
        m.terminate(join, Term::Ret);
        let found = told(&m, false, 64);
        assert_eq!(found.len(), lines, "{found:?}");
    }
}

#[test]
fn a_test_only_one_lane_of_the_dispatch_passes_lets_no_two_in() {
    for (own, lines) in [(true, 0), (false, 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, under, join] = [0; 3].map(|_| m.new_block());
        let [k0, k6] = [0, 6].map(|k| m.i32(k));
        let v = view(&mut m, entry, WRITTEN);
        let group = id(&mut m, entry, true);
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let start = m.bin(entry, Bin::Shl, group, k6);
        let mine = if own { m.bin(entry, Bin::Add, start, lane) } else { start };
        let first = m.cmp(entry, pred::EQ, mine, k0);
        m.terminate(entry, Term::CondBr(first, under, join));
        stored(&mut m, under, v, k0, lane);
        m.terminate(under, Term::Br(join));
        m.terminate(join, Term::Ret);
        let found = told(&m, false, 0);
        assert_eq!(found.len(), lines, "{found:?}");
    }
}

#[test]
fn what_each_lane_does_in_order_to_one_cell_keeps_its_order_in_one_wave_only() {
    for (read_last, apart, one_wave, lines) in
        [(false, 0, true, 0), (false, 0, false, 1), (true, 0, true, 1), (false, 4, true, 1), (false, 4, false, 1)]
    {
        let mut m = Module::default();
        let i32t = m.int(32);
        let arr = m.array(65, i32t);
        let lds = m.global("lds", arr, GROUP_SPACE);
        let b = m.new_block();
        let [k1, k4, k8, apart] = [1, 4, 8, apart].map(|k| m.i32(k));
        let lane = op(&mut m, b, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let pair = m.bin(b, Bin::LShr, lane, k1);
        let first = if one_wave { pair } else { m.bin(b, Bin::URem, lane, k8) };
        let next = m.bin(b, Bin::Add, first, apart);
        let [read, written] = [first, next].map(|at| m.element(b, lds, at));
        if read_last {
            m.store(b, written, k4);
            m.load(b, read);
        } else {
            m.load(b, read);
            m.store(b, written, k4);
        }
        m.terminate(b, Term::Ret);
        let found = told(&m, one_wave, 65);
        let crossed = found.iter().filter(|l| !l.contains("several lanes at once")).count();
        assert_eq!(crossed, lines, "{read_last} {one_wave}: {found:?}");
    }
}

#[test]
fn a_cell_written_on_one_side_of_a_test_and_read_on_the_other_is_told() {
    let line = "1 x read on one side of a test and written on the other, group read group write, one wave (lane / lane";
    for (back, lines) in [(8, vec![line]), (0, vec![])] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let arr = m.array(64, i32t);
        let lds = m.global("lds", arr, GROUP_SPACE);
        let [entry, writes, reads, join] = [0; 4].map(|_| m.new_block());
        let [k8, back] = [8, back].map(|k| m.i32(k));
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let low = m.cmp(entry, pred::ULT, lane, k8);
        m.terminate(entry, Term::CondBr(low, writes, reads));
        let cell = m.element(writes, lds, lane);
        m.store(writes, cell, k8);
        m.terminate(writes, Term::Br(join));
        let at = m.bin(reads, Bin::Sub, lane, back);
        let cell = m.element(reads, lds, at);
        m.load(reads, cell);
        m.terminate(reads, Term::Br(join));
        m.terminate(join, Term::Ret);
        assert_eq!(told(&m, true, 64), lines, "{back:?}");
    }
}

#[test]
fn a_group_that_goes_one_way_never_writes_on_the_other_side() {
    for (whose, lines) in [("constant", 0), ("lane", 1), ("written view", 1)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, yes, no, join] = [0; 4].map(|_| m.new_block());
        let [k0, k4, k9] = [0, 4, 9].map(|k| m.i32(k));
        let v = view(&mut m, entry, WRITTEN);
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let of = match whose {
            "constant" => op(&mut m, entry, "cbufferLoad.i32", 58, i32t, &[k0, k0, k4]),
            "lane" => lane,
            _ => {
                let other = view_at(&mut m, entry, WRITTEN, 7);
                let read = loaded(&mut m, entry, other, k0, 1);
                stored(&mut m, entry, other, k4, lane);
                read
            }
        };
        let test = m.cmp(entry, pred::ULT, of, k9);
        m.terminate(entry, Term::CondBr(test, yes, no));
        let (at, next) = (moved(&mut m, entry, lane, Bin::Shl, 2), moved(&mut m, entry, lane, Bin::Shl, 2));
        let next = moved(&mut m, entry, next, Bin::Xor, 32 << 2);
        stored(&mut m, yes, v, at, lane);
        m.terminate(yes, Term::Br(join));
        stored(&mut m, no, v, next, lane);
        m.terminate(no, Term::Br(join));
        m.terminate(join, Term::Ret);
        let found = told(&m, false, 0);
        let sides = found.iter().filter(|l| l.contains("on both sides of a test")).count();
        assert_eq!(sides, lines, "{whose}: {found:?}");
    }
}

#[test]
fn the_last_wave_of_a_large_group_is_looked_at_as_well_as_the_first() {
    for (from, lines, counted) in [(0, 0, 1), (64, 1, 0), (128, 0, 0)] {
        let mut m = Module::default();
        let i32t = m.int(32);
        sized(&mut m, [128, 1, 1]);
        let [entry, under, join] = [0; 3].map(|_| m.new_block());
        let [k8, from] = [8, from].map(|k| m.i32(k));
        let v = view(&mut m, entry, WRITTEN);
        let lane = op(&mut m, entry, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let there = m.cmp(entry, pred::IUGE, lane, from);
        m.terminate(entry, Term::CondBr(there, under, join));
        stored(&mut m, under, v, k8, lane);
        m.terminate(under, Term::Br(join));
        m.terminate(join, Term::Ret);
        let found = m.halves(false, 0);
        assert_eq!((found.told.len(), found.between_waves), (lines, counted), "{:?}", found.told);
    }
}

#[test]
fn a_cell_two_waves_of_the_title_race_on_is_told_as_theirs_and_only_counted_in_a_view() {
    for (within, in_a_view, note) in [
        (false, false, Some(" as two of the title's")),
        (true, false, Some("")),
        (false, true, None),
        (true, true, Some("")),
    ] {
        let mut m = Module::default();
        let i32t = m.int(32);
        sized(&mut m, [128, 1, 1]);
        let arr = m.array(256, i32t);
        let lds = m.global("lds", arr, GROUP_SPACE);
        let b = m.new_block();
        let [k2, k32, k63] = [2, 32, 63].map(|k| m.i32(k));
        let lane = op(&mut m, b, "flattenedThreadIdInGroup.i32", 96, i32t, &[]);
        let next = if within { m.bin(b, Bin::Xor, lane, k63) } else { m.bin(b, Bin::Add, lane, k32) };
        if in_a_view {
            let v = view(&mut m, b, WRITTEN);
            let [own, next] = [lane, next].map(|at| m.bin(b, Bin::Shl, at, k2));
            loaded(&mut m, b, v, next, 1);
            stored(&mut m, b, v, own, lane);
        } else {
            let [own, next] = [lane, next].map(|at| m.element(b, lds, at));
            m.load(b, next);
            m.store(b, own, lane);
        }
        m.terminate(b, Term::Ret);
        let names = if in_a_view { "raw read raw write" } else { "group read group write" };
        let line = note.map(|n| format!("1 x write after read, {names}, two waves{n} (lane / lane"));
        assert_eq!(told(&m, false, 256), Vec::from_iter(line), "{within} {in_a_view}");
        assert_eq!(m.halves(false, 256).between_waves, usize::from(note.is_none()), "{within} {in_a_view}");
    }
}

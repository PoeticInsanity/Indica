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
    let i32t = m.int(32);
    let (kind, k0) = (m.i32(kind), m.i32(0));
    let two = m.named_struct("dx.types.ResourceProperties", vec![i32t; 2]);
    let what = m.aggregate(two, &[kind, k0]);
    let raw = op(m, b, "createHandleFromHeap", 218, i32t, &[k0]);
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
fn a_lane_that_reads_the_cell_of_its_neighbour_is_told() {
    for (by, mask, lines) in [(4, 1, 1), (4, 0, 1), (0, 3, 1), (0, 1, 0), (256, 1, 0)] {
        let mut m = Module::default();
        let b = m.new_block();
        let (view, at) = (view(&mut m, b, WRITTEN), id(&mut m, b, false));
        let at = moved(&mut m, b, at, Bin::Shl, 2);
        stored(&mut m, b, view, at, at);
        let next = moved(&mut m, b, at, Bin::Add, by);
        loaded(&mut m, b, view, next, mask);
        m.terminate(b, Term::Ret);
        let line = "1 x read after write, raw read raw write, two waves (lane / lane";
        assert_eq!(told(&m, false, 0), vec![line; lines], "{by} {mask}");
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
    let k1 = m.i32(1);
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
        let k0 = m.i32(0);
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

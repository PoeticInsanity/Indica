// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::pairs::WAVE_LANE_INDEX;
use super::super::{Attr, Term, Ty, pred};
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
    let told = vec!["1 x read after write, group read group write same place (one place / one place)".to_owned()];
    for (order, one_wave, two_waves) in [(None, &told, &told), (Some(FENCE), &vec![], &told), (Some(WAIT), &vec![], &vec![])] {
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

fn cell_of_a_view(m: &mut Module, b: usize, kind: u32, group: bool) -> [V; 2] {
    let i32t = m.int(32);
    let (kind, k0) = (m.i32(kind), m.i32(0));
    let two = m.named_struct("dx.types.ResourceProperties", vec![i32t; 2]);
    let what = m.aggregate(two, &[kind, k0]);
    let raw = op(m, b, "createHandleFromHeap", 218, i32t, &[k0]);
    let view = op(m, b, "annotateHandle", 216, i32t, &[raw, what]);
    let (name, code) = if group { ("groupId.i32", 94) } else { ("threadId.i32", 93) };
    [view, op(m, b, name, code, i32t, &[k0])]
}

fn stored(m: &mut Module, b: usize, [view, at]: [V; 2], v: V) {
    let [k0, k4, k15] = [0, 4, 15].map(|k| m.i32(k));
    let void = m.void();
    op(m, b, "rawBufferStore.i32", 140, void, &[view, at, k0, v, v, v, v, k15, k4]);
}

const WRITTEN: u32 = 1 << 12 | 11;

#[test]
fn a_cell_read_then_written_in_one_view_is_told_with_where_its_place_comes_from() {
    for (kind, group, told) in [
        (WRITTEN, true, Some("group / group")),
        (WRITTEN, false, Some("lane / lane")),
        (11, true, None),
    ] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let b = m.new_block();
        let [view, at] = cell_of_a_view(&mut m, b, kind, group);
        let [k0, k4, k15] = [0, 4, 15].map(|k| m.i32(k));
        let read = op(&mut m, b, "rawBufferLoad.i32", 139, i32t, &[view, at, k0, k15, k4]);
        stored(&mut m, b, [view, at], read);
        m.terminate(b, Term::Ret);
        let line = |from| format!("1 x write after read, raw read raw write same place ({from})");
        assert_eq!(m.halves(false, 0), Halves { told: told.map(line).into_iter().collect(), two_views: 0 });
    }
}

#[test]
fn two_writes_of_one_cell_are_told_unless_their_order_does_not_count() {
    let mut m = Module::default();
    let b = m.new_block();
    let cell = cell_of_a_view(&mut m, b, WRITTEN, true);
    let k1 = m.i32(1);
    stored(&mut m, b, cell, k1);
    stored(&mut m, b, cell, cell[1]);
    m.terminate(b, Term::Ret);
    assert_eq!(m.halves(false, 0).told, ["1 x write after write, raw write raw write same place (group / group)"]);
    for (kinds, told) in [([0, 0], None), ([0, 7], Some("atomic atomic")), ([8, 8], Some("atomic atomic"))] {
        let mut m = Module::default();
        let i32t = m.int(32);
        let b = m.new_block();
        let [view, at] = cell_of_a_view(&mut m, b, WRITTEN, true);
        let k0 = m.i32(0);
        for kind in kinds {
            let kind = m.i32(kind);
            op(&mut m, b, "atomicBinOp.i32", 78, i32t, &[view, kind, at, k0, k0, at]);
        }
        m.terminate(b, Term::Ret);
        let line = |what| format!("1 x write after write, {what} same place (group / group)");
        assert_eq!(m.halves(false, 0).told, told.map(line).into_iter().collect::<Vec<_>>(), "{kinds:?}");
    }
}

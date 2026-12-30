// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::pairs::BARRIER;
use super::super::{Attr, Cast, Ty, pred};
use super::*;

const SYNC: u32 = 1 | 8;
const WAVE_ANY: u32 = 113;
const WAVE_READ_FIRST: u32 = 118;

struct Program {
    m: Module,
    lds: V,
    lane: V,
    some: V,
}

fn op(m: &mut Module, b: usize, name: &str, code: u32, ret: Ty, args: &[V]) -> V {
    let types: Vec<Ty> = args.iter().map(|&a| m.type_of(a)).collect();
    let f = m.dx_func(name, Attr::NoUnwind, ret, &types);
    let code = m.i32(code);
    m.call(b, V::Func(f), [&[code], args].concat())
}

fn sync(m: &mut Module, b: usize) {
    let (void, mode) = (m.void(), m.i32(SYNC));
    op(m, b, "barrier", BARRIER as u32, void, &[mode]);
}

fn program() -> Program {
    let mut m = Module::default();
    let i32t = m.int(32);
    let arr = m.array(8, i32t);
    let lds = m.global("lds", arr, GROUP_SPACE);
    let entry = m.new_block();
    let lane = op(&mut m, entry, "waveGetLaneIndex", WAVE_LANE_INDEX as u32, i32t, &[]);
    let k = m.i32(16);
    let some = m.cmp(entry, pred::IULT, lane, k);
    Program { m, lds, lane, some }
}

fn any(p: &mut Program, b: usize) -> V {
    let i1t = p.m.int(1);
    op(&mut p.m, b, "waveAnyTrue", WAVE_ANY, i1t, &[p.some])
}

fn both_halves(p: &mut Program, b: usize, half: V) -> V {
    let i32t = p.m.int(32);
    let mine = any(p, b);
    let mine = p.m.cast(b, Cast::ZExt, mine, i32t);
    let cell = p.m.element(b, p.lds, half);
    p.m.store(b, cell, mine);
    sync(&mut p.m, b);
    let (k0, k1) = (p.m.i32(0), p.m.i32(1));
    let [x, y] = [k0, k1].map(|k| {
        let cell = p.m.element(b, p.lds, k);
        p.m.load(b, cell)
    });
    sync(&mut p.m, b);
    let either = p.m.bin(b, Bin::Or, x, y);
    p.m.cmp(b, pred::NE, either, k0)
}

fn last_sync(p: &mut Program, b: usize) {
    sync(&mut p.m, b);
    p.m.terminate(b, Term::Ret);
}

fn all_meet(syncs: usize) -> Meetings {
    Meetings { syncs, ..Default::default() }
}

fn sync_when(p: &mut Program, b: usize, test: V) -> usize {
    let (under, join) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(b, Term::CondBr(test, under, join));
    sync(&mut p.m, under);
    p.m.terminate(under, Term::Br(join));
    join
}

#[test]
fn a_sync_under_a_test_of_one_waves_own_lanes_is_told() {
    let mut p = program();
    let test = any(&mut p, 0);
    let end = sync_when(&mut p, 0, test);
    last_sync(&mut p, end);
    let found = p.m.meetings(64);
    assert_eq!((found.syncs, found.ends.len()), (2, 0));
    let [apart] = &found.apart[..] else { panic!("{found:?}") };
    assert_eq!((apart.block, apart.syncs), (0, 1));
    assert_eq!(apart.from, "dx.op.waveAnyTrue in block 0");
}

#[test]
fn a_test_the_two_waves_have_exchanged_is_one_choice() {
    let mut p = program();
    let k5 = p.m.i32(5);
    let half = p.m.bin(0, Bin::LShr, p.lane, k5);
    let test = both_halves(&mut p, 0, half);
    let end = sync_when(&mut p, 0, test);
    last_sync(&mut p, end);
    assert_eq!(p.m.meetings(64), all_meet(4));
}

#[test]
fn what_other_groups_may_write_is_read_by_each_wave_alone() {
    for (kind, apart) in [(11, 0), (1 << 12 | 11, 1)] {
        let mut p = program();
        let i32t = p.m.int(32);
        let k = [kind, 0, 4].map(|k| p.m.i32(k));
        let two = p.m.named_struct("dx.types.ResourceProperties", vec![i32t; 2]);
        let what = p.m.aggregate(two, &[k[0], k[1]]);
        let raw = op(&mut p.m, 0, "createHandleFromHeap", 218, i32t, &[k[1]]);
        let handle = op(&mut p.m, 0, "annotateHandle", 216, i32t, &[raw, what]);
        let read = op(&mut p.m, 0, "rawBufferLoad.i32", 139, i32t, &[handle, k[2]]);
        let test = p.m.cmp(0, pred::NE, read, k[1]);
        let end = sync_when(&mut p, 0, test);
        last_sync(&mut p, end);
        let found = p.m.meetings(64);
        assert_eq!((found.syncs, found.apart.len()), (2, apart), "{found:?}");
        assert!(found.apart.iter().all(|a| a.from == "dx.op.rawBufferLoad.i32 in block 0"));
    }
}

fn turns(p: &mut Program, from: usize, most: V, synced: bool) -> (usize, V) {
    let i32t = p.m.int(32);
    let (head, end) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(from, Term::Br(head));
    let turn = p.m.phi(head, i32t);
    if synced {
        sync(&mut p.m, head);
    }
    let (k0, k1) = (p.m.i32(0), p.m.i32(1));
    let next = p.m.bin(head, Bin::Add, turn, k1);
    let more = p.m.cmp(head, pred::IULT, next, most);
    p.m.terminate(head, Term::CondBr(more, head, end));
    p.m.set_phi(turn, vec![(k0, from), (next, head)]);
    (end, next)
}

#[test]
fn a_loop_with_a_sync_turns_as_often_for_every_wave() {
    let mut p = program();
    let most = p.m.i32(3);
    let (end, _) = turns(&mut p, 0, most, true);
    last_sync(&mut p, end);
    assert_eq!(p.m.meetings(64), all_meet(2));

    let mut p = program();
    let i32t = p.m.int(32);
    let most = op(&mut p.m, 0, "waveReadLaneFirst.i32", WAVE_READ_FIRST, i32t, &[p.lane]);
    let (end, _) = turns(&mut p, 0, most, true);
    last_sync(&mut p, end);
    let found = p.m.meetings(64);
    let [apart] = &found.apart[..] else { panic!("{found:?}") };
    assert_eq!((apart.block, apart.syncs), (1, 1));
    assert_eq!(apart.from, "dx.op.waveReadLaneFirst.i32 in block 0");
}

#[test]
fn what_a_loop_leaves_differs_when_its_turns_do() {
    for own in [false, true] {
        let mut p = program();
        let most = if own { p.lane } else { p.m.i32(3) };
        let (end, last) = turns(&mut p, 0, most, false);
        let k2 = p.m.i32(2);
        let test = p.m.cmp(end, pred::EQ, last, k2);
        let end = sync_when(&mut p, end, test);
        last_sync(&mut p, end);
        assert_eq!(p.m.meetings(64).apart.len(), usize::from(own));
    }
}

#[test]
fn a_loop_without_a_sync_may_turn_as_often_as_each_wave_likes() {
    let mut p = program();
    let most = p.lane;
    let (end, _) = turns(&mut p, 0, most, false);
    last_sync(&mut p, end);
    assert_eq!(p.m.meetings(64), all_meet(1));
}

#[test]
fn two_ways_with_as_many_syncs_meet() {
    for (more, apart) in [(false, 0), (true, 1)] {
        let mut p = program();
        let test = any(&mut p, 0);
        let (a, b, join) = (p.m.new_block(), p.m.new_block(), p.m.new_block());
        p.m.terminate(0, Term::CondBr(test, a, b));
        for way in [a, b] {
            sync(&mut p.m, way);
            p.m.terminate(way, Term::Br(join));
        }
        if more {
            sync(&mut p.m, b);
        }
        last_sync(&mut p, join);
        let found = p.m.meetings(64);
        assert_eq!((found.ends.len(), found.apart.len()), (0, apart), "{found:?}");
    }
}

#[test]
fn words_exchanged_within_a_console_wave_are_worth_what_it_stored() {
    for (threads, own, apart) in [(64, true, 0), (128, true, 1), (128, false, 0)] {
        let mut p = program();
        let i32t = p.m.int(32);
        let lane = op(&mut p.m, 0, "flattenedThreadIdInGroup", FLAT_THREAD_ID as u32, i32t, &[]);
        let [k0, k1, k4, k5, k6, k63] = [0, 1, 4, 5, 6, 63].map(|k| p.m.i32(k));
        let wave = p.m.bin(0, Bin::LShr, lane, k6);
        let twice = p.m.bin(0, Bin::Shl, wave, k1);
        let pair = p.m.bin(0, Bin::Add, k4, twice);
        let within = p.m.bin(0, Bin::And, lane, k63);
        let half = p.m.bin(0, Bin::LShr, within, k5);
        let mine = if own {
            let mine = any(&mut p, 0);
            p.m.cast(0, Cast::ZExt, mine, i32t)
        } else {
            let cell = p.m.element(0, p.lds, k0);
            p.m.load(0, cell)
        };
        let at = p.m.bin(0, Bin::Add, pair, half);
        let cell = p.m.element(0, p.lds, at);
        p.m.store(0, cell, mine);
        sync(&mut p.m, 0);
        let other = p.m.bin(0, Bin::Add, pair, k1);
        let [x, y] = [pair, other].map(|at| {
            let cell = p.m.element(0, p.lds, at);
            p.m.load(0, cell)
        });
        sync(&mut p.m, 0);
        let either = p.m.bin(0, Bin::Or, x, y);
        let test = p.m.cmp(0, pred::NE, either, k0);
        let end = sync_when(&mut p, 0, test);
        last_sync(&mut p, end);
        let found = p.m.meetings(threads);
        assert_eq!((found.ends.len(), found.apart.len()), (0, apart), "{threads} threads, own {own}: {found:?}");
    }
}

#[test]
fn a_wave_that_ends_leaves_the_others_to_meet() {
    let mut p = program();
    let test = any(&mut p, 0);
    let (gone, on) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(0, Term::CondBr(test, gone, on));
    p.m.terminate(gone, Term::Ret);
    sync(&mut p.m, on);
    last_sync(&mut p, on);
    assert_eq!(p.m.meetings(64), Meetings { syncs: 2, ends: vec![0], apart: Vec::new() });
}

#[test]
fn cells_of_a_console_wave_are_shared_by_a_group_of_one() {
    let mut p = program();
    let i32t = p.m.int(32);
    let first = op(&mut p.m, 0, "waveReadLaneFirst.i32", WAVE_READ_FIRST, i32t, &[p.lane]);
    let flat = p.m.bin(0, Bin::Add, first, p.lane);
    let k6 = p.m.i32(6);
    let wave = p.m.bin(0, Bin::LShr, flat, k6);
    let cell = p.m.element(0, p.lds, wave);
    let read = p.m.load(0, cell);
    let k0 = p.m.i32(0);
    let test = p.m.cmp(0, pred::NE, read, k0);
    let end = sync_when(&mut p, 0, test);
    last_sync(&mut p, end);
    assert_eq!(p.m.meetings(64).apart.len(), 0, "one console wave");
    assert_eq!(p.m.meetings(128).apart.len(), 1, "two of them, each with cells of its own");
}

#[test]
fn a_join_differs_only_when_its_values_do() {
    for values in [[5, 5], [5, 6]] {
        let mut p = program();
        let i32t = p.m.int(32);
        let test = any(&mut p, 0);
        let (a, b, join) = (p.m.new_block(), p.m.new_block(), p.m.new_block());
        p.m.terminate(0, Term::CondBr(test, a, b));
        p.m.terminate(a, Term::Br(join));
        p.m.terminate(b, Term::Br(join));
        let [x, y] = values.map(|v| p.m.i32(v));
        let picked = p.m.phi(join, i32t);
        p.m.set_phi(picked, vec![(x, a), (y, b)]);
        let test = p.m.cmp(join, pred::EQ, picked, x);
        let end = sync_when(&mut p, join, test);
        last_sync(&mut p, end);
        assert_eq!(p.m.meetings(64).apart.len(), usize::from(x != y));
    }
}

fn ways_agree(m: &Module) {
    let (_, preds, _) = m.analyze();
    for (b, block) in m.blocks.iter().enumerate() {
        for &i in &block.phis {
            let Op::Phi(edges) = &m.insts[i as usize].op else { panic!("a phi") };
            let mut from: Vec<usize> = edges.iter().map(|e| e.1).collect();
            from.sort_unstable();
            let mut into = preds[b].clone();
            into.sort_unstable();
            assert_eq!(from, into, "the ways into block {b}");
        }
    }
}

fn evened(p: &mut Program) -> (usize, Meetings) {
    let threads = 64;
    let before = p.m.blocks.iter().flat_map(|b| &b.body).filter(|&&i| p.m.group_sync(i)).count();
    let added = p.m.even_syncs(threads);
    let found = p.m.meetings(threads);
    assert_eq!(found.syncs, before + added);
    ways_agree(&p.m);
    (added, found)
}

#[test]
fn a_wave_that_leaves_syncs_out_is_given_as_many() {
    let mut p = program();
    let i32t = p.m.int(32);
    let test = any(&mut p, 0);
    let (under, join) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(0, Term::CondBr(test, under, join));
    for _ in 0..4 {
        sync(&mut p.m, under);
    }
    p.m.terminate(under, Term::Br(join));
    let picked = p.m.phi(join, i32t);
    let [x, y] = [5, 6].map(|v| p.m.i32(v));
    p.m.set_phi(picked, vec![(x, under), (y, 0)]);
    last_sync(&mut p, join);
    assert_eq!(p.m.meetings(64).apart.len(), 1);
    assert_eq!(evened(&mut p), (4, all_meet(9)));
    assert_eq!(evened(&mut p), (0, all_meet(9)), "nothing is left to add");
}

#[test]
fn a_wave_that_ends_is_not_held_for_the_syncs_of_the_others() {
    let mut p = program();
    let test = any(&mut p, 0);
    let (gone, on) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(0, Term::CondBr(test, gone, on));
    p.m.terminate(gone, Term::Ret);
    sync(&mut p.m, on);
    last_sync(&mut p, on);
    assert_eq!(evened(&mut p), (0, Meetings { syncs: 2, ends: vec![0], apart: Vec::new() }));
}

#[test]
fn a_choice_of_the_whole_group_under_one_of_a_wave_is_evened_too() {
    let mut p = program();
    let k0 = p.m.i32(0);
    let cell = p.m.element(0, p.lds, k0);
    let read = p.m.load(0, cell);
    let whole = p.m.cmp(0, pred::NE, read, k0);
    let own = any(&mut p, 0);
    let (under, join) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(0, Term::CondBr(own, under, join));
    sync(&mut p.m, under);
    let end = sync_when(&mut p, under, whole);
    p.m.terminate(end, Term::Br(join));
    last_sync(&mut p, join);
    assert_eq!(evened(&mut p), (3, all_meet(6)));
}

#[test]
fn what_needs_no_sync_more_is_left_as_it_is() {
    for own in [false, true] {
        let mut p = program();
        let i32t = p.m.int(32);
        let most = if own { op(&mut p.m, 0, "waveReadLaneFirst.i32", WAVE_READ_FIRST, i32t, &[p.lane]) } else { p.m.i32(3) };
        let (end, _) = turns(&mut p, 0, most, true);
        last_sync(&mut p, end);
        let before = p.m.meetings(64);
        assert_eq!(evened(&mut p), (0, before), "a loop that turns with a sync, own turns {own}");
    }
}

#[test]
fn a_choice_before_a_loop_that_ends_the_syncs_is_still_joined() {
    let mut p = program();
    let own = any(&mut p, 0);
    let (under, join) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(0, Term::CondBr(own, under, join));
    p.m.terminate(under, Term::Br(join));
    let three = p.m.i32(3);
    let (end, _) = turns(&mut p, join, three, true);
    p.m.terminate(end, Term::Ret);
    let found = p.m.meetings(64);
    assert_eq!((found.ends.len(), found.apart), (0, Vec::new()));
}

#[test]
fn a_loop_all_the_waves_still_there_turn_alike_is_no_choice_of_one() {
    for apart in [false, true] {
        let mut p = program();
        let i32t = p.m.int(32);
        let gone = any(&mut p, 0);
        let (out, on, other, head, end) = (p.m.new_block(), p.m.new_block(), p.m.new_block(), p.m.new_block(), p.m.new_block());
        p.m.terminate(0, Term::CondBr(gone, out, on));
        p.m.terminate(out, if apart { Term::Br(head) } else { Term::Ret });
        p.m.terminate(on, Term::Br(other));
        p.m.terminate(other, Term::Br(head));
        let (k0, k1, k3) = (p.m.i32(0), p.m.i32(1), p.m.i32(3));
        let turn = p.m.phi(head, i32t);
        sync(&mut p.m, head);
        let next = p.m.bin(head, Bin::Add, turn, k1);
        let more = p.m.cmp(head, pred::IULT, next, k3);
        p.m.terminate(head, Term::CondBr(more, head, end));
        let mut starts = vec![(k0, other), (next, head)];
        starts.extend(apart.then_some((k1, out)));
        p.m.set_phi(turn, starts);
        last_sync(&mut p, end);
        let found = p.m.meetings(64);
        assert_eq!((found.syncs, found.ends.len(), found.apart.len()), (2, usize::from(!apart), usize::from(apart)), "{found:?}");
    }
}

fn leave_when(p: &mut Program, b: usize, test: V, left_out: bool) -> (usize, usize) {
    let (gone, on) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(b, if left_out { Term::CondBr(test, on, gone) } else { Term::CondBr(test, gone, on) });
    p.m.terminate(gone, Term::Ret);
    (gone, on)
}

fn held(p: &mut Program) -> (usize, Meetings) {
    let held = p.m.wait_to_the_end(64);
    ways_agree(&p.m);
    (held, p.m.meetings(64))
}

#[test]
fn a_wave_that_ends_waits_as_often_as_the_others() {
    for left_out in [false, true] {
        for of_a_lane in [false, true] {
            let mut p = program();
            let test = if of_a_lane { p.some } else { any(&mut p, 0) };
            let (_, on) = leave_when(&mut p, 0, test, left_out);
            sync(&mut p.m, on);
            last_sync(&mut p, on);
            assert_eq!(held(&mut p), (1, all_meet(4)), "left out {left_out}, of a lane {of_a_lane}");
            assert_eq!(held(&mut p), (0, all_meet(4)), "nothing is left to add");
        }
    }
}

#[test]
fn each_way_out_is_given_the_waits_below_it() {
    let mut p = program();
    let i32t = p.m.int(32);
    let test = any(&mut p, 0);
    let (first, second, end) = (p.m.new_block(), p.m.new_block(), p.m.new_block());
    p.m.terminate(0, Term::CondBr(test, end, first));
    for _ in 0..3 {
        sync(&mut p.m, first);
    }
    let some = p.some;
    p.m.terminate(first, Term::CondBr(some, second, end));
    sync(&mut p.m, second);
    p.m.terminate(second, Term::Br(end));
    let picked = p.m.phi(end, i32t);
    let [x, y, z] = [5, 6, 7].map(|v| p.m.i32(v));
    p.m.set_phi(picked, vec![(x, 0), (y, first), (z, second)]);
    p.m.terminate(end, Term::Ret);
    assert_eq!((p.m.meetings(64).syncs, p.m.meetings(64).ends.len()), (4, 2));
    assert_eq!(held(&mut p), (2, all_meet(4 + 4 + 1)));
}

#[test]
fn a_way_out_that_some_lanes_of_the_wave_do_not_come_by_is_left_as_it_is() {
    let mut p = program();
    let own = p.some;
    let (under, join) = (p.m.new_block(), p.m.new_block());
    p.m.terminate(0, Term::CondBr(own, under, join));
    let test = any(&mut p, under);
    let (_, on) = leave_when(&mut p, under, test, false);
    p.m.terminate(on, Term::Br(join));
    last_sync(&mut p, join);
    let before = p.m.meetings(64);
    assert_eq!(before.ends.len(), 1);
    assert_eq!(held(&mut p), (0, before));
}

#[test]
fn a_way_out_with_work_left_or_a_loop_of_waits_ahead_is_left_as_it_is() {
    for writes in [false, true] {
        let mut p = program();
        let test = any(&mut p, 0);
        let (gone, on) = leave_when(&mut p, 0, test, false);
        let end = if writes {
            let k0 = p.m.i32(0);
            let cell = p.m.element(gone, p.lds, k0);
            p.m.store(gone, cell, k0);
            on
        } else {
            let three = p.m.i32(3);
            turns(&mut p, on, three, true).0
        };
        last_sync(&mut p, end);
        let before = p.m.meetings(64);
        assert_eq!(before.ends.len(), 1);
        assert_eq!(held(&mut p), (0, before), "writes {writes}");
    }
}

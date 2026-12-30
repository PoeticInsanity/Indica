// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::emit::bitcode::Cast;
use crate::emit::shader::Shader;

const BOTH: u32 = 1 | 8;

fn through_group_memory(group: u32, mode: u32) -> Shader {
    let mut s = Shader::new(false);
    s.threads = Some([group, 1, 1]);
    s.wave_size = Some(64);
    s.lds_dwords = 128;
    let (b, i32t, void) = (s.entry, s.t.i32, s.t.void);
    let lane = s.op(b, "waveGetLaneIndex", Attr::ReadOnly, i32t, 111, &[]);
    let lds = s.lds();
    let mine = s.m.element(b, lds, lane);
    s.m.store(b, mine, lane);
    let mode = s.m.i32(mode);
    s.op(b, "barrier", Attr::NoDuplicate, void, 80, &[mode]);
    let one = s.m.i32(1);
    let next = s.m.bin(b, Bin::Add, lane, one);
    let theirs = s.m.element(b, lds, next);
    s.m.load(b, theirs);
    s.m.terminate(b, Term::Ret);
    s
}

fn entry_ops(s: &Shader) -> Vec<&Op> {
    s.m.blocks[s.entry].body.iter().map(|&i| &s.m.insts[i as usize].op).collect()
}

fn barrier_modes(s: &Shader) -> Vec<Option<i64>> {
    s.m.blocks[s.entry]
        .body
        .iter()
        .filter(|&&i| s.m.dx_code(i) == Some(BARRIER))
        .map(|&i| match &s.m.insts[i as usize].op {
            Op::Call(_, args) => s.m.int_value(args[1]),
            _ => None,
        })
        .collect()
}

#[test]
fn a_group_of_one_console_wave_keeps_its_group_memory_for_each_lane_of_the_pair() {
    let mut s = through_group_memory(64, BOTH);
    s.pair_lanes(BOTH).expect("one console wave with group memory pairs");
    assert_eq!(s.threads, Some([32, 1, 1]));
    assert_eq!(s.wave_size, Some(32));
    let stores: Vec<&Op> = entry_ops(&s).into_iter().filter(|op| matches!(op, Op::Store(..))).collect();
    assert_eq!(stores.len(), 2, "one store for each lane of the pair");
    let [Op::Store(a, _), Op::Store(b, _)] = stores[..] else { unreachable!() };
    assert_ne!(a, b, "each lane at its own address");
    let loads = entry_ops(&s).into_iter().filter(|op| matches!(op, Op::Load(..))).count();
    assert_eq!(loads, 2, "each lane reads its own address");
}

#[test]
fn the_barriers_of_a_group_of_one_console_wave_are_kept_as_they_are() {
    for mode in [BOTH, 1, 1 | 2 | 8, 8] {
        let mut s = through_group_memory(64, mode);
        s.pair_lanes(BOTH).expect("pairs");
        assert_eq!(barrier_modes(&s), vec![Some(i64::from(mode))], "mode {mode}");
    }
}

#[test]
fn group_memory_in_a_group_of_several_console_waves_pairs_with_a_counter_of_its_own() {
    let mut s = through_group_memory(128, BOTH);
    s.pair_lanes(BOTH).expect("several console waves with group memory pair");
    assert_eq!(s.threads, Some([64, 1, 1]));
    assert_eq!(s.group_dwords(), 128 + 1);
}

fn per_lane_branch(region: impl FnOnce(&mut Module, usize, V, V)) -> Module {
    let mut m = Module::default();
    let i32t = m.int(32);
    let f_lane = m.dx_func("waveGetLaneIndex", Attr::ReadNone, i32t, &[]);
    let arr = m.array(128, i32t);
    let lds = m.global("lds", arr, GROUP_SPACE);
    let (entry, then_b, join_b) = (m.new_block(), m.new_block(), m.new_block());
    let k_lane = m.i32(WAVE_LANE_INDEX as u32);
    let lane = m.call(entry, V::Func(f_lane), vec![k_lane]);
    let k16 = m.i32(16);
    let cond = m.cmp(entry, pred::IULT, lane, k16);
    m.terminate(entry, Term::CondBr(cond, then_b, join_b));
    region(&mut m, then_b, lds, lane);
    m.terminate(then_b, Term::Br(join_b));
    m.terminate(join_b, Term::Ret);
    m
}

fn barrier(m: &mut Module, block: usize, mode: u32) {
    let (i32t, void) = (m.int(32), m.void());
    let f = m.dx_func("barrier", Attr::NoDuplicate, void, &[i32t]);
    let (code, mode) = (m.i32(BARRIER as u32), m.i32(mode));
    m.call(block, V::Func(f), vec![code, mode]);
}

#[test]
fn a_barrier_that_waits_inside_a_per_lane_branch_is_refused() {
    for mode in [BOTH, 1] {
        let mut m = per_lane_branch(|m, b, _, _| barrier(m, b, mode));
        assert_eq!(m.pair_lanes(None), Err(MEETING), "mode {mode}");
    }
    let mut m = per_lane_branch(|m, b, _, lane| {
        let (i32t, void) = (m.int(32), m.void());
        let f = m.dx_func("barrier", Attr::NoDuplicate, void, &[i32t]);
        let code = m.i32(BARRIER as u32);
        m.call(b, V::Func(f), vec![code, lane]);
    });
    assert_eq!(m.pair_lanes(None), Err(MEETING), "a mode not a constant");
    let mut m = per_lane_branch(|m, b, _, _| barrier(m, b, 8));
    m.pair_lanes(None).expect("a fence in a per-lane branch pairs");
}

#[test]
fn a_per_lane_branch_that_reads_and_writes_group_memory_is_refused() {
    let mut m = per_lane_branch(|m, b, lds, lane| {
        let mine = m.element(b, lds, lane);
        m.store(b, mine, lane);
        let one = m.i32(1);
        let next = m.bin(b, Bin::Add, lane, one);
        let theirs = m.element(b, lds, next);
        m.load(b, theirs);
    });
    assert_eq!(m.pair_lanes(None), Err(ORDER_IN_REGION));
    let mut m = per_lane_branch(|m, b, lds, lane| {
        let k64 = m.i32(64);
        let high = m.bin(b, Bin::Add, lane, k64);
        for at in [lane, high] {
            let p = m.element(b, lds, at);
            m.store(b, p, lane);
        }
    });
    m.pair_lanes(None).expect("two writes pair");
    let mut m = per_lane_branch(|m, b, lds, lane| {
        let p = m.element(b, lds, lane);
        m.atomic(b, Rmw::Add, p, lane);
    });
    m.pair_lanes(None).expect("one atomic pairs");
    let mut m = per_lane_branch(|m, b, lds, lane| {
        let p = m.element(b, lds, lane);
        let keep = m.i32(0xFFFF_FF00);
        m.atomic(b, Rmw::And, p, keep);
        m.atomic(b, Rmw::Or, p, lane);
    });
    m.pair_lanes(None).expect("a byte written by two atomics pairs");
    let mut m = per_lane_branch(|m, b, lds, lane| {
        let p = m.element(b, lds, lane);
        let old = m.load(b, p);
        let new = m.bin(b, Bin::Add, old, lane);
        let swapped = m.cmpxchg(b, p, old, new);
        let k64 = m.i32(64);
        m.bin(b, Bin::Add, swapped, k64);
    });
    m.pair_lanes(None).expect("a read and a compare-and-swap through one pointer pair");
    let mut m = per_lane_branch(|m, b, lds, lane| {
        let p = m.element(b, lds, lane);
        let old = m.atomic(b, Rmw::Add, p, lane);
        let k64 = m.i32(64);
        let high = m.bin(b, Bin::Add, lane, k64);
        let q = m.element(b, lds, high);
        m.store(b, q, old);
    });
    assert_eq!(m.pair_lanes(None), Err(ORDER_IN_REGION), "an atomic's old value written elsewhere");
}

fn two_products(m: &mut Module, block: usize, lane: V) {
    let float = m.float();
    let half = m.f32(0x3F00_0000);
    let x = m.cast(block, Cast::UiToFp, lane, float);
    let kept = m.bin(block, Bin::Mul, x, half);
    m.keep_exact(kept);
    m.bin(block, Bin::Add, x, half);
}

fn exact_and_not(m: &Module, of: Bin) -> [usize; 2] {
    let mut counts = [0; 2];
    for &i in m.blocks.iter().flat_map(|block| &block.body) {
        let inst = &m.insts[i as usize];
        if matches!(inst.op, Op::Bin(op, ..) if op == of) && m.types[inst.ty.0 as usize] == TypeDef::Float {
            counts[usize::from(!m.exact_fp.contains(&i))] += 1;
        }
    }
    counts
}

#[test]
fn an_operation_kept_exact_is_kept_so_for_both_lanes_of_the_pair() {
    let mut m = per_lane_branch(|m, b, _, lane| two_products(m, b, lane));
    let lane = V::Inst(m.blocks[0].body[0]);
    two_products(&mut m, 0, lane);
    assert_eq!((exact_and_not(&m, Bin::Mul), exact_and_not(&m, Bin::Add)), ([2, 0], [0, 2]));
    m.pair_lanes(None).expect("pairs");
    assert_eq!(exact_and_not(&m, Bin::Mul), [4, 0], "in the branch and outside it, for each lane");
    assert_eq!(exact_and_not(&m, Bin::Add), [0, 4], "what was free stays free");
}

#[test]
fn a_write_to_memory_other_than_the_groups_is_refused() {
    let mut m = Module::default();
    let i32t = m.int(32);
    let f_lane = m.dx_func("waveGetLaneIndex", Attr::ReadNone, i32t, &[]);
    let own = m.global("own", i32t, 0);
    let entry = m.new_block();
    let k_lane = m.i32(WAVE_LANE_INDEX as u32);
    let lane = m.call(entry, V::Func(f_lane), vec![k_lane]);
    m.store(entry, own, lane);
    m.terminate(entry, Term::Ret);
    assert_eq!(m.pair_lanes(None), Err(OTHER_MEMORY));
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::by_hash::{Lowering, enter_lowering};
use super::super::{exact_check, take_fired};
use super::store_waits::kept;
use super::{LANE_PAIRS, Parts, TEST_HOST_WAVE, lower};
use crate::native::{ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::{io, ir, resource, structure};

const STORE: [u32; 2] = [0xE070_2000, 0x8000_0100];
const LOAD: [u32; 2] = [0xE030_2000, 0x8000_0203];
const STORES_DONE: u32 = 0xBBFD_0000;
const S_BARRIER: u32 = 0xBF8A_0000;
const S_NOP: u32 = 0xBF80_0000;
const S_ENDPGM: u32 = 0xBF81_0000;
const V_CMP_EQ: u32 = 0x7D84_0080;
const S_AND_SAVEEXEC: u32 = 0xBE82_246A;
const S_RESTORE_EXEC: u32 = 0xBEFE_0402;
const S_CMP_EQ: u32 = 0xBF06_8002;
const EVERY_LANE: u32 = 1 | 2 | 8;
const EACH_LANE: u32 = 2;

const fn execz(words: i16) -> u32 {
    0xBF88_0000 | words as u16 as u32
}

const fn scc0(words: i16) -> u32 {
    0xBF84_0000 | words as u16 as u32
}

fn waits(parts: &[&[u32]]) -> Vec<((usize, usize), u32)> {
    let code: Vec<u8> = parts.concat().iter().flat_map(|w| w.to_le_bytes()).collect();
    let p = ir::build(&code, true, 8).unwrap();
    let mut found: Vec<_> = kept(&p, &structure::structure(&p).unwrap()).into_iter().collect();
    found.sort_unstable();
    found
}

#[test]
fn a_wait_for_stores_alone_stays_between_a_store_and_a_load() {
    assert_eq!(waits(&[&STORE, &[STORES_DONE], &LOAD, &[S_ENDPGM]]), [((0, 1), EVERY_LANE)]);
    assert_eq!(waits(&[&STORE, &[S_NOP, STORES_DONE, S_NOP], &STORE, &[S_ENDPGM]]), [((0, 1), EVERY_LANE)]);
}

#[test]
fn a_wait_beside_a_group_wait_is_already_there() {
    assert_eq!(waits(&[&STORE, &[STORES_DONE, S_NOP, S_BARRIER], &LOAD, &[S_ENDPGM]]), []);
    assert_eq!(waits(&[&STORE, &[S_BARRIER, STORES_DONE], &LOAD, &[S_ENDPGM]]), []);
}

#[test]
fn a_wait_with_nothing_to_order_is_left_out() {
    assert_eq!(waits(&[&LOAD, &[STORES_DONE], &LOAD, &[S_ENDPGM]]), []);
    assert_eq!(waits(&[&LOAD, &STORE, &[STORES_DONE, S_ENDPGM]]), []);
}

#[test]
fn a_wait_some_lanes_pass_does_not_make_the_group_meet() {
    let some = [&[V_CMP_EQ, S_AND_SAVEEXEC, execz(5)][..], &STORE, &[STORES_DONE], &LOAD, &[S_RESTORE_EXEC, S_ENDPGM]];
    assert_eq!(waits(&some), [((1, 1), EACH_LANE)]);
}

#[test]
fn a_store_later_in_a_loop_comes_before_the_wait_of_the_next_turn() {
    let turn = [&[STORES_DONE][..], &LOAD, &STORE, &[S_CMP_EQ, scc0(-7), S_ENDPGM]];
    let found = waits(&[&[&[0xBE82_0380][..]], &turn[..]].concat());
    assert_eq!(found, [((1, 0), EVERY_LANE)]);
}

const READ_BY_ALL_THEN_WRITTEN_BY_ONE: [u32; 12] = [
    0xBE81_0380, 0xF408_0200, 0xFA00_0000, 0x3406_0082, 0xE030_0000, 0x8002_0100, 0xE070_1004, 0x8002_0103, 0x7DA4_0080, 0xE070_0000,
    0x8002_0000, S_ENDPGM,
];
const LISTING: [&str; 8] = [
    "s_mov_b32 s1, 0",
    "s_load_dwordx4 s[8:11], s[0:1], null",
    "v_lshlrev_b32 v3, 2, v0",
    "buffer_load_dword v1, v0, s[8:11], 0",
    "buffer_store_dword v1, v3, s[8:11], 0 offen offset:4",
    "v_cmpx_eq_u32 exec, 0, v0",
    "buffer_store_dword v0, v0, s[8:11], 0",
    "s_endpgm",
];
const BETWEEN: usize = 0x20;

fn told_and_fired(halves_meet: &'static [usize], pairs: bool) -> (Vec<String>, bool) {
    let code: Vec<u8> = READ_BY_ALL_THEN_WRITTEN_BY_ONE.iter().flat_map(|w| w.to_le_bytes()).collect();
    let text: Vec<String> = crate::gfx10::decode(&code).unwrap().iter().map(|i| i.text(true)).collect();
    assert_eq!(text, LISTING);
    let root = RootParam { root: RootType::Table, table_offset_dwords: 0, sgprs: 1, base_register: 0, user_data: 0, slot: 0 };
    let view = UsedResource {
        kind: ResourceType::Uav,
        root: RootType::Table,
        table_offset_dwords: 0,
        lower_bound: 0,
        stride: 0,
        dwords: 4,
        user_data: 0,
        slot: 0,
    };
    let native = NativeProgram {
        stage: HwStage::Cs,
        wave64: true,
        vgprs: 4,
        layout: vec![root],
        used: vec![view],
        io: StageIo::Cs(ComputeIo { rsrc2: 2, threads: [64, 1, 1] }),
        code,
    };
    let p = ir::build(&native.code, native.wave64, native.vgprs).unwrap();
    let st = structure::structure(&p).unwrap();
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
    let io = io::raise(&p, &native).unwrap();
    let was = (TEST_HOST_WAVE.replace(Some(32)), LANE_PAIRS.replace(pairs));
    let listed = enter_lowering(Lowering { halves_meet, ..Lowering::default() });
    take_fired();
    let (made, kept) = exact_check::capture(|| {
        lower(&Parts {
            native: &native,
            p: &p,
            st: &st,
            io: &io,
            res: &res,
            inputs: vec![],
            outputs: vec![],
            prims: vec![],
            mesh_stride: 0,
            cb_shader_mask: 0,
        })
    });
    drop(listed);
    TEST_HOST_WAVE.set(was.0);
    LANE_PAIRS.set(was.1);
    let m = exact_check::module_of(kept, &made.unwrap().dxil).unwrap();
    (m.shared_cells(pairs, 0, 0).told, take_fired().contains(&"HALVES-MEET"))
}

#[test]
fn a_cell_the_other_half_still_reads_is_replaced_after_the_halves_met() {
    let (told, met) = told_and_fired(&[], false);
    assert!(told.len() == 1 && told[0].starts_with("1 x write after read, raw read raw write, two waves ("), "{told:?}");
    assert!(!met);
    assert_eq!(told_and_fired(&[BETWEEN], false), (vec![], true));
}

#[test]
fn a_group_run_by_pairs_is_one_wave_and_has_no_halves_to_meet() {
    assert!(!told_and_fired(&[BETWEEN], true).1);
}

#[test]
fn the_switch_of_the_waits_keys_the_cache() {
    assert!(crate::emit::key::LATER_SWITCHES.contains(&"COROQ_STORE_WAITS"));
}

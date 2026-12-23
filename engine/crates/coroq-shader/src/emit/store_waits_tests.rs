// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::store_waits::kept;
use crate::structure;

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
    let p = crate::ir::build(&code, true, 8).unwrap();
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

#[test]
fn the_switch_of_the_waits_keys_the_cache() {
    assert!(crate::emit::key::LATER_SWITCHES.contains(&"COROQ_STORE_WAITS"));
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{TEST_SCALARS_ALIKE, lower};
use crate::ir::{self, Program};
use crate::resource::Waterfall;
use crate::structure::structure;

const SAVE: u32 = 0xBE8A_0402;
const RESTORE: u32 = 0xBE82_040A;
const RESTORE_OTHERS: u32 = 0xBE82_040C;
const CLEAR_S2: u32 = 0xBE82_0380;
const LANES_BELOW: u32 = 0x7C02_0300;
const ENTER: u32 = 0xBE84_246A;
const LEAVE: u32 = 0x88FE_047E;
const DROP_LANES: u32 = 0x8AFE_6A7E;
const EVERY_LANE: u32 = 0xBEFE_04C1;
const READ_S2: u32 = 0x7E04_0202;
const END: u32 = 0xBF81_0000;
const NOTHING: u32 = 0xBF80_0000;
const ADD_ONE: u32 = 0x8002_8102;

fn skip_empty(words: u32) -> u32 {
    0xBF88_0000 | words
}

fn again(words: u32) -> u32 {
    0xBF89_0000 | (words.wrapping_neg() & 0xFFFF)
}

fn any_lane(words: u32) -> u32 {
    0xBF87_0000 | words
}

fn go(words: i32) -> u32 {
    0xBF82_0000 | (words as u32 & 0xFFFF)
}

fn program(words: &[u32]) -> Program {
    let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    ir::build(&code, true, 256).unwrap()
}

fn apart(words: &[u32], copies: bool) -> usize {
    let p = program(words);
    let st = structure(&p).unwrap();
    let before = TEST_SCALARS_ALIKE.replace(Some(copies));
    let found = lower::lane_varying(&p, &st, &Waterfall::default());
    TEST_SCALARS_ALIKE.set(before);
    assert_eq!(found.wanted(1).is_empty(), found.values.is_empty());
    found.values.len()
}

fn region(inside: &[u32]) -> Vec<u32> {
    let mut words = vec![SAVE, LANES_BELOW, ENTER, skip_empty(inside.len() as u32)];
    words.extend(inside);
    words.extend([LEAVE, READ_S2, END]);
    words
}

fn turns(inside: &[u32]) -> Vec<u32> {
    let mut words = vec![SAVE];
    words.extend(inside);
    words.extend([LANES_BELOW, DROP_LANES, again(inside.len() as u32 + 3), EVERY_LANE, READ_S2, END]);
    words
}

#[test]
fn a_register_put_back_before_the_join_is_the_same_in_every_lane() {
    let words = region(&[CLEAR_S2, RESTORE]);
    assert!(apart(&words, false) > 0);
    assert_eq!(apart(&words, true), 0);
}

#[test]
fn a_register_left_changed_or_given_another_value_still_differs() {
    for inside in [&[CLEAR_S2][..], &[CLEAR_S2, RESTORE_OTHERS], &[RESTORE, CLEAR_S2]] {
        for copies in [false, true] {
            assert!(apart(&region(inside), copies) > 0, "{inside:x?} {copies}");
        }
    }
}

#[test]
fn a_register_put_back_on_every_turn_leaves_the_loop_the_same() {
    let words = turns(&[CLEAR_S2, RESTORE]);
    assert!(apart(&words, false) > 0);
    assert_eq!(apart(&words, true), 0);
}

#[test]
fn a_register_changed_on_every_turn_still_differs_after_the_loop() {
    for copies in [false, true] {
        assert!(apart(&turns(&[ADD_ONE]), copies) > 0, "{copies}");
    }
}

#[test]
fn a_count_raised_once_a_turn_is_the_same_whichever_way_the_turn_ends() {
    let words = [
        CLEAR_S2, LANES_BELOW, DROP_LANES, skip_empty(8), ADD_ONE, READ_S2, LANES_BELOW, any_lane(2), NOTHING, go(-9), NOTHING,
        go(-11), EVERY_LANE, END,
    ];
    assert!(apart(&words, false) > 0);
    assert_eq!(apart(&words, true), 0);
}

#[test]
fn a_register_set_on_both_sides_of_a_lane_branch_differs() {
    const SET_S2: u32 = 0xBE82_0381;
    let words = |other: u32| [LANES_BELOW, any_lane(2), CLEAR_S2, go(1), other, READ_S2, END];
    assert!(apart(&words(SET_S2), true) > 0);
}

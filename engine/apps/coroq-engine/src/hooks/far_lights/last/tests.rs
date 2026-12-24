// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::title_image::{self, aims_at};
use super::*;

const LEVELS: usize = 7;
const RING: usize = 0x6008;

#[test]
fn both_launches_of_far_lights_give_their_pieces_the_level_below_and_leave_any_other() {
    let pages = [ADD, CALLS[0].0].map(|rva| {
        let page = rva & !0xFFF;
        page..page + 0x1000
    });
    let base = title_image::with_pages(pages[0].end, &pages);
    let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
    write(ADD, &ADD_BYTES);
    let tells = [0x44, 0x89, 0x01, 0x89, 0x51, 0x04, 0x4C, 0x89, 0x49, 0x08];
    let leaves = [0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5E, 0x41, 0x5F, 0xC3];
    write(ADD + ADD_BYTES.len(), &[&tells[..], &leaves[..]].concat());
    for (rva, call) in &CALLS {
        write(rva - 4, &[&[0x48, 0x83, 0xEC, 0x28], &call[..], &[0x48, 0x83, 0xC4, 0x28, 0xC3]].concat());
    }
    let run = |rva: usize, piece: u32, level: u32, list: usize| {
        let mut told = [0u32; 4];
        let call: Add = unsafe { std::mem::transmute(base + rva - 4) };
        unsafe { call(told.as_mut_ptr() as usize, piece, level, list) };
        (told[0], told[1], u64::from(told[2]) | u64::from(told[3]) << 32)
    };
    for (rva, _) in &CALLS {
        assert_eq!(run(*rva, 3, AS_THE_GRAPH, 0x1234_5678_9ABC), (AS_THE_GRAPH, 3, 0x1234_5678_9ABC));
    }
    unsafe { place(base) }.expect("placed");
    for (rva, _) in &CALLS {
        assert_eq!(run(*rva, 21, AS_THE_GRAPH, 0x1234_5678_9ABC), (LAST, 21, 0x1234_5678_9ABC));
        for level in 0..AS_THE_GRAPH {
            assert_eq!(run(*rva, 0, level, 0), (level, 0, 0));
        }
    }
    assert!(unsafe { place(base) }.is_err());
}

#[test]
fn the_places_and_the_levels_are_those_of_the_title() {
    title_image::assert_holds(ADD, &ADD_BYTES);
    for (rva, call) in &CALLS {
        assert_eq!(aims_at(*rva, call, 1, 0), ADD);
        title_image::assert_holds(*rva, call);
        title_image::assert_holds(rva - 9, &[0x41, 0xB8, AS_THE_GRAPH as u8, 0, 0, 0, 0x45, 0x31, 0xC9]);
    }
    title_image::assert_holds(0x4E6_A9EF, &[0x41, 0x83, 0xFE, AS_THE_GRAPH as u8]);
    title_image::assert_holds(0x4E6_AA0E, &[0x44, 0x88, 0x76, 0x0C]);
    title_image::assert_holds(0x258_D7FB, &[0xC6, 0x87, 0xC8, 0, 0, 0, LEVEL_OF_THE_GRAPH as u8]);
    title_image::assert_holds(0x618_8D28, &[LEVELS as u8 - 1, 0, 0, 0, 8, 0, 0, 0]);
}

#[test]
fn the_title_takes_the_tasks_of_the_graph_before_those_put_last() {
    let Some((base, _turn)) = title_image::mapped_without_running() else { return };
    let empty: unsafe extern "win64" fn(usize) = unsafe { std::mem::transmute(base + 0x1AD_0EB0) };
    let put: unsafe extern "win64" fn(usize, *const [u8; 0x28]) = unsafe { std::mem::transmute(base + 0x4DA_41A0) };
    let take: unsafe extern "win64" fn(*const [u64; 8]) -> usize = unsafe { std::mem::transmute(base + 0x4D9_D9F0) };
    let mut rings = vec![0u64; LEVELS * RING / 8];
    let rings = rings.as_mut_ptr() as usize;
    (0..LEVELS).for_each(|level| unsafe { empty(rings + level * RING) });
    let pool = [0, rings as u64, 0, LEVELS as u64 - 1, 0, 0, 0, 0];
    let tasks = [LAST, LAST, LEVEL_OF_THE_GRAPH, LAST, LEVEL_OF_THE_GRAPH].map(|level| {
        let mut task = [0u8; 0x28];
        task[0xC] = level as u8;
        task
    });
    tasks.iter().for_each(|task| unsafe { put(rings, task) });
    let place_of = |taken: usize| tasks.iter().position(|task| std::ptr::from_ref(task) as usize == taken);
    assert_eq!([0; 6].map(|_| place_of(unsafe { take(&pool) })), [Some(2), Some(4), Some(0), Some(1), Some(3), None]);
}

#[test]
fn the_switch_is_off_unless_turned_on() {
    assert!(!requested(None) && !requested(Some("0")) && requested(Some("1")) && requested(Some(" ON ")));
}

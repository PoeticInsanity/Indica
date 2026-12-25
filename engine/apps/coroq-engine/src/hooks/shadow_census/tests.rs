// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_image::{assert_aims, assert_holds};
use super::*;

const NOT_DRAWN: [u8; WHAT_IT_IS + 1] = [0; WHAT_IT_IS + 1];

fn thing(what: u8) -> [u8; WHAT_IT_IS + 1] {
    let mut handle = NOT_DRAWN;
    handle[WHAT_IT_IS] = what;
    handle
}

fn entry(handle: &[u8], marks: u16, flags: u32) -> Entry {
    Entry { _object: 0, handle: handle.as_ptr(), _place: 0, marks, flags, distance: 12.0, _order: 0, detail: 2 }
}

fn list(entries: &[Entry]) -> List {
    List { _head: [0; 9], count: entries.len() as i32, entries: entries.as_ptr() }
}

fn slip(phase: u32, needs_marks: u16, refuses_marks: u16) -> Slip {
    Slip { sort: 0, _then: 0, phase, _state: [0; 11], needs: 0, refuses: 0x100, needs_marks, refuses_marks }
}

const ASKED: Asked = Asked { mode: 0, with: [1, 2, 3] };

#[test]
fn the_title_plays_a_list_as_it_is_read_here() {
    KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
    assert_aims(&[(PLAY, 0x4FF_47EE, 0), (PLAY, 0x4FF_4828, 0), (PLAY, 0x4FF_486B, 0), (LAMP, 0x65_7396, 0)]);
    let read: [(usize, &[u8]); 17] = [
        (0x13_9C3B, &[0x8B, 0x40, 0x1C]),
        (0x13_9C3E, &[0x89, 0x46, 0x10]),
        (0x13_9C4D, &[0x44, 0x8B, 0x66, 0x40]),
        (0x13_9CB8, &[0x49, 0x63, 0x7F, 0x24]),
        (0x13_9CC5, &[0x44, 0x0F, 0xB7, 0x4E, 0x48]),
        (0x13_9CCA, &[0x44, 0x0F, 0xB7, 0x56, 0x4A]),
        (0x13_9CD8, &[0x8B, 0x6E, 0x44]),
        (0x13_9CE6, &[0x48, 0xC1, 0xE7, 0x05]),
        (0x13_9D18, &[0x49, 0x8B, 0x47, 0x28]),
        (0x13_9D1C, &[0x42, 0x8B, 0x54, 0x30, 0x14]),
        (0x13_9D31, &[0x42, 0x0F, 0xB7, 0x5C, 0x30, 0x12]),
        (0x13_9D4C, &[0x4E, 0x8B, 0x6C, 0x30, 0x08]),
        (0x32A_E6F2, &[0x8A, 0x8F, 0x25, 0x01, 0x00, 0x00]),
        (0x32A_EA15, &[0x44, 0x8B, 0xB1, 0xE8, 0x14, 0x00, 0x00]),
        (0x32A_EA25, &[0x44, 0x8B, 0xB9, 0xE0, 0x14, 0x00, 0x00]),
        (0x32A_EA2C, &[0x8B, 0x91, 0xE4, 0x14, 0x00, 0x00]),
        (0x32A_E81A, &[0x4C, 0x69, 0xE0, 0xF0, 0x02, 0x00, 0x00]),
    ];
    read.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
    assert_aims(&[(IN_ORDER, 0x32A_E7F7, 0), (LAMPS, 0x32A_E805, 0), (PICTURES - 4, 0x151_8DE4, 0)]);
}

#[test]
fn an_object_is_told_by_its_marks_then_by_its_handle() {
    let [plain, laid, tree, laid_tree] = [0, LAID, TREE, LAID | TREE].map(thing);
    let entries = [
        entry(&plain, BUILDING, 4),
        entry(&laid, 0, 4),
        entry(&tree, 0, 4),
        entry(&laid_tree, 0, 4),
        entry(&plain, 0, 4),
        entry(&plain, 0, 4),
        entry(&plain, 0, 0),
        entry(&plain, 0, 0x104),
        Entry { handle: std::ptr::null(), ..entry(&plain, 0, 4) },
    ];
    let list = list(&entries);
    let of = |slip: &Slip, sort| unsafe { drawn(&list, slip, ASKED, sort) };
    assert_eq!(of(&slip(25, 0, 0), None), [1, 1, 2, 2]);
    assert_eq!(of(&slip(21, BUILDING, 0), None), [1, 0, 0, 0]);
    assert_eq!(of(&slip(21, 0, BUILDING), None), [0, 1, 2, 2]);
    unsafe extern "win64" fn laid_only(mode: u32, c: u32, d: u32, e: u32, detail: u32, far: f32, handle: *const u8, _: u32) -> u8 {
        assert_eq!((mode, c, d, e, detail, far), (0, 1, 2, 3, 1, 12.0));
        u8::from(unsafe { handle.add(WHAT_IT_IS).read() } == LAID)
    }
    assert_eq!(of(&slip(21, 0, 0), Some(laid_only)), [0, 1, 0, 0]);
}

#[test]
fn a_list_belongs_to_the_view_of_its_phase() {
    let of = |phase, refuses_marks| view_of(&slip(phase, 0, refuses_marks));
    assert_eq!([of(21, 0), of(21, 4), of(21, BUILDING)], [Some(KEPT), Some(KEPT), Some(AROUND)]);
    assert_eq!([22, 23, 24, 25, 26, 27].map(|phase| of(phase, 0)), [None, Some(2), Some(3), Some(4), Some(5), None]);
}

fn seen(lamp: u64, card: i32, kept_drawn: bool, around: Counts) -> Seen {
    Seen { shown: Shown { lamp, place: 7 }, card, sorts_laid: true, kept_drawn, around }
}

#[test]
fn a_map_stands_when_nothing_was_drawn_over_what_the_lamp_keeps() {
    let mut census = Census::begins(10);
    let nothing = [0; KINDS.len()];
    census.lamp(seen(1, 3, true, nothing));
    census.lamp(seen(1, 3, false, nothing));
    census.lamp(seen(1, 3, false, [0, 0, 0, 2]));
    census.lamp(seen(1, 3, false, nothing));
    census.lamp(seen(1, 3, false, nothing));
    census.lamp(seen(2, 3, false, nothing));
    census.lamp(seen(2, 4, false, nothing));
    census.lamp(seen(2, 4, true, nothing));
    census.lamp(seen(5, 5, false, [0, 3, 0, 0]));
    census.lamp(seen(6, 6, false, [0, 3, 1, 0]));
    let lamps = &census.lamps;
    assert_eq!((lamps.drawn, lamps.kept_drawn, lamps.alone, lamps.alone_again), (10, 2, 7, 2));
    assert_eq!((lamps.with_laid_only, lamps.with_trees_only, lamps.sort_laid), (1, 1, 10));
}

#[test]
fn the_log_says_what_a_picture_draws_and_what_one_object_of_a_kind_takes() {
    let mut census = Census::begins(10);
    census.views[SUN + 2].add([10, 0, 0, 0], 40_000);
    census.views[SUN + 2].add([2, 0, 0, 4], 60_000);
    census.views[SUN + 2].add([0, 0, 0, 0], 20_000);
    census.lamp(seen(1, 3, false, [0; KINDS.len()]));
    let [views, lamps] = census.lines(12, 0.5, 4000.0);
    assert!(views.starts_with("shadow census: 2 pictures, 4.0 a second; "), "{views}");
    assert!(views.contains("its map 3: 6.0 buildings (1.00 us each), 2.0 things that move, 0.015 ms of the threads"), "{views}");
    assert!(views.contains("what the lamps keep: nothing, 0.000 ms of the threads"), "{views}");
    assert!(lamps.contains("0.50 lamps a picture"), "{lamps}");
    assert!(lamps.contains("0.50 had nothing to draw over it, 0.00 of these as when their map was last drawn"), "{lamps}");
}

#[test]
fn the_census_starts_again_after_ten_seconds_and_remembers_the_maps() {
    let mut census = Census::begins(10);
    census.lamp(seen(1, 3, false, [0; KINDS.len()]));
    assert!(told_when_due(&mut census, 20).is_none());
    census.since = census.since.checked_sub(TOLD_EVERY).expect("ten seconds since the start of the PC");
    let [views, _] = told_when_due(&mut census, 20).expect("ten seconds have passed");
    assert!(views.starts_with("shadow census: 10 pictures"), "{views}");
    assert_eq!((census.pictures, census.lamps.drawn), (20, 0));
    census.lamp(seen(1, 3, false, [0; KINDS.len()]));
    assert_eq!(census.lamps.alone_again, 1);
}

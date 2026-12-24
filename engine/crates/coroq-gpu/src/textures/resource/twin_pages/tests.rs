// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const COMMON: u32 = 0;
const UNORDERED: u32 = 3;
const DEPTH_WRITE: u32 = 4;
const SHADER_RESOURCE: u32 = 6;

#[test]
fn cards_up_to_ten_gigabytes_share_the_twins_pages_unless_the_switch_says_otherwise() {
    for (setting, small, on) in [
        (None, true, true),
        (None, false, false),
        (Some("1"), false, true),
        (Some(" 0 "), true, false),
        (Some("words"), true, true),
        (Some("words"), false, false),
    ] {
        assert_eq!(on_from(setting, small), on, "{setting:?} {small}");
    }
}

#[test]
fn a_barrier_opens_or_closes_the_parts_it_names() {
    let cube = [1, 6];
    assert_eq!(parts_of(WHOLE, cube), 0b11_1111);
    assert_eq!(parts_of([u32::MAX, 0, 3, 1, 0, 1], cube), 0b11_1111);
    assert_eq!(parts_of([4, 0, 0, 0, 0, 0], cube), 0b1_0000);
    assert_eq!(parts_of([6, 0, 0, 0, 0, 0], cube), 0, "past the end");
    assert_eq!(parts_of([0, 1, 2, 3, 0, 1], cube), 0b1_1100);
    assert_eq!(parts_of([0, u32::MAX, 4, u32::MAX, 0, 1], cube), 0b11_0000);
    assert_eq!(parts_of([1, 1, 0, 2, 0, 1], [2, 2]), 0b1010);
    assert_eq!(parts_of(WHOLE, [1, 64]), u64::MAX);
    assert_eq!(parts_of([63, 0, 0, 0, 0, 0], [1, 64]), 1 << 63);
}

#[test]
fn only_a_barrier_into_or_out_of_unordered_access_counts() {
    for unordered in [UNORDERED, 20, 26] {
        for other in [COMMON, DEPTH_WRITE, SHADER_RESOURCE] {
            assert_eq!(entry([other, unordered], 0), Some(Entry::Into));
            assert_eq!(entry([unordered, other], 0), Some(Entry::OutOf));
        }
        assert_eq!(entry([LAYOUT_UNDEFINED, unordered], 0), Some(Entry::IntoAsItWas));
        assert_eq!(entry([LAYOUT_UNDEFINED, unordered], FLAG_DISCARD), Some(Entry::Into));
        assert_eq!(entry([unordered, LAYOUT_UNDEFINED], 0), None, "the twin alone has what was written");
        assert_eq!(entry([unordered, UNORDERED], 0), None);
    }
    assert_eq!(entry([LAYOUT_UNDEFINED, DEPTH_WRITE], 0), Some(Entry::OutOf));
    assert_eq!(entry([DEPTH_WRITE, SHADER_RESOURCE], 0), None);
}

#[test]
fn pages_stay_while_a_part_is_open_and_go_back_once_the_last_was_left_long_enough() {
    let mut open = Open::default();
    open.enters(0b001, || Some("pages"));
    open.enters(0b110, || panic!("held already"));
    assert!(!open.leaves(0b011, 5), "a part is open still");
    assert!(open.leaves(0b100, 6));
    assert!(!open.leaves(0b100, 7), "left once");
    assert_eq!(open.pages, Some("pages"), "kept for what the title may go on with");

    open.enters(0b001, || panic!("held still"));
    assert_eq!(open.gives_back(6), None, "in use again");
    assert!(open.leaves(0b001, 9));
    assert_eq!(open.gives_back(6), None, "left later than that");
    assert_eq!(open.gives_back(9), Some("pages"));
    assert!(open.pages.is_none());
    assert!(!open.leaves(0b111, 12), "nothing to give back");

    open.enters(0b001, || Some("others"));
    assert_eq!(open.pages, Some("others"));
}

#[test]
fn each_part_is_brought_back_once_from_the_depth_texture_when_its_pages_had_gone() {
    let mut open = Open::<()>::default();
    open.taken(true);
    assert!(!open.fills(0b111), "nothing held before the first pages");
    open.taken(false);
    assert!(!open.fills(0b001), "the pages it was left in");

    open.taken(true);
    assert!(open.fills(0b010));
    open.taken(false);
    assert!(!open.fills(0b010), "once");
    assert!(open.fills(0b110), "a part of it not yet");
    assert!(open.fills(0b001) && !open.fills(0b111));
}

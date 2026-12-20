// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn clamp_excludes_neighboring_taken_and_prefers_64k_then_4k() {
    let mut map = BTreeMap::new();
    map.insert(0x1000_1000, (0x1002_0000, Owner::Taken));
    map.insert(0x1010_0000, (0x1010_4000, Owner::Taken));
    assert_eq!(
        clamp_in_map(&map, 0x1005_0100, 0x1005_0200, 0x1000_0000, 0x40_0000),
        Some((0x1002_0000, 0x000e_0000))
    );
    let mut tight = BTreeMap::new();
    tight.insert(0x2000_0000, (0x2000_2000, Owner::Taken));
    tight.insert(0x2000_5000, (0x2000_6000, Owner::Taken));
    assert_eq!(clamp_in_map(&tight, 0x2000_2200, 0x2000_2400, 0x2000_0000, 0x40_0000), Some((0x2000_2000, 0x3000)));
}

#[test]
fn clamp_walks_down_past_a_pool_range_to_the_nearest_taken_one() {
    let mut map = BTreeMap::new();
    map.insert(0x4000_0000 - 0x2000, (0x4000_0000 - 0x1000, Owner::Taken));
    map.insert(0x4001_0000, (0x4002_0000, Owner::Taken));
    map.insert(0x4003_0000, (0x4003_8000, Owner::Pool));
    assert_eq!(
        clamp_in_map(&map, 0x4005_0000, 0x4005_0100, 0x4000_0000, 0x40_0000),
        Some((0x4002_0000, 0x4040_0000 - 0x4002_0000))
    );
}

#[test]
fn clamp_returns_none_when_ask_itself_intersects_taken() {
    let mut map = BTreeMap::new();
    map.insert(0x3000_4000, (0x3000_8000, Owner::Taken));
    assert_eq!(clamp_in_map(&map, 0x3000_3000, 0x3000_5000, 0x3000_0000, 0x40_0000), None);
    assert_eq!(clamp_in_map(&map, 0x3000_5000, 0x3000_6000, 0x3000_0000, 0x40_0000), None);
}

#[test]
fn clamp_near_the_top_of_the_address_space_does_not_overflow() {
    let mut map = BTreeMap::new();
    map.insert(0x1000, (0x2000, Owner::Taken));
    let start = usize::MAX - 0xFFF;
    assert_eq!(
        clamp_in_map(&map, usize::MAX - 0x100, usize::MAX - 0x80, start, 0x40_0000),
        Some((start, usize::MAX - start))
    );
    map.insert(start - 0x1000, (start + 0x10, Owner::Taken));
    assert_eq!(
        clamp_in_map(&map, usize::MAX - 0x100, usize::MAX - 0x80, start, 0x40_0000),
        Some((start + 0x10, usize::MAX - start - 0x10))
    );
}

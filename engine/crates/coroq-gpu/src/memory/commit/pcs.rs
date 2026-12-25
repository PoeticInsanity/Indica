// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::room::Room;

pub(crate) struct Case {
    pub(crate) name: &'static str,
    pub(crate) room: Room,
    pub(crate) pressed: bool,
    pub(crate) pressed_on_free_ram: bool,
    pub(crate) short: bool,
}

const fn case(
    name: &'static str,
    [total_mb, available_mb, limit_mb, margin_mb]: [u64; 4],
    [pressed, pressed_on_free_ram, short]: [bool; 3],
) -> Case {
    Case {
        name,
        room: Room {
            margin_mb,
            available_mb,
            total_mb,
            committed_mb: limit_mb - margin_mb,
            limit_mb,
            job_limit_mb: 0,
        },
        pressed,
        pressed_on_free_ram,
        short,
    }
}

pub(crate) const CASES: [Case; 14] = [
    case("16 GB healthy, in the world", [16_068, 984, 35_500, 16_571], [false, true, false]),
    case("16 GB healthy, shaders being made", [16_068, 1_019, 36_400, 17_436], [false, true, false]),
    case("16 GB healthy, least commit seen", [16_068, 2_044, 30_400, 11_497], [false, true, false]),
    case("16 GB healthy, other programs closed", [16_068, 3_883, 40_100, 21_192], [false, false, false]),
    case("16 GB, small page file nearly full", [16_068, 1_500, 18_400, 1_400], [true, true, true]),
    case("16 GB, page file growing", [16_068, 1_100, 24_000, 1_051], [true, true, true]),
    case("16 GB, RAM used up with commit left", [16_068, 400, 35_500, 12_000], [true, true, true]),
    case("32 GB healthy", [32_600, 9_000, 37_400, 12_000], [false, false, false]),
    case("32 GB, RAM full of files", [32_600, 1_500, 48_000, 15_000], [false, true, false]),
    case("32 GB, commit nearly full", [32_600, 6_000, 34_650, 1_900], [true, true, true]),
    case("64 GB healthy", [62_884, 19_680, 90_532, 18_482], [false, false, false]),
    case("64 GB, commit nearly full", [62_884, 12_535, 90_532, 3_000], [true, true, false]),
    case("64 GB, page file growing", [62_884, 12_500, 90_532, 555], [true, true, true]),
    case("64 GB, other programs hold most of a large limit", [62_884, 12_000, 152_856, 10_126], [false, false, false]),
];

#[test]
fn memory_pressure_follows_the_commit_left_with_a_floor_of_free_ram() {
    use super::room::Judge;
    for Case { name, room, pressed, pressed_on_free_ram, .. } in CASES {
        assert_eq!(room.pressed_by(Judge::Commit), pressed, "{name}");
        assert_eq!(room.pressed_by(Judge::Physical), pressed_on_free_ram, "{name}, on free RAM");
    }
}

#[test]
fn a_tenth_of_a_large_limit_is_pressure_only_once_little_is_left() {
    use super::room::nearly_full;
    let gib = |n: u64| n << 10;
    let full = |limit, left, most| nearly_full(limit - left, limit, 90, most);
    assert_eq!([gib(14), gib(5), gib(4), gib(3)].map(|left| full(gib(150), left, Some(4_096))), [false, false, false, true]);
    assert_eq!([gib(16), gib(14), gib(5)].map(|left| full(gib(150), left, None)), [false, true, true]);
    assert_eq!([4_000, 3_300, 1_500].map(|left| full(33_000, left, Some(4_096))), [false, true, true]);
    assert!(!nearly_full(0, 0, 90, Some(4_096)));
}

#[test]
fn commit_nearly_full_does_not_use_up_the_ram() {
    use super::room::Judge;
    for Case { name, room, .. } in CASES {
        assert_eq!(room.ram_used_up(Judge::Commit), room.available_mb == 400, "{name}");
        assert_eq!(room.ram_used_up(Judge::Physical), room.available_mb < 2_048, "{name}, on free RAM");
    }
}

#[test]
fn an_emulated_pc_of_16_gb_is_a_healthy_one_in_the_world() {
    use super::room::{Job, Judge, room_of};
    use crate::platform::ram::Emulated;
    let seen = |least_free_mb| {
        let pc = Emulated { total_mb: 16_384, others_mb: 3_584, least_free_mb };
        room_of([62_884, 20_000, 90_532, 26_000], Some(pc), Job::default(), 15_000)
    };
    let room = seen(984);
    assert_eq!((room.total_mb, room.available_mb, room.margin_mb), (16_384, 984, 26_000));
    assert!(room.small(true) && !room.pressed_by(Judge::Commit) && !room.ram_used_up(Judge::Commit));
    assert!(seen(0).pressed_by(Judge::Commit) && seen(0).ram_used_up(Judge::Commit));
}

#[test]
fn only_the_word_physical_brings_the_free_ram_rule_back() {
    use super::room::Judge;
    assert_eq!(Judge::of(Some(" physical ")), Judge::Physical);
    for value in [None, Some(""), Some("commit"), Some("0"), Some("1")] {
        assert_eq!(Judge::of(value), Judge::Commit);
    }
}

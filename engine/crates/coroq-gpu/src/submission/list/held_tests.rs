// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::parts_tests::{DISPATCH, RECORD, Title, WIDE, WITHIN, once_each, pipeline};
use super::*;
use crate::presentation::display::set_title_output;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
use crate::submission::indirect::held::{PARTICLE_GROUPS, SWITCH, asked_for_test};
use crate::submission::indirect::whole::{CARD_FOR_TEST, LEAST};
use crate::submission::indirect::{GROUPS_PER_PART, together};

const LIGHT: u64 = 0x2dc3_64df_5d32_78b8;
const UNREAD: [u64; 3] = [0x6000_0000_0000_0001, 0x6000_0000_0000_0002, 0x6000_0000_0000_0003];
const PARTICLES: [u64; 16] = [
    0x186d_e577_8eb5_55c8,
    0x1dac_1718_7594_24f2,
    0x4409_4a03_d6d5_21c5,
    0x585e_cfc8_622d_ffca,
    0x6608_1415_3af4_3185,
    0x69c0_72bf_de14_7108,
    0x7709_5215_a4b3_60e5,
    0x8dbb_dc84_70b9_ab03,
    0x90fe_2f65_e9e5_89b5,
    0x919d_6cf0_7d39_b9f8,
    0x9baa_8cce_3a8a_d332,
    0xc1ee_e35d_bc50_a9ef,
    0xc9da_71da_40af_2e28,
    0xcaf9_6a32_2914_5fa6,
    0xe915_75ce_5823_8137,
    0xf8f5_0ab8_5e7b_10bb,
];
const TEXELS: [u64; 4] = [0x2561_af95_77c4_7289, 0xcabb_8759_9722_e59a, 0xc06a_a621_12ff_ba4c, 0xe8f6_ae05_9784_6841];
const NOT_FOLLOWED: [u64; 5] =
    [0x06bb_6e72_8c7c_99bf, 0x0873_f80d_d84a_3c5c, 0x130d_3d04_172e_5456, 0x6d7f_e774_5ab9_c6d8, 0xf22a_76fc_b967_ee59];
const PAST: u32 = 70_000;
const MANY_LIGHTS: u32 = 129_600;
const NO_NUMBER: u32 = 0xdead_beef;

fn in_the_child(test: &str, held: &str) {
    in_a_process_with(module_path!(), test, true, &[("COROQ_COMPILE_COMMIT_GUARD", "0"), (SWITCH, held)]);
}

fn asked(program: u64) -> [u32; 2] {
    asked_for_test(&format!("{program:016x}")).expect("a program that was held")
}

fn a_title(made: &[[u32; 3]]) -> Title {
    CARD_FOR_TEST.set(LEAST).expect("set once");
    crate::host::install_warp();
    let title = Title::new(&[]);
    for (k, &groups) in made.iter().enumerate() {
        unsafe { ((title.at + k as u64 * RECORD) as *mut [u32; 3]).write(groups) };
    }
    set_title_output(WIDE);
    title
}

#[test]
fn a_launch_nothing_bounds_takes_no_more_groups_than_direct3d_12_does() {
    const TEST: &str = "a_launch_nothing_bounds_takes_no_more_groups_than_direct3d_12_does";
    if !is_the_child() {
        return in_the_child(TEST, "1");
    }
    let made = [
        [WITHIN, 1, 1],
        [PAST, 1, 1],
        [2, PAST, 1],
        [NO_NUMBER, 1, 1],
        [NO_NUMBER, NO_NUMBER, NO_NUMBER],
        [0, 1, 1],
        [MANY_LIGHTS, 1, 1],
    ];
    let title = a_title(&made);
    let most = GROUPS_PER_PART;
    let unread = [[WITHIN, 1, 1], [most, 1, 1], [2, most, 1], [most, 1, 1], [0; 3], [0, 1, 1], [most, 1, 1]];
    let whole = [made[0], made[1], [2, most, 1], [most, 1, 1], [0; 3], made[5], made[6]];
    let cut = |kept: &[[u32; 3]], k: usize| {
        (0..=k).filter(|&k| kept[k] != made[k]).filter_map(|k| made[k].into_iter().max()).max().unwrap_or(0)
    };
    for (turn, all) in [("bounded alone", false), ("bounded together", true)] {
        for (k, groups) in made.into_iter().enumerate() {
            let (read, marks) = title.run(k, UNREAD[0]);
            assert_eq!(read, [unread[k]], "{groups:?}, {turn}");
            assert!(unread[k][1] != 1 || once_each(&marks, unread[k][0]), "{groups:?}, {turn}");
            assert_eq!(title.run(k, LIGHT).0, [whole[k]], "{groups:?}, a large launch, {turn}");
            let last = if all { made.len() - 1 } else { k };
            assert_eq!([asked(UNREAD[0]), asked(LIGHT)], [[0, cut(&unread, last)], [0, cut(&whole, last)]], "{groups:?}, {turn}");
        }
    }
}

#[test]
fn a_number_of_particles_nobody_wrote_starts_no_more_groups_than_their_pool_fills() {
    if !is_the_child() {
        return in_the_child("a_number_of_particles_nobody_wrote_starts_no_more_groups_than_their_pool_fills", "1");
    }
    let groups = |living: u32| living.wrapping_add(63) / 64;
    let living = [0, 1, 640, 51_200, 51_201, NO_NUMBER, u32::MAX - 63];
    let title = a_title(&living.map(|living| [groups(living), 1, 1]));
    for program in PARTICLES {
        for (k, living) in (1..=living.len()).map(|n| (n - 1, &living[..n])) {
            let (before, living) = (living, living[k]);
            let most = groups(living).min(PARTICLE_GROUPS);
            let (read, marks) = title.run(k, program);
            assert_eq!(read, [[most, 1, 1]], "{program:016x}, {living} particles");
            assert!(once_each(&marks, most), "{program:016x}, {living} particles");
            let past = before.iter().map(|&living| groups(living)).filter(|&asked| asked > PARTICLE_GROUPS).max().unwrap_or(0);
            assert_eq!(asked(program), [0, past], "{program:016x}, {living} particles");
        }
    }
}

#[test]
fn the_programs_that_light_each_texel_of_the_particles_keep_all_their_groups() {
    const TEST: &str = "the_programs_that_light_each_texel_of_the_particles_keep_all_their_groups";
    if !is_the_child() {
        for split in ["1", "0"] {
            let set = [("COROQ_COMPILE_COMMIT_GUARD", "0"), (SWITCH, "1"), ("COROQ_LIGHT_ATLAS_SPLIT", split)];
            in_a_process_with(module_path!(), TEST, true, &set);
        }
        return;
    }
    let asked = [PARTICLE_GROUPS + 1, 3_201, GROUPS_PER_PART];
    let title = a_title(&asked.map(|groups| [groups, 1, 1]));
    let mut cut = Vec::new();
    for program in TEXELS {
        for (k, groups) in asked.into_iter().enumerate() {
            let (read, marks) = title.run(k, program);
            if read.iter().map(|part| part[0]).sum::<u32>() != groups || !once_each(&marks, groups) {
                cut.push(format!("{program:016x} asks for {groups} and gets {read:?}"));
            }
        }
    }
    assert!(cut.is_empty(), "{cut:#?}");
}

#[test]
fn the_programs_whose_number_nobody_followed_say_the_most_they_asked_for() {
    const TEST: &str = "the_programs_whose_number_nobody_followed_say_the_most_they_asked_for";
    if !is_the_child() {
        return in_the_child(TEST, "unread");
    }
    let made = [[WITHIN, 1, 1], [MANY_LIGHTS, 1, 1], [2, PAST, 1], [LEAST + 1, 1, 1]];
    let kept = [made[0], made[1], [2, GROUPS_PER_PART, 1], [GROUPS_PER_PART, 1, 1]];
    let said = [[WITHIN, 0], [MANY_LIGHTS, 0], [MANY_LIGHTS, PAST], [LEAST + 1; 2]];
    let title = a_title(&made);
    for program in NOT_FOLLOWED {
        for (k, groups) in made.into_iter().enumerate() {
            assert_eq!(title.run(k, program).0, [kept[k]], "{program:016x}, {groups:?}");
            assert_eq!(asked(program), said[k], "{program:016x}, {groups:?}");
        }
    }
    crate::submission::indirect::held::second();
}

#[test]
fn launches_started_together_are_held_behind_one_wait() {
    if !is_the_child() {
        return in_the_child("launches_started_together_are_held_behind_one_wait", "1");
    }
    let title = a_title(&[[1, 1, 1]; 4]);
    let started = || {
        let list = title.list();
        let programs = UNREAD.into_iter().chain([LIGHT]).map(pipeline).collect::<Vec<_>>();
        with_recording(list, |host, state| {
            for (k, program) in programs.into_iter().enumerate() {
                state.set_pipeline(program);
                assert!(state.execute_indirect(host, (DISPATCH, RECORD as u32, 1), title.at + k as u64 * RECORD, None, title.at));
            }
        })
        .expect("a list that records");
        assert_eq!(close(list), S_OK);
        together::counted_for_test()
    };
    started();
    assert_eq!(started(), [4, 1, 0], "launches, bounds, and those bounded alone");
}

fn left_as_made(test: &str, held: &str, unread: u32) {
    if !is_the_child() {
        return in_the_child(test, held);
    }
    let title = a_title(&[[PAST, 1, 1], [MANY_LIGHTS, 1, 1]]);
    assert_eq!(title.run(0, UNREAD[0]).0, [[unread, 1, 1]]);
    let bounds = together::counted_for_test();
    assert_eq!(title.run(1, LIGHT).0, [[MANY_LIGHTS, 1, 1]]);
    assert_eq!(together::counted_for_test(), [0; 3], "no bound for the large launch, {bounds:?} for the other");
}

#[test]
fn launches_go_as_the_title_made_them_when_asked() {
    left_as_made("launches_go_as_the_title_made_them_when_asked", "0", PAST);
}

#[test]
fn only_the_launches_of_unread_programs_are_held_when_asked() {
    left_as_made("only_the_launches_of_unread_programs_are_held_when_asked", "unread", GROUPS_PER_PART);
}

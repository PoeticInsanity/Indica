// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    COMPLEX_WORKERS, CONSOLE_ALL, CcdMode, CcdPlan, FIRST_COMPLEX, SECOND_COMPLEX, Side, Sides, better_of, ccd_layout,
    ccd_mode_of, ccd_plan, rank_of, side_of, slower_beside, worker_cores_of, worker_slot,
};

const MIB: u64 = 1024 * 1024;

fn smt_cores(n: usize) -> Vec<(u8, u64)> {
    (0..n).map(|i| (1u8, 3u64 << (i * 2))).collect()
}

fn preferred(cores: &[(u8, u64)], caches: &[(u64, u64)], allowed: u64) -> u64 {
    better_of(cores, caches, allowed, true, 14).expect("better cores")
}

#[test]
fn ccd_mode_defaults_to_ccd() {
    for value in [None, Some(""), Some("ccd"), Some("auto"), Some("1"), Some(" ON ")] {
        assert_eq!(ccd_mode_of(value), CcdMode::Ccd);
    }
    assert_eq!(ccd_mode_of(Some(" Split ")), CcdMode::Split);
    assert_eq!(ccd_mode_of(Some(" Console ")), CcdMode::Console);
    assert_eq!(ccd_mode_of(Some("ccx")), CcdMode::Console);
    for value in ["0", "off", "fast", "FALSE", "no"] {
        assert_eq!(ccd_mode_of(Some(value)), CcdMode::Off);
    }
}

#[test]
fn a_9950x3d_keeps_frame_threads_on_the_vcache_ccd_and_offloads_background() {
    let cores = smt_cores(16);
    let all = 0xffff_ffffu64;
    let (ccd0, ccd1) = (0xffffu64, 0xffff_0000u64);
    for (caches, vcache, other) in [
        ([(96 * MIB, ccd0), (32 * MIB, ccd1)], ccd0, ccd1),
        ([(32 * MIB, ccd0), (96 * MIB, ccd1)], ccd1, ccd0),
    ] {
        let better = preferred(&cores, &caches, all);
        assert_eq!(better, vcache);
        assert_eq!(ccd_layout(&caches, all), "multi-ccd-x3d");
        assert_eq!(ccd_plan(&cores, all, better, CcdMode::Ccd), CcdPlan::Colocate { title: vcache, offload: other });
        assert_eq!(ccd_plan(&cores, all, better, CcdMode::Split), CcdPlan::Split { title: vcache, layer: other });
        assert_eq!(ccd_plan(&cores, all, better, CcdMode::Console), CcdPlan::Split { title: vcache, layer: other });
        assert_eq!(ccd_plan(&cores, all, better, CcdMode::Off), CcdPlan::None);
    }
}

#[test]
fn a_symmetric_16_core_part_keeps_frame_threads_on_its_first_ccd() {
    let cores = smt_cores(16);
    let all = 0xffff_ffffu64;
    let caches = [(32 * MIB, 0xffff), (32 * MIB, 0xffff_0000)];
    assert_eq!(ccd_layout(&caches, all), "multi-ccd");
    let better = preferred(&cores, &caches, all);
    assert_eq!(ccd_plan(&cores, all, better, CcdMode::Ccd), CcdPlan::Colocate { title: 0xffff, offload: 0xffff_0000 });
}

#[test]
fn process_affinity_and_small_ccds_are_respected() {
    let cores = smt_cores(16);
    let (ccd0, ccd1) = (0xffffu64, 0xffff_0000u64);
    let all = ccd0 | ccd1;
    assert_eq!(ccd_plan(&cores, all & !2, ccd0, CcdMode::Ccd), CcdPlan::Colocate { title: ccd0 & !2, offload: ccd1 });
    assert_eq!(ccd_plan(&cores, 0x7f_ffff, ccd0, CcdMode::Ccd), CcdPlan::None);
    assert_eq!(ccd_plan(&cores, ccd1, ccd0, CcdMode::Ccd), CcdPlan::None);
    assert_eq!(ccd_plan(&cores, ccd1 | 1, ccd0, CcdMode::Ccd), CcdPlan::None);

    let six = smt_cores(12);
    let all = 0xff_ffffu64;
    let x3d = [(96 * MIB, 0xfff), (32 * MIB, 0xff_f000)];
    let better = preferred(&six, &x3d, all);
    assert_eq!(ccd_plan(&six, all, better, CcdMode::Ccd), CcdPlan::Split { title: 0xfff, layer: 0xff_f000 });
    let equal = [(32 * MIB, 0xfff), (32 * MIB, 0xff_f000)];
    let better = preferred(&six, &equal, all);
    assert_eq!(better, all);
    assert_eq!(ccd_plan(&six, all, better, CcdMode::Ccd), CcdPlan::None);
}

#[test]
fn single_ccd_and_hybrid_hosts_are_left_alone() {
    let cores = smt_cores(8);
    let caches = [(96 * MIB, 0xffff)];
    assert_eq!(ccd_layout(&caches, 0xffff), "single-l3");
    assert_eq!(ccd_plan(&cores, 0xffff, preferred(&cores, &caches, 0xffff), CcdMode::Ccd), CcdPlan::None);
    assert_eq!(ccd_plan(&cores, 0xffff, preferred(&cores, &caches, 0xffff), CcdMode::Console), CcdPlan::None);

    let mut hybrid = smt_cores(8);
    hybrid.extend((16..32).map(|lp| (0u8, 1u64 << lp)));
    let all = 0xffff_ffffu64;
    let caches = [(36 * MIB, all)];
    assert_eq!(ccd_plan(&hybrid, all, preferred(&hybrid, &caches, all), CcdMode::Ccd), CcdPlan::None);
    assert_eq!(ccd_plan(&hybrid, all, preferred(&hybrid, &caches, all), CcdMode::Console), CcdPlan::None);
}

#[test]
fn only_a_hybrid_host_has_slower_processors_beside_the_frame_ones() {
    let hybrid = |efficient: usize| {
        let mut cores = smt_cores(8);
        cores.extend((16..16 + efficient).map(|lp| (0u8, 1u64 << lp)));
        cores
    };
    let all = 0xffff_ffffu64;
    assert_eq!(slower_beside(&hybrid(16), all, 0xffff), 0xffff_0000);
    assert_eq!(slower_beside(&hybrid(4), 0xf_ffff, 0xffff), 0xf_0000);
    assert_eq!(slower_beside(&hybrid(16), 0xff_ffff, 0xffff), 0xff_0000);
    assert_eq!(slower_beside(&hybrid(16), all, 0xff_ffff), 0xff00_0000);
    assert_eq!(slower_beside(&hybrid(2), all, 0xffff), 0);
    assert_eq!(slower_beside(&hybrid(16), 0xffff, 0xffff), 0);
    assert_eq!(slower_beside(&smt_cores(16), all, 0xffff), 0);
    assert_eq!(slower_beside(&[], all, 0xffff), 0);
}

#[test]
fn console_complexes_map_to_the_two_domains() {
    assert_eq!(side_of(FIRST_COMPLEX), Side::Sim);
    assert_eq!(side_of(SECOND_COMPLEX & CONSOLE_ALL), Side::Render);
    assert_eq!(side_of(1 << 8), Side::Render);
    assert_eq!(side_of(1 << 13), Side::Render);
    assert_eq!(side_of(1 << 7), Side::Sim);
    assert_eq!(side_of(0x0101), Side::Sim);
    assert_eq!(side_of(CONSOLE_ALL), Side::Sim);
    assert_eq!(side_of(0), Side::Sim);
    assert_eq!(side_of(0xffff_0000), Side::Sim);

    let sides = Sides { sim: 0xffff, render: 0xffff_0000 };
    assert_eq!(sides.cpus(side_of(0x3f00)), 0xffff_0000);
    assert_eq!(sides.cpus(side_of(0x0003)), 0xffff);
}

#[test]
fn previous_masks_name_the_complex_a_thread_runs_on() {
    let sides = Sides { sim: 0xffff, render: 0xffff_0000 };
    let workers: [u64; COMPLEX_WORKERS] = std::array::from_fn(|i| 3u64 << (i * 2));
    assert_eq!(sides.console_of(0xffff_0000, Some(&workers)), 0x3f00);
    assert_eq!(sides.console_of(0x0003_0000, Some(&workers)), 0x3f00);
    assert_eq!(sides.console_of(0x0c, Some(&workers)), FIRST_COMPLEX);
    assert_eq!(sides.console_of(0x0c, None), CONSOLE_ALL);
    assert_eq!(sides.console_of(0xffff, Some(&workers)), CONSOLE_ALL);
    assert_eq!(sides.console_of(0xffff_ffff, Some(&workers)), CONSOLE_ALL);
    assert_eq!(sides.console_of(0, Some(&workers)), CONSOLE_ALL);
}

#[test]
fn first_complex_workers_take_the_best_ranked_physical_cores() {
    let cores = smt_cores(16);
    let sim = 0xffffu64;
    let ranks: Vec<(u8, u8)> = (0u8..32).map(|lp| (lp, [3, 9, 5, 9, 1, 7, 2, 4][usize::from(lp / 2) % 8])).collect();
    let workers = worker_cores_of(&cores, &ranks, sim).expect("eight cores of two threads");
    assert_eq!(workers, [0xc, 0xc0, 0xc00, 0x30, 0xc000, 0x3, 0x3000, 0x300]);
    assert_eq!(rank_of(&ranks, workers[0]), 9);
    assert_eq!(workers.iter().fold(0, |all, core| all | core), sim);

    let flat: Vec<(u8, u8)> = (0u8..32).map(|lp| (lp, 0)).collect();
    let in_order = worker_cores_of(&cores, &flat, 0xffff_0000).expect("the other domain too");
    assert_eq!(in_order, std::array::from_fn(|i| 3u64 << (16 + i * 2)));
    assert_eq!(worker_cores_of(&cores, &[], sim), Some(std::array::from_fn(|i| 3u64 << (i * 2))));
}

#[test]
fn first_complex_workers_need_eight_whole_cores() {
    let six = smt_cores(12);
    assert_eq!(worker_cores_of(&six, &[], 0xfff), None);
    let cores = smt_cores(16);
    assert_eq!(worker_cores_of(&cores, &[], 0xffff & !2), None);
    let single: Vec<(u8, u64)> = (0..16).map(|lp| (1u8, 1u64 << lp)).collect();
    assert_eq!(worker_cores_of(&single, &[], 0xffff), None);
}

#[test]
fn a_worker_keeps_its_core_then_takes_a_free_one_then_a_left_one() {
    let owners = [11, 0, 12, 0, 13, 14, 15, 16];
    assert_eq!(worker_slot(&owners, 12, |_| true), Some(2));
    assert_eq!(worker_slot(&owners, 20, |_| true), Some(1));
    let full = [11, 12, 13, 14, 15, 16, 17, 18];
    assert_eq!(worker_slot(&full, 20, |at| at == 5), Some(5));
    assert_eq!(worker_slot(&full, 20, |_| false), None);
    assert_eq!(worker_slot(&full, 17, |_| false), Some(6));
}

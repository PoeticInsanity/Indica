// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{CcdMode, CcdPlan, better_of, ccd_layout, ccd_mode_of, ccd_plan};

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

    let mut hybrid = smt_cores(8);
    hybrid.extend((16..32).map(|lp| (0u8, 1u64 << lp)));
    let all = 0xffff_ffffu64;
    let caches = [(36 * MIB, all)];
    assert_eq!(ccd_plan(&hybrid, all, preferred(&hybrid, &caches, all), CcdMode::Ccd), CcdPlan::None);
}

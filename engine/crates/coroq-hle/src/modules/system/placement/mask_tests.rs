// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    BindPlan, CONSOLE_ALL, CONSOLE_PROCESSORS, Ideal, MaskOutcome, RankedCpuSet, console_to_host, cpu_set_ids,
    cpu_set_mask, host_to_console, ideal_of, nth_processor, placed_on,
};

fn sixteen_core_map() -> [u64; CONSOLE_PROCESSORS] {
    std::array::from_fn(|k| 3u64 << (k * 2))
}

#[test]
fn title_masks_are_translated_to_the_host_cores_of_the_map() {
    let map = sixteen_core_map();
    assert_eq!(placed_on(0x00ff, Some(&map)), MaskOutcome::Host(0xffff));
    assert_eq!(placed_on(0x3f00, Some(&map)), MaskOutcome::Host(0x0fff_0000));
    assert_eq!(placed_on(1 << 3, Some(&map)), MaskOutcome::Host(0xc0));
    assert_eq!(placed_on(CONSOLE_ALL, Some(&map)), MaskOutcome::Host(0x0fff_ffff));
    assert_eq!(placed_on(0, Some(&map)), MaskOutcome::AsItIs);
    assert_eq!(placed_on(1 << CONSOLE_PROCESSORS, Some(&map)), MaskOutcome::AsItIs);
    assert_eq!(placed_on(0xffff_ffff, Some(&map)), MaskOutcome::AsItIs);
    assert_eq!(placed_on(0x00ff, None), MaskOutcome::Dropped);
}

#[test]
fn previous_masks_come_back_in_console_processors() {
    let map = sixteen_core_map();
    for console in [1u64, 0x2, 0x00ff, 0x3f00, 0x1234, CONSOLE_ALL] {
        assert_eq!(host_to_console(console_to_host(console, &map), &map), console);
    }
    assert_eq!(host_to_console(0xffff_ffff, &map), CONSOLE_ALL);
    assert_eq!(host_to_console(0x7, &map), 0x1);
    assert_eq!(host_to_console(0x1, &map), 0x1);
    assert_eq!(host_to_console(0xf000_0000, &map), 0xf000_0000);
}

#[test]
fn nth_processor_wraps_inside_the_set() {
    assert_eq!(nth_processor(0xffff, 3), Some(3));
    assert_eq!(nth_processor(0xff_f000, 0), Some(12));
    assert_eq!(nth_processor(0xff_f000, 13), Some(13));
    assert_eq!(nth_processor(0xa0, 1), Some(7));
    assert_eq!(nth_processor(0xa0, 2), Some(5));
    assert_eq!(nth_processor(0, 4), None);
}

#[test]
fn ideal_processors_follow_the_plan() {
    let map = sixteen_core_map();
    let process = 0xffff_ffffu64;
    assert_eq!(ideal_of(5, true, Some(&map), BindPlan::None, process), Ideal::Host(10));
    assert_eq!(ideal_of(13, true, Some(&map), BindPlan::None, process), Ideal::Host(26));
    assert_eq!(ideal_of(5, true, None, BindPlan::None, process), Ideal::Kept);
    assert_eq!(ideal_of(14, true, Some(&map), BindPlan::None, process), Ideal::AsItIs);
    assert_eq!(ideal_of(64, false, None, BindPlan::Hard(0xffff), process), Ideal::AsItIs);

    let console = BindPlan::Split { title: 0xffff, layer: 0xffff_0000, console: true };
    assert_eq!(ideal_of(3, false, None, console, process), Ideal::Host(3));
    assert_eq!(ideal_of(8, false, None, console, process), Ideal::Host(16));
    assert_eq!(ideal_of(13, false, None, console, process), Ideal::Host(21));

    let split = BindPlan::Split { title: 0xfff, layer: 0xff_f000, console: false };
    assert_eq!(ideal_of(13, false, None, split, process), Ideal::Host(1));
    assert_eq!(ideal_of(13, false, None, BindPlan::Hard(0xffff), process), Ideal::Host(13));
    assert_eq!(ideal_of(5, false, None, BindPlan::NoLpe(0xff00), process), Ideal::Host(13));
    assert_eq!(ideal_of(12, false, None, BindPlan::None, 0xfff), Ideal::Host(0));
    assert_eq!(ideal_of(7, false, None, BindPlan::None, 0xffff), Ideal::Host(7));
    assert_eq!(ideal_of(7, false, None, BindPlan::None, 0), Ideal::Kept);
}

#[test]
fn cpu_sets_are_read_and_given_by_processor() {
    let sets: Vec<RankedCpuSet> = (0u8..32).map(|lp| RankedCpuSet { id: 0x100 + u32::from(lp), processor: lp, rank: 0 }).collect();
    assert_eq!(cpu_set_mask(&sets, &[0x100, 0x101, 0x107]), Some(0x83));
    assert_eq!(cpu_set_mask(&sets, &[0x100, 0x999]), None);
    assert_eq!(cpu_set_mask(&sets, &[]), Some(0));
    assert_eq!(cpu_set_ids(&sets, 0xc0), vec![0x106, 0x107]);
    assert!(cpu_set_ids(&sets, 0).is_empty());
}

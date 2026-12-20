// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{AudioCores, AudioMasks, PlacementMode, audio_masks_of, opt_in, primary_threads};

fn cores(physical: usize, smt: bool, efficient: usize) -> (Vec<(u8, u64)>, u64) {
    let width = if smt { 2 } else { 1 };
    let mut cores: Vec<(u8, u64)> = (0..physical).map(|i| (1, ((1u64 << width) - 1) << (width * i))).collect();
    cores.extend((0..efficient).map(|i| (0, 1u64 << (width * physical + i))));
    (cores, (1u64 << (width * physical + efficient)) - 1)
}

#[test]
fn audio_cores_parse_defaults_to_fast_and_refuses_other_words() {
    for value in [None, Some(""), Some("fast"), Some(" FAST ")] {
        assert_eq!(AudioCores::parse(value), Some(AudioCores::Fast));
    }
    assert_eq!(AudioCores::parse(Some(" primary ")), Some(AudioCores::Primary));
    assert_eq!(AudioCores::parse(Some("all")), Some(AudioCores::All));
    assert_eq!(AudioCores::parse(Some("every")), None);
}

#[test]
fn primary_narrows_title_threads_unless_the_title_places_them() {
    assert!(AudioCores::Primary.overrides_title(PlacementMode::Fast));
    assert!(AudioCores::Primary.overrides_title(PlacementMode::Free));
    assert!(!AudioCores::Primary.overrides_title(PlacementMode::Title));
    assert!(!AudioCores::Fast.overrides_title(PlacementMode::Fast));
    assert!(!AudioCores::All.overrides_title(PlacementMode::Fast));
}

#[test]
fn mmcss_is_opt_in() {
    for value in [None, Some("0"), Some("off"), Some(""), Some("2")] {
        assert!(!opt_in(value));
    }
    for value in [" 1 ", "ON", "true"] {
        assert!(opt_in(Some(value)));
    }
}

#[test]
fn six_cores_with_smt_unbound_count_six_cores_and_twelve_threads() {
    let (cores, allowed) = cores(6, true, 0);
    let masks = audio_masks_of(&cores, allowed, None, Some(allowed), 12);
    assert_eq!(masks, AudioMasks { primary: Some(0x555), physical: 6, frame: 12 });
}

#[test]
fn hybrid_bound_to_its_performance_cores_counts_only_them() {
    let (cores, allowed) = cores(8, true, 16);
    let masks = audio_masks_of(&cores, allowed, Some(0xffff), None, 32);
    assert_eq!(masks, AudioMasks { primary: Some(0x5555), physical: 8, frame: 16 });
}

#[test]
fn hybrid_left_free_takes_its_better_cores_for_the_region() {
    let (cores, allowed) = cores(6, true, 8);
    let masks = audio_masks_of(&cores, allowed, None, Some(0xfff), 20);
    assert_eq!(masks, AudioMasks { primary: Some(0x555), physical: 6, frame: 20 });
}

#[test]
fn cores_without_smt_have_no_narrower_primary_set() {
    let (cores, allowed) = cores(8, false, 0);
    let masks = audio_masks_of(&cores, allowed, None, Some(allowed), 8);
    assert_eq!(masks, AudioMasks { primary: None, physical: 8, frame: 8 });
}

#[test]
fn unknown_cores_assume_two_threads_per_core() {
    let masks = audio_masks_of(&[], u64::MAX, None, None, 16);
    assert_eq!(masks, AudioMasks { primary: None, physical: 8, frame: 16 });
    assert_eq!(audio_masks_of(&[], u64::MAX, None, None, 1).physical, 1);
}

#[test]
fn primary_threads_take_the_lowest_allowed_sibling() {
    let (cores, _) = cores(4, true, 0);
    assert_eq!(primary_threads(&cores, 0xff), 0x55);
    assert_eq!(primary_threads(&cores, 0xfa), 0x5a);
}

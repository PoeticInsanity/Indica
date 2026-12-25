// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, PoisonError};

use super::cpu_bound::Load;
use super::{API, Api, Calls, LatencyResult, Marker, Mode, SleepMode, UNSET, begin_tick, frame_load, frame_presented, tick_end};
use crate::presentation::framegen::dlssfg::generated_by_swap_chain as generate;
use crate::presentation::low_latency;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, in_a_process_with, is_the_child};

const LIMIT_US: u64 = 16_667;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Told {
    Mode { low_latency: bool, boost: bool },
    Sleep,
}

static TOLD: Mutex<Vec<Told>> = Mutex::new(Vec::new());

fn note(told: Told) -> i32 {
    TOLD.lock().unwrap_or_else(PoisonError::into_inner).push(told);
    0
}

unsafe extern "C" fn set_mode(_: *mut c_void, mode: *mut SleepMode) -> i32 {
    let mode = unsafe { &*mode };
    note(Told::Mode { low_latency: mode.low_latency != 0, boost: mode.boost != 0 })
}

unsafe extern "C" fn sleep(_: *mut c_void) -> i32 {
    note(Told::Sleep)
}

unsafe extern "C" fn mark(_: *mut c_void, _: *mut Marker) -> i32 {
    0
}

unsafe extern "C" fn no_report(_: *mut c_void, _: *mut LatencyResult) -> i32 {
    -1
}

#[derive(Debug, PartialEq, Eq)]
struct Played {
    modes: Vec<(bool, bool)>,
    slept_last: bool,
    ours: bool,
    named: Option<&'static str>,
}

fn play(images: u32, load: Load) -> Played {
    play_with(images, || frame_load(load))
}

fn play_with(images: u32, present: impl Fn()) -> Played {
    TOLD.lock().unwrap_or_else(PoisonError::into_inner).clear();
    let mut slept_last = false;
    for _ in 0..images {
        let before = TOLD.lock().unwrap_or_else(PoisonError::into_inner).len();
        begin_tick();
        slept_last = TOLD.lock().unwrap_or_else(PoisonError::into_inner)[before..].contains(&Told::Sleep);
        tick_end();
        present();
    }
    let told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    let modes = told.iter().filter_map(|told| if let Told::Mode { low_latency, boost } = told { Some((*low_latency, *boost)) } else { None });
    Played {
        modes: modes.collect(),
        slept_last,
        ours: low_latency::own_at_work(),
        named: low_latency::in_use().map(low_latency::InUse::name),
    }
}

#[test]
fn the_driver_sleeps_where_a_limit_holds_the_images_and_leaves_the_rest_to_the_engine() {
    if !is_the_child() {
        in_a_process_of_its_own(
            module_path!(),
            "the_driver_sleeps_where_a_limit_holds_the_images_and_leaves_the_rest_to_the_engine",
            false,
        );
        return;
    }
    unsafe {
        std::env::set_var("COROQ_VENDOR_AS", "nvidia");
        std::env::set_var("COROQ_OVERLAY_ADAPTER", "0");
    }
    assert_eq!(super::LAST_SLEEP_MODE.load(Relaxed), UNSET);
    let calls = Calls::Nvapi { set_sleep_mode: set_mode, sleep, marker: mark, latency: Some(no_report) };
    assert!(API.set(Ok(Api { device: 0, calls })).is_ok());
    let free = Load { frame_us: 20_000, capped: true, slept_us: 5_000, present_us: 300, ..Load::default() };
    let at_the_limit = Load { frame_us: LIMIT_US, limit_us: LIMIT_US, paced_us: 5_000, ..free };
    let engine_s = |modes: &[(bool, bool)]| Played { modes: modes.to_vec(), slept_last: false, ours: true, named: Some("Indica") };
    let driver_s = |modes: &[(bool, bool)], named| Played { modes: modes.to_vec(), slept_last: true, ours: false, named: Some(named) };

    low_latency::set_level(Mode::On);
    assert_eq!(play(20, free), driver_s(&[(true, false)], "Reflex"), "the first images");
    assert_eq!(play(60, free), engine_s(&[(false, false)]), "no limit");
    assert_eq!(play(400, at_the_limit), driver_s(&[(true, false)], "Reflex"), "a limit holds the images");
    assert_eq!(play(400, free), engine_s(&[(false, false)]), "the limit lets go");

    low_latency::set_level(Mode::Boost);
    assert_eq!(play(400, free), engine_s(&[(true, true), (false, true)]), "Boost keeps the card's clocks up");
    assert_eq!(play(400, at_the_limit), driver_s(&[(true, true)], "Reflex Boost"));

    generate(1);
    assert_eq!(play(400, free), engine_s(&[(false, true)]), "generated frames change nothing to it");
    let the_driver_kept_it = Load { frame_us: 30_480, slept_us: 18_400, gpu_wait_us: 9_000, present_us: 0, ..free };
    assert_eq!(play(4_800, the_driver_kept_it), engine_s(&[]), "and nothing gives the driver's sleep back");
    let both = play(400, at_the_limit);
    assert_eq!((both.slept_last, both.ours, both.named), (true, true, Some("Indica")), "a limit holds them");
    generate(0);

    low_latency::set_level(Mode::Off);
    let off = play(100, free);
    assert_eq!(off, Played { modes: vec![(false, false)], slept_last: false, ours: false, named: None }, "Off is off");
    generate(1);
    let held_on = play(400, free);
    assert_eq!((held_on.slept_last, held_on.ours), (false, true), "generated frames hold it on");
    assert_eq!(held_on.named, Some("Indica"));
}

#[test]
fn with_the_former_rule_the_driver_sleeps_as_long_as_frames_are_generated() {
    if !is_the_child() {
        in_a_process_of_its_own(
            module_path!(),
            "with_the_former_rule_the_driver_sleeps_as_long_as_frames_are_generated",
            false,
        );
        return;
    }
    unsafe {
        std::env::set_var("COROQ_VENDOR_AS", "nvidia");
        std::env::set_var("COROQ_OVERLAY_ADAPTER", "0");
        std::env::set_var("COROQ_FG_WAIT_ALONE", "0");
    }
    let calls = Calls::Nvapi { set_sleep_mode: set_mode, sleep, marker: mark, latency: Some(no_report) };
    assert!(API.set(Ok(Api { device: 0, calls })).is_ok());
    low_latency::set_level(Mode::On);
    generate(1);
    let with_frames = play(400, Load { frame_us: 30_480, capped: true, slept_us: 18_400, ..Load::default() });
    assert!(with_frames.slept_last && with_frames.ours, "{with_frames:?}");
    assert_eq!(with_frames.named, Some("Indica"));
    generate(0);
    let without = play(400, Load { frame_us: 20_000, capped: true, ..Load::default() });
    assert!(!without.slept_last, "none is generated any more");
}

fn a_loading_screen_then_the_world() -> [(bool, bool); 6] {
    unsafe {
        std::env::set_var("COROQ_VENDOR_AS", "nvidia");
        std::env::set_var("COROQ_OVERLAY_ADAPTER", "0");
    }
    let calls = Calls::Nvapi { set_sleep_mode: set_mode, sleep, marker: mark, latency: Some(no_report) };
    assert!(API.set(Ok(Api { device: 0, calls })).is_ok());
    low_latency::set_level(Mode::On);
    let presents = |images, waiting: u32| {
        let played = play_with(images, || {
            super::note_queued(1 + waiting);
            super::note_present(531);
            super::note_paced(if waiting > 0 { 7_460 } else { 0 });
            frame_presented(if waiting > 0 { 8_333 } else { 15_600 });
        });
        (played.slept_last, played.ours)
    };
    assert_eq!(presents(60, 0), ENGINE_S, "the first images of the loading screen");
    let loading = presents(440, 3);
    crate::diag::capture::world_drawn_for_test();
    [loading, presents(60, 0), presents(540, 0), presents(100, 3), presents(500, 0), presents(200, 0)]
}

const ENGINE_S: (bool, bool) = (false, true);
const DRIVER_S: (bool, bool) = (true, false);

#[test]
fn what_a_loading_screen_says_of_the_screen_does_not_hold_for_the_world() {
    if !is_the_child() {
        in_a_process_of_its_own(module_path!(), "what_a_loading_screen_says_of_the_screen_does_not_hold_for_the_world", false);
        return;
    }
    let [loading, world, after, held, still, again] = a_loading_screen_then_the_world();
    assert_eq!(loading, DRIVER_S, "three images of the loading screen wait for the screen");
    assert_eq!(world, ENGINE_S, "the first images of the world leave the sleep");
    assert_eq!(after, ENGINE_S);
    assert_eq!(held, DRIVER_S, "three images of the world wait for the screen");
    assert_eq!(still, DRIVER_S);
    assert_eq!(again, ENGINE_S, "600 images later it is left again");
}

#[test]
fn with_the_former_rule_the_world_keeps_the_sleep_a_loading_screen_brought_back() {
    if !is_the_child() {
        in_a_process_with(
            module_path!(),
            "with_the_former_rule_the_world_keeps_the_sleep_a_loading_screen_brought_back",
            false,
            &[("COROQ_REFLEX_SCREEN_AGAIN", "0")],
        );
        return;
    }
    assert_eq!(a_loading_screen_then_the_world(), [DRIVER_S; 6]);
}

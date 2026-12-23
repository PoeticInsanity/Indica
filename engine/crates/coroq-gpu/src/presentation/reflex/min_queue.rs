// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static REFUSED: AtomicBool = AtomicBool::new(false);

fn on_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_by(std::env::var("COROQ_REFLEX_MIN_QUEUE").ok().as_deref());
        if on {
            tracing::info!(
                "Reflex: the driver's sleep is asked to count every list of an image, not only its first \
                 (COROQ_REFLEX_MIN_QUEUE=1)"
            );
        }
        on
    })
}

pub(super) fn give(low_latency: bool, mode: impl Fn(bool) -> i32) -> i32 {
    given(low_latency && on(), &REFUSED, mode)
}

fn given(wanted: bool, refused: &AtomicBool, mode: impl Fn(bool) -> i32) -> i32 {
    if !wanted || refused.load(Relaxed) {
        return mode(false);
    }
    let status = mode(true);
    if status == 0 {
        return 0;
    }
    let plain = mode(false);
    if plain == 0 && !refused.swap(true, Relaxed) {
        tracing::warn!(
            status,
            "Reflex: this driver does not take a sleep that counts every list of an image; it counts the first alone, as \
             without COROQ_REFLEX_MIN_QUEUE"
        );
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::super::{Api, Calls, LatencyResult, Marker, SleepMode, give_mode};
    use super::*;
    use std::cell::RefCell;
    use std::ffi::c_void;

    thread_local! {
        static ASKED: RefCell<Vec<(u8, u8, u8, u8)>> = const { RefCell::new(Vec::new()) };
    }

    fn noted(mode: *mut SleepMode) -> u8 {
        let mode = unsafe { &*mode };
        ASKED.with_borrow_mut(|a| a.push((mode.low_latency, mode.boost, mode.use_markers, mode.use_min_queue_time)));
        mode.use_min_queue_time
    }

    unsafe extern "C" fn takes_all(_: *mut c_void, mode: *mut SleepMode) -> i32 {
        noted(mode);
        0
    }

    unsafe extern "C" fn takes_the_old_ones(_: *mut c_void, mode: *mut SleepMode) -> i32 {
        if noted(mode) == 0 { 0 } else { -5 }
    }

    unsafe extern "C" fn takes_none(_: *mut c_void, mode: *mut SleepMode) -> i32 {
        noted(mode);
        -1
    }

    unsafe extern "C" fn sleep(_: *mut c_void) -> i32 {
        0
    }

    unsafe extern "C" fn marker(_: *mut c_void, _: *mut Marker) -> i32 {
        0
    }

    unsafe extern "C" fn latency(_: *mut c_void, _: *mut LatencyResult) -> i32 {
        0
    }

    fn api(set_sleep_mode: unsafe extern "C" fn(*mut c_void, *mut SleepMode) -> i32) -> Api {
        Api { device: 0, calls: Calls::Nvapi { set_sleep_mode, sleep, marker, latency: Some(latency) } }
    }

    fn asked() -> Vec<(u8, u8, u8, u8)> {
        ASKED.take()
    }

    #[test]
    fn only_a_one_asks_for_every_list() {
        assert!(on_by(Some("1")) && on_by(Some(" 1 ")));
        assert!([None, Some(""), Some("0"), Some("on"), Some("2")].iter().all(|v| !on_by(*v)));
    }

    #[test]
    fn the_driver_is_told_to_count_every_list_only_when_asked() {
        let (api, refused) = (api(takes_all), AtomicBool::new(false));
        assert_eq!(given(false, &refused, |every| give_mode(&api, true, false, every)), 0);
        assert_eq!(asked(), [(1, 0, 1, 0)]);
        assert_eq!(given(true, &refused, |every| give_mode(&api, true, true, every)), 0);
        assert_eq!(asked(), [(1, 1, 1, 1)]);
        assert!(!refused.load(Relaxed));
    }

    #[test]
    fn a_driver_that_does_not_know_it_keeps_its_former_sleep() {
        let (api, refused) = (api(takes_the_old_ones), AtomicBool::new(false));
        let mode = |every| give_mode(&api, true, false, every);
        assert_eq!(given(true, &refused, mode), 0);
        assert_eq!(asked(), [(1, 0, 1, 1), (1, 0, 1, 0)]);
        assert!(refused.load(Relaxed));
        assert_eq!(given(true, &refused, mode), 0);
        assert_eq!(asked(), [(1, 0, 1, 0)]);
    }

    #[test]
    fn a_driver_that_refuses_every_mode_is_asked_again_later() {
        let (api, refused) = (api(takes_none), AtomicBool::new(false));
        assert_eq!(given(true, &refused, |every| give_mode(&api, true, false, every)), -1);
        assert_eq!(asked().len(), 2);
        assert!(!refused.load(Relaxed));
    }
}

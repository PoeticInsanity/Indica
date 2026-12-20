// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::LazyLock;
use windows_sys::Win32::Foundation::{GetLastError, SetLastError, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer,
    WaitForSingleObject,
};

const TIMER_ACCESS: u32 = 0x0010_0002;

pub(super) static AUDIO_PACER: LazyLock<bool> =
    LazyLock::new(|| audio_pacer_on(std::env::var("COROQ_AUDIO_PACER_HIRES").ok().as_deref()));

pub(super) static SHORT_SLEEPS: LazyLock<bool> =
    LazyLock::new(|| short_sleeps_on(std::env::var("COROQ_SHORT_SLEEP_HIRES").ok().as_deref()));

fn audio_pacer_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn short_sleeps_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
}

fn audio_pacer_sleep(place: usize, ms: u32) -> bool {
    matches!(place, 0x1e9_51bb | 0x43a_e2ad) && (1..=10).contains(&ms)
}

fn short_sleep(ms: u32) -> bool {
    (1..=2).contains(&ms)
}

pub(super) fn wanted(place: usize, ms: u32) -> bool {
    (audio_pacer_sleep(place, ms) && *AUDIO_PACER) || (short_sleep(ms) && *SHORT_SLEEPS)
}

struct Timer(OwnedHandle);

impl Timer {
    fn open() -> Option<Timer> {
        if !*AUDIO_PACER && !*SHORT_SLEEPS {
            return None;
        }
        let timer = unsafe {
            CreateWaitableTimerExW(
                std::ptr::null(),
                std::ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ACCESS,
            )
        };
        (!timer.is_null()).then(|| Timer(unsafe { OwnedHandle::from_raw_handle(timer) }))
    }

    fn wait(&self, ms: u32) -> bool {
        let due = -i64::from(ms) * 10_000;
        let timer = self.0.as_raw_handle();
        unsafe {
            SetWaitableTimer(timer, &due, 0, None, std::ptr::null(), 0) != 0
                && WaitForSingleObject(timer, INFINITE) == WAIT_OBJECT_0
        }
    }
}

thread_local! {
    static TIMER: Option<Timer> = Timer::open();
}

pub(super) fn sleep(ms: u32) -> bool {
    let error = unsafe { GetLastError() };
    let waited = TIMER
        .try_with(|timer| timer.as_ref().is_some_and(|timer| timer.wait(ms)))
        .unwrap_or(false);
    unsafe { SetLastError(error) };
    waited
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_short_audio_pacer_calls_take_the_precise_wait() {
        for place in [0x1e9_51bb, 0x43a_e2ad] {
            assert!(audio_pacer_sleep(place, 1));
            assert!(audio_pacer_sleep(place, 10));
            assert!(!audio_pacer_sleep(place, 0));
            assert!(!audio_pacer_sleep(place, 11));
            assert!(!audio_pacer_sleep(place, u32::MAX));
            assert!(!audio_pacer_sleep(place + 1, 1));
        }
        assert!(!audio_pacer_sleep(0x43c_4140, 4));
    }

    #[test]
    fn audio_pacer_is_on_unless_zero_and_short_sleeps_are_opt_in() {
        assert!(audio_pacer_on(None));
        assert!(audio_pacer_on(Some("1")));
        assert!(!audio_pacer_on(Some(" 0 ")));
        for off in [None, Some(""), Some("0"), Some("off"), Some("false"), Some("typo")] {
            assert!(!short_sleeps_on(off), "{off:?}");
        }
        for on in ["1", " true ", "ON", "yes"] {
            assert!(short_sleeps_on(Some(on)), "{on}");
        }
        assert!(short_sleep(1));
        assert!(short_sleep(2));
        for ms in [0, 3, 10, 16, u32::MAX] {
            assert!(!short_sleep(ms), "{ms}");
        }
    }

    #[test]
    fn the_precise_sleep_keeps_the_last_error() {
        std::thread::spawn(|| {
            for error in [123, 456] {
                unsafe { SetLastError(error) };
                let _ = sleep(1);
                assert_eq!(unsafe { GetLastError() }, error);
            }
        })
        .join()
        .unwrap();
    }
}

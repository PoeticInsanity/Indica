// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::core::Interface;

use super::{make_version, nvapi};
use crate::host::{Host, vendor_profile};

const SWITCH: &str = "COROQ_DRIVER_VSYNC";
const EVERY: Duration = Duration::from_secs(2);
const MOST_LINES: u32 = 24;

#[repr(C)]
struct SleepStatus {
    version: u32,
    low_latency: u8,
    variable_refresh: u8,
    vsync_forced: u8,
    sleep_us: u32,
    sleeps: u8,
    flipped_alone: u8,
    multiplier: u8,
    paces_generation: u8,
    generation_target_us: u32,
    reserved: [u8; 114],
}

const _: () = assert!(size_of::<SleepStatus>() == 136);
const _: () = assert!(offset_of!(SleepStatus, sleep_us) == 8 && offset_of!(SleepStatus, generation_target_us) == 16);

type Ask = unsafe extern "C" fn(*mut c_void, *mut SleepStatus) -> i32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Said {
    low_latency: bool,
    variable_refresh: bool,
    vsync_forced: bool,
    flipped_alone: bool,
    multiplier: u8,
    sleep_us: u32,
}

impl Said {
    fn same_but_for_the_sleep(self, other: Said) -> bool {
        Said { sleep_us: other.sleep_us, ..self } == other
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Forced {
    Fixed,
    Follows,
}

fn ask(ask: Ask, device: *mut c_void) -> Result<Said, i32> {
    let mut status = SleepStatus {
        version: make_version::<SleepStatus>(),
        low_latency: 0,
        variable_refresh: 0,
        vsync_forced: 0,
        sleep_us: 0,
        sleeps: 0,
        flipped_alone: 0,
        multiplier: 0,
        paces_generation: 0,
        generation_target_us: 0,
        reserved: [0; 114],
    };
    match unsafe { ask(device, &mut status) } {
        0 => Ok(Said {
            low_latency: status.low_latency != 0,
            variable_refresh: status.variable_refresh != 0,
            vsync_forced: status.vsync_forced != 0,
            flipped_alone: status.flipped_alone != 0,
            multiplier: status.multiplier,
            sleep_us: status.sleep_us,
        }),
        status => Err(status),
    }
}

fn function() -> Option<Ask> {
    static FUNCTION: OnceLock<Option<Ask>> = OnceLock::new();
    *FUNCTION.get_or_init(|| {
        if std::env::var(SWITCH).is_ok_and(|v| v.trim() == "0") {
            tracing::info!("screen: the driver is not asked whether its settings force vertical sync ({SWITCH}=0)");
            return None;
        }
        if vendor_profile::vendor() != vendor_profile::NVIDIA {
            return None;
        }
        let found = nvapi::interface().and_then(|query| {
            nvapi::initialize(query)?;
            nvapi::function(query, 0xAEF9_6CA1, "NvAPI_D3D_GetSleepStatus")
        });
        match found {
            Ok(address) => Some(unsafe { std::mem::transmute::<*mut c_void, Ask>(address) }),
            Err(why) => {
                tracing::info!("screen: the driver cannot say whether its settings force vertical sync ({SWITCH}): {why}");
                None
            }
        }
    })
}

#[derive(Default)]
struct Asked {
    at: Option<Instant>,
    last: Option<Result<Said, i32>>,
    lines: u32,
}

impl Asked {
    const fn new() -> Asked {
        Asked { at: None, last: None, lines: 0 }
    }

    fn due(&self, now: Instant) -> bool {
        self.at.is_none_or(|at| now.saturating_duration_since(at) >= EVERY)
    }

    fn answered(&mut self, now: Instant, answer: Result<Said, i32>) -> bool {
        self.at = Some(now);
        let news = match (self.last, answer) {
            (Some(Ok(before)), Ok(said)) => !said.same_but_for_the_sleep(before),
            (before, answer) => before != Some(answer),
        };
        self.last = Some(answer);
        let say = news && self.lines < MOST_LINES;
        self.lines += u32::from(say);
        say
    }

    fn forced(&self) -> Option<Forced> {
        let said = self.last?.ok().filter(|said| said.vsync_forced)?;
        Some(if said.variable_refresh { Forced::Follows } else { Forced::Fixed })
    }
}

static ASKED: Mutex<Asked> = Mutex::new(Asked::new());

pub(crate) fn follows_the_game() -> bool {
    let asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    matches!(asked.last, Some(Ok(Said { variable_refresh: true, .. })))
}

pub(crate) fn forced(host: &Host) -> Option<Forced> {
    let call = function()?;
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    if asked.due(now) {
        let answer = ask(call, host.device.as_raw());
        let took = now.elapsed();
        if asked.answered(now, answer) {
            say(answer, took);
        }
    }
    asked.forced()
}

fn say(answer: Result<Said, i32>, took: Duration) {
    let took_us = took.as_micros() as u64;
    match answer {
        Ok(Said { low_latency, variable_refresh, vsync_forced, flipped_alone, multiplier, sleep_us }) => tracing::info!(
            vsync_forced,
            variable_refresh,
            flipped_alone,
            low_latency,
            multiplier,
            sleep_us,
            took_us,
            "screen: what NVIDIA's driver says of it (NvAPI_D3D_GetSleepStatus): {}, {}. While frames are generated and the driver \
             forces vertical sync, they are held just under what the screen can show ({SWITCH}, COROQ_FG_SYNC_LIMIT)",
            if vsync_forced { "its settings force vertical sync" } else { "its settings do not force vertical sync" },
            if variable_refresh { "the screen's refresh follows the game" } else { "the screen's refresh is not known to follow the game" }
        ),
        Err(status) => tracing::info!(
            status,
            took_us,
            "screen: the driver does not say whether its settings force vertical sync (NvAPI_D3D_GetSleepStatus, {SWITCH})"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Said = Said {
        low_latency: true,
        variable_refresh: true,
        vsync_forced: false,
        flipped_alone: true,
        multiplier: 3,
        sleep_us: 1_200,
    };

    unsafe extern "C" fn driver(device: *mut c_void, status: *mut SleepStatus) -> i32 {
        let status = unsafe { &mut *status };
        assert_eq!(status.version, 136 | 1 << 16);
        assert!(status.reserved.iter().all(|&byte| byte == 0));
        if device.is_null() {
            return -5;
        }
        let bytes = unsafe { std::slice::from_raw_parts_mut(std::ptr::from_mut(status).cast::<u8>(), 136) };
        bytes[4..7].copy_from_slice(&[1, 1, device as usize as u8 - 1]);
        bytes[8..12].copy_from_slice(&1_200u32.to_le_bytes());
        bytes[12..16].copy_from_slice(&[1, 1, 3, 0]);
        0
    }

    #[test]
    fn the_driver_s_words_are_read_where_it_writes_them() {
        assert_eq!(ask(driver, 1 as *mut c_void), Ok(FREE));
        assert_eq!(ask(driver, 2 as *mut c_void), Ok(Said { vsync_forced: true, ..FREE }));
        assert_eq!(ask(driver, std::ptr::null_mut()), Err(-5));
    }

    #[test]
    fn the_screen_holds_the_pictures_only_where_the_driver_forces_vertical_sync() {
        let after = |answer| {
            let mut asked = Asked::new();
            asked.answered(Instant::now(), answer);
            asked.forced()
        };
        assert_eq!(Asked::new().forced(), None);
        assert_eq!(after(Ok(FREE)), None);
        assert_eq!(after(Err(-5)), None);
        assert_eq!(after(Ok(Said { vsync_forced: true, ..FREE })), Some(Forced::Follows));
        assert_eq!(after(Ok(Said { vsync_forced: true, variable_refresh: false, ..FREE })), Some(Forced::Fixed));
    }

    #[test]
    fn the_driver_is_asked_every_two_seconds_and_only_its_news_are_said() {
        let start = Instant::now();
        let mut asked = Asked::new();
        assert!(asked.due(start));
        assert!(asked.answered(start, Ok(FREE)));
        assert!(!asked.due(start + EVERY / 2) && asked.due(start + EVERY));
        assert!(!asked.answered(start, Ok(Said { sleep_us: 9, ..FREE })), "its sleep changes all the time");
        assert!(asked.answered(start, Ok(Said { variable_refresh: false, ..FREE })));
        assert!(asked.answered(start, Err(-1)));
        assert!(!asked.answered(start, Err(-1)));
        let said = (0..100).filter(|n| asked.answered(start, Ok(Said { multiplier: n % 2, ..FREE }))).count() as u32;
        assert_eq!(said, MOST_LINES - 3);
    }
}

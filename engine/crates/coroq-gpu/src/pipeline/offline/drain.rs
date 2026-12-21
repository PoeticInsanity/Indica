// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED, D3D12_MEASUREMENTS_ACTION_COMMIT_RESULTS, ID3D12Device6,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Interface;

pub(super) const SWITCH: &str = "COROQ_PREP_DRAIN_DRIVER";
const DEFAULT_S: u64 = 300;

pub(super) fn limit_of(value: Option<&str>) -> Option<Duration> {
    match value.map(str::trim) {
        None | Some("") => Some(Duration::from_secs(DEFAULT_S)),
        Some("0") => None,
        Some(v) => v.parse::<u64>().ok().filter(|&s| s > 0).map(Duration::from_secs).or(Some(Duration::from_secs(DEFAULT_S))),
    }
}

pub(super) enum Drained {
    Done(Duration, Duration),
    Idle(Duration),
    Left(Duration),
    Refused(String),
}

const STEP_MS: u32 = 1000;
const IDLE_STEPS: u32 = 3;

pub(super) fn idle_long_enough(quiet_steps: u32) -> bool {
    quiet_steps >= IDLE_STEPS
}

pub(super) fn drain(limit: Duration) -> Drained {
    let Some(host) = crate::host::host() else {
        return Drained::Refused("no host device".to_owned());
    };
    let device = match host.device.cast::<ID3D12Device6>() {
        Ok(d) => d,
        Err(_) => return Drained::Refused("the device has no ID3D12Device6".to_owned()),
    };
    let event = match unsafe { CreateEventW(None, true, false, None) } {
        Ok(e) => e,
        Err(e) => return Drained::Refused(format!("no event ({e})")),
    };
    let began = Instant::now();
    let asked = unsafe {
        device.SetBackgroundProcessingMode(
            D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED,
            D3D12_MEASUREMENTS_ACTION_COMMIT_RESULTS,
            Some(event),
            None,
        )
    };
    let result = match asked {
        Err(e) => Drained::Refused(format!("{:#010x}", e.code().0 as u32)),
        Ok(()) => {
            let mut busy = crate::host::background_threads::busy_ticks();
            let mut quiet = 0u32;
            let mut signalled = None;
            loop {
                if signalled.is_none() {
                    if unsafe { WaitForSingleObject(event, STEP_MS) } == WAIT_OBJECT_0 {
                        signalled = Some(began.elapsed());
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(u64::from(STEP_MS)));
                }
                let now = crate::host::background_threads::busy_ticks();
                quiet = if now > busy { 0 } else { quiet + 1 };
                busy = now;
                if idle_long_enough(quiet) {
                    break match signalled {
                        Some(at) => Drained::Done(at, began.elapsed()),
                        None => Drained::Idle(began.elapsed()),
                    };
                }
                if began.elapsed() >= limit {
                    break Drained::Left(began.elapsed());
                }
            }
        }
    };
    unsafe {
        let _ = CloseHandle(event);
    }
    result
}

pub(super) fn words(d: &Drained) -> String {
    match d {
        Drained::Done(said, took) => format!(
            "its background compiles said finished after {:.1} s, its background threads idle for {IDLE_STEPS} s \
             after {:.1} s",
            said.as_secs_f64(),
            took.as_secs_f64()
        ),
        Drained::Idle(took) => {
            format!("its background threads idle for {IDLE_STEPS} s after {:.1} s, taken as done", took.as_secs_f64())
        }
        Drained::Left(took) => format!("its background compiles still running after {:.0} s, left to it", took.as_secs_f64()),
        Drained::Refused(why) => format!("not asked ({why})"),
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_S, idle_long_enough, limit_of};
    use std::time::Duration;

    #[test]
    fn three_quiet_seconds_end_the_wait() {
        assert!(!idle_long_enough(2));
        assert!(idle_long_enough(3));
    }

    #[test]
    fn the_wait_is_five_minutes_unless_asked() {
        assert_eq!(limit_of(None), Some(Duration::from_secs(DEFAULT_S)));
        assert_eq!(limit_of(Some("0")), None);
        assert_eq!(limit_of(Some(" 60 ")), Some(Duration::from_secs(60)));
        assert_eq!(limit_of(Some("x")), Some(Duration::from_secs(DEFAULT_S)));
    }
}

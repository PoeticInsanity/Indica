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
    Stopped(Duration),
    Refused(String),
}

pub(super) struct Told {
    drained: Drained,
    before: Duration,
    during: Duration,
    at_most: Option<Duration>,
}

fn time_of(ticks: u64) -> Duration {
    Duration::from_nanos(ticks.saturating_mul(100))
}

const AT_ONCE: u32 = 2;

fn limit_after(limit: Duration, before: Duration, beside: bool) -> Option<Duration> {
    beside.then(|| limit.saturating_sub(before / AT_ONCE)).filter(|&left| left < limit)
}

const STEP_MS: u32 = 1000;
const LOOK_MS: u32 = 100;
const IDLE_STEPS: u32 = 3;

pub(super) fn idle_long_enough(quiet_steps: u32) -> bool {
    quiet_steps >= IDLE_STEPS
}

pub(super) fn told(limit: Duration, stop: &dyn Fn() -> bool) -> Told {
    let before = crate::host::background_threads::busy_ticks();
    let at_most = limit_after(limit, time_of(before), crate::host::background_threads::beside_the_workers());
    let drained = drain(at_most.unwrap_or(limit), stop);
    let during = crate::host::background_threads::busy_ticks().saturating_sub(before);
    Told { drained, before: time_of(before), during: time_of(during), at_most }
}

fn drain(limit: Duration, stop: &dyn Fn() -> bool) -> Drained {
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
                for _ in 0..STEP_MS / LOOK_MS {
                    if stop() {
                        break;
                    }
                    if signalled.is_some() {
                        std::thread::sleep(Duration::from_millis(u64::from(LOOK_MS)));
                    } else if unsafe { WaitForSingleObject(event, LOOK_MS) } == WAIT_OBJECT_0 {
                        signalled = Some(began.elapsed());
                        break;
                    }
                }
                if stop() {
                    break Drained::Stopped(began.elapsed());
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

pub(super) fn words(t: &Told) -> String {
    let drained = drained_words(&t.drained);
    if matches!(t.drained, Drained::Refused(_)) {
        return drained;
    }
    let less = t.at_most.map_or_else(String::new, |left| {
        format!(", {:.0} s at most, for what they made beside the workers", left.as_secs_f64())
    });
    format!(
        "{drained}; they took {:.1} s of processor time before this wait and {:.1} s during it{less}",
        t.before.as_secs_f64(),
        t.during.as_secs_f64()
    )
}

fn drained_words(d: &Drained) -> String {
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
        Drained::Stopped(took) => {
            format!("asked to stop after {:.1} s, its background compiles left to it", took.as_secs_f64())
        }
        Drained::Refused(why) => format!("not asked ({why})"),
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_S, Drained, Told, idle_long_enough, limit_after, limit_of, time_of, words};
    use std::time::Duration;

    #[test]
    fn three_quiet_seconds_end_the_wait() {
        assert!(!idle_long_enough(2));
        assert!(idle_long_enough(3));
    }

    #[test]
    fn the_wait_tells_the_drivers_own_time_before_and_during_it() {
        let told =
            |drained| Told { drained, before: time_of(1_234_000_000), during: time_of(56_000_000), at_most: None };
        let said = words(&told(Drained::Done(Duration::from_millis(400), Duration::from_millis(5_100))));
        assert!(said.contains("idle for 3 s after 5.1 s"), "{said}");
        assert!(said.ends_with("they took 123.4 s of processor time before this wait and 5.6 s during it"), "{said}");
        assert_eq!(words(&told(Drained::Refused("no host device".to_owned()))), "not asked (no host device)");
        let said = words(&told(Drained::Stopped(Duration::from_millis(1_300))));
        assert!(said.starts_with("asked to stop after 1.3 s, its background compiles left to it"), "{said}");
    }

    #[test]
    fn what_the_driver_made_beside_the_workers_is_taken_off_the_wait() {
        let s = Duration::from_secs;
        assert_eq!(limit_after(s(300), s(360), true), Some(s(120)));
        assert_eq!(limit_after(s(300), s(700), true), Some(s(0)));
        assert_eq!(limit_after(s(300), s(0), true), None);
        assert_eq!(limit_after(s(300), s(360), false), None);
        let left = Told { drained: Drained::Left(s(120)), before: s(360), during: s(240), at_most: Some(s(120)) };
        let said = words(&left);
        assert!(said.ends_with("240.0 s during it, 120 s at most, for what they made beside the workers"), "{said}");
    }

    #[test]
    fn the_wait_is_five_minutes_unless_asked() {
        assert_eq!(limit_of(None), Some(Duration::from_secs(DEFAULT_S)));
        assert_eq!(limit_of(Some("0")), None);
        assert_eq!(limit_of(Some(" 60 ")), Some(Duration::from_secs(60)));
        assert_eq!(limit_of(Some("x")), Some(Duration::from_secs(DEFAULT_S)));
    }
}

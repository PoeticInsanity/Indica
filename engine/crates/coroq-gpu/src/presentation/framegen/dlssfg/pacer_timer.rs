// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW, INFINITE, SetEvent, SetWaitableTimer,
    TIMER_ALL_ACCESS, WaitForMultipleObjects,
};

use super::{PRESENTING, Presenting, WAITING, held};

mod late;

pub(super) use late::line;
pub(in crate::presentation::framegen) use late::shown;

const DEFAULT_SPIN_US: u64 = 750;
const MOST_SPIN_US: u64 = 3000;

static WAKE: OnceLock<usize> = OnceLock::new();

fn parse_spin_us(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok()).map_or(DEFAULT_SPIN_US, |us| us.min(MOST_SPIN_US))
}

fn spin_margin() -> Duration {
    static MARGIN: OnceLock<Duration> = OnceLock::new();
    *MARGIN.get_or_init(|| {
        let raw = std::env::var("COROQ_FG_SPIN_US").ok();
        let us = parse_spin_us(raw.as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            spin_us = us,
            "frame generation pacer: a high-resolution timer, then {us} us of spinning to each picture's time (COROQ_FG_SPIN_US)"
        );
        Duration::from_micros(us)
    })
}

fn wake_event() -> usize {
    *WAKE.get_or_init(|| unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) as usize })
}

pub(super) fn wake() {
    WAITING.notify_one();
    if let Some(&event) = WAKE.get().filter(|&&event| event != 0) {
        unsafe { SetEvent(event as HANDLE) };
    }
}

pub(in crate::presentation::framegen) struct PacerTimer {
    timer: HANDLE,
    wake: HANDLE,
}

unsafe impl Send for PacerTimer {}

impl PacerTimer {
    pub(in crate::presentation::framegen) fn new() -> Option<PacerTimer> {
        let wake = wake_event();
        if wake == 0 {
            return None;
        }
        let timer = unsafe {
            CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)
        };
        if timer.is_null() {
            tracing::info!(
                target: "coroq_gpu::host",
                "frame generation pacer: no high-resolution timer on this system; waits to the millisecond"
            );
            return None;
        }
        spin_margin();
        Some(PacerTimer { timer, wake: wake as HANDLE })
    }

    pub(in crate::presentation::framegen) fn wait(&self, deadline: Instant) {
        late::keep_priority();
        let sleep = deadline.saturating_duration_since(Instant::now()).saturating_sub(spin_margin());
        if !sleep.is_zero() {
            let ticks = -((sleep.as_nanos() / 100).max(1) as i64);
            unsafe {
                if SetWaitableTimer(self.timer, &ticks, 0, None, std::ptr::null(), 0) == 0 {
                    std::thread::sleep(sleep);
                } else if WaitForMultipleObjects(2, [self.timer, self.wake].as_ptr(), 0, INFINITE) != WAIT_OBJECT_0 {
                    return;
                }
            }
        }
        while Instant::now() < deadline {
            std::hint::spin_loop();
        }
        late::woken(deadline.elapsed());
    }
}

impl Drop for PacerTimer {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.timer) };
    }
}

pub(super) fn wait_until<'a>(
    timer: Option<&PacerTimer>,
    presenting: MutexGuard<'a, Option<Presenting>>,
    at: Instant,
) -> MutexGuard<'a, Option<Presenting>> {
    match timer {
        Some(timer) => {
            drop(presenting);
            timer.wait(at);
            held(&PRESENTING)
        }
        None => {
            let left = at.saturating_duration_since(Instant::now());
            WAITING.wait_timeout(presenting, left).unwrap_or_else(|e| e.into_inner()).0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_spin_us;

    #[test]
    fn spin_tail_defaults_and_bounds() {
        assert_eq!(parse_spin_us(None), 750);
        assert_eq!(parse_spin_us(Some("0")), 0);
        assert_eq!(parse_spin_us(Some(" 1200 ")), 1200);
        assert_eq!(parse_spin_us(Some("99999")), 3000);
        assert_eq!(parse_spin_us(Some("x")), 750);
    }
}

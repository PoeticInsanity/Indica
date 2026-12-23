// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::Once;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

use windows_sys::Win32::System::Power::{
    EFFECTIVE_POWER_MODE, EFFECTIVE_POWER_MODE_CALLBACK, EFFECTIVE_POWER_MODE_V1, GetSystemPowerStatus,
    SYSTEM_POWER_STATUS,
};

const WORDS: [&str; 5] = ["energy saver", "best power efficiency", "balanced", "high performance", "best performance"];
const HOLDS_BACK: std::ops::RangeInclusive<EFFECTIVE_POWER_MODE> = 0..=1;
const UNTOLD: EFFECTIVE_POWER_MODE = -1;

static MODE: AtomicI32 = AtomicI32::new(UNTOLD);

type Register =
    unsafe extern "system" fn(u32, EFFECTIVE_POWER_MODE_CALLBACK, *const c_void, *mut *mut c_void) -> i32;

pub fn report_power_mode() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if !register() {
            tracing::info!("power: {}; Windows does not tell its power mode here", source());
        }
    });
}

fn register() -> bool {
    let Some(address) = crate::host::function("powrprof.dll", "PowerRegisterForEffectivePowerModeNotifications") else {
        return false;
    };
    let register = unsafe { std::mem::transmute::<usize, Register>(address) };
    let mut registration = std::ptr::null_mut();
    unsafe { register(EFFECTIVE_POWER_MODE_V1, Some(told), std::ptr::null(), &mut registration) == 0 }
}

unsafe extern "system" fn told(mode: EFFECTIVE_POWER_MODE, _: *const c_void) {
    if MODE.swap(mode, Relaxed) == mode {
        return;
    }
    let line = line(source(), mode);
    if HOLDS_BACK.contains(&mode) { tracing::warn!("{line}") } else { tracing::info!("{line}") }
}

fn line(source: &str, mode: EFFECTIVE_POWER_MODE) -> String {
    let word = usize::try_from(mode).ok().and_then(|at| WORDS.get(at)).copied().unwrap_or("unknown");
    let cost = if HOLDS_BACK.contains(&mode) {
        ": it holds the processor back, so fewer frames; the player sets it in Windows' power settings or in the \
         laptop maker's program"
    } else {
        ""
    };
    format!("power: {source}, Windows' power mode {word}{cost}")
}

fn source() -> &'static str {
    let mut status = SYSTEM_POWER_STATUS::default();
    let read = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    source_of(read.then_some(status.ACLineStatus))
}

fn source_of(line: Option<u8>) -> &'static str {
    match line {
        Some(0) => "on battery",
        Some(1) => "plugged in",
        _ => "source unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_mode_that_saves_power_is_said_to_cost_frames() {
        for (mode, word) in (0..).zip(WORDS) {
            let said = line("plugged in", mode);
            assert!(said.starts_with(&format!("power: plugged in, Windows' power mode {word}")), "{said}");
            assert_eq!(said.contains("fewer frames"), mode < 2, "{said}");
        }
        for mode in [UNTOLD, 5, 6, 99] {
            assert_eq!(line("on battery", mode), "power: on battery, Windows' power mode unknown");
        }
    }

    #[test]
    fn the_source_is_the_mains_the_battery_or_unknown() {
        assert_eq!([Some(0), Some(1), Some(255), None].map(source_of), ["on battery", "plugged in", "source unknown", "source unknown"]);
    }

    #[test]
    fn windows_tells_its_mode_at_once() {
        if !register() {
            return;
        }
        let start = std::time::Instant::now();
        while MODE.load(Relaxed) == UNTOLD && start.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!((0..=4).contains(&MODE.load(Relaxed)), "mode {}", MODE.load(Relaxed));
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsStr;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, Once, OnceLock, PoisonError};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, EXECUTION_STATE, PowerClearRequest,
    PowerRequestDisplayRequired, PowerSetRequest, SetThreadExecutionState,
};

const SIDE_UNKNOWN: u8 = 0;
const FRONT: u8 = 1;
const BEHIND: u8 = 2;
static SIDE: AtomicU8 = AtomicU8::new(SIDE_UNKNOWN);

static DEFERRALS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn deferrals() -> MutexGuard<'static, Vec<usize>> {
    DEFERRALS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn holds(side: u8, hidden: bool) -> bool {
    !hidden && side != BEHIND
}

fn hidden() -> bool {
    super::HIDDEN.load(Ordering::Relaxed)
}

fn allowed(value: Option<&OsStr>) -> bool {
    value.is_none_or(|v| !(v == "0" || v.eq_ignore_ascii_case("off")))
}

static SETTING: AtomicBool = AtomicBool::new(SETTING_DEFAULT);
const SETTING_DEFAULT: bool = true;

static ON: OnceLock<bool> = OnceLock::new();

pub(crate) fn set_setting(on: bool) {
    SETTING.store(on, Ordering::Relaxed);
    if ON.get().is_some_and(|&decided| decided != on) {
        tracing::info!(asked = on, "keep awake: decided already; keep_awake waits for the next start");
    }
}

fn forced_of(value: Option<&OsStr>) -> Option<bool> {
    value.filter(|v| !v.is_empty()).map(|v| allowed(Some(v)))
}

pub(crate) fn forced() -> Option<bool> {
    forced_of(std::env::var_os("COROQ_KEEP_AWAKE").as_deref())
}

fn enabled_from(forced: Option<bool>, file: bool) -> (bool, &'static str) {
    match forced {
        Some(on) => (on, "COROQ_KEEP_AWAKE"),
        None => (file, "graphics.json's keep_awake"),
    }
}

fn keep_awake_enabled() -> bool {
    *ON.get_or_init(|| {
        let (on, by) = enabled_from(forced(), SETTING.load(Ordering::Relaxed));
        tracing::info!(
            on,
            "keep awake: the display and the PC stay on while the game's window is in front, as {by} says (off: \
             Windows' own timers)"
        );
        on
    })
}

fn execution_state_for(front: bool) -> EXECUTION_STATE {
    if front { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS }
}

fn set_deferral_held(request: usize, on: bool) -> bool {
    let request = request as HANDLE;
    let done = unsafe {
        if on {
            PowerSetRequest(request, PowerRequestDisplayRequired)
        } else {
            PowerClearRequest(request, PowerRequestDisplayRequired)
        }
    };
    done != 0
}

pub(super) fn window_in_front(front: bool) {
    let hidden = hidden();
    let side = if front { FRONT } else { BEHIND };
    let (was, count) = {
        let held = deferrals();
        let was = SIDE.swap(side, Ordering::Relaxed);
        let (before, after) = (holds(was, hidden), holds(side, hidden));
        if before != after {
            for &request in held.iter() {
                if !set_deferral_held(request, after) {
                    tracing::debug!(
                        front,
                        "keep awake: Windows refused to move a title's display deferral"
                    );
                }
            }
        }
        (was, held.len())
    };
    if hidden {
        return;
    }
    let on = keep_awake_enabled();
    if on {
        let before = unsafe { SetThreadExecutionState(execution_state_for(front)) };
        if before == 0 {
            tracing::debug!(front, "keep awake: Windows refused the request");
        }
    }
    if was == side {
        return;
    }
    match (front, on) {
        (true, true) => tracing::info!(
            deferrals = count,
            "keep awake: the game's window is in front: the display and the PC kept on, the title's display \
             deferrals held"
        ),
        (true, false) => tracing::info!(
            deferrals = count,
            "keep awake: the game's window is in front: Windows' own timers (keep_awake off), the title's display \
             deferrals held"
        ),
        (false, _) => tracing::info!(
            deferrals = count,
            "keep awake: the game's window is behind another program's: Windows' own timers, the title's display \
             deferrals set aside"
        ),
    }
}

pub(super) const SC_SCREENSAVE: usize = 0xF140;

pub(super) fn holds_screen_saver() -> bool {
    let held = SIDE.load(Ordering::Relaxed) == FRONT && !hidden() && keep_awake_enabled();
    if held {
        static FIRST_HELD_LOGGED: Once = Once::new();
        FIRST_HELD_LOGGED.call_once(|| {
            tracing::info!("keep awake: Windows asked for its screen saver while the game's window is in front: held back");
        });
    }
    held
}

pub(crate) fn deferral_taken(request: HANDLE) -> bool {
    let mut held = deferrals();
    let now = holds(SIDE.load(Ordering::Relaxed), hidden());
    if now && !set_deferral_held(request as usize, true) {
        return false;
    }
    held.push(request as usize);
    static FIRST_DEFERRAL_LOGGED: Once = Once::new();
    FIRST_DEFERRAL_LOGGED.call_once(|| {
        tracing::info!(
            held = now,
            "display: the title keeps the display on (a timeout deferral), while its window is in front"
        );
    });
    tracing::debug!(deferrals = held.len(), held = now, "display: a timeout deferral taken");
    true
}

pub(crate) fn deferral_closed(request: HANDLE) {
    let mut held = deferrals();
    if let Some(at) = held.iter().position(|&r| r == request as usize) {
        held.swap_remove(at);
        if holds(SIDE.load(Ordering::Relaxed), hidden()) {
            set_deferral_held(request as usize, false);
        }
    }
    tracing::debug!(deferrals = held.len(), "display: a timeout deferral closed");
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    use windows_sys::core::w;

    use super::super::{engine_window_proc, set_guest_wndproc};
    use super::*;

    static ASKED: AtomicU32 = AtomicU32::new(0);

    extern "system" fn title(_: HWND, message: u32, wparam: WPARAM, _: LPARAM) -> LRESULT {
        if message == wm::WM_SYSCOMMAND && wparam & 0xFFF0 == SC_SCREENSAVE {
            ASKED.fetch_add(1, Ordering::Relaxed);
        }
        0
    }

    #[test]
    fn the_screen_saver_waits_while_the_game_is_in_front() {
        let none = std::ptr::null_mut();
        let hwnd = unsafe {
            wm::CreateWindowExW(0, w!("STATIC"), std::ptr::null(), 0, 0, 0, 0, 0, wm::HWND_MESSAGE, none, none, none)
        };
        assert!(!hwnd.is_null());
        set_guest_wndproc(hwnd, Some(title as *const () as isize));
        let ask = |secure: usize| {
            let before = ASKED.load(Ordering::Relaxed);
            engine_window_proc(hwnd, wm::WM_SYSCOMMAND, SC_SCREENSAVE | secure, 0);
            ASKED.load(Ordering::Relaxed) - before
        };
        window_in_front(true);
        assert_eq!([ask(0), ask(1)], [0, 0], "asked of the title while its window is in front");
        window_in_front(false);
        assert_eq!([ask(0), ask(1)], [1, 1], "held back behind another program's window");
        set_guest_wndproc(hwnd, None);
        unsafe { wm::DestroyWindow(hwnd) };
    }
}

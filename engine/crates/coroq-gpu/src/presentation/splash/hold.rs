// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, SW_SHOW, SW_SHOWNOACTIVATE, SetForegroundWindow, ShowWindow,
};
use windows::core::BOOL;

struct HoldState {
    holding: bool,
    ending: bool,
    window: usize,
}

impl HoldState {
    const fn new() -> Self {
        HoldState { holding: false, ending: false, window: 0 }
    }

    fn adopts(&mut self, window: usize, cloak: impl FnOnce() -> bool) -> bool {
        if !self.holding || (self.window != 0 && self.window != window) {
            return false;
        }
        let cloaked = cloak();
        if cloaked {
            self.window = window;
        }
        cloaked
    }

    fn lets_go(&mut self) -> Option<usize> {
        if self.ending {
            return None;
        }
        self.holding = false;
        Some(std::mem::take(&mut self.window))
    }
}

static HOLD_STATE: Mutex<HoldState> = Mutex::new(HoldState::new());
static HOLD_ACTIVE: AtomicBool = AtomicBool::new(false);

fn lock_hold() -> std::sync::MutexGuard<'static, HoldState> {
    HOLD_STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn begin_hold() {
    let mut h = lock_hold();
    h.holding = true;
    HOLD_ACTIVE.store(true, Ordering::Release);
    drop(h);
    crate::submission::frame::behind_launch_window(true);
}

pub fn is_holding() -> bool {
    HOLD_ACTIVE.load(Ordering::Acquire)
}

fn take_held_window() -> Option<usize> {
    let mut h = lock_hold();
    let window = h.lets_go()?;
    HOLD_ACTIVE.store(false, Ordering::Release);
    Some(window)
}

pub(super) fn engine_ends() {
    lock_hold().ending = true;
}

pub(super) fn is_ending() -> bool {
    lock_hold().ending
}

pub(crate) fn destroyed(hwnd: usize) {
    let mut h = lock_hold();
    if h.window == hwnd { h.window = 0; }
}

pub(crate) fn adopt(hwnd: HWND, shown: bool) {
    let held = lock_hold().adopts(hwnd.0 as usize, || cloak(hwnd, true));
    if held {
        tracing::info!("launch: the game's window made, held behind the launch window");
    }
    let hidden = crate::presentation::window::hidden();
    let concealed = hidden && (held || cloak(hwnd, true));
    if hidden && !concealed {
        tracing::warn!("window: the game's window could not be cloaked; it is left hidden");
    }
    if shown && (!hidden || concealed) {
        unsafe {
            let _ = ShowWindow(hwnd, if held || hidden { SW_SHOWNOACTIVATE } else { SW_SHOW });
        }
    }
}

pub(crate) fn cloak_for_good(hwnd: HWND) -> bool {
    cloak(hwnd, true)
}

pub fn end_hold() {
    let Some(window) = take_held_window() else { return };
    crate::submission::frame::behind_launch_window(false);
    if window != 0 && !crate::presentation::window::hidden() {
        let hwnd = HWND(window as *mut _);
        cloak(hwnd, false);
        let focused = is_in_front();
        if focused {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        tracing::info!(focused, "launch: the game's window shown");
    }
}

fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub(super) fn is_in_front() -> bool {
    leads(foreground())
}

fn leads(front: HWND) -> bool {
    is_own_window(front) && !is_message_box(front)
}

fn is_message_box(hwnd: HWND) -> bool {
    let mut class = [0u16; 8];
    let length = unsafe { GetClassNameW(hwnd, &mut class) };
    String::from_utf16_lossy(&class[..length.max(0) as usize]) == "#32770"
}

pub(crate) fn is_own_window(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
    process == std::process::id()
}

fn cloak(hwnd: HWND, on: bool) -> bool {
    let value = BOOL::from(on);
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const value).cast(), size_of::<BOOL>() as u32).is_ok() }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, GetDesktopWindow, WINDOW_EX_STYLE, WS_POPUP};
    use windows::core::{PCWSTR, w};

    use super::*;

    #[test]
    fn the_game_s_window_stays_cloaked_once_the_engine_ends() {
        let mut h = HoldState::new();
        assert!(!h.adopts(7, || true), "nothing is held before the launch window");
        h.holding = true;
        assert!(h.adopts(7, || true));
        assert!(!h.adopts(8, || true), "one window at a time");
        h.ending = true;
        assert_eq!(h.lets_go(), None);
        assert_eq!((h.holding, h.window), (true, 7));
    }

    #[test]
    fn the_game_s_window_shows_as_the_launch_window_leaves() {
        let mut h = HoldState { holding: true, ..HoldState::new() };
        assert!(h.adopts(7, || true));
        assert_eq!(h.lets_go(), Some(7));
        assert_eq!((h.holding, h.window), (false, 0));
        assert!(!h.adopts(9, || true));
    }

    #[test]
    fn a_message_box_or_another_program_in_front_keeps_its_place() {
        let never_shown = |class: PCWSTR| unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Indica"), WS_POPUP, 0, 0, 8, 8, None, None, None, None).expect("a window")
        };
        let [window, message_box] = [never_shown(w!("Static")), never_shown(w!("#32770"))];
        assert!(leads(window));
        assert!(is_own_window(message_box) && !leads(message_box));
        assert!(!leads(unsafe { GetDesktopWindow() }));
        assert!(!leads(HWND::default()));
        for made in [window, message_box] {
            unsafe { DestroyWindow(made) }.expect("destroyed");
        }
    }
}

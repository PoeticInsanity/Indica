// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HWND;

const SWITCH: &str = "COROQ_IME_OFF";

type Associate = unsafe extern "system" fn(HWND, *mut c_void) -> *mut c_void;

pub(super) fn keep_out(window: HWND) {
    static CALL: OnceLock<Option<Associate>> = OnceLock::new();
    let call = *CALL.get_or_init(|| {
        if std::env::var_os(SWITCH).is_some_and(|v| v == "0") {
            return None;
        }
        let found = crate::host::function("imm32.dll", "ImmAssociateContext")?;
        Some(unsafe { std::mem::transmute::<usize, Associate>(found) })
    });
    let Some(associate) = call else { return };
    if !unsafe { associate(window, std::ptr::null_mut()) }.is_null() {
        tracing::debug!(
            window = window as usize,
            "keyboard: Windows' input method (Chinese, Japanese, Korean) kept out of the title's window ({SWITCH}=0: as before)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    use windows_sys::core::w;

    #[test]
    fn the_game_window_has_no_input_method_and_the_others_keep_theirs() {
        type Context = unsafe extern "system" fn(HWND) -> *mut c_void;
        let found = crate::host::function("imm32.dll", "ImmGetContext").unwrap();
        let context = unsafe { std::mem::transmute::<usize, Context>(found) };
        let hidden = || unsafe {
            let none = std::ptr::null_mut();
            wm::CreateWindowExW(wm::WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), wm::WS_POPUP, 0, 0, 8, 8, none, none, none, none)
        };
        let (game, other) = (hidden(), hidden());
        assert!(!game.is_null() && !other.is_null());
        unsafe {
            assert!(!context(game).is_null(), "a window has an input method's context as it is made");
            keep_out(game);
            assert!(context(game).is_null());
            assert!(!context(other).is_null());
            wm::DestroyWindow(game);
            wm::DestroyWindow(other);
        }
    }
}

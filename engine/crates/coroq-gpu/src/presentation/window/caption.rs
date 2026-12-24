// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_NONE, DWMWA_TEXT_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWMWCP_ROUND, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WS_CAPTION,
};
use windows::core::{BOOL, w};

use crate::overlay::design::tokens::color;

const ATTRIBUTES: [i32; 2] = [20, 19];
const EDGE: f32 = 0.42;

pub(crate) fn system_dark() -> bool {
    let mut light = 1u32;
    let mut size = size_of_val(&light) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    status.is_ok() && light == 0
}

pub(crate) fn choice(switch: Option<&str>, dark: impl FnOnce() -> bool) -> bool {
    match switch.map(str::trim) {
        Some("1") | Some("on") => true,
        Some("0") | Some("off") => false,
        _ => dark(),
    }
}

pub(crate) fn launcher_dark(setting: Option<&str>) -> Option<bool> {
    setting.map(|v| v.trim() != "0")
}

pub(crate) fn apply(hwnd: HWND, dark: bool) -> bool {
    let value = BOOL::from(dark);
    ATTRIBUTES.into_iter().any(|attribute| {
        unsafe { DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(attribute), (&raw const value).cast(), size_of::<BOOL>() as u32) }.is_ok()
    })
}

pub(crate) fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)
}

pub(crate) fn mix(from: u32, to: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        ((a + (b - a) * t).round().clamp(0.0, 255.0) as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

pub(crate) struct Frame {
    pub caption: u32,
    pub text: u32,
    pub border: u32,
}

pub(crate) fn frame_colours(dark: bool) -> Frame {
    let (base, ink, copper) = if dark {
        (color::dark::BASE.rgb, color::dark::INK.rgb, color::dark::COPPER.rgb)
    } else {
        (color::light::BASE.rgb, color::light::INK.rgb, color::light::COPPER.rgb)
    };
    Frame { caption: colorref(base), text: colorref(ink), border: colorref(mix(base, copper, EDGE)) }
}

fn set(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) -> bool {
    unsafe { DwmSetWindowAttribute(hwnd, attribute, (&raw const value).cast(), size_of::<u32>() as u32) }.is_ok()
}

fn dress_frame(hwnd: HWND, dark: bool) -> bool {
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
    let framed = style & WS_CAPTION.0 == WS_CAPTION.0;
    if !framed {
        let corner = set(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32);
        return set(hwnd, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE) && corner;
    }
    let colours = frame_colours(dark);
    let corner = set(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    let caption = set(hwnd, DWMWA_CAPTION_COLOR, colours.caption);
    let text = set(hwnd, DWMWA_TEXT_COLOR, colours.text);
    let border = set(hwnd, DWMWA_BORDER_COLOR, colours.border);
    corner && caption && text && border
}

pub(crate) fn apply_theme(hwnd: HWND, redraw: bool) {
    let switch = std::env::var("COROQ_DARK_CAPTION").ok();
    let launcher = std::env::var("COROQ_LAUNCHER_DARK").ok();
    let dark = choice(switch.as_deref(), || launcher_dark(launcher.as_deref()).unwrap_or_else(system_dark));
    let taken = apply(hwnd, dark);
    let dressed = dress_frame(hwnd, dark);
    if (taken || dressed) && redraw {
        let _ = unsafe { SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED) };
    }
    tracing::info!(dark, taken, dressed, "window: caption follows the theme, in the Indica colours");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_colours_follow_the_tokens() {
        let night = frame_colours(true);
        assert_eq!(night.caption, 0x000D_1014);
        assert_eq!(night.text, 0x00DF_E9F1);
        let day = frame_colours(false);
        assert_eq!(day.caption, 0x00E6_EEF3);
        assert_eq!(day.text, 0x0011_151B);
        assert_ne!(night.border, night.caption);
        assert_ne!(day.border, day.caption);
    }

    #[test]
    fn launcher_theme_decides_unless_switched() {
        assert_eq!(launcher_dark(Some("0")), Some(false));
        assert_eq!(launcher_dark(Some("1")), Some(true));
        assert_eq!(launcher_dark(None), None);
        assert!(!choice(Some("0"), || true));
        assert!(choice(None, || launcher_dark(Some("1")).unwrap_or(false)));
    }

    #[test]
    fn copper_edge_is_between_soot_and_copper() {
        assert_eq!(mix(0x14100D, 0xD07A3E, 0.0), 0x14100D);
        assert_eq!(mix(0x14100D, 0xD07A3E, 1.0), 0xD07A3E);
        let edge = mix(0x14100D, 0xD07A3E, EDGE);
        assert!(edge > 0x14100D && edge < 0xD07A3E);
    }
}

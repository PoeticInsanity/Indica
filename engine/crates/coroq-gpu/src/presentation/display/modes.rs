// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW};
use windows::core::PCWSTR;

static READ: Mutex<Option<(Option<String>, Vec<[u32; 2]>)>> = Mutex::new(None);

pub fn screen_sizes() -> Vec<[u32; 2]> {
    let read = READ.lock().unwrap_or_else(|e| e.into_inner());
    read.as_ref().map(|(_, sizes)| sizes.clone()).unwrap_or_default()
}

pub(super) fn read(monitor: Option<&str>) {
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    if super::given_monitor().is_some() || read.as_ref().is_some_and(|(of, _)| of.as_deref() == monitor) {
        return;
    }
    *read = Some((monitor.map(str::to_owned), Vec::new()));
    let monitor = monitor.map(str::to_owned);
    let _ = std::thread::Builder::new().name("coroq-screen-sizes".into()).spawn(move || {
        let sizes = super::pick_screen(monitor.as_deref()).map(|screen| sizes_of(&screen.name)).unwrap_or_default();
        let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
        if read.as_ref().is_some_and(|(of, _)| *of == monitor) {
            *read = Some((monitor, sizes));
        }
    });
}

fn sizes_of(device: &str) -> Vec<[u32; 2]> {
    let wide: Vec<u16> = device.encode_utf16().chain(Some(0)).collect();
    let mut sizes = Vec::new();
    for at in 0..1024 {
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !unsafe { EnumDisplaySettingsW(PCWSTR(wide.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(at), &mut mode) }.as_bool() {
            break;
        }
        let size = [mode.dmPelsWidth, mode.dmPelsHeight];
        if !sizes.contains(&size) {
            sizes.push(size);
        }
    }
    sizes
}

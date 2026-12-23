// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HWND, LUID};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_ADAPTER_DESC1, DXGI_CREATE_FACTORY_FLAGS, IDXGIFactory1,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow};

use super::{describe, same};

const TRIES: usize = 3;

fn active_paths() -> Option<Vec<DISPLAYCONFIG_PATH_INFO>> {
    let mut paths = Vec::new();
    for _ in 0..TRIES {
        let (mut paths_len, mut modes_len) = (0u32, 0u32);
        let status = unsafe {
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths_len, &mut modes_len).is_err() {
                return None;
            }
            paths.resize(paths_len as usize, DISPLAYCONFIG_PATH_INFO::default());
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); modes_len as usize];
            QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths_len, paths.as_mut_ptr(), &mut modes_len, modes.as_mut_ptr(), None)
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if status.is_err() {
            return None;
        }
        paths.truncate(paths_len as usize);
        return Some(paths);
    }
    None
}

fn monitor_device(hwnd: HWND) -> Option<[u16; 32]> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let known = unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), std::ptr::from_mut(&mut info).cast::<MONITORINFO>()) };
    known.as_bool().then_some(info.szDevice)
}

pub(crate) fn screen_name(hwnd: HWND) -> Option<String> {
    let name = monitor_device(hwnd)?;
    Some(String::from_utf16_lossy(name.split(|&c| c == 0).next()?))
}

fn same_device(a: &[u16; 32], b: &[u16; 32]) -> bool {
    let end = |n: &[u16; 32]| n.iter().position(|&c| c == 0).unwrap_or(n.len());
    let (a, b) = (&a[..end(a)], &b[..end(b)]);
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            char::from_u32(u32::from(*x)).map(|c| c.to_ascii_lowercase()) == char::from_u32(u32::from(*y)).map(|c| c.to_ascii_lowercase())
        })
}

fn source_device(path: &DISPLAYCONFIG_PATH_INFO) -> Option<[u16; 32]> {
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    (unsafe { DisplayConfigGetDeviceInfo((&raw mut name).cast()) } == 0).then_some(name.viewGdiDeviceName)
}

pub(in crate::host) fn from_path<T>(hwnd: HWND, read: impl Fn(&DISPLAYCONFIG_PATH_INFO) -> Option<T>) -> Option<T> {
    let device = monitor_device(hwnd)?;
    active_paths()?
        .iter()
        .find_map(|path| if same_device(&source_device(path)?, &device) { read(path) } else { None })
}

pub(crate) fn source(hwnd: HWND, device: LUID) -> Option<u32> {
    from_path(hwnd, |path| source_of(path, device))
}

fn source_of(path: &DISPLAYCONFIG_PATH_INFO, device: LUID) -> Option<u32> {
    same(path.sourceInfo.adapterId, device).then_some(path.sourceInfo.id)
}

fn asks_paths() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_DISPLAY_PATHS").as_deref().map(str::trim) != Ok("0"))
}

pub(crate) fn wired_cards() -> Vec<LUID> {
    if !asks_paths() {
        return Vec::new();
    }
    active_paths().unwrap_or_default().iter().map(|path| path.sourceInfo.adapterId).collect()
}

#[derive(Default)]
struct Cards {
    wired: Option<DXGI_ADAPTER_DESC1>,
    listed: Option<DXGI_ADAPTER_DESC1>,
}

impl Cards {
    fn of(hwnd: HWND) -> Option<Self> {
        let wired = asks_paths().then(|| from_path(hwnd, |path| Some(path.sourceInfo.adapterId))).flatten();
        let mut found = Self::default();
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let factory = CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
            for card in (0..).map_while(|i| factory.EnumAdapters1(i).ok()) {
                let Ok(desc) = card.GetDesc1() else { continue };
                if wired.is_some_and(|wired| same(wired, desc.AdapterLuid)) {
                    found.wired = Some(desc);
                }
                let lists = || (0..).map_while(|j| card.EnumOutputs(j).ok()).any(|o| o.GetDesc().is_ok_and(|o| o.Monitor == monitor));
                if found.listed.is_none() && lists() {
                    found.listed = Some(desc);
                }
            }
        }
        Some(found)
    }

    fn card(&self) -> Option<&DXGI_ADAPTER_DESC1> {
        self.wired.as_ref().or(self.listed.as_ref())
    }

    fn elsewhere(&self, device: LUID) -> Option<bool> {
        self.card().map(|card| !same(card.AdapterLuid, device))
    }

    fn line(&self, device: LUID) -> String {
        let Some(card) = self.card() else {
            return "the window's display found on no adapter's outputs".to_owned();
        };
        let where_it_is = if same(card.AdapterLuid, device) {
            format!("the window's display is on the device's card ({})", describe(card))
        } else {
            format!(
                "the window's display is on ANOTHER card, {}: Windows copies every picture there from the device's card (a display plugged into the processor's graphics, or a hybrid PC)",
                describe(card)
            )
        };
        match &self.listed {
            Some(listed) if !same(listed.AdapterLuid, card.AdapterLuid) => format!(
                "{where_it_is}; DXGI lists it on {}, as it does for a program run on the other card of a hybrid PC (COROQ_DISPLAY_PATHS=0: DXGI's word alone, as before)",
                describe(listed)
            ),
            _ => where_it_is,
        }
    }
}

pub(crate) fn display_elsewhere(hwnd: HWND, device: LUID) -> Option<bool> {
    Cards::of(hwnd)?.elsewhere(device)
}

pub(crate) fn display_line(hwnd: HWND, device: LUID) -> String {
    Cards::of(hwnd).map_or_else(|| "the display's card not known (no DXGI factory)".to_owned(), |cards| cards.line(device))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: LUID = LUID { LowPart: 0x11e33, HighPart: 0 };
    const SMALL: LUID = LUID { LowPart: 0x1b394, HighPart: 0 };

    fn card(luid: LUID, name: &str) -> Option<DXGI_ADAPTER_DESC1> {
        let mut desc = DXGI_ADAPTER_DESC1 { AdapterLuid: luid, ..Default::default() };
        for (slot, c) in desc.Description.iter_mut().zip(name.encode_utf16()) {
            *slot = c;
        }
        Some(desc)
    }

    fn fast() -> Option<DXGI_ADAPTER_DESC1> {
        card(FAST, "Laptop GPU")
    }

    fn small() -> Option<DXGI_ADAPTER_DESC1> {
        card(SMALL, "Processor graphics")
    }

    #[test]
    fn the_wiring_wins_over_the_card_dxgi_lists_the_display_on() {
        let hybrid = Cards { wired: small(), listed: fast() };
        assert_eq!(hybrid.elsewhere(FAST), Some(true));
        let said = hybrid.line(FAST);
        assert!(said.contains("ANOTHER card, Processor graphics") && said.contains("DXGI lists it on Laptop GPU"), "{said}");

        let plugged_into_the_fast_card = Cards { wired: fast(), listed: small() };
        assert_eq!(plugged_into_the_fast_card.elsewhere(FAST), Some(false));
        let said = plugged_into_the_fast_card.line(FAST);
        assert!(said.contains("on the device's card (Laptop GPU") && said.contains("DXGI lists it on Processor graphics"), "{said}");
    }

    #[test]
    fn dxgi_answers_where_the_wiring_names_no_card_of_the_list() {
        for (listed, elsewhere) in [(fast(), Some(false)), (small(), Some(true)), (None, None)] {
            let cards = Cards { wired: None, listed };
            assert_eq!(cards.elsewhere(FAST), elsewhere);
            assert!(!cards.line(FAST).contains("DXGI lists"));
        }
    }

    #[test]
    fn a_display_on_the_devices_card_says_so_once() {
        let desktop = Cards { wired: fast(), listed: fast() };
        assert_eq!(desktop.elsewhere(FAST), Some(false));
        assert!(!desktop.line(FAST).contains("DXGI"));
    }

    #[test]
    fn a_display_wired_to_another_card_has_no_number_on_this_one() {
        let mut path = DISPLAYCONFIG_PATH_INFO::default();
        (path.sourceInfo.adapterId, path.sourceInfo.id) = (FAST, 2);
        assert_eq!([FAST, SMALL].map(|device| source_of(&path, device)), [Some(2), None]);
    }

    #[test]
    fn windows_names_the_displays_of_this_pc() {
        for path in active_paths().unwrap_or_default() {
            let device = source_device(&path).expect("Windows names an active display");
            assert!(String::from_utf16_lossy(&device).starts_with(r"\\.\DISPLAY"));
            assert!(same_device(&device, &device));
        }
    }
}

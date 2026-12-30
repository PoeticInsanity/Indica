// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HWND, LUID};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_ADAPTER_DESC1, DXGI_CREATE_FACTORY_FLAGS, IDXGIFactory1,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow};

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

pub(in crate::host) fn under(hwnd: HWND) -> HMONITOR {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }
}

fn monitor_device(monitor: HMONITOR) -> Option<[u16; 32]> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let known = unsafe { GetMonitorInfoW(monitor, std::ptr::from_mut(&mut info).cast::<MONITORINFO>()) };
    known.as_bool().then_some(info.szDevice)
}

pub(crate) fn screen_name(hwnd: HWND) -> Option<String> {
    name_of(under(hwnd))
}

fn name_of(monitor: HMONITOR) -> Option<String> {
    let name = monitor_device(monitor)?;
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
    to_monitor(under(hwnd), read)
}

fn to_monitor<T>(monitor: HMONITOR, read: impl Fn(&DISPLAYCONFIG_PATH_INFO) -> Option<T>) -> Option<T> {
    let device = monitor_device(monitor)?;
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

fn virtual_by(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub(in crate::host) fn told_apart() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| virtual_by(std::env::var("COROQ_VIRTUAL_SCREENS").ok().as_deref()))
}

pub(super) fn is_virtual(adapter: LUID) -> Option<bool> {
    crate::platform::indirect_display(adapter.LowPart, adapter.HighPart)
}

fn virtual_word(is_virtual: Option<bool>) -> &'static str {
    match is_virtual {
        Some(true) => "yes",
        Some(false) => "no",
        None => "not known",
    }
}

pub(super) fn only_a_screen(adapter: LUID) -> bool {
    told_apart() && is_virtual(adapter) == Some(true)
}

pub(crate) fn wired_cards() -> Vec<LUID> {
    if !asks_paths() {
        return Vec::new();
    }
    let adapters = active_paths().unwrap_or_default().into_iter().map(|path| path.sourceInfo.adapterId);
    adapters.filter(|&adapter| !only_a_screen(adapter)).collect()
}

fn its_card(listed: DXGI_ADAPTER_DESC1, cards: &[DXGI_ADAPTER_DESC1], only_a_screen: impl Fn(LUID) -> bool) -> DXGI_ADAPTER_DESC1 {
    let numbers = |card: &DXGI_ADAPTER_DESC1| (card.VendorId, card.DeviceId);
    let real = || cards.iter().find(|card| numbers(card) == numbers(&listed) && !only_a_screen(card.AdapterLuid));
    if only_a_screen(listed.AdapterLuid) { real().copied().unwrap_or(listed) } else { listed }
}

struct Screen {
    adapter: LUID,
    name: Option<DXGI_ADAPTER_DESC1>,
    is_virtual: Option<bool>,
}

#[derive(Default)]
struct Cards {
    wired: Option<DXGI_ADAPTER_DESC1>,
    listed: Option<DXGI_ADAPTER_DESC1>,
    screen: Option<Screen>,
}

impl Cards {
    fn of(hwnd: HWND) -> Option<Self> {
        Self::on(under(hwnd))
    }

    fn on(monitor: HMONITOR) -> Option<Self> {
        let wired = asks_paths().then(|| to_monitor(monitor, |path| Some(path.sourceInfo.adapterId))).flatten();
        let screen = wired.map(|adapter| Screen { adapter, name: None, is_virtual: is_virtual(adapter) });
        let mut found = Self { screen, ..Self::default() };
        let mut cards = Vec::new();
        unsafe {
            let factory = CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
            for card in (0..).map_while(|i| factory.EnumAdapters1(i).ok()) {
                let Ok(desc) = card.GetDesc1() else { continue };
                cards.push(desc);
                if let Some(screen) = found.screen.as_mut().filter(|screen| same(screen.adapter, desc.AdapterLuid)) {
                    screen.name = Some(desc);
                }
                let lists = || (0..).map_while(|j| card.EnumOutputs(j).ok()).any(|o| o.GetDesc().is_ok_and(|o| o.Monitor == monitor));
                if found.listed.is_none() && lists() {
                    found.listed = Some(desc);
                }
            }
        }
        found.listed = found.listed.map(|listed| its_card(listed, &cards, only_a_screen));
        Some(found.settled(told_apart()))
    }

    fn settled(mut self, told_apart: bool) -> Self {
        self.wired = self.screen.as_ref().filter(|screen| !told_apart || screen.is_virtual != Some(true)).and_then(|screen| screen.name);
        self
    }

    fn card(&self) -> Option<&DXGI_ADAPTER_DESC1> {
        self.wired.as_ref().or(self.listed.as_ref())
    }

    fn elsewhere(&self, device: LUID) -> Option<bool> {
        self.card().map(|card| !same(card.AdapterLuid, device))
    }

    fn on_a_virtual_screen(&self) -> bool {
        self.screen.as_ref().is_some_and(|screen| screen.is_virtual == Some(true))
    }

    fn known_elsewhere(&self, device: LUID, told_apart: bool) -> Option<bool> {
        self.elsewhere(device).filter(|_| told_apart || !self.on_a_virtual_screen())
    }

    fn place(&self, device: LUID, told_apart: bool) -> ShownOn {
        let on_another_card = self.elsewhere(device) == Some(true);
        ShownOn { on_another_card, is_virtual: self.on_a_virtual_screen() && !(told_apart && on_another_card) }
    }

    fn told(&self, device: LUID, own_queue: bool) -> String {
        let named = |adapter: LUID, name: Option<&DXGI_ADAPTER_DESC1>| {
            name.map_or_else(|| format!("luid {:x}-{:x}, which DXGI does not list", adapter.HighPart, adapter.LowPart), describe)
        };
        let adapter = self.screen.as_ref().map_or_else(|| "not known".to_owned(), |screen| named(screen.adapter, screen.name.as_ref()));
        let is_virtual = virtual_word(self.screen.as_ref().and_then(|screen| screen.is_virtual));
        let card = self.card().map_or_else(
            || "not known".to_owned(),
            |card| format!("{}, {}", describe(card), if same(card.AdapterLuid, device) { "the game's own" } else { "NOT the game's" }),
        );
        let queue = if own_queue { "made" } else { "not made" };
        format!(
            "the screen's adapter: {adapter}; a virtual screen, by Windows: {is_virtual}; the card it counts for: {card}; a queue of \
             its own for the images: {queue} (COROQ_VIRTUAL_SCREENS=1: a virtual screen counts for the card Direct3D lists it on, \
             and not for one of its own)"
        )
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

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct ShownOn {
    pub(crate) on_another_card: bool,
    pub(crate) is_virtual: bool,
}

pub(crate) fn shown_on(hwnd: HWND, device: LUID) -> ShownOn {
    shown_by(under(hwnd), device)
}

pub(in crate::host) fn shown_by(monitor: HMONITOR, device: LUID) -> ShownOn {
    #[cfg(test)]
    if let Some(place) = crate::host::shown_on_for_test() {
        return place;
    }
    Cards::on(monitor).map_or(ShownOn::default(), |cards| cards.place(device, told_apart()))
}

pub(in crate::host) fn pair_under(hwnd: HWND, device: LUID) -> Option<String> {
    pair(under(hwnd), device)
}

pub(in crate::host) fn pair(monitor: HMONITOR, device: LUID) -> Option<String> {
    let of = |luid: LUID| {
        let known = super::by_luid(luid);
        let desc = known.as_ref().and_then(|card| unsafe { card.GetDesc1() }.ok());
        let name = desc.map_or_else(|| "a card not known".to_owned(), |desc| named(&desc));
        format!("{name}, driver {}", dotted(known.as_ref().and_then(super::driver)))
    };
    let cards = Cards::on(monitor)?;
    let its_card = cards.card().map_or_else(|| "a card not known".to_owned(), |card| of(card.AdapterLuid));
    let is_virtual = if cards.on_a_virtual_screen() { ", a virtual one" } else { "" };
    let model = crate::presentation::display::model_of(&name_of(monitor)?).unwrap_or_else(|| "of a model not known".to_owned());
    Some(format!("coroq {}; {}; the screen {model}{is_virtual} on {its_card}", env!("CARGO_PKG_VERSION"), of(device)))
}

fn named(card: &DXGI_ADAPTER_DESC1) -> String {
    let end = card.Description.iter().position(|&c| c == 0).unwrap_or(card.Description.len());
    format!("{} [{:04x}:{:04x}]", String::from_utf16_lossy(&card.Description[..end]), card.VendorId, card.DeviceId)
}

fn dotted(driver: Option<u64>) -> String {
    let parts = |driver: u64| [48, 32, 16, 0].map(|shift| (driver >> shift & 0xffff).to_string()).join(".");
    driver.map_or_else(|| "not known".to_owned(), parts)
}

static ELSEWHERE: AtomicU8 = AtomicU8::new(0);
static VIRTUAL: AtomicBool = AtomicBool::new(false);

pub(crate) fn window_on_a_virtual_one() -> bool {
    #[cfg(test)]
    if let Some(screen) = crate::host::shown_on_for_test() {
        return screen.is_virtual;
    }
    VIRTUAL.load(Relaxed)
}

fn noted(elsewhere: Option<bool>) {
    ELSEWHERE.store(elsewhere.map_or(0, |elsewhere| 1 + u8::from(elsewhere)), Relaxed);
}

pub(crate) fn window_elsewhere() -> Option<bool> {
    [None, Some(false), Some(true)][usize::from(ELSEWHERE.load(Relaxed))]
}

pub(crate) fn display_lines(hwnd: HWND, device: LUID, own_queue: bool) -> Vec<String> {
    let cards = Cards::of(hwnd);
    VIRTUAL.store(cards.as_ref().is_some_and(|cards| cards.place(device, told_apart()).is_virtual), Relaxed);
    noted(cards.as_ref().and_then(|cards| cards.known_elsewhere(device, told_apart())));
    cards.map_or_else(
        || vec!["the display's card not known (no DXGI factory)".to_owned()],
        |cards| vec![cards.line(device), cards.told(device, own_queue)],
    )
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
        let hybrid = Cards { wired: small(), listed: fast(), screen: None };
        assert_eq!(hybrid.elsewhere(FAST), Some(true));
        let said = hybrid.line(FAST);
        assert!(said.contains("ANOTHER card, Processor graphics") && said.contains("DXGI lists it on Laptop GPU"), "{said}");

        let plugged_into_the_fast_card = Cards { wired: fast(), listed: small(), screen: None };
        assert_eq!(plugged_into_the_fast_card.elsewhere(FAST), Some(false));
        let said = plugged_into_the_fast_card.line(FAST);
        assert!(said.contains("on the device's card (Laptop GPU") && said.contains("DXGI lists it on Processor graphics"), "{said}");
    }

    #[test]
    fn dxgi_answers_where_the_wiring_names_no_card_of_the_list() {
        for (listed, elsewhere) in [(fast(), Some(false)), (small(), Some(true)), (None, None)] {
            let cards = Cards { wired: None, listed, screen: None };
            assert_eq!(cards.elsewhere(FAST), elsewhere);
            assert!(!cards.line(FAST).contains("DXGI lists"));
        }
    }

    #[test]
    fn a_display_on_the_devices_card_says_so_once() {
        let desktop = Cards { wired: fast(), listed: fast(), screen: None };
        assert_eq!(desktop.elsewhere(FAST), Some(false));
        assert!(!desktop.line(FAST).contains("DXGI"));
    }

    #[test]
    fn the_launcher_is_told_what_was_found_at_the_last_swap_chain() {
        for found in [None, Some(false), Some(true), None] {
            noted(found);
            assert_eq!(window_elsewhere(), found);
        }
    }

    #[test]
    fn a_virtual_screen_is_on_the_card_dxgi_lists_it_on() {
        const SCREEN: LUID = LUID { LowPart: 0x94a21, HighPart: 0 };
        let of = |listed: Option<DXGI_ADAPTER_DESC1>, is_virtual: Option<bool>, told_apart: bool| {
            let screen = Screen { adapter: SCREEN, name: card(SCREEN, "Laptop GPU"), is_virtual };
            Cards { wired: None, listed, screen: Some(screen) }.settled(told_apart)
        };
        assert_eq!(of(fast(), Some(true), false).elsewhere(FAST), Some(true), "as before");
        assert_eq!(of(fast(), Some(true), true).elsewhere(FAST), Some(false));
        assert_eq!(of(small(), Some(true), true).elsewhere(FAST), Some(true), "another card draws it");
        assert_eq!(of(None, Some(true), true).elsewhere(FAST), None);
        let place = |listed, is_virtual, told_apart| {
            let place = of(listed, is_virtual, told_apart).place(FAST, told_apart);
            (place.on_another_card, place.is_virtual)
        };
        assert_eq!(place(fast(), Some(true), true), (false, true));
        assert_eq!(place(fast(), Some(true), false), (true, true));
        assert_eq!(place(small(), Some(true), true), (true, false), "the other card is the reason, not the virtual screen");
        assert_eq!(place(fast(), Some(false), true), (true, false));
        for real in [Some(false), None] {
            assert_eq!(of(fast(), real, true).elsewhere(FAST), Some(true), "a second card of the same model");
        }
        let said = of(fast(), Some(true), true).told(FAST, true);
        assert!(said.contains("0-94a21; a virtual screen, by Windows: yes; the card it counts for: Laptop GPU"), "{said}");
        assert!(said.contains("0-11e33, the game's own; ") && said.contains("images: made ("), "{said}");
        let said = of(fast(), Some(false), true).told(FAST, false);
        assert!(["by Windows: no; ", "0-94a21, NOT the game's; ", "images: not made ("].iter().all(|part| said.contains(part)), "{said}");
        assert_eq!([None, Some(""), Some("0"), Some(" 1 ")].map(virtual_by), [false, false, false, true], "until such a screen was seen");
        let known = |is_virtual, told_apart| of(fast(), is_virtual, told_apart).known_elsewhere(FAST, told_apart);
        assert_eq!([(Some(true), false), (Some(true), true), (Some(false), false)].map(|(is_virtual, on)| known(is_virtual, on)), [
            None,
            Some(false),
            Some(true)
        ]);
    }

    #[test]
    fn a_virtual_screen_dxgi_lists_on_itself_is_on_the_card_whose_numbers_it_bears() {
        const SCREEN: LUID = LUID { LowPart: 0x94a21, HighPart: 0 };
        let numbered = |luid, device| DXGI_ADAPTER_DESC1 { VendorId: 0x10DE, DeviceId: device, ..card(luid, "a card").expect("a card") };
        let (screen, fast, small) = (numbered(SCREEN, 0x2D04), numbered(FAST, 0x2D04), numbered(SMALL, 0x2C02));
        let on = |listed, cards: &[DXGI_ADAPTER_DESC1]| its_card(listed, cards, |adapter| same(adapter, SCREEN)).AdapterLuid.LowPart;
        assert_eq!(on(screen, &[screen, small, fast]), FAST.LowPart);
        assert_eq!(on(small, &[screen, small, fast]), SMALL.LowPart);
        assert_eq!(on(screen, &[screen, small]), SCREEN.LowPart, "no card has its numbers");
        assert_eq!(its_card(screen, &[screen, small, fast], |_| false).AdapterLuid.LowPart, SCREEN.LowPart, "as before");
    }

    #[test]
    fn windows_says_which_adapters_are_virtual_screens() {
        let answer = |luid: LUID| crate::platform::indirect_display(luid.LowPart, luid.HighPart);
        let known: Vec<(String, Option<bool>)> = unsafe {
            let factory = CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
            let cards = (0..).map_while(|i| factory.EnumAdapters1(i).ok()).filter_map(|card| card.GetDesc1().ok());
            cards.map(|desc| (describe(&desc), answer(desc.AdapterLuid))).collect()
        };
        println!("{known:#?}");
        assert!(known.iter().all(|(_, answer)| answer.is_some()), "Windows answers for each: {known:?}");
        assert!(known.iter().any(|(_, answer)| *answer == Some(false)), "a card, or Windows' software one: {known:?}");
        assert_eq!(answer(LUID { LowPart: u32::MAX, HighPart: i32::MAX }), None, "no such adapter");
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

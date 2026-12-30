// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use super::asked_device::{self, Asked};

mod held;
pub(crate) mod screen;

pub(crate) use held::let_go;
#[cfg(test)]
pub(super) use held::hold;
pub(crate) use screen::{ShownOn, display_lines, screen_name, shown_on};
pub(super) use screen::{pair, pair_under, shown_by, told_apart as virtual_screens_are_told_apart, under};

fn describe(desc: &DXGI_ADAPTER_DESC1) -> String {
    let len = desc
        .Description
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(desc.Description.len());
    let name = String::from_utf16_lossy(&desc.Description[..len]);
    let software = software(desc);
    format!(
        "{name} [{:04x}:{:04x}] {} MB{} luid {:x}-{:x}",
        desc.VendorId,
        desc.DeviceId,
        desc.DedicatedVideoMemory >> 20,
        if software { " software" } else { "" },
        desc.AdapterLuid.HighPart,
        desc.AdapterLuid.LowPart
    )
}

const BASIC_RENDER: (u32, u32) = (0x1414, 0x008C);

fn software_of(flags: u32, id: (u32, u32), name: &[u16]) -> bool {
    let name = name.iter().copied().take_while(|&c| c != 0);
    flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
        || id == BASIC_RENDER
        || name.eq("Microsoft Basic Render Driver".encode_utf16())
}

pub(super) fn software(desc: &DXGI_ADAPTER_DESC1) -> bool {
    software_of(desc.Flags, (desc.VendorId, desc.DeviceId), &desc.Description)
}

fn same(a: LUID, b: LUID) -> bool {
    a.HighPart == b.HighPart && a.LowPart == b.LowPart
}

fn windows_default() -> bool {
    std::env::var("COROQ_ADAPTER").is_ok_and(|v| v.eq_ignore_ascii_case("default"))
}

fn first_usable(order: &[(bool, bool)]) -> Option<usize> {
    order
        .iter()
        .position(|&(software, makes)| !software && makes)
}

type Pci = (u32, u32);

fn pci_id(value: &str) -> Option<Pci> {
    let (vendor, device) = value.split_once(':')?;
    let id = |s: &str| {
        if s.len() != 4 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(s, 16).ok().filter(|&n| n != 0)
    };
    Some((id(vendor)?, id(device)?))
}

pub(super) fn numbered(number: &str) -> Option<LUID> {
    let wanted = pci_id(number.trim())?;
    let factory = unsafe { CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)) }.ok()?;
    let cards = (0..).map_while(|i| unsafe { factory.EnumAdapters1(i).ok()?.GetDesc1().ok() });
    cards.filter(|desc| !software(desc)).find(|desc| (desc.VendorId, desc.DeviceId) == wanted).map(|desc| desc.AdapterLuid)
}

#[cfg(any(test, feature = "menu-captures", feature = "overlay-shot"))]
pub(crate) fn of_the_tests(factory: &IDXGIFactory4) -> IDXGIAdapter1 {
    named_for_the_tests(factory, std::env::var("COROQ_TEST_ADAPTER").ok().as_deref())
}

#[cfg(any(test, feature = "menu-captures", feature = "overlay-shot"))]
pub(crate) fn named_for_the_tests(factory: &IDXGIFactory4, asked: Option<&str>) -> IDXGIAdapter1 {
    let Some(asked) = asked.and_then(|v| pci_id(v.trim())) else {
        return super::asked_device::software().expect("WARP");
    };
    super::dred::enable(true, true);
    let is_it = |card: &IDXGIAdapter1| unsafe { card.GetDesc1() }.is_ok_and(|d| (d.VendorId, d.DeviceId) == asked);
    (0..).map_while(|n| unsafe { factory.EnumAdapters1(n) }.ok()).find(is_it).expect("a card of this PC")
}

#[cfg(test)]
pub(crate) fn stop_when_lost(device: &ID3D12Device) {
    if let Err(lost) = unsafe { device.GetDeviceRemovedReason() } {
        println!("the card is lost: {lost}");
        std::process::exit(77);
    }
}

fn preferred() -> Option<Pci> {
    preferred_of(|name| std::env::var(name).ok())
}

fn preferred_of(value: impl Fn(&str) -> Option<String>) -> Option<Pci> {
    let asked = value("COROQ_ADAPTER");
    if let Some(card) = asked.as_deref().and_then(|card| pci_id(card.trim())) {
        return Some(card);
    }
    let windows_choice = asked.is_some_and(|v| v.eq_ignore_ascii_case("default"));
    if windows_choice || value("COROQ_DEDICATED_GPU").is_some_and(|v| v.trim() == "0") {
        return None;
    }
    pci_id(&value("COROQ_PREFERRED_PCI")?)
}

fn probe_features(wanted: Option<Pci>, automatic: bool) -> bool {
    automatic || wanted.is_some()
}

fn required_features(shader: bool, binding: bool, barriers: bool) -> bool {
    shader && binding && barriers
}

fn select(
    order: &[(bool, bool)],
    ids: impl Iterator<Item = Pci>,
    wanted: Option<Pci>,
) -> Option<usize> {
    if let Some(wanted) = wanted
        && let Some(i) = ids
            .zip(order)
            .position(|(id, &(software, makes))| id == wanted && !software && makes)
    {
        return Some(i);
    }
    first_usable(order)
}

fn probe_candidates(
    cards: impl Iterator<Item = (Pci, bool)> + Clone,
    wanted: Option<Pci>,
    ranked: bool,
    mut usable: impl FnMut(usize) -> bool,
) -> Option<usize> {
    if !ranked {
        let results: Vec<_> = cards
            .clone()
            .enumerate()
            .map(|(i, (_, software))| (software, !software && usable(i)))
            .collect();
        return select(&results, cards.map(|(id, _)| id), wanted);
    }

    let hardware = cards
        .enumerate()
        .filter_map(|(i, (id, software))| (!software).then_some((i, id)));
    let preferred = hardware.clone().filter(|&(_, id)| Some(id) == wanted);
    let others = hardware.filter(|&(_, id)| Some(id) != wanted);
    preferred.chain(others).map(|(i, _)| i).find(|&i| usable(i))
}

fn not_taken(wanted: Option<Pci>, actual: Option<Pci>, simulated: bool) -> Option<Pci> {
    wanted.filter(|&card| !simulated && actual != Some(card))
}

pub(super) fn confirm(actual: Option<&DXGI_ADAPTER_DESC1>) {
    if let Some(desc) = actual.filter(|d| software(d) && asked_device::asked() != Asked::Software) {
        tracing::error!(
            target: "coroq_gpu::host",
            "host adapter: the D3D12 device runs on Microsoft's software renderer, {}: no compatible graphics card \
             was taken; check that the card and its display driver are enabled",
            describe(desc)
        );
    }
    let actual = actual.map(|d| (d.VendorId, d.DeviceId));
    if let Some(wanted) = not_taken(preferred(), actual, super::card_as::sheet().is_some()) {
        tracing::warn!(
            ?wanted,
            "host adapter: the card asked for could not be selected"
        );
        crate::presentation::splash::launcher_state("adapter", "fallback");
    }
}

pub(super) fn choose() -> Option<IDXGIAdapter1> {
    let luid = (*CHOSEN.get_or_init(pick))?;
    let found = unsafe {
        CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter1>(luid))
    };
    match found {
        Ok(adapter) => Some(adapter),
        Err(e) => {
            tracing::warn!(target: "coroq_gpu::host", "host adapter: the card chosen is no longer listed ({e}); Windows' default taken");
            None
        }
    }
}

static CHOSEN: std::sync::OnceLock<Option<LUID>> = std::sync::OnceLock::new();

#[cfg(test)]
pub(super) fn cards_tried() -> bool {
    CHOSEN.get().is_some()
}

pub(crate) fn device_luid() -> Option<LUID> {
    match asked_device::asked() {
        Asked::Card => {}
        Asked::Software => return asked_device::software_luid(),
        Asked::Nothing => return None,
    }
    if let Some(luid) = *CHOSEN.get_or_init(pick) {
        return Some(luid);
    }
    unsafe {
        let factory = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        Some(factory.EnumAdapters1(0).ok()?.GetDesc1().ok()?.AdapterLuid)
    }
}

pub(crate) fn device_vendor() -> u32 {
    device_card().0
}

static STAND_IN: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();

pub(crate) fn stand_in(card: (u32, u32)) -> bool {
    STAND_IN.set(card).is_ok()
}

pub(crate) fn device_card() -> (u32, u32) {
    STAND_IN.get().copied().or_else(|| device_description().map(|d| (d.VendorId, d.DeviceId))).unwrap_or((0, 0))
}

pub(crate) fn device_memory() -> u64 {
    crate::memory::ballast::capped(device_description().map_or(0, |d| d.DedicatedVideoMemory as u64))
}

pub(crate) fn device_is_arc() -> bool {
    if let Some(sheet) = super::card_as::sheet() {
        return super::arc::is_arc(sheet.vendor, sheet.device, sheet.name);
    }
    device_description().is_some_and(|d| {
        let end = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
        super::arc::is_arc(d.VendorId, d.DeviceId, &String::from_utf16_lossy(&d.Description[..end]))
    })
}

fn device_adapter() -> Option<IDXGIAdapter1> {
    by_luid(device_luid()?)
}

fn by_luid(luid: LUID) -> Option<IDXGIAdapter1> {
    unsafe { CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0)).and_then(|f| f.EnumAdapterByLuid(luid)).ok() }
}

pub(super) fn device_description() -> Option<DXGI_ADAPTER_DESC1> {
    unsafe { device_adapter()?.GetDesc1() }.ok()
}

pub(crate) fn device_driver() -> Option<u64> {
    driver(&device_adapter()?)
}

fn driver(card: &IDXGIAdapter1) -> Option<u64> {
    unsafe { card.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok().map(|version| version as u64)
}

pub(crate) const NO_DRIVER_ADDS: &str = "no driver adds them to this card";

pub(crate) fn without_barriers(error: windows::core::Error, card: Option<&DXGI_ADAPTER_DESC1>) -> windows::core::Error {
    let Some(card) = card else { return error };
    let never = if older_than_barriers(card) { format!(", and {NO_DRIVER_ADDS}") } else { String::new() };
    windows::core::Error::new(error.code(), format!("{}{never}: {}", error.message(), describe(card)))
}

fn older_than_barriers(card: &DXGI_ADAPTER_DESC1) -> bool {
    match card.VendorId {
        super::vendor_profile::AMD => before_rdna(card.DeviceId),
        super::vendor_profile::INTEL => {
            let name = String::from_utf16_lossy(&card.Description);
            name.contains("HD Graphics") || name.contains("Iris")
        }
        _ => false,
    }
}

fn before_rdna(device: u32) -> bool {
    matches!(
        device,
        0x1304..=0x131D
            | 0x15D8
            | 0x15DD
            | 0x15E7
            | 0x15FF
            | 0x1636
            | 0x1638
            | 0x164C
            | 0x6600..=0x6FFF
            | 0x7300..=0x730F
            | 0x9830..=0x98FF
    )
}

pub fn cards_present() -> Option<Vec<String>> {
    let mut cards = Vec::new();
    unsafe {
        let factory = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            let desc = adapter.GetDesc1().ok()?;
            if software(&desc) {
                continue;
            }
            let driver = adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok()?;
            cards.push(format!(
                "{:x}-{:x}-{:x}-{:x}-{driver:x}",
                desc.VendorId, desc.DeviceId, desc.SubSysId, desc.Revision
            ));
        }
    }
    cards.sort();
    let told_apart = cards.len() == 1 || !windows_default();
    cards.dedup();
    (!cards.is_empty() && told_apart).then_some(cards)
}

fn cards_first<T>(order: &mut [T], id: impl Fn(&T) -> Pci, only_a_screen: impl Fn(&T) -> bool) {
    for at in 0..order.len() {
        let its_card = |&other: &usize| id(&order[other]) == id(&order[at]) && !only_a_screen(&order[other]);
        if only_a_screen(&order[at])
            && let Some(card) = (at + 1..order.len()).find(its_card)
        {
            order.swap(at, card);
        }
    }
}

fn pick() -> Option<LUID> {
    unsafe {
        let factory = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        let mut listed = Vec::new();
        let mut default_luid = None;
        for i in 0.. {
            let Ok(a) = factory.EnumAdapters1(i) else {
                break;
            };
            let Ok(d) = a.GetDesc1() else { continue };
            if i == 0 {
                default_luid = Some(d.AdapterLuid);
            }
            let driver = a.CheckInterfaceSupport(&IDXGIDevice::IID).ok().filter(|&v| v != 0).map_or_else(
                || "unknown".to_owned(),
                |v| crate::overlay::panel::system::driver_version(v as u64, d.VendorId),
            );
            let screen = if screen::is_virtual(d.AdapterLuid) == Some(true) { ", a virtual screen" } else { "" };
            listed.push(format!("{i} {}{screen}, driver {driver}", describe(&d)));
        }
        tracing::info!(target: "coroq_gpu::host", "host adapters in DXGI's order (0 is Windows' default): {}", listed.join("; "));
        if windows_default() {
            tracing::info!(target: "coroq_gpu::host", "host adapter: Windows' default (COROQ_ADAPTER=default)");
            return None;
        }
        let mut order: Vec<(IDXGIAdapter1, DXGI_ADAPTER_DESC1)> = Vec::new();
        for i in 0.. {
            let Ok(a) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                i,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            ) else {
                break;
            };
            let Ok(d) = a.GetDesc1() else { continue };
            order.push((a, d));
        }
        cards_first(&mut order, |(_, d)| (d.VendorId, d.DeviceId), |(_, d)| screen::only_a_screen(d.AdapterLuid));
        let wanted = preferred();
        let automatic = !std::env::var("COROQ_ADAPTER_FEATURES").is_ok_and(|v| v.trim() == "0");
        let probe_all = probe_features(wanted, automatic);
        let ranked = !std::env::var("COROQ_RANKED_PROBES").is_ok_and(|v| v.trim() == "0");
        let cards = order.iter().map(|(_, d)| ((d.VendorId, d.DeviceId), software(d)));
        let holds = ranked && held::asked();
        let mut opened: Option<ID3D12Device> = None;
        let mut probes = 0usize;
        let at = probe_candidates(cards, wanted, ranked, |i| {
            probes += 1;
            let a = &order[i].0;
            if !probe_all {
                return D3D12CreateDevice(
                    a,
                    D3D_FEATURE_LEVEL_12_0,
                    std::ptr::null_mut::<Option<ID3D12Device>>(),
                )
                .is_ok();
            }
            let mut probe: Option<ID3D12Device> = None;
            let usable = D3D12CreateDevice(a, D3D_FEATURE_LEVEL_12_0, &mut probe).is_ok()
                && probe.as_ref().is_some_and(|device| {
                    let _ = super::card_as::device(device);
                    required_features(
                        crate::platform::shader_model_6_6(device),
                        crate::platform::binding_tier_3(device),
                        super::enhanced_barriers(device).is_ok(),
                    )
                });
            if usable && holds {
                opened = probe;
            }
            usable
        });
        let Some(at) = at else {
            tracing::warn!(target: "coroq_gpu::host", "host adapter: no compatible adapter in high-performance order; Windows' default taken");
            return None;
        };
        if let Some(device) = opened {
            held::hold(device);
        }
        let (_, desc) = &order[at];
        let is_default = default_luid.is_some_and(|l| same(l, desc.AdapterLuid));
        tracing::info!(
            target: "coroq_gpu::host",
            ranked,
            probes,
            features = probe_all,
            "host adapter: {} (high-performance order, index {at}{}; COROQ_ADAPTER: default for Windows' own, or a card by its \
             number, as 1002:73ff; COROQ_RANKED_PROBES=0: every card is opened before one is taken)",
            describe(desc),
            if is_default { ", Windows' default too" } else { ", NOT Windows' default: its primary display or this program's graphics preference names another" }
        );
        Some(desc.AdapterLuid)
    }
}

#[cfg(test)]
mod software_tests {
    use super::*;

    fn named(name: &str) -> [u16; 128] {
        let mut out = [0u16; 128];
        for (slot, c) in out.iter_mut().zip(name.encode_utf16()) {
            *slot = c;
        }
        out
    }

    #[test]
    fn the_basic_render_driver_counts_as_software_without_its_flag() {
        let flag = DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32;
        assert!(software_of(0, BASIC_RENDER, &named("Localized name")));
        assert!(software_of(0, (0, 0), &named("Microsoft Basic Render Driver")));
        assert!(software_of(flag, (0x10DE, 0x2684), &named("Software")));
        assert!(!software_of(0, (0x1002, 0x73DF), &named("AMD Radeon RX 6700 XT")));
        assert!(!software_of(0, (0x8086, 0x008C), &named("Integrated graphics")));
        assert!(!software_of(0, (0x1414, 0x1234), &named("Other adapter")));
    }
}

#[cfg(test)]
mod preferred_tests {
    use super::*;

    fn of(set: &[(&str, &str)]) -> Option<Pci> {
        preferred_of(|name| set.iter().find(|(of, _)| *of == name).map(|(_, value)| (*value).to_owned()))
    }

    #[test]
    fn a_card_named_by_the_player_goes_before_the_one_the_launcher_prefers() {
        let launcher = ("COROQ_PREFERRED_PCI", "10de:2c02");
        assert_eq!(of(&[]), None);
        assert_eq!(of(&[launcher]), Some((0x10DE, 0x2C02)));
        assert_eq!(of(&[launcher, ("COROQ_ADAPTER", "1002:13c0")]), Some((0x1002, 0x13C0)));
        assert_eq!(of(&[launcher, ("COROQ_ADAPTER", " 1002:13C0 "), ("COROQ_DEDICATED_GPU", "0")]), Some((0x1002, 0x13C0)));
        assert_eq!(of(&[launcher, ("COROQ_ADAPTER", "Default")]), None);
        assert_eq!(of(&[launcher, ("COROQ_DEDICATED_GPU", "0")]), None);
        assert_eq!(of(&[launcher, ("COROQ_ADAPTER", "a card")]), Some((0x10DE, 0x2C02)), "no card's number");
    }

    #[test]
    fn a_virtual_screen_is_not_taken_for_the_card_whose_numbers_it_bears() {
        let (fast, slow) = ((0x10DE, 0x2D04), (0x1002, 0x13C0));
        let taken = |mut order: Vec<(Pci, bool, &'static str)>, wanted| {
            cards_first(&mut order, |&(id, _, _)| id, |&(_, only_a_screen, _)| only_a_screen);
            let at = probe_candidates(order.iter().map(|&(id, _, _)| (id, false)), wanted, true, |_| true);
            at.map(|at| order[at].2)
        };
        let listed = vec![(fast, true, "a virtual screen"), (slow, false, "the slow card"), (fast, false, "the fast card")];
        assert_eq!(taken(listed.clone(), Some(fast)), Some("the fast card"));
        assert_eq!(taken(listed.clone(), Some(slow)), Some("the slow card"));
        assert_eq!(taken(listed, None), Some("the fast card"), "the model Windows puts first stays first");
        assert_eq!(taken(vec![(fast, true, "a virtual screen")], Some(fast)), Some("a virtual screen"), "where there is no other");
    }

    #[test]
    fn a_simulated_card_is_not_said_to_have_been_passed_over() {
        let (asked, other) = (Some((0x10DE, 0x2C02)), Some((0x10DE, 0x1C03)));
        assert_eq!(not_taken(asked, asked, false), None);
        assert_eq!(not_taken(asked, other, false), asked);
        assert_eq!(not_taken(asked, None, false), asked);
        assert_eq!(not_taken(asked, other, true), None, "the card is the one asked for, under another name");
        assert_eq!(not_taken(None, other, false), None);
    }
}

#[cfg(test)]
mod probe_tests {
    use super::*;

    #[test]
    fn opening_no_more_cards_than_it_takes_gives_the_card_opening_them_all_gives() {
        const IDS: [Pci; 3] = [(0x10DE, 0x2C02), (0x1002, 0x13C0), (0x8086, 0x56A0)];
        let shapes = IDS.len() * 4;
        for wanted in [None, Some(IDS[0]), Some(IDS[1]), Some(IDS[2])] {
            for count in 0..=3 {
                for shape in 0..shapes.pow(count) {
                    let cards: Vec<(Pci, bool, bool)> = (0..count)
                        .map(|at| shape / shapes.pow(at) % shapes)
                        .map(|shape| (IDS[shape % IDS.len()], shape / IDS.len() % 2 == 1, shape / IDS.len() / 2 == 1))
                        .collect();
                    let tried = |ranked| {
                        let mut opened = Vec::new();
                        let listed = cards.iter().map(|&(id, software, _)| (id, software));
                        let taken = probe_candidates(listed, wanted, ranked, |at| {
                            opened.push(at);
                            cards[at].2
                        });
                        (taken, opened)
                    };
                    let ((every, _), (first, opened)) = (tried(false), tried(true));
                    assert_eq!(first, every, "{cards:?}, {wanted:?} asked for");
                    assert_eq!(opened.iter().position(|&at| cards[at].2), first.map(|_| opened.len() - 1), "{cards:?}");
                }
            }
        }
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::{HWND, LUID};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::core::Interface;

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

fn preferred() -> Option<Pci> {
    if windows_default() || std::env::var("COROQ_DEDICATED_GPU").is_ok_and(|v| v.trim() == "0") {
        return None;
    }
    pci_id(&std::env::var("COROQ_PREFERRED_PCI").ok()?)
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

pub(super) fn confirm(actual: Option<&DXGI_ADAPTER_DESC1>) {
    if let Some(desc) = actual.filter(|d| software(d)) {
        tracing::error!(
            target: "coroq_gpu::host",
            "host adapter: the D3D12 device runs on Microsoft's software renderer, {}: no compatible graphics card \
             was taken; check that the card and its display driver are enabled",
            describe(desc)
        );
    }
    if let Some(wanted) = preferred()
        && actual.map(|d| (d.VendorId, d.DeviceId)) != Some(wanted)
    {
        tracing::warn!(
            ?wanted,
            "host adapter: the dedicated GPU could not be selected"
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

pub(crate) fn device_luid() -> Option<LUID> {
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

pub(crate) fn device_card() -> (u32, u32) {
    device_description().map_or((0, 0), |d| (d.VendorId, d.DeviceId))
}

pub(super) fn device_description() -> Option<DXGI_ADAPTER_DESC1> {
    let luid = device_luid()?;
    unsafe {
        CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter1>(luid))
            .and_then(|a| a.GetDesc1())
            .ok()
    }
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
            listed.push(format!("{i} {}, driver {driver}", describe(&d)));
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
        let wanted = preferred();
        let automatic = !std::env::var("COROQ_ADAPTER_FEATURES").is_ok_and(|v| v.trim() == "0");
        let probe_all = probe_features(wanted, automatic);
        let ranked = std::env::var("COROQ_RANKED_PROBES").is_ok_and(|v| v.trim() == "1");
        let cards = order.iter().map(|(_, d)| ((d.VendorId, d.DeviceId), software(d)));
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
            D3D12CreateDevice(a, D3D_FEATURE_LEVEL_12_0, &mut probe).is_ok()
                && probe.is_some_and(|device| {
                    let _ = super::card_as::device(&device);
                    required_features(
                        crate::platform::shader_model_6_6(&device),
                        crate::platform::binding_tier_3(&device),
                        super::enhanced_barriers(&device).is_ok(),
                    )
                })
        });
        let Some(at) = at else {
            tracing::warn!(target: "coroq_gpu::host", "host adapter: no compatible adapter in high-performance order; Windows' default taken");
            return None;
        };
        let (_, desc) = &order[at];
        let is_default = default_luid.is_some_and(|l| same(l, desc.AdapterLuid));
        tracing::info!(
            target: "coroq_gpu::host",
            ranked,
            probes,
            features = probe_all,
            "host adapter: {} (high-performance order, index {at}{}; COROQ_ADAPTER=default takes Windows' default)",
            describe(desc),
            if is_default { ", Windows' default too" } else { ", NOT Windows' default: its primary display or this program's graphics preference names another" }
        );
        Some(desc.AdapterLuid)
    }
}

pub(crate) fn display_elsewhere(hwnd: HWND, device: LUID) -> Option<bool> {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let factory = CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        for i in 0.. {
            let Ok(a) = factory.EnumAdapters1(i) else {
                break;
            };
            for j in 0.. {
                let Ok(o) = a.EnumOutputs(j) else { break };
                let Ok(od) = o.GetDesc() else { continue };
                if od.Monitor != monitor {
                    continue;
                }
                return a.GetDesc1().ok().map(|d| !same(d.AdapterLuid, device));
            }
        }
        None
    }
}

pub(crate) fn display_line(hwnd: HWND, device: LUID) -> String {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)) else {
            return "the display's card not known (no DXGI factory)".to_owned();
        };
        for i in 0.. {
            let Ok(a) = factory.EnumAdapters1(i) else {
                break;
            };
            for j in 0.. {
                let Ok(o) = a.EnumOutputs(j) else { break };
                let Ok(od) = o.GetDesc() else { continue };
                if od.Monitor != monitor {
                    continue;
                }
                let Ok(d) = a.GetDesc1() else { break };
                return if same(d.AdapterLuid, device) {
                    format!(
                        "the window's display is on the device's card ({})",
                        describe(&d)
                    )
                } else {
                    format!(
                        "the window's display is on ANOTHER card, {}: Windows copies every picture there from the device's card (a display plugged into the processor's graphics, or a hybrid PC)",
                        describe(&d)
                    )
                };
            }
        }
        "the window's display found on no adapter's outputs".to_owned()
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

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{E_NOINTERFACE, LUID};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Error, HRESULT, Interface};

use super::sheet::Sheet;

type Table = IDXGIAdapter4_Vtbl;

struct Posed {
    real: &'static Table,
    sheet: &'static Sheet,
    luid: LUID,
    software: bool,
    own_memory: u64,
    name: String,
}

static POSED: OnceLock<Posed> = OnceLock::new();

pub(super) fn software() -> bool {
    POSED.get().is_some_and(|posed| posed.software)
}

pub(super) fn real_memory() -> Option<u64> {
    POSED.get().map(|posed| posed.own_memory)
}

pub(super) fn real_name() -> &'static str {
    POSED.get().map_or("this PC's card", |posed| posed.name.as_str())
}

fn first() -> windows::core::Result<IDXGIAdapter1> {
    unsafe { CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))?.EnumAdapters1(0) }
}

pub(super) fn pose(chosen: Option<&IDXGIAdapter1>, sheet: &'static Sheet) -> windows::core::Result<()> {
    if POSED.get().is_some() {
        return Ok(());
    }
    let adapter = chosen.map_or_else(first, |adapter| Ok(adapter.clone()))?;
    let desc = unsafe { adapter.GetDesc1() }?;
    let newest = adapter.cast::<IDXGIAdapter4>()?;
    if newest.as_raw() != adapter.as_raw() {
        return Err(Error::new(E_NOINTERFACE, "card simulation: the adapter's newest interface is another object"));
    }
    let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
    unsafe {
        super::device::replace::<Table>(adapter.as_raw(), |table, real| {
            let posed = Posed {
                real,
                sheet,
                luid: desc.AdapterLuid,
                software: crate::host::adapter::software(&desc),
                own_memory: desc.DedicatedVideoMemory as u64,
                name: String::from_utf16_lossy(&desc.Description[..len]),
            };
            if POSED.set(posed).is_err() {
                return;
            }
            table.GetDesc3 = get_desc3;
            let third = &mut table.base__;
            third.QueryVideoMemoryInfo = query_video_memory_info;
            let second = &mut third.base__;
            second.GetDesc2 = get_desc2;
            let first = &mut second.base__;
            first.GetDesc1 = get_desc1;
            first.base__.GetDesc = get_desc;
        })
    }
}

fn posed() -> &'static Posed {
    POSED.get().expect("the posed adapter")
}

unsafe fn of_card(posed: &Posed, this: *mut c_void) -> bool {
    let mut desc = DXGI_ADAPTER_DESC::default();
    let told = unsafe { (posed.real.base__.base__.base__.base__.GetDesc)(this, &mut desc) };
    told.is_ok() && desc.AdapterLuid.LowPart == posed.luid.LowPart && desc.AdapterLuid.HighPart == posed.luid.HighPart
}

unsafe fn answered(told: HRESULT, desc: *mut DXGI_ADAPTER_DESC) -> HRESULT {
    let posed = posed();
    let Some(desc) = (unsafe { desc.as_mut() }).filter(|desc| told.is_ok() && desc.AdapterLuid == posed.luid) else {
        return told;
    };
    let sheet = posed.sheet;
    desc.Description = [0; 128];
    for (slot, unit) in desc.Description.iter_mut().zip(sheet.name.encode_utf16()) {
        *slot = unit;
    }
    (desc.VendorId, desc.DeviceId) = (sheet.vendor, sheet.device);
    desc.DedicatedVideoMemory = (sheet.own_mb << 20) as usize;
    desc.DedicatedSystemMemory = 0;
    if sheet.offer.shared_memory {
        desc.SharedSystemMemory = (sheet.shared_mb << 20) as usize;
    }
    told
}

unsafe extern "system" fn get_desc(this: *mut c_void, desc: *mut DXGI_ADAPTER_DESC) -> HRESULT {
    unsafe { answered((posed().real.base__.base__.base__.base__.GetDesc)(this, desc), desc) }
}

unsafe extern "system" fn get_desc1(this: *mut c_void, desc: *mut DXGI_ADAPTER_DESC1) -> HRESULT {
    unsafe { answered((posed().real.base__.base__.base__.GetDesc1)(this, desc), desc.cast()) }
}

unsafe extern "system" fn get_desc2(this: *mut c_void, desc: *mut DXGI_ADAPTER_DESC2) -> HRESULT {
    unsafe { answered((posed().real.base__.base__.GetDesc2)(this, desc), desc.cast()) }
}

unsafe extern "system" fn get_desc3(this: *mut c_void, desc: *mut DXGI_ADAPTER_DESC3) -> HRESULT {
    unsafe { answered((posed().real.GetDesc3)(this, desc), desc.cast()) }
}

unsafe extern "system" fn query_video_memory_info(
    this: *mut c_void,
    node: u32,
    group: DXGI_MEMORY_SEGMENT_GROUP,
    info: *mut DXGI_QUERY_VIDEO_MEMORY_INFO,
) -> HRESULT {
    let posed = posed();
    let told = unsafe { (posed.real.base__.QueryVideoMemoryInfo)(this, node, group, info) };
    if posed.software
        && told.is_ok()
        && let Some(info) = unsafe { info.as_mut() }
        && unsafe { of_card(posed, this) }
    {
        info.Budget = match (group, posed.sheet.offer.shared_memory) {
            (DXGI_MEMORY_SEGMENT_GROUP_LOCAL, _) => posed.sheet.budget_mb << 20,
            (_, true) => 0,
            (_, false) => info.Budget,
        };
        info.AvailableForReservation = info.Budget / 2;
    }
    told
}

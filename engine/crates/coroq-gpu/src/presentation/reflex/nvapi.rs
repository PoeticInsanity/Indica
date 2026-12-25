// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Api, Calls, LatencyResult, Marker, SleepMode};
use std::ffi::c_void;
use windows::core::{Interface, w};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW, LoadLibraryW,
};

pub(super) type Query = unsafe extern "C" fn(u32) -> *mut c_void;
type Initialize = unsafe extern "C" fn() -> i32;
type Configure = unsafe extern "C" fn(*mut c_void, *mut SleepMode) -> i32;
type Sleep = unsafe extern "C" fn(*mut c_void) -> i32;
type SetMarker = unsafe extern "C" fn(*mut c_void, *mut Marker) -> i32;
type Latency = unsafe extern "C" fn(*mut c_void, *mut LatencyResult) -> i32;

fn from_system() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_NVAPI_SYSTEM32").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "NVAPI: {} (COROQ_NVAPI_SYSTEM32)",
            if on {
                "nvapi64.dll and what it needs are loaded from the system folder only"
            } else {
                "nvapi64.dll is loaded with the plain search, which starts in the program's folder"
            }
        );
        on
    })
}

pub(crate) fn load_nvapi() -> windows_sys::Win32::Foundation::HMODULE {
    let name = w!("nvapi64.dll").as_ptr();
    unsafe {
        if from_system() {
            LoadLibraryExW(name, std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32)
        } else {
            LoadLibraryW(name)
        }
    }
}

pub(super) fn interface() -> Result<Query, String> {
    unsafe {
        let library = load_nvapi();
        if library.is_null() {
            return Err("no nvapi64.dll: the card's driver is not NVIDIA's".into());
        }
        let symbol = GetProcAddress(library, c"nvapi_QueryInterface".as_ptr().cast())
            .ok_or("nvapi64.dll has no nvapi_QueryInterface")?;
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            Query,
        >(symbol))
    }
}

pub(super) fn function(query: Query, id: u32, name: &str) -> Result<*mut c_void, String> {
    let address = unsafe { query(id) };
    if address.is_null() { Err(format!("NVAPI has no {name}")) } else { Ok(address) }
}

pub(super) fn initialize(query: Query) -> Result<(), String> {
    let address = function(query, 0x0150_E828, "NvAPI_Initialize")?;
    let initialize = unsafe { std::mem::transmute::<*mut c_void, Initialize>(address) };
    match unsafe { initialize() } {
        0 => Ok(()),
        status => Err(format!("NvAPI_Initialize: status {status}")),
    }
}

pub(crate) fn functions<const N: usize>(wanted: [(u32, &str); N]) -> Result<[*mut c_void; N], String> {
    let query = interface()?;
    let mut found = [std::ptr::null_mut(); N];
    for (to, (id, name)) in found.iter_mut().zip(wanted) {
        *to = function(query, id, name)?;
    }
    initialize(query)?;
    Ok(found)
}

pub(super) fn load(host: &crate::host::Host) -> Result<Api, String> {
    let vendor = crate::host::vendor();
    if vendor != 0 && vendor != crate::host::vendor_profile::NVIDIA {
        return Err(format!("Reflex needs an NVIDIA card (this adapter is vendor {vendor:#06x})"));
    }
    Ok(Api { device: host.device.as_raw() as usize, calls: calls()? })
}

pub(super) fn calls() -> Result<Calls, String> {
    let query = interface()?;
    let entry = |id, name: &str| function(query, id, name);
    let calls = unsafe {
        let set_sleep_mode = std::mem::transmute::<*mut c_void, Configure>(entry(
            0xAC1C_A9E0,
            "NvAPI_D3D_SetSleepMode",
        )?);
        let sleep =
            std::mem::transmute::<*mut c_void, Sleep>(entry(0x852C_D1D2, "NvAPI_D3D_Sleep")?);
        let marker = std::mem::transmute::<*mut c_void, SetMarker>(entry(
            0xD998_4C05,
            "NvAPI_D3D_SetLatencyMarker",
        )?);
        let latency = entry(0x1A58_7F9C, "NvAPI_D3D_GetLatency")
            .ok()
            .map(|address| std::mem::transmute::<*mut c_void, Latency>(address));
        Calls::Nvapi { set_sleep_mode, sleep, marker, latency }
    };
    initialize(query)?;
    Ok(calls)
}

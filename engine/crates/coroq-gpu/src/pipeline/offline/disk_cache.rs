// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{Interface, PCSTR, w};

const NVAPI_INITIALIZE: u32 = 0x0150_E828;
const NVAPI_D3D1X_DISABLE_SHADER_DISK_CACHE: u32 = 0xD0CB_CA7D;

pub(super) fn disable(device: &ID3D12Device) -> Result<i32, String> {
    type QueryInterface = unsafe extern "C" fn(u32) -> *mut c_void;
    type Initialize = unsafe extern "C" fn() -> i32;
    type DisableShaderDiskCache = unsafe extern "C" fn(*mut c_void) -> i32;
    unsafe {
        let dll = LoadLibraryExW(w!("nvapi64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| e.to_string())?;
        let query = GetProcAddress(dll, PCSTR::from_raw(c"nvapi_QueryInterface".as_ptr().cast()))
            .ok_or("nvapi_QueryInterface is missing")?;
        let query = std::mem::transmute::<unsafe extern "system" fn() -> isize, QueryInterface>(query);
        let initialize = query(NVAPI_INITIALIZE);
        let disable = query(NVAPI_D3D1X_DISABLE_SHADER_DISK_CACHE);
        if initialize.is_null() || disable.is_null() {
            return Err("NvAPI_D3D1x_DisableShaderDiskCache is not exported".to_owned());
        }
        let status = std::mem::transmute::<*mut c_void, Initialize>(initialize)();
        if status != 0 {
            return Err(format!("NvAPI_Initialize returned {status}"));
        }
        Ok(std::mem::transmute::<*mut c_void, DisableShaderDiskCache>(disable)(device.as_raw()))
    }
}

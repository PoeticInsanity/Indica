// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::CString;

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter1;
use windows::core::PCSTR;

const NAMED: &str = "COROQ_TEST_RUNTIME";

pub(crate) fn named() -> bool {
    std::env::var_os(NAMED).is_some()
}

pub(crate) fn device(adapter: &IDXGIAdapter1) -> ID3D12Device {
    let named = std::env::var(NAMED).expect(NAMED);
    let (version, folder) = named.split_once(' ').expect("the SDK's version, a space, its folder from the tests' program");
    let (version, folder) = (version.parse().expect("the SDK's version"), CString::new(folder).expect("its folder"));
    unsafe {
        let mut sdk: Option<ID3D12SDKConfiguration1> = None;
        D3D12GetInterface(&CLSID_D3D12SDKConfiguration, &mut sdk).expect("the choice of a runtime");
        let sdk = sdk.expect("the choice of a runtime");
        let factory: ID3D12DeviceFactory = sdk.CreateDeviceFactory(version, PCSTR(folder.as_ptr().cast())).expect("that runtime");
        let mut device: Option<ID3D12Device> = None;
        factory.CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device of that runtime");
        device.expect("a device of that runtime")
    }
}

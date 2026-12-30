// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::CString;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter1;
use windows::core::PCSTR;

const NAMED: &str = "COROQ_TEST_RUNTIME";
const SHIPPED: &str = "shipped";
const SHIPPED_VERSION: u32 = 620;

pub(crate) fn named() -> bool {
    std::env::var_os(NAMED).is_some()
}

fn from_folder_to(from: &Path, to: &Path) -> Option<PathBuf> {
    let [from, to] = [from, to].map(|path| path.components().collect::<Vec<Component>>());
    let alike = from.iter().zip(&to).take_while(|(from, to)| from.as_os_str().eq_ignore_ascii_case(to.as_os_str())).count();
    let up = from[alike..].iter().map(|_| Component::ParentDir);
    (alike > 0).then(|| up.chain(to[alike..].iter().copied()).collect())
}

fn asked(named: &str) -> (u32, CString) {
    if named == SHIPPED {
        let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).expect("the tree").join("bin/native/D3D12");
        let program = std::env::current_exe().expect("the tests' program");
        let folder = from_folder_to(program.parent().expect("its folder"), &shipped).expect("the tests and the tree on one drive");
        return (SHIPPED_VERSION, CString::new(format!("{}\\", folder.display())).expect("its folder"));
    }
    let (version, folder) = named.split_once(' ').expect("\"shipped\", or the SDK's version, a space, its folder from the tests' program");
    (version.parse().expect("the SDK's version"), CString::new(folder).expect("its folder"))
}

pub(super) fn factory() -> &'static ID3D12DeviceFactory {
    static FACTORY: OnceLock<ID3D12DeviceFactory> = OnceLock::new();
    FACTORY.get_or_init(|| unsafe {
        let (version, folder) = asked(&std::env::var(NAMED).expect(NAMED));
        let mut sdk: Option<ID3D12SDKConfiguration1> = None;
        D3D12GetInterface(&CLSID_D3D12SDKConfiguration, &mut sdk).expect("the choice of a runtime");
        let sdk = sdk.expect("the choice of a runtime");
        sdk.CreateDeviceFactory(version, PCSTR(folder.as_ptr().cast())).unwrap_or_else(|e| panic!("{version} {folder:?}: {e}"))
    })
}

pub(crate) fn device(adapter: &IDXGIAdapter1) -> ID3D12Device {
    let mut device: Option<ID3D12Device> = None;
    unsafe { factory().CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device) }.expect("a device of that runtime");
    device.expect("a device of that runtime")
}

#[test]
fn a_folder_is_named_from_that_of_the_tests_program() {
    let from = |from: &str, to: &str| from_folder_to(Path::new(from), Path::new(to)).map(|path| path.display().to_string());
    assert_eq!(from(r"C:\A tree\engine\target\release\deps", r"c:\a tree\bin\native").as_deref(), Some(r"..\..\..\..\bin\native"));
    assert_eq!(from(r"C:\built\deps", r"C:\tree\bin").as_deref(), Some(r"..\..\tree\bin"));
    assert_eq!(from(r"C:\built", r"C:\tree\bin"), None);
}

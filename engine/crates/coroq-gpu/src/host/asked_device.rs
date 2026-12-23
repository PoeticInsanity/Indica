// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4};

const DEVICE: &str = "COROQ_HOST_DEVICE";
const WARP: &str = "COROQ_D3D12_WARP";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Card,
    Software,
    Nothing,
}

fn asked_by(device: Option<&str>, warp: Option<&str>) -> Asked {
    if device.map(str::trim) == Some("0") {
        Asked::Nothing
    } else if warp.map(str::trim) == Some("1") {
        Asked::Software
    } else {
        Asked::Card
    }
}

pub(crate) fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(DEVICE).ok().as_deref(), std::env::var(WARP).ok().as_deref());
        match asked {
            Asked::Card => {}
            Asked::Software => {
                tracing::info!(target: "coroq_gpu::host", "host device: Windows' software card and no other ({WARP}=1, for tests)");
            }
            Asked::Nothing => tracing::info!(target: "coroq_gpu::host", "host device: none is made ({DEVICE}=0, for tests)"),
        }
        asked
    })
}

pub(crate) fn software() -> windows::core::Result<IDXGIAdapter1> {
    unsafe { CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))?.EnumWarpAdapter() }
}

pub(super) fn software_luid() -> Option<LUID> {
    let warp = software().ok()?;
    unsafe { warp.GetDesc1() }.ok().map(|desc| desc.AdapterLuid)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::super::adapter;
    use super::*;

    const CHILD: &str = "COROQ_TEST_ASKED_DEVICE";

    fn alone(name: &str, set: &[(&str, &str)]) -> bool {
        if std::env::var_os(CHILD).is_some() {
            return true;
        }
        let filter = format!("{}::{name}", module_path!().split_once("::").expect("a module").1);
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", &filter, "--nocapture", "--test-threads=1"])
            .env_remove(DEVICE)
            .env_remove(WARP)
            .env(CHILD, "1")
            .envs(set.iter().copied())
            .output()
            .expect("the test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && said.contains("1 passed"),
            "{}\n{said}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        false
    }

    #[test]
    fn the_graphics_card_is_used_unless_a_test_asks_otherwise() {
        for (device, warp) in [(None, None), (Some("1"), None), (Some(""), Some("0")), (None, Some(""))] {
            assert_eq!(asked_by(device, warp), Asked::Card, "{device:?} {warp:?}");
        }
        assert_eq!(asked_by(None, Some(" 1 ")), Asked::Software);
        assert_eq!(asked_by(Some("0"), None), Asked::Nothing);
        assert_eq!(asked_by(Some("0"), Some("1")), Asked::Nothing);
    }

    #[test]
    fn no_card_is_made_nor_looked_at() {
        if !alone("no_card_is_made_nor_looked_at", &[(DEVICE, "0")]) {
            return;
        }
        assert!(crate::host::host().is_none() && crate::host::made().is_none());
        assert_eq!((crate::host::vendor(), adapter::device_luid()), (0, None));
        assert!(!adapter::cards_tried());
    }

    #[test]
    fn the_software_card_is_the_only_one_opened() {
        if !alone("the_software_card_is_the_only_one_opened", &[(WARP, "1")]) {
            return;
        }
        let host = crate::host::host().expect("Windows' software card");
        let made = unsafe { host.device.GetAdapterLuid() };
        let desc = unsafe { host.adapter.as_ref().expect("its adapter").GetDesc1() }.expect("its description");
        assert!(adapter::software(&desc) && desc.AdapterLuid == made);
        assert_eq!(adapter::device_luid(), Some(made));
        assert!(!adapter::cards_tried());
    }
}

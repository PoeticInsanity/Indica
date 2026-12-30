// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::core::HSTRING;

const DEVICE: &str = "COROQ_HOST_DEVICE";
const WARP: &str = "COROQ_D3D12_WARP";
const WARP_FILE: &str = "COROQ_D3D12_WARP_DLL";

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
                let file = std::env::var(WARP_FILE).unwrap_or_default();
                tracing::info!(target: "coroq_gpu::host", file, "host device: the software card and no other ({WARP}=1, for tests); Windows' own, unless {WARP_FILE} names a file");
            }
            Asked::Nothing => tracing::info!(target: "coroq_gpu::host", "host device: none is made ({DEVICE}=0, for tests)"),
        }
        asked
    })
}

fn load_software() -> windows::core::Result<()> {
    static LOADED: OnceLock<windows::core::Result<()>> = OnceLock::new();
    let load = || {
        let Some(file) = std::env::var_os(WARP_FILE).filter(|file| !file.is_empty()) else { return Ok(()) };
        unsafe { LoadLibraryW(&HSTRING::from(file.as_os_str())) }?;
        Ok(())
    };
    LOADED.get_or_init(load).clone()
}

pub(crate) fn software() -> windows::core::Result<IDXGIAdapter1> {
    load_software().inspect_err(|e| {
        tracing::error!(target: "coroq_gpu::host", error = %e, "host device: the software card asked for is not loaded ({WARP_FILE}, for tests)");
    })?;
    unsafe { CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))?.EnumWarpAdapter() }
}

pub(super) fn software_luid() -> Option<LUID> {
    let warp = software().ok()?;
    unsafe { warp.GetDesc1() }.ok().map(|desc| desc.AdapterLuid)
}

#[cfg(test)]
#[used]
#[unsafe(link_section = ".CRT$XCU")]
static BEFORE_THE_TESTS: extern "C" fn() = {
    extern "C" fn load() {
        if let Err(e) = load_software() {
            eprintln!("{WARP_FILE}: {e}");
        }
    }
    load
};

#[cfg(test)]
mod tests {
    use std::process::Command;

    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::core::Interface;

    use super::super::adapter;
    use super::*;

    const CHILD: &str = "COROQ_TEST_ASKED_DEVICE";
    const DRED: &str = "COROQ_D3D12_DRED";

    fn alone(name: &str, set: &[(&str, &str)]) -> bool {
        if std::env::var_os(CHILD).is_some() {
            return true;
        }
        let filter = format!("{}::{name}", module_path!().split_once("::").expect("a module").1);
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", &filter, "--nocapture", "--test-threads=1"])
            .env_remove(DEVICE)
            .env_remove(WARP)
            .env_remove(WARP_FILE)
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
    fn opened(card: &IDXGIAdapter1) -> ID3D12Device {
        let mut device: Option<ID3D12Device> = None;
        unsafe { D3D12CreateDevice(card, D3D_FEATURE_LEVEL_12_0, &mut device) }.expect("a device");
        device.expect("a device")
    }

    #[test]
    fn the_host_takes_the_device_opened_to_choose_its_card() {
        if !alone("the_host_takes_the_device_opened_to_choose_its_card", &[(WARP, "1"), (DRED, "0")]) {
            return;
        }
        let first = opened(&software().expect("Windows' software card"));
        let same = first.as_raw();
        adapter::hold(first);
        let host = crate::host::host().expect("the host device");
        assert_eq!(host.device.as_raw(), same, "one device a card, whoever asks for it");
        assert!(!adapter::let_go(), "the host alone keeps it");
    }

    #[test]
    fn a_card_lost_before_the_host_has_it_is_opened_again() {
        if !alone("a_card_lost_before_the_host_has_it_is_opened_again", &[(WARP, "1")]) {
            return;
        }
        let first = opened(&software().expect("Windows' software card"));
        unsafe { first.cast::<ID3D12Device5>().expect("a device that can be removed").RemoveDevice() };
        unsafe { first.GetDeviceRemovedReason() }.expect_err("lost");
        adapter::hold(first);
        let host = crate::host::host().expect("the host device");
        unsafe { host.device.GetDeviceRemovedReason() }.expect("a device that works");
        assert!(!adapter::let_go());
    }

    #[test]
    fn a_lost_card_says_its_state_without_any_trace() {
        if !alone("a_lost_card_says_its_state_without_any_trace", &[(WARP, "1"), (DRED, "0")]) {
            return;
        }
        let host = crate::host::host().expect("the software card");
        unsafe { host.device.cast::<ID3D12Device5>().expect("a device that can be removed").RemoveDevice() };
        let state = super::super::dred::device_state(&host.device);
        let told = host.removal_data(&[], super::super::mesh_trail::Scope::Flights(&[]));
        println!("{told}");
        assert_eq!(state.is_some(), host.device.cast::<ID3D12DeviceRemovedExtendedData2>().is_ok());
        assert_eq!(told.contains("Windows says of the card: "), state.is_some(), "{told}");
    }

    #[test]
    fn a_lost_card_says_first_where_it_stopped() {
        if !alone("a_lost_card_says_first_where_it_stopped", &[(WARP, "1"), (DRED, "0"), ("COROQ_NAME_OBJECTS", "1")]) {
            return;
        }
        let host = crate::host::host().expect("the software card");
        let commands = [D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER, D3D12_AUTO_BREADCRUMB_OP_DISPATCH, D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER];
        let left = [(3u32, Some(&host.queues[0])), (0, Some(&host.copy_queue)), (1, Some(&host.queues[0])), (0, None)];
        let mut nodes: Vec<D3D12_AUTO_BREADCRUMB_NODE> = left
            .iter()
            .map(|(done, queue)| D3D12_AUTO_BREADCRUMB_NODE {
                pCommandQueue: std::mem::ManuallyDrop::new(queue.cloned()),
                BreadcrumbCount: commands.len() as u32,
                pLastBreadcrumbValue: done,
                pCommandHistory: commands.as_ptr(),
                ..Default::default()
            })
            .collect();
        for n in 1..nodes.len() {
            nodes[n - 1].pNext = &raw const nodes[n];
        }
        let (_lease, small) = host.open_small_list(false).expect("a list of ours");
        crate::diag::card_time::open_engine_list_timing(&small, false, "layer: a list of the test");
        let mut name = [0u16; 64];
        let mut bytes = size_of_val(&name) as u32;
        unsafe { small.GetPrivateData(&windows::Win32::Graphics::Direct3D::WKPDID_D3DDebugObjectNameW, &mut bytes, Some(name.as_mut_ptr().cast())) }
            .expect("its name");
        nodes[1].pCommandListDebugNameW = windows::core::PCWSTR(name.as_ptr());
        let mut sections = Vec::new();
        let told = unsafe { host.lists_left(nodes.as_ptr(), &[], None, &mut sections, None, None) };
        let [barrier, dispatch, _] = commands.map(|op| op.0);
        let counted = "breadcrumbs of 4 lists: 1 stopped part way (1 on the graphics queue), \
                       2 not begun (1 on the copy queue, 1 on no queue), 1 done";
        let stopped = format!(
            "a list stopped at command 1 of 3 (op {dispatch}) on the graphics queue, \
             commands 1..2 between its barriers:; command 1 (op {dispatch}): no marker"
        );
        let [copy, none] = ["the copy queue", "no queue"].map(|queue| format!("a list not begun, of 3 commands (op {barrier} first), on {queue}"));
        let copy = format!("{copy}, \"layer: a list of the test\"");
        assert_eq!(told, format!("; {counted}; {stopped}; {copy}; {none}"));
        let by_queue = [("the graphics queue", " 3/3, 1/3"), ("the copy queue", " 0/3"), ("no queue", " 0/3")];
        let by_queue = by_queue.map(|(queue, lists)| format!("breadcrumbs on {queue}, commands done of each list:{lists}"));
        assert_eq!(sections, [vec![counted.to_owned(), stopped, copy, none], by_queue.to_vec()].concat());
        nodes.iter_mut().for_each(|node| unsafe { std::mem::ManuallyDrop::drop(&mut node.pCommandQueue) });
    }

    #[test]
    fn a_stopped_list_has_its_names_without_the_flights() {
        if !alone("a_stopped_list_has_its_names_without_the_flights", &[(WARP, "1"), (DRED, "1")]) {
            return;
        }
        let host = crate::host::host().expect("the software card");
        let [marker, work] = [D3D12_AUTO_BREADCRUMB_OP_SETMARKER, D3D12_AUTO_BREADCRUMB_OP_DISPATCH];
        let commands = [marker, work, D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER, marker, work];
        let list = host.new_list().expect("a list");
        let native: ID3D12GraphicsCommandList = list.list.direct_list().cast().expect("its commands");
        let done = 4;
        let mut node = D3D12_AUTO_BREADCRUMB_NODE {
            pCommandList: std::mem::ManuallyDrop::new(Some(native)),
            BreadcrumbCount: commands.len() as u32,
            pLastBreadcrumbValue: &raw const done,
            pCommandHistory: commands.as_ptr(),
            ..Default::default()
        };
        let told = |node: &D3D12_AUTO_BREADCRUMB_NODE| {
            let mut sections = Vec::new();
            unsafe { host.lists_left(node, &[], None, &mut sections, None, None) };
            sections.swap_remove(1)
        };
        let of = |what: &str, name: &str| {
            format!("a list stopped at command 4 of 5 (op {0}) on no queue{what}, commands 3..5 between its barriers:; command 4 (op {0}): {name}", work.0)
        };
        list.note_mesh(|| "the first".to_owned(), None);
        assert_eq!(told(&node), of(", 1 names noted for its 2 markers: none told", "no marker"));
        list.note_mesh(|| "the second".to_owned(), None);
        assert_eq!(told(&node), of("", "the second"));
        drop(list);
        assert_eq!(told(&node), of("", "no marker"));
        unsafe { std::mem::ManuallyDrop::drop(&mut node.pCommandList) };
    }

    fn loaded_from() -> String {
        use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
        let mut name = [0; 260];
        let module = unsafe { GetModuleHandleW(windows::core::w!("d3d10warp.dll")) }.expect("a software card");
        let len = unsafe { GetModuleFileNameW(Some(module), &mut name) } as usize;
        String::from_utf16_lossy(&name[..len])
    }

    #[test]
    fn a_software_card_is_loaded_from_the_file_asked_for() {
        let file = std::env::temp_dir().join(format!("coroq-warp-{}", std::process::id())).join("d3d10warp.dll");
        if std::env::var_os(CHILD).is_none() {
            let windows = std::path::Path::new(&std::env::var_os("SystemRoot").expect("Windows")).join("System32/d3d10warp.dll");
            std::fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
            std::fs::copy(windows, &file).expect("a copy of Windows' software card");
        }
        let asked = [(WARP, "1"), (WARP_FILE, file.to_str().expect("a path"))];
        if !alone("a_software_card_is_loaded_from_the_file_asked_for", &asked) {
            std::fs::remove_dir_all(file.parent().expect("a folder")).expect("removed");
            return;
        }
        assert_eq!(loaded_from().to_lowercase(), std::env::var(WARP_FILE).expect("the file").to_lowercase());
    }

    #[test]
    fn a_software_card_that_is_not_there_is_no_other_one() {
        let asked = [(WARP, "1"), (WARP_FILE, "no-such-folder/d3d10warp.dll")];
        if !alone("a_software_card_that_is_not_there_is_no_other_one", &asked) {
            return;
        }
        assert!(software().is_err() && crate::host::host().is_none());
    }
}

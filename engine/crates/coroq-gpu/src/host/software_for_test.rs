// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::marker::PhantomData;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4};

use super::layer_for_test;

struct Held {
    times: usize,
    turn: Option<MutexGuard<'static, ()>>,
}

thread_local! {
    static HELD: RefCell<Held> = const { RefCell::new(Held { times: 0, turn: None }) };
}

pub(crate) struct Alone(PhantomData<MutexGuard<'static, ()>>);

pub(crate) fn software_device_alone() -> Alone {
    static ONE: Mutex<()> = Mutex::new(());
    HELD.with_borrow_mut(|held| {
        if held.times == 0 {
            held.turn = Some(ONE.lock().unwrap_or_else(PoisonError::into_inner));
        }
        held.times += 1;
    });
    Alone(PhantomData)
}

impl Drop for Alone {
    fn drop(&mut self) {
        HELD.with_borrow_mut(|held| {
            held.times -= 1;
            if held.times == 0 {
                held.turn = None;
            }
        });
    }
}

pub(crate) struct SoftwareDevice {
    device: ID3D12Device,
    pub(crate) adapter: IDXGIAdapter1,
    _alone: Alone,
}

impl Deref for SoftwareDevice {
    type Target = ID3D12Device;

    fn deref(&self) -> &ID3D12Device {
        &self.device
    }
}

pub(crate) fn software_device() -> SoftwareDevice {
    let alone = software_device_alone();
    layer_for_test::over_a_card_of_the_tests_own();
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 = factory.EnumWarpAdapter().expect("WARP");
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("a device");
        let device = device.expect("a device");
        layer_for_test::tells(&device);
        SoftwareDevice { device, adapter, _alone: alone }
    }
}

#[test]
fn the_software_card_is_one_tests_until_it_lets_go_of_all_it_opened() {
    let first = software_device();
    let second = software_device();
    std::thread::scope(|threads| {
        let (tell, told) = mpsc::channel();
        threads.spawn(move || {
            let _opened = software_device();
            tell.send(()).expect("the test is there");
        });
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err(), "two tests at once");
        drop(first);
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err(), "let go while a device is still there");
        drop(second);
        told.recv_timeout(Duration::from_secs(60)).expect("its turn");
    });
}

#[test]
fn a_test_opens_the_software_card_by_software_device() {
    const OPENS: [&str; 2] = [concat!("EnumWarp", "Adapter("), concat!("of_the_", "tests(")];
    const ANOTHER_WAY: [&str; 20] = [
        "diag/card_time/costs.rs",
        "host/adapter.rs",
        "host/asked_device.rs",
        "host/buffers.rs",
        "host/card_as/tests.rs",
        "host/compute_queue/deferred_record/copy_rows/tests.rs",
        "host/compute_queue/deferred_record/ordered/tests.rs",
        "host/mod.rs",
        "host/software_for_test.rs",
        "host/zero_probe.rs",
        "memory/fed_heap/frame_pages/tests/times.rs",
        "memory/heaps/costs.rs",
        "memory/shadow.rs",
        "pipeline/amd/pictures.rs",
        "pipeline/host/emulated/tests/drawn.rs",
        "pipeline/host/mesh_fold/tests.rs",
        "pipeline/sampler_order.rs",
        "pipeline/shader_replace/wave64/on_warp.rs",
        "raytracing/structures/broken_shapes.rs",
        "submission/draw/city/card.rs",
    ];
    fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).expect("a folder of the sources") {
            let path = entry.expect("a file of the sources").path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                found.push(path);
            }
        }
    }
    let folder = std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| env!("CARGO_MANIFEST_DIR").into(), PathBuf::from);
    let root = folder.join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut open: Vec<String> = files
        .iter()
        .filter(|file| {
            let text = std::fs::read_to_string(file).expect("a file of the sources");
            OPENS.iter().any(|call| text.contains(call))
        })
        .map(|file| file.strip_prefix(&root).expect("below the sources").to_string_lossy().replace('\\', "/"))
        .collect();
    open.sort();
    assert_eq!(open, ANOTHER_WAY, "crate::host::software_device() opens it and keeps the other tests off it");
}

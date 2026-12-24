// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::{D3D12_COMMAND_LIST_TYPE_DIRECT, ID3D12CommandAllocator, ID3D12GraphicsCommandList};

use super::*;
use crate::presentation::upscale::{ngx_for_test, rr};
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const AGAIN: &str = "COROQ_REFUSED_AGAIN_MS";
const FIRST: Duration = Duration::from_millis(200);
const LONG_ENOUGH: Duration = Duration::from_secs(3);
const RENDER: [u32; 2] = [320, 180];
const OUTPUT: [u32; 2] = [640, 360];

fn context() -> Context {
    Context {
        recovery: Default::default(),
        flags: 0,
        max_render: RENDER,
        max_upscale: OUTPUT,
        feature: Mutex::new(None),
        spare: Mutex::new(None),
        ahead: crate::presentation::upscale::ahead::Ahead::of("DLSS"),
        refused: Mutex::new(None),
        dispatches: AtomicU64::new(0),
        idle: Mutex::new(spare::Idle::default()),
        remake: Mutex::new(spare::Remake::default()),
        fsr: None,
        xess: None,
        spatial: false,
    }
}

fn within<T>(time: Duration, mut there: impl FnMut() -> Option<T>) -> Option<(T, Duration)> {
    let since = Instant::now();
    while since.elapsed() < time {
        if let Some(found) = there() {
            return Some((found, since.elapsed()));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

fn plays() {
    crate::host::install_warp();
    let host = crate::host::host().expect("a device");
    ngx_for_test::takes_the_place_of_nvidias();
    let ngx = ngx().expect("the stand-in");
    let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
    let allocator: ID3D12CommandAllocator = unsafe { host.device.CreateCommandAllocator(kind) }.expect("an allocator");
    let list: ID3D12GraphicsCommandList = unsafe { host.device.CreateCommandList(0, kind, &allocator, None) }.expect("a list");
    let ctx = context();
    let asks = |kind| take_feature(ngx, &ctx, list.as_raw(), kind, RENDER, RENDER, OUTPUT, true).feature;
    let again = asked_again::on();

    ngx_for_test::refuses_to_make(2);
    assert!(asks(Kind::Super).is_none(), "refused");
    assert!(asks(Kind::Super).is_none() && ngx_for_test::left_to_refuse() == 1, "it is not asked at each frame");
    let back = within(LONG_ENOUGH, || asks(Kind::Super)).map(|(_, after)| after);
    println!("Super Resolution is back after {back:?}");
    assert_eq!(back.is_some(), again);
    assert!(back.is_none_or(|after| after >= 2 * FIRST));

    ngx_for_test::refuses_to_make(0);
    let ctx = context();
    let asks = |kind| take_feature(ngx, &ctx, list.as_raw(), kind, RENDER, RENDER, OUTPUT, true).feature;
    assert!(asks(Kind::Super).is_some());
    ngx_for_test::refuses_to_make(1);
    let created = CREATED.load(Relaxed);
    assert!(asks(Kind::Reconstruction).is_none(), "refused");
    assert!(rr::ended_for_the_run(), "Super Resolution answers");
    assert!(asks(Kind::Super).is_some());
    assert_eq!(CREATED.load(Relaxed) - created, u64::from(!again), "Super Resolution's feature stays where it was");
    let back = within(LONG_ENOUGH, || (!rr::ended_for_the_run()).then_some(())).map(|(_, after)| after);
    println!("Ray Reconstruction may be asked for again after {back:?}");
    assert_eq!(back.is_some(), again);
    if again {
        assert!(within(LONG_ENOUGH, || asks(Kind::Reconstruction)).is_some(), "it is made");
    }
}

#[test]
fn an_upscaler_that_could_not_be_made_comes_back_by_itself() {
    if is_the_child() {
        return plays();
    }
    for first in ["200", "0"] {
        let name = "an_upscaler_that_could_not_be_made_comes_back_by_itself";
        let output = a_process_for(module_path!(), name, true).env(AGAIN, first).output().expect("a process of its own");
        let [said, failed] = [&output.stdout, &output.stderr].map(|s| String::from_utf8_lossy(s).into_owned());
        println!("== {AGAIN}={first}, {}\n{said}", output.status);
        assert!(output.status.success() && said.contains("1 passed"), "{failed}");
    }
}

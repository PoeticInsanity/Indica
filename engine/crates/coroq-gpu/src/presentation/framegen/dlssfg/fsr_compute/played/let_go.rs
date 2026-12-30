// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
use windows::core::{Interface, w};

use super::*;

const LETS_GO: &str = "COROQ_SWAP_CHAIN_LET_GO";

fn hidden() -> HWND {
    let [width, height] = SIZE.map(|side| side as i32);
    let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    unsafe { CreateWindowExW(style, w!("STATIC"), w!(""), WS_POPUP, 0, 0, width, height, None, None, None, None) }.expect("a hidden window")
}

fn a_chain_for(window: HWND, queue: &ID3D12CommandQueue, waits: bool) -> windows::core::Result<SwapChain> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: SIZE[0],
        Height: SIZE[1],
        Format: FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 3,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        Flags: if waits { DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32 } else { 0 },
        ..Default::default()
    };
    unsafe {
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        factory.CreateSwapChainForHwnd(queue, window, &desc, None, None)?.cast().map(SwapChain::for_test)
    }
}

fn plays() {
    let lets_go = std::env::var(LETS_GO).as_deref() != Ok("0");
    let mut title = asking_a_stand_in();
    let (window, on_the_screen) = (hidden(), PresentQueue::for_test(title.host));
    let of_the_window = a_chain_for(window, &on_the_screen.queue, false).expect("a chain for the window");
    let elsewhere = std::mem::replace(&mut title.chain, of_the_window);
    until("the first generated picture", || title.frame(0, false).then_some(()));
    (1..6).for_each(|n| assert!(title.frame(n, false), "frame {n}"));
    let screen: ID3D12Fence = unsafe { title.host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    unsafe { on_the_screen.queue.Wait(&screen, 1) }.expect("a screen that takes no picture");
    assert!(title.frame(6, false), "its pictures wait for the screen");
    ask(0);
    assert!(!title.presents(7), "generation is off");
    assert!(held(&PRESENTING).is_some(), "the card has yet to end what was generated");
    unsafe { screen.Signal(1) }.expect("the screen takes them");
    assert!(crate::host::generator_lets_go(), "nothing keeps the title from making another");
    title.landed();
    on_the_screen.idle();
    crate::diag::present_intervals::detach();
    crate::diag::present_times::detach();
    assert_eq!(held(&PRESENTING).is_none(), lets_go);
    drop(std::mem::replace(&mut title.chain, elsewhere));
    let another = a_chain_for(window, &on_the_screen.queue, true);
    println!("let go of: {lets_go}, another chain for the same window: {:?}", another.as_ref().map(|_| ()));
    assert_eq!(another.is_ok(), lets_go);
    drop(another);
    ask(1);
    until("a generated picture on the chain of now", || title.frame(8, false).then_some(()));
    title.settled();
    title.ends();
    _ = unsafe { DestroyWindow(window) };
}

#[test]
fn once_generation_is_off_the_window_takes_another_chain() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "once_generation_is_off_the_window_takes_another_chain";
    for lets_go in ["1", "0"] {
        let (said, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", &[(SOFTWARE, "1"), (LETS_GO, lets_go)]);
        assert!(ended_well, "{LETS_GO}={lets_go}: {said}");
    }
}

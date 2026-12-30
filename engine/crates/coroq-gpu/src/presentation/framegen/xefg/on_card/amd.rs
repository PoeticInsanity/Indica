// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::core::{GUID, HRESULT, IUnknown};

use super::*;
use crate::presentation::framegen::{fsrswap, swap_maker};

const WINDOW_SLOT: usize = std::mem::offset_of!(IDXGISwapChain1_Vtbl, GetHwnd) / 8;
const WHOLE_SCREEN_SLOT: usize = std::mem::offset_of!(IDXGISwapChain1_Vtbl, GetFullscreenDesc) / 8;
const PARENT_SLOT: usize = std::mem::offset_of!(IDXGIObject_Vtbl, GetParent) / 8;
const DONE: HRESULT = HRESULT(0);

static GIVEN: OnceLock<[usize; 2]> = OnceLock::new();

fn given() -> [*mut c_void; 2] {
    GIVEN.get().expect("a window and a factory").map(|at| at as *mut c_void)
}

unsafe extern "system" fn window(_: *mut c_void, to: *mut HWND) -> HRESULT {
    unsafe { to.write(HWND(given()[0])) };
    DONE
}

unsafe extern "system" fn whole_screen(_: *mut c_void, to: *mut DXGI_SWAP_CHAIN_FULLSCREEN_DESC) -> HRESULT {
    unsafe { to.write(DXGI_SWAP_CHAIN_FULLSCREEN_DESC { Windowed: true.into(), ..Default::default() }) };
    DONE
}

unsafe extern "system" fn parent(_: *mut c_void, asked: *const GUID, to: *mut *mut c_void) -> HRESULT {
    let factory = given()[1];
    unsafe { IUnknown::from_raw_borrowed(&factory).expect("a factory").query(asked, to) }
}

pub(crate) fn a_chain_of_amds(device: &ID3D12Device, queue: &ID3D12CommandQueue) -> (IDXGISwapChain3, u32) {
    swap_maker::decide();
    assert!(fsrswap::asked(), "AMD's runtime shows the pictures of this start");
    let (factory, on, desc) = asked_for(device, queue);
    let given = unsafe { factory.CreateSwapChainForComposition(queue, &desc, None) }.expect("a swap chain without a window");
    assert!(GIVEN.set([on.0 as usize, ManuallyDrop::new(factory).as_raw() as usize]).is_ok(), "one swap chain");
    chain::with_slots(&given, |slots| {
        slots[WINDOW_SLOT] = window as *const () as usize;
        slots[WHOLE_SCREEN_SLOT] = whole_screen as *const () as usize;
        slots[PARENT_SLOT] = parent as *const () as usize;
    });
    let proxy = fsrswap::wrap(given.cast().expect("a swap chain"), queue);
    assert!(fsrswap::taken(), "AMD's runtime did not take the swap chain");
    (proxy, desc.BufferCount)
}

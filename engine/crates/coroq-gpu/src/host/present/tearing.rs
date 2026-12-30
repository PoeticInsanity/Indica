// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::HRESULT;

use crate::diag::long_send::{self, Call};
use crate::host::compute_queue::beside_present;
use crate::host::present_queue::elsewhere;
use crate::presentation::reflex::flip_config;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Timing {
    pub(super) chain_flags: DXGI_SWAP_CHAIN_FLAG,
    pub(super) interval: u32,
    pub(super) present_flags: DXGI_PRESENT,
}

impl Timing {
    pub(super) fn new(allowed: bool, supported: bool, sync: bool) -> Self {
        let tearing = allowed && supported;
        Self {
            chain_flags: if tearing {
                DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING
            } else {
                DXGI_SWAP_CHAIN_FLAG(0)
            },
            interval: u32::from(sync && !allowed),
            present_flags: if tearing {
                DXGI_PRESENT_ALLOW_TEARING
            } else {
                DXGI_PRESENT(0)
            },
        }
    }

    pub(super) fn waitable(mut self) -> Self {
        self.chain_flags |= DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
        self
    }

    fn resize_flags(self) -> DXGI_SWAP_CHAIN_FLAG {
        self.chain_flags
    }

    pub(super) fn descriptor(
        self,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
        buffers: u32,
    ) -> DXGI_SWAP_CHAIN_DESC1 {
        DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: buffers,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            Flags: self.chain_flags.0 as u32,
            ..Default::default()
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct SwapChain {
    pub(crate) raw: IDXGISwapChain3,
    pub(super) timing: Timing,
}

impl SwapChain {
    #[cfg(test)]
    pub(crate) fn for_test(raw: IDXGISwapChain3) -> SwapChain {
        SwapChain { raw, timing: Timing::new(true, false, false) }
    }

    #[cfg(test)]
    pub(super) fn is_refused_for_test(&mut self, refused: bool) {
        const MORE_THAN_WINDOWS_WAITS: u32 = 9;
        self.timing.interval = if refused { MORE_THAN_WINDOWS_WAITS } else { Timing::new(true, false, false).interval };
    }

    pub(crate) unsafe fn present(&self) -> HRESULT {
        let _timed = crate::diag::hitch::timed(crate::diag::hitch::Activity::Presents);
        crate::diag::present_way::look(&self.raw);
        elsewhere::answers(|| {
            super::warm_release::around(|| unsafe {
                flip_config::before_present();
                let _long = long_send::inside(Call::Present, "", "", 0);
                super::room::presents(|more| {
                    beside_present::present(|| self.raw.Present(self.timing.interval, self.timing.present_flags | more))
                })
            })
        })
    }

    pub(super) unsafe fn present_held(&self, vblanks: u32) -> HRESULT {
        let _timed = crate::diag::hitch::timed(crate::diag::hitch::Activity::Presents);
        crate::diag::present_way::look(&self.raw);
        elsewhere::answers(|| {
            super::warm_release::around(|| unsafe {
                flip_config::before_present();
                let interval = super::vblanks::effective_sync(self.timing.interval, vblanks);
                let _long = long_send::inside(Call::Present, "", "", 0);
                super::room::presents(|more| {
                    beside_present::present(|| self.raw.Present(interval, self.timing.present_flags | more))
                })
            })
        })
    }

    pub(super) fn vsync(&self) -> bool {
        self.timing.interval > 0
    }

    pub(super) fn tearing(&self) -> bool {
        self.timing.present_flags.contains(DXGI_PRESENT_ALLOW_TEARING)
    }

    pub(super) unsafe fn resize(
        &self,
        count: u32,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
    ) -> windows::core::Result<()> {
        unsafe {
            self.raw
                .ResizeBuffers(count, width, height, format, self.timing.resize_flags())
        }
    }
}

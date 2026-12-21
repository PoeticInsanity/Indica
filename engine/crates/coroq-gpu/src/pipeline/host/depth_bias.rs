// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

const D16_S8: u32 = 118;
const HOST_STEPS: i32 = 1 << (24 - 16);

fn asked(value: Option<&str>) -> bool {
    !matches!(value.map(|v| v.trim().to_ascii_lowercase()).as_deref(), Some("0" | "off"))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_D16_BIAS").ok().as_deref());
        tracing::info!(
            on,
            "depth bias: {} (COROQ_D16_BIAS)",
            if on {
                "a 16-bit depth target with stencil is held in 24 bits here, its pipelines' constant bias is counted \
                 in 16-bit steps as on the console"
            } else {
                "the constant bias of a 16-bit depth target with stencil is counted in the 24-bit steps of the \
                 target that holds it, 256 times smaller than on the console"
            }
        );
        on
    })
}

fn host_bias(steps: i32, scaled: bool) -> i32 {
    if scaled { steps.saturating_mul(HOST_STEPS) } else { steps }
}

#[derive(Clone, Copy, Default)]
pub(super) struct TitleBias {
    steps: i32,
    d16: bool,
}

impl TitleBias {
    pub(super) fn raster(&mut self, steps: i32) -> i32 {
        self.steps = steps;
        self.host()
    }

    pub(super) fn target(&mut self, format: u32) -> i32 {
        self.d16 = format == D16_S8;
        self.host()
    }

    fn host(self) -> i32 {
        host_bias(self.steps, self.d16 && self.steps != 0 && on())
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::D3D12_RASTERIZER_DESC;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_D24_UNORM_S8_UINT;

    use super::super::GraphicsState;
    use super::*;

    #[repr(C)]
    struct Raster {
        kind: u32,
        desc: D3D12_RASTERIZER_DESC,
    }

    fn state(depth: u32, depth_first: bool) -> GraphicsState {
        let raster = Raster {
            kind: 10,
            desc: D3D12_RASTERIZER_DESC {
                DepthBias: -4,
                DepthBiasClamp: 0.5,
                SlopeScaledDepthBias: 1.5,
                ..Default::default()
            },
        };
        let target = [16, depth];
        let mut subobjects: [(u32, *const u8); 2] =
            [(10, (&raw const raster).cast()), (16, target.as_ptr().cast())];
        if depth_first {
            subobjects.swap(0, 1);
        }
        let mut state = GraphicsState::default();
        for (kind, at) in subobjects {
            assert!(unsafe { state.read(kind, at) });
        }
        state
    }

    #[test]
    fn a_16_bit_step_is_256_steps_of_24_bits() {
        assert_eq!(host_bias(0, true), 0);
        assert_eq!(host_bias(2, true), 512);
        assert_eq!(host_bias(-4, true), -1024);
        assert_eq!(host_bias(i32::MAX, true), i32::MAX);
        assert_eq!(host_bias(i32::MIN, true), i32::MIN);
        assert_eq!(host_bias(-4, false), -4);
    }

    #[test]
    fn the_scale_is_on_unless_it_is_turned_off() {
        assert!(asked(None));
        assert!(asked(Some("1")));
        assert!(!asked(Some("0")));
        assert!(!asked(Some(" OFF ")));
    }

    #[test]
    fn only_the_constant_bias_of_a_16_bit_target_is_scaled_whichever_comes_first() {
        assert_eq!(std::mem::offset_of!(Raster, desc), 4);
        for depth_first in [false, true] {
            let scaled = state(D16_S8, depth_first);
            assert_eq!(scaled.depth_format, DXGI_FORMAT_D24_UNORM_S8_UINT);
            assert_eq!(scaled.rasterizer.DepthBias, host_bias(-4, on()));
            assert_eq!(scaled.rasterizer.DepthBiasClamp, 0.5);
            assert_eq!(scaled.rasterizer.SlopeScaledDepthBias, 1.5);
            let native = state(45, depth_first);
            assert_eq!(native.depth_format, DXGI_FORMAT_D24_UNORM_S8_UINT);
            assert_eq!(native.rasterizer.DepthBias, -4);
        }
    }

    #[test]
    fn a_later_native_target_takes_the_bias_back() {
        let mut state = state(D16_S8, false);
        let native = [16u32, 45];
        assert!(unsafe { state.read(16, native.as_ptr().cast()) });
        assert_eq!(state.rasterizer.DepthBias, -4);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;

use crate::host::vendor_profile::{self, Lever};

pub(super) fn conservative_kept() -> bool {
    static KEPT: OnceLock<bool> = OnceLock::new();
    *KEPT.get_or_init(|| {
        let switch = Lever::MeshConservative.switch();
        let kept = vendor_profile::mesh_conservative(vendor_profile::card());
        if !kept {
            tracing::info!(
                wires_widened = coroq_shader::emit::wires_widened(),
                "mesh pipelines: made without conservative rasterization on this card, the title's other rasterizer \
                 state kept; the pipeline's description and key keep the title's state ({switch}=1 keeps it in the \
                 pipeline too; RDNA 3 cards make it without by default). The wires that needed it are half a pixel \
                 wider on each side instead (COROQ_WHOLE_WIRES=0 keeps their width)"
            );
        }
        kept
    })
}

pub(super) fn rasterizer(title: D3D12_RASTERIZER_DESC, conservative: bool) -> D3D12_RASTERIZER_DESC {
    if conservative {
        title
    } else {
        D3D12_RASTERIZER_DESC { ConservativeRaster: D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF, ..title }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_conservative_rasterization_is_turned_off() {
        let title = D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_BACK,
            FrontCounterClockwise: true.into(),
            DepthBias: -7,
            DepthBiasClamp: 0.5,
            SlopeScaledDepthBias: 1.25,
            DepthClipEnable: true.into(),
            MultisampleEnable: false.into(),
            AntialiasedLineEnable: false.into(),
            ForcedSampleCount: 0,
            ConservativeRaster: D3D12_CONSERVATIVE_RASTERIZATION_MODE_ON,
        };
        let kept = rasterizer(title, true);
        assert_eq!(kept.ConservativeRaster, D3D12_CONSERVATIVE_RASTERIZATION_MODE_ON);
        let off = rasterizer(title, false);
        assert_eq!(off.ConservativeRaster, D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF);
        assert_eq!(off.CullMode, title.CullMode);
        assert_eq!(off.FrontCounterClockwise, title.FrontCounterClockwise);
        assert_eq!(off.DepthBias, title.DepthBias);
        assert_eq!(off.DepthBiasClamp, title.DepthBiasClamp);
        assert_eq!(off.SlopeScaledDepthBias, title.SlopeScaledDepthBias);
        assert_eq!(off.DepthClipEnable, title.DepthClipEnable);
        assert_eq!(off.FillMode, title.FillMode);
    }
}

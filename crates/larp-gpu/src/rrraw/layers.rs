//! Raw-reflection water/glass layer energy correction.
//!
//! Adapted from LMB v0.8.0 (larp-more-better) `rrraw/layers.rs`
//! (GPL-3.0-or-later; LMB credits Beer for raw reflection RR), with a
//! code-built root signature for Indica's D3D12 host.

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{D3D12_SHADER_RESOURCE_VIEW_DESC, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::*;

use super::energy::{
    ComputePass, OutputState, PackedTarget, Prepared, ReadView, RootSpec, WriteView,
    cached_pass, check_extent, check_texture, groups, packed_outputs, tint_flags, title_view,
};

#[derive(Clone, Copy)]
pub(crate) enum Layer {
    Water,
    Alpha,
}

pub(crate) struct Inputs<'a> {
    pub(crate) samples: &'a ID3D12Resource,
    pub(crate) sample_format: DXGI_FORMAT,
    pub(crate) sample_srv: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
    pub(crate) owners: &'a ID3D12Resource,
    pub(crate) owner_srv: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
}

const LAYER_ROOT: RootSpec = RootSpec { constants: 4, srvs: 2, uavs: 2 };
static PASS: OnceLock<Result<ComputePass, &'static str>> = OnceLock::new();

fn pass() -> Result<&'static ComputePass, &'static str> {
    cached_pass(&PASS, LAYER_ROOT, "", SOURCE)
}

pub(crate) fn prepare() -> Result<(), &'static str> {
    pass().map(|_| ())
}

/// Inputs must be compute-readable and both output bindings must be in unordered-access state.
pub(crate) fn plan<'a>(
    layer: Layer,
    inputs: Inputs<'a>,
    targets: [PackedTarget<'a>; 2],
    extent: [u32; 2],
    keep_mask: u16,
    tint: f32,
) -> Result<Prepared<'a, 2, 2, 4>, &'static str> {
    let (reads, writes, words) = bindings(layer, inputs, targets, extent, keep_mask, tint)?;
    pass()?.plan(reads, writes, words, groups(extent, 8), OutputState::Uav)
}

fn bindings<'a>(
    layer: Layer,
    inputs: Inputs<'a>,
    targets: [PackedTarget<'a>; 2],
    extent: [u32; 2],
    keep_mask: u16,
    tint: f32,
) -> Result<([ReadView<'a>; 2], [WriteView<'a>; 2], [u32; 4]), &'static str> {
    let tint = tint_flags(tint, 1)?;
    check_extent(extent)?;
    if !matches!(
        inputs.sample_format,
        DXGI_FORMAT_R11G11B10_FLOAT
            | DXGI_FORMAT_R16G16B16A16_FLOAT
            | DXGI_FORMAT_R32G32B32A32_FLOAT
    ) {
        return Err("raw reflection layer sample format is invalid");
    }
    // LMB v0.8.1 (82a3657) layer guide fix: keep the title's typed SRV
    // descriptors for samples and owners instead of synthesizing an untyped
    // view, so water/glass guides reach the raw layer pass as the title saw them.
    if inputs.sample_srv.is_none() {
        check_texture(inputs.samples, extent, inputs.sample_format)?;
    }
    let sample_srv = inputs.sample_srv.map(|mut view| {
        view.Format = inputs.sample_format;
        view
    });
    check_texture(inputs.owners, extent, DXGI_FORMAT_R32_UINT)?;
    let owner_srv = inputs.owner_srv.map(|mut view| {
        view.Format = DXGI_FORMAT_R32_UINT;
        view
    });
    let shift = match layer {
        Layer::Water => 8,
        Layer::Alpha => 4,
    };
    let flags = u32::from(matches!(layer, Layer::Water))
        | tint
        | (u32::from(targets[0].resource != targets[1].resource) << 2);
    let reads = [
        title_view(inputs.samples, extent, sample_srv)?,
        if owner_srv.is_some() {
            title_view(inputs.owners, extent, owner_srv)?
        } else {
            ReadView::texture(inputs.owners, DXGI_FORMAT_R32_UINT)
        },
    ];
    let writes = packed_outputs(targets, extent)?;
    Ok((
        reads,
        writes,
        [extent[0], extent[1], u32::from((keep_mask >> shift) & 7), flags],
    ))
}

const SOURCE: &str = r#"
cbuffer Set : register(b0) {
    uint2 extent;
    uint count;
    uint flags;
};
Texture2D<float4> samples : register(t0);
Texture2D<uint> owners : register(t1);
RWTexture2D<uint> lit : register(u0);
RWTexture2D<uint> second_lit : register(u1);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= extent)) return;

    uint word = owners[id.xy];
    bool filled = (word & (1u << 29u)) != 0u;
    if (word == 0xffffffffu || (filled && count == 0u && (flags & 1u) != 0u)) return;

    float3 color = samples[id.xy].rgb;
    if (!all(color > -65000.0 && color < 48.0)) color = 0.0;
    float scale = 1.0;
    if ((word & (1u << 31u)) != 0u) {
        uint tag = (word >> 24u) & 3u;
        if (filled && count != 0u && count != 4u) {
            scale = 0.0;
        } else if (count == 7u) {
            scale = 4.0 / float(tag + 1u);
        } else if (count >= 5u) {
            scale = exp2(float(4u - tag));
        } else if (count != 0u) {
            scale = 4.0 / float(count);
        }
    }
    color *= scale;
    float peak = max(color.r, max(color.g, color.b));
    if (scale > 1.0 && peak > 24.0) color *= 24.0 / peak;
    color.r = (flags & 2u) != 0u ? color.r * tint_scale(flags) : color.r;

    uint packed = pack_title_rgb9e5(color);
    lit[id.xy] = packed;
    if ((flags & 4u) != 0u) second_lit[id.xy] = packed;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic host-pass test: compiles the hand-written HLSL; it does not
    /// validate any translated title shader or real title container.
    #[test]
    fn layers_source_uses_packing_shared_by_energy_and_no_embedded_root() {
        assert!(!SOURCE.contains("[RootSignature"));
        assert_eq!(LAYER_ROOT.constants, 4);
        let source = format!("{}\n{SOURCE}", super::super::energy::PACKING);
        let code = crate::host::compile(&source, windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .expect("raw layer HLSL must compile under FXC cs_5_1");
        assert!(!code.is_empty());
    }
}

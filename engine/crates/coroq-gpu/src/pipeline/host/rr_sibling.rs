// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::HostShader;
use windows::Win32::Graphics::Direct3D12::*;

use super::{HostPipeline, Stage, with_cached};
use crate::pipeline::rr_strip::ForReconstruction;

pub(crate) struct Sibling {
    form: ForReconstruction,
    pso: ID3D12PipelineState,
}

impl HostPipeline {
    pub(crate) fn bound_pso(&self) -> &ID3D12PipelineState {
        self.bound_pso_in(crate::presentation::upscale::rr::beer::raw_now)
    }

    pub(crate) fn bound_pso_in(&self, by_beer: impl FnOnce() -> bool) -> &ID3D12PipelineState {
        match &self.rr_strip {
            Some(sibling) if sibling.form.engaged(by_beer) => &sibling.pso,
            _ => &self.pso,
        }
    }
}

fn binds_alike(a: &HostShader, b: &HostShader) -> bool {
    a.stage == b.stage
        && a.user_data == b.user_data
        && a.samplers == b.samplers
        && a.static_samplers == b.static_samplers
        && a.root_cbvs == b.root_cbvs
        && a.root_srvs == b.root_srvs
        && a.root_uavs == b.root_uavs
        && a.root_indexed_views == b.root_indexed_views
        && a.half_views == b.half_views
        && a.half_accesses == b.half_accesses
        && a.constant_reads == b.constant_reads
        && a.slot_views == b.slot_views
        && a.direct_cbvs == b.direct_cbvs
        && a.promoted_cbvs == b.promoted_cbvs
        && a.promoted_srvs == b.promoted_srvs
        && a.promoted_table_srvs == b.promoted_table_srvs
        && a.promoted_bundle == b.promoted_bundle
        && a.promoted_samplers == b.promoted_samplers
        && a.promoted_table_uavs == b.promoted_table_uavs
        && a.raw_uav_shift_base == b.raw_uav_shift_base
        && a.packed_shifts == b.packed_shifts
}

pub(super) fn sibling(
    stage: &Stage,
    stock_code: &[u8],
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    root_blob: &[u8],
) -> Option<Sibling> {
    let form = ForReconstruction::of(&stage.shader)?;
    let what = form.what();
    let hash = &stage.shader.hash;
    let stock = stage.translated();
    if stage.quad || stock.replaced || crate::pipeline::shader_replace::stands_in(hash, stage.shader.stage) {
        tracing::info!(%hash, "{what}: a replacement stands in for the program, its own stays bound");
        return None;
    }
    let lean = stage.lean && stage.shader.translated().is_some_and(|own| own.host.has_promotions());
    let variant = stage.shader.for_reconstruction(form, lean)?;
    if !binds_alike(&stock.host, &variant.host) {
        tracing::warn!(%hash, "{what}: binds other than the program, the program's own stays bound");
        return None;
    }
    if variant.host.dxil == stock_code {
        tracing::info!(%hash, ?form, "{what}: the same code as the program's, none made");
        return None;
    }
    let code = &variant.host.dxil;
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { std::mem::transmute_copy(root) },
        CS: D3D12_SHADER_BYTECODE {
            pShaderBytecode: code.as_ptr().cast(),
            BytecodeLength: code.len(),
        },
        ..Default::default()
    };
    let name = crate::pipeline::blobs::name("compute", root_blob, &[code], "");
    let made = crate::pipeline::blobs::beside(|| {
        crate::pipeline::blobs::compute_pipeline(&name, |cached| unsafe {
            crate::pipeline::guard::compute(device, &with_cached(&desc, cached, |d, c| d.CachedPSO = c))
        })
    });
    match made {
        Ok(pso) => {
            tracing::info!(%hash, ?form, "{what}: made");
            crate::host::name(&pso, || format!("{hash} made for Ray Reconstruction: {what}"));
            Some(Sibling { form, pso })
        }
        Err(error) => {
            tracing::warn!(%hash, %error, "{what}: refused, the program's own stays bound");
            None
        }
    }
}

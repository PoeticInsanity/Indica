// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12PipelineState, ID3D12RootSignature};
use windows::core::{Error, s};

use super::{HDR_HLSL, root_signature};
use crate::presentation::hdr::{self, Curve, Look};
use crate::presentation::planes::{make_pipeline, with_fetch};

pub(in crate::presentation::planes) const CURVE_HLSL: &str = r#"
cbuffer Curve : register(b1) {
    float top;
    float drawn;
    float contrast;
    float pivot;
    float soft_from;
    float soft;
    float knee;
    float knee_top;
    float ceiling;
};
float shaped(float x) {
    x += contrast * x * (1.0 - x) * (x - pivot);
    float over = max(x - soft_from, 0.0);
    x -= soft * over * over;
    if (x > knee) {
        float t = (x - knee) / (1.0 - knee);
        float t2 = t * t;
        float t3 = t2 * t;
        x = (2.0 * t3 - 3.0 * t2 + 1.0) * knee + (t3 - 2.0 * t2 + t) * (1.0 - knee) + (3.0 * t2 - 2.0 * t3) * knee_top;
    }
    return x;
}
float3 curved(float3 l) {
    float brightest = min(max(l.r, max(l.g, l.b)), drawn);
    if (brightest > 0.0) {
        float x = shaped(pq_encode(brightest.xxx).x / top);
        l *= pq_decode((x * top).xxx).x / brightest;
    }
    return min(l, ceiling);
}
float4 compose_curved(Corner c) : SV_Target {
    float3 l = with_interface(curved(scene_light(fetch(scene, stretch, c.uv).rgb)), c.uv);
    return float4(pq_encode(l), 1.0);
}
"#;

pub(crate) struct Curved {
    pub(super) root: ID3D12RootSignature,
    pub(super) pipeline: ID3D12PipelineState,
}

unsafe impl Send for Curved {}
unsafe impl Sync for Curved {}

impl Curved {
    pub(super) fn new(device: &ID3D12Device) -> windows::core::Result<Curved> {
        let source = [with_fetch(HDR_HLSL).as_str(), CURVE_HLSL].concat();
        let vs = crate::host::compile(&source, s!("corner"), s!("vs_5_1"))?;
        let ps = crate::host::compile(&source, s!("compose_curved"), s!("ps_5_1"))?;
        let root = root_signature(device, 3)?;
        let pipeline = make_pipeline(device, &root, hdr::FORMAT, false, &vs, &ps)?;
        Ok(Curved { root, pipeline })
    }
}

static MADE: OnceLock<Option<Curved>> = OnceLock::new();

pub(crate) fn curve_failed() -> bool {
    MADE.get().is_some_and(Option::is_none)
}

fn with(scene: u32, curve: impl FnOnce() -> Option<Curve>) -> Option<(&'static Curved, Curve)> {
    let curved = MADE.get()?.as_ref()?;
    let curve = (hdr::is_hdr(scene) && hdr::output_pq()).then(curve)??;
    Some((curved, curve))
}

pub(super) fn of(scene: u32) -> Option<(&'static Curved, Curve)> {
    with(scene, hdr::curve)
}

pub(super) fn in_look(scene: u32, look: Look) -> Option<(&'static Curved, Curve)> {
    with(scene, || hdr::curve_in(look))
}

pub(crate) fn prepare_curve() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    let Some(host) = crate::host::made() else { return };
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let make = || {
        let began = Instant::now();
        let made = super::ensure(&host.device).ok_or_else(Error::empty).and_then(|_| Curved::new(&host.device));
        match &made {
            Ok(_) => tracing::info!(ms = began.elapsed().as_millis() as u64, "HDR: the pipeline of the picture's curves is ready"),
            Err(error) => tracing::warn!(%error, "HDR: no pipeline for the picture's curves; the picture stays as the title draws it"),
        }
        let _ = MADE.set(made.ok());
    };
    if let Err(error) = std::thread::Builder::new().name("coroq-hdr-curve".into()).spawn(make) {
        tracing::warn!(%error, "HDR: no thread for the picture's curves; the picture stays as the title draws it");
        let _ = MADE.set(None);
    }
}

#[cfg(test)]
mod tests;

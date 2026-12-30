// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12PipelineState, ID3D12RootSignature};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Result, s};

use super::hdr::{CURVE_HLSL, HDR_HLSL, lit, root_signature};
use super::{PLANE_HLSL, make_pipeline, plane_root, with_fetch};
use crate::presentation::color_filter::{self, Held};
use crate::presentation::framegen::{fsrswap, streamline, xefg};
use crate::presentation::hdr;

const YELLOW_HLSL: &str = r#"
float yellow(float3 l) {
    return min(max(min(l.r, l.g) - l.b, 0.0), 0.30 * max(l.b, 0.0));
}
"#;

const SDR_HLSL: &str = r#"
cbuffer Filter : register(b0) {
    float strength;
    uint already_light;
};
float3 light(float3 c) {
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}
float3 encoded(float3 l) {
    return l <= 0.0031308 ? l * 12.92 : 1.055 * pow(l, 1.0 / 2.4) - 0.055;
}
float4 texel_filtered(Corner c) : SV_Target {
    float4 drawn = fetch(plane, stretch, c.uv);
    float3 l = already_light != 0 ? drawn.rgb : light(saturate(drawn.rgb));
    float lift = strength * yellow(l);
    if (lift > 0.0) {
        l += lift * (float3(0.0, 0.0, 1.0) - 0.0722);
        drawn.rgb = already_light != 0 ? l : encoded(saturate(l));
    }
    return drawn;
}
"#;

const LIT_HLSL: &str = r#"
cbuffer Filter : register(b2) {
    float strength;
    uint has_curve;
};
float4 compose_filtered(Corner c) : SV_Target {
    float3 l = scene_light(fetch(scene, stretch, c.uv).rgb);
    l += strength * yellow(l) * (float3(0.0, 0.0, 1.0) - 0.0593);
    if (has_curve != 0) {
        l = curved(l);
    }
    l = with_interface(l, c.uv);
    if (out_pq != 0) {
        return float4(pq_encode(l), 1.0);
    }
    float3 s = saturate(mul(BT2020_TO_BT709, l) / scene_white);
    return float4(pow(s, 1.0 / 2.2), 1.0);
}
"#;

pub(super) struct Program {
    pub(super) root: ID3D12RootSignature,
    pub(super) pipeline: ID3D12PipelineState,
}

unsafe impl Send for Program {}
unsafe impl Sync for Program {}

#[derive(Clone, Copy)]
pub(crate) struct Filter {
    pub(super) program: &'static Program,
    strength: f32,
}

impl Filter {
    pub(super) fn words(self, flag: bool) -> [u32; 2] {
        [self.strength.to_bits(), u32::from(flag)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Lit,
    Drawn(DXGI_FORMAT),
}

const WAYS: [Way; 5] = [
    Way::Lit,
    Way::Drawn(DXGI_FORMAT_R8G8B8A8_UNORM),
    Way::Drawn(DXGI_FORMAT_B8G8R8A8_UNORM),
    Way::Drawn(DXGI_FORMAT_R10G10B10A2_UNORM),
    Way::Drawn(DXGI_FORMAT_R16G16B16A16_FLOAT),
];

impl Program {
    fn new(device: &ID3D12Device, way: Way) -> Result<Program> {
        let (source, pixel, root, format) = match way {
            Way::Lit => {
                let source = [with_fetch(HDR_HLSL).as_str(), CURVE_HLSL, YELLOW_HLSL, LIT_HLSL].concat();
                (source, s!("compose_filtered"), root_signature(device, 4)?, hdr::FORMAT)
            }
            Way::Drawn(format) => {
                let source = [with_fetch(PLANE_HLSL).as_str(), YELLOW_HLSL, SDR_HLSL].concat();
                (source, s!("texel_filtered"), plane_root(device, 2)?, format)
            }
        };
        let vs = crate::host::compile(&source, s!("corner"), s!("vs_5_1"))?;
        let ps = crate::host::compile(&source, pixel, s!("ps_5_1"))?;
        let pipeline = make_pipeline(device, &root, format, false, &vs, &ps)?;
        Ok(Program { root, pipeline })
    }
}

struct Place {
    started: AtomicBool,
    made: OnceLock<Option<Program>>,
}

static PLACES: [Place; WAYS.len()] =
    [const { Place { started: AtomicBool::new(false), made: OnceLock::new() } }; WAYS.len()];

#[derive(Clone, Copy)]
enum Made {
    Waits,
    Refused,
    Ready(&'static Program),
}

fn made(way: Way) -> Made {
    let Some(place) = WAYS.iter().position(|w| *w == way).map(|at| &PLACES[at]) else { return Made::Refused };
    if !place.started.swap(true, Ordering::Relaxed) {
        prepare(way, place);
    }
    match place.made.get() {
        None => Made::Waits,
        Some(None) => Made::Refused,
        Some(Some(program)) => Made::Ready(program),
    }
}

fn prepare(way: Way, place: &'static Place) {
    let make = move || {
        let began = Instant::now();
        let program = crate::host::made().ok_or_else(windows::core::Error::empty).and_then(|host| Program::new(&host.device, way));
        match &program {
            Ok(_) => tracing::info!(?way, ms = began.elapsed().as_millis() as u64, "color filter: its pipeline is ready"),
            Err(error) => tracing::warn!(%error, ?way, "color filter: no pipeline; the picture stays as the title draws it"),
        }
        let _ = place.made.set(program.ok());
    };
    if let Err(error) = std::thread::Builder::new().name("coroq-color-filter".into()).spawn(make) {
        tracing::warn!(%error, ?way, "color filter: no thread for its pipeline; the picture stays as the title draws it");
        let _ = place.made.set(None);
    }
}

fn decided(strength: f32, generated_apart: bool, made: impl FnOnce() -> Made) -> (Option<Filter>, Option<Held>) {
    if generated_apart {
        return (None, Some(Held::Interface));
    }
    match made() {
        Made::Waits => (None, None),
        Made::Refused => (None, Some(Held::Refused)),
        Made::Ready(program) => (Some(Filter { program, strength }), None),
    }
}

static APART: AtomicBool = AtomicBool::new(false);

pub(crate) fn filter_for(hdr: bool, format: DXGI_FORMAT, alone: bool) -> Option<Filter> {
    let strength = color_filter::strength()?;
    if !alone && !APART.load(Ordering::Relaxed) {
        APART.store(true, Ordering::Relaxed);
    }
    let drawn_into = alone && !APART.load(Ordering::Relaxed);
    let by_a_maker = streamline::live() || xefg::live() || fsrswap::taken();
    let way = if hdr { Way::Lit } else { Way::Drawn(format) };
    let (filter, held) = decided(strength, drawn_into && by_a_maker, || made(way));
    color_filter::hold(held);
    filter
}

pub(crate) struct Laying {
    pub(crate) lit: bool,
    pub(crate) copied: bool,
    pub(crate) filter: Option<Filter>,
}

pub(crate) fn laying(
    hdr: bool,
    format: DXGI_FORMAT,
    (space, picture): (u32, DXGI_FORMAT),
    alone: bool,
    fits: bool,
) -> Laying {
    let filter = filter_for(hdr, format, alone);
    let lit = hdr && (filter.is_some() || lit(space, picture, alone));
    Laying { lit, copied: !lit && filter.is_none() && fits, filter }
}

#[cfg(test)]
mod tests;

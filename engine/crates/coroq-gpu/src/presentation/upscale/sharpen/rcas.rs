// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{ROOT_CONSTANT_COUNT, Words, hdr::curve};

const FFX_RCAS: &str = include_str!("../rcas/ffx_rcas.h");

pub(super) const TILE: u32 = 16;

const MOST_STOPS: f32 = 2.0;

fn denoise() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SHARPEN_RCAS_DENOISE").map_or(true, |v| v.trim() != "0");
        tracing::info!(on, "sharpening: RCAS sharpens lone pixels half as much, like FSR's own (COROQ_SHARPEN_RCAS_DENOISE: on unless 0)");
        on
    })
}

pub(super) fn sharpness_of(strength: f32) -> f32 {
    let stops = MOST_STOPS * (1.0 - strength.clamp(0.0, 1.0));
    (-stops).exp2()
}

pub(super) fn setup(strength: f32, width: u32, height: u32) -> Words {
    let mut out = [0u32; ROOT_CONSTANT_COUNT as usize];
    out[0] = sharpness_of(strength).to_bits();
    out[4] = width.saturating_sub(1);
    out[5] = height.saturating_sub(1);
    out
}

pub(super) fn source(hdr: bool) -> String {
    source_of(hdr, denoise())
}

fn source_of(hdr: bool, denoise: bool) -> String {
    let curve = curve();
    let hooks = format!(
        r#"
cbuffer Constants : register(b0) {{ uint4 rcas; uint2 last; }};
Texture2D<float4> picture : register(t0);
RWTexture2D<float4> sharpened : register(u0);
float4 kv_read(int2 p) {{ return picture.Load(int3(clamp(p, int2(0, 0), int2(last)), 0)); }}
#if KV_RCAS_HDR
{curve}
static float kv_peak;
float4 FsrRcasLoadF(int2 p) {{
    float4 c = kv_read(p);
    c.rgb = kv_clean(c.rgb);
    float m = kv_max3(c.rgb);
    kv_peak = max(kv_peak, m);
    return float4(kv_to(c.rgb, m), c.a);
}}
#else
float4 FsrRcasLoadF(int2 p) {{
    float4 c = kv_read(p);
    return float4(saturate(c.rgb), c.a);
}}
#endif
void FsrRcasInputF(inout float r, inout float g, inout float b) {{}}
"#
    );
    let entry = format!(
        r#"
void kv_filter(uint2 p) {{
    if (p.x > last.x || p.y > last.y) return;
    float4 c;
#if KV_RCAS_HDR
    kv_peak = 0.0;
    FsrRcasF(c.r, c.g, c.b, c.a, p, rcas);
    c.rgb = kv_back(c.rgb, kv_peak);
#else
    FsrRcasF(c.r, c.g, c.b, c.a, p, rcas);
#endif
    sharpened[p] = c;
}}
[numthreads(64, 1, 1)]
void main(uint3 thread : SV_GroupThreadID, uint3 group : SV_GroupID) {{
    uint2 p = ffxRemapForQuad(thread.x) + group.xy * {TILE}u;
    kv_filter(p);
    kv_filter(p + uint2(8u, 0u));
    kv_filter(p + uint2(8u, 8u));
    kv_filter(p + uint2(0u, 8u));
}}
"#
    );
    let denoise = if denoise { "#define FSR_RCAS_DENOISE 1\n" } else { "" };
    format!(
        "#define KV_RCAS_HDR {}\n#define FSR_RCAS_EXACT 1\n#define FSR_RCAS_PASSTHROUGH_ALPHA 1\n{denoise}{hooks}\n{FFX_RCAS}\n{entry}",
        u8::from(hdr)
    )
}

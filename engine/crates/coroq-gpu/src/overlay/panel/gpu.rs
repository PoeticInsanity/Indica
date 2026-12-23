// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, Once};
use std::time::Instant;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::super::glass::{self, Backdrop};
use super::super::menu::font::Font;
use super::super::{memory, step};
use super::draw::Rect;
use crate::host::{Host, compile, root_signature_from_params, transition};
use crate::memory::host_pools::Pool;
use crate::raytracing::structures::FreeList;

const SHADER: &str = r#"
cbuffer Constants : register(b0) {
    float2 outputSize; uint outputMode; uint atlasWidth;
    float white; uint colourOffset; uint colourWidth; uint glass;
    float2 regionOrigin; float regionStep; uint regionStride;
    uint2 regionSize; float refraction; float bevel;
    uint sheen; uint ridge; uint glow; uint dense;
    uint rimStart; uint rimMid; uint rimLow; uint rimEnd;
    uint opaque; uint scrim; float rimOpacity; uint paneRim;
    uint paneTop; uint3 unused;
}
ByteAddressBuffer atlas : register(t0);
struct Vertex { float2 pos; float2 uv; uint color; float4 shape; uint mode; };
StructuredBuffer<Vertex> verts : register(t1);
ByteAddressBuffer backdrop : register(t2);
struct Out {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;
    float4 color : COLOR;
    nointerpolation float4 shape : TEXCOORD1;
    nointerpolation uint mode : TEXCOORD2;
};
static const uint CORNER[6] = { 0, 1, 2, 2, 1, 3 };
Out vertex(uint id : SV_VertexID) {
    Vertex v = verts[id / 6 * 4 + CORNER[id % 6]];
    Out o;
    o.pos = float4(v.pos.x / outputSize.x * 2 - 1, 1 - v.pos.y / outputSize.y * 2, 0, 1);
    o.uv = v.uv;
    o.color = float4(v.color & 255, (v.color >> 8) & 255, (v.color >> 16) & 255, v.color >> 24) / 255.0;
    o.shape = v.shape;
    o.mode = v.mode;
    return o;
}
float box(float2 p, float2 h, float r) {
    float2 q = abs(p) - h + r;
    return length(max(q, 0)) + min(max(q.x, q.y), 0) - r;
}
float4 tone(uint c) {
    return float4(c & 255, (c >> 8) & 255, (c >> 16) & 255, c >> 24) / 255.0;
}
float bell(float x) {
    return 1.0 / (1.0 + exp(-1.702 * x));
}
float inside(float d) {
    return saturate(0.5 - d);
}
float3 over(float3 under, float4 c, float k) {
    return lerp(under, c.rgb, saturate(c.a * k));
}
float3 texel(int2 t) {
    uint2 v = backdrop.Load2((t.y * regionStride + t.x) * 8);
    return float3(f16tof32(v.x), f16tof32(v.x >> 16), f16tof32(v.y));
}
float3 behind(float2 px) {
    float2 t = (px - regionOrigin) / regionStep - 0.5;
    t = clamp(t, 0, float2(regionSize) - 1);
    int2 a = (int2)floor(t);
    int2 b = min(a + 1, (int2)regionSize - 1);
    float2 f = t - a;
    float3 top = lerp(texel(a), texel(int2(b.x, a.y)), f.x);
    float3 low = lerp(texel(int2(a.x, b.y)), texel(b), f.x);
    return lerp(top, low, f.y);
}
float4 rim(float t) {
    float4 a = tone(rimStart), b = tone(rimMid), c = tone(rimLow), d = tone(rimEnd);
    if (t < 0.24) return lerp(a, b, t / 0.24);
    if (t < 0.5) return lerp(b, c, (t - 0.24) / 0.26);
    if (t < 0.8) return lerp(c, b, (t - 0.5) / 0.3);
    return lerp(b, d, (t - 0.8) / 0.2);
}
float3 edges(float3 col, float2 p, float2 h, float r, float s, float d, bool live) {
    float w = max(1.0, round(s));
    float4 g = tone(glow);
    if (live) {
        float k = 18.0 * s;
        float shrunk = box(p - float2(0, -k), max(h - k, 0.5), max(r - k, 0));
        col = over(col, tone(dense), bell(shrunk / (14.0 * s)));
    }
    col = over(col, g, bell(d / (11.0 * s)));
    float band = inside(d) - inside(d + w);
    col = over(col, g, band);
    col = over(col, g, saturate(inside(d) - inside(box(p - float2(w, 0), h, r))));
    col = over(col, tone(ridge), saturate(inside(d) - inside(box(p - float2(0, w), h, r))));
    float t = saturate(((p.x + h.x) / (2 * h.x) + (p.y + h.y) / (2 * h.y)) * 0.5);
    col = over(col, rim(t), band * rimOpacity);
    return col;
}
static const float PQ_M1 = 0.1593017578125;
static const float PQ_M2 = 78.84375;
static const float PQ_C1 = 0.8359375;
static const float PQ_C2 = 18.8515625;
static const float PQ_C3 = 18.6875;
static const float3x3 BT709_TO_BT2020 = {
    0.6274039, 0.3292830, 0.0433131,
    0.0690973, 0.9195404, 0.0113623,
    0.0163914, 0.0880133, 0.8955953
};
float3 pq_encode(float3 y) {
    float3 p = pow(saturate(y), PQ_M1);
    return pow((PQ_C1 + PQ_C2 * p) / (1.0 + PQ_C3 * p), PQ_M2);
}
float glyph(uint2 t) {
    uint at = t.y * atlasWidth + t.x;
    return ((atlas.Load(at & ~3u) >> ((at & 3u) * 8)) & 255) / 255.0;
}
static const float3 AROUND[21] = {
    float3(0, 0, 1),
    float3(-1, 0, 0.8), float3(1, 0, 0.8), float3(0, -1, 0.8), float3(0, 1, 0.8),
    float3(-1, -1, 0.5), float3(1, -1, 0.5), float3(-1, 1, 0.5), float3(1, 1, 0.5),
    float3(-2, 0, 0.2), float3(2, 0, 0.2), float3(0, -2, 0.2), float3(0, 2, 0.2),
    float3(-2, -1, 0.12), float3(-2, 1, 0.12), float3(2, -1, 0.12), float3(2, 1, 0.12),
    float3(-1, -2, 0.12), float3(1, -2, 0.12), float3(-1, 2, 0.12), float3(1, 2, 0.12)
};
float halo(float2 uv, float4 within, float spread) {
    float clear = 1;
    for (uint k = 0; k < 21; k++) {
        float2 t = uv + AROUND[k].xy * spread;
        if (all(t >= within.xy) && all(t < within.zw)) {
            clear *= 1 - glyph((uint2)t) * AROUND[k].z;
        }
    }
    return 1 - clear;
}
float grain(float2 at) {
    return frac(52.9829189 * frac(dot(floor(at), float2(0.06711056, 0.00583715)))) - 0.5;
}
static const float2 EVEN[3] = { float2(1, 0.77), float2(0.52, 1.41), float2(1.36, 0.5) };
float4 pixel(Out i) : SV_Target {
    float cover = 1;
    uint kind = i.mode & 255u;
    float4 c = i.color;
    if (kind == 1) {
        float2 even = EVEN[min(outputMode, 2u)];
        cover = pow(glyph((uint2)i.uv), dot(c.rgb, float3(0.2126, 0.7152, 0.0722)) > 0.487 ? even.y : even.x);
    } else if (kind == 2) {
        float d = box(i.uv, i.shape.xy, i.shape.z);
        cover = 1 - smoothstep(-i.shape.w, i.shape.w, d);
    } else if (kind == 3) {
        float d = box(i.uv, i.shape.xy, i.shape.z);
        cover = saturate(0.5 - d) - saturate(0.5 - d - i.shape.w);
    } else if (kind == 5) {
        float2 q = float2(i.uv.x - clamp(i.uv.x, 0, i.shape.y), i.uv.y);
        cover = saturate(i.shape.x + 0.5 - length(q));
    } else if (kind == 6) {
        cover = halo(i.uv, i.shape, (i.mode >> 8) / 16.0);
    } else if (kind == 8) {
        float r = saturate(length(i.uv / max(i.shape.xy, 1)));
        cover = 1 - r * r * (3 - 2 * r);
    } else if (kind == 9) {
        float2 h = i.shape.xy;
        float r = i.shape.z, s = i.shape.w;
        float d = box(i.uv, h, r);
        cover = inside(d);
        uint material = (i.mode >> 8) & 15u;
        bool small = material == 1;
        float tint = ((i.mode >> 16) & 255u) / 255.0;
        float dim = (i.mode >> 24) / 255.0;
        bool live = (glass & 1u) != 0;
        float3 col;
        if (material == 2) {
            float w = max(1.0, round(s));
            col = live ? lerp(behind(i.pos.xy), c.rgb, tint) : tone(opaque).rgb;
            col = over(col, tone(paneRim), inside(d) - inside(d + w));
            col = over(col, tone(paneTop), saturate(inside(d) - inside(box(i.uv - float2(0, w), h, r))));
        } else if (live) {
            float2 q = abs(i.uv) - h + r;
            float2 n = (q.x > 0 && q.y > 0) ? normalize(q) * sign(i.uv) : (q.x > q.y ? float2(sign(i.uv.x), 0) : float2(0, sign(i.uv.y)));
            float reach = (small ? 14.0 : refraction) * s, bend = (small ? 16.0 : bevel) * s;
            float m = saturate(1 + d / bend);
            col = behind(i.pos.xy - n * m * m * reach);
            col = lerp(col, tone(scrim).rgb, dim);
            col = lerp(col, c.rgb, tint);
            float y = (i.uv.y + h.y) / (2 * h.y);
            col = over(col, tone(sheen), saturate(1 - y / 0.48));
        } else {
            col = tone(opaque).rgb;
        }
        if (material != 2) {
            col = edges(col, i.uv, h, r, s, d, live);
        }
        c = float4(col, c.a);
    } else if (kind == 10) {
        float d = box(i.uv, i.shape.xy, i.shape.z);
        cover = bell(-d / max(i.shape.w, 0.5));
    } else if (kind == 11) {
        float2 h = i.shape.xy;
        float r = i.shape.z, s = i.shape.w;
        float d = box(i.uv, h, r);
        cover = inside(d);
        float w = max(1.0, round(s));
        float4 p = float4(c.rgb * c.a, c.a);
        float top = saturate(inside(d) - inside(box(i.uv - float2(0, w), h, r)));
        float low = saturate(inside(d) - inside(box(i.uv + float2(0, w), h, r)));
        float lift = ((i.mode >> 8) & 255u) / 255.0 * top;
        p = p * (1 - lift) + float4(lift, lift, lift, lift);
        float shade = ((i.mode >> 16) & 255u) / 255.0 * low;
        p = p * (1 - shade) + float4(float3(0.47, 0.2, 0) * shade, shade);
        c = p.a > 0 ? float4(p.rgb / p.a, p.a) : float4(0, 0, 0, 0);
    } else if (kind == 12) {
        uint2 t = (uint2)i.uv;
        uint texel_at = colourOffset + (t.y * colourWidth + t.x) * 4;
        float4 p = tone(atlas.Load(texel_at));
        float a = p.a;
        c = float4(a > 0 ? p.rgb / a : 0, a * c.a);
    }
    if (outputMode != 0) {
        c.rgb = c.rgb <= 0.04045 ? c.rgb / 12.92 : pow((c.rgb + 0.055) / 1.055, 2.4);
    }
    if (outputMode == 2) {
        c.rgb = pq_encode(mul(BT709_TO_BT2020, c.rgb) * white);
    }
    float a = c.a * cover;
    float3 lit = c.rgb * a;
    if (kind == 8 && outputMode != 1) {
        lit += grain(i.pos.xy) / (outputMode == 2 ? 1023.0 : 255.0);
    }
    return float4(lit, a);
}
"#;

pub(in crate::overlay) fn memory_ahead() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("COROQ_OVERLAY_MEMORY_AHEAD").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "overlay: the memory of F9, F10 and the signs is made ahead, off the presenting thread, and a glass stands \
             in the card's heaps already made (COROQ_OVERLAY_MEMORY_AHEAD, =0 made while the picture is drawn)"
        );
        on
    });
    *ON
}

static MADE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(in crate::overlay) fn made_since() -> [u64; 3] {
    [0, 1, 2].map(|i| MADE[i].swap(0, Relaxed))
}

pub(in crate::overlay) fn made_here<T>(make: impl FnOnce() -> T) -> T {
    let _step = step("memory made");
    let began = Instant::now();
    let made = make();
    let ns = began.elapsed().as_nanos() as u64;
    MADE[0].fetch_add(1, Relaxed);
    MADE[1].fetch_add(ns, Relaxed);
    MADE[2].fetch_max(ns, Relaxed);
    made
}

const ARENA_BYTES: u64 = 4 << 20;
const PIECE_STEP: u64 = 256;

struct Arena {
    resource: ID3D12Resource,
    mapped: *mut u8,
    free: Mutex<FreeList>,
}

unsafe impl Send for Arena {}
unsafe impl Sync for Arena {}

impl Arena {
    fn new(host: &Host) -> Option<Arc<Arena>> {
        let (resource, mapped) = host.upload_for_long(Pool::Upload, ARENA_BYTES)?;
        Some(Arc::new(Arena { resource, mapped, free: Mutex::new(FreeList::new(ARENA_BYTES)) }))
    }

    fn cut(self: &Arc<Self>, bytes: u64) -> Option<Buffer> {
        let bytes = bytes.max(1).next_multiple_of(PIECE_STEP);
        let at = self.free.lock().unwrap_or_else(|e| e.into_inner()).take(bytes)?;
        let mapped = unsafe { self.mapped.add(at as usize) };
        let resource = ManuallyDrop::new(self.resource.clone());
        Some(Buffer { resource, mapped, bytes, piece: Some((self.clone(), at)) })
    }
}

pub(crate) struct Buffer {
    resource: ManuallyDrop<ID3D12Resource>,
    mapped: *mut u8,
    bytes: u64,
    piece: Option<(Arc<Arena>, u64)>,
}

impl Drop for Buffer {
    fn drop(&mut self) {
        let resource = unsafe { ManuallyDrop::take(&mut self.resource) };
        match &self.piece {
            Some((arena, at)) => arena.free.lock().unwrap_or_else(|e| e.into_inner()).give(*at, self.bytes),
            None => memory::give_back(resource),
        }
    }
}

unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}

impl Buffer {
    fn whole(resource: ID3D12Resource, mapped: *mut u8, bytes: u64) -> Buffer {
        Buffer { resource: ManuallyDrop::new(resource), mapped, bytes, piece: None }
    }

    fn new(host: &Host, bytes: u64) -> Option<Buffer> {
        let (resource, mapped) = host.upload_for_long(Pool::Upload, bytes)?;
        Some(Buffer::whole(resource, mapped, bytes))
    }

    pub(in crate::overlay) fn card(host: &Host, bytes: u64) -> Option<Buffer> {
        let bytes = bytes.max(256);
        let flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        if memory_ahead()
            && let Some(resource) = crate::memory::heaps::card_buffer_if_available(
                &host.device,
                Pool::Diagnostics,
                bytes,
                D3D12_RESOURCE_STATE_COMMON,
                flags,
            )
        {
            return Some(Buffer::whole(resource, std::ptr::null_mut(), bytes));
        }
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
                .map_err(|e| tracing::warn!(error = %e, bytes, "overlay: no buffer on the card for the glass"))
                .ok()?;
        }
        let resource = made?;
        crate::memory::host_pools::committed(Pool::Diagnostics, &heap, &resource);
        Some(Buffer::whole(resource, std::ptr::null_mut(), bytes))
    }

    pub(in crate::overlay) fn address(&self) -> u64 {
        unsafe { self.resource.GetGPUVirtualAddress() + self.piece.as_ref().map_or(0, |&(_, at)| at) }
    }

    pub(in crate::overlay) fn resource(&self) -> &ID3D12Resource {
        &self.resource
    }

    pub(in crate::overlay) fn bytes(&self) -> u64 {
        self.bytes
    }
}

const LEAST_BYTES: u64 = 64 << 10;
const SHAPES_MOST: u64 = 32 << 20;

pub(crate) fn atlas(host: &Host, font: &Font) -> Option<Buffer> {
    let offset = colour_offset(font) as usize;
    let bytes = (offset + font.colours.len()) as u64;
    let buffer = Buffer::new(host, bytes.next_multiple_of(4).max(4))?;
    unsafe {
        std::ptr::copy_nonoverlapping(font.pixels.as_ptr(), buffer.mapped, font.pixels.len());
        std::ptr::copy_nonoverlapping(font.colours.as_ptr(), buffer.mapped.add(offset), font.colours.len());
    }
    Some(buffer)
}

fn colour_offset(font: &Font) -> u32 {
    (font.pixels.len() as u32).next_multiple_of(16)
}

const CONSTANTS: u32 = 32;

pub(crate) struct Painter {
    root: ID3D12RootSignature,
    vs: Vec<u8>,
    ps: Vec<u8>,
    pipelines: Vec<(i32, Option<ID3D12PipelineState>)>,
    arena: Option<Arc<Arena>>,
    pool: Vec<Arc<Buffer>>,
}

impl Painter {
    pub(crate) fn new(host: &Host) -> windows::core::Result<Painter> {
        let vs = compile(SHADER, s!("vertex"), s!("vs_5_1"))?;
        let ps = compile(SHADER, s!("pixel"), s!("ps_5_1"))?;
        let constants = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: CONSTANTS },
            },
        };
        let view = |register: u32, visibility: D3D12_SHADER_VISIBILITY| D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
            ShaderVisibility: visibility,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: register, RegisterSpace: 0 },
            },
        };
        let root = root_signature_from_params(
            &host.device,
            &[
                constants,
                view(0, D3D12_SHADER_VISIBILITY_PIXEL),
                view(1, D3D12_SHADER_VISIBILITY_VERTEX),
                view(2, D3D12_SHADER_VISIBILITY_PIXEL),
            ],
        )?;
        let arena = memory_ahead().then(|| Arena::new(host)).flatten();
        memory::ready();
        Ok(Painter { root, vs, ps, pipelines: Vec::new(), arena, pool: Vec::new() })
    }

    pub(crate) fn pipeline(&mut self, host: &Host, format: DXGI_FORMAT) -> Option<ID3D12PipelineState> {
        if let Some((_, p)) = self.pipelines.iter().find(|(f, _)| *f == format.0) {
            return p.clone();
        }
        let _step = step("its pipeline");
        let made = crate::presentation::planes::make_pipeline(&host.device, &self.root, format, true, &self.vs, &self.ps)
            .map_err(|e| tracing::warn!(error = %e, format = format.0, "overlay: no painter pipeline for this format"))
            .ok();
        self.pipelines.push((format.0, made.clone()));
        made
    }

    pub(crate) fn upload<T: Copy>(&mut self, host: &Host, items: &[T]) -> Option<Arc<Buffer>> {
        let _step = step("the memory of its shapes");
        let bytes = size_of_val(items) as u64;
        let buffer = match self.arena.as_ref().and_then(|arena| arena.cut(bytes)) {
            Some(piece) => Arc::new(piece),
            None => self.pooled(host, bytes)?,
        };
        unsafe { std::ptr::copy_nonoverlapping(items.as_ptr().cast::<u8>(), buffer.mapped, bytes as usize) };
        Some(buffer)
    }

    fn pooled(&mut self, host: &Host, bytes: u64) -> Option<Arc<Buffer>> {
        if let Some(free) = self.pool.iter().find(|b| Arc::strong_count(b) == 1 && b.bytes >= bytes) {
            return Some(free.clone());
        }
        self.pool.retain(|b| Arc::strong_count(b) > 1 || b.bytes >= bytes);
        let bytes = bytes.next_power_of_two().max(LEAST_BYTES);
        let held = self.pool.iter().map(|b| b.bytes).sum::<u64>();
        if memory::ring() && held + bytes > SHAPES_MOST {
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                tracing::info!(
                    held_mb = held >> 20,
                    "overlay: something is left out of a picture, the card still holds the shapes of too many before it (said once)"
                );
            });
            return None;
        }
        let buffer = Arc::new(made_here(|| Buffer::new(host, bytes))?);
        self.pool.push(buffer.clone());
        Some(buffer)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &self,
        host: &Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        size: [u32; 2],
        pipeline: &ID3D12PipelineState,
        atlas: &Buffer,
        font: &Font,
        quads: &[(&Buffer, usize)],
        behind: Option<&Backdrop>,
    ) {
        self.draw_within(host, list, back, format, size, None, pipeline, atlas, font, quads, behind);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_within(
        &self,
        host: &Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        size: [u32; 2],
        area: Option<Rect>,
        pipeline: &ID3D12PipelineState,
        atlas: &Buffer,
        font: &Font,
        quads: &[(&Buffer, usize)],
        behind: Option<&Backdrop>,
    ) {
        let _step = step("the list of its shapes");
        let (mode, white) = crate::presentation::hdr::painting(format);
        let look = glass::look();
        let pane = glass::pane();
        let (live, origin, step, stride, region, address) = match behind {
            Some(b) => (1u32, b.origin, b.step, b.stride, b.size, b.address()),
            None => (0, [0.0; 2], 1.0, 1, [1, 1], atlas.address()),
        };
        let constants: [u32; CONSTANTS as usize] = [
            (size[0] as f32).to_bits(),
            (size[1] as f32).to_bits(),
            mode,
            font.width,
            (white / 10_000.0).to_bits(),
            colour_offset(font),
            font.colour_width,
            live,
            origin[0].to_bits(),
            origin[1].to_bits(),
            step.to_bits(),
            stride,
            region[0],
            region[1],
            look.refraction.to_bits(),
            look.bevel.to_bits(),
            look.sheen,
            look.ridge,
            look.glow,
            look.dense,
            look.rim[0],
            look.rim[1],
            look.rim[2],
            look.rim[3],
            look.opaque,
            look.scrim,
            look.rim_opacity.to_bits(),
            pane.rim,
            pane.top,
            0,
            0,
            0,
        ];
        let target = host.rtv(0, Some(back), None);
        unsafe {
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            list.SetGraphicsRootSignature(&self.root);
            list.SetPipelineState(pipeline);
            list.SetGraphicsRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
            list.SetGraphicsRootShaderResourceView(1, atlas.address());
            list.SetGraphicsRootShaderResourceView(3, address);
            list.OMSetRenderTargets(1, Some(&target), false, None);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                Width: size[0] as f32,
                Height: size[1] as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]);
            list.RSSetScissorRects(&[area.map_or(
                RECT { left: 0, top: 0, right: size[0] as i32, bottom: size[1] as i32 },
                |r| RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 },
            )]);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            for &(buffer, n) in quads {
                if n == 0 {
                    continue;
                }
                list.SetGraphicsRootShaderResourceView(2, buffer.address());
                list.DrawInstanced((n * 6) as u32, 1, 0, 0);
            }
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
        if let Some(b) = behind {
            b.finish(list);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::super::super::panel::draw::Vertex;
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    const LATE: usize = 5;
    const QUADS: [usize; 4] = [2_500, 240, 500, 240];

    fn drawn_for(painter: &mut Painter, host: &Host, pictures: u32) -> u64 {
        made_since();
        let mut flying = VecDeque::new();
        for picture in 0..pictures {
            let kept: Vec<_> = QUADS
                .iter()
                .enumerate()
                .map(|(part, quads)| {
                    let vertex = Vertex { color: picture << 4 | part as u32, ..Vertex::default() };
                    (painter.upload(host, &vec![vertex; quads * 4]).expect("room"), vertex, quads * 4)
                })
                .collect();
            flying.push_back(kept);
            for (buffer, vertex, n) in flying.iter().flatten() {
                let held = unsafe { std::slice::from_raw_parts(buffer.mapped.cast::<Vertex>(), *n) };
                assert!(held.iter().all(|v| v == vertex), "a picture on its way keeps what it was given");
            }
            if flying.len() == LATE {
                flying.pop_front();
            }
        }
        made_since()[0]
    }

    #[test]
    fn a_picture_with_f9_and_f10_makes_no_memory_as_it_is_drawn() {
        const NAME: &str = "a_picture_with_f9_and_f10_makes_no_memory_as_it_is_drawn";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let mut painter = Painter::new(host).expect("a painter");
        assert_eq!(drawn_for(&mut painter, host, 60), 0);
        let arena = painter.arena.clone().expect("the memory made ahead");
        let whole = arena.cut(ARENA_BYTES).expect("every piece came back");
        assert!(arena.cut(1).is_none());
        assert!(painter.upload(host, &[0u8; 64]).is_some_and(|b| b.piece.is_none()), "no room left: made at once, as before");
        drop(whole);
        painter.arena = None;
        let before = drawn_for(&mut painter, host, 60);
        println!("made while drawing 60 pictures: 0 now, {before} before");
        assert!(before > 0);
    }
}

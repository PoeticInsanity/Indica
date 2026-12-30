// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::host::HostList;
use crate::submission::barriers::{
    ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS, SYNC_ALL, TextureBarrier, WHOLE,
};

const GROUP: u32 = 8;
const SETS: u32 = 64;
const VIEWS: u32 = 6;
const CONSTANT_WORDS: u32 = 9;
const TIGHT_VRAM_MIB: u64 = 17_408;
const FOUR_K_DIM: u32 = 3840;
const GROWTH_RETRY_COOLDOWN: u32 = 60;
const LAYOUT_SHADER_RESOURCE: u32 = 6;
const SYNC_COMPUTE_SHADING: u32 = 0x80;

const TRANSPARENCY_ALPHA: u32 = 1 << 0;
const NO_REACTIVE: u32 = 1 << 1;
const NO_TRANSPARENCY: u32 = 1 << 2;
const CONTINUOUS_RR: u32 = 1 << 3;
const USE_COLOR_FIREFLY: u32 = 1 << 4;
const WRITE_MASK: u32 = 1 << 5;
const WRITE_COLOR: u32 = 1 << 6;
const RESPONSIVITY_MODE: u32 = 1 << 7;
const COLOR_AS_GIVEN: u32 = 1 << 8;
const BY_ROUGHNESS: u32 = 1 << 9;

const SOURCE: &str = r#"
cbuffer Constants : register(b0)
{
    uint width;
    uint height;
    uint r_max_x;
    uint r_max_y;
    uint t_max_x;
    uint t_max_y;
    uint c_max_x;
    uint c_max_y;
    uint flags;
};
static const uint TRANSPARENCY_ALPHA = 1u << 0;
static const uint NO_REACTIVE        = 1u << 1;
static const uint NO_TRANSPARENCY    = 1u << 2;
static const uint CONTINUOUS_RR      = 1u << 3;
static const uint USE_COLOR_FIREFLY  = 1u << 4;
static const uint WRITE_MASK         = 1u << 5;
static const uint WRITE_COLOR        = 1u << 6;
static const uint RESPONSIVITY_MODE  = 1u << 7;
static const uint COLOR_AS_GIVEN     = 1u << 8;
static const uint BY_ROUGHNESS       = 1u << 9;

Texture2D<float4> reactive_in : register(t0);
Texture2D<float4> transparency_in : register(t1);
Texture2D<float4> color_in : register(t2);
Texture2D<float4> surface_in : register(t3);
RWTexture2D<float> mask_out : register(u0);
RWTexture2D<float4> color_out : register(u1);

float clean_mask(float v)
{
    return isfinite(v) ? saturate(v) : 0.0;
}

static const float BRIGHTEST = 64512.0;

float clean_hdr(float v)
{
    float finite = (isfinite(v) && v > 0.0) ? min(v, 65000.0) : 0.0;
    return asuint(v) == 0x7f800000u ? BRIGHTEST : finite;
}

float hdr_luma(float4 c)
{
    float3 rgb = float3(clean_hdr(c.x), clean_hdr(c.y), clean_hdr(c.z));
    return dot(rgb, float3(0.2126, 0.7152, 0.0722));
}

float marked_part(float4 surface)
{
    bool sky = !any(surface.xyz);
    return sky ? 1.0 : smoothstep(0.15, 0.3, surface.w);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= width || id.y >= height)
        return;

    float firefly = 0.0;
    if ((flags & (USE_COLOR_FIREFLY | WRITE_COLOR)) != 0u)
    {
        uint2 cq = min(id.xy, uint2(c_max_x, c_max_y));
        float4 c = color_in.Load(int3(cq, 0));
        float3 rgb = float3(clean_hdr(c.x), clean_hdr(c.y), clean_hdr(c.z));
        if ((flags & WRITE_COLOR) != 0u)
        {
            float otherwise = (flags & COLOR_AS_GIVEN) != 0u ? 0.0 : 1.0;
            float alpha = isfinite(c.w) ? saturate(c.w) : otherwise;
            color_out[id.xy] = float4(rgb, alpha);
        }
        if ((flags & USE_COLOR_FIREFLY) != 0u)
        {
            float luma = dot(rgb, float3(0.2126, 0.7152, 0.0722));
            if (luma > 4.0)
            {
                float n_sum = 0.0;
                uint n_cnt = 0u;
                int2 ci = int2(cq);
                int2 c_max = int2(int(min(c_max_x, width - 1u)), int(min(c_max_y, height - 1u)));
                [unroll] for (int dy = -1; dy <= 1; ++dy)
                {
                    [unroll] for (int dx = -1; dx <= 1; ++dx)
                    {
                        if (dx == 0 && dy == 0)
                            continue;
                        int2 nq = ci + int2(dx, dy);
                        if (nq.x < 0 || nq.y < 0 || nq.x > c_max.x || nq.y > c_max.y)
                            continue;
                        n_sum += hdr_luma(color_in.Load(int3(nq, 0)));
                        n_cnt += 1u;
                    }
                }
                if (n_cnt > 0u)
                {
                    float neighbor_mean = n_sum / float(n_cnt);
                    if (luma > max(neighbor_mean * 2.5, 2.0))
                    {
                        float ratio = luma / max(neighbor_mean, 0.25);
                        float contrast = saturate((ratio - 2.5) / 1.5);
                        firefly = saturate((luma - 4.0) / 12.0) * 0.85 * contrast;
                        if ((flags & BY_ROUGHNESS) != 0u)
                            firefly *= marked_part(surface_in.Load(int3(id.xy, 0)));
                    }
                }
            }
        }
    }

    if ((flags & WRITE_MASK) != 0u)
    {
        uint2 rq = min(id.xy, uint2(r_max_x, r_max_y));
        uint2 tq = min(id.xy, uint2(t_max_x, t_max_y));
        float r = (flags & NO_REACTIVE) != 0u ? 0.0 : clean_mask(reactive_in.Load(int3(rq, 0)).x);
        float4 ts = transparency_in.Load(int3(tq, 0));
        float t = (flags & NO_TRANSPARENCY) != 0u ? 0.0 : clean_mask(ts.x);
        if ((flags & (TRANSPARENCY_ALPHA | NO_TRANSPARENCY)) == TRANSPARENCY_ALPHA)
            t = max(t, clean_mask(ts.w));
        float title_mask = max(r, t);
        if ((flags & CONTINUOUS_RR) != 0u)
        {
            float m = max(title_mask, firefly);
            mask_out[id.xy] = (flags & RESPONSIVITY_MODE) != 0u ? clamp(m, -1.0, 1.0) : saturate(m);
        }
        else
        {
            mask_out[id.xy] = title_mask >= 0.5 ? 1.0 : 0.0;
        }
    }
}
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::presentation::upscale::dlss) enum RrFormat {
    Bias,
    Responsivity,
}

impl RrFormat {
    fn dxgi(self) -> DXGI_FORMAT {
        match self {
            Self::Bias => DXGI_FORMAT_R8_UNORM,
            Self::Responsivity => DXGI_FORMAT_R16_FLOAT,
        }
    }
}

#[derive(Default)]
pub(in crate::presentation::upscale::dlss) struct RrPrep {
    pub(in crate::presentation::upscale::dlss) mask: Option<*mut c_void>,
    pub(in crate::presentation::upscale::dlss) color: Option<ID3D12Resource>,
}

struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static MADE: OnceLock<Option<Pass>> = OnceLock::new();

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    MADE.get_or_init(|| {
        make(device)
            .inspect_err(|e| tracing::warn!("DLSS: no mask combiner ({e}); the title's masks are not combined"))
            .ok()
    })
    .as_ref()
}

fn make(device: &ID3D12Device) -> Result<Pass, String> {
    let root = root_signature(device)?;
    let pso = pipeline(device, &root, SOURCE)?;
    let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    let views: ID3D12DescriptorHeap = unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: kind,
            NumDescriptors: SETS * VIEWS,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        })
    }
    .map_err(|e| format!("its view heap ({e})"))?;
    crate::memory::host_pools::descriptor_heap(device, &views);
    let (cpu, gpu, step) = unsafe {
        (
            views.GetCPUDescriptorHandleForHeapStart().ptr,
            views.GetGPUDescriptorHandleForHeapStart().ptr,
            device.GetDescriptorHandleIncrementSize(kind),
        )
    };
    Ok(Pass { views, cpu, gpu, step, next: AtomicU32::new(0), root, pso })
}

fn root_signature(device: &ID3D12Device) -> Result<ID3D12RootSignature, String> {
    let ranges = [
        D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 4,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 0,
        },
        D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
            NumDescriptors: 2,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 4,
        },
    ];
    let params = [
        crate::host::root_param_constants(0, CONSTANT_WORDS),
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: ranges.len() as u32,
                    pDescriptorRanges: ranges.as_ptr(),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
    ];
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        NumStaticSamplers: 0,
        pStaticSamplers: std::ptr::null(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    unsafe {
        let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
            .map_err(|e| format!("its root signature ({e})"))?;
        let blob = blob.ok_or("its root signature (no blob)")?;
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes).map_err(|e| format!("its root signature ({e})"))
    }
}

fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature, source: &str) -> Result<ID3D12PipelineState, String> {
    use windows::core::s;
    let code = crate::host::compile(source, s!("main"), s!("cs_5_1")).map_err(|e| format!("its shader ({e})"))?;
    unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        })
    }
    .map_err(|e| format!("its pipeline ({e})"))
}

fn ring_depth_for(dedicated_mib: u64, size: [u32; 2]) -> usize {
    let is_4k = size[0].max(size[1]) >= FOUR_K_DIM;
    let tight_vram = dedicated_mib > 0 && dedicated_mib <= TIGHT_VRAM_MIB;
    if tight_vram || is_4k { 2 } else { 3 }
}

struct Ring<T> {
    size: [u32; 2],
    format: DXGI_FORMAT,
    cap: usize,
    next: usize,
    cooldown: u32,
    textures: Vec<T>,
}

unsafe impl Send for Ring<ID3D12Resource> {}

impl<T: Clone> Ring<T> {
    fn new(size: [u32; 2], format: DXGI_FORMAT, cap: usize, first: T) -> Self {
        let cap = cap.max(1);
        let mut textures = Vec::with_capacity(cap);
        textures.push(first);
        Self { size, format, cap, next: 0, cooldown: 0, textures }
    }

    fn matches(&self, size: [u32; 2], format: DXGI_FORMAT) -> bool {
        self.format == format && self.size[0] >= size[0] && self.size[1] >= size[1] && !self.textures.is_empty()
    }

    fn take_existing(&mut self) -> T {
        let len = self.textures.len();
        let at = self.next % len;
        self.next = (at + 1) % len;
        self.textures[at].clone()
    }

    fn push_and_take(&mut self, texture: T) -> T {
        let before = self.textures.len();
        self.textures.push(texture);
        self.cooldown = 0;
        self.next = if before > 0 { self.next % before } else { 0 };
        self.textures[before].clone()
    }
}

static MASKS: Mutex<Option<Ring<ID3D12Resource>>> = Mutex::new(None);
static COLORS: Mutex<Option<Ring<ID3D12Resource>>> = Mutex::new(None);

pub(in crate::presentation::upscale::dlss) fn clear() {
    for pool in [&MASKS, &COLORS] {
        if let Some(old) = pool.lock().unwrap_or_else(|e| e.into_inner()).take() {
            crate::host::retire_aside(old);
        }
    }
}

type Slot<T> = (Option<T>, Vec<Ring<T>>, Option<T>);

fn acquire_slot<T: Clone>(
    pool: &Mutex<Option<Ring<T>>>,
    size: [u32; 2],
    format: DXGI_FORMAT,
    cap: usize,
    cooldown_on_fail: u32,
    make: impl FnOnce([u32; 2]) -> Option<T>,
) -> Slot<T> {
    let cap = cap.max(1);
    let mut retired = Vec::new();
    let (target_size, target_cap) = {
        let mut guard = pool.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some(existing) if existing.matches(size, format) => {
                if existing.textures.len() >= existing.cap {
                    return (Some(existing.take_existing()), retired, None);
                }
                if existing.cooldown > 0 {
                    existing.cooldown -= 1;
                    return (Some(existing.take_existing()), retired, None);
                }
                (existing.size, existing.cap)
            }
            Some(_) => {
                retired.extend(guard.take());
                (size, cap)
            }
            None => (size, cap),
        }
    };
    let made = make(target_size);
    let mut guard = pool.lock().unwrap_or_else(|e| e.into_inner());
    match made {
        Some(texture) => {
            if let Some(existing) = guard.as_mut()
                && existing.matches(size, format)
            {
                if existing.size == target_size && existing.textures.len() < existing.cap {
                    return (Some(existing.push_and_take(texture)), retired, None);
                }
                return (Some(existing.take_existing()), retired, Some(texture));
            }
            let out = texture.clone();
            retired.extend(guard.replace(Ring::new(target_size, format, target_cap, texture)));
            (Some(out), retired, None)
        }
        None => {
            if let Some(existing) = guard.as_mut()
                && existing.matches(size, format)
            {
                existing.cooldown = cooldown_on_fail;
                return (Some(existing.take_existing()), retired, None);
            }
            (None, retired, None)
        }
    }
}

fn make_texture(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Option<ID3D12Resource> {
    let made = crate::presentation::upscale::own_texture::laid_out_to_read(device, size, format);
    if let Err(e) = &made {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                size = format_args!("{}x{}", size[0], size[1]),
                format = format.0,
                error = %e,
                "DLSS: a combined mask or a clamped colour could not be made (said once)"
            );
        }
    }
    made.ok()
}

fn acquire(pool: &Mutex<Option<Ring<ID3D12Resource>>>, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Option<ID3D12Resource> {
    let copies = crate::presentation::upscale::dlss::sanitize::copies();
    let cap = ring_depth_for(crate::memory::ballast::effective_size() >> 20, size).min(copies);
    let (texture, retired, discarded) =
        acquire_slot(pool, size, format, cap, GROWTH_RETRY_COOLDOWN, |at| make_texture(device, at, format));
    drop(discarded);
    if !retired.is_empty() {
        crate::host::retire(retired);
    }
    texture
}

fn srv_format_and_alpha(format: DXGI_FORMAT) -> Option<(DXGI_FORMAT, bool)> {
    Some(match format {
        DXGI_FORMAT_R8_TYPELESS | DXGI_FORMAT_R8_UNORM => (DXGI_FORMAT_R8_UNORM, false),
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_R16_FLOAT => (DXGI_FORMAT_R16_FLOAT, false),
        DXGI_FORMAT_R16_UNORM => (DXGI_FORMAT_R16_UNORM, false),
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_FLOAT => (DXGI_FORMAT_R32_FLOAT, false),
        DXGI_FORMAT_R8G8_TYPELESS | DXGI_FORMAT_R8G8_UNORM => (DXGI_FORMAT_R8G8_UNORM, false),
        DXGI_FORMAT_R16G16_TYPELESS | DXGI_FORMAT_R16G16_FLOAT => (DXGI_FORMAT_R16G16_FLOAT, false),
        DXGI_FORMAT_R16G16_UNORM => (DXGI_FORMAT_R16G16_UNORM, false),
        DXGI_FORMAT_R32G32_TYPELESS | DXGI_FORMAT_R32G32_FLOAT => (DXGI_FORMAT_R32G32_FLOAT, false),
        DXGI_FORMAT_R11G11B10_FLOAT => (DXGI_FORMAT_R11G11B10_FLOAT, false),
        DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => {
            (DXGI_FORMAT_R8G8B8A8_UNORM, true)
        }
        DXGI_FORMAT_B8G8R8A8_TYPELESS | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => {
            (DXGI_FORMAT_B8G8R8A8_UNORM, true)
        }
        DXGI_FORMAT_R10G10B10A2_TYPELESS | DXGI_FORMAT_R10G10B10A2_UNORM => (DXGI_FORMAT_R10G10B10A2_UNORM, true),
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => (DXGI_FORMAT_R16G16B16A16_FLOAT, true),
        DXGI_FORMAT_R16G16B16A16_UNORM => (DXGI_FORMAT_R16G16B16A16_UNORM, true),
        DXGI_FORMAT_R32G32B32A32_TYPELESS | DXGI_FORMAT_R32G32B32A32_FLOAT => (DXGI_FORMAT_R32G32B32A32_FLOAT, true),
        _ => return None,
    })
}

fn color_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R11G11B10_FLOAT => DXGI_FORMAT_R11G11B10_FLOAT,
        DXGI_FORMAT_R32G32B32A32_TYPELESS | DXGI_FORMAT_R32G32B32A32_FLOAT => DXGI_FORMAT_R32G32B32A32_FLOAT,
        DXGI_FORMAT_R10G10B10A2_TYPELESS | DXGI_FORMAT_R10G10B10A2_UNORM => DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R16G16B16A16_UNORM => DXGI_FORMAT_R16G16B16A16_UNORM,
        _ => return None,
    })
}

fn readable(desc: &D3D12_RESOURCE_DESC) -> Option<(DXGI_FORMAT, bool, [u32; 2])> {
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.DepthOrArraySize == 0
        || desc.SampleDesc.Count != 1
        || desc.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
        || desc.Width == 0
        || desc.Width > u64::from(u32::MAX)
        || desc.Height == 0
    {
        return None;
    }
    let (format, alpha) = srv_format_and_alpha(desc.Format)?;
    Some((format, alpha, [desc.Width as u32, desc.Height]))
}

fn written(texture: &ID3D12Resource, to_write: bool) -> TextureBarrier {
    let rest = (SYNC_ALL, ACCESS_SHADER_RESOURCE, LAYOUT_SHADER_RESOURCE);
    let write = (SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS);
    let (from, to) = if to_write { (rest, write) } else { (write, rest) };
    TextureBarrier {
        sync: [from.0, to.0],
        access: [from.1, to.1],
        layout: [from.2, to.2],
        resource: texture.as_raw(),
        sub: WHOLE,
        flags: 0,
    }
}

struct Args<'a> {
    reactive: Option<&'a ID3D12Resource>,
    transparency: Option<&'a ID3D12Resource>,
    color: Option<&'a ID3D12Resource>,
    roughness: Option<&'a ID3D12Resource>,
    mask_out: Option<(&'a ID3D12Resource, DXGI_FORMAT)>,
    color_out: Option<(&'a ID3D12Resource, DXGI_FORMAT)>,
    continuous_rr: bool,
    responsivity: bool,
    firefly: bool,
    as_given: bool,
    render: [u32; 2],
}

fn flags_of(args: &Args<'_>, transparency_alpha: bool) -> u32 {
    let bit = |on: bool, flag: u32| if on { flag } else { 0 };
    bit(transparency_alpha, TRANSPARENCY_ALPHA)
        | bit(args.reactive.is_none(), NO_REACTIVE)
        | bit(args.transparency.is_none(), NO_TRANSPARENCY)
        | bit(args.continuous_rr, CONTINUOUS_RR)
        | bit(args.firefly && args.color.is_some(), USE_COLOR_FIREFLY)
        | bit(args.mask_out.is_some(), WRITE_MASK)
        | bit(args.color_out.is_some() && args.color.is_some(), WRITE_COLOR)
        | bit(args.responsivity, RESPONSIVITY_MODE)
        | bit(args.as_given, COLOR_AS_GIVEN)
        | bit(args.roughness.is_some(), BY_ROUGHNESS)
}

struct Inputs<'a> {
    views: [(&'a ID3D12Resource, DXGI_FORMAT); 4],
    words: [u32; CONSTANT_WORDS as usize],
}

fn inputs_of<'a>(args: &Args<'a>) -> Option<Inputs<'a>> {
    if args.render.contains(&0) || (args.mask_out.is_none() && args.color_out.is_none()) {
        return None;
    }
    let present = args.reactive.or(args.transparency).or(args.color)?;
    let [reactive, transparency, color] = [args.reactive, args.transparency, args.color].map(|input| input.unwrap_or(present));
    let (r_desc, t_desc, c_desc) = unsafe { (reactive.GetDesc(), transparency.GetDesc(), color.GetDesc()) };
    let (r_format, _, r_size) = readable(&r_desc)?;
    let (t_format, t_alpha, t_size) = readable(&t_desc)?;
    let (c_format, _, c_size) = readable(&c_desc)?;
    let roughness = args.roughness.map_or(Some((color, c_format)), |r| Some((r, readable(&unsafe { r.GetDesc() })?.0)))?;
    let words = [
        args.render[0],
        args.render[1],
        r_size[0] - 1,
        r_size[1] - 1,
        t_size[0] - 1,
        t_size[1] - 1,
        c_size[0] - 1,
        c_size[1] - 1,
        flags_of(args, t_alpha),
    ];
    Some(Inputs { views: [(reactive, r_format), (transparency, t_format), (color, c_format), roughness], words })
}

fn dispatch(list: &HostList, device: &ID3D12Device, pass: &Pass, args: &Args<'_>) -> bool {
    let Some(inputs) = inputs_of(args) else { return false };
    crate::diag::card_time::own(list, "layer: DLSS mask combine");
    let _native = list.list.native_section();
    dispatch_on(&list.list, device, pass, args, &inputs);
    true
}

fn dispatch_on(l: &ID3D12GraphicsCommandList, device: &ID3D12Device, pass: &Pass, args: &Args<'_>, inputs: &Inputs<'_>) {
    let slot = pass.next.fetch_add(1, Relaxed) % SETS * VIEWS;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    let srv = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
        },
    };
    let uav = |format: DXGI_FORMAT| D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
    };
    let (mask_res, mask_format) = args.mask_out.map_or((None, DXGI_FORMAT_R8_UNORM), |(t, f)| (Some(t), f));
    let (color_res, color_out_format) =
        args.color_out.map_or((None, DXGI_FORMAT_R16G16B16A16_FLOAT), |(t, f)| (Some(t), f));
    let outs = [mask_res, color_res];
    let to_write: Vec<TextureBarrier> = outs.iter().flatten().map(|t| written(t, true)).collect();
    let to_rest: Vec<TextureBarrier> = outs.iter().flatten().map(|t| written(t, false)).collect();
    unsafe {
        for (at, (input, format)) in inputs.views.iter().enumerate() {
            device.CreateShaderResourceView(*input, Some(&srv(*format)), cpu(at as u32));
        }
        device.CreateUnorderedAccessView(mask_res, None::<&ID3D12Resource>, Some(&uav(mask_format)), cpu(4));
        device.CreateUnorderedAccessView(color_res, None::<&ID3D12Resource>, Some(&uav(color_out_format)), cpu(5));
        crate::submission::barriers::record_textures(l, &to_write);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.pso);
        l.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, inputs.words.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        l.Dispatch(args.render[0].div_ceil(GROUP), args.render[1].div_ceil(GROUP), 1);
        crate::submission::barriers::record_textures(l, &to_rest);
    }
}

fn sized(render: [u32; 2], alloc: [u32; 2]) -> [u32; 2] {
    [alloc[0].max(render[0]), alloc[1].max(render[1])]
}

pub(in crate::presentation::upscale::dlss) fn record(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    reactive: Option<&ID3D12Resource>,
    transparency: Option<&ID3D12Resource>,
    render: [u32; 2],
    alloc: [u32; 2],
) -> Option<*mut c_void> {
    if render.contains(&0) || (reactive.is_none() && transparency.is_none()) {
        return None;
    }
    let host = crate::host::host()?;
    let device = &host.device;
    let pass = pass(device)?;
    let out = acquire(&MASKS, device, sized(render, alloc), DXGI_FORMAT_R8_UNORM)?;
    let args = Args {
        reactive,
        transparency,
        color: None,
        roughness: None,
        mask_out: Some((&out, DXGI_FORMAT_R8_UNORM)),
        color_out: None,
        continuous_rr: false,
        responsivity: false,
        firefly: false,
        as_given: false,
        render,
    };
    let ok = dispatch(list, device, pass, &args);
    state.after_foreign(list);
    if !ok {
        return None;
    }
    list.keep(&out);
    for input in [reactive, transparency].into_iter().flatten() {
        list.keep(input);
    }
    Some(out.as_raw())
}

#[allow(clippy::too_many_arguments)]
pub(in crate::presentation::upscale::dlss) fn record_rr(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    reactive: Option<&ID3D12Resource>,
    transparency: Option<&ID3D12Resource>,
    color: &ID3D12Resource,
    roughness: Option<&ID3D12Resource>,
    as_given: bool,
    mask_format: Option<RrFormat>,
    clamp_color: bool,
    render: [u32; 2],
    alloc: [u32; 2],
) -> RrPrep {
    if render.contains(&0) || (mask_format.is_none() && !clamp_color) {
        return RrPrep::default();
    }
    let Some(host) = crate::host::host() else { return RrPrep::default() };
    let device = &host.device;
    let Some(pass) = pass(device) else { return RrPrep::default() };
    let size = sized(render, alloc);
    let mask_target = mask_format.and_then(|format| {
        let dxgi = format.dxgi();
        Some((acquire(&MASKS, device, size, dxgi)?, dxgi, format == RrFormat::Responsivity))
    });
    let color_target = if clamp_color {
        let desc = unsafe { color.GetDesc() };
        color_format(desc.Format).and_then(|dxgi| Some((acquire(&COLORS, device, size, dxgi)?, dxgi)))
    } else {
        None
    };
    if mask_target.is_none() && color_target.is_none() {
        return RrPrep::default();
    }
    let args = Args {
        reactive,
        transparency,
        color: Some(color),
        roughness,
        mask_out: mask_target.as_ref().map(|(t, format, _)| (t, *format)),
        color_out: color_target.as_ref().map(|(t, format)| (t, *format)),
        continuous_rr: true,
        responsivity: mask_target.as_ref().is_some_and(|(_, _, responsivity)| *responsivity),
        firefly: mask_target.is_some(),
        as_given,
        render,
    };
    let ok = dispatch(list, device, pass, &args);
    state.after_foreign(list);
    if !ok {
        return RrPrep::default();
    }
    for input in [reactive, transparency, Some(color), roughness].into_iter().flatten() {
        list.keep(input);
    }
    let mask = mask_target.map(|(texture, _, _)| {
        list.keep(&texture);
        texture.as_raw()
    });
    let color = color_target.map(|(texture, _)| {
        list.keep(&texture);
        texture
    });
    RrPrep { mask, color }
}

#[cfg(test)]
fn firefly_mask(rgb: [f32; 3], neighbor_mean: f32) -> f32 {
    let clean = |v: f32| match v {
        f32::INFINITY => 64_512.0,
        v if v > 0.0 => v.min(65000.0),
        _ => 0.0,
    };
    let c = [clean(rgb[0]), clean(rgb[1]), clean(rgb[2])];
    let luma = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
    if luma <= 4.0 || luma <= (neighbor_mean * 2.5).max(2.0) {
        return 0.0;
    }
    let ratio = luma / neighbor_mean.max(0.25);
    let contrast = ((ratio - 2.5) / 1.5).clamp(0.0, 1.0);
    ((luma - 4.0) / 12.0).clamp(0.0, 1.0) * 0.85 * contrast
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_combiner_compiles_and_maps_formats() {
        if let Err(e) = crate::host::compile(SOURCE, windows::core::s!("main"), windows::core::s!("cs_5_1")) {
            panic!("the mask combiner did not compile: {e}");
        }
        assert_eq!(srv_format_and_alpha(DXGI_FORMAT_R8_TYPELESS), Some((DXGI_FORMAT_R8_UNORM, false)));
        assert_eq!(srv_format_and_alpha(DXGI_FORMAT_R8G8B8A8_TYPELESS), Some((DXGI_FORMAT_R8G8B8A8_UNORM, true)));
        assert_eq!(srv_format_and_alpha(DXGI_FORMAT_UNKNOWN), None);
        assert_eq!(color_format(DXGI_FORMAT_R11G11B10_FLOAT), Some(DXGI_FORMAT_R11G11B10_FLOAT));
        assert_eq!(color_format(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB), None);
    }

    #[test]
    fn fireflies_need_contrast_and_light() {
        assert_eq!(firefly_mask([4.0, 4.0, 4.0], 0.5), 0.0);
        assert_eq!(firefly_mask([f32::NAN, f32::NEG_INFINITY, -10.0], 0.5), 0.0);
        assert!((firefly_mask([f32::NAN, f32::INFINITY, -10.0], 0.5) - 0.85).abs() < 1e-5);
        assert_eq!(firefly_mask([12.0, 12.0, 12.0], 12.0), 0.0);
        assert!((firefly_mask([10.0, 10.0, 10.0], 1.0) - 0.425).abs() < 1e-5);
        assert!((firefly_mask([16.0, 16.0, 16.0], 1.0) - 0.85).abs() < 1e-5);
        assert!((firefly_mask([1000.0, 1000.0, 1000.0], 1.0) - 0.85).abs() < 1e-5);
    }

    #[test]
    fn the_ring_is_shallower_on_small_cards_and_at_4k() {
        assert_eq!(ring_depth_for(16_384, [2560, 1440]), 2);
        assert_eq!(ring_depth_for(24_576, [3840, 2160]), 2);
        assert_eq!(ring_depth_for(24_576, [2560, 1440]), 3);
        assert_eq!(ring_depth_for(0, [2560, 1440]), 3);
    }

    #[test]
    fn a_ring_grows_to_its_cap_then_reuses_and_backs_off_on_failure() {
        let pool: Mutex<Option<Ring<u32>>> = Mutex::new(None);
        let size = [8, 8];
        let format = DXGI_FORMAT_R8_UNORM;
        assert_eq!(acquire_slot(&pool, size, format, 2, 5, |_| Some(1)).0, Some(1));
        assert_eq!(acquire_slot(&pool, size, format, 2, 5, |_| Some(2)).0, Some(2));
        assert_eq!(acquire_slot(&pool, size, format, 2, 5, |_| Some(3)).0, Some(1));
        let pool: Mutex<Option<Ring<u32>>> = Mutex::new(None);
        assert_eq!(acquire_slot(&pool, size, format, 3, 5, |_| Some(1)).0, Some(1));
        assert_eq!(acquire_slot(&pool, size, format, 3, 5, |_| None).0, Some(1));
        assert_eq!(pool.lock().unwrap().as_ref().map(|r| r.cooldown), Some(5));
        let (got, retired, _) = acquire_slot(&pool, [16, 16], format, 3, 5, |_| Some(9));
        assert_eq!((got, retired.len()), (Some(9), 1));
    }

    #[test]
    fn the_flags_follow_the_inputs() {
        let r = None;
        let args = Args {
            reactive: r,
            transparency: r,
            color: r,
            roughness: r,
            mask_out: None,
            color_out: None,
            continuous_rr: true,
            responsivity: false,
            firefly: true,
            as_given: false,
            render: [1, 1],
        };
        assert_eq!(flags_of(&args, true), TRANSPARENCY_ALPHA | NO_REACTIVE | NO_TRANSPARENCY | CONTINUOUS_RR);
        let raw = Args { as_given: true, ..args };
        assert_eq!(flags_of(&raw, false), NO_REACTIVE | NO_TRANSPARENCY | CONTINUOUS_RR | COLOR_AS_GIVEN);
    }

    fn cleaned_twice_or_once<T: Copy + Default, R: Copy>(
        [format, read]: [DXGI_FORMAT; 2],
        render: [u32; 2],
        as_given: bool,
        texel: impl Fn(u32) -> T,
    ) -> [Vec<R>; 2] {
        use crate::presentation::upscale::dlss::sanitize::clean_color_on;
        const SIDE: u32 = 256;
        let mut b = crate::presentation::upscale::rr::bench::Bench::new();
        let size = [SIDE; 2];
        let given = b.picture(format, size, |x, y| texel(y * SIDE + x));
        let mut empty = || b.picture(format, size, |_, _| T::default());
        let [cleaned, twice, once] = [empty(), empty(), empty()];
        let masks = [0; 2].map(|_| b.picture(DXGI_FORMAT_R8_UNORM, size, |_, _| 0u8));
        let _cleaning = clean_color_on(&b.list, &b.device, &given, &cleaned, render);
        let pass = make(&b.device).expect("the combiner");
        let ways = [(&cleaned, &twice, &masks[0], false), (&given, &once, &masks[1], as_given)];
        for (color, color_out, mask_out, as_given) in ways {
            let args = Args {
                reactive: None,
                transparency: None,
                color: Some(color),
                roughness: None,
                mask_out: Some((mask_out, DXGI_FORMAT_R8_UNORM)),
                color_out: Some((color_out, format)),
                continuous_rr: true,
                responsivity: false,
                firefly: true,
                as_given,
                render,
            };
            let inputs = inputs_of(&args).expect("inputs it reads");
            dispatch_on(&b.list, &b.device, &pass, &args, &inputs);
        }
        let read = if read == format { [&twice, &once] } else { [&masks[0], &masks[1]] };
        b.read::<R>(&read).try_into().ok().expect("two pictures")
    }

    fn same_cleaned_once<T>(format: DXGI_FORMAT, render: [u32; 2], texel: impl Fn(u32) -> T)
    where
        T: Copy + Default + PartialEq + std::fmt::Debug,
    {
        let [twice, once] = cleaned_twice_or_once::<T, T>([format; 2], render, true, &texel);
        let apart = twice.iter().zip(&once).enumerate().find(|(_, (twice, once))| twice != once);
        assert_eq!(apart, None, "format {}: the colour", format.0);
        assert!(twice.iter().filter(|&&texel| texel != T::default()).count() > twice.len() / 4);
        let [twice, once] = cleaned_twice_or_once::<T, u8>([format, DXGI_FORMAT_R8_UNORM], render, true, &texel);
        assert_eq!(twice, once, "format {}: the mask", format.0);
        let lit = twice.iter().filter(|&&mask| mask > 0).count();
        assert!((100..twice.len() - 100).contains(&lit), "{lit} fireflies");
    }

    #[test]
    fn a_lone_bright_point_is_marked_by_how_rough_its_surface_is_only_when_the_roughness_is_given() {
        const SIDE: u32 = 72;
        const STEP: u32 = 8;
        const ROUGHNESS: [f32; 9] = [0.0, 0.03, 0.15, 0.1875, 0.225, 0.2625, 0.3, 0.6, 1.0];
        let format = DXGI_FORMAT_R32G32B32A32_FLOAT;
        let lone = |x: u32, y: u32| x % STEP == 4 && y % STEP == 4;
        let mut b = crate::presentation::upscale::rr::bench::Bench::new();
        let size = [SIDE; 2];
        let color = b.picture(format, size, |x, y| if lone(x, y) { [100.0f32, 100.0, 100.0, 1.0] } else { [0.5, 0.5, 0.5, 1.0] });
        let normals = b.picture(format, size, |x, _| [0.0f32, 0.0, 1.0, ROUGHNESS[(x / STEP) as usize]]);
        let masks = [0; 2].map(|_| b.picture(DXGI_FORMAT_R8_UNORM, size, |_, _| 0u8));
        let pass = make(&b.device).expect("the combiner");
        for (mask, roughness) in masks.iter().zip([None, Some(&normals)]) {
            let args = Args {
                reactive: None,
                transparency: None,
                color: Some(&color),
                roughness,
                mask_out: Some((mask, DXGI_FORMAT_R8_UNORM)),
                color_out: None,
                continuous_rr: true,
                responsivity: false,
                firefly: true,
                as_given: true,
                render: size,
            };
            let inputs = inputs_of(&args).expect("inputs it reads");
            dispatch_on(&b.list, &b.device, &pass, &args, &inputs);
        }
        let read = b.read::<u8>(&[&masks[0], &masks[1]]);
        let kept = |roughness: f32| {
            let t = ((roughness - 0.15) / 0.15).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let whole = firefly_mask([100.0; 3], 0.5);
        for (at, seen) in (0..SIDE * SIDE).zip(read[0].iter().zip(&read[1])) {
            let (x, y) = (at % SIDE, at / SIDE);
            let roughness = ROUGHNESS[(x / STEP) as usize];
            let marked = if lone(x, y) { whole } else { 0.0 };
            for (seen, expected) in [(*seen.0, marked), (*seen.1, marked * kept(roughness))] {
                assert!((f32::from(seen) - expected * 255.0).abs() <= 1.0, "{x}, {y}, roughness {roughness}: {seen} for {expected}");
            }
        }
    }

    #[test]
    fn the_sky_keeps_its_mark_and_a_pane_or_water_seen_from_any_side_does_not() {
        const SIDE: u32 = 48;
        const STEP: u32 = 8;
        const SURFACES: [[f32; 4]; 6] = [
            [0.0; 4],
            [0.0, 0.0, 1.0, 0.03],
            [0.0, 0.0, -1.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [0.0, -1.0, 0.0, 0.0],
            [0.577, -0.577, 0.577, 0.6],
        ];
        const KEEPS: [bool; 6] = [true, false, false, false, false, true];
        let format = DXGI_FORMAT_R32G32B32A32_FLOAT;
        let lone = |x: u32, y: u32| x % STEP == 4 && y % STEP == 4;
        let mut b = crate::presentation::upscale::rr::bench::Bench::new();
        let size = [SIDE; 2];
        let color = b.picture(format, size, |x, y| if lone(x, y) { [100.0f32, 100.0, 100.0, 1.0] } else { [0.5, 0.5, 0.5, 1.0] });
        let normals = b.picture(format, size, |x, _| SURFACES[(x / STEP) as usize]);
        let mask = b.picture(DXGI_FORMAT_R8_UNORM, size, |_, _| 0u8);
        let pass = make(&b.device).expect("the combiner");
        let args = Args {
            reactive: None,
            transparency: None,
            color: Some(&color),
            roughness: Some(&normals),
            mask_out: Some((&mask, DXGI_FORMAT_R8_UNORM)),
            color_out: None,
            continuous_rr: true,
            responsivity: false,
            firefly: true,
            as_given: true,
            render: size,
        };
        let inputs = inputs_of(&args).expect("inputs it reads");
        dispatch_on(&b.list, &b.device, &pass, &args, &inputs);
        let read = b.read::<u8>(&[&mask]);
        let whole = firefly_mask([100.0; 3], 0.5) * 255.0;
        for (at, &seen) in (0..SIDE * SIDE).zip(&read[0]) {
            let (x, y) = (at % SIDE, at / SIDE);
            let surface = (x / STEP) as usize;
            let expected = if lone(x, y) && KEEPS[surface] { whole } else { 0.0 };
            assert!((f32::from(seen) - expected).abs() <= 1.0, "{x}, {y}, {:?}: {seen} for {expected}", SURFACES[surface]);
        }
    }

    #[test]
    fn no_normal_that_the_panes_or_the_water_can_write_is_taken_for_the_sky() {
        const SIDE: u32 = 4096;
        let own = SOURCE.split_once("[numthreads").expect("the entry").0;
        let theirs = [include_str!("../../rr/beer/notes.hlsl"), include_str!("../../rr/beer/surface.hlsl")].concat();
        let entry = "
            [numthreads(8, 8, 1)]
            void main(uint3 id : SV_DispatchThreadID)
            {
                float3 n = f16tof32(f32tof16(unpack_normal(id.y * 4096u + id.x)));
                mask_out[id.xy] = marked_part(float4(id.x == 5u && id.y == 7u ? 0.0 : n, 0.0));
            }";
        let mut b = crate::presentation::upscale::rr::bench::Bench::new();
        let size = [SIDE; 2];
        let given = b.picture(DXGI_FORMAT_R8_UNORM, [8; 2], |_, _| 0u8);
        let mask = b.picture(DXGI_FORMAT_R8_UNORM, size, |_, _| 9u8);
        let mut pass = make(&b.device).expect("the combiner");
        pass.pso = pipeline(&b.device, &pass.root, &format!("{own}{theirs}{entry}")).expect("the normals' program");
        let args = Args {
            reactive: Some(&given),
            transparency: None,
            color: None,
            roughness: None,
            mask_out: Some((&mask, DXGI_FORMAT_R8_UNORM)),
            color_out: None,
            continuous_rr: false,
            responsivity: false,
            firefly: false,
            as_given: false,
            render: size,
        };
        let inputs = inputs_of(&args).expect("inputs it reads");
        dispatch_on(&b.list, &b.device, &pass, &args, &inputs);
        let read = b.read::<u8>(&[&mask]);
        let taken: Vec<_> = read[0].iter().enumerate().filter(|&(_, &seen)| seen != 0).map(|(at, &seen)| (at, seen)).take(8).collect();
        assert_eq!((read[0].len(), taken), (1 << 24, vec![(7 * 4096 + 5, 255)]), "the one point with no normal, alone");
    }

    fn stays_lit<T>(format: DXGI_FORMAT, [sky, sun]: [T; 2], lit: T)
    where
        T: Copy + Default + PartialEq + std::fmt::Debug,
    {
        const SUN: u32 = 100 * 256 + 100;
        let texel = |i| if i == SUN { sun } else { sky };
        for picture in cleaned_twice_or_once::<T, T>([format; 2], [256, 256], true, texel) {
            assert_eq!(picture[SUN as usize], lit, "format {}: the sun", format.0);
            assert_eq!(picture.iter().filter(|&&texel| texel == sky).count(), picture.len() - 1);
        }
    }

    #[test]
    fn a_light_past_what_a_colour_holds_stays_the_brightest_point_of_the_sky() {
        let half = [[0x4800u16, 0x4900, 0x4A00, 0x3C00], [0x7C00, 0x7C00, 0x7C00, 0x3C00]];
        stays_lit(DXGI_FORMAT_R16G16B16A16_FLOAT, half, [0x7BE0, 0x7BE0, 0x7BE0, 0x3C00]);
        let small = |r: u32, g: u32, b: u32| r | g << 11 | b << 22;
        let sun = small(0x7C0, 0x7C0, 0x3E0);
        stays_lit(DXGI_FORMAT_R11G11B10_FLOAT, [small(0x480, 0x490, 0x250), sun], small(0x7BE, 0x7BE, 0x3DF));
        let whole = [[8.0f32, 9.0, 10.0, 1.0], [f32::INFINITY, f32::INFINITY, f32::INFINITY, 1.0]];
        stays_lit(DXGI_FORMAT_R32G32B32A32_FLOAT, whole, [64_512.0, 64_512.0, 64_512.0, 1.0]);
    }

    #[test]
    fn ray_reconstruction_reads_the_same_colour_and_mask_cleaned_once_or_twice() {
        let halves = |i: u32| [i as u16, (i * 0x9E37) as u16, (i * 0x6D2B) as u16, (i * 0x5BD1 + 0x7C00) as u16];
        let mixed = |i: u32| (i + 1).wrapping_mul(0x9E37_79B1).rotate_left(i % 32);
        same_cleaned_once(DXGI_FORMAT_R16G16B16A16_FLOAT, [256, 256], halves);
        same_cleaned_once(DXGI_FORMAT_R16G16B16A16_FLOAT, [250, 243], halves);
        same_cleaned_once(DXGI_FORMAT_R11G11B10_FLOAT, [256, 256], mixed);
        same_cleaned_once(DXGI_FORMAT_R32G32B32A32_FLOAT, [256, 256], |i| [0, 1, 2, 3].map(|n| mixed(4 * i + n)));
        let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let [twice, untold] = cleaned_twice_or_once::<[u16; 4], [u16; 4]>([format; 2], [256, 256], false, halves);
        let apart: Vec<_> = twice.iter().zip(&untold).filter(|(twice, untold)| twice != untold).collect();
        assert_eq!(apart.len(), 2048, "a colour whose alpha is not a number");
        assert!(apart.iter().all(|(twice, untold)| twice[..3] == untold[..3] && [twice[3], untold[3]] == [0, 0x3C00]));
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::host::HostList;
use crate::submission::barriers::{ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS, SYNC_ALL, TextureBarrier};

pub(super) const SOURCE: &str = include_str!("guides.hlsl");

pub(super) const CONSTANT_WORDS: u32 = 16;
const READS: u32 = 4;
const WRITES: u32 = 3;
const VIEWS: u32 = READS + WRITES;
const RING: u32 = 64;
const GROUP: u32 = 8;

const LAYOUT_SHADER_RESOURCE: u32 = 6;
const SYNC_COMPUTE_SHADING: u32 = 0x80;
const NON_PIXEL_SHADER_RESOURCE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(0x40);
const GUIDE_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

const SRGB_VIEW: u32 = 1;
const NORMALS_IN_VIEW: u32 = 2;
pub(super) const REGENERATION: u32 = 4;
pub(super) const UNWRITTEN_NEUTRAL: u32 = 8;
pub(super) const SKY_BY_DEPTH: u32 = 16;
pub(super) const DEPTH_INVERTED: u32 = 32;
pub(super) const WATER_AT_DISPATCH: u32 = 512;

pub(crate) struct Sources {
    pub(crate) textures: [Arc<crate::textures::resource::HostTexture>; 3],
}

#[derive(Clone)]
pub(crate) struct Depth {
    pub(crate) copy: Arc<crate::textures::resource::HostTexture>,
    pub(crate) inverted: bool,
}

struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    guides: ID3D12PipelineState,
    show: OnceLock<Option<ID3D12PipelineState>>,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static PASS: OnceLock<Result<Pass, String>> = OnceLock::new();
static PASS_ASKED: AtomicBool = AtomicBool::new(false);

fn behind_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = unwritten_by(std::env::var("COROQ_RR_GUIDES_BEHIND").ok().as_deref());
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: the guides' pass made on a thread of its own, Super Resolution answering until it is \
             (COROQ_RR_GUIDES_BEHIND)"
        );
        on
    })
}

fn pass() -> Result<&'static Pass, String> {
    if let Some(made) = PASS.get() {
        return made.as_ref().map_err(Clone::clone);
    }
    if !behind_on() {
        return pass_now();
    }
    if !PASS_ASKED.swap(true, Relaxed) {
        let spawned = std::thread::Builder::new().name("coroq-rr-guides".into()).spawn(|| {
            let _ = pass_now();
        });
        if let Err(e) = spawned {
            let _ = PASS.set(Err(format!("no thread to make its pass on ({e})")));
        }
    }
    Err("its pass is still being made".to_owned())
}

fn pass_now() -> Result<&'static Pass, String> {
    PASS.get_or_init(|| {
        std::panic::catch_unwind(make_pass).unwrap_or_else(|_| Err("its pass panicked while being made".to_owned()))
    })
    .as_ref()
    .map_err(Clone::clone)
}

pub(super) fn still_making() -> bool {
    if PASS.get().is_some() || !behind_on() {
        return false;
    }
    let _ = pass();
    PASS.get().is_none()
}

fn make_pass() -> Result<Pass, String> {
    let host = crate::host::host().ok_or("no host device")?;
    let device = &host.device;
    let root = root_signature(device)?;
    let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    let views: ID3D12DescriptorHeap = unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: kind,
            NumDescriptors: RING * VIEWS,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        })
    }
    .map_err(|e| format!("its view heap ({e})"))?;
    crate::memory::host_pools::descriptor_heap(device, &views);
    let guides = pipeline(device, &root, false)?;
    let (cpu, gpu, step) = unsafe {
        (views.GetCPUDescriptorHandleForHeapStart().ptr, views.GetGPUDescriptorHandleForHeapStart().ptr, device.GetDescriptorHandleIncrementSize(kind))
    };
    tracing::info!("Reconstruction guides: pass created");
    Ok(Pass { views, cpu, gpu, step, next: AtomicU32::new(0), root, guides, show: OnceLock::new() })
}

pub(super) fn root_signature(device: &ID3D12Device) -> Result<ID3D12RootSignature, String> {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, READS, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, WRITES, READS)];
    let params = [
        crate::host::root_param_constants(0, CONSTANT_WORDS),
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: ranges.len() as u32, pDescriptorRanges: ranges.as_ptr() },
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
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).map_err(|e| format!("its root signature ({e})"))?;
        let blob = blob.ok_or("its root signature (no blob)")?;
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes).map_err(|e| format!("its root signature ({e})"))
    }
}

pub(super) fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature, show: bool) -> Result<ID3D12PipelineState, String> {
    use windows::core::s;
    let source = if show {
        format!("#define SHOW 1\n{SOURCE}")
    } else if guide_decode_on() {
        format!("#define GUIDE_DECODE 1\n{SOURCE}")
    } else {
        SOURCE.to_owned()
    };
    let code = crate::host::compile(&source, s!("main"), s!("cs_5_1")).map_err(|e| format!("its shader ({e})"))?;
    unsafe {
        crate::diag::start_memory::watch(
            crate::diag::start_memory::Made::Own,
            || "Reconstruction guides pipeline".to_owned(),
            || {
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
            },
        )
    }
    .map_err(|e| format!("its pipeline ({e})"))
}

struct Guides {
    textures: [ID3D12Resource; 3],
    size: [u32; 2],
    render: [u32; 2],
}

unsafe impl Send for Guides {}

static GUIDES: Mutex<Option<Guides>> = Mutex::new(None);
static LIVE: AtomicBool = AtomicBool::new(false);

pub(super) fn release() -> Option<[u32; 2]> {
    if !(LIVE.load(Relaxed) && LIVE.swap(false, Relaxed)) {
        return None;
    }
    let old = GUIDES.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    let size = old.size;
    crate::host::retire(old.textures);
    Some(size)
}

pub(super) fn prepare(render: [u32; 2]) -> Result<(), String> {
    pass_now()?;
    textures_for(render)?;
    Ok(())
}

fn textures_for(render: [u32; 2]) -> Result<[ID3D12Resource; 3], String> {
    let mut guides = GUIDES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(g) = guides.as_ref()
        && g.size[0] >= render[0]
        && g.size[1] >= render[1]
    {
        return Ok(g.textures.clone());
    }
    let host = crate::host::host().ok_or("no host device")?;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Alignment: 0,
        Width: u64::from(render[0]),
        Height: render[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: GUIDE_FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let make = || -> Result<ID3D12Resource, String> {
        let mut made: Option<ID3D12Resource> = None;
        unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, NON_PIXEL_SHADER_RESOURCE, None, &mut made) }
            .map_err(|e| format!("a guide of {}x{} ({e})", render[0], render[1]))?;
        let made = made.ok_or("a guide (none made)")?;
        crate::memory::host_pools::committed(crate::memory::host_pools::Pool::Sharpen, &heap, &made);
        Ok(made)
    };
    let textures = [make()?, make()?, make()?];
    tracing::info!(
        size = format_args!("{}x{}", render[0], render[1]),
        mb = (u64::from(render[0]) * u64::from(render[1]) * 8 * 3) >> 20,
        "Reconstruction guides: diffuse and specular albedo, normals and roughness"
    );
    *guides = Some(Guides { textures: textures.clone(), size: render, render: [0, 0] });
    LIVE.store(true, Relaxed);
    Ok(textures)
}

pub(super) fn kept(render: [u32; 2]) -> bool {
    GUIDES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|g| g.render == render)
}

pub(super) fn last(list: &HostList, render: [u32; 2]) -> Option<[*mut c_void; 3]> {
    let guides = GUIDES.lock().unwrap_or_else(|e| e.into_inner());
    let g = guides.as_ref().filter(|g| g.render == render)?;
    for t in &g.textures {
        list.keep(t);
    }
    Some(g.textures.each_ref().map(|t| t.as_raw()))
}

fn normals_in_view() -> bool {
    static VIEW: OnceLock<bool> = OnceLock::new();
    *VIEW.get_or_init(|| {
        let view = std::env::var("COROQ_DLSS_RR_NORMALS").is_ok_and(|v| v.trim().eq_ignore_ascii_case("view"));
        if view {
            tracing::info!("DLSS Ray Reconstruction: the G-buffer's normals taken in view space (COROQ_DLSS_RR_NORMALS=view)");
        }
        view
    })
}

pub(super) fn read_format(format: u32, srgb: bool) -> Option<(u32, bool)> {
    const TYPELESS: u32 = 27;
    const UNORM: u32 = 28;
    const UNORM_SRGB: u32 = 29;
    match format {
        TYPELESS if srgb => Some((UNORM_SRGB, true)),
        TYPELESS | UNORM => Some((UNORM, false)),
        UNORM_SRGB => Some((UNORM_SRGB, true)),
        _ => None,
    }
}

fn unwritten_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = unwritten_by(std::env::var("COROQ_RR_UNWRITTEN").ok().as_deref());
        tracing::info!(on, "DLSS Ray Reconstruction: neutral guides where no geometry wrote (COROQ_RR_UNWRITTEN)");
        on
    })
}

pub(super) fn unwritten_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn guide_decode_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = guide_decode_by(std::env::var("COROQ_RR_GUIDE_DECODE").ok().as_deref());
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: the specular reflectance of shading models 6, 19, 21 and 22 decoded from the \
             material in the albedo's alpha (COROQ_RR_GUIDE_DECODE)"
        );
        on
    })
}

fn guide_decode_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

pub(super) fn sky_depth_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = unwritten_by(std::env::var("COROQ_RR_SKY_DEPTH").ok().as_deref());
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: the sky's guides wherever the depth is the far plane's, whatever the G-buffer holds \
             there (COROQ_RR_SKY_DEPTH)"
        );
        on
    })
}

pub(super) fn depth_view_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R32G8X24_TYPELESS => Some(DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS),
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_FLOAT => Some(DXGI_FORMAT_R32_FLOAT),
        DXGI_FORMAT_R24G8_TYPELESS => Some(DXGI_FORMAT_R24_UNORM_X8_TYPELESS),
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_R16_UNORM => Some(DXGI_FORMAT_R16_UNORM),
        _ => None,
    }
}

pub(super) fn depth_read(copy: &crate::textures::resource::HostTexture, render: [u32; 2]) -> Option<DXGI_FORMAT> {
    let d = unsafe { copy.texture.GetDesc() };
    let fits = d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && d.SampleDesc.Count == 1
        && d.DepthOrArraySize == 1
        && d.Width >= u64::from(render[0])
        && d.Height >= render[1]
        && d.Flags.0 & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE.0 == 0;
    fits.then(|| depth_view_format(d.Format)).flatten()
}

pub(super) fn with_depth(mut words: [u32; CONSTANT_WORDS as usize], inverted: Option<bool>) -> [u32; CONSTANT_WORDS as usize] {
    if let Some(inverted) = inverted {
        words[2] |= SKY_BY_DEPTH | (u32::from(inverted) * DEPTH_INVERTED);
    }
    words
}

pub(super) fn constants(render: [u32; 2], m: &super::Matrices, srgb: bool, view: bool) -> [u32; CONSTANT_WORDS as usize] {
    let f = f32::to_bits;
    let flags = (u32::from(srgb) * SRGB_VIEW) | (u32::from(view) * NORMALS_IN_VIEW);
    [
        render[0],
        render[1],
        flags,
        0,
        f(m.right[0]),
        f(m.right[1]),
        f(m.right[2]),
        f(2.0 / render[0].max(1) as f32),
        f(m.up[0]),
        f(m.up[1]),
        f(m.up[2]),
        f(2.0 / render[1].max(1) as f32),
        f(m.forward[0]),
        f(m.forward[1]),
        f(m.forward[2]),
        0,
    ]
}

fn guide_barrier(texture: &ID3D12Resource, to_write: bool) -> TextureBarrier {
    let rest = (SYNC_ALL, ACCESS_SHADER_RESOURCE, LAYOUT_SHADER_RESOURCE);
    let write = (SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS);
    let (from, to) = if to_write { (rest, write) } else { (write, rest) };
    TextureBarrier {
        sync: [from.0, to.0],
        access: [from.1, to.1],
        layout: [from.2, to.2],
        resource: texture.as_raw(),
        sub: crate::submission::barriers::WHOLE,
        flags: 0,
    }
}

fn srv(format: DXGI_FORMAT) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() } },
    }
}

fn uav(format: DXGI_FORMAT) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
    }
}

fn reads(sources: &Sources) -> Result<(Vec<D3D12_SHADER_RESOURCE_VIEW_DESC>, bool), String> {
    let mut srgb = false;
    let mut reads = Vec::with_capacity(3);
    for (i, source) in sources.textures.iter().enumerate() {
        let format = unsafe { source.texture.GetDesc() }.Format.0 as u32;
        let (view, decodes) = read_format(format, i == 0).ok_or_else(|| format!("target {i} of the G-buffer is of format {format}"))?;
        srgb |= i == 0 && decodes;
        reads.push(srv(DXGI_FORMAT(view as i32)));
    }
    Ok((reads, srgb))
}

pub(super) fn record(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    sources: &Sources,
    depth: Option<&Depth>,
    render: [u32; 2],
    m: &super::Matrices,
    regeneration: bool,
) -> Result<[ID3D12Resource; 3], String> {
    pass()?;
    let guides = textures_for(render)?;
    reads(sources)?;
    let _native = list.list.native_section();
    crate::diag::card_time::own(list, if regeneration { "layer: FSR guides" } else { "layer: DLSS Ray Reconstruction's guides" });
    let l: &ID3D12GraphicsCommandList = &list.list;
    record_on(l, sources, depth, render, m, regeneration, &guides)?;
    for g in &guides {
        list.keep(g);
    }
    state.after_foreign(list);
    if let Some(g) = GUIDES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        g.render = render;
    }
    Ok(guides)
}

pub(super) fn reserve(list: &HostList, render: [u32; 2]) -> Result<[ID3D12Resource; 3], String> {
    pass()?;
    let guides = textures_for(render)?;
    for g in &guides {
        list.keep(g);
    }
    if let Some(g) = GUIDES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        g.render = render;
    }
    Ok(guides)
}

pub(super) fn record_on(
    l: &ID3D12GraphicsCommandList,
    sources: &Sources,
    depth: Option<&Depth>,
    render: [u32; 2],
    m: &super::Matrices,
    regeneration: bool,
    guides: &[ID3D12Resource; 3],
) -> Result<(), String> {
    let pass = pass()?;
    let host = crate::host::host().ok_or("no host device")?;
    let (reads, srgb) = reads(sources)?;
    let write = uav(GUIDE_FORMAT);
    let mut constants = constants(render, m, srgb, !regeneration && normals_in_view());
    let mut depth_view = None;
    if regeneration {
        constants[2] |= REGENERATION;
    } else {
        if unwritten_on() {
            constants[2] |= UNWRITTEN_NEUTRAL;
        }
        depth_view = depth.and_then(|d| depth_read(&d.copy, render).map(|format| (d, format)));
        constants = with_depth(constants, depth_view.map(|(d, _)| d.inverted));
    }
    let slot = pass.next.fetch_add(1, Relaxed) % RING * VIEWS;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    unsafe {
        for (i, (source, read)) in sources.textures.iter().zip(&reads).enumerate() {
            host.device.CreateShaderResourceView(&source.texture, Some(read), cpu(i as u32));
        }
        match depth_view {
            Some((d, format)) => host.device.CreateShaderResourceView(&d.copy.texture, Some(&srv(format)), cpu(3)),
            None => host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&srv(DXGI_FORMAT_R32_FLOAT)), cpu(3)),
        }
        for (i, guide) in guides.iter().enumerate() {
            host.device.CreateUnorderedAccessView(guide, None::<&ID3D12Resource>, Some(&write), cpu(READS + i as u32));
        }
        crate::submission::barriers::record_textures(l, &guides.each_ref().map(|g| guide_barrier(g, true)));
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.guides);
        l.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        l.Dispatch(render[0].div_ceil(GROUP), render[1].div_ceil(GROUP), 1);
        crate::submission::barriers::record_textures(l, &guides.each_ref().map(|g| guide_barrier(g, false)));
    }
    if !regeneration {
        note_made(depth_view.is_some());
    }
    Ok(())
}

pub(super) fn water_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = unwritten_by(std::env::var("COROQ_RR_WATER").ok().as_deref()) && !normals_in_view();
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: a calm water surface's guides at the dispatch where the guides made at the \
             submission found the sky and the depth there has a surface (COROQ_RR_WATER)"
        );
        on
    })
}

pub(super) static WATER_PASSES: AtomicU32 = AtomicU32::new(0);

pub(super) fn record_water(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    depth: &Depth,
    render: [u32; 2],
    m: &super::Matrices,
    guides: [&ID3D12Resource; 3],
) -> Result<(), String> {
    let pass = pass()?;
    let host = crate::host::host().ok_or("no host device")?;
    let format = depth_read(&depth.copy, render).ok_or("its depth's format or size")?;
    let _native = list.list.native_section();
    crate::diag::card_time::own(list, "layer: DLSS Ray Reconstruction's water guides");
    let l: &ID3D12GraphicsCommandList = &list.list;
    let mut words = with_depth(constants(render, m, false, false), Some(depth.inverted));
    words[2] |= WATER_AT_DISPATCH;
    let slot = pass.next.fetch_add(1, Relaxed) % RING * VIEWS;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    let write = uav(GUIDE_FORMAT);
    unsafe {
        for at in 0..3 {
            host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&srv(GUIDE_FORMAT)), cpu(at));
        }
        host.device.CreateShaderResourceView(&depth.copy.texture, Some(&srv(format)), cpu(3));
        for (at, guide) in guides.iter().enumerate() {
            host.device.CreateUnorderedAccessView(*guide, None::<&ID3D12Resource>, Some(&write), cpu(READS + at as u32));
        }
        crate::submission::barriers::record_textures(l, &guides.map(|g| guide_barrier(g, true)));
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.guides);
        l.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, words.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        l.Dispatch(render[0].div_ceil(GROUP), render[1].div_ceil(GROUP), 1);
        crate::submission::barriers::record_textures(l, &guides.map(|g| guide_barrier(g, false)));
    }
    for guide in guides {
        list.keep(guide);
    }
    state.after_foreign(list);
    WATER_PASSES.fetch_add(1, Relaxed);
    Ok(())
}

static MADE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

fn note_made(sky: bool) {
    if sky {
        MADE[0].fetch_add(1, Relaxed);
    }
    MADE[1].fetch_add(1, Relaxed);
}

pub(super) fn made_counts() -> [u32; 2] {
    MADE.each_ref().map(|c| c.swap(0, Relaxed))
}

fn shown() -> Option<u32> {
    static SHOWN: OnceLock<Option<u32>> = OnceLock::new();
    *SHOWN.get_or_init(|| {
        let value = std::env::var("COROQ_DLSS_RR_VIEW").ok()?;
        let which = match value.trim().to_ascii_lowercase().as_str() {
            "diffuse" => 0,
            "specular" => 1,
            "normals" => 2,
            "roughness" => 3,
            _ => {
                tracing::warn!(value, "DLSS Ray Reconstruction: COROQ_DLSS_RR_VIEW is none of diffuse, specular, normals, roughness");
                return None;
            }
        };
        tracing::info!(guide = value.trim(), "DLSS Ray Reconstruction: a guide shown over the picture (COROQ_DLSS_RR_VIEW)");
        Some(which)
    })
}

pub(crate) fn show(list: &HostList, state: &mut crate::submission::draw::State, output: *mut c_void, render: [u32; 2], upscale: [u32; 2]) {
    let Some(which) = shown() else { return };
    let (Ok(pass), Some(host)) = (pass(), crate::host::host()) else { return };
    let Some(pipeline) = pass.show.get_or_init(|| pipeline(&host.device, &pass.root, true).inspect_err(|e| tracing::warn!("DLSS Ray Reconstruction: no guide view: {e}")).ok()).as_ref()
    else {
        return;
    };
    let Some(output) = (unsafe { ID3D12Resource::from_raw_borrowed(&output) }) else { return };
    let guides = {
        let guides = GUIDES.lock().unwrap_or_else(|e| e.into_inner());
        let Some(g) = guides.as_ref() else { return };
        g.textures.clone()
    };
    let format = unsafe { output.GetDesc() }.Format;
    if !super::super::sharpen::supports_sample_and_store(&host.device, format) {
        return;
    }
    let read = srv(GUIDE_FORMAT);
    let write = uav(format);
    let f = f32::to_bits;
    let mut constants = [0u32; CONSTANT_WORDS as usize];
    constants[0] = upscale[0];
    constants[1] = upscale[1];
    constants[2] = which << 8;
    constants[7] = f(render[0] as f32 / upscale[0].max(1) as f32);
    constants[11] = f(render[1] as f32 / upscale[1].max(1) as f32);
    let slot = pass.next.fetch_add(1, Relaxed) % RING * VIEWS;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    let _native = list.list.native_section();
    let l = &list.list;
    unsafe {
        for (i, guide) in guides.iter().enumerate() {
            host.device.CreateShaderResourceView(guide, Some(&read), cpu(i as u32));
        }
        host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&srv(DXGI_FORMAT_R32_FLOAT)), cpu(3));
        host.device.CreateUnorderedAccessView(output, None::<&ID3D12Resource>, Some(&write), cpu(READS));
        for at in READS + 1..VIEWS {
            host.device.CreateUnorderedAccessView(None::<&ID3D12Resource>, None::<&ID3D12Resource>, Some(&uav(GUIDE_FORMAT)), cpu(at));
        }
        let after_writes = TextureBarrier {
            sync: [SYNC_ALL, SYNC_COMPUTE_SHADING],
            access: [ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS],
            layout: [LAYOUT_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS],
            resource: output.as_raw(),
            sub: crate::submission::barriers::WHOLE,
            flags: 0,
        };
        crate::submission::barriers::record_textures(l, &[after_writes]);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(pipeline);
        l.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        l.Dispatch(upscale[0].div_ceil(GROUP), upscale[1].div_ceil(GROUP), 1);
    }
    for g in &guides {
        list.keep(g);
    }
    state.after_foreign(list);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_and_the_pass_agree() {
        for (name, value) in [
            ("UNWRITTEN_NEUTRAL", UNWRITTEN_NEUTRAL),
            ("SKY_BY_DEPTH", SKY_BY_DEPTH),
            ("DEPTH_INVERTED", DEPTH_INVERTED),
            ("WATER_AT_DISPATCH", WATER_AT_DISPATCH),
        ] {
            assert!(SOURCE.contains(&format!("static const uint {name} = {value}u;")), "{name}");
        }
        assert!(SOURCE.contains("Texture2D<float> depth_in : register(t3);"));
        assert_eq!((READS, WRITES, VIEWS, CONSTANT_WORDS), (4, 3, 7, 16));
    }

    #[test]
    fn a_depth_target_is_read_through_its_depth_plane() {
        assert_eq!(depth_view_format(DXGI_FORMAT_R32G8X24_TYPELESS), Some(DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS));
        assert_eq!(depth_view_format(DXGI_FORMAT_R32_TYPELESS), Some(DXGI_FORMAT_R32_FLOAT));
        assert_eq!(depth_view_format(DXGI_FORMAT_R24G8_TYPELESS), Some(DXGI_FORMAT_R24_UNORM_X8_TYPELESS));
        assert_eq!(depth_view_format(DXGI_FORMAT_D32_FLOAT), None);
        assert_eq!(depth_view_format(DXGI_FORMAT_R8G8B8A8_UNORM), None);
    }

    #[test]
    fn the_depth_flags_follow_the_far_plane() {
        let base = [0u32; CONSTANT_WORDS as usize];
        assert_eq!(with_depth(base, Some(true))[2], SKY_BY_DEPTH | DEPTH_INVERTED);
        assert_eq!(with_depth(base, Some(false))[2], SKY_BY_DEPTH);
        assert_eq!(with_depth(base, None)[2], 0);
        assert!(unwritten_by(None) && unwritten_by(Some("1")) && !unwritten_by(Some(" 0 ")));
    }
}

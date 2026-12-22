// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::device::object::This;
use crate::host::HostList;
use crate::submission::barriers::{
    ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS, SYNC_ALL, TextureBarrier,
};

pub(crate) const RESOLVE: &str = "71883e40620a567a";
const VIEWS_SLOT: usize = 1;
const RESOLVES: [(&str, u64); 6] = [
    (RESOLVE, 2),
    ("0ffd3b911e35e7d0", 7),
    ("6547aeeef562cc81", 7),
    ("4031c6c05fa7ec48", 5),
    ("81c535cf85fd9fd5", 5),
    ("3c9d23fa83d63d43", 5),
];
pub(crate) const SIZE_VIEW: (usize, u64) = (0, 129);
pub(crate) const ENTRY_BYTES: u64 = 32;

const SOURCE: &str = include_str!("hit.hlsl");
const CONSTANT_WORDS: u32 = 8;
const READS: u32 = 4;
const VIEWS: u32 = READS + 1;
const WATER_KEPT: u32 = 32;
const SETS: u32 = 64;
const GROUP: u32 = 8;
const RING: usize = 4;
const ALONE: usize = 0;
const LATELY: u64 = 3;
const HIT_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16_FLOAT;
const NON_PIXEL_SHADER_RESOURCE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(0x40);
const LAYOUT_SHADER_RESOURCE: u32 = 6;
const SYNC_COMPUTE_SHADING: u32 = 0x80;

pub(crate) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted_by(std::env::var("COROQ_RR_HIT_DISTANCE").ok().as_deref());
        tracing::info!(on, "DLSS Ray Reconstruction: the reflections' hit distance given as a guide (COROQ_RR_HIT_DISTANCE)");
        on
    })
}

fn wanted_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    Bilateral = 0,
    Nearest = 1,
    Legacy = 2,
}

impl Filter {
    fn word(self) -> &'static str {
        match self {
            Filter::Bilateral => "bilateral3",
            Filter::Nearest => "nearest",
            Filter::Legacy => "legacy",
        }
    }
}

fn filter() -> Filter {
    static FILTER: OnceLock<Filter> = OnceLock::new();
    *FILTER.get_or_init(|| {
        let filter = filter_by(std::env::var("COROQ_RR_HIT_FILTER").ok().as_deref());
        tracing::info!(
            filter = filter.word(),
            "DLSS Ray Reconstruction: the reflections' hit distance filter (COROQ_RR_HIT_FILTER: bilateral3 over 3x3 \
             texels stopped by depth and normals, up to 1000 m; nearest; legacy, 5x5 by depth up to 64 m)"
        );
        filter
    })
}

fn filter_by(value: Option<&str>) -> Filter {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("nearest" | "point") => Filter::Nearest,
        Some("legacy" | "harmonic" | "harmonic5") => Filter::Legacy,
        _ => Filter::Bilateral,
    }
}

pub(crate) fn view(program: &str) -> Option<(usize, u64)> {
    RESOLVES.iter().find(|(resolve, _)| *resolve == program).map(|&(_, entry)| (VIEWS_SLOT, entry))
}

pub(crate) fn asked() -> bool {
    wanted()
        && !super::idle()
        && super::asked()
        && !super::ended_for_the_run()
        && crate::presentation::upscale::dlss::upscaler() == crate::presentation::upscale::dlss::DLSS
}

struct Pass {
    device: ID3D12Device,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    snapshot: ID3D12PipelineState,
    decode: ID3D12PipelineState,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static MADE: OnceLock<Option<Pass>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);

fn pass() -> Option<&'static Pass> {
    if let Some(made) = MADE.get() {
        return made.as_ref();
    }
    if !STARTED.swap(true, Relaxed) {
        let spawned = std::thread::Builder::new().name("coroq-rr-hit".into()).spawn(|| {
            let made = make().inspect_err(|e| tracing::warn!("DLSS Ray Reconstruction: no hit distance guide: {e}")).ok();
            let _ = MADE.set(made);
        });
        if spawned.is_err() {
            let _ = MADE.set(None);
        }
    }
    None
}

fn make() -> Result<Pass, String> {
    make_on(&crate::host::host().ok_or("no host device")?.device)
}

fn make_on(device: &ID3D12Device) -> Result<Pass, String> {
    let root = root_signature(device)?;
    let snapshot = pipeline(device, &root, true)?;
    let decode = pipeline(device, &root, false)?;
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
        (views.GetCPUDescriptorHandleForHeapStart().ptr, views.GetGPUDescriptorHandleForHeapStart().ptr, device.GetDescriptorHandleIncrementSize(kind))
    };
    tracing::info!("DLSS Ray Reconstruction: the hit distance passes are made");
    Ok(Pass { device: device.clone(), views, cpu, gpu, step, next: AtomicU32::new(0), root, snapshot, decode })
}

fn root_signature(device: &ID3D12Device) -> Result<ID3D12RootSignature, String> {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, READS, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1, READS)];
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

fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature, snapshot: bool) -> Result<ID3D12PipelineState, String> {
    use windows::core::s;
    let source = if snapshot { format!("#define SNAPSHOT 1\n{SOURCE}") } else { SOURCE.to_owned() };
    let code = crate::host::compile(&source, s!("main"), s!("cs_5_1")).map_err(|e| format!("its shader ({e})"))?;
    unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        })
    }
    .map_err(|e| format!("its pipeline ({e})"))
}

fn texture(device: &ID3D12Device, size: [u32; 2]) -> Option<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: HIT_FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, NON_PIXEL_SHADER_RESOURCE, None, &mut made) }.ok()?;
    let made = made?;
    crate::memory::host_pools::committed(crate::memory::host_pools::Pool::Sharpen, &heap, &made);
    Some(made)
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

fn uav() -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: HIT_FORMAT,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
    }
}

fn run(
    l: &ID3D12GraphicsCommandList,
    pass: &Pass,
    pso: &ID3D12PipelineState,
    reads: [Option<(&ID3D12Resource, DXGI_FORMAT)>; READS as usize],
    out: &ID3D12Resource,
    constants: &[u32; CONSTANT_WORDS as usize],
    groups: [u32; 2],
) {
    let slot = pass.next.fetch_add(1, Relaxed) % SETS * VIEWS;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    unsafe {
        for (i, read) in reads.iter().enumerate() {
            match read {
                Some((resource, format)) => pass.device.CreateShaderResourceView(*resource, Some(&srv(*format)), cpu(i as u32)),
                None => pass.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&srv(HIT_FORMAT)), cpu(i as u32)),
            }
        }
        pass.device.CreateUnorderedAccessView(out, None::<&ID3D12Resource>, Some(&uav()), cpu(READS));
        crate::submission::barriers::record_textures(l, &[written(out, true)]);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(pso);
        l.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        l.Dispatch(groups[0].div_ceil(GROUP), groups[1].div_ceil(GROUP), 1);
        crate::submission::barriers::record_textures(l, &[written(out, false)]);
    }
}

struct Slot {
    texture: ID3D12Resource,
    lease: Arc<()>,
}

struct Ring {
    size: [u32; 2],
    slots: Vec<Slot>,
    next: usize,
    newest: Option<(usize, u64)>,
    in_order: bool,
}

unsafe impl Send for Ring {}

static RINGS: Mutex<Option<Ring>> = Mutex::new(None);

struct Snapshot {
    texture: ID3D12Resource,
    size: [u32; 2],
    lease: Arc<()>,
}

fn ahead() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted_by(std::env::var("COROQ_RR_HIT_AHEAD").ok().as_deref());
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: a dispatch recorded before the reflections of its frame reads their hit distance \
             too, which the card writes first (COROQ_RR_HIT_AHEAD=0: no distance in that frame)"
        );
        on
    })
}

fn comes(at: u64, frame: u64, kept: [u32; 2], render: [u32; 2]) -> bool {
    frame.saturating_sub(at) <= LATELY && [render, render.map(|side| side.div_ceil(2))].contains(&kept)
}

static READ: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn counts() -> [u64; 3] {
    READ.each_ref().map(|count| count.swap(0, Relaxed))
}

fn newest(render: [u32; 2]) -> Option<Snapshot> {
    let frame = crate::submission::frame::current();
    let rings = RINGS.lock().unwrap_or_else(|e| e.into_inner());
    let found = rings.as_ref().and_then(|ring| ring.newest.map(|(index, at)| (ring, index, at)));
    let read = match found {
        Some((_, _, at)) if at == frame => 0,
        Some((ring, _, at)) if ring.in_order && ahead() && comes(at, frame, ring.size, render) => 1,
        _ => 2,
    };
    READ[read].fetch_add(1, Relaxed);
    let (ring, index, _) = found.filter(|_| read != 2)?;
    let slot = &ring.slots[index];
    Some(Snapshot { texture: slot.texture.clone(), size: ring.size, lease: Arc::clone(&slot.lease) })
}

pub(crate) fn read_size(at: u64, len: u32) -> Option<[f32; 2]> {
    if at == 0 || len < 8 || crate::memory::regions::touches_taken(at as usize, 8) {
        return None;
    }
    let mut bytes = [0u8; 8];
    if !crate::host::read_title(at as *const u8, &mut bytes) {
        return None;
    }
    Some([f32::from_le_bytes(bytes[0..4].try_into().ok()?), f32::from_le_bytes(bytes[4..8].try_into().ok()?)])
}

fn distance_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R16G16B16A16_FLOAT | DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R16_FLOAT | DXGI_FORMAT_R16_TYPELESS => DXGI_FORMAT_R16_FLOAT,
        _ => return None,
    })
}

fn active_size(source: [u32; 2], constants: Option<[f32; 2]>, full_resolution: bool) -> Option<[u32; 2]> {
    if source[0] == 0 || source[1] == 0 {
        return None;
    }
    match constants {
        Some([w, h])
            if w.is_finite()
                && h.is_finite()
                && w >= 1.0
                && h >= 1.0
                && w <= source[0] as f32 + 0.5
                && h <= source[1] as f32 + 0.5 =>
        {
            Some([(w.round() as u32).clamp(1, source[0]), (h.round() as u32).clamp(1, source[1])])
        }
        Some(_) => None,
        None if full_resolution => Some(source),
        None => Some([source[0].div_ceil(2), source[1].div_ceil(2)]),
    }
}

pub(crate) fn snapshot(list: &HostList, source: This, constants: Option<[f32; 2]>) -> bool {
    const READ: u32 = 0x40;
    let Some(pass) = pass() else { return false };
    let Some(copy) = crate::textures::resource::host_copy_made(source) else { return false };
    let desc = unsafe { copy.texture.GetDesc() };
    let one_picture = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.DepthOrArraySize == 1
        && desc.SampleDesc.Count == 1
        && (1..=u64::from(u32::MAX)).contains(&desc.Width)
        && desc.Height > 0;
    let Some(format) = distance_format(desc.Format).filter(|_| one_picture) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                format = desc.Format.0,
                width = desc.Width,
                height = desc.Height,
                "DLSS Ray Reconstruction: the reflections' hit distance is not where it was looked for (no guide; said once)"
            );
        }
        return false;
    };
    let at = super::at_dispatch(list, &copy);
    if !crate::submission::barriers::layout_permits(at.named.unwrap_or(at.submitted), ACCESS_SHADER_RESOURCE) {
        return false;
    }
    let source_size = [desc.Width as u32, desc.Height];
    let Some(active) = active_size(source_size, constants, crate::raytracing::reflections::full_resolution()) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                source = format_args!("{}x{}", source_size[0], source_size[1]),
                constants = ?constants,
                "DLSS Ray Reconstruction: the reflections' size does not fit their hit distance texture (no guide; said once)"
            );
        }
        return false;
    };
    let Some(host) = crate::host::host() else { return false };
    let frame = crate::submission::frame::current();
    let in_order = !(crate::host::compute_queue::enabled() || crate::host::compute_queue::in_use());
    let places = if in_order { ALONE + 1 } else { RING };
    let (slot, retired) = {
        let mut rings = RINGS.lock().unwrap_or_else(|e| e.into_inner());
        let mut retired = Vec::new();
        if rings.as_ref().is_none_or(|r| r.size != active || r.slots.len() < places) {
            let made: Option<Vec<Slot>> =
                (0..places).map(|_| texture(&host.device, active).map(|texture| Slot { texture, lease: Arc::new(()) })).collect();
            let Some(slots) = made else { return false };
            RINGS_LIVE.store(true, Relaxed);
            if let Some(old) = rings.replace(Ring { size: active, slots, next: 0, newest: None, in_order }) {
                retired.extend(old.slots.into_iter().map(|s| s.texture));
            }
        }
        let Some(ring) = rings.as_mut() else { return false };
        ring.in_order = in_order;
        let len = ring.slots.len();
        let unread = |&i: &usize| Arc::strong_count(&ring.slots[i].lease) == 1;
        let free = if in_order { Some(ALONE) } else { (0..len).map(|k| (ring.next + k) % len).find(unread) };
        let Some(i) = free else {
            ring.newest = None;
            return false;
        };
        if !in_order && ring.newest.is_some_and(|(n, _)| n == i) {
            ring.newest = None;
        }
        ring.next = (i + 1) % len;
        let slot = &ring.slots[i];
        ((i, slot.texture.clone(), Arc::clone(&slot.lease)), retired)
    };
    for old in &retired {
        list.keep(old);
    }
    list.uses(source, &copy, READ);
    let (i, target, lease) = slot;
    let constants_words = [active[0], active[1], 0, 0, 0, 0, 0, 0];
    {
        let _native = list.list.native_section();
        let l: &ID3D12GraphicsCommandList = &list.list;
        run(l, pass, &pass.snapshot, [Some((&copy.texture, format)), None, None, None], &target, &constants_words, active);
    }
    list.keep(&target);
    list.keep(&copy.texture);
    list.hold(Box::new(lease));
    {
        let mut rings = RINGS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ring) = rings.as_mut()
            && ring.size == active
            && ring.newest.is_none_or(|(_, f)| f <= frame)
        {
            ring.newest = Some((i, frame));
        }
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            active = format_args!("{}x{}", active[0], active[1]),
            source = format_args!("{}x{}", source_size[0], source_size[1]),
            "DLSS Ray Reconstruction: the reflections' hit distance is taken at their temporal resolve"
        );
    }
    true
}

fn depth_view_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_D32_FLOAT | DXGI_FORMAT_R32_FLOAT => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_D24_UNORM_S8_UINT => DXGI_FORMAT_R24_UNORM_X8_TYPELESS,
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_UNORM => DXGI_FORMAT_R16_UNORM,
        _ => return None,
    })
}

struct Output {
    texture: ID3D12Resource,
    size: [u32; 2],
}

unsafe impl Send for Output {}

static OUTPUT: Mutex<Option<Output>> = Mutex::new(None);

static OUTPUT_LIVE: AtomicBool = AtomicBool::new(false);
static RINGS_LIVE: AtomicBool = AtomicBool::new(false);

pub(super) fn release() {
    if OUTPUT_LIVE.load(Relaxed)
        && OUTPUT_LIVE.swap(false, Relaxed)
        && let Some(old) = OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).take()
    {
        crate::host::retire(old.texture);
    }
    if RINGS_LIVE.load(Relaxed)
        && RINGS_LIVE.swap(false, Relaxed)
        && let Some(old) = RINGS.lock().unwrap_or_else(|e| e.into_inner()).take()
    {
        crate::host::retire(old.slots.into_iter().map(|s| s.texture).collect::<Vec<_>>());
    }
}

fn output(device: &ID3D12Device, render: [u32; 2]) -> Option<ID3D12Resource> {
    let mut out = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(o) = out.as_ref()
        && o.size[0] >= render[0]
        && o.size[1] >= render[1]
    {
        return Some(o.texture.clone());
    }
    let made = texture(device, render)?;
    *out = Some(Output { texture: made.clone(), size: render });
    OUTPUT_LIVE.store(true, Relaxed);
    Some(made)
}

pub(crate) struct Frame<'a> {
    pub(crate) render: [u32; 2],
    pub(crate) depth: &'a ID3D12Resource,
    pub(crate) planes: [f32; 2],
    pub(crate) depth_inverted: bool,
}

pub(crate) fn decode(list: &HostList, normals: *mut c_void, f: &Frame, water: Option<&ID3D12Resource>) -> Option<*mut c_void> {
    if !wanted() || normals.is_null() {
        return None;
    }
    let pass = pass()?;
    let hit = newest(f.render)?;
    let host = crate::host::host()?;
    let normals = unsafe { ID3D12Resource::from_raw_borrowed(&normals) }?;
    let out = output(&host.device, f.render)?;
    let desc = unsafe { f.depth.GetDesc() };
    let depth_format = (desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.DepthOrArraySize == 1
        && desc.SampleDesc.Count == 1
        && (desc.Flags & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE) == D3D12_RESOURCE_FLAG_NONE
        && desc.Width >= u64::from(f.render[0])
        && desc.Height >= f.render[1])
        .then(|| depth_view_format(desc.Format))
        .flatten();
    let flags = 1
        | (u32::from(f.depth_inverted) << 1)
        | (u32::from(depth_format.is_some()) << 2)
        | ((filter() as u32) << 3)
        | (u32::from(water.is_some()) * WATER_KEPT);
    let words = [f.render[0], f.render[1], flags, 0, f.planes[0].to_bits(), f.planes[1].to_bits(), hit.size[0], hit.size[1]];
    let reads = [
        Some((normals, DXGI_FORMAT_R16G16B16A16_FLOAT)),
        Some((&hit.texture, HIT_FORMAT)),
        depth_format.map(|format| (f.depth, format)),
        water.map(|water| (water, super::water::KEPT_FORMAT)),
    ];
    {
        let _native = list.list.native_section();
        let l: &ID3D12GraphicsCommandList = &list.list;
        run(l, pass, &pass.decode, reads, &out, &words, f.render);
    }
    list.keep(&out);
    list.keep(&hit.texture);
    list.hold(Box::new(hit.lease));
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            render = format_args!("{}x{}", f.render[0], f.render[1]),
            snapshot = format_args!("{}x{}", hit.size[0], hit.size[1]),
            depth = depth_format.is_some(),
            "DLSS Ray Reconstruction: the reflections' hit distance given (DLSSD.SpecularHitDistance)"
        );
    }
    Some(out.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_active_region_follows_the_constants_or_the_resolution() {
        assert_eq!(active_size([1920, 1080], Some([960.0, 540.0]), false), Some([960, 540]));
        assert_eq!(active_size([1920, 1080], Some([1920.0, 1080.0]), false), Some([1920, 1080]));
        assert_eq!(active_size([1920, 1080], Some([3840.0, 2160.0]), false), None);
        assert_eq!(active_size([1920, 1080], Some([f32::NAN, 540.0]), true), None);
        assert_eq!(active_size([1920, 1080], None, true), Some([1920, 1080]));
        assert_eq!(active_size([1921, 1081], None, false), Some([961, 541]));
        assert_eq!(active_size([0, 1080], None, false), None);
    }

    #[test]
    fn a_distance_that_the_card_writes_first_is_read_while_the_reflections_go_on() {
        let render = [1713, 961];
        for kept in [render, [857, 481]] {
            assert!((0..=LATELY).all(|since| comes(100, 100 + since, kept, render)), "{kept:?}");
            assert!(!comes(100, 101 + LATELY, kept, render));
        }
        assert!(!comes(100, 101, [856, 480], render) && !comes(100, 101, [1280, 720], render));
        assert!(ALONE < RING);
    }

    #[test]
    fn the_hit_filter_is_bilateral_unless_asked_and_agrees_with_the_shader() {
        assert_eq!(filter_by(None), Filter::Bilateral);
        assert_eq!(filter_by(Some("bilateral3")), Filter::Bilateral);
        assert_eq!(filter_by(Some(" Nearest ")), Filter::Nearest);
        assert_eq!(filter_by(Some("legacy")), Filter::Legacy);
        assert_eq!(filter_by(Some("x")), Filter::Bilateral);
        for (name, value) in [("FILTER_BILATERAL", Filter::Bilateral), ("FILTER_NEAREST", Filter::Nearest), ("FILTER_LEGACY", Filter::Legacy)] {
            assert!(SOURCE.contains(&format!("static const uint {name} = {}u;", value as u32)), "{name}");
        }
    }

    #[test]
    fn the_guide_is_on_unless_turned_off() {
        assert!(wanted_by(None) && wanted_by(Some("1")));
        assert!(!wanted_by(Some("0")) && !wanted_by(Some(" OFF ")));
    }

    #[test]
    fn the_reconstruction_bias_mask_is_off_unless_asked() {
        assert!(!super::super::bias_mask_by(None) && !super::super::bias_mask_by(Some("0")));
        assert!(super::super::bias_mask_by(Some("1")) && super::super::bias_mask_by(Some(" On ")));
    }

    #[test]
    fn the_views_sit_where_each_resolve_reads_them() {
        let half_size = [("71883e40620a567a", 16)];
        let full_size = [("0ffd3b911e35e7d0", 56), ("6547aeeef562cc81", 56)];
        let one_pass = [("4031c6c05fa7ec48", 40), ("81c535cf85fd9fd5", 40), ("3c9d23fa83d63d43", 40)];
        for (program, words) in half_size.into_iter().chain(full_size).chain(one_pass) {
            assert_eq!(view(program).map(|(slot, entry)| (slot, entry * ENTRY_BYTES)), Some((1, words * 4)), "{program}");
        }
        assert_eq!(SIZE_VIEW.1 * ENTRY_BYTES, 1032 * 4);
        for (at, (program, _)) in RESOLVES.iter().enumerate() {
            assert!(RESOLVES[..at].iter().all(|(other, _)| other != program), "{program}");
        }
        for of_the_water in ["9a33a94e28209a2f", "cdaa46da629ca631", "441c0b3940ddfa2d", "049459e0c78e0d50"] {
            assert_eq!(view(of_the_water), None);
        }
        assert_eq!(view(""), None);
        assert_eq!(view("71883e40620a567"), None);
    }

    #[test]
    fn a_distance_is_read_with_or_without_the_colour_beside_it() {
        assert_eq!(distance_format(DXGI_FORMAT_R16G16B16A16_TYPELESS), Some(DXGI_FORMAT_R16G16B16A16_FLOAT));
        assert_eq!(distance_format(DXGI_FORMAT_R16G16B16A16_FLOAT), Some(DXGI_FORMAT_R16G16B16A16_FLOAT));
        assert_eq!(distance_format(DXGI_FORMAT_R16_TYPELESS), Some(DXGI_FORMAT_R16_FLOAT));
        assert_eq!(distance_format(DXGI_FORMAT_R16_FLOAT), Some(DXGI_FORMAT_R16_FLOAT));
        for other in [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R32_UINT] {
            assert_eq!(distance_format(other), None, "{}", other.0);
        }
    }

    #[test]
    fn a_distance_is_given_everywhere_but_on_the_kept_water() {
        use super::super::bench::{Bench, half};
        use super::super::water::KEPT_FORMAT;
        assert!(SOURCE.contains(&format!("static const uint WATER_KEPT = {WATER_KEPT}u;")));
        let size = [16, 8];
        for keeps in [false, true] {
            let mut b = Bench::new();
            let pass = make_on(&b.device).expect("the passes");
            let traced = if keeps {
                (b.picture(DXGI_FORMAT_R16_FLOAT, size, |_, _| 0x4400u16), DXGI_FORMAT_R16_FLOAT)
            } else {
                (b.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, |_, _| [0x4400u16, 0, 0, 0]), DXGI_FORMAT_R16G16B16A16_FLOAT)
            };
            let normals = b.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, |x, _| [0u16, if x == 15 { 0 } else { 0x3C00 }, 0, 0]);
            let depth = b.picture(DXGI_FORMAT_R32_FLOAT, size, |_, _| 0.02f32);
            let water = b.picture(KEPT_FORMAT, size, |x, _| [0u16, 0, u16::from((4..12).contains(&x)), 0]);
            let [snapshot, out] = [0; 2].map(|_: u32| b.picture(HIT_FORMAT, size, |_, _| 0u16));
            let words = [size[0], size[1], 0, 0, 0, 0, 0, 0];
            run(&b.list, &pass, &pass.snapshot, [Some((&traced.0, traced.1)), None, None, None], &snapshot, &words, size);
            let flags = 1 | 2 | 4 | (u32::from(keeps) * WATER_KEPT);
            let words = [size[0], size[1], flags, 0, 0.1f32.to_bits(), 1000f32.to_bits(), size[0], size[1]];
            let reads = [
                Some((&normals, DXGI_FORMAT_R16G16B16A16_FLOAT)),
                Some((&snapshot, HIT_FORMAT)),
                Some((&depth, DXGI_FORMAT_R32_FLOAT)),
                keeps.then_some((&water, KEPT_FORMAT)),
            ];
            run(&b.list, &pass, &pass.decode, reads, &out, &words, size);
            let given: Vec<f32> = b.read::<u16>(&[&out])[0].iter().map(|&bits| half(bits)).collect();
            for (at, distance) in given.iter().enumerate() {
                let x = at % 16;
                let expected = match x {
                    4..12 if keeps => 0.0,
                    15 => 65504.0,
                    _ => 4.0,
                };
                assert_eq!(*distance, expected, "pixel {x}, water kept {keeps}");
            }
        }
    }
}

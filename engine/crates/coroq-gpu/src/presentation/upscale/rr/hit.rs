// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::water::REFUSED_BEFORE_SAID;
use crate::device::object::This;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::presentation::middle_image::RECONSTRUCTION;
use crate::submission::barriers::{
    ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS, SYNC_ALL, TextureBarrier,
};

pub(crate) const RESOLVE: &str = "71883e40620a567a";
const VIEWS_SLOT: usize = 1;
const RESOLVES: [(&str, u64, MeasuredFrom); 6] = [
    (RESOLVE, 2, MeasuredFrom::TheSurface),
    ("0ffd3b911e35e7d0", 7, MeasuredFrom::TheSurface),
    ("6547aeeef562cc81", 7, MeasuredFrom::TheSurface),
    ("4031c6c05fa7ec48", 5, MeasuredFrom::TheEye),
    ("81c535cf85fd9fd5", 5, MeasuredFrom::TheEye),
    ("3c9d23fa83d63d43", 5, MeasuredFrom::TheEye),
];
const WATER_RESOLVES: [(&str, [u64; 2]); 5] = [
    ("9a33a94e28209a2f", [2, 6]),
    ("cdaa46da629ca631", [2, 6]),
    ("441c0b3940ddfa2d", [2, 5]),
    ("efa08e9c39dd660b", [2, 4]),
    ("a1e398046e064c21", [2, 4]),
];
pub(crate) const SIZE_VIEW: (usize, u64) = (0, 129);
pub(crate) const ENTRY_BYTES: u64 = 32;

const SOURCE: &str = include_str!("hit.hlsl");
const CONSTANT_WORDS: u32 = 8;
const READS: u32 = 5;
const VIEWS: u32 = READS + 1;
const WATER_KEPT: u32 = 32;
const WATER_HIT: u32 = 64;
const FROM_THE_EYE: u32 = 1;
const SETS: u32 = 64;
const GROUP: u32 = 8;
const RING: usize = 4;
const ALONE: usize = 0;
const LATELY: u64 = 3;
const HIT_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16_FLOAT;
const LAYOUT_SHADER_RESOURCE: u32 = 6;
const SYNC_COMPUTE_SHADING: u32 = 0x80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MeasuredFrom {
    TheSurface,
    TheEye,
}

pub(crate) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted_by(std::env::var("COROQ_RR_HIT_DISTANCE").ok().as_deref());
        tracing::info!(on, "DLSS Ray Reconstruction: the reflections' hit distance given as a guide (COROQ_RR_HIT_DISTANCE)");
        on
    })
}

fn on_the_water() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = turned_on_by(std::env::var("COROQ_RR_HIT_WATER").ok().as_deref());
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: the hit distance of the water's own reflections given on the water \
             (COROQ_RR_HIT_WATER=1; none on the water when not set)"
        );
        on
    })
}

fn wanted_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off"))
}

fn turned_on_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on"))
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
    #[cfg(test)]
    let program = for_test::known_as(program);
    RESOLVES.iter().find(|(resolve, ..)| *resolve == program).map(|&(_, entry, _)| (VIEWS_SLOT, entry))
}

pub(crate) fn measured(program: &str) -> MeasuredFrom {
    RESOLVES.iter().find(|(resolve, ..)| *resolve == program).map_or(MeasuredFrom::TheSurface, |&(.., from)| from)
}

#[cfg(test)]
pub(crate) mod for_test {
    use super::*;
    use crate::submission::barriers::{ACCESS_COPY_SOURCE, LAYOUT_COPY_SOURCE, record_textures};

    static PROGRAM: OnceLock<String> = OnceLock::new();

    pub(crate) fn resolves_of_the_ground() -> &'static [(&'static str, u64, MeasuredFrom)] {
        &RESOLVES
    }

    pub(crate) fn resolves(program: &str) {
        PROGRAM.set(program.to_owned()).expect("set once");
        while MADE.get().is_none() {
            _ = pass();
            std::thread::yield_now();
        }
    }

    pub(super) fn known_as(program: &str) -> &str {
        if PROGRAM.get().is_some_and(|resolves| resolves == program) { RESOLVE } else { program }
    }

    pub(crate) fn copies(list: &ID3D12GraphicsCommandList, onto: &ID3D12Resource) {
        let rings = RINGS[Surface::Ground as usize].lock().unwrap_or_else(|e| e.into_inner());
        let kept = rings.as_ref().and_then(|ring| ring.newest.map(|(index, _)| &ring.slots[index].texture)).expect("the distances kept");
        let read = (ACCESS_SHADER_RESOURCE, LAYOUT_SHADER_RESOURCE);
        let copied = (ACCESS_COPY_SOURCE, LAYOUT_COPY_SOURCE);
        let turned = |from: (u32, u32), to: (u32, u32)| {
            let whole = TextureBarrier { access: [from.0, to.0], layout: [from.1, to.1], ..written(kept, true) };
            record_textures(list, &[TextureBarrier { sync: [SYNC_ALL; 2], ..whole }]);
        };
        turned(read, copied);
        unsafe { list.CopyResource(onto, kept) };
        turned(copied, read);
    }
}

pub(crate) fn water_views(program: &str) -> Option<[(usize, u64); 2]> {
    let (_, entries) = WATER_RESOLVES.iter().find(|(resolve, _)| *resolve == program)?;
    Some(entries.map(|entry| (VIEWS_SLOT, entry)))
}

fn given_on_the_water() -> bool {
    on_the_water() && filter() != Filter::Legacy
}

pub(crate) fn asked_on_water() -> bool {
    asked() && given_on_the_water()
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
    snapshots: [ID3D12PipelineState; SURFACES],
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
    let snapshots = [pipeline(device, &root, Some("SNAPSHOT"))?, pipeline(device, &root, Some("WATER_SNAPSHOT"))?];
    let decode = pipeline(device, &root, None)?;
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
    Ok(Pass { device: device.clone(), views, cpu, gpu, step, next: AtomicU32::new(0), root, snapshots, decode })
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

fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature, part: Option<&str>) -> Result<ID3D12PipelineState, String> {
    use windows::core::s;
    let source = part.map_or_else(|| SOURCE.to_owned(), |part| format!("#define {part} 1\n{SOURCE}"));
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
    crate::presentation::upscale::own_texture::laid_out_to_read(device, size, HIT_FORMAT).ok()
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Surface {
    Ground = 0,
    Water = 1,
}

const SURFACES: usize = 2;

static RINGS: [Mutex<Option<Ring>>; SURFACES] = [const { Mutex::new(None) }; SURFACES];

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

const ON_THE_WATER: usize = 3;
const IN_THE_MIDDLE: usize = 4;
static READ: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

pub(super) fn counts() -> [u64; 5] {
    READ.each_ref().map(|count| count.swap(0, Relaxed))
}

fn newest(of: Surface, render: [u32; 2]) -> Option<Snapshot> {
    let frame = crate::submission::frame::current();
    let rings = RINGS[of as usize].lock().unwrap_or_else(|e| e.into_inner());
    let found = rings.as_ref().and_then(|ring| ring.newest.map(|(index, at)| (ring, index, at)));
    let read = match found {
        Some((_, _, at)) if at == frame => 0,
        Some((ring, _, at)) if ring.in_order && ahead() && comes(at, frame, ring.size, render) => 1,
        _ => 2,
    };
    match of {
        Surface::Ground => _ = READ[read].fetch_add(1, Relaxed),
        Surface::Water if read != 2 => _ = READ[ON_THE_WATER].fetch_add(1, Relaxed),
        Surface::Water => {}
    }
    let (ring, index, _) = found.filter(|_| read != 2)?;
    let slot = &ring.slots[index];
    Some(Snapshot { texture: slot.texture.clone(), size: ring.size, lease: Arc::clone(&slot.lease) })
}

fn goes_with_the_middle() -> bool {
    const SWITCH: &str = "COROQ_MIDDLE_IMAGE_RR_HIT";
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let on = || {
        let on = wanted_by(std::env::var(SWITCH).ok().as_deref()) && crate::host::middle::upscaled_too(RECONSTRUCTION);
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: the reflections' hit distance goes to where the image in the middle sees them \
             ({SWITCH}=0: it stays where the title's image saw them)"
        );
        on
    };
    *ON.get_or_init(on) && TURNS.on()
}

pub(crate) struct Taken {
    texture: ID3D12Resource,
    lease: Arc<()>,
}

unsafe impl Send for Taken {}

impl Taken {
    pub(crate) fn stays_with(&self, list: &HostList) {
        list.keep(&self.texture);
        list.hold(Box::new(Arc::clone(&self.lease)));
    }

    pub(crate) fn turned(&self, to_write: bool) -> TextureBarrier {
        written(&self.texture, to_write)
    }
}

pub(crate) fn taken_for_the_middle(traced: [u32; 2]) -> Option<Taken> {
    if !asked() || !goes_with_the_middle() {
        return None;
    }
    let taken = taken_now(traced)?;
    READ[IN_THE_MIDDLE].fetch_add(1, Relaxed);
    Some(taken)
}

fn taken_now(traced: [u32; 2]) -> Option<Taken> {
    let frame = crate::submission::frame::current();
    let rings = RINGS[Surface::Ground as usize].lock().unwrap_or_else(|e| e.into_inner());
    let ring = rings.as_ref().filter(|ring| ring.size == traced)?;
    let (index, _) = ring.newest.filter(|&(_, at)| at == frame)?;
    let slot = &ring.slots[index];
    Some(Taken { texture: slot.texture.clone(), lease: Arc::clone(&slot.lease) })
}

pub(crate) fn written_by(device: &ID3D12Device, taken: Option<&Taken>, place: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let texture = taken.map(|taken| &taken.texture);
    unsafe { device.CreateUnorderedAccessView(texture, None::<&ID3D12Resource>, Some(&uav()), place) };
}

#[cfg(test)]
pub(crate) fn water_kept_for(render: [u32; 2]) -> Option<[u32; 2]> {
    newest(Surface::Water, render).map(|kept| kept.size)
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

pub(crate) fn read_word(at: u64, len: u32, from: u32) -> Option<u32> {
    let held = at != 0 && from.checked_add(4).is_some_and(|end| end <= len);
    let at = at.checked_add(from.into()).filter(|_| held)? as usize;
    let mut bytes = [0u8; 4];
    let read = !crate::memory::regions::touches_taken(at, 4) && crate::host::read_title(at as *const u8, &mut bytes);
    read.then(|| u32::from_le_bytes(bytes))
}

fn distance_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R16G16B16A16_FLOAT | DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R16_FLOAT | DXGI_FORMAT_R16_TYPELESS => DXGI_FORMAT_R16_FLOAT,
        _ => return None,
    })
}

pub(crate) fn active_size(source: [u32; 2], constants: Option<[f32; 2]>, full_resolution: bool) -> Option<[u32; 2]> {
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

pub(crate) fn snapshot(list: &HostList, source: This, constants: Option<[f32; 2]>, measured: MeasuredFrom) -> bool {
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
    let flags = if measured == MeasuredFrom::TheEye { FROM_THE_EYE } else { 0 };
    if !take(list, pass, Surface::Ground, &[Source { title: source, copy, format }], active, flags) {
        return false;
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            active = format_args!("{}x{}", active[0], active[1]),
            source = format_args!("{}x{}", source_size[0], source_size[1]),
            from = ?measured,
            "DLSS Ray Reconstruction: the reflections' hit distance is taken at their temporal resolve"
        );
    }
    true
}

fn water_distance_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R16G16_FLOAT | DXGI_FORMAT_R16G16_TYPELESS => Some(DXGI_FORMAT_R16G16_FLOAT),
        DXGI_FORMAT_R32_FLOAT | DXGI_FORMAT_R32_TYPELESS => Some(DXGI_FORMAT_R32_FLOAT),
        DXGI_FORMAT_R32G32_FLOAT | DXGI_FORMAT_R32G32_TYPELESS => Some(DXGI_FORMAT_R32G32_FLOAT),
        DXGI_FORMAT_R32G32B32A32_FLOAT | DXGI_FORMAT_R32G32B32A32_TYPELESS => Some(DXGI_FORMAT_R32G32B32A32_FLOAT),
        other => distance_format(other),
    }
}

struct OfTheWater {
    distance: DXGI_FORMAT,
    rays: DXGI_FORMAT,
    active: [u32; 2],
}

fn of_the_water(distance: &D3D12_RESOURCE_DESC, rays: &D3D12_RESOURCE_DESC) -> Option<OfTheWater> {
    if ![distance, rays].into_iter().all(super::guides::one_picture)
        || !matches!(rays.Format, DXGI_FORMAT_R32_UINT | DXGI_FORMAT_R32_TYPELESS)
    {
        return None;
    }
    let size = |d: &D3D12_RESOURCE_DESC| Some([u32::try_from(d.Width).ok()?, d.Height]);
    let (active, within) = (size(rays)?, size(distance)?);
    (active[0] <= within[0] && active[1] <= within[1])
        .then_some(OfTheWater { distance: water_distance_format(distance.Format)?, rays: DXGI_FORMAT_R32_UINT, active })
}

pub(crate) fn snapshot_of_the_water(list: &HostList, read: [Option<This>; 2]) -> bool {
    static REFUSED: AtomicU32 = AtomicU32::new(0);
    static SAID: AtomicBool = AtomicBool::new(false);
    let Err(why) = keep_of_the_water(list, read) else {
        REFUSED.store(0, Relaxed);
        return true;
    };
    if REFUSED.fetch_add(1, Relaxed) + 1 == REFUSED_BEFORE_SAID && !SAID.swap(true, Relaxed) {
        tracing::info!(
            why,
            "DLSS Ray Reconstruction: no hit distance of the water's reflections, {REFUSED_BEFORE_SAID} times in a row (none \
             on the water; said once)"
        );
    }
    false
}

fn keep_of_the_water(list: &HostList, read: [Option<This>; 2]) -> Result<(), String> {
    let [Some(distance), Some(rays)] = read else {
        let [distance, rays] = read.map(|texture| texture.is_some());
        return Err(format!("not all found: distance {distance}, rays {rays}"));
    };
    let pass = pass().ok_or("its passes are not made")?;
    let made = |texture| crate::textures::resource::host_copy_made(texture).ok_or("a texture is not made");
    let (distance_copy, rays_copy) = (made(distance)?, made(rays)?);
    let [distance_desc, rays_desc] = [&distance_copy, &rays_copy].map(|copy| unsafe { copy.texture.GetDesc() });
    let shapes = || {
        let shape = |desc: &D3D12_RESOURCE_DESC| format!("{}x{} {}", desc.Width, desc.Height, desc.Format.0);
        format!("distance {}, rays {}", shape(&distance_desc), shape(&rays_desc))
    };
    let kept = of_the_water(&distance_desc, &rays_desc).ok_or_else(|| format!("sizes or formats: {}", shapes()))?;
    if ![&distance_copy, &rays_copy].into_iter().all(|copy| super::readable(list, copy)) {
        let [distance, rays] = [&distance_copy, &rays_copy].map(|copy| super::at_dispatch(list, copy));
        return Err(format!("not in a layout to read: distance {distance:?}, rays {rays:?}"));
    }
    let from = [
        Source { title: distance, copy: distance_copy, format: kept.distance },
        Source { title: rays, copy: rays_copy, format: kept.rays },
    ];
    if !take(list, pass, Surface::Water, &from, kept.active, 0) {
        return Err("no texture to keep it in".to_owned());
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            active = format_args!("{}x{}", kept.active[0], kept.active[1]),
            read = shapes(),
            "DLSS Ray Reconstruction: the hit distance of the water's reflections is taken at their temporal resolve"
        );
    }
    Ok(())
}

struct Source {
    title: This,
    copy: Arc<crate::textures::resource::HostTexture>,
    format: DXGI_FORMAT,
}

fn take(list: &HostList, pass: &Pass, of: Surface, from: &[Source], active: [u32; 2], flags: u32) -> bool {
    const READ: u32 = 0x40;
    let Some(host) = crate::host::host() else { return false };
    let frame = crate::submission::frame::current();
    let in_order = !(crate::host::compute_queue::enabled() || crate::host::compute_queue::in_use());
    let places = if in_order { ALONE + 1 } else { RING };
    let (slot, retired) = {
        let mut rings = RINGS[of as usize].lock().unwrap_or_else(|e| e.into_inner());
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
    for read in from {
        list.uses(read.title, &read.copy, READ);
    }
    let (i, target, lease) = slot;
    let constants_words = [active[0], active[1], flags, 0, 0, 0, 0, 0];
    let mut reads = [None; READS as usize];
    for (at, read) in reads.iter_mut().zip(from) {
        *at = Some((&read.copy.texture, read.format));
    }
    {
        let _native = list.list.native_section();
        crate::diag::card_time::own(list, "layer: DLSS Ray Reconstruction's hit distance kept");
        let l: &ID3D12GraphicsCommandList = &list.list;
        run(l, pass, &pass.snapshots[of as usize], reads, &target, &constants_words, active);
    }
    list.keep(&target);
    for read in from {
        list.keep(&read.copy.texture);
    }
    list.hold(Box::new(lease));
    {
        let mut rings = RINGS[of as usize].lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ring) = rings.as_mut()
            && ring.size == active
            && ring.newest.is_none_or(|(_, f)| f <= frame)
        {
            ring.newest = Some((i, frame));
        }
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
    if RINGS_LIVE.load(Relaxed) && RINGS_LIVE.swap(false, Relaxed) {
        for ring in &RINGS {
            if let Some(old) = ring.lock().unwrap_or_else(|e| e.into_inner()).take() {
                crate::host::retire(old.slots.into_iter().map(|s| s.texture).collect::<Vec<_>>());
            }
        }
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

fn packed(size: [u32; 2]) -> u32 {
    size[0] | size[1] << 16
}

fn decoding(render: [u32; 2], flags: u32, water_size: u32, planes: [f32; 2], traced: [u32; 2]) -> [u32; 8] {
    let [near, far] = [planes[0].min(planes[1]), planes[0].max(planes[1])].map(f32::to_bits);
    [render[0], render[1], flags, water_size, near, far, traced[0], traced[1]]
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
    let hit = newest(Surface::Ground, f.render)?;
    let host = crate::host::host()?;
    let normals = unsafe { ID3D12Resource::from_raw_borrowed(&normals) }?;
    let out = output(&host.device, f.render)?;
    static TURNS: Turns = Turns::of("COROQ_RR_HIT_WATER");
    let on_water = water.filter(|_| given_on_the_water() && TURNS.on()).and_then(|_| newest(Surface::Water, f.render));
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
        | (u32::from(water.is_some()) * WATER_KEPT)
        | (u32::from(on_water.is_some()) * WATER_HIT);
    let water_size = on_water.as_ref().map_or(0, |hit| packed(hit.size));
    let words = decoding(f.render, flags, water_size, f.planes, hit.size);
    let reads = [
        Some((normals, DXGI_FORMAT_R16G16B16A16_FLOAT)),
        Some((&hit.texture, HIT_FORMAT)),
        depth_format.map(|format| (f.depth, format)),
        water.map(|water| (water, super::water::KEPT_FORMAT)),
        on_water.as_ref().map(|hit| (&hit.texture, HIT_FORMAT)),
    ];
    {
        let _native = list.list.native_section();
        crate::diag::card_time::own(list, "layer: DLSS Ray Reconstruction's hit distance given");
        let l: &ID3D12GraphicsCommandList = &list.list;
        run(l, pass, &pass.decode, reads, &out, &words, f.render);
    }
    list.keep(&out);
    if let Some(on_water) = on_water {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                render = format_args!("{}x{}", f.render[0], f.render[1]),
                snapshot = format_args!("{}x{}", on_water.size[0], on_water.size[1]),
                same_depth = super::water::traced_from(f.depth),
                "DLSS Ray Reconstruction: the hit distance of the water's reflections given on the water (same_depth: the \
                 depth given with it is the one the title traced them from)"
            );
        }
        list.keep(&on_water.texture);
        list.hold(Box::new(on_water.lease));
    }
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
    fn the_distance_of_the_water_is_given_only_when_asked() {
        assert!(!turned_on_by(None) && !turned_on_by(Some("0")) && !turned_on_by(Some("")));
        assert!(turned_on_by(Some("1")) && turned_on_by(Some(" On ")));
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
        assert!(half_size.iter().chain(&full_size).all(|(program, _)| measured(program) == MeasuredFrom::TheSurface));
        assert!(one_pass.iter().all(|(program, _)| measured(program) == MeasuredFrom::TheEye));
        assert_eq!(SIZE_VIEW.1 * ENTRY_BYTES, 1032 * 4);
        for (at, (program, ..)) in RESOLVES.iter().enumerate() {
            assert!(RESOLVES[..at].iter().all(|(other, ..)| other != program), "{program}");
        }
        for of_the_water in ["9a33a94e28209a2f", "cdaa46da629ca631", "441c0b3940ddfa2d", "049459e0c78e0d50"] {
            assert_eq!(view(of_the_water), None);
        }
        assert_eq!(view(""), None);
        assert_eq!(view("71883e40620a567"), None);
    }

    #[test]
    fn the_views_of_the_water_sit_where_each_of_its_resolves_reads_them() {
        let two_steps = [("9a33a94e28209a2f", 0xC0), ("cdaa46da629ca631", 0xC0)];
        let one_step = [("441c0b3940ddfa2d", 0xA0), ("efa08e9c39dd660b", 0x80), ("a1e398046e064c21", 0x80)];
        for (program, rays) in two_steps.into_iter().chain(one_step) {
            let read = water_views(program).map(|views| views.map(|(slot, entry)| (slot, entry * ENTRY_BYTES)));
            assert_eq!(read, Some([(1, 0x40), (1, rays)]), "{program}");
            assert!(view(program).is_none() && !super::super::water::traces(program), "{program}");
        }
        assert_eq!(WATER_RESOLVES.len(), two_steps.len() + one_step.len());
        assert!(RESOLVES.iter().all(|(program, ..)| water_views(program).is_none()) && water_views("").is_none());
    }

    #[test]
    fn a_size_is_read_from_its_place_in_the_constants_or_not_at_all() {
        let constants: [f32; 12] = std::array::from_fn(|i| 100.0 + i as f32);
        let (at, len) = (constants.as_ptr() as u64, size_of_val(&constants) as u32);
        assert_eq!(read_size(at, len), Some([100.0, 101.0]));
        assert_eq!(read_size(at, 7), None);
        assert_eq!(read_size(0, len), None);
    }

    #[test]
    fn the_water_is_read_at_the_size_of_its_rays_where_the_formats_fit() {
        let picture = |format, width, height| D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width,
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let rays = picture(DXGI_FORMAT_R32_TYPELESS, 856, 480);
        for (width, height) in [(856, 480), (1712, 960)] {
            let kept = of_the_water(&picture(DXGI_FORMAT_R32_FLOAT, width, height), &rays).expect("it fits");
            assert_eq!((kept.active, kept.distance, kept.rays), ([856, 480], DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32_UINT));
        }
        let distance = picture(DXGI_FORMAT_R32_FLOAT, 856, 480);
        assert!(of_the_water(&distance, &picture(DXGI_FORMAT_R32_UINT, 1712, 960)).is_none(), "more rays than distances");
        assert!(of_the_water(&distance, &picture(DXGI_FORMAT_R32_FLOAT, 856, 480)).is_none());
        assert!(of_the_water(&picture(DXGI_FORMAT_R8G8B8A8_UNORM, 856, 480), &rays).is_none());
        assert!(of_the_water(&D3D12_RESOURCE_DESC { DepthOrArraySize: 2, ..distance }, &rays).is_none());
        for (made, read) in [
            (DXGI_FORMAT_R16G16B16A16_TYPELESS, DXGI_FORMAT_R16G16B16A16_FLOAT),
            (DXGI_FORMAT_R16_FLOAT, DXGI_FORMAT_R16_FLOAT),
            (DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_FLOAT),
            (DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32G32_FLOAT),
            (DXGI_FORMAT_R32G32B32A32_TYPELESS, DXGI_FORMAT_R32G32B32A32_FLOAT),
        ] {
            assert_eq!(water_distance_format(made), Some(read), "{}", made.0);
        }
        for other in [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R32_UINT] {
            assert_eq!(water_distance_format(other), None, "{}", other.0);
        }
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
            let from = [Some((&traced.0, traced.1)), None, None, None, None];
            run(&b.list, &pass, &pass.snapshots[Surface::Ground as usize], from, &snapshot, &words, size);
            let flags = 1 | 2 | 4 | (u32::from(keeps) * WATER_KEPT);
            let words = [size[0], size[1], flags, 0, 0.1f32.to_bits(), 1000f32.to_bits(), size[0], size[1]];
            let reads = [
                Some((&normals, DXGI_FORMAT_R16G16B16A16_FLOAT)),
                Some((&snapshot, HIT_FORMAT)),
                Some((&depth, DXGI_FORMAT_R32_FLOAT)),
                keeps.then_some((&water, KEPT_FORMAT)),
                None,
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

    fn bits(value: f32) -> u16 {
        let raw = value.to_bits();
        let sign = (raw >> 16 & 0x8000) as u16;
        match (raw >> 23 & 255).checked_sub(112) {
            Some(exponent @ 1..) => sign | (exponent as u16) << 10 | (raw >> 13 & 1023) as u16,
            _ => sign,
        }
    }

    fn depth_at(metres: f32, [near, far]: [f32; 2]) -> f32 {
        (near * far / metres - near) / (far - near)
    }

    #[test]
    fn a_reflection_is_as_far_as_its_ray_is_long_whether_the_title_adds_the_depth_or_not() {
        use super::super::bench::{Bench, half};
        const CELL: u32 = 16;
        const NOTHING_HIT: f32 = 10000.0;
        assert!(SOURCE.contains(&format!("static const uint FROM_THE_EYE = {FROM_THE_EYE}u;")));
        let rays = [Some(0.0), Some(0.5), Some(4.0), Some(60.0), Some(NOTHING_HIT), None];
        let eyes = [1.0, 5.0, 24.0, 150.0];
        let render = [rays.len(), eyes.len()].map(|cells| cells as u32 * CELL);
        let filters = [Filter::Bilateral, Filter::Nearest, Filter::Legacy];
        let sizes = [(MeasuredFrom::TheEye, 1), (MeasuredFrom::TheSurface, 1), (MeasuredFrom::TheSurface, 2)];
        let cases: Vec<_> = sizes.iter().flat_map(|&(from, step)| filters.map(|filter| (from, step, filter))).collect();
        let mut b = Bench::new();
        let pass = make_on(&b.device).expect("the passes");
        let normals = b.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, render, |_, _| [0u16, 0, 0x3C00, bits(0.1)]);
        let depth = b.picture(DXGI_FORMAT_R32_FLOAT, render, |_, y| depth_at(eyes[(y / CELL) as usize], PLANES));
        let mut kept = Vec::new();
        for &(from, step, filter) in &cases {
            let traced = render.map(|side| side / step);
            let stored = |x: u32, y: u32| {
                let eye = eyes[(y * step / CELL) as usize];
                let sign = if x.is_multiple_of(2) { -1.0 } else { 1.0 };
                let length = match (from, rays[(x * step / CELL) as usize]) {
                    (MeasuredFrom::TheEye, Some(ray)) => eye + ray,
                    (MeasuredFrom::TheEye, None) => eye * 0.5,
                    (MeasuredFrom::TheSurface, ray) => ray.unwrap_or(0.0),
                };
                [bits(sign * length), 0, 0, 0]
            };
            let titles = b.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, traced, stored);
            let [snapshot, out] = [traced, render].map(|size| b.picture(HIT_FORMAT, size, |_, _| 0x7BFFu16));
            let mark = if from == MeasuredFrom::TheEye { FROM_THE_EYE } else { 0 };
            let reads = [Some((&titles, DXGI_FORMAT_R16G16B16A16_FLOAT)), None, None, None, None];
            let words = [traced[0], traced[1], mark, 0, 0, 0, 0, 0];
            run(&b.list, &pass, &pass.snapshots[Surface::Ground as usize], reads, &snapshot, &words, traced);
            let words = decoding(render, 1 | 2 | 4 | ((filter as u32) << 3), 0, [PLANES[1], PLANES[0]], traced);
            let reads = [
                Some((&normals, DXGI_FORMAT_R16G16B16A16_FLOAT)),
                Some((&snapshot, HIT_FORMAT)),
                Some((&depth, DXGI_FORMAT_R32_FLOAT)),
                None,
                None,
            ];
            run(&b.list, &pass, &pass.decode, reads, &out, &words, render);
            kept.push((titles, snapshot, out));
        }
        let pictures = b.read::<u16>(&kept.iter().map(|(.., out)| out).collect::<Vec<_>>());
        for (&(from, step, filter), picture) in cases.iter().zip(&pictures) {
            for (row, eye) in eyes.iter().enumerate() {
                for (column, &ray) in rays.iter().enumerate() {
                    let [x, y] = [column, row].map(|cell| cell as u32 * CELL + CELL / 2);
                    let given = half(picture[(y * render[0] + x) as usize]);
                    let [least, most] = if filter == Filter::Legacy { [0.12, 64.0] } else { [0.05, 1000.0] };
                    let expected = match (from, ray) {
                        (_, None) | (MeasuredFrom::TheSurface, Some(0.0)) if filter == Filter::Legacy => 64.0,
                        (_, None) | (MeasuredFrom::TheSurface, Some(0.0)) => 0.0,
                        (_, Some(ray)) => ray.clamp(least, most),
                    };
                    let step_of_the_format = (eye + expected) / 1024.0;
                    assert!(
                        (given - expected).abs() <= 0.005 + step_of_the_format,
                        "{from:?}, {filter:?}, one of {step}, a ray of {ray:?} seen from {eye}: {given}, not {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_distance_of_the_water_is_kept_as_the_title_reads_it() {
        use super::super::bench::{Bench, half};
        let texels = [
            (-1.0, 0x0012_3456, 10000.0),
            (0.0, 0, 0.05),
            (4.0, 0xC000_0001, 4.0),
            (250.0, 0x1FFF_FFFF, 250.0),
            (12000.0, 1, 10000.0),
            (4.0, 0x2000_0000, 0.0),
            (4.0, u32::MAX, 0.0),
            (-1.0, u32::MAX, 0.0),
        ];
        let (size, active) = ([texels.len() as u32, 2], [texels.len() as u32, 1]);
        let raw = |x: u32| texels[x as usize].0;
        let mut b = Bench::new();
        let pass = make_on(&b.device).expect("the passes");
        let distances = [
            (b.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, |x, _| [bits(raw(x)), 7, 7, 7]), DXGI_FORMAT_R16G16B16A16_FLOAT),
            (b.picture(DXGI_FORMAT_R16G16_FLOAT, size, |x, _| [bits(raw(x)), 7]), DXGI_FORMAT_R16G16_FLOAT),
            (b.picture(DXGI_FORMAT_R16_FLOAT, size, |x, _| bits(raw(x))), DXGI_FORMAT_R16_FLOAT),
            (b.picture(DXGI_FORMAT_R32G32B32A32_FLOAT, size, |x, _| [raw(x), 7.0, 7.0, 7.0]), DXGI_FORMAT_R32G32B32A32_FLOAT),
            (b.picture(DXGI_FORMAT_R32G32_FLOAT, size, |x, _| [raw(x), 7.0]), DXGI_FORMAT_R32G32_FLOAT),
            (b.picture(DXGI_FORMAT_R32_FLOAT, size, |x, _| raw(x)), DXGI_FORMAT_R32_FLOAT),
        ];
        let rays = b.picture(DXGI_FORMAT_R32_UINT, size, |x, _| texels[x as usize].1);
        let words = [active[0], active[1], 0, 0, 0, 0, 0, 0];
        let kept: Vec<_> = distances
            .iter()
            .map(|(distance, format)| {
                let [traced, sent] = [distance, &rays].map(|picture| unsafe { picture.GetDesc() });
                let fit = of_the_water(&traced, &sent).expect("it fits");
                assert_eq!((fit.distance, fit.active), (*format, size));
                let kept = b.picture(HIT_FORMAT, size, |_, _| 0x3C00u16);
                let from = [Some((distance, fit.distance)), Some((&rays, fit.rays)), None, None, None];
                run(&b.list, &pass, &pass.snapshots[Surface::Water as usize], from, &kept, &words, active);
                kept
            })
            .collect();
        for (given, (_, format)) in b.read::<u16>(&kept.iter().collect::<Vec<_>>()).iter().zip(&distances) {
            for (at, given) in given.iter().map(|&bits| half(bits)).enumerate() {
                let expected = texels.get(at).map_or(1.0, |texel| texel.2);
                assert!((given - expected).abs() < 1e-4, "texel {at}, format {}: {given}, not {expected}", format.0);
            }
        }
    }

    const SCENE: [u32; 2] = [24, 16];
    const PLANES: [f32; 2] = [0.1, 5000.0];

    fn metres(x: u32) -> f32 {
        if x < 18 { 20.0 } else { 200.0 }
    }

    fn facing(x: u32, y: u32) -> [f32; 4] {
        if (12..14).contains(&x) && y < 8 { [0.75, 0.0, 0.5, 0.0625] } else { [0.0, 0.0, 1.0, 0.0625] }
    }

    fn is_water(x: u32) -> bool {
        x >= 6
    }

    fn water_distance([x, y]: [u32; 2], traced: [u32; 2]) -> f32 {
        let [x, y] = [x * 12 / traced[0], y * 8 / traced[1]];
        match (x, y) {
            (0..=2, _) | (4..=7, 5) => 0.0,
            (5, 2) | (9.., 6..) => 10000.0,
            _ => 8.0 + x as f32 * 0.5 + y as f32 * 4.0,
        }
    }

    fn reference([x, y]: [u32; 2], traced: [u32; 2], distance: impl Fn([u32; 2]) -> f32) -> f32 {
        let farthest = PLANES[1].min(1000.0);
        let centre: [i32; 2] = std::array::from_fn(|i| {
            (([x, y][i] as f32 + 0.5) / SCENE[i] as f32 * traced[i] as f32).floor() as i32
        });
        let (mut sum, mut weight, mut misses, mut own_missed) = (0.0, 0.0, 0, false);
        for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
            let [u, v] = [centre[0] + dx, centre[1] + dy];
            if u < 0 || v < 0 || u >= traced[0] as i32 || v >= traced[1] as i32 {
                continue;
            }
            let texel = [u as u32, v as u32];
            let own = dx == 0 && dy == 0;
            let seen: [u32; 2] = std::array::from_fn(|i| ((2 * texel[i] + 1) * SCENE[i] - 1) / (2 * traced[i]));
            let alike: f32 = facing(x, y).iter().zip(facing(seen[0], seen[1])).take(3).map(|(a, b)| a * b).sum();
            let near = (metres(seen[0]) - metres(x)).abs() <= metres(x) * 0.04;
            let met = distance(texel);
            if met <= 0.001 || !own && !(near && alike >= 0.90) {
                continue;
            }
            if met >= 9999.0 {
                misses += 1;
                own_missed |= own;
                continue;
            }
            let counts = if own { 4.0 } else if dx == 0 || dy == 0 { 2.0 } else { 1.0 };
            sum += counts * met.min(farthest);
            weight += counts;
        }
        match (own_missed, weight > 0.0, misses) {
            (true, ..) | (false, false, 1..) => farthest,
            (false, true, _) => sum / weight,
            (false, false, _) => 0.0,
        }
    }

    #[test]
    fn the_water_is_given_the_distance_of_its_own_reflections() {
        use super::super::bench::{Bench, half};
        use super::super::water::KEPT_FORMAT;
        assert!(SOURCE.contains(&format!("static const uint WATER_HIT = {WATER_HIT}u;")));
        let ground = [12, 8];
        let mut b = Bench::new();
        let pass = make_on(&b.device).expect("the passes");
        let normals = b.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, SCENE, |x, y| facing(x, y).map(bits));
        let depth = b.picture(DXGI_FORMAT_R32_FLOAT, SCENE, |x, _| {
            let [near, far] = PLANES;
            (near * far / metres(x) - near) / (far - near)
        });
        let kept = b.picture(KEPT_FORMAT, SCENE, |x, _| [0u16, 0, u16::from(is_water(x)), 0]);
        let of_the_ground = b.picture(HIT_FORMAT, ground, |x, y| bits(2.0 + (x + y) as f32 * 0.25));
        let orders = [PLANES, [PLANES[1], PLANES[0]]];
        let cases: Vec<([f32; 2], Option<[u32; 2]>)> =
            orders.map(|planes| [Some(ground), Some(SCENE), None].map(|traced| (planes, traced))).concat();
        let given: Vec<_> = cases
            .iter()
            .map(|&(planes, traced)| {
                let of_the_water = traced.map(|traced| b.picture(HIT_FORMAT, traced, |x, y| bits(water_distance([x, y], traced))));
                let out = b.picture(HIT_FORMAT, SCENE, |_, _| 0x7BFFu16);
                let flags = 1 | 2 | 4 | WATER_KEPT | (u32::from(traced.is_some()) * WATER_HIT);
                let words = decoding(SCENE, flags, traced.map_or(0, packed), planes, ground);
                let reads = [
                    Some((&normals, DXGI_FORMAT_R16G16B16A16_FLOAT)),
                    Some((&of_the_ground, HIT_FORMAT)),
                    Some((&depth, DXGI_FORMAT_R32_FLOAT)),
                    Some((&kept, KEPT_FORMAT)),
                    of_the_water.as_ref().map(|picture| (picture, HIT_FORMAT)),
                ];
                run(&b.list, &pass, &pass.decode, reads, &out, &words, SCENE);
                out
            })
            .collect();
        for (given, (planes, traced)) in b.read::<u16>(&given.iter().collect::<Vec<_>>()).iter().zip(cases) {
            for (at, given) in given.iter().map(|&bits| half(bits)).enumerate() {
                let pixel = [at as u32 % SCENE[0], at as u32 / SCENE[0]];
                let expected = match traced {
                    Some(traced) if is_water(pixel[0]) => reference(pixel, traced, |at| water_distance(at, traced)),
                    None if is_water(pixel[0]) => 0.0,
                    _ => reference(pixel, ground, |[x, y]| 2.0 + (x + y) as f32 * 0.25),
                };
                assert!(
                    (given - expected).abs() <= expected * 1e-3,
                    "{pixel:?}, traced {traced:?}, planes {planes:?}: {given}, not {expected}"
                );
            }
        }
        assert_eq!(reference([10, 4], ground, |at| water_distance(at, ground)), 1000.0, "a reflection of the sky");
        assert_eq!(reference([12, 10], ground, |_| 0.0), 0.0, "no ray there nor around");
    }
}

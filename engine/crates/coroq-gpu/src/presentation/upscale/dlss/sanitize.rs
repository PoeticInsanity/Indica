// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::OnceCell;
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
const MOST_COPIES: usize = 4;
const SETS: u32 = 64;
const VIEWS: u32 = 4;
const PASS_VIEWS: u32 = 2;
const CONSTANT_WORDS: u32 = 3;
const UNUSED_TURNS: u64 = 600;
const LIGHT: u32 = 1;
const LAYOUT_SHADER_RESOURCE: u32 = 6;
const SYNC_COMPUTE_SHADING: u32 = 0x80;

const SOURCE: &str = r#"
cbuffer Constants : register(b0)
{
    uint width;
    uint height;
    uint flags;
};
Texture2D<float4> source_in : register(t0);
RWTexture2D<float4> clean_out : register(u0);

static const float BRIGHTEST = 64512.0;

float clean(float v, float endless)
{
    float instead = asuint(v) == 0x7f800000u ? endless : 0.0;
    return (asuint(v) & 0x7f800000u) == 0x7f800000u ? instead : v;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= width || id.y >= height)
        return;
    bool light = (flags & 1u) != 0u;
    float endless = light ? BRIGHTEST : 0.0;
    float4 v = source_in.Load(int3(id.xy, 0));
    v = float4(clean(v.x, endless), clean(v.y, endless), clean(v.z, endless), clean(v.w, 0.0));
    clean_out[id.xy] = light ? max(v, 0.0) : v;
}
"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Color,
    Vectors,
}

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = enabled_by(std::env::var("COROQ_DLSS_SANITIZE").ok().as_deref());
        tracing::info!(
            on,
            "DLSS: colour and motion vectors cleaned of NaN and infinity before DLSS reads them (COROQ_DLSS_SANITIZE)"
        );
        on
    })
}

pub(super) fn copies() -> usize {
    static ASKED: OnceLock<Option<usize>> = OnceLock::new();
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var("COROQ_UPSCALER_INPUT_COPIES").ok().and_then(|v| v.trim().parse().ok());
        tracing::info!(
            asked,
            "upscaler inputs: one cleaned copy of each, which the card reads before it writes the next picture's; {MOST_COPIES} \
             where a compute queue works beside the graphics queue (COROQ_UPSCALER_INPUT_COPIES: as many, 1 to {MOST_COPIES})"
        );
        asked
    });
    copies_for(asked, !(crate::host::compute_queue::enabled() || crate::host::compute_queue::in_use()))
}

fn copies_for(asked: Option<usize>, in_order: bool) -> usize {
    asked.unwrap_or(if in_order { 1 } else { MOST_COPIES }).clamp(1, MOST_COPIES)
}

fn enabled_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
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
            .inspect_err(|e| tracing::warn!("DLSS: no input cleaning ({e}); colour and motion vectors are read as they are"))
            .ok()
    })
    .as_ref()
}

fn make(device: &ID3D12Device) -> Result<Pass, String> {
    let root = root_signature(device)?;
    let pso = pipeline(device, &root)?;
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
    let range = |kind, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: 1,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1)];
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

fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature) -> Result<ID3D12PipelineState, String> {
    use windows::core::s;
    let code = crate::host::compile(SOURCE, s!("main"), s!("cs_5_1")).map_err(|e| format!("its shader ({e})"))?;
    unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        })
    }
    .map_err(|e| format!("its pipeline ({e})"))
}

fn float_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R11G11B10_FLOAT => DXGI_FORMAT_R11G11B10_FLOAT,
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R32G32B32A32_TYPELESS | DXGI_FORMAT_R32G32B32A32_FLOAT => DXGI_FORMAT_R32G32B32A32_FLOAT,
        DXGI_FORMAT_R16G16_TYPELESS | DXGI_FORMAT_R16G16_FLOAT => DXGI_FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R32G32_TYPELESS | DXGI_FORMAT_R32G32_FLOAT => DXGI_FORMAT_R32G32_FLOAT,
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_R16_FLOAT => DXGI_FORMAT_R16_FLOAT,
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_FLOAT => DXGI_FORMAT_R32_FLOAT,
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    kind: Kind,
    format: DXGI_FORMAT,
    size: [u32; 2],
}

struct Slot<T> {
    key: Key,
    next: usize,
    used: u64,
    textures: Vec<T>,
}

struct Pool<T> {
    turn: u64,
    slots: Vec<Slot<T>>,
}

unsafe impl Send for Pool<ID3D12Resource> {}

static POOL: Mutex<Pool<ID3D12Resource>> = Mutex::new(Pool::new());

impl<T: Clone> Pool<T> {
    const fn new() -> Self {
        Self { turn: 0, slots: Vec::new() }
    }

    fn take(&mut self, key: Key, fit: Fit, copies: usize) -> Option<T> {
        self.turn += 1;
        let same = |s: &Slot<T>| s.key.kind == key.kind && s.key.format == key.format && fit.takes(s.key.size, key.size);
        let slot = self.slots.iter_mut().find(|s| same(s) && s.textures.len() >= copies)?;
        let texture = slot.textures[slot.next % slot.textures.len()].clone();
        (slot.next, slot.used) = (slot.next.wrapping_add(1), self.turn);
        Some(texture)
    }

    fn put(&mut self, key: Key, textures: Vec<T>) {
        self.slots.push(Slot { key, next: 1, used: self.turn, textures });
    }

    fn of(&mut self, kind: Kind) -> Vec<Slot<T>> {
        self.slots.extract_if(.., |s| s.key.kind == kind).collect()
    }

    fn unused(&mut self) -> Vec<Slot<T>> {
        let turn = self.turn;
        self.slots.extract_if(.., |s| turn - s.used > UNUSED_TURNS).collect()
    }
}

pub(super) fn clear() {
    *STEADINESS.lock().unwrap_or_else(|e| e.into_inner()) = Steadiness::new();
    let old = std::mem::take(&mut POOL.lock().unwrap_or_else(|e| e.into_inner()).slots);
    if !old.is_empty() {
        crate::host::retire_aside(old);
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
                "DLSS: a cleaned input copy could not be made; that input is read as it is (said once)"
            );
        }
    }
    made.ok()
}

fn pixels(size: [u32; 2]) -> u64 {
    u64::from(size[0]) * u64::from(size[1])
}

fn reusable(have: [u32; 2], source: [u32; 2]) -> bool {
    have[0] >= source[0] && have[1] >= source[1] && pixels(have) <= 2 * pixels(source)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::presentation::upscale) enum Fit {
    Source,
    Render,
}

impl Fit {
    fn size(self, render: [u32; 2], source: [u32; 2]) -> [u32; 2] {
        match self {
            Self::Source => source,
            Self::Render => area(render, source),
        }
    }

    fn takes(self, have: [u32; 2], wanted: [u32; 2]) -> bool {
        match self {
            Self::Source => reusable(have, wanted),
            Self::Render => have == wanted,
        }
    }
}

const MOST_MOVES: u32 = 3;
const STEADY_PICTURES: u32 = 600;

struct Steadiness {
    render: [u32; 2],
    same: u32,
    moves: u32,
}

static STEADINESS: Mutex<Steadiness> = Mutex::new(Steadiness::new());

impl Steadiness {
    const fn new() -> Self {
        Self { render: [0; 2], same: 0, moves: 0 }
    }

    fn holds(&mut self, render: [u32; 2]) -> bool {
        if self.render == render {
            self.same = self.same.saturating_add(1);
            if self.same >= STEADY_PICTURES {
                self.moves = 0;
            }
        } else {
            self.moves += u32::from(self.render != [0; 2] && self.moves <= MOST_MOVES);
            (self.render, self.same) = (render, 0);
        }
        self.moves <= MOST_MOVES
    }
}

fn fit_now(asked: Fit, render: [u32; 2]) -> Fit {
    if asked == Fit::Source || STEADINESS.lock().unwrap_or_else(|e| e.into_inner()).holds(render) {
        return asked;
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            render = format_args!("{}x{}", render[0], render[1]),
            "FSR: the title's render size keeps moving: its copies are as large as the title's textures until it holds (said once)"
        );
    }
    Fit::Source
}

fn acquire_output(device: &ID3D12Device, key: Key, fit: Fit) -> Option<ID3D12Resource> {
    let copies = copies();
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    let found = pool.take(key, fit, copies);
    let old = if found.is_some() { pool.unused() } else { pool.of(key.kind) };
    for slot in old.iter().filter(|_| found.is_some()) {
        tracing::info!(
            kind = ?slot.key.kind,
            size = format_args!("{}x{}", slot.key.size[0], slot.key.size[1]),
            copies = slot.textures.len(),
            "DLSS: cleaned input copies given back, nothing read them for {UNUSED_TURNS} pictures"
        );
    }
    if !old.is_empty() {
        crate::host::retire(old);
    }
    if found.is_some() {
        return found;
    }
    let textures = (0..copies).map(|_| make_texture(device, key.size, key.format)).collect::<Option<Vec<_>>>()?;
    tracing::info!(
        kind = ?key.kind,
        size = format_args!("{}x{}", key.size[0], key.size[1]),
        format = key.format.0,
        copies,
        "DLSS: cleaned input copies made"
    );
    let first = textures[0].clone();
    pool.put(key, textures);
    Some(first)
}

fn area(render: [u32; 2], source: [u32; 2]) -> [u32; 2] {
    [render[0].min(source[0]), render[1].min(source[1])]
}

struct Job<'a> {
    source: &'a ID3D12Resource,
    out: ID3D12Resource,
    format: DXGI_FORMAT,
    words: [u32; CONSTANT_WORDS as usize],
}

fn passed(desc: &D3D12_RESOURCE_DESC, kind: Kind) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            kind = ?kind,
            format = desc.Format.0,
            "DLSS: an input that holds no float (or cannot be read by shaders) is read as it is (said once)"
        );
    }
}

fn readable(desc: &D3D12_RESOURCE_DESC) -> Option<(DXGI_FORMAT, [u32; 2])> {
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.SampleDesc.Count != 1
        || desc.Width == 0
        || desc.Width > u64::from(u32::MAX)
        || desc.Height == 0
        || desc.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
    {
        return None;
    }
    Some((float_format(desc.Format)?, [desc.Width as u32, desc.Height]))
}

pub(in crate::presentation::upscale) fn float_view(texture: &ID3D12Resource) -> Option<(DXGI_FORMAT, [u32; 2])> {
    readable(&unsafe { texture.GetDesc() })
}

pub(super) fn takes(source: &ID3D12Resource, render: [u32; 2]) -> bool {
    enabled() && !render.contains(&0) && readable(&unsafe { source.GetDesc() }).is_some()
}

fn plan<'a>(device: &ID3D12Device, source: &'a ID3D12Resource, kind: Kind, render: [u32; 2], fit: Fit) -> Option<Job<'a>> {
    if render.contains(&0) {
        return None;
    }
    let desc = unsafe { source.GetDesc() };
    let Some((format, source_size)) = readable(&desc) else {
        passed(&desc, kind);
        return None;
    };
    let size = fit.size(render, source_size);
    let out = acquire_output(device, Key { kind, format, size }, fit)?;
    Some(Job { source, out, format, words: words(kind, render, source_size) })
}

fn words(kind: Kind, render: [u32; 2], source: [u32; 2]) -> [u32; CONSTANT_WORDS as usize] {
    let [width, height] = area(render, source);
    [width, height, if kind == Kind::Color { LIGHT } else { 0 }]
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

pub(super) fn record_pair(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    color: &ID3D12Resource,
    color_render: [u32; 2],
    vectors: &ID3D12Resource,
    vector_render: [u32; 2],
) -> (Option<ID3D12Resource>, Option<ID3D12Resource>) {
    if !enabled() {
        return (None, None);
    }
    record_inputs(list, state, [(color, color_render), (vectors, vector_render)], Fit::Source)
}

pub(super) struct Color<'a> {
    given: &'a ID3D12Resource,
    render: [u32; 2],
    clean: OnceCell<Option<ID3D12Resource>>,
}

impl<'a> Color<'a> {
    pub(super) fn as_given(given: &'a ID3D12Resource, render: [u32; 2]) -> Self {
        Self { given, render, clean: OnceCell::new() }
    }

    pub(super) fn cleaned(given: &'a ID3D12Resource, render: [u32; 2], clean: Option<ID3D12Resource>) -> Self {
        Self { given, render, clean: OnceCell::from(clean) }
    }

    pub(super) fn clean(&self, list: &HostList, state: &mut crate::submission::draw::State) -> &ID3D12Resource {
        let clean = self.clean.get_or_init(|| record_one(list, state, self.given, Kind::Color, self.render));
        clean.as_ref().unwrap_or(self.given)
    }
}

pub(super) fn record_vectors(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    vectors: &ID3D12Resource,
    render: [u32; 2],
) -> Option<ID3D12Resource> {
    record_one(list, state, vectors, Kind::Vectors, render)
}

fn record_one(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    source: &ID3D12Resource,
    kind: Kind,
    render: [u32; 2],
) -> Option<ID3D12Resource> {
    if !enabled() {
        return None;
    }
    let device = &crate::host::host()?.device;
    let pass = pass(device)?;
    let [made, _] = record_jobs(list, state, device, pass, [plan(device, source, kind, render, Fit::Source), None]);
    made
}

pub(in crate::presentation::upscale) fn fsr_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = enabled_by(std::env::var("COROQ_FSR_SANITIZE").ok().as_deref());
        tracing::info!(
            on,
            "FSR: colour and motion vectors cleaned of NaN and infinity before FSR reads them (COROQ_FSR_SANITIZE)"
        );
        on
    })
}

pub(in crate::presentation::upscale) fn fsr_fit() -> Fit {
    static FIT: OnceLock<Fit> = OnceLock::new();
    *FIT.get_or_init(|| {
        let exact = enabled_by(std::env::var("COROQ_FSR_EXACT_INPUTS").ok().as_deref());
        tracing::info!(
            exact,
            "FSR: its colour and motion vectors are {} (COROQ_FSR_EXACT_INPUTS)",
            if exact { "of the render size to the pixel" } else { "as large as the title's textures or a former copy" }
        );
        if exact { Fit::Render } else { Fit::Source }
    })
}

pub(in crate::presentation::upscale) fn xess_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = enabled_by(std::env::var("COROQ_XESS_SANITIZE").ok().as_deref());
        tracing::info!(
            on,
            "XeSS: colour and motion vectors cleaned of NaN and infinity before XeSS reads them (COROQ_XESS_SANITIZE)"
        );
        on
    })
}

pub(in crate::presentation::upscale) fn record_inputs(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    [(color, color_render), (vectors, vector_render)]: [(&ID3D12Resource, [u32; 2]); 2],
    fit: Fit,
) -> (Option<ID3D12Resource>, Option<ID3D12Resource>) {
    let Some(host) = crate::host::host() else { return (None, None) };
    let device = &host.device;
    let Some(pass) = pass(device) else { return (None, None) };
    let fit = fit_now(fit, color_render);
    let jobs = [
        plan(device, color, Kind::Color, color_render, fit),
        plan(device, vectors, Kind::Vectors, vector_render, fit),
    ];
    let [color, vectors] = record_jobs(list, state, device, pass, jobs);
    (color, vectors)
}

fn record_jobs(
    list: &HostList,
    state: &mut crate::submission::draw::State,
    device: &ID3D12Device,
    pass: &Pass,
    jobs: [Option<Job>; 2],
) -> [Option<ID3D12Resource>; 2] {
    if jobs.iter().all(Option::is_none) {
        return [None, None];
    }
    crate::diag::card_time::own(list, "layer: DLSS input cleaning");
    {
        let _native = list.list.native_section();
        dispatch(&list.list, device, pass, &jobs);
    }
    state.after_foreign(list);
    let made = jobs.map(|job| {
        job.map(|job| {
            list.keep(job.source);
            list.keep(&job.out);
            job.out
        })
    });
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            colour = made[0].is_some(),
            motion_vectors = made[1].is_some(),
            "DLSS: first inputs cleaned of NaN and infinity (said once)"
        );
    }
    made
}

fn dispatch(l: &ID3D12GraphicsCommandList, device: &ID3D12Device, pass: &Pass, jobs: &[Option<Job>; 2]) {
    let slot = pass.next.fetch_add(1, Relaxed) % SETS * VIEWS;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    let mut to_write = Vec::with_capacity(2);
    let mut to_rest = Vec::with_capacity(2);
    unsafe {
        for (i, job) in jobs.iter().enumerate() {
            let Some(job) = job else { continue };
            let at = i as u32 * PASS_VIEWS;
            let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: job.format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
                },
            };
            device.CreateShaderResourceView(job.source, Some(&srv), cpu(at));
            let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: job.format,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
            };
            device.CreateUnorderedAccessView(&job.out, None::<&ID3D12Resource>, Some(&uav), cpu(at + 1));
            to_write.push(written(&job.out, true));
            to_rest.push(written(&job.out, false));
        }
        crate::submission::barriers::record_textures(l, &to_write);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.pso);
        for (i, job) in jobs.iter().enumerate() {
            let Some(job) = job else { continue };
            let words = job.words;
            l.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, words.as_ptr().cast(), 0);
            let table = D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: pass.gpu + u64::from((slot + i as u32 * PASS_VIEWS) * pass.step),
            };
            l.SetComputeRootDescriptorTable(1, table);
            l.Dispatch(words[0].div_ceil(GROUP), words[1].div_ceil(GROUP), 1);
        }
        crate::submission::barriers::record_textures(l, &to_rest);
    }
}

#[cfg(test)]
pub(super) fn clean_color_on(
    l: &ID3D12GraphicsCommandList,
    device: &ID3D12Device,
    source: &ID3D12Resource,
    out: &ID3D12Resource,
    render: [u32; 2],
) -> impl Sized + use<> {
    clean_on(l, device, Kind::Color, [source, out], render)
}

#[cfg(test)]
fn clean_on(
    l: &ID3D12GraphicsCommandList,
    device: &ID3D12Device,
    kind: Kind,
    [source, out]: [&ID3D12Resource; 2],
    render: [u32; 2],
) -> Pass {
    let pass = make(device).expect("the cleaning pass");
    let (format, size) = readable(&unsafe { source.GetDesc() }).expect("an input it takes");
    let job = Job { source, out: out.clone(), format, words: words(kind, render, size) };
    dispatch(l, device, &pass, &[Some(job), None]);
    pass
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::card_time::costs::errors;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    #[test]
    fn the_cleaning_shader_compiles() {
        if let Err(e) = crate::host::compile(SOURCE, windows::core::s!("main"), windows::core::s!("cs_5_1")) {
            panic!("the cleaning shader did not compile: {e}");
        }
    }

    #[test]
    fn only_float_formats_are_copied() {
        assert_eq!(float_format(DXGI_FORMAT_R11G11B10_FLOAT), Some(DXGI_FORMAT_R11G11B10_FLOAT));
        assert_eq!(float_format(DXGI_FORMAT_R16G16B16A16_TYPELESS), Some(DXGI_FORMAT_R16G16B16A16_FLOAT));
        assert_eq!(float_format(DXGI_FORMAT_R16G16_FLOAT), Some(DXGI_FORMAT_R16G16_FLOAT));
        assert_eq!(float_format(DXGI_FORMAT_R8G8B8A8_UNORM), None);
        assert_eq!(float_format(DXGI_FORMAT_R10G10B10A2_UNORM), None);
    }

    #[test]
    fn an_endless_light_stays_bright_and_an_endless_motion_is_none() {
        const SIZE: [u32; 2] = [32, 16];
        const ENDLESS: [u16; 4] = [0x7C00, 0xFC00, 0x7E00, 0x7C00];
        const FINITE: [u16; 4] = [0xC000, 0x4000, 0x7BFF, 0x3C00];
        const REST: [u16; 4] = [0x4800, 0x4900, 0x4A00, 0x3C00];
        let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let mut b = crate::presentation::upscale::rr::bench::Bench::new();
        let given = b.picture(format, SIZE, |x, y| match (x, y) {
            (9, 7) => ENDLESS,
            (10, 7) => FINITE,
            _ => REST,
        });
        let cleaned = [0; 2].map(|_| b.picture(format, SIZE, |_, _| [0u16; 4]));
        let _passes = [Kind::Color, Kind::Vectors]
            .iter()
            .zip(&cleaned)
            .map(|(&kind, out)| clean_on(&b.list, &b.device, kind, [&given, out], SIZE))
            .collect::<Vec<_>>();
        let read = b.read::<[u16; 4]>(&cleaned.iter().collect::<Vec<_>>());
        let expected = [[[0x7BE0, 0, 0, 0], [0, 0x4000, 0x7BFF, 0x3C00]], [[0; 4], FINITE]];
        for (picture, [endless, finite]) in read.iter().zip(expected) {
            let at = (7 * SIZE[0] + 9) as usize;
            assert_eq!(picture[at - 1..at + 3], [REST, endless, finite, REST]);
        }
    }

    #[test]
    fn one_copy_is_enough_where_the_card_runs_the_lists_in_order() {
        assert_eq!([true, false].map(|in_order| copies_for(None, in_order)), [1, MOST_COPIES]);
        for in_order in [true, false] {
            assert_eq!([0, 1, 3, 4, 9].map(|asked| copies_for(Some(asked), in_order)), [1, 1, 3, 4, 4]);
        }
        const { assert!(MOST_COPIES > 3) };
        assert_eq!(VIEWS, 2 * PASS_VIEWS);
    }

    #[test]
    fn copies_made_for_one_queue_are_left_when_two_queues_work() {
        let key = Key { kind: Kind::Color, format: DXGI_FORMAT_R16G16B16A16_FLOAT, size: [2560, 1440] };
        let mut pool = Pool::new();
        pool.put(key, vec!["alone"]);
        assert_eq!([0; 3].map(|_| pool.take(key, Fit::Source, 1)), [Some("alone"); 3]);
        assert_eq!(pool.take(key, Fit::Source, MOST_COPIES), None);
        assert_eq!(pool.of(Kind::Color).len(), 1);
        pool.put(key, vec!["a", "b", "c", "d"]);
        assert_eq!([0; 5].map(|_| pool.take(key, Fit::Source, 1)), ["b", "c", "d", "a", "b"].map(Some));
    }

    #[test]
    fn a_copy_read_and_written_again_gives_each_picture_its_own() {
        const SIZE: [u32; 2] = [96, 40];
        const PICTURES: u16 = 6;
        let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let mut b = crate::presentation::upscale::rr::bench::Bench::new();
        let texel = |n: u16, x: u32, y: u32, bad: u16| {
            [0x3C00 + n, 0x4000 + x as u16, 0x4400 + y as u16, if x == y { bad } else { 0x3C00 }]
        };
        let given: Vec<_> = (0..PICTURES).map(|n| b.picture(format, SIZE, |x, y| texel(n, x, y, 0x7E00))).collect();
        let read: Vec<_> = (0..PICTURES).map(|_| b.picture(format, SIZE, |_, _| [0u16; 4])).collect();
        let copy = b.picture(format, SIZE, |_, _| [0u16; 4]);
        let _passes: Vec<_> = given
            .iter()
            .zip(&read)
            .flat_map(|(given, read)| [(given, &copy), (&copy, read)])
            .map(|(from, to)| clean_color_on(&b.list, &b.device, from, to, SIZE))
            .collect();
        for (n, picture) in b.read::<[u16; 4]>(&read.iter().collect::<Vec<_>>()).iter().enumerate() {
            for (i, &found) in picture.iter().enumerate() {
                let (x, y) = (i as u32 % SIZE[0], i as u32 / SIZE[0]);
                assert_eq!(found, texel(n as u16, x, y, 0), "picture {n}, {x} {y}");
            }
        }
    }

    #[test]
    fn the_debug_layer_finds_each_copy_ready_for_the_barriers_put_on_it() {
        const SIZE: [u32; 2] = [64, 32];
        if !is_the_child() {
            let name = "the_debug_layer_finds_each_copy_ready_for_the_barriers_put_on_it";
            return in_a_process_with(module_path!(), name, true, &[("COROQ_D3D12_DEBUG", "1")]);
        }
        crate::host::install_warp();
        let device = &crate::host::host().expect("a device").device;
        let Ok(layer) = device.cast::<ID3D12InfoQueue>() else { return println!("no debug layer on this PC") };
        let copy = || make_texture(device, SIZE, DXGI_FORMAT_R16G16B16A16_FLOAT).expect("a copy");
        let [given, clean] = [copy(), copy()];
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let kind_of_queue = D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() };
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&kind_of_queue).expect("a queue");
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            layer.ClearStoredMessages();
            let _passes = [(); 2].map(|()| clean_color_on(&list, device, &given, &clean, SIZE));
            list.Close().expect("closed");
            queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
        }
        assert_eq!(errors(&layer), [""; 0]);
    }

    #[test]
    fn copies_unused_for_long_are_given_back() {
        let key = |kind| Key { kind, format: DXGI_FORMAT_R16G16B16A16_FLOAT, size: [1712, 960] };
        let [color, vectors] = [Kind::Color, Kind::Vectors].map(key);
        let mut pool = Pool::new();
        for key in [color, vectors] {
            assert_eq!(pool.take(key, Fit::Source, 4), None);
            pool.put(key, vec![0, 1, 2, 3]);
        }
        for i in 1..2 * UNUSED_TURNS {
            assert_eq!([color, vectors].map(|key| pool.take(key, Fit::Source, 4)), [Some(i % 4); 2]);
            assert!(pool.unused().is_empty());
        }
        let mut given_back = || {
            pool.take(vectors, Fit::Source, 4);
            pool.unused()
        };
        assert!((1..UNUSED_TURNS).all(|_| given_back().is_empty()));
        assert_eq!(given_back().iter().map(|slot| slot.key.kind).collect::<Vec<_>>(), [Kind::Color]);
        assert_eq!(pool.take(color, Fit::Source, 4), None);
        assert_eq!(pool.of(Kind::Vectors).len(), 1);
    }

    #[test]
    fn a_smaller_input_reuses_copies_but_not_far_larger_ones() {
        assert!(reusable([3840, 2160], [3840, 2160]));
        assert!(reusable([3840, 2160], [3440, 1440]));
        assert!(!reusable([2560, 1440], [3840, 2160]));
        assert!(!reusable([3840, 1440], [3440, 1600]));
        assert!(!reusable([3840, 2160], [1920, 1080]));
    }

    #[test]
    fn fsr_never_gets_a_copy_larger_than_the_render() {
        let source = [2560, 1440];
        assert_eq!(Fit::Render.size([1506, 847], source), [1506, 847]);
        assert_eq!(Fit::Source.size([1506, 847], source), source);
        assert_eq!(Fit::Render.size([4000, 2000], source), source);
        assert!(Fit::Render.takes([1280, 720], [1280, 720]));
        assert!(!Fit::Render.takes([1506, 847], [1280, 720]));
        assert!(Fit::Source.takes([1506, 847], [1280, 720]));
    }

    #[test]
    fn a_render_size_that_keeps_moving_does_not_remake_the_copies_each_time() {
        let mut steadiness = Steadiness::new();
        let moving: [[u32; 2]; 7] = std::array::from_fn(|i| [1280 - 16 * i as u32, 720 - 9 * i as u32]);
        assert_eq!(moving.map(|render| steadiness.holds(render)), [true, true, true, true, false, false, false]);
        let last = moving[6];
        let exact_again = (1..).find(|_| steadiness.holds(last));
        assert_eq!(exact_again, Some(STEADY_PICTURES));
        assert!(steadiness.holds([1280, 720]), "a change after a long hold, as a player's choice, is followed");
    }

    #[test]
    fn the_area_stays_inside_the_source() {
        assert_eq!(area([2288, 960], [3440, 1440]), [2288, 960]);
        assert_eq!(area([4000, 2000], [3440, 1440]), [3440, 1440]);
    }

    #[test]
    fn cleaning_is_on_unless_turned_off() {
        assert!(enabled_by(None) && enabled_by(Some("1")) && enabled_by(Some("on")));
        for off in ["0", " OFF ", "false", "No"] {
            assert!(!enabled_by(Some(off)), "{off}");
        }
    }
}

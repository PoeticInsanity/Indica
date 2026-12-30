// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, s};

use super::ngx;
use super::pose::{self, Motion, Prediction};
use crate::host::{Host, transition};
use crate::memory::card_budget::features::{Feature, Held};

const SOURCE: &str = include_str!("warp.hlsl");

pub(super) const PASSES: [PCSTR; 6] = [
    s!("CS_ExtractHudDelta"),
    s!("CS_WarpPureRotationAndComposite"),
    s!("CS_ClearAndUpdateReservoir"),
    s!("CS_ForwardSplat"),
    s!("CS_SelectSplatSource"),
    s!("CS_ResolveInpaintComposite"),
];

const EXTRACT: usize = 0;
const WARP: usize = 1;
const RESERVOIR_PASS: usize = 2;
const SPLAT: usize = 3;
const SELECT: usize = 4;
const RESOLVE: usize = 5;

const RING: usize = 256;
const SRVS: usize = 8;
const UAVS: usize = 5;
const TABLE: usize = SRVS + UAVS;
const GROUP: u32 = 16;
const MATRIX_CONSTANTS: u32 = 48;
const OPTION_CONSTANTS: u32 = 8;

pub(super) const WAITING: usize = 2;
pub(super) const WAITING_WITH_THE_MIDDLE: usize = 4;

pub(super) const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
pub(crate) const OUTPUT_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(
    D3D12_RESOURCE_STATE_COPY_SOURCE.0 | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0 | READ.0,
);
pub(super) const UAV: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const COPY_DEST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_DEST;
const COPY_SOURCE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;

const INVERTED: u32 = 1;
const HISTORY: u32 = 2;
const ROTATE: u32 = 4;
const RESERVOIR: u32 = 8;
const SCRGB: u32 = 16;
const UPDATE_RESERVOIR: u32 = 32;
const COMPOSITE_ONLY: u32 = 64;
const CLEAR_SPLAT: u32 = 128;
const STRETCH: u32 = 256;
const ROUND: u32 = 512;
const SOFT_EDGES: u32 = 1024;

type Resources<'a, const N: usize> = [Option<(&'a ID3D12Resource, DXGI_FORMAT)>; N];

pub(super) struct Pipelines {
    root: ID3D12RootSignature,
    passes: Vec<ID3D12PipelineState>,
}

unsafe impl Send for Pipelines {}
unsafe impl Sync for Pipelines {}

static PIPELINES: OnceLock<Result<Pipelines, String>> = OnceLock::new();

#[cfg(test)]
pub(super) static MADE_BY: OnceLock<std::thread::ThreadId> = OnceLock::new();

pub(super) fn tried() -> bool {
    PIPELINES.get().is_some()
}

pub(super) fn pipelines(device: &ID3D12Device) -> Result<&'static Pipelines, &'static str> {
    PIPELINES
        .get_or_init(|| {
            #[cfg(test)]
            let _ = MADE_BY.set(std::thread::current().id());
            let made = Pipelines::new(device).map_err(|e| format!("Frame Warp's passes could not be made ({e})"));
            if let Err(why) = &made {
                tracing::warn!("frame warp: {why}");
            }
            made
        })
        .as_ref()
        .map_err(String::as_str)
}

pub(super) fn compile(entry: PCSTR) -> windows::core::Result<Vec<u8>> {
    crate::host::compile(SOURCE, entry, s!("cs_5_1"))
}

impl Pipelines {
    fn new(device: &ID3D12Device) -> windows::core::Result<Pipelines> {
        let codes = PASSES.iter().map(|&entry| compile(entry)).collect::<windows::core::Result<Vec<_>>>()?;
        unsafe {
            let root: ID3D12RootSignature = device.CreateRootSignature(0, &codes[0])?;
            let mut passes = Vec::with_capacity(codes.len());
            for code in &codes {
                passes.push(device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })?);
            }
            Ok(Pipelines { root, passes })
        }
    }
}

pub(super) fn texture(size: [u32; 2], format: DXGI_FORMAT, uav: bool, state: D3D12_RESOURCE_STATES) -> Option<ID3D12Resource> {
    crate::presentation::framegen::dlssfg::texture(
        &D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: if uav { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
            ..Default::default()
        },
        state,
    )
}

pub(super) fn depth_read_format(format: DXGI_FORMAT) -> DXGI_FORMAT {
    match format {
        DXGI_FORMAT_D32_FLOAT | DXGI_FORMAT_R32_TYPELESS => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT | DXGI_FORMAT_R32G8X24_TYPELESS => DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
        DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_R24G8_TYPELESS => DXGI_FORMAT_R24_UNORM_X8_TYPELESS,
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_TYPELESS => DXGI_FORMAT_R16_UNORM,
        DXGI_FORMAT_R16G16_TYPELESS => DXGI_FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R32G32_TYPELESS => DXGI_FORMAT_R32G32_FLOAT,
        other => other,
    }
}

fn order_uavs(list: &ID3D12GraphicsCommandList) {
    unsafe {
        list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                    pResource: std::mem::ManuallyDrop::new(None),
                }),
            },
        }]);
    }
}

struct Parallax {
    render: [u32; 2],
    keys: ID3D12Resource,
    scatter: ID3D12Resource,
    background: Vec<ID3D12Resource>,
    _memory: Held,
}

struct Deep {
    of: ([u32; 2], DXGI_FORMAT),
    kept: Vec<(u64, ID3D12Resource)>,
    _memory: Held,
}

pub(crate) struct Prepare<'a> {
    pub(crate) captured: &'a ID3D12Resource,
    pub(crate) captured_rest: Option<D3D12_RESOURCE_STATES>,
    pub(crate) shown: &'a ID3D12Resource,
    pub(crate) depth: &'a ID3D12Resource,
    pub(crate) render: [u32; 2],
    pub(crate) motion: &'a Motion,
    pub(crate) inverted: bool,
}

pub(crate) struct Record<'a> {
    pub(crate) frame: u64,
    pub(crate) shown: &'a ID3D12Resource,
    pub(crate) rest: Option<D3D12_RESOURCE_STATES>,
    pub(crate) generated: Option<&'a ID3D12Resource>,
    pub(crate) depth: &'a ID3D12Resource,
    pub(crate) render: [u32; 2],
    pub(crate) motion: &'a Motion,
    pub(crate) fraction: f64,
    pub(crate) inverted: bool,
    pub(crate) stretch: bool,
}

pub(crate) struct Recorded {
    pub(crate) output: ID3D12Resource,
    pub(crate) format: DXGI_FORMAT,
    pub(crate) prediction: Prediction,
    pub(crate) ngx: bool,
}

pub(crate) enum Outcome {
    Warped(Recorded),
    Still,
    Missed,
}

pub(crate) struct Context {
    size: [u32; 2],
    format: DXGI_FORMAT,
    depth_format: DXGI_FORMAT,
    pipelines: &'static Pipelines,
    heap: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: usize,
    next: usize,
    bare: Vec<ID3D12Resource>,
    alpha: Vec<ID3D12Resource>,
    output: ID3D12Resource,
    output_format: DXGI_FORMAT,
    frames: u64,
    current: Option<u64>,
    history: Vec<bool>,
    reservoir: Vec<bool>,
    parallax: Option<Parallax>,
    deep: Option<Deep>,
    deep_before: Option<(u64, Deep)>,
    pose: pose::Conditioning,
    begun: VecDeque<(u64, Motion)>,
    ngx: Option<ngx::Backend>,
    _memory: Held,
}

unsafe impl Send for Context {}

fn card_bytes<'a>(textures: impl IntoIterator<Item = &'a ID3D12Resource>) -> u64 {
    let Some(host) = crate::host::host() else { return 0 };
    let desc = |t: &ID3D12Resource| unsafe { t.GetDesc() };
    textures.into_iter().map(|t| unsafe { host.device.GetResourceAllocationInfo(0, &[desc(t)]) }.SizeInBytes).sum()
}

fn begin_poses(pose: &mut pose::Conditioning, begun: &mut VecDeque<(u64, Motion)>, shown: u64) {
    while begun.front().is_some_and(|(frame, _)| *frame <= shown) {
        let Some((_, motion)) = begun.pop_front() else { break };
        pose.begin_frame(&motion);
    }
}

impl Context {
    pub(crate) fn new(
        host: &Host,
        size: [u32; 2],
        format: DXGI_FORMAT,
        depth_format: DXGI_FORMAT,
        with_ngx: bool,
        waiting: usize,
    ) -> Result<Context, String> {
        let pipelines = pipelines(&host.device)?;
        let output_format = if crate::presentation::upscale::sharpen::supports_sample_and_store(&host.device, format) {
            format
        } else {
            DXGI_FORMAT_R16G16B16A16_FLOAT
        };
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let (heap, step) = unsafe {
            let heap: ID3D12DescriptorHeap = host
                .device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: (TABLE * RING) as u32,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(|e| format!("no descriptor heap for Frame Warp ({e})"))?;
            crate::memory::host_pools::descriptor_heap(&host.device, &heap);
            (heap, host.device.GetDescriptorHandleIncrementSize(kind) as usize)
        };
        let none = || "a texture for Frame Warp could not be made".to_owned();
        let bare = (0..=waiting).map(|_| texture(size, format, false, READ)).collect::<Option<Vec<_>>>().ok_or_else(none)?;
        let alpha = (0..waiting)
            .map(|_| texture(size, DXGI_FORMAT_R32_FLOAT, true, READ))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(none)?;
        let output = texture(size, output_format, true, OUTPUT_REST).ok_or_else(none)?;
        let ngx = if with_ngx { ngx::Backend::new(size, output_format) } else { None };
        let made = bare.iter().chain(&alpha).chain([&output]).chain(ngx.as_ref().map(ngx::Backend::output));
        let memory = Held::new(Feature::FrameWarp, card_bytes(made));
        let (cpu, gpu) = unsafe { (heap.GetCPUDescriptorHandleForHeapStart().ptr, heap.GetGPUDescriptorHandleForHeapStart().ptr) };
        Ok(Context {
            size,
            format,
            depth_format,
            pipelines,
            heap,
            cpu,
            gpu,
            step,
            next: 0,
            bare,
            alpha,
            output,
            output_format,
            frames: 0,
            current: None,
            history: vec![false; waiting + 1],
            reservoir: vec![false; waiting + 1],
            parallax: None,
            deep: None,
            deep_before: None,
            pose: pose::Conditioning::default(),
            begun: VecDeque::new(),
            ngx,
            _memory: memory,
        })
    }

    pub(crate) fn matches(&self, size: [u32; 2], format: DXGI_FORMAT, depth_format: DXGI_FORMAT, waiting: usize) -> bool {
        self.size == size && self.format == format && self.depth_format == depth_format && self.waiting() >= waiting
    }

    fn waiting(&self) -> usize {
        self.alpha.len()
    }

    fn at(&self, frame: u64) -> usize {
        (frame % self.bare.len() as u64) as usize
    }

    fn before(&self, frame: u64) -> usize {
        self.at(frame + self.waiting() as u64)
    }

    fn coverage(&self, frame: u64) -> &ID3D12Resource {
        &self.alpha[(frame % self.waiting() as u64) as usize]
    }

    pub(crate) fn invalidate(&mut self) {
        self.current = None;
        self.begun.clear();
        self.history.fill(false);
        self.reservoir.fill(false);
    }

    pub(crate) fn ngx_in_use(&self) -> bool {
        self.ngx.as_ref().is_some_and(ngx::Backend::usable)
    }

    fn constants(&self, flags: u32, render: [u32; 2], view: &crate::presentation::framegen::dlssfg::View) -> [u32; 8] {
        [
            self.size[0],
            self.size[1],
            render[0],
            render[1],
            flags | if self.format == DXGI_FORMAT_R16G16B16A16_FLOAT { SCRGB } else { 0 },
            ((-view.to_clip[2][2]) as f32).to_bits(),
            (view.to_clip[3][2] as f32).to_bits(),
            0,
        ]
    }

    fn bind(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList, matrices: &pose::Matrices, srvs: Resources<'_, SRVS>, uavs: Resources<'_, UAVS>) {
        let slot = self.next;
        self.next = (self.next + 1) % RING;
        unsafe {
            let base = self.cpu + slot * self.step * TABLE;
            for (i, binding) in srvs.into_iter().enumerate() {
                let null_format = if i == 4 || i == 5 { DXGI_FORMAT_R32_FLOAT } else { DXGI_FORMAT_R16G16B16A16_FLOAT };
                let (resource, format) = binding.map_or((None, null_format), |(r, f)| (Some(r), f));
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
                    },
                };
                device.CreateShaderResourceView(resource, Some(&desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base + i * self.step });
            }
            for (i, binding) in uavs.into_iter().enumerate() {
                let null_format = match i {
                    1 => DXGI_FORMAT_R32_FLOAT,
                    2 | 3 => DXGI_FORMAT_R32_UINT,
                    _ => DXGI_FORMAT_R16G16B16A16_FLOAT,
                };
                let (resource, format) = binding.map_or((None, null_format), |(r, f)| (Some(r), f));
                let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                };
                device.CreateUnorderedAccessView(resource, None, Some(&desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base + (SRVS + i) * self.step });
            }
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.pipelines.root);
            list.SetComputeRoot32BitConstants(0, MATRIX_CONSTANTS, matrices.as_ptr().cast(), 0);
            let gpu = self.gpu + (slot * self.step * TABLE) as u64;
            list.SetComputeRootDescriptorTable(2, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu });
        }
    }

    fn dispatch(&self, list: &ID3D12GraphicsCommandList, pass: usize, constants: [u32; 8], size: [u32; 2]) {
        unsafe {
            list.SetPipelineState(&self.pipelines.passes[pass]);
            list.SetComputeRoot32BitConstants(1, OPTION_CONSTANTS, constants.as_ptr().cast(), 0);
            list.Dispatch(size[0].div_ceil(GROUP), size[1].div_ceil(GROUP), 1);
        }
    }

    fn parallax_for(&mut self, render: [u32; 2]) -> bool {
        if self.parallax.as_ref().is_some_and(|p| p.render == render) {
            return true;
        }
        let half = render.map(|n| n.div_ceil(2));
        let made = (|| {
            let keys = texture(render, DXGI_FORMAT_R32_UINT, true, UAV)?;
            let scatter = texture(render, DXGI_FORMAT_R32_UINT, true, UAV)?;
            let background = (0..self.bare.len())
                .map(|_| texture(half, DXGI_FORMAT_R16G16B16A16_FLOAT, true, READ))
                .collect::<Option<Vec<_>>>()?;
            let memory = Held::new(Feature::FrameWarp, card_bytes(background.iter().chain([&keys, &scatter])));
            Some(Parallax { render, keys, scatter, background, _memory: memory })
        })();
        if made.is_some() {
            self.reservoir.fill(false);
        }
        self.parallax = made;
        self.parallax.is_some()
    }

    pub(crate) fn begin(&mut self, motion: &Motion) -> u64 {
        let frame = self.frames.wrapping_add(1);
        self.frames = frame;
        self.begun.push_back((frame, *motion));
        begin_poses(&mut self.pose, &mut self.begun, frame.saturating_sub(self.alpha.len() as u64));
        let at = self.at(frame);
        self.history[at] = self.current.is_some_and(|c| c + 1 == frame) && !motion.cut;
        self.reservoir[at] = false;
        self.current = Some(frame);
        frame
    }

    pub(crate) fn capture(&self, list: &ID3D12GraphicsCommandList, frame: u64, captured: &ID3D12Resource, rest: Option<D3D12_RESOURCE_STATES>) {
        let bare = &self.bare[self.at(frame)];
        unsafe {
            let mut first = vec![transition(bare, READ, COPY_DEST)];
            if let Some(rest) = rest {
                first.push(transition(captured, rest, COPY_SOURCE));
            }
            list.ResourceBarrier(&first);
            list.CopyResource(bare, captured);
            let mut then = vec![transition(bare, COPY_DEST, READ)];
            if let Some(rest) = rest {
                then.push(transition(captured, COPY_SOURCE, rest));
            }
            list.ResourceBarrier(&then);
        }
    }

    pub(crate) fn extract(&mut self, host: &Host, list: &ID3D12GraphicsCommandList, frame: u64, p: &Prepare<'_>) {
        let (at, before) = (self.at(frame), self.before(frame));
        let first_person = p.motion.current.input.first_person && super::parallax_enabled();
        let reservoir = first_person && self.parallax_for(p.render);
        let bare = self.bare[at].clone();
        let alpha = self.coverage(frame).clone();
        let depth_format = depth_read_format(self.depth_format);
        let backgrounds = self.parallax.as_ref().filter(|_| reservoir).map(|x| (x.background[at].clone(), x.background[before].clone()));
        unsafe {
            let mut then = vec![transition(&alpha, READ, UAV)];
            if let Some((now, _)) = &backgrounds {
                then.push(transition(now, READ, UAV));
            }
            list.ResourceBarrier(&then);
        }
        let mut matrices = [pose::IDENTITY; 3];
        matrices[2] = crate::presentation::framegen::dlssfg::single(&p.motion.clip_to_earlier());
        self.bind(
            &host.device,
            list,
            &matrices,
            [
                None,
                Some((&bare, self.format)),
                Some((p.shown, self.format)),
                None,
                Some((p.depth, depth_format)),
                None,
                backgrounds.as_ref().map(|(_, earlier)| (earlier, DXGI_FORMAT_R16G16B16A16_FLOAT)),
                None,
            ],
            [
                None,
                Some((&alpha, DXGI_FORMAT_R32_FLOAT)),
                None,
                None,
                backgrounds.as_ref().map(|(now, _)| (now, DXGI_FORMAT_R16G16B16A16_FLOAT)),
            ],
        );
        let flags = u32::from(p.inverted) * INVERTED;
        let view = &p.motion.current.view;
        self.dispatch(list, EXTRACT, self.constants(flags, p.render, view), self.size);
        if let Some((now, _)) = &backgrounds {
            let history = if self.history[at] && self.reservoir[before] { HISTORY } else { 0 };
            self.dispatch(
                list,
                RESERVOIR_PASS,
                self.constants(flags | UPDATE_RESERVOIR | history, p.render, view),
                p.render.map(|n| n.div_ceil(2)),
            );
            unsafe { list.ResourceBarrier(&[transition(now, UAV, READ)]) };
        }
        self.reservoir[at] = backgrounds.is_some();
        unsafe { list.ResourceBarrier(&[transition(&alpha, UAV, READ)]) };
    }

    pub(crate) fn prepare(&mut self, host: &Host, list: &ID3D12GraphicsCommandList, p: &Prepare<'_>) -> u64 {
        let frame = self.begin(p.motion);
        self.capture(list, frame, p.captured, p.captured_rest);
        self.extract(host, list, frame, p);
        if p.motion.round.is_some() {
            self.keeps_depth(list, frame, p.depth);
        }
        frame
    }

    fn keeps_depth(&mut self, list: &ID3D12GraphicsCommandList, frame: u64, depth: &ID3D12Resource) {
        let desc = unsafe { depth.GetDesc() };
        let of = ([desc.Width as u32, desc.Height], desc.Format);
        let waiting = self.waiting() as u64;
        self.deep_before.take_if(|(at, _)| frame > *at + 4 * waiting);
        if self.deep.as_ref().is_none_or(|deep| deep.of != of) {
            if self.deep_before.is_some() {
                return;
            }
            self.deep_before = self.deep.take().map(|deep| (frame, deep));
            let kept = (0..waiting).map(|_| texture(of.0, of.1, false, READ).map(|made| (0, made))).collect::<Option<Vec<_>>>();
            let kept = kept.unwrap_or_default();
            let memory = Held::new(Feature::FrameWarp, card_bytes(kept.iter().map(|(_, made)| made)));
            self.deep = Some(Deep { of, kept, _memory: memory });
        }
        let Some((held, own)) = self.deep.as_mut().and_then(|deep| deep.kept.get_mut((frame % waiting) as usize)) else { return };
        unsafe {
            list.ResourceBarrier(&[transition(depth, READ, COPY_SOURCE), transition(own, READ, COPY_DEST)]);
            list.CopyResource(&*own, depth);
            list.ResourceBarrier(&[transition(depth, COPY_SOURCE, READ), transition(own, COPY_DEST, READ)]);
        }
        *held = frame;
    }

    pub(crate) fn depth_of(&self, frame: u64) -> Option<&ID3D12Resource> {
        self.deep.as_ref()?.kept.iter().find(|(held, _)| *held == frame).map(|(_, own)| own)
    }

    pub(crate) fn record(&mut self, host: &Host, list: &ID3D12GraphicsCommandList, r: &Record<'_>) -> Outcome {
        let Some(newest) = self.current else { return Outcome::Missed };
        if r.frame > newest || newest - r.frame >= self.waiting() as u64 {
            return Outcome::Missed;
        }
        begin_poses(&mut self.pose, &mut self.begun, r.frame);
        let now = super::input::sample();
        let prediction = r.motion.predict(now, r.fraction, r.inverted, self.size, &mut self.pose, r.generated.is_none());
        super::trace::turned(r.motion, now, r.frame, r.fraction, r.inverted, &prediction);
        if !prediction.active && r.generated.is_none() {
            return Outcome::Still;
        }
        let (at, before) = (self.at(r.frame), self.before(r.frame));
        let bare = self.bare[at].clone();
        let earlier = self.bare[before].clone();
        let alpha = self.coverage(r.frame).clone();
        let source = r.generated.unwrap_or(&bare).clone();
        let output = self.output.clone();
        let mut flags = u32::from(r.inverted) * INVERTED;
        if prediction.active {
            flags |= ROTATE;
        }
        if self.history[at] {
            flags |= HISTORY;
        }
        if r.stretch {
            flags |= STRETCH;
        }
        if super::softens_the_edges() {
            flags |= SOFT_EDGES;
        }
        if prediction.around.is_some() {
            flags |= ROUND;
        }
        let depth = prediction.around.and_then(|_| self.depth_of(r.frame)).unwrap_or(r.depth).clone();
        let depth_format = depth_read_format(self.depth_format);
        let parallax = prediction.parallax && self.parallax.as_ref().is_some_and(|p| p.render == r.render);
        if parallax && self.history[at] && self.reservoir[before] {
            flags |= RESERVOIR;
        }
        unsafe {
            let mut there = vec![transition(&output, OUTPUT_REST, UAV)];
            if let Some(rest) = r.rest {
                there.push(transition(r.shown, rest, READ));
                if let Some(generated) = r.generated {
                    there.push(transition(generated, rest, READ));
                }
            }
            list.ResourceBarrier(&there);
        }
        let used_ngx = prediction.active
            && !prediction.parallax
            && self.ngx.as_mut().is_some_and(|ngx| ngx.evaluate(list, &source, &depth, &prediction.ngx_cameras, r.render, r.inverted));
        if used_ngx {
            flags |= COMPOSITE_ONLY;
        }
        let ngx_output = self.ngx.as_ref().filter(|_| used_ngx).map(|n| n.output().clone());
        let backgrounds = self.parallax.as_ref().filter(|_| parallax).map(|p| (p.background[before].clone(), p.keys.clone(), p.scatter.clone()));
        self.bind(
            &host.device,
            list,
            &prediction.matrices,
            [
                Some((&source, self.format)),
                Some((&bare, self.format)),
                Some((r.shown, self.format)),
                Some((&earlier, self.format)),
                Some((&depth, depth_format)),
                Some((&alpha, DXGI_FORMAT_R32_FLOAT)),
                backgrounds.as_ref().map(|(bg, _, _)| (bg, DXGI_FORMAT_R16G16B16A16_FLOAT)),
                ngx_output.as_ref().map(|t| (t, self.output_format)),
            ],
            [
                Some((&output, self.output_format)),
                None,
                backgrounds.as_ref().map(|(_, keys, _)| (keys, DXGI_FORMAT_R32_UINT)),
                backgrounds.as_ref().map(|(_, _, scatter)| (scatter, DXGI_FORMAT_R32_UINT)),
                None,
            ],
        );
        let view = &r.motion.current.view;
        if backgrounds.is_some() {
            order_uavs(list);
            self.dispatch(list, RESERVOIR_PASS, self.constants(flags | CLEAR_SPLAT, r.render, view), r.render);
            for pass in [SPLAT, SELECT, RESOLVE] {
                order_uavs(list);
                self.dispatch(list, pass, self.constants(flags, r.render, view), if pass == RESOLVE { self.size } else { r.render });
            }
        } else {
            let mut constants = self.constants(flags, r.render, view);
            constants[7] = prediction.around.map_or(0, |metres| (metres.recip() as f32).to_bits());
            self.dispatch(list, WARP, constants, self.size);
        }
        unsafe {
            let mut back = vec![transition(&output, UAV, OUTPUT_REST)];
            if let Some(rest) = r.rest {
                back.push(transition(r.shown, READ, rest));
                if let Some(generated) = r.generated {
                    back.push(transition(generated, READ, rest));
                }
            }
            if let Some(ngx) = &ngx_output {
                back.push(transition(ngx, READ, UAV));
            }
            list.ResourceBarrier(&back);
        }
        Outcome::Warped(Recorded { output, format: self.output_format, prediction, ngx: used_ngx })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frame_warp_pass_compiles() {
        for entry in PASSES {
            if let Err(e) = compile(entry) {
                panic!("{entry:?} did not compile: {e}");
            }
        }
    }

    #[test]
    fn the_root_fits_in_sixty_four_words() {
        const { assert!(MATRIX_CONSTANTS + OPTION_CONSTANTS + 1 <= 64) };
        assert_eq!(std::mem::size_of::<pose::Matrices>(), MATRIX_CONSTANTS as usize * 4);
    }

    #[test]
    fn a_frame_keeps_its_pictures_while_the_next_is_prepared() {
        const { assert!(WAITING >= 2 && WAITING_WITH_THE_MIDDLE >= 2 * WAITING) };
        const { assert!(RING >= 64) };
    }

    #[test]
    fn depth_is_read_through_a_colour_view() {
        assert_eq!(depth_read_format(DXGI_FORMAT_D32_FLOAT), DXGI_FORMAT_R32_FLOAT);
        assert_eq!(depth_read_format(DXGI_FORMAT_R32_TYPELESS), DXGI_FORMAT_R32_FLOAT);
        assert_eq!(depth_read_format(DXGI_FORMAT_R24G8_TYPELESS), DXGI_FORMAT_R24_UNORM_X8_TYPELESS);
        assert_eq!(depth_read_format(DXGI_FORMAT_R32_FLOAT), DXGI_FORMAT_R32_FLOAT);
    }

    #[test]
    fn the_interface_delta_is_kept_exactly_where_nothing_moved() {
        let composite = |b: f32, h: f32, w: f32, a: f32| b + (1.0_f32 - a) * (w - h);
        let h = 0.25;
        let w = 0.75;
        let color = 0.5;
        for alpha in [0.0, 0.25, 0.5, 1.0] {
            let b = color * alpha + h * (1.0 - alpha);
            assert_eq!(composite(b, h, h, alpha).to_bits(), b.to_bits());
            assert_eq!(composite(b, h, w, alpha), color * alpha + w * (1.0 - alpha));
        }
    }
}

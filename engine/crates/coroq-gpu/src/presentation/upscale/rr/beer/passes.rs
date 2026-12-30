// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, s};

use crate::host::compute_queue::first_bind;
use crate::host::{HostList, compile, retire, root_param_constants, root_param_descriptor, root_signature_from_params};
use crate::memory::host_pools::{self, Pool};
use crate::presentation::upscale::own_texture;
use crate::submission::barriers::{
    ACCESS_COPY_SOURCE, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier, LAYOUT_UNORDERED_ACCESS, ORDER_ALL,
    SYNC_ALL, SYNC_COMPUTE_SHADING, SYNC_COPY, TextureBarrier, WHOLE, record_global, record_textures,
};
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::made_at;

pub(super) const WORDS: usize = 8;
const READS: u32 = 6;
const WRITES: u32 = 5;
const VIEWS: u32 = READS + WRITES;
const SETS: u32 = 128;
const LAYOUT_SHADER_RESOURCE: u32 = 6;

pub(super) const NOTES_BYTES: u64 = 256;
const TOLD_BYTES: u64 = 144;
const TOLD_TURNS: u64 = 16;
const TOLD_AFTER: u64 = 8;

const ORDER: GlobalBarrier = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };
const COUNTED: GlobalBarrier =
    GlobalBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_COPY], access: [ACCESS_UNORDERED_ACCESS, ACCESS_COPY_SOURCE] };
const GOES_ON: GlobalBarrier =
    GlobalBarrier { sync: [SYNC_COPY, SYNC_COMPUTE_SHADING], access: [ACCESS_COPY_SOURCE, ACCESS_UNORDERED_ACCESS] };

const NOTES: &str = include_str!("notes.hlsl");
const PACKING: &str = include_str!("packing.hlsl");
const KEEP: &str = include_str!("keep.hlsl");
const SURFACE: &str = include_str!("surface.hlsl");
const GROUND: &str = include_str!("ground.hlsl");
const ENERGY: &str = include_str!("energy.hlsl");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(super) enum Program {
    Rays,
    Energy,
    Average,
    Wider,
    Layers,
    Trace,
    WaterSurface,
    WaterRays,
    Glass,
    Distance,
    WaterGuides,
    GlassGuides,
    Next,
}

impl Program {
    const ALL: [Program; 13] = [
        Program::Rays,
        Program::Energy,
        Program::Average,
        Program::Wider,
        Program::Layers,
        Program::Trace,
        Program::WaterSurface,
        Program::WaterRays,
        Program::Glass,
        Program::Distance,
        Program::WaterGuides,
        Program::GlassGuides,
        Program::Next,
    ];

    fn source(self) -> String {
        let (part, sources): (&str, &[&str]) = match self {
            Program::Rays => ("RAYS", &[KEEP]),
            Program::Energy => ("ENERGY", &[PACKING, GROUND, ENERGY]),
            Program::Average => ("AVERAGE", &[PACKING, GROUND, ENERGY]),
            Program::Wider => ("WIDER", &[PACKING, GROUND, include_str!("wider.hlsl")]),
            Program::Layers => ("LAYERS", &[PACKING, include_str!("layers.hlsl")]),
            Program::Trace => ("TRACE", &[KEEP]),
            Program::WaterSurface => ("WATER_SURFACE", &[KEEP]),
            Program::WaterRays => ("WATER_RAYS", &[KEEP]),
            Program::Glass => ("GLASS", &[KEEP]),
            Program::Distance => ("DISTANCE", &[include_str!("distance.hlsl")]),
            Program::WaterGuides => ("WATER_GUIDES", &[SURFACE, include_str!("water.hlsl")]),
            Program::GlassGuides => ("GLASS_GUIDES", &[SURFACE, include_str!("glass.hlsl")]),
            Program::Next => ("NEXT", &[KEEP]),
        };
        format!("#define {part} 1\n{NOTES}{}", sources.concat())
    }

    fn group(self) -> u32 {
        if matches!(self, Program::Energy | Program::Average | Program::Wider) { 16 } else { 8 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(super) enum Kept {
    Rays,
    Distance,
    Owners,
    WaterSurface,
    WaterDepth,
    WaterDistance,
    WaterOwners,
    GlassLayer,
    GlassDistance,
    GlassOwners,
    Hit,
    Averaged,
}

const KEPT: [(DXGI_FORMAT, u64); 12] = [
    (DXGI_FORMAT_R32_UINT, 4),
    (DXGI_FORMAT_R16G16_FLOAT, 4),
    (DXGI_FORMAT_R32_UINT, 4),
    (DXGI_FORMAT_R8G8B8A8_UNORM, 4),
    (DXGI_FORMAT_R32_FLOAT, 4),
    (DXGI_FORMAT_R16G16_FLOAT, 4),
    (DXGI_FORMAT_R32_UINT, 4),
    (DXGI_FORMAT_R32G32_UINT, 8),
    (DXGI_FORMAT_R16G16_FLOAT, 4),
    (DXGI_FORMAT_R32_UINT, 4),
    (DXGI_FORMAT_R16_FLOAT, 2),
    (DXGI_FORMAT_R32_UINT, 4),
];

impl Kept {
    fn format(self) -> DXGI_FORMAT {
        KEPT[self as usize].0
    }
}

const KEPT_WITHOUT_AVERAGES: usize = Kept::Averaged as usize;

fn bytes([width, height]: [u32; 2], kept: usize) -> u64 {
    u64::from(width) * u64::from(height) * KEPT[..kept].iter().map(|(_, bytes)| bytes).sum::<u64>()
}

#[derive(Clone, Copy)]
pub(super) enum Seen<'a> {
    Title(&'a View),
    Kept(Kept),
    Own(&'a ID3D12Resource, DXGI_FORMAT),
}

pub(super) struct Launch<'a> {
    pub(super) program: Program,
    pub(super) words: [u32; WORDS],
    pub(super) reads: &'a [Seen<'a>],
    pub(super) writes: &'a [Option<Seen<'a>>],
    pub(super) raw: [u64; 2],
    pub(super) size: [u32; 2],
}

impl Launch<'_> {
    fn needs(&self) -> usize {
        if matches!(self.program, Program::Average | Program::Wider) { KEPT.len() } else { KEPT_WITHOUT_AVERAGES }
    }
}

struct Textures {
    size: [u32; 2],
    each: Vec<ID3D12Resource>,
}

unsafe impl Send for Textures {}

pub(super) struct Pass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    programs: Vec<ID3D12PipelineState>,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    notes: ID3D12Resource,
    told: ID3D12Resource,
    read: *const u8,
    turn: AtomicU64,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static MADE: OnceLock<Result<Pass, String>> = OnceLock::new();
static ASKED: AtomicBool = AtomicBool::new(false);
static TEXTURES: Mutex<Option<Textures>> = Mutex::new(None);

fn pass() -> Option<&'static Pass> {
    if let Some(made) = MADE.get() {
        return made.as_ref().ok();
    }
    if !ASKED.swap(true, Relaxed) {
        let make = || {
            let made = match crate::host::host() {
                None => Err("no host device".to_owned()),
                Some(host) => host
                    .uav_buffer(Pool::Bind, NOTES_BYTES)
                    .ok_or_else(|| "no memory for their notes".to_owned())
                    .and_then(|notes| Pass::make(&host.device, notes)),
            };
            match &made {
                Ok(_) => tracing::info!("DLSS Ray Reconstruction: beer's own passes are made"),
                Err(why) => tracing::warn!("DLSS Ray Reconstruction: beer's own passes are not made ({why}): the title's own resolves show"),
            }
            _ = MADE.set(made);
        };
        if cfg!(test) || std::thread::Builder::new().name("coroq-rr-beer".into()).spawn(make).is_err() {
            make();
        }
    }
    MADE.get()?.as_ref().ok()
}

fn read_only(format: DXGI_FORMAT) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
    }
}

fn read_write(format: DXGI_FORMAT) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D, ..Default::default() }
}

fn turned(texture: &ID3D12Resource, to_write: bool) -> TextureBarrier {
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

impl Pass {
    pub(super) fn make(device: &ID3D12Device, notes: ID3D12Resource) -> Result<Pass, String> {
        let texture = |range, count, from| D3D12_DESCRIPTOR_RANGE {
            RangeType: range,
            NumDescriptors: count,
            OffsetInDescriptorsFromTableStart: from,
            ..Default::default()
        };
        let ranges = [texture(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, READS, 0), texture(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, WRITES, READS)];
        let parameters = [
            root_param_constants(0, WORDS as u32),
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
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, READS),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, READS + 1),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, WRITES),
        ];
        let root = root_signature_from_params(device, &parameters).map_err(|e| format!("their root signature: {e}"))?;
        let program = |program: Program| -> Result<ID3D12PipelineState, String> {
            let failed = |e| format!("{program:?}: {e}");
            let code = compile(&program.source(), s!("main"), s!("cs_5_1")).map_err(failed)?;
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            unsafe { device.CreateComputePipelineState(&desc) }.map(first_bind::born).map_err(failed)
        };
        let programs = Program::ALL.into_iter().map(program).collect::<Result<_, _>>()?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let views: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: SETS * VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .map_err(|e| format!("their view heap: {e}"))?;
        host_pools::descriptor_heap(device, &views);
        let (cpu, gpu) = unsafe { (views.GetCPUDescriptorHandleForHeapStart().ptr, views.GetGPUDescriptorHandleForHeapStart().ptr) };
        let step = unsafe { device.GetDescriptorHandleIncrementSize(kind) };
        let (told, read) = read_back(device, NOTES_BYTES * TOLD_TURNS).map_err(|e| format!("what they tell: {e}"))?;
        Ok(Pass {
            device: device.clone(),
            root,
            programs,
            views,
            cpu,
            gpu,
            step,
            next: AtomicU32::new(0),
            notes,
            told,
            read,
            turn: AtomicU64::new(0),
        })
    }

    fn place(&self, set: u32, at: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + ((set * VIEWS + at) * self.step) as usize }
    }
}

fn read_back(device: &ID3D12Device, size: u64) -> windows::core::Result<(ID3D12Resource, *const u8)> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made) }?;
    let made = made.ok_or_else(windows::core::Error::empty)?;
    host_pools::committed(Pool::Bind, &heap, &made);
    let mut at = std::ptr::null_mut();
    unsafe { made.Map(0, None, Some(&mut at)) }?;
    Ok((made, at as *const u8))
}

pub(super) struct Recorded {
    heap: ID3D12DescriptorHeap,
    root: ID3D12RootSignature,
    program: ID3D12PipelineState,
    table: u64,
    words: [u32; WORDS],
    raw: [u64; 3],
    groups: [u32; 2],
    written: Vec<ID3D12Resource>,
    first: bool,
}

unsafe impl Send for Recorded {}

impl Recorded {
    pub(super) fn record(&self, list: &ID3D12GraphicsCommandList7) {
        record_global(list, if self.first { ORDER_ALL } else { ORDER });
        let turn = |to_write| -> Vec<TextureBarrier> { self.written.iter().map(|texture| turned(texture, to_write)).collect() };
        if !self.written.is_empty() {
            record_textures(list, &turn(true));
        }
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            first_bind::set(list, &self.program);
            list.SetComputeRoot32BitConstants(0, WORDS as u32, self.words.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.table });
            list.SetComputeRootShaderResourceView(2, self.raw[0]);
            list.SetComputeRootShaderResourceView(3, self.raw[1]);
            list.SetComputeRootUnorderedAccessView(4, self.raw[2]);
            list.Dispatch(self.groups[0], self.groups[1], 1);
        }
        if !self.written.is_empty() {
            record_textures(list, &turn(false));
        }
        record_global(list, ORDER);
    }
}

impl Textures {
    fn grown(&mut self, device: &ID3D12Device, needs: usize) -> Result<(), &'static str> {
        if self.each.len() >= needs {
            return Ok(());
        }
        let make = |&(format, _): &(DXGI_FORMAT, u64)| own_texture::laid_out_to_read(device, self.size, format);
        let more: Result<Vec<_>, _> = KEPT[self.each.len()..needs].iter().map(make).collect();
        self.each.extend(more.map_err(|_| "no memory for what beer keeps")?);
        tracing::info!(
            size = format_args!("{}x{}", self.size[0], self.size[1]),
            mebibytes = bytes(self.size, needs) / (1 << 20),
            "DLSS Ray Reconstruction: beer keeps {needs} textures of this size, in this much memory of the card"
        );
        Ok(())
    }
}

fn textures(pass: &Pass, size: [u32; 2], needs: usize) -> Result<Vec<ID3D12Resource>, &'static str> {
    let mut kept = TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(kept) = kept.as_mut().filter(|kept| kept.size[0] >= size[0] && kept.size[1] >= size[1]) {
        kept.grown(&pass.device, needs)?;
        return Ok(kept.each.clone());
    }
    let size = kept.as_ref().map_or(size, |kept| [kept.size[0].max(size[0]), kept.size[1].max(size[1])]);
    let mut made = Textures { size, each: Vec::new() };
    made.grown(&pass.device, needs)?;
    let each = made.each.clone();
    if let Some(old) = kept.replace(made) {
        retire(old.each);
    }
    Ok(each)
}

pub(super) fn hit() -> Option<ID3D12Resource> {
    TEXTURES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|kept| kept.each[Kept::Hit as usize].clone())
}

impl Pass {
    pub(super) fn prepared(
        &self,
        launch: &Launch<'_>,
        kept: &[ID3D12Resource],
        first: bool,
        keep: &mut dyn FnMut(&ID3D12Resource),
    ) -> Result<Recorded, &'static str> {
        const NOT_MADE: &str = "one of the title's views could not be made";
        let set = self.next.fetch_add(1, Relaxed) % SETS;
        let mut written = Vec::new();
        for at in 0..READS {
            let place = self.place(set, at);
            let (texture, format) = match launch.reads.get(at as usize) {
                Some(Seen::Title(view)) => {
                    keep(&made_at(view, place).ok_or(NOT_MADE)?);
                    continue;
                }
                Some(&Seen::Kept(which)) => (Some(&kept[which as usize]), which.format()),
                Some(&Seen::Own(texture, format)) => (Some(texture), format),
                None => (None, DXGI_FORMAT_R32_UINT),
            };
            unsafe { self.device.CreateShaderResourceView(texture, Some(&read_only(format)), place) };
            texture.into_iter().for_each(&mut *keep);
        }
        for at in 0..WRITES {
            let place = self.place(set, READS + at);
            let (texture, format) = match launch.writes.get(at as usize).copied().flatten() {
                Some(Seen::Title(view)) => {
                    keep(&made_at(view, place).ok_or(NOT_MADE)?);
                    continue;
                }
                Some(Seen::Kept(which)) => (Some(&kept[which as usize]), which.format()),
                Some(Seen::Own(texture, format)) => (Some(texture), format),
                None => (None, DXGI_FORMAT_R32_UINT),
            };
            let desc = read_write(format);
            unsafe { self.device.CreateUnorderedAccessView(texture, None::<&ID3D12Resource>, Some(&desc), place) };
            texture.into_iter().for_each(&mut *keep);
            written.extend(texture.cloned());
        }
        let notes = unsafe { self.notes.GetGPUVirtualAddress() };
        Ok(Recorded {
            heap: self.views.clone(),
            root: self.root.clone(),
            program: self.programs[launch.program as usize].clone(),
            table: self.gpu + u64::from(set * VIEWS * self.step),
            words: launch.words,
            raw: [launch.raw[0], launch.raw[1], notes].map(|at| if at == 0 { notes } else { at }),
            groups: launch.size.map(|side| side.div_ceil(launch.program.group())),
            written,
            first,
        })
    }
}

static KEEPS: AtomicBool = AtomicBool::new(false);

pub(super) fn made_ahead() {
    _ = pass();
}

pub(super) fn record(list: &HostList, said: &'static str, launches: &[Launch<'_>]) -> Result<(), &'static str> {
    let pass = pass().ok_or("its passes are not made yet")?;
    let mut recorded = Vec::with_capacity(launches.len());
    for launch in launches {
        let kept = textures(pass, launch.size, launch.needs())?;
        recorded.push(pass.prepared(launch, &kept, recorded.is_empty(), &mut |texture| list.keep(texture))?);
    }
    list.keep(&pass.views);
    list.keep(&pass.notes);
    crate::diag::card_time::own(list, said);
    list.list.call(move |list| recorded.iter().for_each(|launch| launch.record(list)));
    KEEPS.store(true, Relaxed);
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Told {
    pub(super) black: u32,
    pub(super) without_word: u32,
    pub(super) resolved: u32,
    pub(super) stale: bool,
    pub(super) averaged: u32,
    pub(super) averaged_again: u32,
    pub(super) grid: [u32; 2],
    pub(super) traced: [f32; 2],
    pub(super) shown: [f32; 2],
}

fn told(words: &[u32; (TOLD_BYTES / 4) as usize]) -> Told {
    let at = |byte: usize| words[byte / 4];
    let two = |byte| [f32::from_bits(at(byte)), f32::from_bits(at(byte + 4))];
    Told {
        black: at(112),
        without_word: at(116),
        resolved: at(120),
        stale: at(124) != 0,
        averaged: at(128),
        averaged_again: at(132),
        grid: [at(100), at(104)],
        traced: two(36),
        shown: two(136),
    }
}

struct Copy {
    notes: ID3D12Resource,
    told: ID3D12Resource,
    at: u64,
}

unsafe impl Send for Copy {}

impl Copy {
    fn record(&self, list: &ID3D12GraphicsCommandList7) {
        record_global(list, COUNTED);
        unsafe { list.CopyBufferRegion(&self.told, self.at, &self.notes, 0, TOLD_BYTES) };
        record_global(list, GOES_ON);
    }
}

pub(super) fn ends(list: &HostList) -> Option<Told> {
    let pass = pass()?;
    let turn = pass.turn.fetch_add(1, Relaxed);
    let place = |turn: u64| turn % TOLD_TURNS * NOTES_BYTES;
    let before = turn.checked_sub(TOLD_AFTER).map(|former| {
        let at = unsafe { pass.read.add(place(former) as usize) }.cast::<u32>();
        told(&std::array::from_fn(|n| unsafe { at.add(n).read_volatile() }))
    });
    let copy = Copy { notes: pass.notes.clone(), told: pass.told.clone(), at: place(turn) };
    list.keep(&pass.told);
    list.keep(&pass.notes);
    list.list.call(move |list| copy.record(list));
    goes_on(list);
    before
}

fn goes_on(list: &HostList) {
    let next = Launch { program: Program::Next, words: [0; WORDS], reads: &[], writes: &[], raw: [0; 2], size: [1; 2] };
    _ = record(list, "layer: beer's reflections, what they tell", &[next]);
    KEEPS.store(false, Relaxed);
}

pub(super) fn forgets(list: &HostList) -> bool {
    let keeps = KEEPS.load(Relaxed);
    if keeps {
        goes_on(list);
    }
    keeps
}

#[cfg(test)]
mod tests;

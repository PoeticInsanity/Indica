// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::dlss::float_view;
use super::rr::depth_read;
use crate::diag::turns::Turns;
use crate::host::{compile, root_param_constants, root_param_descriptor, root_signature_from_params, transition};
use crate::memory::host_pools::{self, Pool};
use crate::presentation::between::{CameraStep, Lens, Sight, Way};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_EXACT_MOTION";
const DEPTH: &str = "COROQ_MIDDLE_IMAGE_OWN_DEPTH";
const SOURCE: &str = include_str!("middle_motion.hlsl");
const WORDS: usize = 30;
const READ: u32 = 2;
const VIEWS: u32 = READ + 2;
const SETS: u32 = 64;
const GROUP: u32 = 8;
const LEAST: f64 = 1.0 / 16.0;
const SAMPLED: [f64; 3] = [0.5, 0.02, 0.98];
const APART: [f64; 3] = [0.0, 1.0 / 30.0, 1.0 / 3.0];
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const COUNTED: usize = 3;

static TURNS: Turns = Turns::of(SWITCH);
static TOLD: Mutex<Told> = Mutex::new(Told::NONE);
static GIVEN: Mutex<Option<Given>> = Mutex::new(None);
static DEEP: Mutex<Option<Given>> = Mutex::new(None);
static MADE: AtomicBool = AtomicBool::new(false);
static KEPT: AtomicBool = AtomicBool::new(false);
static KEEPS: AtomicU32 = AtomicU32::new(0);
static AS_SCALED: AtomicBool = AtomicBool::new(false);
static PASS: OnceLock<Option<Pass>> = OnceLock::new();

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

fn on_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: its upscaler reads {} ({SWITCH}: on unless 0)",
            if on {
                "motion vectors whose part of the camera is worked out anew from the depth"
            } else {
                "the part of the title's motion vectors that leads to the image shown before it"
            }
        );
        on
    })
}

pub(crate) fn keeps_the_depth() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(DEPTH);
    *ON.get_or_init(|| {
        let on = std::env::var(DEPTH).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: what comes after it reads {} ({DEPTH}: off unless 1)",
            if on { "the depth it was drawn with" } else { "the depth of the title's image before it" }
        );
        on
    }) && TURNS.on()
}

struct Told {
    images: u32,
    most: f64,
    sum: f64,
}

impl Told {
    const NONE: Told = Told { images: 0, most: 0.0, sum: 0.0 };

    fn by(&mut self, pixels: f64) {
        (self.images, self.most, self.sum) = (self.images + 1, self.most.max(pixels), self.sum + pixels);
    }
}

pub(crate) fn taken() -> String {
    let Told { images, most, sum } = std::mem::replace(&mut *held(&TOLD), Told::NONE);
    let mean = sum / f64::from(images.max(1));
    let counted = PASS.get().and_then(Option::as_ref).map_or([0; COUNTED], |pass| pass.counts.since_the_last_time());
    let [stands, rides] = parts(counted);
    let kept = match KEEPS.swap(0, Relaxed) {
        0 => String::new(),
        kept => format!("; its own depth kept for what comes after it in {kept}"),
    };
    format!(
        "the way of its camera worked out anew for its upscaler in {images} of them, by {mean:.1} pixels, {most:.1} at most \
         (of the picture, where that camera moves it, {stands:.0} % moves as what stands still does, {rides:.0} % goes with the camera){kept}"
    )
}

fn parts([seen, stands, rides]: [u32; COUNTED]) -> [f64; 2] {
    [stands, rides].map(|part| 100.0 * f64::from(part) / f64::from(seen.max(1)))
}

pub(crate) fn begins() {
    [&MADE, &KEPT, &AS_SCALED].into_iter().for_each(|told| told.store(false, Relaxed));
}

pub(crate) fn leads_to_the_title() -> bool {
    MADE.load(Relaxed) || AS_SCALED.load(Relaxed)
}

pub(crate) fn of_this_image() -> Option<ID3D12Resource> {
    if !MADE.load(Relaxed) {
        return None;
    }
    held(&GIVEN).as_ref().map(|given| given.texture.clone())
}

pub(crate) fn depth_of_this_image() -> Option<ID3D12Resource> {
    if !KEPT.load(Relaxed) {
        return None;
    }
    held(&DEEP).as_ref().map(|deep| deep.texture.clone())
}

pub(super) struct Seen {
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
    render: [u32; 2],
    to_pixels: [f32; 2],
    inverted: bool,
}

unsafe impl Send for Seen {}

impl Seen {
    pub(super) fn of(inputs: [&ID3D12Resource; 2], render: [u32; 2], to_pixels: [f32; 2], inverted: bool) -> Option<Seen> {
        if !on() || render.contains(&0) || !to_pixels.iter().all(|scale| scale.is_normal()) {
            return None;
        }
        _ = pass();
        let [depth, vectors] = inputs.map(Clone::clone);
        Some(Seen { depth, vectors, render, to_pixels, inverted })
    }

    pub(super) fn exact(&self, list: &ID3D12GraphicsCommandList, share: f32, camera: &CameraStep) -> Option<ID3D12Resource> {
        let sight = camera.sight.as_ref().filter(|sight| TURNS.on() && (sight.lens.depth[1] > 0.0) == self.inverted)?;
        let ways = Ways::of(sight, self.render);
        let far = ways.far(sight.lens, self.render, share.into());
        if far.is_nan() || far < LEAST {
            AS_SCALED.store(far < LEAST, Relaxed);
            return None;
        }
        let (pass, depth) = (pass()?, depth_read(&self.depth, self.render)?);
        let (format, size) = float_view(&self.vectors)?;
        let given = given(&GIVEN, size, format)?;
        let deep = keeps_the_depth().then(|| kept(&self.depth)).flatten();
        let read = [(&self.depth, depth), (&self.vectors, format)];
        pass.records(list, read, [(Some(&given), format), (deep.as_ref(), DXGI_FORMAT_R32_FLOAT)], ways.words(self, share), self.render);
        MADE.store(true, Relaxed);
        KEPT.store(deep.is_some(), Relaxed);
        KEEPS.fetch_add(deep.is_some().into(), Relaxed);
        held(&TOLD).by(far);
        Some(given)
    }
}

pub(crate) type Rows = [[f64; 4]; 3];

struct Ways {
    to_title: Rows,
    to_former: Rows,
}

pub(crate) fn over_pixels(lens: &Lens, [width, height]: [u32; 2], way: &Way, onto: [f64; 2]) -> Rows {
    let [half_width, half_height] = [width, height].map(|side| 0.5 * f64::from(side));
    let Lens { scale: [wide, high], off: [right, up], depth: [offset, near] } = *lens;
    let seen = [
        [1.0 / (half_width * wide), 0.0, (right - 1.0) / wide, 0.0],
        [0.0, -1.0 / (half_height * high), (up + 1.0) / high, 0.0],
        [0.0, 0.0, -1.0, 0.0],
    ];
    let closeness = [0.0, 0.0, offset / near, 1.0 / near];
    let [x, y, back]: Rows =
        from_fn(|i| from_fn(|k| (0..3).map(|j| way.turned[i][j] * seen[j][k]).sum::<f64>() + way.moved[i] * closeness[k]));
    let own = |of: usize, k: usize| if of == k { 1.0 } else { 0.0 };
    [
        from_fn(|k| half_width * (onto[0] * x[k] - (1.0 - right) * back[k]) - own(0, k)),
        from_fn(|k| -half_height * (onto[1] * y[k] + (1.0 + up) * back[k]) - own(1, k)),
        from_fn(|k| -back[k] - own(2, k)),
    ]
}

fn exact(rows: &Rows, [x, y]: [f64; 2], depth: f64) -> [f64; 2] {
    let at = [x, y, 1.0, depth];
    let [right, down, deeper] = rows.map(|row| (0..4).map(|k| row[k] * at[k]).sum::<f64>());
    [right - x * deeper, down - y * deeper].map(|way| way / (1.0 + deeper).max(0.1))
}

impl Ways {
    fn of(sight: &Sight, render: [u32; 2]) -> Ways {
        Ways {
            to_title: over_pixels(&sight.lens, render, &sight.to_title, sight.title_scale),
            to_former: over_pixels(&sight.lens, render, &sight.to_former, sight.former_scale),
        }
    }

    fn far(&self, lens: Lens, render: [u32; 2], share: f64) -> f64 {
        let [width, height] = render.map(f64::from);
        let [offset, near] = lens.depth;
        let off = |x: f64, y: f64, closeness: f64| {
            let (at, depth) = ([x * width, y * height], near * closeness - offset);
            let [title, former] = [&self.to_title, &self.to_former].map(|rows| exact(rows, at, depth));
            (title[0] - share * former[0]).hypot(title[1] - share * former[1])
        };
        let all = SAMPLED.iter().flat_map(|&x| SAMPLED.iter().flat_map(move |&y| APART.iter().map(move |&closeness| (x, y, closeness))));
        all.map(|(x, y, closeness)| off(x, y, closeness)).fold(0.0, |most, off| if off > most || off.is_nan() { off } else { most })
    }

    fn words(&self, seen: &Seen, share: f32) -> [u32; WORDS] {
        let mut words = [0; WORDS];
        let rows = self.to_title.iter().chain(&self.to_former).flatten().map(|&cell| (cell as f32).to_bits());
        let rest = seen.render.into_iter().chain(seen.to_pixels.map(f32::to_bits)).chain([share.to_bits()]);
        words.iter_mut().zip(rows.chain(rest)).for_each(|(word, value)| *word = value);
        words
    }
}

struct Given {
    texture: ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
}

unsafe impl Send for Given {}

fn kept(depth: &ID3D12Resource) -> Option<ID3D12Resource> {
    let desc = crate::host::desc_of(depth);
    let fits = matches!(desc.Format, DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_FLOAT);
    fits.then(|| given(&DEEP, [desc.Width as u32, desc.Height], desc.Format)).flatten()
}

fn given(slot: &Mutex<Option<Given>>, size: [u32; 2], format: DXGI_FORMAT) -> Option<ID3D12Resource> {
    let mut given = held(slot);
    if given.as_ref().is_none_or(|given| (given.size, given.format) != (size, format)) {
        let texture = crate::presentation::framegen::dlssfg::texture(
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: size[0].into(),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            },
            REST,
        )?;
        given.replace(Given { texture, size, format }).into_iter().for_each(crate::host::retire);
    }
    given.as_ref().map(|given| given.texture.clone())
}

pub(super) fn clear() {
    [&GIVEN, &DEEP].into_iter().filter_map(|slot| held(slot).take()).for_each(crate::host::retire_aside);
}

struct Counts {
    made: ID3D12Resource,
    said: ID3D12Resource,
    last: Mutex<[u32; COUNTED]>,
}

impl Counts {
    fn on(device: &ID3D12Device) -> windows::core::Result<Counts> {
        let buffer = |kind, flags, state| {
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size_of::<[u32; COUNTED]>() as u64,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: flags,
                ..Default::default()
            };
            let mut made: Option<ID3D12Resource> = None;
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }?;
            made.inspect(|made| host_pools::committed(Pool::Sharpen, &heap, made)).ok_or_else(windows::core::Error::empty)
        };
        Ok(Counts {
            made: buffer(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON)?,
            said: buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?,
            last: Mutex::new([0; COUNTED]),
        })
    }

    fn since_the_last_time(&self) -> [u32; COUNTED] {
        let mut at = std::ptr::null_mut();
        if unsafe { self.said.Map(0, None, Some(&mut at)) }.is_err() {
            return [0; COUNTED];
        }
        let now = unsafe { at.cast::<[u32; COUNTED]>().read_volatile() };
        unsafe { self.said.Unmap(0, None) };
        let last = std::mem::replace(&mut *held(&self.last), now);
        from_fn(|n| now[n].wrapping_sub(last[n]))
    }

    fn say(&self, list: &ID3D12GraphicsCommandList) {
        let (counted, copied) = (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        unsafe {
            list.ResourceBarrier(&[transition(&self.made, counted, copied)]);
            list.CopyResource(&self.said, &self.made);
            list.ResourceBarrier(&[transition(&self.made, copied, counted)]);
        }
    }
}

struct Pass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    program: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    counts: Counts,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

fn pass() -> Option<&'static Pass> {
    static ASKED: AtomicBool = AtomicBool::new(false);
    fn make() {
        let made = crate::host::host().and_then(|host| {
            let refused = |e: &windows::core::Error| {
                tracing::warn!(target: "coroq_gpu::host", "the image in the middle: no exact motion for its upscaler ({e}) ({SWITCH})");
            };
            Pass::on(&host.device).inspect_err(refused).ok()
        });
        _ = PASS.set(made);
    }
    if !ASKED.swap(true, Relaxed) {
        let aside = || std::thread::Builder::new().name("coroq-middle-motion".into()).spawn(make);
        if cfg!(test) || aside().is_err() {
            make();
        }
    }
    PASS.get()?.as_ref()
}

fn table(register: D3D12_DESCRIPTOR_RANGE_TYPE, base: u32, count: u32, from: u32) -> D3D12_DESCRIPTOR_RANGE {
    D3D12_DESCRIPTOR_RANGE {
        RangeType: register,
        BaseShaderRegister: base,
        NumDescriptors: count,
        OffsetInDescriptorsFromTableStart: from,
        ..Default::default()
    }
}

impl Pass {
    fn on(device: &ID3D12Device) -> windows::core::Result<Pass> {
        let ranges = [
            table(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0, READ, 0),
            table(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 0, 1, READ),
            table(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 2, 1, READ + 1),
        ];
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
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 1),
        ];
        let root = root_signature_from_params(device, &parameters)?;
        let code = compile(SOURCE, s!("main"), s!("cs_5_1"))?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let (program, views): (ID3D12PipelineState, ID3D12DescriptorHeap) = unsafe {
            (
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })?,
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: SETS * VIEWS,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })?,
            )
        };
        host_pools::descriptor_heap(device, &views);
        let (cpu, gpu, step) = unsafe {
            (
                views.GetCPUDescriptorHandleForHeapStart().ptr,
                views.GetGPUDescriptorHandleForHeapStart().ptr,
                device.GetDescriptorHandleIncrementSize(kind),
            )
        };
        Ok(Pass { device: device.clone(), root, program, views, cpu, gpu, step, next: AtomicU32::new(0), counts: Counts::on(device)? })
    }

    fn records(
        &self,
        list: &ID3D12GraphicsCommandList,
        read: [(&ID3D12Resource, DXGI_FORMAT); READ as usize],
        written: [(Option<&ID3D12Resource>, DXGI_FORMAT); 2],
        mut words: [u32; WORDS],
        render: [u32; 2],
    ) {
        words[WORDS - 1] = written[1].0.is_some().into();
        let first = self.next.fetch_add(1, Relaxed) % SETS * VIEWS;
        let place = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + ((first + at) * self.step) as usize };
        unsafe {
            for (at, (texture, format)) in (0..).zip(read) {
                let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                self.device.CreateShaderResourceView(texture, Some(&view), place(at));
            }
            for (at, (texture, format)) in (READ..).zip(written) {
                let view =
                    D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D, ..Default::default() };
                self.device.CreateUnorderedAccessView(texture, None::<&ID3D12Resource>, Some(&view), place(at));
            }
            let turned = |from, to| written.iter().filter_map(|(texture, _)| Some(transition((*texture)?, from, to))).collect::<Vec<_>>();
            list.ResourceBarrier(&turned(REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.program);
            list.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.gpu + u64::from(first * self.step) });
            list.SetComputeRootUnorderedAccessView(2, self.counts.made.GetGPUVirtualAddress());
            list.Dispatch(render[0].div_ceil(GROUP), render[1].div_ceil(GROUP), 1);
            list.ResourceBarrier(&turned(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST));
        }
        self.counts.say(list);
    }
}

#[cfg(test)]
pub(crate) mod tests;

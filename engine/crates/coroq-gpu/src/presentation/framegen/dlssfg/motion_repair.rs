// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port for frame-generation detail views (source
// stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Result, s};

use super::camera::View;
use super::{Generator, INPUT_REST, InputCopies, Inputs, held};
use crate::diag::turns::Turns;
use crate::host::{Host, HostList, compile, root_param_constants, root_signature_from_params, transition};

const SOURCE: &str = include_str!("motion_repair.hlsl");
const GRID: [u32; 2] = [32, 18];
const CANDIDATES: u32 = 512;
pub(super) const CONSTANTS: u32 = 48;
const SLOTS: u32 = 6;
const COUNTED: usize = 4;
const COUNTS_BYTES: u64 = 4 * COUNTED as u64;
const COUNTS_TOLD_EVERY: u32 = 30;

pub(super) const DIRECT_SWITCH: &str = "COROQ_FG_DIRECT_REPAIR";

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FG_MOTION_REPAIR").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation through Streamline: {} (COROQ_FG_MOTION_REPAIR)",
            if on {
                "the motion vectors of a camera turn repaired before they are tagged, camera cuts and unrepaired fast \
                 turns start the history anew"
            } else {
                "the title's motion vectors tagged as they are"
            }
        );
        on
    })
}

pub(super) fn direct_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(DIRECT_SWITCH).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "DLSS frame generation (NGX): {} ({DIRECT_SWITCH}: off unless 1)",
            if on {
                "the motion vectors corrected before it reads them, as through Streamline: one that is no number, or longer \
                 than twice the picture, becomes the camera's own, and those of a camera turn are repaired"
            } else {
                "the title's motion vectors given as they are"
            }
        );
        on
    })
}

pub(super) fn direct() -> bool {
    static TURNS: Turns = Turns::of(DIRECT_SWITCH);
    direct_on() && TURNS.on()
}

pub(super) fn wanted() -> bool {
    if crate::presentation::framegen::streamline::generates() {
        return on();
    }
    super::generated_each() != 0 && super::chosen() == Generator::Dlss && direct_on()
}

pub(super) struct Constants(pub(super) [u32; CONSTANTS as usize]);

impl Constants {
    pub(super) fn new(now: View, before: View, size: [u32; 2], scale: [f32; 2]) -> Self {
        let turn: [[f64; 3]; 3] = std::array::from_fn(|i| {
            std::array::from_fn(|j| (0..3).map(|k| before.to_world[k][i] * now.to_world[k][j]).sum())
        });
        let angle = ((turn[0][0] + turn[1][1] + turn[2][2] - 1.0) * 0.5).clamp(-1.0, 1.0).acos();
        let axis = [turn[2][1] - turn[1][2], turn[0][2] - turn[2][0], turn[1][0] - turn[0][1]];
        let length = axis.iter().map(|n| n * n).sum::<f64>().sqrt();
        let axis = if length > 1e-12 { axis.map(|n| n / length) } else { [0.0, 0.0, 1.0] };
        let row = |r: [f64; 4]| r.map(|n| n as f32);
        let values = [
            [size[0] as f32, size[1] as f32, scale[0], scale[1]],
            row([now.to_clip[0][0], now.to_clip[1][1], before.to_clip[0][0], before.to_clip[1][1]]),
            row([now.to_clip[2][2], now.to_clip[3][2], angle, 0.0]),
            row(now.to_world[0]),
            row(now.to_world[1]),
            row(now.to_world[2]),
            row(before.to_world[0]),
            row(before.to_world[1]),
            row(before.to_world[2]),
            row(std::array::from_fn(|i| now.to_world[3][i] - before.to_world[3][i])),
            row([axis[0], axis[1], axis[2], 0.0]),
        ];
        let mut words = [0; CONSTANTS as usize];
        for (word, value) in words.iter_mut().zip(values.into_iter().flatten()) {
            *word = value.to_bits();
        }
        words[44..].copy_from_slice(&[GRID[0], GRID[1], CANDIDATES, 0]);
        Self(words)
    }
}

struct Pipelines {
    root: ID3D12RootSignature,
    stages: [ID3D12PipelineState; 3],
}

impl Pipelines {
    fn new(device: &ID3D12Device) -> Result<Self> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV, NumDescriptors: 4, ..Default::default() },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 2,
                OffsetInDescriptorsFromTableStart: 4,
                ..Default::default()
            },
        ];
        let root = root_signature_from_params(
            device,
            &[
                root_param_constants(0, CONSTANTS),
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
            ],
        )?;
        let stage = |pass: u32| -> Result<ID3D12PipelineState> {
            let code = compile(&format!("#define PASS {pass}\n{SOURCE}"), s!("main"), s!("cs_5_1"))?;
            unsafe {
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
            }
        };
        Ok(Self { stages: [stage(0)?, stage(1)?, stage(2)?], root })
    }
}

static PIPELINES: OnceLock<Option<Pipelines>> = OnceLock::new();

pub(super) fn warm() {
    static WARM: Once = Once::new();
    WARM.call_once(|| {
        let spawned = std::thread::Builder::new().name("coroq-fg-repair".into()).spawn(|| {
            if let Some(host) = crate::host::host() {
                build(host);
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "frame generation: the motion-vector repair's pipelines are made in place");
            if let Some(host) = crate::host::host() {
                build(host);
            }
        }
    });
}

pub(super) fn build(host: &Host) -> bool {
    PIPELINES
        .get_or_init(|| {
            let start = std::time::Instant::now();
            let made = Pipelines::new(&host.device)
                .map_err(|error| {
                    tracing::warn!(%error, "frame generation: the motion-vector repair's pipelines could not be made");
                })
                .ok();
            tracing::info!(
                target: "coroq_gpu::host",
                made = made.is_some(),
                us = start.elapsed().as_micros() as u64,
                "frame generation: the motion-vector repair's pipelines"
            );
            made
        })
        .is_some()
}

fn ready() -> Option<&'static Pipelines> {
    PIPELINES.get()?.as_ref()
}

static CORRECTED: [AtomicU64; COUNTED] = [const { AtomicU64::new(0) }; COUNTED];

struct Counts {
    made: ID3D12Resource,
    said: ID3D12Resource,
    seen: Mutex<(u32, [u32; COUNTED])>,
}

impl Counts {
    fn new(device: &ID3D12Device) -> Option<Self> {
        let buffer = |kind, flags, state| {
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: COUNTS_BYTES,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: flags,
                ..Default::default()
            };
            let mut made: Option<ID3D12Resource> = None;
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.ok()?;
            made.inspect(|b| crate::memory::host_pools::committed(crate::memory::host_pools::Pool::FrameGen, &heap, b))
        };
        Some(Self {
            made: buffer(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON)?,
            said: buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?,
            seen: Mutex::new((0, [0; COUNTED])),
        })
    }

    fn last_told(&self) -> Option<[u32; COUNTED]> {
        let mut data = std::ptr::null_mut();
        unsafe {
            self.said.Map(0, None, Some(&mut data)).ok()?;
            let told = data.cast::<[u32; COUNTED]>().read_volatile();
            self.said.Unmap(0, None);
            Some(told)
        }
    }

    fn record(&self, cmd: &ID3D12GraphicsCommandList) {
        let mut seen = held(&self.seen);
        let due = seen.0.is_multiple_of(COUNTS_TOLD_EVERY);
        seen.0 = seen.0.wrapping_add(1);
        if !due {
            return;
        }
        if let Some(told) = self.last_told() {
            for (total, (now, before)) in CORRECTED.iter().zip(told.into_iter().zip(seen.1)) {
                total.fetch_add(now.wrapping_sub(before).into(), Relaxed);
            }
            seen.1 = told;
        }
        let (written, read) = (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        unsafe {
            cmd.ResourceBarrier(&[transition(&self.made, written, read)]);
            cmd.CopyResource(&self.said, &self.made);
            cmd.ResourceBarrier(&[transition(&self.made, read, written)]);
        }
    }
}

pub(super) fn line() {
    let [images, no_number, too_long, turned] = CORRECTED.each_ref().map(|n| n.swap(0, Relaxed));
    if images == 0 {
        return;
    }
    let each = |n: u64| format!("{:.1}", n as f64 / images as f64);
    tracing::info!(
        target: "coroq_gpu::host",
        images,
        no_number = each(no_number),
        too_long = each(too_long),
        turned = each(turned),
        "frame generation: the title's motion vectors corrected in each image, on average since the last line: those that are \
         no number, those longer than twice the picture, and those of a camera turn"
    );
}

pub(super) struct Scratch {
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
    work: [ID3D12Resource; 3],
    counts: Counts,
    views: ID3D12DescriptorHeap,
    step: u32,
}

pub(super) fn can_view(device: &ID3D12Device, format: DXGI_FORMAT, write: bool) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: format, ..Default::default() };
    unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&raw mut support).cast(),
            std::mem::size_of_val(&support) as u32,
        )
    }
    .is_ok()
        && support.Support1.contains(D3D12_FORMAT_SUPPORT1_TEXTURE2D | D3D12_FORMAT_SUPPORT1_SHADER_LOAD)
        && (!write || support.Support2.contains(D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE))
}

pub(super) fn depth_view(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_R16_UNORM => DXGI_FORMAT_R16_UNORM,
        DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_R24_UNORM_X8_TYPELESS => DXGI_FORMAT_R24_UNORM_X8_TYPELESS,
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_R32_FLOAT => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS => DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
        _ => return None,
    })
}

pub(super) fn vectors_view(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R16G16_FLOAT | DXGI_FORMAT_R32G32_FLOAT => format,
        DXGI_FORMAT_R16G16_TYPELESS => DXGI_FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R32G32_TYPELESS => DXGI_FORMAT_R32G32_FLOAT,
        _ => return None,
    })
}

impl Scratch {
    fn new(host: &Host, depth: &ID3D12Resource, vectors: &ID3D12Resource) -> Option<Self> {
        let (depth_desc, vector_desc) = unsafe { (depth.GetDesc(), vectors.GetDesc()) };
        let readable = |desc: D3D12_RESOURCE_DESC| {
            desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
                && desc.DepthOrArraySize == 1
                && desc.SampleDesc.Count == 1
                && !desc.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
        };
        if !readable(depth_desc) || !readable(vector_desc) {
            return None;
        }
        let depth_format = depth_view(depth_desc.Format)?;
        let vector_format = vectors_view(vector_desc.Format)?;
        let device = &host.device;
        if !can_view(device, depth_format, false) || !can_view(device, vector_format, true) {
            return None;
        }
        let texture = |width, height, format| {
            super::texture(
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: width,
                    Height: height,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                    ..Default::default()
                },
                INPUT_REST,
            )
        };
        let work = [
            texture(CANDIDATES.into(), 1, DXGI_FORMAT_R32_FLOAT)?,
            texture(1, 1, DXGI_FORMAT_R32G32B32A32_FLOAT)?,
            texture(vector_desc.Width, vector_desc.Height, vector_format)?,
        ];
        let counts = Counts::new(device)?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        unsafe {
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: 3 * SLOTS,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .ok()?;
            crate::memory::host_pools::descriptor_heap(device, &views);
            let start = views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(kind);
            for (pass, (write, write_format)) in work
                .iter()
                .zip([DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT, vector_format])
                .enumerate()
            {
                let handle = |slot: usize| D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: start + (pass * SLOTS as usize + slot) * step as usize,
                };
                let reads = [
                    (Some(depth), depth_format),
                    (Some(vectors), vector_format),
                    ((pass == 1).then_some(&work[0]), DXGI_FORMAT_R32_FLOAT),
                    ((pass == 2).then_some(&work[1]), DXGI_FORMAT_R32G32B32A32_FLOAT),
                ];
                for (slot, (resource, format)) in reads.into_iter().enumerate() {
                    let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                        Format: format,
                        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                            Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
                        },
                    };
                    device.CreateShaderResourceView(resource, Some(&view), handle(slot));
                }
                let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: write_format,
                    ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV::default() },
                };
                device.CreateUnorderedAccessView(write, None::<&ID3D12Resource>, Some(&view), handle(4));
                let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: DXGI_FORMAT_R32_TYPELESS,
                    ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Buffer: D3D12_BUFFER_UAV {
                            NumElements: COUNTED as u32,
                            Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                            ..Default::default()
                        },
                    },
                };
                device.CreateUnorderedAccessView(&counts.made, None::<&ID3D12Resource>, Some(&view), handle(5));
            }
            Some(Self { depth: depth.clone(), vectors: vectors.clone(), work, counts, views, step })
        }
    }

    fn record(&self, cmd: &ID3D12GraphicsCommandList, pipelines: &Pipelines, constants: &Constants, size: [u32; 2]) {
        let groups = [[CANDIDATES / 64, 1], [1, 1], [size[0].div_ceil(8), size[1].div_ceil(8)]];
        unsafe {
            cmd.SetDescriptorHeaps(&[Some(self.views.clone())]);
            cmd.SetComputeRootSignature(&pipelines.root);
            cmd.SetComputeRoot32BitConstants(0, CONSTANTS, constants.0.as_ptr().cast(), 0);
            let start = self.views.GetGPUDescriptorHandleForHeapStart().ptr;
            for (pass, ((pipeline, output), [x, y])) in pipelines.stages.iter().zip(&self.work).zip(groups).enumerate() {
                cmd.SetPipelineState(pipeline);
                cmd.SetComputeRootDescriptorTable(
                    1,
                    D3D12_GPU_DESCRIPTOR_HANDLE { ptr: start + pass as u64 * u64::from(SLOTS * self.step) },
                );
                cmd.ResourceBarrier(&[transition(output, INPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
                cmd.Dispatch(x, y, 1);
                cmd.ResourceBarrier(&[transition(output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, INPUT_REST)]);
            }
        }
        self.counts.record(cmd);
    }

    fn kept_by(&self, list: &HostList) {
        list.keep(&self.views);
        for resource in [&self.depth, &self.vectors, &self.counts.made, &self.counts.said].into_iter().chain(&self.work) {
            list.keep(resource);
        }
    }
}

pub(super) fn scratch_for(wanted: bool, depth: &ID3D12Resource, vectors: &ID3D12Resource) -> OnceLock<Option<Scratch>> {
    let slot = OnceLock::new();
    if wanted
        && ready().is_some()
        && let Some(host) = crate::host::host()
    {
        let _ = slot.set(made(host, depth, vectors));
    }
    slot
}

fn made(host: &Host, depth: &ID3D12Resource, vectors: &ID3D12Resource) -> Option<Scratch> {
    let scratch = Scratch::new(host, depth, vectors);
    if scratch.is_none() {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            let (d, v) = unsafe { (depth.GetDesc(), vectors.GetDesc()) };
            tracing::warn!(
                depth_format = d.Format.0,
                vectors_format = v.Format.0,
                "frame generation: no motion-vector repair for these input textures; fast turns start the history anew \
                 (said once)"
            );
        }
    }
    scratch
}

fn scratch(copies: &InputCopies) -> Option<&Scratch> {
    if let Some(made) = copies.repair.get() {
        return made.as_ref();
    }
    let host = crate::host::host()?;
    copies.repair.get_or_init(|| made(host, &copies.depth, &copies.vectors)).as_ref()
}

fn asked(inputs: &Inputs, now: View, before: View) -> Option<(&Scratch, &'static Pipelines, Constants)> {
    let size = inputs.render;
    if size != inputs.vectors_size || size.into_iter().any(|n| n < 64) || inputs.vectors_jittered {
        return None;
    }
    let Some(pipelines) = ready() else {
        warm();
        return None;
    };
    let scale = inputs.vectors_scale.map(|scale| if scale == 0.0 { 1.0 } else { scale });
    Some((scratch(&inputs.copies)?, pipelines, Constants::new(now, before, size, scale)))
}

fn first_run(first: &Once, route: &str, inputs: &Inputs) {
    first.call_once(|| {
        tracing::info!(
            target: "coroq_gpu::host",
            size = ?inputs.render,
            scale = ?inputs.vectors_scale,
            "frame generation {route}: the motion-vector repair runs"
        )
    });
}

pub(super) fn record(list: &HostList, inputs: &Inputs, now: View, before: View) -> Option<ID3D12Resource> {
    let (scratch, pipelines, constants) = asked(inputs, now, before)?;
    {
        let _native = list.list.native_section();
        scratch.record(&list.list, pipelines, &constants, inputs.render);
    }
    scratch.kept_by(list);
    static FIRST: Once = Once::new();
    first_run(&FIRST, "through Streamline", inputs);
    Some(scratch.work[2].clone())
}

pub(super) fn record_direct(
    list: &ID3D12GraphicsCommandList,
    inputs: &Inputs,
    now: View,
    before: View,
) -> Option<ID3D12Resource> {
    let (scratch, pipelines, constants) = asked(inputs, now, before)?;
    scratch.record(list, pipelines, &constants, inputs.render);
    static FIRST: Once = Once::new();
    first_run(&FIRST, "(NGX)", inputs);
    Some(scratch.work[2].clone())
}

#[cfg(test)]
pub(super) mod tests;

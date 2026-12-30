// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Result, s};

use super::motion_repair::{can_view, depth_view, vectors_view};
use super::{INPUT_REST, held};
use crate::diag::turns::Turns;
use crate::host::{Host, compile, root_param_constants, root_signature_from_params, transition};

const SOURCE: &str = include_str!("edge_light.hlsl");
const SWITCH: &str = "COROQ_FSR_FG_EDGE_LIGHT";
const CONSTANTS: u32 = 10;
const VIEWS: usize = 9;
const READ: u32 = 5;
const WRITTEN: u32 = 4;
const SETS: usize = 16;
const LEAD: f32 = 10.0;
const CELLS_DOWN: u32 = 174;

static CORRECTED: AtomicU64 = AtomicU64::new(0);
static PIPELINES: OnceLock<Option<Pipelines>> = OnceLock::new();

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "FSR frame generation: {} ({SWITCH}: off unless 1)",
            if on {
                "near the edges, where only one of the two images still has the ground, the picture goes to that one little by \
                 little, so that no line cuts a shadow that goes with the car"
            } else {
                "the edges of the generated image left as they come"
            }
        );
        on
    }) && TURNS.on()
}

struct Pipelines {
    root: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    light: ID3D12PipelineState,
    edges: ID3D12PipelineState,
}

impl Pipelines {
    fn new(device: &ID3D12Device) -> Result<Self> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV, NumDescriptors: READ, ..Default::default() },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: WRITTEN,
                OffsetInDescriptorsFromTableStart: READ,
                ..Default::default()
            },
        ];
        let table = D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: ranges.len() as u32, pDescriptorRanges: ranges.as_ptr() };
        let root = root_signature_from_params(
            device,
            &[
                root_param_constants(0, CONSTANTS),
                D3D12_ROOT_PARAMETER {
                    ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                    Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: table },
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
                },
            ],
        )?;
        let pass = |pass: u32| -> Result<ID3D12PipelineState> {
            let code = compile(&format!("#define PASS {pass}\n{SOURCE}"), s!("main"), s!("cs_5_1"))?;
            unsafe {
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
            }
        };
        Ok(Self { keep: pass(0)?, light: pass(1)?, edges: pass(2)?, root })
    }
}

fn build(host: &Host) -> Option<&'static Pipelines> {
    PIPELINES
        .get_or_init(|| {
            Pipelines::new(&host.device)
                .map_err(|error| tracing::warn!(%error, "FSR frame generation: the passes for the edges of the image could not be made"))
                .ok()
        })
        .as_ref()
}

fn warm() {
    static WARM: Once = Once::new();
    WARM.call_once(|| {
        let made = || {
            if let Some(host) = crate::host::host() {
                build(host);
            }
        };
        if std::thread::Builder::new().name("coroq-fg-edges".into()).spawn(made).is_err() {
            made();
        }
    });
}

pub(in crate::presentation::framegen) struct Given<'a> {
    pub(in crate::presentation::framegen) scene: &'a ID3D12Resource,
    pub(in crate::presentation::framegen) shown: Option<&'a ID3D12Resource>,
    pub(in crate::presentation::framegen) depth: &'a ID3D12Resource,
    pub(in crate::presentation::framegen) vectors: &'a ID3D12Resource,
    pub(in crate::presentation::framegen) output: &'a ID3D12Resource,
    pub(in crate::presentation::framegen) size: [u32; 2],
    pub(in crate::presentation::framegen) render: [u32; 2],
    pub(in crate::presentation::framegen) scale: [f32; 2],
    pub(in crate::presentation::framegen) number: u64,
    pub(in crate::presentation::framegen) reset: bool,
}

struct Made {
    prior: ID3D12Resource,
    was: ID3D12Resource,
    light: ID3D12Resource,
    views: ID3D12DescriptorHeap,
    step: usize,
    last: Option<u64>,
}

#[derive(Default)]
pub(in crate::presentation::framegen) struct Edges(Mutex<Option<Option<Made>>>);

pub(super) fn follows(last: Option<u64>, number: u64, reset: bool) -> bool {
    !reset && last.is_some_and(|last| last.wrapping_add(1) == number)
}

pub(super) fn kept_as(scene: DXGI_FORMAT) -> DXGI_FORMAT {
    if scene == DXGI_FORMAT_R16G16B16A16_FLOAT { scene } else { DXGI_FORMAT_R10G10B10A2_UNORM }
}

pub(super) fn format_of(texture: &ID3D12Resource) -> DXGI_FORMAT {
    unsafe { texture.GetDesc() }.Format
}

pub(super) fn reads_and_writes(device: &ID3D12Device, format: DXGI_FORMAT) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: format, ..Default::default() };
    let told = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut support).cast(), std::mem::size_of_val(&support) as u32)
    };
    told.is_ok() && support.Support2.contains(D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD | D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE)
}

impl Made {
    fn new(host: &Host, given: &Given) -> Option<Self> {
        let device = &host.device;
        let read = [Some(given.scene), given.shown].into_iter().flatten().all(|picture| can_view(device, format_of(picture), false));
        let guides = [depth_view(format_of(given.depth)), vectors_view(format_of(given.vectors))];
        let guides = guides.into_iter().all(|format| format.is_some_and(|format| can_view(device, format, false)));
        if !read || !guides || !reads_and_writes(device, format_of(given.output)) {
            return None;
        }
        let prior = super::texture(
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(given.size[0]),
                Height: given.size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: kept_as(format_of(given.scene)),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            },
            INPUT_REST,
        )?;
        let was = super::texture(
            &D3D12_RESOURCE_DESC {
                Width: u64::from(given.render[0]),
                Height: given.render[1],
                Format: DXGI_FORMAT_R32_FLOAT,
                ..unsafe { prior.GetDesc() }
            },
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )?;
        let light = super::texture(
            &D3D12_RESOURCE_DESC {
                Width: u64::from(cells(given.size)[0]),
                Height: cells(given.size)[1],
                DepthOrArraySize: 2,
                Format: DXGI_FORMAT_R32_FLOAT,
                ..unsafe { prior.GetDesc() }
            },
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let views: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: (VIEWS * SETS) as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .ok()?;
        crate::memory::host_pools::descriptor_heap(device, &views);
        let step = unsafe { device.GetDescriptorHandleIncrementSize(kind) } as usize;
        Some(Self { prior, was, light, views, step, last: None })
    }

    fn set(&self, device: &ID3D12Device, given: &Given) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        let first = (given.number % SETS as u64) as usize * VIEWS * self.step;
        let read = [
            (given.scene, format_of(given.scene)),
            (given.shown.unwrap_or(given.scene), format_of(given.shown.unwrap_or(given.scene))),
            (given.vectors, vectors_view(format_of(given.vectors)).unwrap_or_default()),
            (&self.prior, format_of(&self.prior)),
            (given.depth, depth_view(format_of(given.depth)).unwrap_or_default()),
        ];
        unsafe {
            let start = self.views.GetCPUDescriptorHandleForHeapStart().ptr + first;
            let handle = |slot: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + slot * self.step };
            for (slot, (resource, format)) in read.into_iter().enumerate() {
                let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                device.CreateShaderResourceView(resource, Some(&view), handle(slot));
            }
            for (slot, written) in [&self.prior, given.output, &self.light, &self.was].into_iter().enumerate() {
                device.CreateUnorderedAccessView(written, None::<&ID3D12Resource>, None, handle(READ as usize + slot));
            }
            D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.views.GetGPUDescriptorHandleForHeapStart().ptr + first as u64 }
        }
    }

    fn record(&mut self, host: &Host, list: &ID3D12GraphicsCommandList, given: &Given, pipelines: &Pipelines) -> bool {
        let table = self.set(&host.device, given);
        let follows = follows(self.last.replace(given.number), given.number, given.reset);
        let words = constants(given);
        let [across, down] = given.size.map(|side| side.div_ceil(8));
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&pipelines.root);
            list.SetComputeRoot32BitConstants(0, CONSTANTS, words.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, table);
            let written = [D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }];
            let [cells_across, cells_down] = cells(given.size).map(|side| side.div_ceil(8));
            list.ResourceBarrier(&written);
            list.SetPipelineState(&pipelines.light);
            list.Dispatch(cells_across, cells_down, 1);
            if follows {
                list.SetPipelineState(&pipelines.edges);
                list.ResourceBarrier(&written);
                list.Dispatch(across, down, 1);
            }
            list.SetPipelineState(&pipelines.keep);
            list.ResourceBarrier(&written);
            list.ResourceBarrier(&[transition(&self.prior, INPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            let [across, down] = [0, 1].map(|side| given.size[side].max(given.render[side]).div_ceil(8));
            list.Dispatch(across, down, 1);
            list.ResourceBarrier(&[transition(&self.prior, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, INPUT_REST)]);
        }
        follows
    }
}

fn cell(height: u32) -> u32 {
    ((height + CELLS_DOWN / 2) / CELLS_DOWN).max(1)
}

fn cells(size: [u32; 2]) -> [u32; 2] {
    size.map(|side| side.div_ceil(cell(size[1])))
}

fn constants(given: &Given) -> [u32; CONSTANTS as usize] {
    let two = |of: [u32; 2]| of.map(|n| (n as f32).to_bits());
    let ([w, h], [rw, rh]) = (two(given.size), two(given.render));
    let [sx, sy] = given.scale.map(|scale| if scale == 0.0 { 1.0f32 } else { scale }.to_bits());
    let lead = (given.size[1] as f32 / LEAD).to_bits();
    [w, h, rw, rh, sx, sy, lead, u32::from(given.shown.is_some()), (given.number % 2) as u32, cell(given.size[1])]
}

impl Edges {
    fn record_with(&self, list: &ID3D12GraphicsCommandList, given: &Given, pipelines: &Pipelines) -> bool {
        if unsafe { list.GetType() } != D3D12_COMMAND_LIST_TYPE_DIRECT {
            return false;
        }
        let Some(host) = crate::host::host() else { return false };
        let mut slot = held(&self.0);
        let made = slot.get_or_insert_with(|| {
            let made = Made::new(host, given);
            static SAID: AtomicBool = AtomicBool::new(false);
            if made.is_none() && !SAID.swap(true, Relaxed) {
                tracing::warn!("FSR frame generation: the edges of these pictures are left as they come (said once)");
            }
            made
        });
        made.as_mut().is_some_and(|made| made.record(host, list, given, pipelines))
    }

    pub(in crate::presentation::framegen) fn record(&self, list: &ID3D12GraphicsCommandList, given: &Given) {
        if !on() {
            return;
        }
        let Some(pipelines) = PIPELINES.get() else { return warm() };
        if pipelines.as_ref().is_some_and(|pipelines| self.record_with(list, given, pipelines)) {
            CORRECTED.fetch_add(1, Relaxed);
        }
    }
}

pub(super) fn line() {
    let images = CORRECTED.swap(0, Relaxed);
    if images > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            images,
            "FSR frame generation: generated images whose edges were joined to the ground one image alone has, since the last line"
        );
    }
}

#[cfg(test)]
pub(in crate::presentation::framegen) mod tests;

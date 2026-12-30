// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Result, s};

use super::edge_light::{Given, follows, format_of, kept_as, reads_and_writes};
use super::motion_repair::{can_view, vectors_view};
use super::{INPUT_REST, held};
use crate::diag::turns::Turns;
use crate::host::{Host, compile, root_param_constants, root_signature_from_params, transition};

const SOURCE: &str = include_str!("still_light.hlsl");
const SWITCH: &str = "COROQ_FSR_FG_STILL_LIGHT";
const CONSTANTS: u32 = 11;
const VIEWS: usize = 8;
const READ: u32 = 4;
const WRITTEN: u32 = 4;
const SETS: usize = 16;
const CELLS_DOWN: u32 = 360;
const MAPS: u32 = 3;
const LIGHT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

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
                "what keeps its place on the screen from image to image while the ground goes by, such as the shadow of the \
                 player's car, stays where both images have it"
            } else {
                "the shadow of the player's car goes with the ground, as it comes"
            }
        );
        on
    }) && TURNS.on()
}

struct Pipelines {
    root: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    lights: [ID3D12PipelineState; 2],
    stays: [ID3D12PipelineState; 4],
    puts: ID3D12PipelineState,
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
        Ok(Self { keep: pass(0)?, lights: [pass(1)?, pass(2)?], stays: [pass(3)?, pass(4)?, pass(5)?, pass(6)?], puts: pass(7)?, root })
    }
}

fn build(host: &Host) -> Option<&'static Pipelines> {
    PIPELINES
        .get_or_init(|| {
            Pipelines::new(&host.device)
                .map_err(|error| tracing::warn!(%error, "FSR frame generation: the passes for the light that stays could not be made"))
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
        if std::thread::Builder::new().name("coroq-fg-light".into()).spawn(made).is_err() {
            made();
        }
    });
}

struct Made {
    prior: ID3D12Resource,
    light: ID3D12Resource,
    map: ID3D12Resource,
    views: ID3D12DescriptorHeap,
    step: usize,
    last: Option<u64>,
    maps: u32,
}

#[derive(Default)]
pub(in crate::presentation::framegen) struct StillLight(Mutex<Option<Option<Made>>>);

impl Made {
    fn new(host: &Host, given: &Given) -> Option<Self> {
        let device = &host.device;
        let read = [Some(given.scene), given.shown].into_iter().flatten().all(|picture| can_view(device, format_of(picture), false));
        let vectors = vectors_view(format_of(given.vectors)).is_some_and(|format| can_view(device, format, false));
        if !read || !vectors || ![format_of(given.output), LIGHT].into_iter().all(|format| reads_and_writes(device, format)) {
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
        let small = |format: DXGI_FORMAT, layers: u16| {
            super::texture(
                &D3D12_RESOURCE_DESC {
                    Width: u64::from(cells(given.size)[0]),
                    Height: cells(given.size)[1],
                    DepthOrArraySize: layers,
                    Format: format,
                    ..unsafe { prior.GetDesc() }
                },
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )
        };
        let (light, map) = (small(LIGHT, 3)?, small(DXGI_FORMAT_R32_FLOAT, 4 + MAPS as u16)?);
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
        Some(Self { prior, light, map, views, step, last: None, maps: 0 })
    }

    fn set(&self, device: &ID3D12Device, given: &Given) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        let first = (given.number % SETS as u64) as usize * VIEWS * self.step;
        let read = [
            (given.scene, format_of(given.scene)),
            (given.shown.unwrap_or(given.scene), format_of(given.shown.unwrap_or(given.scene))),
            (given.vectors, vectors_view(format_of(given.vectors)).unwrap_or_default()),
            (&self.prior, format_of(&self.prior)),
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
            for (slot, written) in [&self.prior, given.output, &self.light, &self.map].into_iter().enumerate() {
                device.CreateUnorderedAccessView(written, None::<&ID3D12Resource>, None, handle(READ as usize + slot));
            }
            D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.views.GetGPUDescriptorHandleForHeapStart().ptr + first as u64 }
        }
    }

    fn record(&mut self, host: &Host, list: &ID3D12GraphicsCommandList, given: &Given, pipelines: &Pipelines) -> bool {
        let table = self.set(&host.device, given);
        let follows = follows(self.last.replace(given.number), given.number, given.reset);
        self.maps = if follows { (self.maps + 1).min(MAPS) } else { 0 };
        let lasts = self.maps == MAPS;
        let words = constants(given);
        let [across, down] = given.size.map(|side| side.div_ceil(8));
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&pipelines.root);
            list.SetComputeRoot32BitConstants(0, CONSTANTS, words.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, table);
            let written = [D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }];
            let [cells_across, cells_down] = cells(given.size).map(|side| side.div_ceil(8));
            for small in pipelines.lights.iter().chain(pipelines.stays.iter().filter(|_| follows)) {
                list.ResourceBarrier(&written);
                list.SetPipelineState(small);
                list.Dispatch(cells_across, cells_down, 1);
            }
            list.ResourceBarrier(&written);
            if lasts {
                list.SetPipelineState(&pipelines.puts);
                list.Dispatch(across, down, 1);
                list.ResourceBarrier(&written);
            }
            list.SetPipelineState(&pipelines.keep);
            list.ResourceBarrier(&[transition(&self.prior, INPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            list.Dispatch(across, down, 1);
            list.ResourceBarrier(&[transition(&self.prior, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, INPUT_REST)]);
        }
        lasts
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
    let linear = u32::from(format_of(given.scene) == DXGI_FORMAT_R16G16B16A16_FLOAT);
    let [now, turn] = [2, u64::from(MAPS)].map(|of| (given.number % of) as u32);
    [w, h, rw, rh, sx, sy, u32::from(given.shown.is_some()), now, cell(given.size[1]), linear, turn]
}

impl StillLight {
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
                tracing::warn!("FSR frame generation: what stays on the screen is left as it comes in these pictures (said once)");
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
            "FSR frame generation: generated images where what stays on the screen was looked for, since the last line"
        );
    }
}

#[cfg(test)]
pub(in crate::presentation::framegen) mod tests;

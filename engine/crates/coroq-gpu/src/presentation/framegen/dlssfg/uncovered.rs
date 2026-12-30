// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Result, s};

use super::depth_before::Of;
use super::edge_light::{follows, format_of, reads_and_writes};
use super::motion_repair::{self, can_view, depth_view, vectors_view};
use super::{INPUT_REST, held};
use crate::diag::turns::Turns;
use crate::host::{Host, compile, root_param_constants, root_signature_from_params};

const SOURCE: &str = include_str!("uncovered.hlsl");
const SWITCH: &str = "COROQ_FSR_FG_UNCOVERED";
const OF_THE_CAMERAS: usize = motion_repair::CONSTANTS as usize;
const CONSTANTS: usize = OF_THE_CAMERAS + 4;
const READ: u32 = 4;
const WRITTEN: u32 = 2;
const VIEWS: usize = (READ + WRITTEN) as usize;
const SETS: usize = 16;
const ROWS_OF_A_STEP: f32 = 720.0;

static MENDED: AtomicU64 = AtomicU64::new(0);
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
                "ground that something hid in the image before is taken from the next image, which has it, so that no second \
                 bumper or plate is left under a moving car"
            } else {
                "what a moving car uncovers is left as it comes"
            }
        );
        on
    }) && TURNS.on()
}

struct Pipelines {
    root: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    mend: ID3D12PipelineState,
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
                root_param_constants(0, CONSTANTS as u32),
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
        Ok(Self { keep: pass(0)?, mend: pass(1)?, root })
    }
}

fn build(host: &Host) -> Option<&'static Pipelines> {
    PIPELINES
        .get_or_init(|| {
            Pipelines::new(&host.device)
                .map_err(|error| tracing::warn!(%error, "FSR frame generation: the passes for the ground a car uncovers could not be made"))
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
        if std::thread::Builder::new().name("coroq-fg-uncovered".into()).spawn(made).is_err() {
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
    pub(in crate::presentation::framegen) of: Of,
    pub(in crate::presentation::framegen) number: u64,
    pub(in crate::presentation::framegen) reset: bool,
}

struct Made {
    was: ID3D12Resource,
    views: ID3D12DescriptorHeap,
    step: usize,
    last: Option<u64>,
}

#[derive(Default)]
pub(in crate::presentation::framegen) struct Uncovered(Mutex<Option<Option<Made>>>);

fn constants(given: &Given) -> [u32; CONSTANTS] {
    let of = &given.of;
    let mut words = [0; CONSTANTS];
    words[..OF_THE_CAMERAS].copy_from_slice(&motion_repair::Constants::new(of.now, of.before, of.size, of.scale).0);
    let [w, h] = given.size.map(|side| side as f32);
    let reach = (h / ROWS_OF_A_STEP).max(1.0);
    words[OF_THE_CAMERAS..].copy_from_slice(&[w.to_bits(), h.to_bits(), reach.to_bits(), u32::from(given.shown.is_some())]);
    words
}

impl Made {
    fn new(host: &Host, given: &Given) -> Option<Self> {
        let device = &host.device;
        let mut read = [Some(given.scene), given.shown].into_iter().flatten().map(format_of);
        let guides = [depth_view(format_of(given.depth))?, vectors_view(format_of(given.vectors))?];
        let readable = read.all(|format| can_view(device, format, false)) && guides.iter().all(|&format| can_view(device, format, false));
        if !readable || !reads_and_writes(device, format_of(given.output)) {
            return None;
        }
        let was = super::texture(
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(given.of.size[0]),
                Height: given.of.size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R32_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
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
        Some(Self { was, views, step, last: None })
    }

    fn set(&self, device: &ID3D12Device, given: &Given) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        let first = (given.number % SETS as u64) as usize * VIEWS * self.step;
        let overlaid = given.shown.unwrap_or(given.scene);
        let read = [
            (given.depth, depth_view(format_of(given.depth)).unwrap_or_default()),
            (given.vectors, vectors_view(format_of(given.vectors)).unwrap_or_default()),
            (given.scene, format_of(given.scene)),
            (overlaid, format_of(overlaid)),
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
            for (slot, written) in [&self.was, given.output].into_iter().enumerate() {
                device.CreateUnorderedAccessView(written, None::<&ID3D12Resource>, None, handle(READ as usize + slot));
            }
            D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.views.GetGPUDescriptorHandleForHeapStart().ptr + first as u64 }
        }
    }

    fn record(&mut self, host: &Host, list: &ID3D12GraphicsCommandList, given: &Given, pipelines: &Pipelines) -> bool {
        let table = self.set(&host.device, given);
        let follows = follows(self.last.replace(given.number), given.number, given.reset);
        let words = constants(given);
        let groups = |size: [u32; 2]| size.map(|side| side.div_ceil(8));
        let written = [D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }];
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&pipelines.root);
            list.SetComputeRoot32BitConstants(0, CONSTANTS as u32, words.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, table);
            if follows {
                let [across, down] = groups(given.size);
                list.ResourceBarrier(&written);
                list.SetPipelineState(&pipelines.mend);
                list.Dispatch(across, down, 1);
            }
            let [across, down] = groups(given.of.size);
            list.ResourceBarrier(&written);
            list.SetPipelineState(&pipelines.keep);
            list.Dispatch(across, down, 1);
            list.ResourceBarrier(&written);
        }
        follows
    }
}

impl Uncovered {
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
                tracing::warn!("FSR frame generation: what a car uncovers is left as it comes in these pictures (said once)");
            }
            made
        });
        made.as_mut().is_some_and(|made| made.record(host, list, given, pipelines))
    }

    pub(in crate::presentation::framegen) fn record(&self, list: &ID3D12GraphicsCommandList, given: Option<Given>) {
        if !on() {
            return;
        }
        let Some(pipelines) = PIPELINES.get() else { return warm() };
        let (Some(pipelines), Some(given)) = (pipelines.as_ref(), given) else { return };
        if self.record_with(list, &given, pipelines) {
            MENDED.fetch_add(1, Relaxed);
        }
    }
}

pub(super) fn line() {
    let images = MENDED.swap(0, Relaxed);
    if images > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            images,
            "FSR frame generation: generated images where what was hidden in the image before was taken from the next, since the last line"
        );
    }
}

#[cfg(test)]
pub(in crate::presentation::framegen) mod tests;

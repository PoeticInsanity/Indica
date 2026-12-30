// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Result, s};

use super::camera::View;
use super::motion_repair::{CONSTANTS, Constants, can_view, depth_view, vectors_view};
use super::{INPUT_REST, InputCopies, Inputs};
use crate::diag::turns::Turns;
use crate::host::{Host, compile, root_param_constants, root_signature_from_params, transition};

const SOURCE: &str = include_str!("depth_before.hlsl");
const SWITCH: &str = "COROQ_FSR_FG_DEPTH_BEFORE";

static GIVEN: AtomicU64 = AtomicU64::new(0);
static PIPELINE: OnceLock<Option<Pipeline>> = OnceLock::new();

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
                "the depth it reads is the one each point had in the image before, so that the ground a moving car uncovers \
                 is not taken for ground in front of it"
            } else {
                "the title's depth given as it is"
            }
        );
        on
    }) && TURNS.on()
}

struct Pipeline {
    root: ID3D12RootSignature,
    state: ID3D12PipelineState,
}

impl Pipeline {
    fn new(device: &ID3D12Device) -> Result<Self> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV, NumDescriptors: 2, ..Default::default() },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                OffsetInDescriptorsFromTableStart: 2,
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
        let code = compile(SOURCE, s!("main"), s!("cs_5_1"))?;
        let state = unsafe {
            device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })
        }?;
        Ok(Self { root, state })
    }
}

fn build(host: &Host) -> Option<&'static Pipeline> {
    PIPELINE
        .get_or_init(|| {
            Pipeline::new(&host.device)
                .map_err(|error| tracing::warn!(%error, "FSR frame generation: the pass for the depth of the image before could not be made"))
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
        if std::thread::Builder::new().name("coroq-fg-depth".into()).spawn(made).is_err() {
            made();
        }
    });
}

pub(super) struct Scratch {
    made: ID3D12Resource,
    views: ID3D12DescriptorHeap,
}

impl Scratch {
    fn new(host: &Host, depth: &ID3D12Resource, vectors: &ID3D12Resource) -> Option<Self> {
        let (depth_desc, vectors_desc) = unsafe { (depth.GetDesc(), vectors.GetDesc()) };
        let readable = |desc: &D3D12_RESOURCE_DESC| {
            desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
                && desc.DepthOrArraySize == 1
                && desc.SampleDesc.Count == 1
                && !desc.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
        };
        let formats = [depth_view(depth_desc.Format)?, vectors_view(vectors_desc.Format)?];
        let device = &host.device;
        if !readable(&depth_desc) || !readable(&vectors_desc) || !formats.iter().all(|&format| can_view(device, format, false)) {
            return None;
        }
        let made = super::texture(
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: depth_desc.Width,
                Height: depth_desc.Height,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R32_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            },
            INPUT_REST,
        )?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        unsafe {
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: 3,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .ok()?;
            crate::memory::host_pools::descriptor_heap(device, &views);
            let start = views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(kind) as usize;
            let handle = |slot: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + slot * step };
            for (slot, (resource, format)) in [depth, vectors].into_iter().zip(formats).enumerate() {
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
            device.CreateUnorderedAccessView(&made, None::<&ID3D12Resource>, None, handle(2));
            Some(Self { made, views })
        }
    }

    fn record(&self, list: &ID3D12GraphicsCommandList, pipeline: &Pipeline, constants: &Constants, [width, height]: [u32; 2]) {
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&pipeline.root);
            list.SetPipelineState(&pipeline.state);
            list.SetComputeRoot32BitConstants(0, CONSTANTS, constants.0.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, self.views.GetGPUDescriptorHandleForHeapStart());
            list.ResourceBarrier(&[transition(&self.made, INPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            list.Dispatch(width.div_ceil(8), height.div_ceil(8), 1);
            list.ResourceBarrier(&[transition(&self.made, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, INPUT_REST)]);
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::presentation::framegen) struct Of {
    pub(super) size: [u32; 2],
    pub(super) scale: [f32; 2],
    pub(super) now: View,
    pub(super) before: View,
}

impl Of {
    pub(super) fn new(inputs: &Inputs, now: View, before: Option<View>) -> Option<Of> {
        let size = inputs.render;
        let fits = size == inputs.vectors_size && size.into_iter().all(|n| n >= 64) && !inputs.vectors_jittered;
        let scale = inputs.vectors_scale.map(|scale| if scale == 0.0 { 1.0 } else { scale });
        before.filter(|_| fits).map(|before| Of { size, scale, now, before })
    }
}

fn made_for(host: &Host, copies: &InputCopies) -> Option<Scratch> {
    let made = Scratch::new(host, &copies.depth, &copies.vectors);
    if made.is_none() {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!("FSR frame generation: the depth of the image before is not made for these textures; the title's is given (said once)");
        }
    }
    made
}

fn record_with<'a>(list: &ID3D12GraphicsCommandList, copies: &'a InputCopies, of: &Of, pipeline: &Pipeline) -> Option<&'a ID3D12Resource> {
    let host = crate::host::host()?;
    let scratch = copies.before.get_or_init(|| made_for(host, copies)).as_ref()?;
    scratch.record(list, pipeline, &Constants::new(of.now, of.before, of.size, of.scale), of.size);
    GIVEN.fetch_add(1, Relaxed);
    Some(&scratch.made)
}

pub(super) fn record<'a>(list: &ID3D12GraphicsCommandList, copies: &'a InputCopies, of: Option<Of>) -> Option<&'a ID3D12Resource> {
    if !on() {
        return None;
    }
    let Some(pipeline) = PIPELINE.get() else {
        warm();
        return None;
    };
    record_with(list, copies, &of?, pipeline.as_ref()?)
}

pub(super) fn line() {
    let images = GIVEN.swap(0, Relaxed);
    if images > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            images,
            "FSR frame generation: images generated from the depth of the image before, since the last line"
        );
    }
}

#[cfg(test)]
pub(super) mod tests;

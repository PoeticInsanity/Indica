// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Indica integration: selective port of Candy v1.5.1 frame-generation detail (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).
// Candy is the upstream project; adapted into Indica with attribution preserved.

//! The frame's own fine detail in the pictures DLSS generates, which smears that of a road walked along: taken along the
//! title's motion vectors, where one surface moves as they say and both pictures agree but for the detail. Local change.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::{INPUT_REST, Inputs, Pictures, motion_repair, texture};
use crate::host::{compile, transition};

const SOURCE: &str = include_str!("detail.hlsl");
const WORDS: u32 = 8;
const READS: u32 = 6;
const VIEWS: u32 = READS + 1;
/// Room for the views of eight frames at 8x.
const RING: u32 = 128;
const SMALL: u32 = 4;
const TILE: u32 = 16;
const INVERTED: u32 = 1;
const PQ: u32 = 2;
const SDR8: u32 = 4;
const SMALL_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const NEAREST_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R32G32B32A32_FLOAT;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

/// Off until the menu's side has read its file, as CandyFX is.
static ON: AtomicBool = AtomicBool::new(false);

pub(crate) fn turn(on: bool) {
    if ON.swap(on, Relaxed) != on {
        tracing::info!(on, "DLSS frame generation: the frame's own detail in the generated pictures (candyfx.ini: road)");
    }
}

pub(super) struct Small {
    /// The frame's picture and a generated one, a quarter as wide and high.
    pictures: [ID3D12Resource; 2],
    /// What is nearest in each tile of the frame.
    nearest: ID3D12Resource,
}

struct Pass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    views: ID3D12DescriptorHeap,
    next: AtomicU32,
    small: ID3D12PipelineState,
    nearest: ID3D12PipelineState,
    give: ID3D12PipelineState,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static MADE: OnceLock<Option<Pass>> = OnceLock::new();

fn build() {
    let made = crate::host::host().ok_or("no host device".to_owned()).and_then(|host| Pass::new(&host.device));
    let _ = MADE.set(made.inspect_err(|e| tracing::warn!("DLSS frame generation: its pictures stay as they are: {e}")).ok());
}

fn pass() -> Option<&'static Pass> {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if let Some(made) = MADE.get() {
        return made.as_ref();
    }
    if !STARTED.swap(true, Relaxed) && std::thread::Builder::new().name("coroq-fg-detail".into()).spawn(build).is_err() {
        let _ = MADE.set(None);
    }
    None
}

fn root(device: &ID3D12Device) -> windows::core::Result<ID3D12RootSignature> {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        OffsetInDescriptorsFromTableStart: at,
        ..Default::default()
    };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, READS, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1, READS)];
    let table = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: ranges.len() as u32, pDescriptorRanges: ranges.as_ptr() },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let params = [crate::host::root_param_constants(0, WORDS), table];
    let clamp = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
    let sampler = D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: clamp,
        AddressV: clamp,
        AddressW: clamp,
        ..Default::default()
    };
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        NumStaticSamplers: 1,
        pStaticSamplers: &sampler,
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    unsafe {
        let mut blob = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
        let blob = blob.ok_or_else(windows::core::Error::empty)?;
        device.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()))
    }
}

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let root = root(device).map_err(|e| format!("the root signature ({e})"))?;
        let views: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: RING * VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .map_err(|e| format!("the view heap ({e})"))?;
        crate::memory::host_pools::descriptor_heap(device, &views);
        let program = |define: &str| {
            let code = compile(&format!("#define {define} 1\n{SOURCE}"), s!("main"), s!("cs_5_1")).map_err(|e| format!("the {define} shader ({e})"))?;
            unsafe {
                device.CreateComputePipelineState::<ID3D12PipelineState>(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
            }
            .map_err(|e| format!("the {define} pipeline ({e})"))
        };
        Ok(Pass { small: program("SMALL")?, nearest: program("NEAREST")?, give: program("GIVE")?, device: device.clone(), root, views, next: AtomicU32::new(0) })
    }

    fn run(
        &self,
        list: &ID3D12GraphicsCommandList,
        program: &ID3D12PipelineState,
        reads: &[(&ID3D12Resource, DXGI_FORMAT)],
        write: (&ID3D12Resource, DXGI_FORMAT),
        words: &[u32; WORDS as usize],
        [width, height]: [u32; 2],
    ) {
        let slot = self.next.fetch_add(1, Relaxed) % RING * VIEWS;
        unsafe {
            let step = self.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let start = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + ((slot + at) * step) as usize };
            for at in 0..READS {
                let read = reads.get(at as usize);
                let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: read.map_or(SMALL_FORMAT, |read| read.1),
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                self.device.CreateShaderResourceView(read.map(|read| read.0), Some(&view), cpu(at));
            }
            let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: write.1,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV::default() },
            };
            self.device.CreateUnorderedAccessView(write.0, None::<&ID3D12Resource>, Some(&view), cpu(READS));
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(program);
            list.SetComputeRoot32BitConstants(0, WORDS, words.as_ptr().cast(), 0);
            let table = self.views.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(slot * step);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: table });
            list.Dispatch(width.div_ceil(8), height.div_ceil(8), 1);
        }
    }
}

fn target([width, height]: [u32; 2], format: DXGI_FORMAT) -> Option<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    texture(&desc, INPUT_REST)
}

/// The tiles have room for the largest render size, that of the pictures.
fn small(picture: [u32; 2]) -> Option<Small> {
    let size = picture.map(|n| n.div_ceil(SMALL));
    Some(Small {
        pictures: [target(size, SMALL_FORMAT)?, target(size, SMALL_FORMAT)?],
        nearest: target(picture.map(|n| n.div_ceil(TILE)), NEAREST_FORMAT)?,
    })
}

fn read_and_written(device: &ID3D12Device, format: DXGI_FORMAT) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: format, ..Default::default() };
    let size = std::mem::size_of_val(&support) as u32;
    unsafe { device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut support).cast(), size) }.is_ok()
        && support.Support2.contains(D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD | D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE)
}

/// `vectors` are those DLSS was given. Into the first `each` generated pictures, in the unordered access state before and after; `kept` is read as it stands.
pub(super) fn record(list: &ID3D12GraphicsCommandList, pictures: &Pictures, inputs: &Inputs, vectors: &ID3D12Resource, each: u32) {
    if !ON.load(Relaxed) {
        return;
    }
    let Some(pass) = pass() else { return };
    let facts = (pictures.made_for, inputs.render, inputs.vectors_size, inputs.vectors_scale);
    match give(pass, list, pictures, inputs, vectors, each) {
        Ok(()) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::info!(?facts, each, "DLSS frame generation: the frame's own detail given to the generated pictures (said once)");
            }
        }
        Err(why) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(?facts, why, "DLSS frame generation: the generated pictures stay as they are (said once)");
            }
        }
    }
}

fn give(
    pass: &Pass,
    list: &ID3D12GraphicsCommandList,
    pictures: &Pictures,
    inputs: &Inputs,
    vectors: &ID3D12Resource,
    each: u32,
) -> Result<(), &'static str> {
    if inputs.vectors_size != inputs.render || inputs.vectors_jittered || inputs.render.into_iter().any(|n| n < 64) {
        return Err("motion vectors of another size or with the jitter in them");
    }
    let (width, height, format) = pictures.made_for;
    let format = DXGI_FORMAT(format);
    if inputs.render[0] > width || inputs.render[1] > height {
        return Err("a render size above the pictures'");
    }
    if !read_and_written(&pass.device, format) {
        return Err("a picture format the card cannot change in place");
    }
    let (depth_desc, vectors_desc) = unsafe { (inputs.copies.depth.GetDesc(), vectors.GetDesc()) };
    let depth_format = motion_repair::depth_view(depth_desc.Format).ok_or("a depth format it does not read")?;
    let vectors_format = motion_repair::vectors_view(vectors_desc.Format).ok_or("a motion vector format it does not read")?;
    let small_size = [width.div_ceil(SMALL), height.div_ceil(SMALL)];
    let small = pictures.small.get_or_init(|| small([width, height])).as_ref().ok_or("no texture")?;
    let [small_kept, small_made] = &small.pictures;
    let scale = inputs.vectors_scale.map(|scale| if scale == 0.0 { 1.0 } else { scale });
    let mut words = [width, height, inputs.render[0], inputs.render[1], scale[0].to_bits(), scale[1].to_bits(), 0, 0];
    let pq = format == crate::presentation::hdr::FORMAT && super::colour_buffers_hdr(format, crate::presentation::hdr::transfer(format));
    words[7] = (u32::from(inputs.depth_inverted) * INVERTED) | (u32::from(pq) * PQ)
        | (u32::from(format == DXGI_FORMAT_R8G8B8A8_UNORM) * SDR8);
    let turned = |texture: &ID3D12Resource, from, to| unsafe { list.ResourceBarrier(&[transition(texture, from, to)]) };
    let shrink = |from: &ID3D12Resource, to: &ID3D12Resource, words: &[u32; WORDS as usize]| {
        turned(to, INPUT_REST, WRITTEN);
        pass.run(list, &pass.small, &[(from, format)], (to, SMALL_FORMAT), words, small_size);
        turned(to, WRITTEN, INPUT_REST);
    };
    shrink(&pictures.kept, small_kept, &words);
    let reads = [
        (&pictures.kept, format),
        (vectors, vectors_format),
        (&inputs.copies.depth, depth_format),
        (small_kept, SMALL_FORMAT),
        (small_made, SMALL_FORMAT),
        (&small.nearest, NEAREST_FORMAT),
    ];
    turned(&small.nearest, INPUT_REST, WRITTEN);
    pass.run(list, &pass.nearest, &reads[..3], (&small.nearest, NEAREST_FORMAT), &words, inputs.render.map(|n| n.div_ceil(TILE)));
    turned(&small.nearest, WRITTEN, INPUT_REST);
    for (index, made) in (1..=each).zip(&pictures.generated) {
        words[6] = back(index, each).to_bits();
        turned(made, WRITTEN, INPUT_REST);
        shrink(made, small_made, &words);
        turned(made, INPUT_REST, WRITTEN);
        pass.run(list, &pass.give, &reads, (made, format), &words, [width, height]);
    }
    Ok(())
}

/// The first generated picture is the one nearest to the frame before.
fn back(index: u32, each: u32) -> f32 {
    1.0 - index as f32 / (each + 1) as f32
}

#[cfg(test)]
mod tests;

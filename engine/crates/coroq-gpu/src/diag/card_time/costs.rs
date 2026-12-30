// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_12_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, s};

use crate::host::{compile, root_param_constants, root_param_descriptor, root_signature_from_params, transition};
use crate::submission::barriers::{
    ACCESS_COMMON, ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, ACCESS_INDIRECT_ARGUMENT, ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE,
    ACCESS_UNORDERED_ACCESS, GlobalBarrier, LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS, SYNC_ALL, SYNC_ALL_SHADING,
    SYNC_COMPUTE_SHADING, SYNC_COPY, SYNC_EXECUTE_INDIRECT, SYNC_NONE, TextureBarrier, WHOLE, record_global, record_groups,
};
use crate::submission::keep_contents::FLAG_DISCARD;

mod beside;
mod calls;
mod leaves;
mod meetings;
mod named;
mod network;
mod objects;
mod pages;
mod places;
mod programs;
mod rays;
mod starts;
mod state;
mod structures;
mod turns;

const SIDE: u32 = 256;
const PICTURE: [u32; 3] = [1712, 960, 1];
const WORDS: u32 = 8;
const RECORD: u32 = size_of::<D3D12_DRAW_INDEXED_ARGUMENTS>() as u32;
const ROOTED: u32 = 3 * size_of::<u64>() as u32 + RECORD;
const INDICES: u64 = 0;
const GROUPS: u64 = 64;
const EMPTY: u64 = 128;
const RECORDS: u64 = 4096;
const MOST_SLICES: u32 = D3D12_REQ_TEXTURE2D_ARRAY_AXIS_DIMENSION;
const TRIANGLES: u32 = 1000;
const FREE_GROUPS: u32 = 64;
const LAYOUT_READ: u32 = 1;
const STEPS: u32 = 512;
const DRAWS_A_LONG_ONE: u32 = 128;
const PASSES: u32 = 16;
const SCREEN: u32 = PICTURE[0] * PICTURE[1] / 64;
const LAYERS: u32 = 16;
const SCREEN_STEPS: u32 = 64;
const CARD: &str = "COROQ_COST_CARD";

const SOURCE: &str = "
cbuffer Words : register(b0) { uint4 words[2]; };
cbuffer Constants : register(b1) { float4 place; };
ByteAddressBuffer first : register(t0);
ByteAddressBuffer second : register(t1);
RWByteAddressBuffer written : register(u0);
float4 vs(uint id : SV_VertexID) : SV_Position {
    uint moved = (first.Load(0) & second.Load(0) & words[0].x) == 0xffffffffu ? 1 : 0;
    return float4(float2((id & 1) + moved, id >> 1) * 0.01f + place.xy, 0.5f, 1.0f);
}
float4 ps() : SV_Target { return 1.0f; }
float4 vs_wide(uint id : SV_VertexID) : SV_Position {
    return float4(float2((id << 1) & 2, id & 2) * float2(2.0f, -2.0f) + float2(-1.0f, 1.0f), 0.5f, 1.0f);
}
float4 ps_long(float4 at : SV_Position) : SV_Target {
    float4 v = float4(at.xy, 1.0f, 2.0f) * 0.01f;
    [loop] for (uint i = 0; i < words[0].y; i++) { v = mad(v.yzwx, 0.7f, v.wxyz * 0.3f); }
    return v;
}
[numthreads(64, 1, 1)]
void cs(uint id : SV_DispatchThreadID) { written.Store((id & 1023u) * 4u, id + words[0].x); }
[numthreads(64, 1, 1)]
void other(uint id : SV_DispatchThreadID) { written.Store((id & 1023u) * 4u, id ^ words[1].y); }
[numthreads(64, 1, 1)]
void lengthy(uint id : SV_DispatchThreadID, uint group : SV_GroupID) {
    float4 v = float4(id & 255u, (id >> 8) & 255u, 1.0f, 2.0f) * 0.01f;
    uint steps = words[0].y * ((group * 2654435761u) >> 28 < words[0].z ? 8 : 1);
    [loop] for (uint i = 0; i < steps; i++) { v = mad(v.yzwx, 0.7f, v.wxyz * 0.3f); }
    written.Store((id & 1023u) * 4u, asuint(v.x + v.y + v.z + v.w));
}
";

struct Size {
    items: u32,
    lists: u32,
    runs: usize,
    warm: Duration,
}

struct Bench {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList7,
    fence: ID3D12Fence,
    root: ID3D12RootSignature,
    draws: ID3D12PipelineState,
    pixels: ID3D12PipelineState,
    groups: ID3D12PipelineState,
    others: ID3D12PipelineState,
    long: ID3D12PipelineState,
    targets: ID3D12DescriptorHeap,
    _target: ID3D12Resource,
    depth: ID3D12Resource,
    twin: ID3D12Resource,
    slices: ID3D12Resource,
    given: ID3D12Resource,
    written: ID3D12Resource,
    read: ID3D12Resource,
    times: ID3D12QueryHeap,
    counts: ID3D12QueryHeap,
    draw: ID3D12CommandSignature,
    rooted: ID3D12CommandSignature,
    dispatch: ID3D12CommandSignature,
    size: Size,
}

struct Side {
    queue: ID3D12CommandQueue,
    list: ID3D12CommandList,
    _allocator: ID3D12CommandAllocator,
    done: ID3D12Fence,
}

fn waits(from: u32, to: u32, before: u32, after: u32) -> GlobalBarrier {
    GlobalBarrier { sync: [from, to], access: [before, after] }
}

const DEPTH: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_DEPTH_WRITE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

const EVERYTHING: GlobalBarrier = GlobalBarrier { sync: [SYNC_ALL, SYNC_ALL], access: [ACCESS_COMMON, ACCESS_COMMON] };

pub(crate) fn chosen() -> u32 {
    std::env::var(CARD).map_or(0, |place| place.parse().expect("COROQ_COST_CARD is a card's place"))
}

pub(crate) fn watched() {
    if std::env::var_os("COROQ_D3D12_DRED").is_some_and(|v| v == "1") {
        let mut settings: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
        unsafe {
            D3D12GetDebugInterface(&mut settings).expect("DRED");
            let settings = settings.expect("DRED");
            settings.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
            settings.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
        }
    }
}

pub(crate) fn last_words(device: &ID3D12Device) -> String {
    let mut words = String::new();
    let Ok(told) = device.cast::<ID3D12DeviceRemovedExtendedData>() else { return words };
    unsafe {
        let mut node = told.GetAutoBreadcrumbsOutput().map_or(std::ptr::null(), |t| t.pHeadAutoBreadcrumbNode);
        while let Some(n) = node.as_ref() {
            let done = n.pLastBreadcrumbValue.as_ref().map_or(0, |v| *v);
            let queue = n.pCommandQueueDebugNameW;
            let queue = if queue.is_null() { String::new() } else { format!(" on the queue {}", queue.display()) };
            words += &format!("; {done} of {} commands of a list done{queue}", n.BreadcrumbCount);
            node = n.pNext;
        }
        if let Ok(fault) = told.GetPageFaultAllocationOutput() {
            words += &format!("; a fault at {:#x}", fault.PageFaultVA);
        }
    }
    words
}

fn device(card: Option<u32>) -> ID3D12Device {
    watched();
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 = if let Some(place) = card {
            factory.EnumAdapterByGpuPreference(place, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).expect("a card")
        } else {
            factory.EnumWarpAdapter().expect("WARP")
        };
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
        device.expect("a device")
    }
}

fn buffer(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, bytes: u64) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    let (state, flags) = match kind {
        D3D12_HEAP_TYPE_UPLOAD => (D3D12_RESOURCE_STATE_GENERIC_READ, D3D12_RESOURCE_FLAG_NONE),
        D3D12_HEAP_TYPE_READBACK => (D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_FLAG_NONE),
        _ => (D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
    made.expect("a buffer")
}

fn texture(
    device: &ID3D12Device,
    [width, height, slices]: [u32; 3],
    format: DXGI_FORMAT,
    flags: D3D12_RESOURCE_FLAGS,
    state: D3D12_RESOURCE_STATES,
) -> ID3D12Resource {
    let mut made: Option<ID3D12Resource> = None;
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(width),
                Height: height,
                DepthOrArraySize: slices as u16,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: flags,
                ..Default::default()
            },
            state,
            None,
            &mut made,
        )
    }
    .expect("a texture");
    made.expect("a texture")
}

fn signature(
    device: &ID3D12Device,
    stride: u32,
    arguments: &[D3D12_INDIRECT_ARGUMENT_DESC],
    root: Option<&ID3D12RootSignature>,
) -> ID3D12CommandSignature {
    let desc = D3D12_COMMAND_SIGNATURE_DESC {
        ByteStride: stride,
        NumArgumentDescs: arguments.len() as u32,
        pArgumentDescs: arguments.as_ptr(),
        NodeMask: 0,
    };
    let mut made: Option<ID3D12CommandSignature> = None;
    unsafe { device.CreateCommandSignature(&desc, root, &mut made) }.expect("a command signature");
    made.expect("a command signature")
}

fn argument(kind: D3D12_INDIRECT_ARGUMENT_TYPE) -> D3D12_INDIRECT_ARGUMENT_DESC {
    D3D12_INDIRECT_ARGUMENT_DESC { Type: kind, ..Default::default() }
}

fn view(kind: D3D12_INDIRECT_ARGUMENT_TYPE, param: u32) -> D3D12_INDIRECT_ARGUMENT_DESC {
    D3D12_INDIRECT_ARGUMENT_DESC {
        Type: kind,
        Anonymous: D3D12_INDIRECT_ARGUMENT_DESC_0 { ShaderResourceView: D3D12_INDIRECT_ARGUMENT_DESC_0_3 { RootParameterIndex: param } },
    }
}

impl Bench {
    fn new(device: ID3D12Device, size: Size) -> Self {
        let items = u64::from(size.items);
        let bytes = Self::constants_at(items) + items * 256;
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).expect("a queue");
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList7 = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            let root = root_signature_from_params(
                &device,
                &[
                    root_param_constants(0, WORDS),
                    root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_CBV, 1),
                    root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
                    root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
                    root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
                ],
            )
            .expect("a root signature");
            let code = |entry, target| compile(SOURCE, entry, target).expect("a shader");
            let (vs, ps, cs) = (code(s!("vs"), s!("vs_5_1")), code(s!("ps"), s!("ps_5_1")), code(s!("cs"), s!("cs_5_1")));
            let format = DXGI_FORMAT_R8G8B8A8_UNORM;
            let pipeline = |vs: &[u8], ps: &[u8]| {
                crate::presentation::planes::make_pipeline(&device, &root, format, false, vs, ps).expect("a pipeline")
            };
            let draws = pipeline(&vs, &ps);
            let pixels = pipeline(&code(s!("vs_wide"), s!("vs_5_1")), &code(s!("ps_long"), s!("ps_5_1")));
            let [groups, others, long] = [cs, code(s!("other"), s!("cs_5_1")), code(s!("lengthy"), s!("cs_5_1"))].map(|cs| {
                device
                    .CreateComputePipelineState::<ID3D12PipelineState>(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                        pRootSignature: std::mem::transmute_copy(&root),
                        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: cs.as_ptr().cast(), BytecodeLength: cs.len() },
                        ..Default::default()
                    })
                    .expect("a pipeline")
            });
            let targets: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .expect("a heap");
            let drawn = D3D12_RESOURCE_STATE_RENDER_TARGET;
            let target = texture(&device, [SIDE, SIDE, 1], format, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, drawn);
            device.CreateRenderTargetView(&target, None, targets.GetCPUDescriptorHandleForHeapStart());
            let queries = |kind, count| {
                let mut made: Option<ID3D12QueryHeap> = None;
                device
                    .CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: kind, Count: count, NodeMask: 0 }, &mut made)
                    .expect("a query heap");
                made.expect("a query heap")
            };
            let draw_argument = argument(D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED);
            let roots = [
                view(D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT_BUFFER_VIEW, 1),
                view(D3D12_INDIRECT_ARGUMENT_TYPE_SHADER_RESOURCE_VIEW, 2),
                view(D3D12_INDIRECT_ARGUMENT_TYPE_SHADER_RESOURCE_VIEW, 3),
                draw_argument,
            ];
            let unordered = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
            let array = [8, 8, size.items.min(MOST_SLICES)];
            let bench = Self {
                depth: texture(&device, PICTURE, DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, DEPTH),
                twin: texture(&device, PICTURE, DXGI_FORMAT_R32_FLOAT, unordered, WRITTEN),
                slices: texture(&device, array, DXGI_FORMAT_R32_FLOAT, unordered, D3D12_RESOURCE_STATE_COMMON),
                given: buffer(&device, D3D12_HEAP_TYPE_DEFAULT, bytes),
                written: buffer(&device, D3D12_HEAP_TYPE_DEFAULT, 64 << 10),
                read: buffer(&device, D3D12_HEAP_TYPE_READBACK, 4096),
                times: queries(D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 2),
                counts: queries(D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS, 1),
                draw: signature(&device, RECORD, &[draw_argument], None),
                rooted: signature(&device, ROOTED, &roots, Some(&root)),
                dispatch: signature(&device, 12, &[argument(D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH)], None),
                device,
                queue,
                allocator,
                list,
                fence,
                root,
                draws,
                pixels,
                groups,
                others,
                long,
                targets,
                _target: target,
                size,
            };
            bench.list.Close().expect("closed");
            bench.give(bytes);
            bench
        }
    }

    fn rooted_at(items: u64) -> u64 {
        (RECORDS + items * u64::from(RECORD)).next_multiple_of(4096)
    }

    fn constants_at(items: u64) -> u64 {
        (Self::rooted_at(items) + items * u64::from(ROOTED)).next_multiple_of(4096)
    }

    fn give(&self, bytes: u64) {
        let items = u64::from(self.size.items);
        let base = unsafe { self.given.GetGPUVirtualAddress() };
        let mut content = vec![0u8; bytes as usize];
        let mut put = |at: u64, words: &[u32]| {
            for (i, word) in words.iter().enumerate() {
                content[at as usize + 4 * i..][..4].copy_from_slice(&word.to_le_bytes());
            }
        };
        put(INDICES, &[1 << 16, 2]);
        put(GROUPS, &[1, 1, 1]);
        for i in 0..items {
            put(RECORDS + i * u64::from(RECORD), &[3, 1, 0, 0, 0]);
            let row = Self::rooted_at(items) + i * u64::from(ROOTED);
            for (k, address) in [self.constants(i), base + RECORDS + i * 4, base + RECORDS].into_iter().enumerate() {
                put(row + 8 * k as u64, &[address as u32, (address >> 32) as u32]);
            }
            put(row + 24, &[3, 1, 0, 0, 0]);
        }
        let upload = buffer(&self.device, D3D12_HEAP_TYPE_UPLOAD, bytes);
        unsafe {
            let mut mapped = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(content.as_ptr(), mapped.cast(), content.len());
            upload.Unmap(0, None);
        }
        self.run(|l| unsafe { l.CopyBufferRegion(&self.given, 0, &upload, 0, bytes) });
    }

    fn constants(&self, item: u64) -> u64 {
        unsafe { self.given.GetGPUVirtualAddress() + Self::constants_at(u64::from(self.size.items)) + item * 256 }
    }

    fn still_there(&self) {
        if let Err(lost) = unsafe { self.device.GetDeviceRemovedReason() } {
            panic!("the device is lost: {lost}{}", last_words(&self.device));
        }
    }

    fn land(&self, lists: &[Vec<Option<ID3D12CommandList>>]) {
        unsafe {
            for call in lists {
                self.queue.ExecuteCommandLists(call);
            }
            let value = self.fence.GetCompletedValue() + 1;
            self.queue.Signal(&self.fence, value).expect("signalled");
            self.fence.SetEventOnCompletion(value, HANDLE::default()).expect("landed");
            self.still_there();
        }
    }

    fn run(&self, record: impl FnOnce(&ID3D12GraphicsCommandList7)) {
        unsafe {
            self.allocator.Reset().expect("reset");
            self.list.Reset(&self.allocator, None).expect("reset");
            record(&self.list);
            self.list.Close().expect("closed");
        }
        self.land(&[vec![Some(self.list.cast().expect("a list"))]]);
    }

    fn answer<const N: usize>(&self) -> [u64; N] {
        let mut answer = [0u64; N];
        unsafe {
            let mut mapped = std::ptr::null_mut();
            self.read.Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(mapped.cast::<u64>(), answer.as_mut_ptr(), N);
            self.read.Unmap(0, None);
        }
        answer
    }

    fn state(&self, l: &ID3D12GraphicsCommandList7) {
        unsafe {
            let given = self.given.GetGPUVirtualAddress();
            l.SetGraphicsRootSignature(&self.root);
            l.SetComputeRootSignature(&self.root);
            l.SetGraphicsRoot32BitConstants(0, WORDS, [0u32; WORDS as usize].as_ptr().cast(), 0);
            l.SetComputeRoot32BitConstants(0, WORDS, [0u32; WORDS as usize].as_ptr().cast(), 0);
            l.SetGraphicsRootConstantBufferView(1, self.constants(0));
            l.SetGraphicsRootShaderResourceView(2, given + RECORDS);
            l.SetGraphicsRootShaderResourceView(3, given + RECORDS);
            l.SetComputeRootUnorderedAccessView(4, self.written.GetGPUVirtualAddress());
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            l.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW {
                BufferLocation: given + INDICES,
                SizeInBytes: 6,
                Format: DXGI_FORMAT_R16_UINT,
            }));
            let side = SIDE as f32;
            l.RSSetViewports(&[D3D12_VIEWPORT { Width: side, Height: side, MaxDepth: 1.0, ..Default::default() }]);
            l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }]);
            l.OMSetRenderTargets(1, Some(&self.targets.GetCPUDescriptorHandleForHeapStart()), false, None);
        }
    }

    fn mark(&self, l: &ID3D12GraphicsCommandList7, at: u32) {
        record_global(l, EVERYTHING);
        unsafe {
            l.EndQuery(&self.times, D3D12_QUERY_TYPE_TIMESTAMP, at);
            if at == 1 {
                l.ResolveQueryData(&self.times, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &self.read, 0);
            }
        }
    }

    fn ns(&self) -> f64 {
        let [from, to] = self.answer();
        to.saturating_sub(from) as f64 * 1e9 / unsafe { self.queue.GetTimestampFrequency() }.expect("a frequency") as f64
    }

    fn median(&self, mut one: impl FnMut() -> f64) -> f64 {
        let mut all: Vec<f64> = (0..self.size.runs).map(|_| one()).collect();
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    }

    fn cost(&self, pipeline: &ID3D12PipelineState, items: u32, each: &dyn Fn(&ID3D12GraphicsCommandList7, u32)) -> f64 {
        self.median(|| {
            self.run(|l| {
                self.state(l);
                unsafe { l.SetPipelineState(pipeline) };
                self.mark(l, 0);
                (0..items).for_each(|i| each(l, i));
                self.mark(l, 1);
            });
            self.ns()
        }) / f64::from(items)
    }

    fn slice(&self, sync: [u32; 2], access: [u32; 2], layout: [u32; 2], flags: u32) -> TextureBarrier {
        TextureBarrier { sync, access, layout, resource: self.slices.as_raw(), sub: [0; 6], flags }
    }

    fn layouts(&self, entry: TextureBarrier) -> f64 {
        let count = self.size.items.min(MOST_SLICES);
        let access = if entry.layout[0] == LAYOUT_READ { ACCESS_SHADER_RESOURCE } else { ACCESS_UNORDERED_ACCESS };
        let start = if entry.layout[0] == LAYOUT_UNDEFINED { LAYOUT_UNORDERED_ACCESS } else { entry.layout[0] };
        self.median(|| {
            self.run(|l| {
                let made = [LAYOUT_UNDEFINED, start];
                let ready = self.slice([SYNC_NONE, SYNC_ALL_SHADING], [ACCESS_NO_ACCESS, access], made, FLAG_DISCARD);
                record_groups(l, &[], &[TextureBarrier { sub: WHOLE, ..ready }]);
            });
            self.run(|l| {
                self.state(l);
                unsafe { l.SetPipelineState(&self.groups) };
                self.mark(l, 0);
                for i in 0..count {
                    unsafe { l.Dispatch(1, 1, 1) };
                    record_groups(l, &[], &[TextureBarrier { sub: [i, 0, 0, 0, 0, 0], ..entry }]);
                }
                self.mark(l, 1);
            });
            self.ns()
        }) / f64::from(count)
    }

    fn side(&self, kind: D3D12_COMMAND_LIST_TYPE, record: &dyn Fn(&ID3D12GraphicsCommandList7)) -> Side {
        let desc = D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() };
        self.on(unsafe { self.device.CreateCommandQueue(&desc) }.expect("a queue"), record)
    }

    fn on(&self, queue: ID3D12CommandQueue, record: &dyn Fn(&ID3D12GraphicsCommandList7)) -> Side {
        unsafe {
            let kind = queue.GetDesc().Type;
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList7 = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            record(&list);
            list.Close().expect("closed");
            let done = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            Side { queue, list: list.cast().expect("a list"), _allocator: allocator, done }
        }
    }

    fn ready(&self, l: &ID3D12GraphicsCommandList7, second: bool) {
        unsafe {
            l.SetComputeRootSignature(&self.root);
            l.SetComputeRoot32BitConstants(0, WORDS, [0u32; WORDS as usize].as_ptr().cast(), 0);
            l.SetComputeRootUnorderedAccessView(4, self.written.GetGPUVirtualAddress() + if second { 32 << 10 } else { 0 });
            l.SetPipelineState(&self.groups);
        }
    }

    fn chain(&self, l: &ID3D12GraphicsCommandList7, second: bool) {
        let wait = waits(SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS);
        self.ready(l, second);
        unsafe {
            for _ in 0..self.size.items {
                l.Dispatch(1, 1, 1);
                record_global(l, wait);
            }
        }
    }

    fn lengthy(&self, l: &ID3D12GraphicsCommandList7) {
        let wait = waits(SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS);
        self.ready(l, true);
        unsafe {
            l.SetComputeRoot32BitConstant(0, STEPS, 1);
            l.SetPipelineState(&self.long);
            for _ in 0..(self.size.items / DRAWS_A_LONG_ONE).max(1) {
                l.Dispatch(2 * self.size.items, 1, 1);
                record_global(l, wait);
            }
        }
    }

    fn passes(&self) -> Vec<(&'static str, f64)> {
        let screen = SCREEN.min(8 * self.size.items);
        let wait = waits(SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS);
        [
            ("a sixteenth of the screen, 64 steps", [screen.div_ceil(16), 64, 0]),
            ("the screen, 16 steps", [screen, 16, 0]),
            ("the screen, 64 steps", [screen, 64, 0]),
            ("the screen, 256 steps", [screen, 256, 0]),
            ("a sixteenth of the screen, 64 steps, one group of 16 eight times longer", [screen.div_ceil(16), 64, 1]),
            ("the screen, 16 steps, one group of 16 eight times longer", [screen, 16, 1]),
            ("the screen, 64 steps, one group of 16 eight times longer", [screen, 64, 1]),
            ("the screen, 256 steps, one group of 16 eight times longer", [screen, 256, 1]),
        ]
        .into_iter()
        .flat_map(|(name, [groups, steps, uneven])| {
            [("passes with a wait after each", true), ("passes with no wait", false)].map(|(how, waiting)| {
                self.warm();
                let took = self.median(|| {
                    self.run(|l| {
                        self.ready(l, true);
                        unsafe {
                            l.SetComputeRoot32BitConstants(0, 2, [steps, uneven].as_ptr().cast(), 1);
                            l.SetPipelineState(&self.long);
                        }
                        self.mark(l, 0);
                        for _ in 0..PASSES {
                            unsafe { l.Dispatch(groups, 1, 1) };
                            if waiting {
                                record_global(l, wait);
                            }
                        }
                        self.mark(l, 1);
                    });
                    self.ns()
                });
                (&*format!("{how}: {name}").leak(), took / f64::from(PASSES))
            })
        })
        .collect()
    }

    fn link(&self, l: &ID3D12GraphicsCommandList7, [groups, steps]: [u32; 2]) {
        self.ready(l, true);
        unsafe {
            l.SetComputeRoot32BitConstant(0, steps, 1);
            l.SetPipelineState(&self.long);
            l.Dispatch(groups, 1, 1);
        }
    }

    fn screen(&self, l: &ID3D12GraphicsCommandList7) {
        self.ready(l, false);
        unsafe {
            l.SetComputeRoot32BitConstant(0, SCREEN_STEPS, 1);
            l.SetPipelineState(&self.long);
            l.Dispatch(SCREEN.min(8 * self.size.items), 1, 1);
        }
    }

    fn some_draws(&self, l: &ID3D12GraphicsCommandList7) {
        self.state(l);
        unsafe {
            l.SetPipelineState(&self.draws);
            (0..self.size.items.div_ceil(PASSES)).for_each(|_| l.DrawIndexedInstanced(3, TRIANGLES, 0, 0, 0));
        }
    }

    fn some_pixels(&self, l: &ID3D12GraphicsCommandList7) {
        self.state(l);
        unsafe {
            l.SetGraphicsRoot32BitConstant(0, SCREEN_STEPS, 1);
            l.SetPipelineState(&self.pixels);
            l.DrawIndexedInstanced(3, LAYERS.min(self.size.items.div_ceil(PASSES)), 0, 0, 0);
        }
    }

    fn woven(&self) -> Vec<(&'static str, f64)> {
        type Record<'a> = &'a dyn Fn(&ID3D12GraphicsCommandList7);
        let (draws, pixels, screen) = (|l: &_| self.some_draws(l), |l: &_| self.some_pixels(l), |l: &_| self.screen(l));
        let kinds: [(&str, Record<'_>); 3] =
            [("passes of small triangles", &draws), ("passes of pixels", &pixels), ("compute passes", &screen)];
        let links = [("small", [FREE_GROUPS, STEPS]), ("quarter-screen", [SCREEN.min(8 * self.size.items).div_ceil(4), SCREEN_STEPS])];
        let wait = |l: &_| record_global(l, EVERYTHING);
        kinds
            .into_iter()
            .flat_map(|(kind, pass)| {
                let alone = |l: &_, _: u32| {
                    pass(l);
                    wait(l);
                };
                let took = |how: &str, each: &dyn Fn(&ID3D12GraphicsCommandList7, u32)| {
                    self.warm();
                    (&*format!("{kind}: {how}").leak(), self.cost(&self.groups, PASSES, each))
                };
                let mut rows = vec![took("a wait after each", &alone)];
                for (size, link) in links {
                    let after = |l: &_, i: u32| {
                        alone(l, i);
                        if i + 1 == PASSES {
                            (0..PASSES).for_each(|_| {
                                self.link(l, link);
                                wait(l);
                            });
                        }
                    };
                    let behind = |l: &_, _: u32| {
                        pass(l);
                        self.link(l, link);
                        wait(l);
                    };
                    let ahead = |l: &_, _: u32| {
                        self.link(l, link);
                        pass(l);
                        wait(l);
                    };
                    rows.push(took(&format!("then as many {size} dispatches that wait for each other"), &after));
                    rows.push(took(&format!("each {size} dispatch behind a pass, in front of its wait"), &behind));
                    rows.push(took(&format!("each {size} dispatch in front of a pass, behind the wait"), &ahead));
                }
                rows
            })
            .collect()
    }

    fn triangles(&self, l: &ID3D12GraphicsCommandList7) {
        self.state(l);
        unsafe {
            l.SetPipelineState(&self.draws);
            (0..self.size.items).for_each(|_| l.DrawIndexedInstanced(3, TRIANGLES, 0, 0, 0));
        }
    }

    fn at_once(&self, sides: &[&Side]) -> f64 {
        self.median(|| unsafe {
            let value = self.fence.GetCompletedValue() + 1;
            for side in sides {
                side.queue.Wait(&self.fence, value).expect("held");
                side.queue.ExecuteCommandLists(&[Some(side.list.clone())]);
                side.queue.Signal(&side.done, value).expect("signalled");
            }
            std::thread::sleep(self.size.warm / 50);
            let start = Instant::now();
            self.fence.Signal(value).expect("let go");
            for side in sides {
                side.done.SetEventOnCompletion(value, HANDLE::default()).expect("landed");
            }
            let took = start.elapsed().as_secs_f64() * 1e9;
            self.still_there();
            took
        }) / f64::from(self.size.items)
    }

    fn handed(&self, second: Option<D3D12_COMMAND_LIST_TYPE>) -> f64 {
        let graphics = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let hops = self.size.lists.min(32);
        let other = second.map(|kind| self.side(kind, &|_| ()).queue);
        let queues = [&self.queue, other.as_ref().unwrap_or(&self.queue)];
        let kinds = [graphics, second.unwrap_or(graphics)];
        let turn: ID3D12Fence = unsafe { self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        let made: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList7)> = (0..=hops)
            .map(|i| unsafe {
                let kind = kinds[i as usize % 2];
                let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
                let l: ID3D12GraphicsCommandList7 = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
                self.ready(&l, false);
                if i == 0 {
                    self.mark(&l, 0);
                }
                l.Dispatch(1, 1, 1);
                if i == hops {
                    self.mark(&l, 1);
                }
                l.Close().expect("closed");
                (allocator, l)
            })
            .collect();
        self.median(|| unsafe {
            let start = turn.GetCompletedValue() + 1;
            for (i, (_, l)) in made.iter().enumerate() {
                let (queue, value) = (queues[i % 2], start + i as u64);
                queue.Wait(&turn, value).expect("held");
                queue.ExecuteCommandLists(&[Some(l.cast().expect("a list"))]);
                queue.Signal(&turn, value + 1).expect("signalled");
            }
            std::thread::sleep(self.size.warm / 50);
            turn.Signal(start).expect("let go");
            turn.SetEventOnCompletion(start + u64::from(hops) + 1, HANDLE::default()).expect("landed");
            self.still_there();
            self.ns()
        }) / f64::from(hops)
    }

    fn queues(&self) -> Vec<(&'static str, f64)> {
        let (graphics, compute) = (D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COMPUTE);
        let chain = self.side(graphics, &|l| self.chain(l, false));
        let draws = self.side(graphics, &|l| self.triangles(l));
        let beside = [graphics, compute].map(|kind| self.side(kind, &|l| self.chain(l, true)));
        let [on_graphics, on_compute] = &beside;
        let long = [graphics, compute].map(|kind| self.side(kind, &|l| self.lengthy(l)));
        [
            ("queues: a chain of a dispatch and a wait each, alone", vec![&chain]),
            ("queues: the same chain on a compute queue, alone", vec![on_compute]),
            ("queues: two chains at once, each on a graphics queue", vec![&chain, on_graphics]),
            ("queues: two chains at once, one of them on a compute queue", vec![&chain, on_compute]),
            ("queues: as many draws of 1,000 small triangles, alone", vec![&draws]),
            ("queues: the draws and a chain at once, each on a graphics queue", vec![&draws, on_graphics]),
            ("queues: the draws and a chain at once, the chain on a compute queue", vec![&draws, on_compute]),
            ("queues: long dispatches, one for 128 draws, a wait after each, alone on a compute queue", vec![&long[1]]),
            ("queues: the draws and the long dispatches at once, each on a graphics queue", vec![&draws, &long[0]]),
            ("queues: the draws and the long dispatches at once, these on a compute queue", vec![&draws, &long[1]]),
        ]
        .into_iter()
        .map(|(name, sides)| {
            self.warm();
            (name, self.at_once(&sides))
        })
        .chain(
            [
                ("queues: a list behind a signal and a wait, all on one graphics queue", None),
                ("queues: the same, every other list on a second graphics queue", Some(graphics)),
                ("queues: the same, every other list on a compute queue", Some(compute)),
            ]
            .map(|(name, second)| {
                self.warm();
                (name, self.handed(second))
            }),
        )
        .collect()
    }

    fn twinned(&self, l: &ID3D12GraphicsCommandList7) {
        let (read, filled) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
        unsafe {
            l.ResourceBarrier(&[transition(&self.depth, DEPTH, read), transition(&self.twin, WRITTEN, filled)]);
            l.CopyResource(&self.twin, &self.depth);
            l.ResourceBarrier(&[transition(&self.depth, read, filled), transition(&self.twin, filled, read)]);
            l.CopyResource(&self.depth, &self.twin);
            l.ResourceBarrier(&[transition(&self.depth, filled, DEPTH), transition(&self.twin, read, WRITTEN)]);
        }
    }

    fn drawn(&self, each: &dyn Fn(&ID3D12GraphicsCommandList7, u32)) -> u64 {
        self.run(|l| unsafe {
            let kind = D3D12_QUERY_TYPE_PIPELINE_STATISTICS;
            self.state(l);
            l.SetPipelineState(&self.draws);
            l.BeginQuery(&self.counts, kind, 0);
            (0..self.size.items).for_each(|i| each(l, i));
            l.EndQuery(&self.counts, kind, 0);
            l.ResolveQueryData(&self.counts, kind, 0, 1, &self.read, 0);
        });
        let [_, primitives] = self.answer();
        primitives
    }

    fn small_lists(&self, a_call: usize) -> f64 {
        let count = self.size.lists as usize;
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let made: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList7)> = (0..count)
            .map(|i| unsafe {
                let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
                let l: ID3D12GraphicsCommandList7 = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
                self.state(&l);
                l.SetPipelineState(&self.groups);
                if i == 0 {
                    self.mark(&l, 0);
                }
                l.Dispatch(1, 1, 1);
                if i + 1 == count {
                    self.mark(&l, 1);
                }
                l.Close().expect("closed");
                (allocator, l)
            })
            .collect();
        let lists: Vec<Option<ID3D12CommandList>> = made.iter().map(|(_, l)| Some(l.cast().expect("a list"))).collect();
        let calls: Vec<Vec<Option<ID3D12CommandList>>> = lists.chunks(a_call).map(<[_]>::to_vec).collect();
        self.median(|| {
            self.land(&calls);
            self.ns()
        }) / f64::from(self.size.lists)
    }

    fn roots(&self, l: &ID3D12GraphicsCommandList7, i: u32) {
        unsafe {
            let given = self.given.GetGPUVirtualAddress();
            l.SetGraphicsRootConstantBufferView(1, self.constants(u64::from(i)));
            l.SetGraphicsRootShaderResourceView(2, given + RECORDS + u64::from(i) * 4);
            l.SetGraphicsRoot32BitConstants(0, WORDS, [i; WORDS as usize].as_ptr().cast(), 0);
        }
    }

    fn another(&self, l: &ID3D12GraphicsCommandList7, i: u32) {
        unsafe {
            l.SetPipelineState(if i.is_multiple_of(2) { &self.others } else { &self.groups });
            l.SetComputeRoot32BitConstants(0, WORDS, [i; WORDS as usize].as_ptr().cast(), 0);
        }
    }

    fn warm(&self) {
        let start = Instant::now();
        while start.elapsed() < self.size.warm {
            self.run(|l| unsafe {
                self.state(l);
                l.SetPipelineState(&self.groups);
                (0..16).for_each(|_| l.Dispatch(65_535, 4, 1));
            });
        }
    }

    fn behind_draws(&self, wait: bool, work: &dyn Fn(&ID3D12GraphicsCommandList7)) -> f64 {
        self.warm();
        self.median(|| {
            self.run(|l| {
                self.mark(l, 0);
                self.triangles(l);
                if wait {
                    record_global(l, EVERYTHING);
                }
                work(l);
                self.mark(l, 1);
            });
            self.ns()
        }) / f64::from(self.size.items)
    }

    fn one_queue(&self) -> [(&'static str, f64); 6] {
        let chain = |l: &ID3D12GraphicsCommandList7| self.chain(l, true);
        let free = |l: &ID3D12GraphicsCommandList7| {
            self.ready(l, true);
            (0..self.size.items).for_each(|_| unsafe { l.Dispatch(FREE_GROUPS, 1, 1) });
        };
        [
            ("one queue: the draws, then the chain, no wait between them", self.behind_draws(false, &chain)),
            ("one queue: the draws, a wait of all, then the chain", self.behind_draws(true, &chain)),
            ("one queue: the draws, then as many dispatches of 64 groups, no wait at all", self.behind_draws(false, &free)),
            ("one queue: the draws, a wait of all, then those dispatches", self.behind_draws(true, &free)),
            ("one queue: the draws, then the long dispatches, no wait between them", self.behind_draws(false, &|l| self.lengthy(l))),
            ("one queue: the draws, a wait of all, then the long dispatches", self.behind_draws(true, &|l| self.lengthy(l))),
        ]
    }
}

type Each<'a> = Box<dyn Fn(&ID3D12GraphicsCommandList7, u32) + 'a>;

fn costs(bench: &Bench) -> Vec<(&'static str, f64)> {
    let (b, given) = (bench, &bench.given);
    let items = bench.size.items;
    let at = |i: u32| RECORDS + u64::from(i) * u64::from(RECORD);
    let all = |l: &ID3D12GraphicsCommandList7, i: u32, signature: &ID3D12CommandSignature, at: u64| {
        if i == 0 {
            unsafe { l.ExecuteIndirect(signature, items, given, at, None, 0) };
        }
    };
    let plain = |l: &ID3D12GraphicsCommandList7| unsafe { l.DrawIndexedInstanced(3, 1, 0, 0, 0) };
    let one = |l: &ID3D12GraphicsCommandList7, i: u32| unsafe { l.ExecuteIndirect(&b.draw, 1, given, at(i), None, 0) };
    let group = |l: &ID3D12GraphicsCommandList7| unsafe { l.Dispatch(1, 1, 1) };
    let copy = |l: &ID3D12GraphicsCommandList7, i: u32| unsafe {
        l.CopyBufferRegion(&b.written, u64::from(i % 128) * 256, given, RECORDS, 256);
    };
    let draws: Vec<(&'static str, u32, Each<'_>)> = vec![
        ("a draw", items, Box::new(move |l, _| plain(l))),
        ("a draw, its roots set", items, Box::new(move |l, i| { b.roots(l, i); plain(l); })),
        ("an indirect draw of one record", items, Box::new(one)),
        ("an indirect draw of one record, its roots set", items, Box::new(move |l, i| { b.roots(l, i); one(l, i); })),
        ("an indirect draw of one empty record", 0, Box::new(|l, _| unsafe { l.ExecuteIndirect(&b.draw, 1, given, EMPTY, None, 0) })),
        ("a record of one indirect draw of all", items, Box::new(|l, i| all(l, i, &b.draw, RECORDS))),
        ("a record of one indirect draw of all, roots in it", items, Box::new(|l, i| {
            all(l, i, &b.rooted, Bench::rooted_at(u64::from(items)));
        })),
    ];
    let shading = waits(SYNC_ALL_SHADING, SYNC_ALL_SHADING, ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS);
    let compute = waits(SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS);
    let clamp = waits(SYNC_COMPUTE_SHADING, SYNC_EXECUTE_INDIRECT, ACCESS_UNORDERED_ACCESS, ACCESS_INDIRECT_ARGUMENT);
    let into = waits(SYNC_ALL, SYNC_COPY, ACCESS_COMMON, ACCESS_COMMON);
    let out = waits(SYNC_COPY, SYNC_ALL, ACCESS_COPY_SOURCE | ACCESS_COPY_DEST, ACCESS_COMMON);
    let through = move |l: &ID3D12GraphicsCommandList7| unsafe { l.ExecuteIndirect(&b.dispatch, 1, given, GROUPS, None, 0) };
    let empty = move |l: &ID3D12GraphicsCommandList7| unsafe { l.ExecuteIndirect(&b.dispatch, 1, given, EMPTY, None, 0) };
    let groups: Vec<(&'static str, Each<'_>)> = vec![
        ("a dispatch of one group", Box::new(move |l, _| group(l))),
        ("a dispatch, another program and constants each time", Box::new(move |l, i| { b.another(l, i); group(l); })),
        ("an indirect dispatch of one group", Box::new(move |l, _| through(l))),
        ("an indirect dispatch, another program and constants each time", Box::new(move |l, i| { b.another(l, i); through(l); })),
        ("an empty indirect dispatch", Box::new(move |l, _| empty(l))),
        ("an empty indirect dispatch, another program and constants each time", Box::new(move |l, i| { b.another(l, i); empty(l); })),
        ("a dispatch, a wait of the compute stage", Box::new(move |l, _| { group(l); record_global(l, compute); })),
        ("a dispatch, a wait of every shading stage", Box::new(move |l, _| { group(l); record_global(l, shading); })),
        ("an indirect dispatch, a wait", Box::new(move |l, _| { through(l); record_global(l, compute); })),
        ("an indirect dispatch behind a clamp and its wait, a wait", Box::new(move |l, _| {
            group(l);
            record_global(l, clamp);
            through(l);
            record_global(l, compute);
        })),
        ("a copy of 256 bytes, no wait", Box::new(copy)),
        ("a dispatch, a copy of 256 bytes between two waits", Box::new(move |l, i| {
            group(l);
            record_global(l, into);
            copy(l, i);
            record_global(l, out);
        })),
        ("a dispatch, two waits", Box::new(move |l, _| {
            group(l);
            record_global(l, compute);
            record_global(l, compute);
        })),
        ("a dispatch, the same copy, its buffer's transition before the second wait", Box::new(move |l, i| {
            group(l);
            record_global(l, into);
            copy(l, i);
            unsafe { l.ResourceBarrier(&[transition(&b.written, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON)]) };
            record_global(l, out);
        })),
        ("a dispatch, four such copies, one call of two waits between two of them", Box::new(move |l, i| {
            group(l);
            record_global(l, into);
            for k in 0..4 {
                if k > 0 {
                    record_groups(l, &[out, into], &[]);
                }
                copy(l, 4 * i + k);
            }
            record_global(l, out);
        })),
        ("a dispatch, four such copies between two waits", Box::new(move |l, i| {
            group(l);
            record_global(l, into);
            (0..4).for_each(|k| copy(l, 4 * i + k));
            record_global(l, out);
        })),
        ("a dispatch, a draw, no wait", Box::new(move |l, _| {
            unsafe { l.SetPipelineState(&b.groups) };
            group(l);
            unsafe { l.SetPipelineState(&b.draws) };
            plain(l);
        })),
        ("a dispatch, a wait of all, a draw, a wait of all", Box::new(move |l, _| {
            unsafe { l.SetPipelineState(&b.groups) };
            group(l);
            record_global(l, EVERYTHING);
            unsafe { l.SetPipelineState(&b.draws) };
            plain(l);
            record_global(l, EVERYTHING);
        })),
    ];
    let (used, idle) = (ACCESS_UNORDERED_ACCESS, ACCESS_NO_ACCESS);
    let (from_use, into_use) = ([SYNC_ALL_SHADING, SYNC_NONE], [SYNC_NONE, SYNC_ALL_SHADING]);
    let written = LAYOUT_UNORDERED_ACCESS;
    let textures = [
        ("a dispatch, a texture let go of, its layout kept", b.slice(from_use, [used, idle], [written; 2], 0)),
        ("a dispatch, a texture let go of, its layout changed", b.slice(from_use, [used, idle], [written, LAYOUT_READ], 0)),
        ("a dispatch, a texture taken into use, discarded", {
            b.slice(into_use, [idle, used], [LAYOUT_UNDEFINED, written], FLAG_DISCARD)
        }),
        ("a dispatch, a texture taken into use, kept, no wait", b.slice(into_use, [idle, used], [LAYOUT_READ, written], 0)),
        ("a dispatch, a texture taken into use, kept, behind all work", {
            b.slice([SYNC_ALL, SYNC_ALL_SHADING], [ACCESS_COMMON, used], [LAYOUT_READ, written], 0)
        }),
    ];
    let mut costs = Vec::new();
    for (name, primitives, each) in &draws {
        assert_eq!(bench.drawn(each), u64::from(*primitives), "{name}");
        bench.warm();
        costs.push((*name, bench.cost(&bench.draws, items, each)));
    }
    for (name, each) in &groups {
        bench.warm();
        costs.push((*name, bench.cost(&bench.groups, items, each)));
    }
    for (name, entry) in textures {
        bench.warm();
        costs.push((name, bench.layouts(entry)));
    }
    bench.warm();
    let there_and_back = bench.cost(&bench.groups, bench.size.lists, &|l, _| bench.twinned(l));
    costs.push(("a depth texture of 1712x960 copied to its twin and back", there_and_back));
    for (name, a_call) in [("a list with one dispatch, all in one call", usize::MAX), ("a list with one dispatch, a call each", 1)] {
        bench.warm();
        costs.push((name, bench.small_lists(a_call)));
    }
    costs.extend(bench.queues());
    costs.extend(bench.one_queue());
    costs.extend(bench.passes());
    costs.extend(bench.woven());
    costs
}

pub(crate) fn errors(messages: &ID3D12InfoQueue) -> Vec<String> {
    said(messages, D3D12_MESSAGE_SEVERITY_ERROR)
}

fn said(messages: &ID3D12InfoQueue, least: D3D12_MESSAGE_SEVERITY) -> Vec<String> {
    let mut said = Vec::new();
    unsafe {
        for i in 0..messages.GetNumStoredMessages() {
            let mut len = 0usize;
            _ = messages.GetMessage(i, None, &mut len);
            let mut place = vec![0u64; len.div_ceil(8).max(1)];
            let place = place.as_mut_ptr().cast::<D3D12_MESSAGE>();
            messages.GetMessage(i, Some(place), &mut len).expect("a message");
            let message = &*place;
            if message.Severity.0 <= least.0 {
                let text = std::slice::from_raw_parts(message.pDescription.cast::<u8>(), message.DescriptionByteLength);
                said.push(String::from_utf8_lossy(text).into_owned());
            }
        }
    }
    said
}

fn text(rows: &[(String, f64)]) -> String {
    rows.iter().map(|(name, ns)| format!("{ns:10.1} ns  {name}\n")).collect()
}

fn checked() -> (Bench, ID3D12InfoQueue) {
    checked_at(Size { items: 16, lists: 4, runs: 1, warm: Duration::ZERO })
}

fn checked_at(size: Size) -> (Bench, ID3D12InfoQueue) {
    let mut debug: Option<ID3D12Debug> = None;
    unsafe {
        D3D12GetDebugInterface(&mut debug).expect("the debug layer");
        debug.expect("the debug layer").EnableDebugLayer();
    }
    let device = device(None);
    let messages = device.cast().expect("the debug layer's messages");
    (Bench::new(device, size), messages)
}

fn table(bench: &Bench) -> String {
    let costs = costs(bench);
    assert!(costs.iter().all(|(_, ns)| ns.is_finite() && *ns >= 0.0), "{costs:?}");
    costs.iter().map(|(name, ns)| format!("{ns:10.1} ns  {name}\n")).collect()
}

#[test]
fn every_case_draws_what_it_says() {
    let _alone = crate::host::software_device_alone();
    let bench = Bench::new(device(None), Size { items: 16, lists: 4, runs: 1, warm: Duration::ZERO });
    let table = table(&bench);
    assert_eq!(table.lines().count(), 89, "{table}");
}

#[test]
fn a_wait_is_counted_on_its_list_and_taken_once() {
    let _alone = crate::host::software_device_alone();
    let bench = Bench::new(device(None), Size { items: 1, lists: 1, runs: 1, warm: Duration::ZERO });
    let list: ID3D12GraphicsCommandList = bench.list.cast().expect("a list");
    super::count_wait(&bench.list);
    super::count_wait(&bench.list);
    assert_eq!(super::take_waits(&list), 2);
    assert_eq!(super::take_waits(&list), 0);
}

fn counted_draws(bench: &Bench) {
    let list: ID3D12GraphicsCommandList = bench.list.cast().expect("a list");
    let mut counted = super::drawn::Queries::new(&bench.device).expect("queries");
    let mut around: Option<ID3D12QueryHeap> = None;
    let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_OCCLUSION, Count: 1, NodeMask: 0 };
    unsafe { bench.device.CreateQueryHeap(&desc, &mut around) }.expect("a query heap");
    let around = around.expect("a query heap");
    let all = u64::from(SIDE * SIDE);
    for _ in 0..2 {
        counted.clear();
        bench.run(|l| unsafe {
            bench.state(l);
            l.SetPipelineState(&bench.draws);
            counted.turn(&list, Some(3));
            (0..4).for_each(|_| l.DrawIndexedInstanced(3, 1, 0, 0, 0));
            counted.turn(&list, None);
            l.SetPipelineState(&bench.pixels);
            l.BeginQuery(&around, D3D12_QUERY_TYPE_OCCLUSION, 0);
            l.DrawInstanced(3, 1, 0, 0);
            counted.turn(&list, Some(5));
            l.DrawInstanced(3, 1, 0, 0);
            l.EndQuery(&around, D3D12_QUERY_TYPE_OCCLUSION, 0);
            l.DrawInstanced(3, 1, 0, 0);
            counted.resolve(&list);
            l.ResolveQueryData(&around, D3D12_QUERY_TYPE_OCCLUSION, 0, 1, &bench.read, 0);
        });
        let made: Vec<_> = counted.read().collect();
        let [(3, small), (5, wide)] = made[..] else { panic!("{made:?}") };
        assert_eq!((small.vertices, small.triangles, small.left), (12, 4, 4));
        assert_eq!((wide.triangles, wide.kept), (2, 2 * all));
        assert!((2 * all..3 * all).contains(&wide.pixels), "{} pixel programs run for {} pixels", wide.pixels, 2 * all);
        assert_eq!(bench.answer(), [2 * all], "the title's own query, open across a mark");
    }
}

#[test]
fn what_draws_make_is_counted_with_their_mark() {
    let _alone = crate::host::software_device_alone();
    counted_draws(&Bench::new(device(None), Size { items: 1, lists: 1, runs: 1, warm: Duration::ZERO }));
}

#[test]
#[ignore = "the same with Direct3D's control layer, run alone with --ignored"]
fn the_control_layer_says_nothing_of_the_counts_of_draws() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    counted_draws(&bench);
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_each_thing_costs_the_card() {
    let card = chosen();
    let items = if card == 0 { 4096 } else { 512 };
    let bench = Bench::new(device(Some(card)), Size { items, lists: 256, runs: 9, warm: Duration::from_millis(150) });
    let table = table(&bench);
    let card = super::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{table}right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}

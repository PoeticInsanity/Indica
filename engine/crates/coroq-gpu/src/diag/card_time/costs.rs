// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_12_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, s};

use crate::host::{compile, root_param_constants, root_param_descriptor, root_signature_from_params};
use crate::submission::barriers::{
    ACCESS_COMMON, ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, ACCESS_INDIRECT_ARGUMENT, ACCESS_UNORDERED_ACCESS, GlobalBarrier,
    SYNC_ALL, SYNC_ALL_SHADING, SYNC_COMPUTE_SHADING, SYNC_COPY, SYNC_EXECUTE_INDIRECT, record_global,
};

const SIDE: u32 = 256;
const WORDS: u32 = 8;
const RECORD: u32 = size_of::<D3D12_DRAW_INDEXED_ARGUMENTS>() as u32;
const ROOTED: u32 = 3 * size_of::<u64>() as u32 + RECORD;
const INDICES: u64 = 0;
const GROUPS: u64 = 64;
const EMPTY: u64 = 128;
const RECORDS: u64 = 4096;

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
[numthreads(64, 1, 1)]
void cs(uint id : SV_DispatchThreadID) { written.Store((id & 1023u) * 4u, id + words[0].x); }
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
    groups: ID3D12PipelineState,
    targets: ID3D12DescriptorHeap,
    _target: ID3D12Resource,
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

fn waits(from: u32, to: u32, before: u32, after: u32) -> GlobalBarrier {
    GlobalBarrier { sync: [from, to], access: [before, after] }
}

const EVERYTHING: GlobalBarrier = GlobalBarrier { sync: [SYNC_ALL, SYNC_ALL], access: [ACCESS_COMMON, ACCESS_COMMON] };

fn device(card: bool) -> ID3D12Device {
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 = if card {
            factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).expect("a card")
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
            let draws = crate::presentation::planes::make_pipeline(&device, &root, format, false, &vs, &ps).expect("a pipeline");
            let groups = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: cs.as_ptr().cast(), BytecodeLength: cs.len() },
                    ..Default::default()
                })
                .expect("a pipeline");
            let targets: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .expect("a heap");
            let mut target: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                        Width: u64::from(SIDE),
                        Height: SIDE,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        Format: format,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    None,
                    &mut target,
                )
                .expect("a target");
            let target = target.expect("a target");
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
            let bench = Self {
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
                groups,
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

    fn land(&self, lists: &[Vec<Option<ID3D12CommandList>>]) {
        unsafe {
            for call in lists {
                self.queue.ExecuteCommandLists(call);
            }
            let value = self.fence.GetCompletedValue() + 1;
            self.queue.Signal(&self.fence, value).expect("signalled");
            self.fence.SetEventOnCompletion(value, HANDLE::default()).expect("landed");
            self.device.GetDeviceRemovedReason().expect("the device is there");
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

    fn cost(&self, pipeline: &ID3D12PipelineState, each: &dyn Fn(&ID3D12GraphicsCommandList7, u32)) -> f64 {
        self.median(|| {
            self.run(|l| {
                self.state(l);
                unsafe { l.SetPipelineState(pipeline) };
                self.mark(l, 0);
                (0..self.size.items).for_each(|i| each(l, i));
                self.mark(l, 1);
            });
            self.ns()
        }) / f64::from(self.size.items)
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
    let groups: Vec<(&'static str, Each<'_>)> = vec![
        ("a dispatch of one group", Box::new(move |l, _| group(l))),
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
    ];
    let mut costs = Vec::new();
    for (name, primitives, each) in &draws {
        assert_eq!(bench.drawn(each), u64::from(*primitives), "{name}");
        bench.warm();
        costs.push((*name, bench.cost(&bench.draws, each)));
    }
    for (name, each) in &groups {
        bench.warm();
        costs.push((*name, bench.cost(&bench.groups, each)));
    }
    for (name, a_call) in [("a list with one dispatch, all in one call", usize::MAX), ("a list with one dispatch, a call each", 1)] {
        bench.warm();
        costs.push((name, bench.small_lists(a_call)));
    }
    costs
}

fn table(bench: &Bench) -> String {
    let costs = costs(bench);
    assert!(costs.iter().all(|(_, ns)| ns.is_finite() && *ns >= 0.0), "{costs:?}");
    costs.iter().map(|(name, ns)| format!("{ns:10.1} ns  {name}\n")).collect()
}

#[test]
fn every_case_draws_what_it_says() {
    let _alone = crate::host::software_device_alone();
    let bench = Bench::new(device(false), Size { items: 16, lists: 4, runs: 1, warm: Duration::ZERO });
    let table = table(&bench);
    assert_eq!(table.lines().count(), 16, "{table}");
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_each_thing_costs_the_card() {
    let bench = Bench::new(device(true), Size { items: 4096, lists: 256, runs: 9, warm: Duration::from_millis(150) });
    let table = table(&bench);
    let card = super::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{table}right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}

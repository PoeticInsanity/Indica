// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::starts::a_second;
use super::*;

const WIDE: u32 = 864;
const HIGH: u32 = 480;
const TILE: u32 = 16;
const LAYER: u32 = WIDE * HIGH * 64;
const MAP: u32 = 2048;
const ROW: u32 = 33;
const FACES: u32 = 2 * (ROW - 1) * (ROW - 1);
const COPIES: u32 = 4;
const WEIGHTS: u64 = 0;
const BONES: u64 = 16 << 10;
const MESH: u64 = 32 << 10;
const CORNERS: u64 = 96 << 10;
const GIVEN: u64 = 128 << 10;
const ASIDE: u64 = 1 << 20;
const PARTS: u32 = 16;
const MARKS: usize = PARTS as usize + 1;
const SIDE_MS: f64 = 3.5;
const STEP_MS: f64 = 0.055;
const PIXELS_MS: f64 = 0.024;
const COMPUTE_MS: f64 = 0.038;
const DEPTH_MS: f64 = 0.04;
const SET_UP: &str = "COROQ_COST_QUEUES";

const SOURCE: &str = "
cbuffer Words : register(b0) { uint4 words[2]; };
cbuffer Constants : register(b1) { float4x4 matrices[144]; };
ByteAddressBuffer mesh : register(t0);
RWByteAddressBuffer layers : register(u0);
groupshared float4 held[1296];
uint spot(uint2 at, uint from) {
    uint2 inside = min(at, words[0].xy - 1);
    return from + (inside.y * words[0].x + inside.x) * 64;
}
[numthreads(16, 16, 1)]
void network(uint2 at : SV_DispatchThreadID, uint2 group : SV_GroupID, uint mine : SV_GroupIndex) {
    [loop] for (uint i = mine; i < 324; i += 256) {
        uint from = spot(group * 16 + uint2(i % 18, i / 18), words[0].z);
        [unroll] for (uint a = 0; a < 4; a++) { held[i * 4 + a] = asfloat(layers.Load4(from + 16 * a)); }
    }
    GroupMemoryBarrierWithGroupSync();
    uint2 here = at - group * 16;
    float4 sum[4] = { (float4)0, (float4)0, (float4)0, (float4)0 };
    [loop] for (uint n = 0; n < 9; n++) {
        uint beside = ((here.y + n / 3) * 18 + here.x + n % 3) * 4;
        [unroll] for (uint b = 0; b < 4; b++) {
            float4 v = held[beside + b];
            [unroll] for (uint c = 0; c < 4; c++) { sum[c] += mul(v, matrices[16 * n + 4 * b + c]); }
        }
    }
    uint to = spot(at, words[0].w);
    [unroll] for (uint d = 0; d < 4; d++) {
        layers.Store4(to + 16 * d, asuint(saturate(sum[d] + frac(float(at.x * 7 + at.y * 13 + d) * 0.137f))));
    }
}
float4 shadow(uint id : SV_VertexID, uint copy : SV_InstanceID) : SV_Position {
    float4 place = asfloat(mesh.Load4(id * 32));
    float4 share = asfloat(mesh.Load4(id * 32 + 16));
    float3 p = 0.0f;
    [unroll] for (uint i = 0; i < 4; i++) { p += share[i] * mul(float4(place.xyz, 1.0f), matrices[i]).xyz; }
    float2 at = asfloat(words[0].xy) + float2(copy & 1, copy >> 1) * 0.11f;
    return float4(p.xy * 0.05f + at, 0.2f + p.z * 0.1f + copy * 0.05f, 1.0f);
}
";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Net {
    Memory,
    Maths,
}

const NETS: [(Net, &str); 2] =
    [(Net::Memory, "a network that reads and writes memory"), (Net::Maths, "a network of maths alone")];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pass {
    Depth,
    Compute,
    Pixels,
}

pub(super) const ROUND: [Pass; 7] =
    [Pass::Depth, Pass::Compute, Pass::Pixels, Pass::Compute, Pass::Pixels, Pass::Compute, Pass::Pixels];

#[derive(Clone, Copy)]
enum What {
    Shadows,
    Mixed,
    Only(Pass),
    Network(Net),
    Behind(Net),
    Woven(Net),
}

impl What {
    fn place(self) -> usize {
        usize::from(matches!(self, What::Network(_)))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Work {
    pub(super) rows: u32,
    pub(super) layers: u32,
    pub(super) groups: u32,
    pub(super) links: u32,
    pub(super) draws: u32,
    pub(super) few: u32,
    pub(super) screen: u32,
    pub(super) sheets: u32,
    pub(super) passes: u32,
}

impl Work {
    pub(super) const fn small() -> Self {
        Self { rows: 2 * TILE, layers: 18, groups: 16, links: 18, draws: 40, few: 2, screen: 16, sheets: 1, passes: 21 }
    }

    fn steps(self, net: Net) -> u32 {
        if net == Net::Memory { self.layers } else { self.links }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SetUp {
    One,
    OneHigh,
    SecondIdle,
    Engine,
    EngineHigh,
    OnTheSecond,
}

const SET_UPS: [(SetUp, &str, &str); 6] = [
    (SetUp::One, "a", "one graphics queue"),
    (SetUp::OneHigh, "b", "one graphics queue, the compute queue of high priority"),
    (SetUp::SecondIdle, "c", "two graphics queues, the second one idle"),
    (SetUp::Engine, "d", "the engine's queues: two graphics, one copy, a third graphics of high priority, copying in the middle"),
    (SetUp::EngineHigh, "e", "the engine's queues, the compute queue of high priority"),
    (SetUp::OnTheSecond, "f", "two graphics queues, the shadows on the second one"),
];

struct Seen {
    total: f64,
    marks: Vec<Vec<f64>>,
}

pub(super) struct Scene<'a> {
    bench: &'a Bench,
    shadow: ID3D12PipelineState,
    network: ID3D12PipelineState,
    given: ID3D12Resource,
    memory: ID3D12Resource,
    aside: [ID3D12Resource; 2],
    _map: ID3D12Resource,
    views: ID3D12DescriptorHeap,
    marks: ID3D12QueryHeap,
    reads: [ID3D12Resource; 2],
    pub(super) work: Work,
}

fn content() -> Vec<u8> {
    let mut content = vec![0u8; GIVEN as usize];
    let mut put = |at: u64, values: &[f32]| {
        for (i, value) in values.iter().enumerate() {
            content[at as usize + 4 * i..][..4].copy_from_slice(&value.to_le_bytes());
        }
    };
    let weights: Vec<f32> = (0..144 * 16).map(|i| ((i * 37 % 31) as f32 - 15.0) / 600.0).collect();
    put(WEIGHTS, &weights);
    for bone in 0..4u16 {
        let (s, c) = (f32::from(bone) * 0.1 - 0.15).sin_cos();
        let turned = [c, -s, 0.0, 0.0, s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        put(BONES + 64 * u64::from(bone), &turned);
    }
    let middle = (ROW - 1) as f32 / 2.0;
    for i in 0..ROW * ROW {
        let (x, y) = (i % ROW, i / ROW);
        let rise = ((x * 7 + y * 13) % 17) as f32 / 17.0;
        let corner = [x as f32 / middle - 1.0, y as f32 / middle - 1.0, rise, 0.0, 0.25, 0.25, 0.25, 0.25];
        put(MESH + 32 * u64::from(i), &corner);
    }
    let corners = (0..(ROW - 1) * (ROW - 1)).flat_map(|i| {
        let at = i / (ROW - 1) * ROW + i % (ROW - 1);
        [at, at + 1, at + ROW, at + ROW, at + 1, at + ROW + 1]
    });
    for (i, corner) in corners.enumerate() {
        content[CORNERS as usize + 2 * i..][..2].copy_from_slice(&(corner as u16).to_le_bytes());
    }
    content
}

pub(super) fn queue(bench: &Bench, kind: D3D12_COMMAND_LIST_TYPE, priority: D3D12_COMMAND_QUEUE_PRIORITY) -> ID3D12CommandQueue {
    let desc = D3D12_COMMAND_QUEUE_DESC { Type: kind, Priority: priority.0, ..Default::default() };
    unsafe { bench.device.CreateCommandQueue(&desc) }.expect("a queue")
}

pub(super) fn card_of(device: &ID3D12Device) -> String {
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(device.GetAdapterLuid()).expect("a card");
        let name = adapter.GetDesc1().expect("a description").Description;
        String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())])
    }
}

impl<'a> Scene<'a> {
    pub(super) fn new(bench: &'a Bench, work: Work) -> Self {
        let device = &bench.device;
        let code = |entry, target| compile(SOURCE, entry, target).expect("a shader");
        let (vs, cs) = (code(s!("shadow"), s!("vs_5_1")), code(s!("network"), s!("cs_5_1")));
        let given = buffer(device, D3D12_HEAP_TYPE_DEFAULT, GIVEN);
        let upload = buffer(device, D3D12_HEAP_TYPE_UPLOAD, GIVEN);
        unsafe {
            let (mut mapped, content) = (std::ptr::null_mut(), content());
            upload.Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(content.as_ptr(), mapped.cast(), content.len());
            upload.Unmap(0, None);
            bench.run(|l| l.CopyBufferRegion(&given, 0, &upload, 0, GIVEN));
            let shadow = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&bench.root),
                VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs.as_ptr().cast(), BytecodeLength: vs.len() },
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
                    DepthEnable: true.into(),
                    DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL,
                    DepthFunc: D3D12_COMPARISON_FUNC_LESS,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                DSVFormat: DXGI_FORMAT_D32_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            let network = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&bench.root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: cs.as_ptr().cast(), BytecodeLength: cs.len() },
                ..Default::default()
            };
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .expect("a heap");
            let flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
            let map = texture(device, [MAP, MAP, 1], DXGI_FORMAT_D32_FLOAT, flags, DEPTH);
            device.CreateDepthStencilView(&map, None, views.GetCPUDescriptorHandleForHeapStart());
            let mut marks: Option<ID3D12QueryHeap> = None;
            let times = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2 * MARKS as u32, NodeMask: 0 };
            device.CreateQueryHeap(&times, &mut marks).expect("a query heap");
            Self {
                bench,
                shadow: device.CreateGraphicsPipelineState(&shadow).expect("a pipeline"),
                network: device.CreateComputePipelineState(&network).expect("a pipeline"),
                given,
                memory: buffer(device, D3D12_HEAP_TYPE_DEFAULT, 2 * u64::from(LAYER)),
                aside: [0, 1].map(|_| buffer(device, D3D12_HEAP_TYPE_DEFAULT, ASIDE)),
                _map: map,
                views,
                marks: marks.expect("a query heap"),
                reads: [0, 1].map(|_| buffer(device, D3D12_HEAP_TYPE_READBACK, 8 * MARKS as u64)),
                work,
            }
        }
    }

    fn given(&self, at: u64) -> u64 {
        unsafe { self.given.GetGPUVirtualAddress() + at }
    }

    pub(super) fn clear(&self, l: &ID3D12GraphicsCommandList7) {
        let view = unsafe { self.views.GetCPUDescriptorHandleForHeapStart() };
        unsafe { l.ClearDepthStencilView(view, D3D12_CLEAR_FLAG_DEPTH, 1.0, 0, None) };
    }

    fn shadows(&self, l: &ID3D12GraphicsCommandList7, from: u32, to: u32) {
        if from >= to {
            return;
        }
        let side = MAP as f32;
        unsafe {
            l.SetGraphicsRootSignature(&self.bench.root);
            l.SetPipelineState(&self.shadow);
            l.SetGraphicsRootConstantBufferView(1, self.given(BONES));
            l.SetGraphicsRootShaderResourceView(2, self.given(MESH));
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            l.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW {
                BufferLocation: self.given(CORNERS),
                SizeInBytes: 6 * FACES,
                Format: DXGI_FORMAT_R16_UINT,
            }));
            l.RSSetViewports(&[D3D12_VIEWPORT { Width: side, Height: side, MaxDepth: 1.0, ..Default::default() }]);
            l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: MAP as i32, bottom: MAP as i32 }]);
            l.OMSetRenderTargets(0, None, false, Some(&self.views.GetCPUDescriptorHandleForHeapStart()));
            for i in from..to {
                let place = [0.618_034, 0.754_877_7].map(|step: f32| (i as f32 * step).fract() * 1.6 - 0.9);
                l.SetGraphicsRoot32BitConstants(0, 2, place.as_ptr().cast(), 0);
                l.DrawIndexedInstanced(3 * FACES, COPIES, 0, 0, 0);
            }
        }
    }

    pub(super) fn step(&self, l: &ID3D12GraphicsCommandList7, net: Net, i: u32) {
        if net == Net::Memory {
            let [from, to] = if i % 2 == 0 { [0, LAYER] } else { [LAYER, 0] };
            unsafe {
                l.SetComputeRootSignature(&self.bench.root);
                l.SetPipelineState(&self.network);
                l.SetComputeRoot32BitConstants(0, 4, [WIDE, self.work.rows, from, to].as_ptr().cast(), 0);
                l.SetComputeRootConstantBufferView(1, self.given(WEIGHTS));
                l.SetComputeRootUnorderedAccessView(4, self.memory.GetGPUVirtualAddress());
                l.Dispatch(WIDE / TILE, self.work.rows / TILE, 1);
            }
        } else {
            let mut words = [0u32; WORDS as usize];
            words[1] = STEPS;
            unsafe {
                l.SetComputeRootSignature(&self.bench.root);
                l.SetPipelineState(&self.bench.long);
                l.SetComputeRoot32BitConstants(0, WORDS, words.as_ptr().cast(), 0);
                l.SetComputeRootUnorderedAccessView(4, self.memory.GetGPUVirtualAddress());
                l.Dispatch(self.work.groups, 1, 1);
            }
        }
        record_global(l, waits(SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS));
    }

    pub(super) fn pass(&self, l: &ID3D12GraphicsCommandList7, pass: Pass, i: u32) {
        match pass {
            Pass::Depth => self.shadows(l, self.work.few * i, self.work.few * (i + 1)),
            Pass::Compute => {
                self.bench.ready(l, false);
                unsafe {
                    l.SetComputeRoot32BitConstant(0, SCREEN_STEPS, 1);
                    l.SetPipelineState(&self.bench.long);
                    l.Dispatch(self.work.screen, 1, 1);
                }
            }
            Pass::Pixels => {
                self.bench.state(l);
                unsafe {
                    l.SetGraphicsRoot32BitConstant(0, SCREEN_STEPS, 1);
                    l.SetPipelineState(&self.bench.pixels);
                    l.DrawIndexedInstanced(3, self.work.sheets, 0, 0, 0);
                }
            }
        }
        record_global(l, EVERYTHING);
    }

    fn marked(&self, l: &ID3D12GraphicsCommandList7, place: usize, count: u32, each: &dyn Fn(u32, u32)) {
        let kind = D3D12_QUERY_TYPE_TIMESTAMP;
        let first = (place * MARKS) as u32;
        for part in 0..PARTS {
            unsafe { l.EndQuery(&self.marks, kind, first + part) };
            each(count * part / PARTS, count * (part + 1) / PARTS);
        }
        record_global(l, EVERYTHING);
        unsafe {
            l.EndQuery(&self.marks, kind, first + PARTS);
            l.ResolveQueryData(&self.marks, kind, first, MARKS as u32, &self.reads[place], 0);
        }
    }

    fn told(&self, place: usize) -> [u64; MARKS] {
        let mut told = [0u64; MARKS];
        unsafe {
            let mut mapped = std::ptr::null_mut();
            self.reads[place].Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(mapped.cast::<u64>(), told.as_mut_ptr(), MARKS);
            self.reads[place].Unmap(0, None);
        }
        told
    }

    fn made(&self, queue: &ID3D12CommandQueue, what: What) -> Side {
        let draws = self.work.draws;
        self.bench.on(queue.clone(), &|l| match what {
            What::Shadows => {
                self.clear(l);
                self.marked(l, what.place(), draws, &|from, to| self.shadows(l, from, to));
            }
            What::Mixed => {
                self.clear(l);
                self.marked(l, what.place(), self.work.passes, &|from, to| {
                    (from..to).for_each(|i| self.pass(l, ROUND[i as usize % ROUND.len()], i));
                });
            }
            What::Only(pass) => {
                self.clear(l);
                self.marked(l, what.place(), PARTS, &|from, to| (from..to).for_each(|i| self.pass(l, pass, i)));
            }
            What::Network(net) => {
                let steps = self.work.steps(net);
                self.marked(l, what.place(), steps, &|from, to| (from..to).for_each(|i| self.step(l, net, i)));
            }
            What::Behind(net) => {
                self.clear(l);
                self.marked(l, what.place(), draws + self.work.steps(net), &|from, to| {
                    self.shadows(l, from.min(draws), to.min(draws));
                    (from.max(draws)..to.max(draws)).for_each(|i| self.step(l, net, i - draws));
                });
            }
            What::Woven(net) => {
                let steps = self.work.steps(net);
                self.clear(l);
                self.marked(l, what.place(), steps, &|from, to| {
                    for i in from..to {
                        self.shadows(l, draws * i / steps, draws * (i + 1) / steps);
                        self.step(l, net, i);
                    }
                });
            }
        })
    }

    fn once(&self, sides: &[(&Side, What)], copying: Option<&Side>) -> Seen {
        let bench = self.bench;
        unsafe {
            let value = bench.fence.GetCompletedValue() + 1;
            for (side, _) in sides {
                side.queue.Wait(&bench.fence, value).expect("held");
                side.queue.ExecuteCommandLists(&[Some(side.list.clone())]);
                side.queue.Signal(&side.done, value).expect("signalled");
            }
            std::thread::sleep(bench.size.warm / 50);
            bench.fence.Signal(value).expect("let go");
            if let Some(side) = copying {
                let start = Instant::now();
                while start.elapsed().as_secs_f64() * 1e3 < SIDE_MS / 2.0 {
                    std::hint::spin_loop();
                }
                side.queue.ExecuteCommandLists(&[Some(side.list.clone())]);
                side.queue.Signal(&side.done, value).expect("signalled");
                side.done.SetEventOnCompletion(value, HANDLE::default()).expect("landed");
            }
            for (side, _) in sides {
                side.done.SetEventOnCompletion(value, HANDLE::default()).expect("landed");
            }
            bench.still_there();
            let second = a_second() as f64;
            let mut marks: Vec<Vec<f64>> = sides
                .iter()
                .map(|(side, what)| {
                    let (mut card, mut here) = (0, 0);
                    side.queue.GetClockCalibration(&mut card, &mut here).expect("both clocks");
                    let each = 1e3 / side.queue.GetTimestampFrequency().expect("a frequency") as f64;
                    let since = |&at: &u64| here as f64 * 1e3 / second - card.saturating_sub(at) as f64 * each;
                    self.told(what.place()).iter().map(since).collect()
                })
                .collect();
            let first = marks.iter().map(|marks| marks[0]).fold(f64::INFINITY, f64::min);
            marks.iter_mut().flatten().for_each(|at| *at -= first);
            Seen { total: marks.iter().map(|marks| marks[MARKS - 1]).fold(0.0, f64::max), marks }
        }
    }

    fn seen(&self, sides: &[(&Side, What)], copying: Option<&Side>) -> Seen {
        self.bench.warm();
        let mut all: Vec<Seen> = (0..self.bench.size.runs).map(|_| self.once(sides, copying)).collect();
        all.sort_by(|a, b| a.total.total_cmp(&b.total));
        all.swap_remove(all.len() / 2)
    }

    fn length(&self, queue: &ID3D12CommandQueue, what: What) -> f64 {
        self.seen(&[(&self.made(queue, what), what)], None).total
    }

    pub(super) fn fit(&mut self) {
        let bench = self.bench;
        let each = |scene: &Self, what: What, count: u32| scene.length(&bench.queue, what) / f64::from(count);
        let [memory, maths] = [Net::Memory, Net::Maths].map(What::Network);
        self.work = Work { rows: HIGH, layers: 8, groups: 1024, links: 8, draws: 256, few: 16, screen: 1024, ..Work::small() };
        let rows = f64::from(HIGH) * (STEP_MS / each(self, memory, 8)).min(1.0);
        let groups = 1024.0 * STEP_MS / each(self, maths, 8);
        self.work.rows = (rows as u32).next_multiple_of(TILE).clamp(TILE, HIGH);
        self.work.groups = (groups as u32).clamp(64, 32_768);
        (self.work.layers, self.work.links) = (16, 16);
        let counted = |ms: f64, most: u32| ((SIDE_MS / ms).ceil() as u32).clamp(PARTS, most);
        let layers = counted(each(self, memory, 16), 512);
        let links = counted(each(self, maths, 16), 512);
        let draws = counted(each(self, What::Shadows, 256), 16_384);
        let sized = |now: u32, ms: f64, pass: Pass, most: u32| {
            ((f64::from(now) * ms / each(self, What::Only(pass), PARTS)).round() as u32).clamp(1, most)
        };
        let screen = sized(1024, COMPUTE_MS, Pass::Compute, 65_535);
        let sheets = sized(1, PIXELS_MS, Pass::Pixels, 1024);
        let few = sized(16, DEPTH_MS, Pass::Depth, 1024);
        self.work = Work { layers, links, draws, few, screen, sheets, ..self.work };
        self.work.passes = 7 * PARTS;
        self.work.passes = counted(each(self, What::Mixed, 7 * PARTS), 4096).next_multiple_of(ROUND.len() as u32);
    }

    fn table(&self, set_up: SetUp) -> String {
        let bench = self.bench;
        let (graphics, compute) = (D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COMPUTE);
        let (usual, high) = (D3D12_COMMAND_QUEUE_PRIORITY_NORMAL, D3D12_COMMAND_QUEUE_PRIORITY_HIGH);
        let engine = matches!(set_up, SetUp::Engine | SetUp::EngineHigh);
        let raised = matches!(set_up, SetUp::OneHigh | SetUp::EngineHigh);
        let second = (engine || matches!(set_up, SetUp::SecondIdle | SetUp::OnTheSecond)).then(|| queue(bench, graphics, usual));
        let copies = engine.then(|| queue(bench, D3D12_COMMAND_LIST_TYPE_COPY, usual));
        let copying = engine.then(|| {
            let [from, to] = &self.aside;
            bench.on(queue(bench, graphics, high), &|l| unsafe { l.CopyBufferRegion(to, 0, from, 0, ASIDE) })
        });
        let beside = queue(bench, compute, if raised { high } else { usual });
        let main = second.as_ref().filter(|_| set_up == SetUp::OnTheSecond).unwrap_or(&bench.queue);
        let shadows = self.made(main, What::Shadows);
        let mixed = self.made(main, What::Mixed);
        let firsts = [("the shadows", &shadows, What::Shadows), ("the mixed frame", &mixed, What::Mixed)];
        let alone = || {
            let seen = |side, what| [None, copying.as_ref()].map(|copying| self.seen(&[(side, what)], copying).total);
            firsts.map(|(_, side, what)| seen(side, what))
        };
        let mut table = String::new();
        for (net, name) in NETS {
            let before = alone();
            let network = What::Network(net);
            let side = self.made(&beside, network);
            let own = self.seen(&[(&side, network)], None).total;
            let both = self.seen(&[(&shadows, What::Shadows), (&side, network)], copying.as_ref());
            let whole = self.seen(&[(&mixed, What::Mixed), (&side, network)], copying.as_ref());
            let [behind, woven] = [What::Behind(net), What::Woven(net)].map(|what| self.length(main, what));
            let after = alone();
            let [[shadows, beside_copy], [_, frame_copy]] =
                [0, 1].map(|what| [0, 1].map(|copied| f64::midpoint(before[what][copied], after[what][copied])));
            table += &format!("{name}: {own:.2} ms alone\n");
            for ((who, ..), (before, after)) in firsts.iter().zip(before.iter().zip(&after)) {
                let [[a, b], [c, d]] = [before, after];
                let told = if copying.is_some() { "with the third queue's copy" } else { "once more" };
                let more = f64::midpoint(b - a, d - c);
                table += &format!("  {who} alone: {a:.2} and {c:.2} ms; {told} {b:.2} and {d:.2}, {more:+.2}\n");
            }
            let mut row = |how: &str, total: f64, first: f64| {
                let hidden = 100.0 * (first + own - total) / first.min(own);
                table += &format!("  {total:6.2} ms, {hidden:4.0} % of the shorter one hidden: {how}\n");
            };
            row("the network on the compute queue, the shadows at once", both.total, beside_copy);
            row("the network on the compute queue, the mixed frame at once", whole.total, frame_copy);
            row("one queue, the network behind the shadows", behind, shadows);
            row("one queue, a step of the network behind every stretch of the shadows", woven, shadows);
            for (what, seen) in [("shadows", &both), ("mixed frame", &whole)] {
                for (who, marks) in [what, "network"].iter().zip(&seen.marks) {
                    let marks: Vec<String> = marks.iter().map(|at| format!("{at:.2}")).collect();
                    table += &format!("  {what} and network at once, the {who} by sixteenths, ms: {}\n", marks.join(" "));
                }
            }
        }
        drop((second, copies));
        table
    }

    fn draws_and_computes(&self) {
        let (bench, kind) = (self.bench, D3D12_QUERY_TYPE_PIPELINE_STATISTICS);
        bench.run(|l| unsafe {
            self.clear(l);
            l.BeginQuery(&bench.counts, kind, 0);
            self.shadows(l, 0, self.work.draws);
            l.EndQuery(&bench.counts, kind, 0);
            l.ResolveQueryData(&bench.counts, kind, 0, 1, &bench.read, 0);
        });
        let [_, given, _, _, _, _, kept] = bench.answer();
        assert_eq!(given, u64::from(self.work.draws * COPIES * FACES));
        assert!(kept > given / 2, "{kept} of {given} triangles kept");
        let steps = 2 * self.work.layers.div_ceil(2);
        bench.run(|l| (0..steps).for_each(|i| self.step(l, Net::Memory, i)));
        bench.run(|l| unsafe { l.CopyBufferRegion(&bench.read, 0, &self.memory, 0, 64) });
        let texel = bench.answer::<8>().map(|two| [two as u32, (two >> 32) as u32].map(f32::from_bits));
        let texel = texel.as_flattened();
        assert!(texel.iter().all(|v| (0.0..=1.0).contains(v)) && texel.iter().any(|v| *v > 0.0), "{texel:?}");
    }
}

#[test]
#[ignore = "runs every set-up of queues on the software card, run alone with --ignored --nocapture"]
fn every_set_up_of_queues_runs_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    let scene = Scene::new(&bench, Work::small());
    scene.draws_and_computes();
    for (set_up, letter, name) in SET_UPS {
        let table = scene.table(set_up);
        println!("{letter}. {name}\n{table}");
        assert_eq!(table.lines().count(), 22, "{table}");
    }
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
}

#[test]
#[ignore = "times the card for a few seconds, a process for each set-up, run alone with --ignored --nocapture"]
fn what_a_compute_queue_hides_behind_the_shadows() {
    let asked = std::env::var(SET_UP).unwrap_or_else(|_| "a".to_owned());
    let (set_up, letter, name) = SET_UPS.into_iter().find(|(_, letter, _)| *letter == asked).expect("a to f");
    let bench = Bench::new(device(Some(chosen())), Size { items: 64, lists: 4, runs: 15, warm: Duration::from_millis(150) });
    let mut scene = Scene::new(&bench, Work::small());
    scene.fit();
    let Work { rows, layers, groups, links, draws, few, screen, sheets, passes } = scene.work;
    println!("{}, {letter}. {name}", card_of(&bench.device));
    println!("{draws} draws of {COPIES} x {FACES} triangles; {layers} layers of {WIDE}x{rows}; {links} steps of {groups} groups");
    println!("mixed: {passes} passes, {few} such draws, {screen} groups or {sheets} sheets of pixels, a wait after each");
    print!("{}", scene.table(set_up));
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::any::Any;
use std::cell::Cell;
use std::mem::transmute_copy;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, s};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Memory::{
    CreateFileMapping2, MEM_COMMIT, MEM_RESERVE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile3, PAGE_READONLY,
    PAGE_READWRITE, PAGE_WRITECOMBINE, SEC_COMMIT, SEC_WRITECOMBINE, UnmapViewOfFile2, VirtualAlloc2,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::*;
use crate::host::{compile, root_param_constants, root_param_descriptor};

const PIECE: u64 = 8 << 10;
const PIECES: u32 = 8192;
const COLUMNS: u16 = 24;
const ROWS: u16 = 8;
const STRIDE: u32 = 32;
const VERTICES: u32 = COLUMNS as u32 * ROWS as u32 * STRIDE;
const CORNERS: u32 = (COLUMNS as u32 - 1) * (ROWS as u32 - 1) * 6;
const CHAIN_AT: u64 = PIECES as u64 * PIECE;
const CHAIN: u64 = 16 << 20;
const LINES: u32 = (CHAIN / 64) as u32;
const BYTES: u64 = CHAIN_AT + CHAIN;
const STEPS: u32 = 4096;

const MEM_64K_PAGES: u32 = 0x2040_0000;
const SEC_64K_PAGES: u32 = 0x8_0000;
const SECTION_ALL: u32 = 0xF_001F;

const PROGRAMS: &str = r#"
cbuffer Told : register(b0) { uint first; uint count; };
ByteAddressBuffer source : register(t0);
RWByteAddressBuffer dest : register(u0);
struct Corner { float3 at : AT; float more : MORE; uint4 rest : REST; };
float4 drawn(Corner corner) : SV_Position {
    uint4 all = corner.rest ^ asuint(float4(corner.at, corner.more));
    return float4(2 + ((all.x ^ all.y ^ all.z ^ all.w) & 0xFFFF) * 0.0001, 0, 0.5, 1);
}
[numthreads(64, 1, 1)]
void in_a_row(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint4 sum = 0;
    for (uint n = 0; n < 16; n++) sum ^= source.Load4((group.x * 1024 + n * 64 + lane) * 16);
    dest.Store4((group.x % 64) * 1024 + lane * 16, sum);
}
[numthreads(64, 1, 1)]
void here_and_there(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint4 sum = 0;
    uint at = group.x * 64 + lane + first;
    for (uint n = 0; n < 16; n++) {
        at = at * 1664525 + 1013904223;
        sum ^= source.Load4(((at >> 8) & 0xFFFFF) * 64);
    }
    dest.Store4((group.x % 64) * 1024 + lane * 16, sum);
}
[numthreads(1, 1, 1)]
void one_after_the_other() {
    uint at = first;
    for (uint n = 0; n < count; n++) at = source.Load(0x4000000 + at * 64);
    dest.Store(0, at);
}
"#;

fn next(line: u32) -> u32 {
    line.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) % LINES
}

fn content() -> Vec<u32> {
    let mut words = vec![0u32; (BYTES / 4) as usize];
    for (n, word) in words.iter_mut().enumerate() {
        *word = (n as u32).wrapping_mul(2_654_435_761) & 0x3FFF_FFFF;
    }
    let mut corners = Vec::new();
    for row in 0..ROWS - 1 {
        for column in 0..COLUMNS - 1 {
            let at = row * COLUMNS + column;
            corners.extend([at, at + 1, at + COLUMNS, at + COLUMNS, at + 1, at + COLUMNS + 1]);
        }
    }
    assert_eq!(corners.len(), CORNERS as usize);
    for piece in 0..PIECES as usize {
        let at = piece * (PIECE / 4) as usize + (VERTICES / 4) as usize;
        for (word, two) in words[at..].iter_mut().zip(corners.chunks(2)) {
            *word = u32::from(two[0]) | u32::from(two[1]) << 16;
        }
    }
    for line in 0..LINES {
        words[(CHAIN_AT / 4) as usize + line as usize * 16] = next(line);
    }
    words
}

struct Memory {
    name: &'static str,
    buffer: ID3D12Resource,
    _kept: Vec<Box<dyn Any>>,
}

struct Bench {
    device: ID3D12Device3,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    sent: Cell<u64>,
    root: ID3D12RootSignature,
    drawn: ID3D12PipelineState,
    in_a_row: ID3D12PipelineState,
    here_and_there: ID3D12PipelineState,
    one_after_the_other: ID3D12PipelineState,
    depth: ID3D12DescriptorHeap,
    _depth: ID3D12Resource,
    times: ID3D12QueryHeap,
    read: ID3D12Resource,
    seen: *const u64,
    dest: ID3D12Resource,
    order: Vec<u32>,
    content: Vec<u32>,
    turns: usize,
}

fn committed(
    device: &ID3D12Device3,
    kind: D3D12_HEAP_TYPE,
    desc: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> ID3D12Resource {
    let props = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }
        .expect("a resource");
    made.expect("a resource")
}

fn mapped(buffer: &ID3D12Resource) -> *mut u8 {
    let mut at = std::ptr::null_mut();
    unsafe { buffer.Map(0, None, Some(&mut at)) }.expect("mapped");
    at.cast()
}

fn root(device: &ID3D12Device3) -> ID3D12RootSignature {
    let params = [
        root_param_constants(0, 2),
        root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
        root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
    ];
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
        ..Default::default()
    };
    let mut blob: Option<ID3DBlob> = None;
    unsafe {
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("a root signature");
        let blob = blob.expect("a root signature");
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes).expect("a root signature")
    }
}

fn drawing(device: &ID3D12Device3, root: &ID3D12RootSignature) -> ID3D12PipelineState {
    let vs = compile(PROGRAMS, s!("drawn"), s!("vs_5_1")).expect("a shader");
    let element = |name: PCSTR, format, at| D3D12_INPUT_ELEMENT_DESC {
        SemanticName: name,
        Format: format,
        AlignedByteOffset: at,
        InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
        ..Default::default()
    };
    let elements = [
        element(s!("AT"), DXGI_FORMAT_R32G32B32_FLOAT, 0),
        element(s!("MORE"), DXGI_FORMAT_R32_FLOAT, 12),
        element(s!("REST"), DXGI_FORMAT_R32G32B32A32_UINT, 16),
    ];
    let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { transmute_copy(root) },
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
            DepthFunc: D3D12_COMPARISON_FUNC_GREATER_EQUAL,
            ..Default::default()
        },
        InputLayout: D3D12_INPUT_LAYOUT_DESC {
            pInputElementDescs: elements.as_ptr(),
            NumElements: elements.len() as u32,
        },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        DSVFormat: DXGI_FORMAT_D32_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    unsafe { device.CreateGraphicsPipelineState(&desc) }.expect("a pipeline")
}

fn program(device: &ID3D12Device3, root: &ID3D12RootSignature, entry: PCSTR) -> ID3D12PipelineState {
    let code = compile(PROGRAMS, entry, s!("cs_5_1")).expect("a shader");
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { transmute_copy(root) },
        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
        ..Default::default()
    };
    unsafe { device.CreateComputePipelineState(&desc) }.expect("a pipeline")
}

fn heap_with(
    device: &ID3D12Device3,
    page: D3D12_CPU_PAGE_PROPERTY,
    flags: D3D12_HEAP_FLAGS,
) -> windows::core::Result<ID3D12Heap> {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: BYTES,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: page,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        },
        Alignment: 0,
        Flags: flags,
    };
    let mut heap: Option<ID3D12Heap> = None;
    unsafe { device.CreateHeap(&desc, &mut heap) }?;
    heap.ok_or_else(windows::core::Error::empty)
}

fn buffer_in(device: &ID3D12Device3, heap: &ID3D12Heap, crossed: bool) -> windows::core::Result<ID3D12Resource> {
    let flags = if crossed { D3D12_RESOURCE_FLAG_ALLOW_CROSS_ADAPTER } else { D3D12_RESOURCE_FLAG_NONE };
    let desc = D3D12_RESOURCE_DESC { Flags: flags, ..buffer_desc(BYTES) };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreatePlacedResource(heap, 0, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }?;
    made.ok_or_else(windows::core::Error::empty)
}

struct View(usize);

impl Drop for View {
    fn drop(&mut self) {
        let at = MEMORY_MAPPED_VIEW_ADDRESS { Value: self.0 as _ };
        unsafe { UnmapViewOfFile2(GetCurrentProcess(), at, 0) };
    }
}

fn view(section: windows_sys::Win32::Foundation::HANDLE, how: u32) -> Option<View> {
    let at = unsafe {
        MapViewOfFile3(
            section,
            GetCurrentProcess(),
            std::ptr::null(),
            0,
            BYTES as usize,
            0,
            how,
            std::ptr::null_mut(),
            0,
        )
    };
    (!at.Value.is_null()).then_some(View(at.Value as usize))
}

impl Bench {
    fn new(card: bool) -> Self {
        let device = super::device(card);
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let root = root(&device);
        unsafe {
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() })
                .expect("a queue");
            let mut times: Option<ID3D12QueryHeap> = None;
            let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
            device.CreateQueryHeap(&desc, &mut times).expect("a query heap");
            let read =
                committed(&device, D3D12_HEAP_TYPE_READBACK, &buffer_desc(1 << 16), D3D12_RESOURCE_STATE_COPY_DEST);
            let written =
                D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..buffer_desc(1 << 16) };
            let dest = committed(&device, D3D12_HEAP_TYPE_DEFAULT, &written, D3D12_RESOURCE_STATE_COMMON);
            let deep = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: 64,
                Height: 64,
                Format: DXGI_FORMAT_D32_FLOAT,
                Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
                ..buffer_desc(64)
            };
            let target = committed(&device, D3D12_HEAP_TYPE_DEFAULT, &deep, D3D12_RESOURCE_STATE_DEPTH_WRITE);
            let depth: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .expect("a heap");
            device.CreateDepthStencilView(&target, None, depth.GetCPUDescriptorHandleForHeapStart());
            let mut order: Vec<u32> = (0..PIECES).collect();
            let mut at = 1u32;
            for n in (1..order.len()).rev() {
                at = at.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                order.swap(n, (at >> 8) as usize % (n + 1));
            }
            Self {
                drawn: drawing(&device, &root),
                in_a_row: program(&device, &root, s!("in_a_row")),
                here_and_there: program(&device, &root, s!("here_and_there")),
                one_after_the_other: program(&device, &root, s!("one_after_the_other")),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                sent: Cell::new(0),
                seen: mapped(&read).cast(),
                times: times.expect("a query heap"),
                read,
                dest,
                depth,
                _depth: target,
                root,
                queue,
                device,
                order,
                content: content(),
                turns: if card { 5 } else { 1 },
            }
        }
    }

    fn timed(&self, parts: usize, mut record: impl FnMut(usize, &ID3D12GraphicsCommandList)) -> f64 {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let stamp = D3D12_QUERY_TYPE_TIMESTAMP;
        unsafe {
            let lists: Vec<(ID3D12GraphicsCommandList, ID3D12CommandAllocator)> = (0..parts)
                .map(|part| {
                    let allocator: ID3D12CommandAllocator =
                        self.device.CreateCommandAllocator(kind).expect("an allocator");
                    let list: ID3D12GraphicsCommandList =
                        self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
                    if part == 0 {
                        list.EndQuery(&self.times, stamp, 0);
                    }
                    record(part, &list);
                    if part + 1 == parts {
                        let barrier =
                            D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
                        list.ResourceBarrier(&[barrier]);
                        list.EndQuery(&self.times, stamp, 1);
                        list.ResolveQueryData(&self.times, stamp, 0, 2, &self.read, 0);
                        let copied = |from, to| D3D12_RESOURCE_BARRIER {
                            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                                    pResource: transmute_copy(&self.dest),
                                    Subresource: 0,
                                    StateBefore: from,
                                    StateAfter: to,
                                }),
                            },
                            ..Default::default()
                        };
                        list.ResourceBarrier(&[copied(
                            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                            D3D12_RESOURCE_STATE_COPY_SOURCE,
                        )]);
                        list.CopyBufferRegion(&self.read, 16, &self.dest, 0, 16);
                    }
                    list.Close().expect("a closed list");
                    (list, allocator)
                })
                .collect();
            for (list, _) in &lists {
                self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
                self.sent.set(self.sent.get() + 1);
                self.queue.Signal(&self.fence, self.sent.get()).expect("a signal");
            }
            self.fence.SetEventOnCompletion(self.sent.get(), HANDLE::default()).expect("a wait");
            if let Err(why) = self.device.GetDeviceRemovedReason() {
                let device: ID3D12Device = self.device.cast().expect("a device");
                panic!("the card is lost: {why}{}", crate::diag::card_time::costs::last_words(&device));
            }
            let [from, to] = [0, 1].map(|n| self.seen.add(n).read_volatile());
            to.saturating_sub(from) as f64 / self.queue.GetTimestampFrequency().expect("a frequency") as f64
        }
    }

    fn touched(&self, list: &ID3D12GraphicsCommandList) {
        unsafe {
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: transmute_copy(&self.dest),
                        Subresource: 0,
                        StateBefore: D3D12_RESOURCE_STATE_COMMON,
                        StateAfter: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    }),
                },
                ..Default::default()
            };
            list.ResourceBarrier(&[barrier]);
        }
    }

    fn draw(&self, list: &ID3D12GraphicsCommandList, pieces: impl Iterator<Item = (u64, u32)>) {
        unsafe {
            list.SetGraphicsRootSignature(&self.root);
            list.SetPipelineState(&self.drawn);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.OMSetRenderTargets(0, None, false, Some(&self.depth.GetCPUDescriptorHandleForHeapStart()));
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: 64.0, Height: 64.0, MaxDepth: 1.0, ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: 64, bottom: 64 }]);
            for (memory, piece) in pieces {
                let at = memory + u64::from(piece) * PIECE;
                let corners =
                    D3D12_VERTEX_BUFFER_VIEW { BufferLocation: at, SizeInBytes: VERTICES, StrideInBytes: STRIDE };
                list.IASetVertexBuffers(0, Some(&[corners]));
                list.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW {
                    BufferLocation: at + u64::from(VERTICES),
                    SizeInBytes: CORNERS * 2,
                    Format: DXGI_FORMAT_R16_UINT,
                }));
                list.DrawIndexedInstanced(CORNERS, 1, 0, 0, 0);
            }
        }
    }

    fn drawn(&self, memory: &Memory, pieces: usize, times: usize, parts: usize) -> f64 {
        let at = unsafe { memory.buffer.GetGPUVirtualAddress() };
        self.timed(parts, |part, list| {
            if part == 0 {
                self.touched(list);
            }
            for _ in 0..times / parts {
                self.draw(list, self.order[..pieces].iter().map(|&piece| (at, piece)));
            }
        })
    }

    fn run(
        &self,
        memory: &Memory,
        program: &ID3D12PipelineState,
        [first, count]: [u32; 2],
        groups: u32,
        times: u32,
    ) -> f64 {
        self.timed(1, |_, list| unsafe {
            self.touched(list);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(program);
            list.SetComputeRoot32BitConstants(0, 2, [first, count].as_ptr().cast(), 0);
            list.SetComputeRootShaderResourceView(1, memory.buffer.GetGPUVirtualAddress());
            list.SetComputeRootUnorderedAccessView(2, self.dest.GetGPUVirtualAddress());
            (0..times).for_each(|_| list.Dispatch(groups, 1, 1));
        })
    }

    fn filled(&self, at: *mut u8) {
        unsafe { std::ptr::copy_nonoverlapping(self.content.as_ptr().cast(), at, BYTES as usize) };
    }

    fn sent_to(&self, buffer: &ID3D12Resource) {
        let up =
            committed(&self.device, D3D12_HEAP_TYPE_UPLOAD, &buffer_desc(BYTES), D3D12_RESOURCE_STATE_GENERIC_READ);
        self.filled(mapped(&up));
        uploads::copied(&self.device, D3D12_COMMAND_LIST_TYPE_DIRECT, 1, &[(buffer, 0, &up, 0)], BYTES);
    }

    fn by_the_driver(&self) -> Vec<Memory> {
        let device = &self.device;
        let mut all = Vec::new();
        let own = card_buffer(device, BYTES);
        self.sent_to(&own);
        all.push(Memory { name: "the card's own", buffer: own, _kept: Vec::new() });
        let closed = D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE;
        let heap = heap_with(device, closed, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS).expect("memory of the PC, closed");
        let mut made: Option<ID3D12Resource> = None;
        let state = D3D12_RESOURCE_STATE_COMMON;
        unsafe { device.CreateReservedResource(&buffer_desc(BYTES), state, None, &mut made) }
            .expect("a reserved buffer");
        let tiles = made.expect("a reserved buffer");
        let count = (BYTES >> 16) as u32;
        unsafe {
            self.queue.UpdateTileMappings(
                &tiles,
                1,
                Some(&D3D12_TILED_RESOURCE_COORDINATE::default()),
                Some(&D3D12_TILE_REGION_SIZE { NumTiles: count, ..Default::default() }),
                &heap,
                1,
                Some(&D3D12_TILE_RANGE_FLAG_NONE),
                Some(&0),
                Some(&count),
                D3D12_TILE_MAPPING_FLAG_NONE,
            );
            self.sent.set(self.sent.get() + 1);
            self.queue.Signal(&self.fence, self.sent.get()).expect("a signal");
            self.fence.SetEventOnCompletion(self.sent.get(), HANDLE::default()).expect("a wait");
        }
        self.sent_to(&tiles);
        all.push(Memory { name: "PC, closed, tiles", buffer: tiles, _kept: vec![Box::new(heap)] });
        let heap = heap_with(device, closed, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS).expect("memory of the PC, closed");
        let buffer = buffer_in(device, &heap, false).expect("a buffer");
        self.sent_to(&buffer);
        all.push(Memory { name: "PC, closed", buffer, _kept: vec![Box::new(heap)] });
        for (name, page) in [
            ("PC, write-combined", D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE),
            ("PC, cached", D3D12_CPU_PAGE_PROPERTY_WRITE_BACK),
        ] {
            let heap = heap_with(device, page, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS).expect("memory of the PC");
            let buffer = buffer_in(device, &heap, false).expect("a buffer");
            self.filled(mapped(&buffer));
            all.push(Memory { name, buffer, _kept: vec![Box::new(heap)] });
        }
        let mut offered = D3D12_FEATURE_DATA_D3D12_OPTIONS16::default();
        let (at, len) = ((&raw mut offered).cast(), size_of_val(&offered) as u32);
        let asked = unsafe { device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS16, at, len) };
        if asked.is_ok() && offered.GPUUploadHeapSupported.as_bool() {
            let buffer = committed(device, D3D12_HEAP_TYPE_GPU_UPLOAD, &buffer_desc(BYTES), state);
            self.filled(mapped(&buffer));
            all.push(Memory { name: "the card's, mapped", buffer, _kept: Vec::new() });
        }
        all
    }

    fn opened(&self) -> Vec<Memory> {
        let device = &self.device;
        let mut all = Vec::new();
        let mut keep = |name: &'static str, made: windows::core::Result<Memory>| match made {
            Ok(memory) => all.push(memory),
            Err(why) => println!("{name}: refused, {why}"),
        };
        let shared = D3D12_HEAP_FLAG_SHARED | D3D12_HEAP_FLAG_SHARED_CROSS_ADAPTER;
        for (name, page) in [
            ("PC, cached, shared", D3D12_CPU_PAGE_PROPERTY_WRITE_BACK),
            ("PC, closed, shared", D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE),
        ] {
            let made = heap_with(device, page, shared).and_then(|heap| {
                let buffer = buffer_in(device, &heap, true)?;
                if page == D3D12_CPU_PAGE_PROPERTY_WRITE_BACK {
                    self.filled(mapped(&buffer));
                } else {
                    self.sent_to(&buffer);
                }
                Ok(Memory { name, buffer, _kept: vec![Box::new(heap)] })
            });
            keep(name, made);
        }
        for (name, how, page) in [
            ("title's pages, 4 KB", 0, PAGE_READWRITE),
            ("title's pages, 64 KB", MEM_64K_PAGES, PAGE_READWRITE),
            ("title's pages, combined", 0, PAGE_READWRITE | PAGE_WRITECOMBINE),
        ] {
            let (none, take) = (std::ptr::null_mut(), MEM_RESERVE | MEM_COMMIT | how);
            let at = unsafe { VirtualAlloc2(none, std::ptr::null(), BYTES as usize, take, page, none.cast(), 0) };
            if at.is_null() {
                println!("{name}: no memory, {}", std::io::Error::last_os_error());
                continue;
            }
            self.filled(at.cast());
            let made = unsafe { device.OpenExistingHeapFromAddress::<ID3D12Heap>(at) }.and_then(|heap| {
                let buffer = buffer_in(device, &heap, true)?;
                Ok(Memory { name, buffer, _kept: vec![Box::new(heap)] })
            });
            keep(name, made);
        }
        for (name, how, read_only) in [
            ("shared memory, 64 KB", SEC_COMMIT | SEC_64K_PAGES, false),
            ("shared memory, 4 KB", SEC_COMMIT, false),
            ("shared memory, read only", SEC_COMMIT | SEC_64K_PAGES, true),
            ("shared memory, combined", SEC_COMMIT | SEC_WRITECOMBINE, false),
        ] {
            let none = std::ptr::null_mut();
            let section = unsafe {
                let (file, unnamed) = (INVALID_HANDLE_VALUE, std::ptr::null());
                CreateFileMapping2(file, std::ptr::null(), SECTION_ALL, PAGE_READWRITE, how, BYTES, unnamed, none, 0)
            };
            let Some(first) = (!section.is_null()).then(|| view(section, PAGE_READWRITE)).flatten() else {
                println!("{name}: no memory, {}", std::io::Error::last_os_error());
                continue;
            };
            self.filled(first.0 as *mut u8);
            let kept = if read_only {
                drop(first);
                view(section, PAGE_READONLY).expect("a view to read by")
            } else {
                first
            };
            let made =
                unsafe { device.OpenExistingHeapFromFileMapping::<ID3D12Heap>(HANDLE(section)) }.and_then(|heap| {
                    let buffer = buffer_in(device, &heap, true)?;
                    Ok(Memory { name, buffer, _kept: vec![Box::new(heap), Box::new(kept)] })
                });
            keep(name, made);
        }
        all
    }

    fn row(&self, memory: &Memory, start: &mut u32) -> [f64; COLUMNS_SAID] {
        let from = *start;
        let end = (0..STEPS).fold(from, |line, _| next(line));
        let chain = || {
            let taken = self.run(memory, &self.one_after_the_other, [from, STEPS], 1, 1);
            assert_eq!(unsafe { self.seen.add(2).cast::<u32>().read_volatile() }, end, "{}", memory.name);
            taken
        };
        let row = [
            chain(),
            chain(),
            self.drawn(memory, 3000, 1, 1),
            self.drawn(memory, PIECES as usize, 1, 1),
            self.drawn(memory, 512, 8, 1),
            self.drawn(memory, 512, 8, 8),
            self.drawn(memory, 16, 256, 1),
            self.run(memory, &self.in_a_row, [0; 2], 4096, 1),
            self.run(memory, &self.in_a_row, [0; 2], 256, 16),
            self.run(memory, &self.here_and_there, [from, 0], 4096, 1),
        ];
        *start = end;
        row
    }

    fn table(&self, title: &str, all: &[&Memory], start: &mut u32) {
        let mut taken: Vec<[Vec<f64>; COLUMNS_SAID]> =
            all.iter().map(|_| std::array::from_fn(|_| Vec::new())).collect();
        for _ in 0..self.turns {
            for (memory, taken) in all.iter().zip(&mut taken) {
                let row = self.row(memory, start);
                taken.iter_mut().zip(row).for_each(|(all, one)| all.push(one));
            }
        }
        println!(
            "{title}: ns for one read after another (then the same again); ms for the rest, the middle of {}",
            self.turns
        );
        println!("{:<26}{}", "", SAID.map(|said| format!("{said:>12}")).concat());
        for (memory, taken) in all.iter().zip(&taken) {
            let said = std::array::from_fn::<String, COLUMNS_SAID, _>(|n| {
                let (middle, _) = middle_and_worst(&taken[n]);
                if n < 2 {
                    format!("{:>12.0}", middle * 1e9 / f64::from(STEPS))
                } else {
                    format!("{:>12.3}", middle * 1e3)
                }
            });
            println!("{:<26}{}", memory.name, said.concat());
        }
    }

    fn mixed(&self, most: &Memory, few: &[&Memory]) {
        let at = |memory: &Memory| unsafe { memory.buffer.GetGPUVirtualAddress() };
        let time = |other: Option<&Memory>, alone: bool| {
            let mut taken: Vec<f64> = (0..2 * self.turns)
                .map(|_| {
                    self.timed(1, |_, list| {
                        self.touched(list);
                        let pieces = self.order[..3000].iter().enumerate().filter_map(|(n, &piece)| match other {
                            Some(other) if n % 48 == 0 => Some((at(other), piece)),
                            _ => (!alone).then_some((at(most), piece)),
                        });
                        self.draw(list, pieces);
                    })
                })
                .collect();
            taken.sort_by(f64::total_cmp);
            taken[self.turns] * 1e3
        };
        println!("3000 draws from {}: {:.3} ms", most.name, time(None, false));
        for few in few {
            println!(
                "  63 of them from {}: {:.3} ms, these 63 alone {:.3}",
                few.name,
                time(Some(few), false),
                time(Some(few), true)
            );
        }
        println!("3000 draws from {} again: {:.3} ms", most.name, time(None, false));
    }
}

const COLUMNS_SAID: usize = 10;
const SAID: [&str; COLUMNS_SAID] = [
    "ns, first",
    "ns, again",
    "3000 draws",
    "8192 draws",
    "512, 8 x",
    "by 8 sends",
    "16, 256 x",
    "64 MB",
    "4 MB, 16 x",
    "scattered",
];

fn compared(card: bool) {
    let bench = Bench::new(card);
    let mut start = 0;
    let driver = bench.by_the_driver();
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(600) {
        driver.iter().for_each(|memory| {
            bench.run(memory, &bench.in_a_row, [0; 2], 4096, 2);
        });
    }
    let closed: Vec<&Memory> = driver.iter().collect();
    bench.table("before any memory is opened", &closed, &mut start);
    let opened = bench.opened();
    let all: Vec<&Memory> = driver.iter().chain(&opened).collect();
    bench.table("with memory opened", &all, &mut start);
    let named = |name: &str| all.iter().copied().find(|memory| memory.name == name);
    let few: Vec<&Memory> = ["the card's own", "PC, cached", "title's pages, 4 KB", "shared memory, 64 KB"]
        .into_iter()
        .filter_map(named)
        .collect();
    bench.mixed(&driver[1], &few);
    drop(all);
    drop(opened);
    let closed: Vec<&Memory> = driver.iter().collect();
    bench.table("once it is closed", &closed, &mut start);
}

#[test]
#[ignore = "takes half a minute; to run in full before the card of this PC"]
fn how_the_software_card_reads_each_memory_again() {
    let _one = crate::host::software_device_alone();
    compared(false);
}

#[test]
#[ignore = "measures the card of this PC, the one of COROQ_COST_CARD"]
fn how_a_card_of_this_pc_reads_each_memory_again() {
    compared(true);
}

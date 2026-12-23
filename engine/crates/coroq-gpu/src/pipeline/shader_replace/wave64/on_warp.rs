// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::core::{HSTRING, Interface};

macro_rules! installed {
    ($folder:literal) => {
        include_bytes!(concat!("../../../../../../shaders/replace-dxil/", $folder, "07c93bfb77fecebb.compute.dxil"))
    };
}

const FORMS: [(&str, [u32; 2], &[u8]); 5] = [
    ("32 lanes", LIT_AND_DARK, installed!("")),
    ("16 lanes", LIT_AND_DARK, installed!("intel/")),
    ("32 lanes, former atlas", FORMER_LIT_AND_DARK, installed!("cut/COROQ_SHADOW_ATLAS_ORDER/")),
    ("whole tile", LIT_AND_DARK, include_bytes!(concat!(env!("OUT_DIR"), "/full.dxil"))),
    ("whole tile, former atlas", FORMER_LIT_AND_DARK, include_bytes!(concat!(env!("OUT_DIR"), "/full_legacy.dxil"))),
];

const ASKED: u32 = 1;
const VOTED: u32 = 2;
const HISTORY: u32 = 16;

const SIDE: usize = 8;
const WIDTH: usize = SIDE * TILES.len();
const FRAME: f32 = 5.0;
const LAYER: usize = 128 * 128;
const TOWARDS_SHADOW: u32 = 0x3F00_E67F;
const TOWARDS_LIGHT: u32 = 0x3F00_197F;
const LIGHT_HEIGHT: f64 = 10.0;
const LIGHT_RADIUS: f64 = 2.0;
const BLOCKER_HEIGHT: f64 = 5.0;
const LIT_AND_DARK: [u32; 2] = [63 << 2, 0];
const FORMER_LIT_AND_DARK: [u32; 2] = [63, 0];
const WHOLLY_LIT: u32 = 255;
const FIRST_SLOT: u32 = 256;

#[derive(Clone, Copy)]
struct Tile {
    before: u32,
    votes: bool,
}

const TILES: [Tile; 8] = [
    Tile { before: 0, votes: false },
    Tile { before: VOTED, votes: false },
    Tile { before: HISTORY, votes: false },
    Tile { before: VOTED | HISTORY, votes: false },
    Tile { before: VOTED | HISTORY | ASKED, votes: false },
    Tile { before: ASKED, votes: true },
    Tile { before: HISTORY, votes: true },
    Tile { before: VOTED | HISTORY, votes: true },
];

impl Tile {
    fn half_dark(self) -> bool {
        !self.votes && self.before & VOTED != 0
    }

    fn asks(self) -> bool {
        self.half_dark() && self.before & HISTORY != 0
    }

    fn after(self) -> u32 {
        u32::from(self.votes) * VOTED | self.before & HISTORY | u32::from(self.asks()) * ASKED
    }
}

fn across(pixels: f64) -> f64 {
    2.0 * pixels / WIDTH as f64 - 1.0
}

fn blocked_at(x: f64) -> f64 {
    let away = (x * x + LIGHT_HEIGHT * LIGHT_HEIGHT).sqrt();
    let [dx, dz] = [-x / away, LIGHT_HEIGHT / away];
    let aside = (f64::from(TOWARDS_SHADOW >> 8 & 255) + 0.5) / 128.0 - 1.0;
    let sine = LIGHT_RADIUS / away * aside;
    let cosine = (1.0 - sine * sine).sqrt();
    x + (dz * sine + dx * cosine) / (dz * cosine - dx * sine) * BLOCKER_HEIGHT
}

fn blockers() -> Vec<u32> {
    let strip = |tile: usize| {
        let edge = |pixel: usize| blocked_at(across((tile * SIDE + pixel) as f64)) as f32;
        let [near, far] = [edge(SIDE / 2), edge(SIDE)];
        [(near, -99.0), (far, -99.0), (near, 99.0), (near, 99.0), (far, -99.0), (far, 99.0)]
    };
    (0..TILES.len()).flat_map(strip).flat_map(|(x, y)| [x, y, BLOCKER_HEIGHT as f32].map(f32::to_bits)).collect()
}

fn words<const N: usize>(given: &[(usize, u32)]) -> Vec<u32> {
    let mut words = vec![0; N];
    given.iter().for_each(|&(at, word)| words[at] = word);
    words
}

fn lights() -> Vec<u32> {
    const CASTS: u32 = 1 << 21;
    const VOTES: u32 = 1 << 22;
    const SHAPED: u32 = 1 << 28;
    const ONE: u32 = 0x3C00;
    const RADIUS: u32 = 0x4000_4000;
    const BETWEEN_NEAR_AND_FAR: u32 = 0x30CD;
    [CASTS, VOTES]
        .iter()
        .flat_map(|&kind| {
            words::<128>(&[
                (2, (LIGHT_HEIGHT as f32).to_bits()),
                (6, SHAPED | ONE),
                (8, ONE),
                (13, 511 << 16),
                (27, kind),
                (32, RADIUS),
                (33, BETWEEN_NEAR_AND_FAR),
            ])
        })
        .collect()
}

fn camera() -> Vec<u32> {
    let [width, height] = [WIDTH as f32, SIDE as f32];
    let given = [(2, 2.0), (3, 1.0), (4, 1.0), (8, 0.01), (17, width), (18, height), (19, 1.0 / width), (20, 1.0 / height)];
    words::<32>(&given.map(|(at, value): (usize, f32)| (at, value.to_bits())))
}

fn depths() -> Vec<u32> {
    const VOTER: (usize, usize) = (3, 2);
    let far = |i: usize| TILES[i % WIDTH / SIDE].votes && (i % WIDTH % SIDE, i / WIDTH) != VOTER;
    (0..WIDTH * SIDE).map(|i| f32::from(u8::from(far(i))).to_bits()).collect()
}

fn software_card() -> IDXGIAdapter {
    let file = std::env::var_os("COROQ_D3D12_WARP_DLL").expect("COROQ_D3D12_WARP_DLL names the software card");
    unsafe {
        LoadLibraryW(&HSTRING::from(file.as_os_str())).expect("the software card of that file");
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
        factory.EnumWarpAdapter().expect("WARP")
    }
}

struct Card {
    device: ID3D12Device5,
    views: ID3D12DescriptorHeap,
    table: Vec<u32>,
    made: u32,
}

impl Card {
    fn new() -> Self {
        unsafe {
            let mut device: Option<ID3D12Device5> = None;
            D3D12CreateDevice(&software_card(), D3D_FEATURE_LEVEL_12_0, &mut device).expect("WARP device");
            let device = device.expect("WARP device");
            let views = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 64,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .expect("a heap");
            Card { device, views, table: vec![0; 512], made: 0 }
        }
    }

    fn resource(&self, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }
            .expect("made");
        made.expect("made")
    }

    fn room(&self, bytes: u64, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        self.resource(&desc, state)
    }

    fn buffer(&self, words: &[u32]) -> ID3D12Resource {
        let made = self.room(size_of_val(words) as u64, D3D12_RESOURCE_STATE_COMMON);
        let mut to = std::ptr::null_mut();
        unsafe {
            made.Map(0, None, Some(&mut to)).expect("mapped");
            to.cast::<u32>().copy_from_nonoverlapping(words.as_ptr(), words.len());
            made.Unmap(0, None);
        }
        made
    }

    fn image(&self, format: DXGI_FORMAT, texels: &[u32], written: bool) -> ID3D12Resource {
        let (flags, state) = if written {
            (D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)
        } else {
            (D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: WIDTH as u64,
            Height: SIDE as u32,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: flags,
            ..Default::default()
        };
        let made = self.resource(&desc, state);
        unsafe {
            made.Map(0, None, None).expect("mapped");
            let row = size_of_val(texels) / SIDE;
            made.WriteToSubresource(0, None, texels.as_ptr().cast(), row as u32, 0).expect("written");
        }
        made
    }

    fn slot(&mut self) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        unsafe {
            let step = self.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let start = self.views.GetCPUDescriptorHandleForHeapStart().ptr;
            self.made += 1;
            D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + ((self.made - 1) * step) as usize }
        }
    }

    fn named(&mut self, table: u32, places: &[u32]) {
        for place in places {
            self.table[((table + place) >> 5) as usize] = self.made - 1;
        }
    }

    fn nothing(&mut self, dimension: D3D12_SRV_DIMENSION, table: u32, places: &[u32]) {
        let mut desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_FLOAT,
            ViewDimension: dimension,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            ..Default::default()
        };
        if dimension == D3D12_SRV_DIMENSION_BUFFER {
            (desc.Format, desc.Anonymous.Buffer.Flags) = (DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_SRV_FLAG_RAW);
        }
        let at = self.slot();
        unsafe { self.device.CreateShaderResourceView(None, Some(&desc), at) };
        self.named(table, places);
    }

    fn read(&mut self, buffer: &ID3D12Resource, format: DXGI_FORMAT, table: u32, place: u32) {
        let raw = format == DXGI_FORMAT_R32_TYPELESS;
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    NumElements: unsafe { buffer.GetDesc() }.Width as u32 / 4,
                    Flags: if raw { D3D12_BUFFER_SRV_FLAG_RAW } else { D3D12_BUFFER_SRV_FLAG_NONE },
                    ..Default::default()
                },
            },
        };
        let at = self.slot();
        unsafe { self.device.CreateShaderResourceView(buffer, Some(&desc), at) };
        self.named(table, &[place]);
    }

    fn written(&mut self, buffer: &ID3D12Resource, place: u32) {
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV {
                    NumElements: unsafe { buffer.GetDesc() }.Width as u32 / 4,
                    Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                    ..Default::default()
                },
            },
        };
        let at = self.slot();
        unsafe { self.device.CreateUnorderedAccessView(buffer, None, Some(&desc), at) };
        self.named(OF_THE_LIGHTS, &[place]);
    }

    fn sampled(&mut self, format: DXGI_FORMAT, texels: &[u32], place: u32) -> ID3D12Resource {
        let made = self.image(format, texels, false);
        let at = self.slot();
        unsafe { self.device.CreateShaderResourceView(&made, None, at) };
        self.named(OF_THE_FRAME, &[place]);
        made
    }

    fn drawn(&mut self, texels: &[u32], place: u32) -> ID3D12Resource {
        let made = self.image(DXGI_FORMAT_R32_FLOAT, texels, true);
        let at = self.slot();
        unsafe { self.device.CreateUnorderedAccessView(&made, None, None, at) };
        self.named(OF_THE_LIGHTS, &[place]);
        made
    }

    fn layout(&self) -> ID3D12RootSignature {
        let constants = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 8 },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let parameters = [constants, root_view(252), root_view(253), root_view(255), root_view(248)];
        let samplers = [0, 1].map(|register| D3D12_STATIC_SAMPLER_DESC {
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            ShaderRegister: register,
            ..Default::default()
        });
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: parameters.len() as u32,
            pParameters: parameters.as_ptr(),
            NumStaticSamplers: samplers.len() as u32,
            pStaticSamplers: samplers.as_ptr(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
        };
        unsafe {
            let mut blob: Option<ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("a root signature");
            let blob = blob.expect("a root signature");
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            self.device.CreateRootSignature(0, bytes).expect("a root signature")
        }
    }

    fn structure(
        &self,
        list: &ID3D12GraphicsCommandList4,
        inputs: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS,
        kept: &mut Vec<ID3D12Resource>,
    ) -> u64 {
        unsafe {
            let mut needed = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
            self.device.GetRaytracingAccelerationStructurePrebuildInfo(inputs, &mut needed);
            let made = self.room(needed.ResultDataMaxSizeInBytes, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE);
            let scratch = self.room(needed.ScratchDataSizeInBytes, D3D12_RESOURCE_STATE_COMMON);
            let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: made.GetGPUVirtualAddress(),
                Inputs: *inputs,
                SourceAccelerationStructureData: 0,
                ScratchAccelerationStructureData: scratch.GetGPUVirtualAddress(),
            };
            list.BuildRaytracingAccelerationStructure(&desc, None);
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }]);
            let address = made.GetGPUVirtualAddress();
            kept.extend([made, scratch]);
            address
        }
    }

    fn scene(&self, list: &ID3D12GraphicsCommandList4, kept: &mut Vec<ID3D12Resource>) -> u64 {
        let corners = blockers();
        let vertices = self.buffer(&corners);
        let geometry = D3D12_RAYTRACING_GEOMETRY_DESC {
            Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
            Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
            Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                    VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                    VertexCount: corners.len() as u32 / 3,
                    VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE {
                        StartAddress: unsafe { vertices.GetGPUVirtualAddress() },
                        StrideInBytes: 12,
                    },
                    ..Default::default()
                },
            },
        };
        let mut inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
            NumDescs: 1,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: &geometry },
            ..Default::default()
        };
        let shape = self.structure(list, &inputs, kept);
        let one = 1.0f32.to_bits();
        let instance = [one, 0, 0, 0, 0, one, 0, 0, 0, 0, one, 0, 0xFF << 24, 1 << 24, shape as u32, (shape >> 32) as u32];
        let instances = self.buffer(&instance);
        inputs.Type = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL;
        inputs.Anonymous.InstanceDescs = unsafe { instances.GetGPUVirtualAddress() };
        kept.extend([vertices, instances]);
        self.structure(list, &inputs, kept)
    }
}

fn root_view(register: u32) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: register, RegisterSpace: 1 },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn buffer_words(buffer: &ID3D12Resource) -> Vec<u32> {
    unsafe {
        let mut from = std::ptr::null_mut();
        buffer.Map(0, None, Some(&mut from)).expect("mapped");
        let words = std::slice::from_raw_parts(from.cast::<u32>(), buffer.GetDesc().Width as usize / 4).to_vec();
        buffer.Unmap(0, None);
        words
    }
}

fn image_words(image: &ID3D12Resource) -> Vec<u32> {
    let mut words = vec![0u32; WIDTH * SIDE];
    unsafe { image.ReadFromSubresource(words.as_mut_ptr().cast(), WIDTH as u32 * 4, 0, 0, None) }.expect("read");
    words
}

const OF_THE_FRAME: u32 = 0;
const OF_THE_LIGHTS: u32 = 8192;

struct Seen {
    flags: Vec<u32>,
    slots: Vec<u32>,
    atlas: Vec<u32>,
    counts: Vec<u32>,
    asked: Vec<u32>,
}

fn traced(code: &[u8]) -> Seen {
    let mut card = Card::new();
    let raw = DXGI_FORMAT_R32_TYPELESS;
    card.nothing(D3D12_SRV_DIMENSION_BUFFER, OF_THE_FRAME, &[224, 320, 416, 640, 992, 1344, 1440, 5568, 5824]);
    card.nothing(D3D12_SRV_DIMENSION_BUFFER, OF_THE_LIGHTS, &[64, 128, 160]);
    card.nothing(D3D12_SRV_DIMENSION_TEXTURE2D, OF_THE_FRAME, &[1472, 1728, 2336, 3008, 3488, 3520, 4000, 5056]);
    card.nothing(D3D12_SRV_DIMENSION_TEXTURE2D, OF_THE_LIGHTS, &[224, 256, 288, 320, 352]);
    card.nothing(D3D12_SRV_DIMENSION_TEXTURE2DARRAY, OF_THE_FRAME, &[4384]);

    let layers = [[TOWARDS_SHADOW; LAYER].as_slice(), &[TOWARDS_LIGHT; 7 * LAYER]].concat();
    let noise = card.buffer(&layers);
    card.read(&noise, DXGI_FORMAT_R32_FLOAT, OF_THE_FRAME, 1312);
    let settings = card.buffer(&words::<64>(&[
        (20, SIDE as u32),
        (21, SIDE as u32),
        (48, 0.1f32.to_bits()),
        (49, FRAME.to_bits()),
    ]));
    card.read(&settings, raw, OF_THE_FRAME, 5696);
    let frame = card.buffer(&words::<512>(&[(452, 1)]));
    card.read(&frame, raw, OF_THE_FRAME, 768);
    let lights = card.buffer(&lights());
    card.read(&lights, raw, OF_THE_FRAME, 864);
    let camera = card.buffer(&camera());
    card.read(&camera, raw, OF_THE_LIGHTS, 192);
    let up: Vec<u32> = [0.0, 0.25, 8.25, 128.25].map(|byte: f32| (byte / 255.0).to_bits()).repeat(WIDTH * SIDE);
    let normals = card.sampled(DXGI_FORMAT_R32G32B32A32_FLOAT, &up, 4672);
    let depths = card.sampled(DXGI_FORMAT_R32_FLOAT, &depths(), 3968);

    let counts = card.buffer(&[0; 8]);
    card.written(&counts, 384);
    let tiles: Vec<u32> = TILES.iter().enumerate().map(|(x, tile)| u32::from(tile.votes) << 22 | x as u32).collect();
    let tiles = card.buffer(&tiles);
    card.written(&tiles, 416);
    let asked = card.buffer(&[0; 3 * TILES.len()]);
    card.written(&asked, 448);
    let blank = [0; WIDTH * SIDE];
    let before: [u32; WIDTH * SIDE] = std::array::from_fn(|i| TILES.get(i).map_or(0, |tile| tile.before));
    let drawn = [(672, &before), (640, &blank), (576, &blank), (608, &blank), (480, &blank), (512, &blank), (544, &blank)]
        .map(|(place, texels)| card.drawn(texels, place));

    let table = card.buffer(&card.table);
    let zeros = card.buffer(&[0; 256]);
    let layout = card.layout();
    let mut kept = vec![noise, settings, frame, lights, camera, normals, depths, tiles];
    unsafe {
        let program: ID3D12PipelineState = card
            .device
            .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&layout),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })
            .expect("the program on WARP");
        let memory: ID3D12CommandAllocator =
            card.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
        let list: ID3D12GraphicsCommandList4 =
            card.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &memory, None).expect("list");
        let scene = card.scene(&list, &mut kept);
        list.SetDescriptorHeaps(&[Some(card.views.clone())]);
        list.SetComputeRootSignature(&layout);
        list.SetPipelineState(&program);
        let constants = [0, 0, 0, 0, OF_THE_FRAME, OF_THE_LIGHTS, 0, 0];
        list.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
        for (parameter, buffer) in [(1, &table), (2, &zeros), (3, &zeros)] {
            list.SetComputeRootShaderResourceView(parameter, buffer.GetGPUVirtualAddress());
        }
        list.SetComputeRootShaderResourceView(4, scene);
        list.Dispatch(TILES.len() as u32, 1, 1);
        let (written, read) = (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
        list.ResourceBarrier(&drawn.each_ref().map(|image| crate::host::transition(image, written, read)));
        list.Close().expect("closed");
        let queue: ID3D12CommandQueue = card.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
        let fence: ID3D12Fence = card.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
        queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
        queue.Signal(&fence, 1).expect("signal");
        fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
        card.device.GetDeviceRemovedReason().expect("the device is still there");
    }
    let [flags, slots, atlas, ..] = drawn.each_ref().map(image_words);
    Seen { flags, slots, atlas, counts: buffer_words(&counts), asked: buffer_words(&asked) }
}

fn faults(form: &str, [lit, dark]: [u32; 2], seen: &Seen) -> Vec<String> {
    let mut faults = Vec::new();
    let mut compare = |what: &str, seen: &[u32], expected: &[u32]| {
        if seen != expected {
            faults.push(format!("{form}, {what}: {seen:?}, not {expected:?}"));
        }
    };
    let (flags, beyond) = seen.flags.split_at(TILES.len());
    compare("the flags", flags, &TILES.map(Tile::after));
    compare("the flags past the last tile", beyond, &vec![0; beyond.len()]);

    let tiles = |of: fn(Tile) -> bool| (0..TILES.len()).filter(move |&x| of(TILES[x]));
    let shaded = tiles(Tile::half_dark).count() as u32;
    let asking: Vec<u32> = tiles(Tile::asks).map(|x| x as u32).collect();
    compare("the counts", &[seen.counts[0], seen.counts[4]], &[shaded, asking.len() as u32]);
    let mut asked: Vec<u32> = seen.asked.chunks(3).take(asking.len()).map(|told| told[1]).collect();
    asked.sort_unstable();
    compare("the tiles asked for", &asked, &asking);

    let whole: Vec<u32> = tiles(|tile| !tile.half_dark()).map(|x| seen.slots[x]).collect();
    compare("the slots of the lit tiles", &whole, &vec![WHOLLY_LIT; whole.len()]);
    let mut kept: Vec<u32> = tiles(Tile::half_dark).map(|x| seen.slots[x]).collect();
    kept.sort_unstable();
    compare("the slots of the others", &kept, &(FIRST_SLOT..FIRST_SLOT + shaded).collect::<Vec<_>>());

    let expected: [u32; SIDE * SIDE] = std::array::from_fn(|i| if i % SIDE < SIDE / 2 { lit } else { dark });
    for x in tiles(Tile::half_dark) {
        let column = seen.slots[x].wrapping_sub(FIRST_SLOT) as usize * SIDE;
        if column < WIDTH {
            let told: [u32; SIDE * SIDE] = std::array::from_fn(|i| seen.atlas[i / SIDE * WIDTH + column + i % SIDE]);
            compare(&format!("the shadow of tile {x}"), &told, &expected);
        }
    }
    faults
}

#[test]
#[ignore = "needs waves of 32 lanes, which Windows' own software card lacks: COROQ_D3D12_WARP_DLL names Microsoft's newer one"]
fn a_tile_reads_its_flags_whole_before_one_thread_writes_them_on_warp() {
    let _alone = crate::host::software_device_alone();
    let faults: Vec<String> =
        FORMS.iter().flat_map(|&(form, words, code)| faults(form, words, &traced(code))).collect();
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}

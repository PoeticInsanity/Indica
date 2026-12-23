// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

const PLANS: &str = "COROQ_TEST_TWINS";
const FORMS: &str = "COROQ_TEST_FORMS";
const CARDS: &str = "COROQ_TEST_CARDS";
const GROUPS: &str = "COROQ_TEST_GROUPS";
const ONLY: &str = "COROQ_TEST_ONLY";
const REFERENCE: &str = "COROQ_TEST_REFERENCE";
const ROUNDS: u32 = 24;
const HEAP: u32 = 1_000_000;
const TABLE: u32 = 700_000;
const NO_MEMORY: u32 = 606_783;
const SIDE: u32 = 256;
const TILE: u64 = 65_536;
const REACH: u64 = (1 << 32) + TILE;
const FEW: u32 = 16;
const BRIEF_MS: u128 = 125;
const LOST: i32 = 77;
const WAY: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct View {
    write: bool,
    shape: &'static str,
    whole: bool,
}

struct Bound {
    register: u32,
    space: u32,
    what: What,
}

enum What {
    Constants(Vec<u8>),
    Memory(Vec<u8>),
    Words(Vec<u8>),
    Seen(View),
    Sampler(bool),
}

struct Plan {
    name: String,
    threads: u32,
    user: Vec<u32>,
    bound: Vec<Bound>,
    heap: Vec<(u32, View)>,
    rest: View,
    loose: Option<String>,
}

fn seen(write: &str, shape: &str, kind: &str) -> Option<View> {
    let shapes = ["1d", "2d", "3d", "cube", "1darray", "2darray", "cubearray", "buf", "byte"];
    let shape = shapes.into_iter().find(|&s| s == shape)?;
    Some(View { write: write == "uav", shape, whole: matches!(kind, "u32" | "i32") })
}

fn plan(path: &Path) -> Result<Plan, String> {
    let folder = path.parent().expect("a folder");
    let text = std::fs::read_to_string(path).expect("a plan");
    let name = path.file_stem().expect("a name").to_string_lossy().into_owned();
    let rest = View { write: false, shape: "2d", whole: false };
    let mut plan = Plan { name, threads: 0, user: Vec::new(), bound: Vec::new(), heap: Vec::new(), rest, loose: None };
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |at: usize| words[at].parse::<u32>().expect("a number");
        let data = || std::fs::read(folder.join(words[3])).expect("its data");
        let view = |at: usize| seen(words[at], words[at + 1], words[at + 2]).ok_or_else(|| format!("no view of this shape: {line}"));
        let mut bind = |what| plan.bound.push(Bound { register: number(1), space: number(2), what });
        match words[0] {
            "threads" => plan.threads = (1..4).map(number).product(),
            "user" => plan.user = (1..words.len()).map(number).collect(),
            "cbv" => bind(What::Constants(data())),
            "view" => bind(What::Memory(data())),
            "raw" => bind(What::Words(data())),
            "srv" | "uav" => {
                let view = seen(words[0], words[3], words[4]).ok_or_else(|| format!("no view of this shape: {line}"))?;
                bind(What::Seen(view));
            }
            "sampler" => bind(What::Sampler(words[3] == "1")),
            "heap" => plan.heap.push((number(1), view(2)?)),
            "rest" => plan.rest = view(1)?,
            "loose" => plan.loose = Some(words[1..].join(" ")),
            other => return Err(format!("no line of this kind: {other}")),
        }
    }
    Ok(plan)
}

fn work(path: &Path, code: &[u8], groups: u32) -> String {
    let folder = path.parent().expect("a folder");
    let text = std::fs::read_to_string(path).expect("a plan");
    let mut all = DefaultHasher::new();
    (WAY, groups, code, &text).hash(&mut all);
    for file in text.split_whitespace().filter(|word| word.ends_with(".data")) {
        std::fs::read(folder.join(file)).expect("its data").hash(&mut all);
    }
    format!("{:016x}", all.finish())
}

struct Card {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    sent: Cell<u64>,
    dice: Cell<u64>,
    name: String,
    lanes: [u32; 2],
    software: bool,
    bound: RefCell<Vec<(String, u64)>>,
    lost: PathBuf,
}

fn buffer_of(bytes: u64, flags: D3D12_RESOURCE_FLAGS) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    }
}

impl Card {
    fn named(word: &str, references: &Path) -> Card {
        let mut device: Option<ID3D12Device> = None;
        let mut o1 = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
        let lost = references.join("card-lost.txt");
        if word != "warp" {
            let said = std::fs::read_to_string(&lost).unwrap_or_default();
            assert!(said.is_empty(), "a card was lost here, tell the maintainer before another try: {said}({})", lost.display());
        }
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("a factory");
            let adapter = crate::host::adapter::named_for_the_tests(&factory, (word != "warp").then_some(word));
            let desc = adapter.GetDesc1().expect("its name");
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
            let device = device.expect("a device");
            device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS1, (&raw mut o1).cast(), size_of_val(&o1) as u32).expect("its waves");
            device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, (&raw mut o).cast(), size_of_val(&o) as u32).expect("its tiles");
            assert!(o.TiledResourcesTier.0 >= D3D12_TILED_RESOURCES_TIER_2.0, "a read past a buffer would lose this card");
            let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            Card {
                queue: device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue"),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                device,
                sent: Cell::new(0),
                dice: Cell::new(0x9E37_79B9_7F4A_7C15),
                name: String::from_utf16_lossy(&desc.Description[..end]),
                lanes: [o1.WaveLaneCountMin, o1.WaveLaneCountMax],
                software: word == "warp",
                bound: RefCell::new(Vec::new()),
                lost,
            }
        }
    }

    fn lose(&self, error: &windows::core::Error) -> ! {
        let mut said = format!("{} {:#010x} {}\n", self.name, error.code().0, error.message());
        if let Ok(dred) = self.device.cast::<ID3D12DeviceRemovedExtendedData>()
            && let Ok(fault) = unsafe { dred.GetPageFaultAllocationOutput() }
        {
            said += &format!("address {:#x}\n", fault.PageFaultVA);
            for (what, at) in self.bound.borrow().iter().filter(|(_, at)| (*at..at + REACH).contains(&fault.PageFaultVA)) {
                said += &format!("in {what}, byte {}\n", fault.PageFaultVA - at);
            }
        }
        print!("the card is lost\t{said}");
        let _ = std::fs::write(&self.lost, said);
        let _ = std::io::stdout().flush();
        std::process::exit(LOST)
    }

    fn wide(&self, data: &[u8]) -> (ID3D12Resource, ID3D12Heap) {
        let tiles = (data.len() as u64).div_ceil(TILE) as u32;
        let every = (REACH / TILE) as u32;
        let (mut made, mut heap): (Option<ID3D12Resource>, Option<ID3D12Heap>) = (None, None);
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: u64::from(tiles) * TILE,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            ..Default::default()
        };
        let from = self.resource(
            D3D12_HEAP_TYPE_UPLOAD,
            &buffer_of(data.len() as u64, D3D12_RESOURCE_FLAG_NONE),
            D3D12_RESOURCE_STATE_GENERIC_READ,
        );
        unsafe {
            self.device
                .CreateReservedResource(&buffer_of(REACH, D3D12_RESOURCE_FLAG_NONE), D3D12_RESOURCE_STATE_COMMON, None, &mut made)
                .expect("addresses");
            self.device.CreateHeap(&desc, &mut heap).expect("a heap of tiles");
            let (made, heap) = (made.expect("addresses"), heap.expect("a heap of tiles"));
            let size = D3D12_TILE_REGION_SIZE { NumTiles: every, ..Default::default() };
            let flags = [D3D12_TILE_RANGE_FLAG_NONE, D3D12_TILE_RANGE_FLAG_NULL];
            let (at, counts) = ([0, 0], [tiles, every - tiles]);
            self.queue.UpdateTileMappings(
                &made,
                1,
                Some(&D3D12_TILED_RESOURCE_COORDINATE::default()),
                Some(&size),
                &heap,
                2,
                Some(flags.as_ptr()),
                Some(at.as_ptr()),
                Some(counts.as_ptr()),
                D3D12_TILE_MAPPING_FLAG_NONE,
            );
            let mut to = std::ptr::null_mut();
            from.Map(0, None, Some(&mut to)).expect("mapped");
            std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast(), data.len());
            from.Unmap(0, None);
            self.run(None, |list| list.CopyBufferRegion(&made, 0, &from, 0, data.len() as u64));
            (made, heap)
        }
    }

    fn roll(&self) -> u32 {
        let mut x = self.dice.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.dice.set(x);
        (x >> 32) as u32
    }

    fn resource(&self, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let mut made: Option<ID3D12Resource> = None;
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("memory");
        made.expect("a resource")
    }

    fn run(&self, pipeline: Option<&ID3D12PipelineState>, record: impl FnOnce(&ID3D12GraphicsCommandList)) {
        unsafe {
            let allocator: ID3D12CommandAllocator =
                self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, pipeline).expect("a list");
            record(&list);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.sent.set(self.sent.get() + 1);
            self.queue.Signal(&self.fence, self.sent.get()).expect("a signal");
            self.fence.SetEventOnCompletion(self.sent.get(), HANDLE::default()).expect("done");
            if let Err(error) = self.device.GetDeviceRemovedReason() {
                self.lose(&error);
            }
        }
    }

    fn uploaded(&self, desc: &D3D12_RESOURCE_DESC, bytes: impl FnOnce(usize) -> Vec<u8>) -> ID3D12Resource {
        let state = if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER { D3D12_RESOURCE_STATE_COMMON } else { D3D12_RESOURCE_STATE_COPY_DEST };
        let made = self.resource(D3D12_HEAP_TYPE_DEFAULT, desc, state);
        let parts = if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
            1
        } else if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D {
            u32::from(desc.MipLevels)
        } else {
            u32::from(desc.MipLevels) * u32::from(desc.DepthOrArraySize)
        };
        let mut layouts = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); parts as usize];
        let mut total = 0u64;
        unsafe {
            self.device.GetCopyableFootprints(desc, 0, parts, 0, Some(layouts.as_mut_ptr()), None, None, Some(&mut total));
            let from = self.resource(
                D3D12_HEAP_TYPE_UPLOAD,
                &buffer_of(total, D3D12_RESOURCE_FLAG_NONE),
                D3D12_RESOURCE_STATE_GENERIC_READ,
            );
            let mut data = std::ptr::null_mut();
            from.Map(0, None, Some(&mut data)).expect("mapped");
            let bytes = bytes(total as usize);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast(), bytes.len().min(total as usize));
            from.Unmap(0, None);
            self.run(None, |list| {
                if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
                    list.CopyBufferRegion(&made, 0, &from, 0, total);
                    return;
                }
                for (part, &layout) in layouts.iter().enumerate() {
                    let place = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&made),
                        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: part as u32 },
                    };
                    let source = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&from),
                        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: layout },
                    };
                    list.CopyTextureRegion(&place, 0, 0, 0, &source, None);
                }
                let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
                list.ResourceBarrier(&[crate::host::transition(&made, D3D12_RESOURCE_STATE_COPY_DEST, read)]);
            });
        }
        made
    }

    fn described(view: View) -> D3D12_RESOURCE_DESC {
        let flags = if view.write { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE };
        let (dimension, size, depth, mips) = match view.shape {
            "buf" | "byte" => return buffer_of(1 << 20, flags),
            "1d" => (D3D12_RESOURCE_DIMENSION_TEXTURE1D, [SIDE, 1], 1, 1),
            "1darray" => (D3D12_RESOURCE_DIMENSION_TEXTURE1D, [SIDE, 1], 12, 1),
            "2d" => (D3D12_RESOURCE_DIMENSION_TEXTURE2D, [SIDE; 2], 1, 9),
            "3d" => (D3D12_RESOURCE_DIMENSION_TEXTURE3D, [32; 2], 32, 6),
            _ => (D3D12_RESOURCE_DIMENSION_TEXTURE2D, [64; 2], 12, 7),
        };
        D3D12_RESOURCE_DESC {
            Dimension: dimension,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: depth,
            MipLevels: if view.write { 1 } else { mips },
            Format: if view.whole { DXGI_FORMAT_R32G32B32A32_UINT } else { DXGI_FORMAT_R16G16B16A16_FLOAT },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: flags,
            ..Default::default()
        }
    }

    fn texture(&self, view: View) -> ID3D12Resource {
        let desc = Self::described(view);
        if view.write {
            return self.resource(D3D12_HEAP_TYPE_DEFAULT, &desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        }
        self.uploaded(&desc, |bytes| {
            let half = || 0x3000 + self.roll() % 0xC00;
            let word = || match (view.whole, view.shape) {
                (true, _) => self.roll() % 4,
                (false, "buf" | "byte") => (0.05 + (self.roll() % 9500) as f32 / 10_000.0).to_bits(),
                (false, _) => half() | half() << 16,
            };
            (0..bytes / 4).flat_map(|_| word().to_le_bytes()).collect()
        })
    }

    fn describe(&self, at: D3D12_CPU_DESCRIPTOR_HANDLE, view: View, of: &ID3D12Resource, bytes: u32) {
        let typed = if view.whole { DXGI_FORMAT_R32G32B32A32_UINT } else { DXGI_FORMAT_R32G32B32A32_FLOAT };
        let format = match view.shape {
            "byte" => DXGI_FORMAT_R32_TYPELESS,
            "buf" => typed,
            _ => unsafe { of.GetDesc().Format },
        };
        let count = if view.shape == "byte" { bytes / 4 } else { bytes / 16 };
        if view.write {
            let mut desc = D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ..Default::default() };
            match view.shape {
                "buf" | "byte" => {
                    desc.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
                    desc.Anonymous.Buffer.NumElements = count;
                    let raw = view.shape == "byte";
                    desc.Anonymous.Buffer.Flags = if raw { D3D12_BUFFER_UAV_FLAG_RAW } else { D3D12_BUFFER_UAV_FLAG_NONE };
                }
                "1d" => desc.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE1D,
                "2d" => desc.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2D,
                "3d" => {
                    desc.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE3D;
                    desc.Anonymous.Texture3D.WSize = u32::MAX;
                }
                _ => {
                    desc.ViewDimension = D3D12_UAV_DIMENSION_TEXTURE2DARRAY;
                    desc.Anonymous.Texture2DArray.ArraySize = 12;
                }
            }
            unsafe { self.device.CreateUnorderedAccessView(of, None, Some(&desc), at) };
            return;
        }
        let mut desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            ..Default::default()
        };
        match view.shape {
            "buf" | "byte" => {
                desc.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
                desc.Anonymous.Buffer.NumElements = count;
                let raw = view.shape == "byte";
                desc.Anonymous.Buffer.Flags = if raw { D3D12_BUFFER_SRV_FLAG_RAW } else { D3D12_BUFFER_SRV_FLAG_NONE };
            }
            "1d" => {
                desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE1D;
                desc.Anonymous.Texture1D.MipLevels = u32::MAX;
            }
            "2d" => {
                desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
                desc.Anonymous.Texture2D.MipLevels = u32::MAX;
            }
            "3d" => {
                desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE3D;
                desc.Anonymous.Texture3D.MipLevels = u32::MAX;
            }
            "cube" => {
                desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBE;
                desc.Anonymous.TextureCube.MipLevels = u32::MAX;
            }
            "cubearray" => {
                desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBEARRAY;
                desc.Anonymous.TextureCubeArray.MipLevels = u32::MAX;
                desc.Anonymous.TextureCubeArray.NumCubes = 2;
            }
            "1darray" => {
                desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE1DARRAY;
                desc.Anonymous.Texture1DArray.MipLevels = u32::MAX;
                desc.Anonymous.Texture1DArray.ArraySize = 12;
            }
            _ => {
                desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY;
                desc.Anonymous.Texture2DArray.MipLevels = u32::MAX;
                desc.Anonymous.Texture2DArray.ArraySize = 12;
            }
        }
        unsafe { self.device.CreateShaderResourceView(of, Some(&desc), at) };
    }
}

struct Written {
    what: String,
    half: bool,
    words: Vec<u32>,
}

struct Bench<'a> {
    card: &'a Card,
    plan: &'a Plan,
    root: ID3D12RootSignature,
    heap: ID3D12DescriptorHeap,
    views: Vec<(u32, u64)>,
    table: Option<u32>,
    writes: Vec<(u32, String, View)>,
    _kept: Vec<ID3D12Resource>,
    _tiles: Vec<ID3D12Heap>,
}

impl<'a> Bench<'a> {
    fn new(card: &'a Card, plan: &'a Plan) -> Self {
        let device = &card.device;
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: HEAP,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        };
        let heap: ID3D12DescriptorHeap = unsafe { device.CreateDescriptorHeap(&desc) }.expect("a heap");
        let (first, step) = unsafe {
            (heap.GetCPUDescriptorHandleForHeapStart().ptr, device.GetDescriptorHandleIncrementSize(desc.Type) as usize)
        };
        let place = |slot: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + slot as usize * step };
        let mut textures: HashMap<View, ID3D12Resource> = HashMap::new();
        let mut kept = Vec::new();
        let mut texture = |view: View| textures.entry(view).or_insert_with(|| card.texture(view)).clone();
        let rest = View { write: false, ..plan.rest };
        let shown = texture(rest);
        for slot in 0..HEAP {
            card.describe(place(slot), rest, &shown, 1 << 20);
        }
        let memory = View { write: false, shape: "byte", whole: false };
        let nothing = card.uploaded(&buffer_of(1 << 20, D3D12_RESOURCE_FLAG_NONE), |bytes| vec![0; bytes]);
        card.describe(place(NO_MEMORY), memory, &nothing, 1 << 20);
        kept.push(nothing);
        let mut writes = Vec::new();
        for &(slot, view) in &plan.heap {
            if view.write {
                writes.push((slot, format!("heap {slot}"), view));
            } else {
                card.describe(place(slot), view, &texture(view), 1 << 20);
            }
        }
        let address = |register: u32, space: u32| D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR1 {
                    ShaderRegister: register,
                    RegisterSpace: space,
                    Flags: D3D12_ROOT_DESCRIPTOR_FLAG_DATA_VOLATILE,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let mut params = vec![D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 0,
                    RegisterSpace: 0,
                    Num32BitValues: plan.user.len().max(1) as u32,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        }];
        let (mut views, mut ranges, mut samplers, mut tiles) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        card.bound.borrow_mut().clear();
        for bound in &plan.bound {
            let whole = |data: &Vec<u8>| card.uploaded(&buffer_of(data.len() as u64, D3D12_RESOURCE_FLAG_NONE), |_| data.clone());
            let slot = TABLE + ranges.len() as u32;
            let mut range = |kind| {
                ranges.push(D3D12_DESCRIPTOR_RANGE1 {
                    RangeType: kind,
                    NumDescriptors: 1,
                    BaseShaderRegister: bound.register,
                    RegisterSpace: bound.space,
                    Flags: D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE,
                    OffsetInDescriptorsFromTableStart: slot - TABLE,
                });
            };
            match &bound.what {
                What::Constants(data) => {
                    let resource = whole(data);
                    let seen = D3D12_CONSTANT_BUFFER_VIEW_DESC {
                        BufferLocation: unsafe { resource.GetGPUVirtualAddress() },
                        SizeInBytes: (data.len() as u32).min(65_536) & !255,
                    };
                    range(D3D12_DESCRIPTOR_RANGE_TYPE_CBV);
                    unsafe { device.CreateConstantBufferView(Some(&seen), place(slot)) };
                    kept.push(resource);
                }
                What::Memory(data) => {
                    let (resource, heap) = card.wide(data);
                    let at = unsafe { resource.GetGPUVirtualAddress() };
                    card.bound.borrow_mut().push((format!("t{} of space {}", bound.register, bound.space), at));
                    views.push((params.len() as u32, at));
                    params.push(address(bound.register, bound.space));
                    kept.push(resource);
                    tiles.push(heap);
                }
                What::Words(data) => {
                    let resource = whole(data);
                    range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV);
                    card.describe(place(slot), memory, &resource, data.len() as u32);
                    kept.push(resource);
                }
                What::Seen(view) if view.write => {
                    range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV);
                    writes.push((slot, format!("u{}", bound.register), *view));
                }
                What::Seen(view) => {
                    range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV);
                    card.describe(place(slot), *view, &texture(*view), 1 << 20);
                }
                What::Sampler(compares) => samplers.push(D3D12_STATIC_SAMPLER_DESC {
                    Filter: if *compares { D3D12_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT } else { D3D12_FILTER_MIN_MAG_MIP_LINEAR },
                    AddressU: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
                    AddressV: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
                    AddressW: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
                    ComparisonFunc: if *compares { D3D12_COMPARISON_FUNC_LESS_EQUAL } else { D3D12_COMPARISON_FUNC_NEVER },
                    MaxLOD: f32::MAX,
                    ShaderRegister: bound.register,
                    RegisterSpace: bound.space,
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
                    ..Default::default()
                }),
            }
        }
        let table = (!ranges.is_empty()).then(|| {
            params.push(D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER1_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            });
            params.len() as u32 - 1
        });
        let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
            Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
            Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
                Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                    NumParameters: params.len() as u32,
                    pParameters: params.as_ptr(),
                    NumStaticSamplers: samplers.len() as u32,
                    pStaticSamplers: samplers.as_ptr(),
                    Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
                },
            },
        };
        let root = unsafe {
            let mut blob: Option<ID3DBlob> = None;
            D3D12SerializeVersionedRootSignature(&desc, &mut blob, None).expect("a root signature");
            let blob = blob.expect("a root signature");
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            device.CreateRootSignature(0, bytes).expect("a root signature")
        };
        kept.extend(textures.into_values());
        Bench { card, plan, root, heap, views, table, writes, _kept: kept, _tiles: tiles }
    }

    fn pipeline(&self, code: &[u8]) -> windows::core::Result<ID3D12PipelineState> {
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        unsafe { self.card.device.CreateComputePipelineState(&desc) }
    }

    fn new_writes(&self) -> Vec<ID3D12Resource> {
        let (first, step) = unsafe {
            let step = self.card.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            (self.heap.GetCPUDescriptorHandleForHeapStart().ptr, step as usize)
        };
        let made = |&(slot, _, view): &(u32, String, View)| {
            let resource = self.card.texture(view);
            self.card.describe(D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + slot as usize * step }, view, &resource, 1 << 20);
            resource
        };
        self.writes.iter().map(made).collect()
    }

    fn bind(&self, list: &ID3D12GraphicsCommandList) {
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            if !self.plan.user.is_empty() {
                list.SetComputeRoot32BitConstants(0, self.plan.user.len() as u32, self.plan.user.as_ptr().cast(), 0);
            }
            for &(param, at) in &self.views {
                list.SetComputeRootShaderResourceView(param, at);
            }
            if let Some(table) = self.table {
                let step = self.card.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
                let first = self.heap.GetGPUDescriptorHandleForHeapStart().ptr;
                let at = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: first + u64::from(TABLE) * u64::from(step) };
                list.SetComputeRootDescriptorTable(table, at);
            }
        }
    }

    fn written(&self, pipeline: &ID3D12PipelineState, groups: u32) -> Vec<Written> {
        let resources = self.new_writes();
        let mut copies = Vec::new();
        self.card.run(Some(pipeline), |list| unsafe {
            self.bind(list);
            list.Dispatch(groups, 1, 1);
            for resource in &resources {
                let desc = resource.GetDesc();
                let states = (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
                list.ResourceBarrier(&[crate::host::transition(resource, states.0, states.1)]);
                let mut layout = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
                let mut bytes = 0;
                self.card.device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut layout), None, None, Some(&mut bytes));
                let into = buffer_of(bytes, D3D12_RESOURCE_FLAG_NONE);
                let read = self.card.resource(D3D12_HEAP_TYPE_READBACK, &into, D3D12_RESOURCE_STATE_COPY_DEST);
                if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
                    list.CopyBufferRegion(&read, 0, resource, 0, bytes);
                } else {
                    let source = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(resource),
                        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                    };
                    let place = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&read),
                        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: layout },
                    };
                    list.CopyTextureRegion(&place, 0, 0, 0, &source, None);
                }
                copies.push((read, bytes));
            }
        });
        let read = |(copy, bytes): &(ID3D12Resource, u64)| unsafe {
            let mut data = std::ptr::null_mut();
            copy.Map(0, None, Some(&mut data)).expect("mapped");
            std::slice::from_raw_parts(data.cast::<u32>(), *bytes as usize / 4).to_vec()
        };
        let named = |((_, what, view), copy): (&(u32, String, View), _)| Written {
            what: what.clone(),
            half: !view.whole && !matches!(view.shape, "buf" | "byte"),
            words: read(copy),
        };
        self.writes.iter().zip(&copies).map(named).collect()
    }

    fn times(&self, pipelines: &[&ID3D12PipelineState], groups: u32, rounds: u32) -> Vec<Vec<f64>> {
        let count = 2 * rounds * pipelines.len() as u32;
        let _writes = self.new_writes();
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 };
        let mut heap: Option<ID3D12QueryHeap> = None;
        unsafe {
            self.card.device.CreateQueryHeap(&desc, &mut heap).expect("a query heap");
            let heap = heap.expect("a query heap");
            let into = buffer_of(u64::from(count) * 8, D3D12_RESOURCE_FLAG_NONE);
            let read = self.card.resource(D3D12_HEAP_TYPE_READBACK, &into, D3D12_RESOURCE_STATE_COPY_DEST);
            let all = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
            for round in 0..rounds {
                self.card.run(None, |list| {
                    self.bind(list);
                    list.SetPipelineState(pipelines[round as usize % pipelines.len()]);
                    list.Dispatch(groups, 1, 1);
                    for turn in 0..pipelines.len() {
                        let n = (round as usize + turn) % pipelines.len();
                        let at = 2 * (round * pipelines.len() as u32 + n as u32);
                        list.SetPipelineState(pipelines[n]);
                        list.ResourceBarrier(std::slice::from_ref(&all));
                        list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, at);
                        list.Dispatch(groups, 1, 1);
                        list.ResourceBarrier(std::slice::from_ref(&all));
                        list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, at + 1);
                    }
                    let first = 2 * round * pipelines.len() as u32;
                    let some = 2 * pipelines.len() as u32;
                    list.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, first, some, &read, u64::from(first) * 8);
                });
            }
            let mut data = std::ptr::null_mut();
            read.Map(0, None, Some(&mut data)).expect("mapped");
            let ticks = std::slice::from_raw_parts(data.cast::<u64>(), count as usize);
            let each = self.card.queue.GetTimestampFrequency().expect("a clock") as f64 / 1000.0;
            let of = |n: usize| {
                (0..rounds as usize).map(|r| 2 * (r * pipelines.len() + n)).map(|at| (ticks[at + 1] - ticks[at]) as f64 / each).collect()
            };
            (0..pipelines.len()).map(of).collect()
        }
    }
}

fn full(half: u32) -> f32 {
    let (sign, exponent, rest) = (half >> 15 & 1, half >> 10 & 31, half & 1023);
    let size = match exponent {
        0 => rest as f32 * 2f32.powi(-24),
        31 if rest == 0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + rest as f32 / 1024.0) * 2f32.powi(exponent as i32 - 15),
    };
    if sign == 1 { -size } else { size }
}

fn apart(a: &[Written], b: &[Written]) -> (usize, usize, usize, String) {
    let (mut all, mut exactly, mut nearly, mut first) = (0, 0, 0, String::new());
    for (a, b) in a.iter().zip(b) {
        for (n, (&x, &y)) in a.words.iter().zip(&b.words).enumerate() {
            all += usize::from(x != 0 || y != 0);
            if x == y {
                continue;
            }
            exactly += 1;
            let numbers = |w: u32| if a.half { [full(w & 0xFFFF), full(w >> 16)] } else { [f32::from_bits(w); 2] };
            let near = |p: f32, q: f32| (p.is_nan() && q.is_nan()) || p == q || (p - q).abs() <= 0.02 * p.abs().max(q.abs()) + 1e-3;
            let (p, q) = (numbers(x), numbers(y));
            if !(near(p[0], q[0]) && near(p[1], q[1])) {
                nearly += 1;
                if first.is_empty() {
                    first = format!("{} word {n}: {x:08x} {p:?}, {y:08x} {q:?}", a.what);
                }
            }
        }
    }
    (all, exactly, nearly, first)
}

fn keep(path: &Path, written: &[Written]) {
    let mut bytes = Vec::new();
    for one in written {
        for number in [one.what.len(), usize::from(one.half), one.words.len()] {
            bytes.extend((number as u32).to_le_bytes());
        }
        bytes.extend(one.what.as_bytes());
        bytes.extend(one.words.iter().flat_map(|word| word.to_le_bytes()));
    }
    std::fs::write(path, bytes).expect("the words of the software card, kept");
}

fn kept(path: &Path) -> Option<Vec<Written>> {
    fn cut<'a>(rest: &mut &'a [u8], bytes: usize) -> &'a [u8] {
        let (first, others) = rest.split_at(bytes);
        *rest = others;
        first
    }
    fn number(rest: &mut &[u8]) -> usize {
        u32::from_le_bytes(cut(rest, 4).try_into().expect("four bytes")) as usize
    }
    let bytes = std::fs::read(path).ok()?;
    let mut rest = &bytes[..];
    let mut written = Vec::new();
    while !rest.is_empty() {
        let [named, half, words] = [number(&mut rest), number(&mut rest), number(&mut rest)];
        let what = String::from_utf8_lossy(cut(&mut rest, named)).into_owned();
        let words = cut(&mut rest, 4 * words).chunks_exact(4).map(|word| u32::from_le_bytes(word.try_into().expect("a word"))).collect();
        written.push(Written { what, half: half != 0, words });
    }
    Some(written)
}

fn middle(times: &[f64]) -> f64 {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

#[test]
#[ignore = "runs the forms of the compute programs of COROQ_TEST_TWINS on the cards of COROQ_TEST_CARDS, compares and times them"]
fn the_forms_of_a_compute_program_write_the_same() {
    let asked = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    if let Some(own) = asked("COROQ_TEST_WARP_DLL") {
        let own: Vec<u16> = own.encode_utf16().chain([0]).collect();
        let loaded = unsafe { windows::Win32::System::LibraryLoader::LoadLibraryW(windows::core::PCWSTR(own.as_ptr())) };
        loaded.expect("the software card asked for");
    }
    let folder = PathBuf::from(asked(PLANS).expect("COROQ_TEST_TWINS"));
    let forms = asked(FORMS).expect("COROQ_TEST_FORMS");
    let forms: Vec<(&str, PathBuf)> =
        forms.split(';').map(|form| form.split_once('=').expect("name=folder")).map(|(name, at)| (name, PathBuf::from(at))).collect();
    let references = PathBuf::from(asked(REFERENCE).expect("COROQ_TEST_REFERENCE: a folder for what the software card writes"));
    std::fs::create_dir_all(&references).expect("a folder for what the software card writes");
    let cards = asked(CARDS).unwrap_or_else(|| "warp".to_owned());
    let cards: Vec<Card> = cards.split(';').map(|word| Card::named(word, &references)).collect();
    let threads = asked(GROUPS).map_or(32_768, |v| v.parse().expect("a number of threads"));
    let only = asked(ONLY).unwrap_or_default();
    for card in &cards {
        println!("card\t{}\twaves {:?}", card.name, card.lanes);
    }
    let mut plans: Vec<PathBuf> = std::fs::read_dir(&folder)
        .expect("the plans")
        .map(|entry| entry.expect("a plan").path())
        .filter(|path| path.extension().is_some_and(|e| e == "plan"))
        .filter(|path| only.is_empty() || only.contains(&*path.file_stem().expect("a name").to_string_lossy()))
        .collect();
    plans.sort();
    for path in plans {
        let plan = match plan(&path) {
            Ok(plan) => plan,
            Err(why) => {
                println!("{}\tleft\t{why}", path.display());
                continue;
            }
        };
        let most = (threads / plan.threads).max(1);
        let codes: Vec<(&str, Vec<u8>)> = forms
            .iter()
            .filter_map(|(form, at)| {
                let file = std::fs::read_dir(at).ok()?.filter_map(Result::ok).map(|e| e.path()).find(|p| {
                    p.extension().is_some_and(|e| e == "dxil") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&plan.name))
                })?;
                Some((*form, std::fs::read(file).expect("its code")))
            })
            .collect();
        let words = |groups: u32| references.join(format!("{}-{groups}.words", plan.name));
        let done = references.join(format!("{}.done", plan.name));
        let mut reference: Option<Vec<Written>> = None;
        for card in &cards {
            let ended = std::fs::read_to_string(&done).unwrap_or_default();
            let proven = |code: &[u8]| [most, most.min(FEW)].into_iter().find(|&groups| ended.contains(&work(&path, code, groups)));
            let groups = if card.software { most } else { codes.iter().filter_map(|(_, code)| proven(code)).min().unwrap_or(0) };
            if !card.software && reference.is_none() {
                reference = kept(&words(groups));
            }
            if !card.software && plan.loose.is_some() {
                println!("{}\tleft\t{}\ta place in the heap that nothing bounds: {}", plan.name, card.name, plan.loose.as_deref().unwrap_or_default());
                continue;
            }
            card.dice.set(0x9E37_79B9_7F4A_7C15);
            let bench = Bench::new(card, &plan);
            let mut own: Option<Vec<Written>> = None;
            let mut made = Vec::new();
            for (form, code) in &codes {
                if !card.software && proven(code).is_none() {
                    println!("{}\t{form}\t{}\tleft: not to the end on the software card yet", plan.name, card.name);
                    continue;
                }
                println!("{}\t{form}\t{}\tstarted", plan.name, card.name);
                let at = Instant::now();
                let pipeline = match bench.pipeline(code) {
                    Ok(pipeline) => pipeline,
                    Err(error) => {
                        println!("{}\t{form}\t{}\trefused\t{:#010x}", plan.name, card.name, error.code().0);
                        continue;
                    }
                };
                let compiled = at.elapsed().as_millis();
                let (mut sent, mut took) = (0, 0);
                let mut written = Vec::new();
                while sent < groups && took < if card.software { 1_500 } else { BRIEF_MS } {
                    sent = match sent {
                        0 => groups.min(FEW),
                        _ if card.software => groups,
                        _ => groups.min(8 * sent),
                    };
                    let at = Instant::now();
                    written = bench.written(&pipeline, sent);
                    took = at.elapsed().as_millis();
                }
                if card.software {
                    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&done).expect("the work done");
                    writeln!(file, "{} {form}, {sent} groups", work(&path, code, sent)).expect("the work done");
                } else if sent < groups {
                    println!("{}\t{form}\t{}\tleft: too long for this card, {took} ms for {sent} groups", plan.name, card.name);
                    continue;
                }
                let empty = written.iter().all(|one| one.words.iter().all(|&word| word == 0));
                if empty {
                    println!("{}\t{form}\t{}\twrites nothing with these inputs: neither its words nor its time say anything", plan.name, card.name);
                }
                let told = |other: &Option<Vec<Written>>| {
                    other.as_ref().map_or("-".to_owned(), |other| {
                        let (all, exactly, nearly, first) = apart(other, &written);
                        format!("{exactly} words of {all} differ, {nearly} by more than 2 %{}{first}", if first.is_empty() { "" } else { ", " })
                    })
                };
                println!(
                    "{}\t{form}\t{}\tcompiled in {compiled} ms, {sent} groups in {took} ms\tagainst the first form here: {}\tagainst the first card: {}",
                    plan.name,
                    card.name,
                    told(&own),
                    told(&reference)
                );
                if took < BRIEF_MS && !empty {
                    made.push((*form, pipeline));
                }
                if card.software && own.is_none() {
                    keep(&words(sent), &written);
                }
                own.get_or_insert(written);
            }
            if !card.software && !made.is_empty() {
                let pipelines: Vec<&ID3D12PipelineState> = made.iter().map(|(_, pipeline)| pipeline).collect();
                let once: f64 = bench.times(&pipelines, groups, 2).iter().map(|t| t[1]).sum();
                let rounds = ((6_000.0 / once.max(0.05)) as u32).clamp(4, ROUNDS * 8);
                let times = bench.times(&pipelines, groups, rounds);
                let base = middle(&times[0]);
                for ((form, _), times) in made.iter().zip(&times) {
                    let least = times.iter().copied().fold(f64::MAX, f64::min);
                    println!(
                        "time\t{}\t{form}\t{}\t{:.3} ms\tleast {least:.3}\t{:+.1} %\t{rounds} rounds of {groups} groups",
                        plan.name,
                        card.name,
                        middle(times),
                        (middle(times) / base - 1.0) * 100.0
                    );
                }
            }
            if reference.is_none() {
                reference = own;
            }
        }
    }
}

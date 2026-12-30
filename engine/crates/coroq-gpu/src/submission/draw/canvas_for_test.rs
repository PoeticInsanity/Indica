// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::emulated::samples::{Meshes, Pixels};
use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::State;
use super::indirect::{Execution, find_signature};
use super::title_for_test::{CHILD, in_a_process_with};
use crate::device::object::This;
use crate::host::HostList;
use crate::pipeline::host::emulated::tests::{Asked, Geometry, Programs, on_warp, this_cards_lines};
use crate::submission::barriers::stages::{DRAWN, INDIRECT};

pub(super) const SIDE: u32 = 256;
const PIXEL: u32 = 16;
const MESH: u32 = 10;
const STRIP: u32 = 5;

pub(super) struct Canvas {
    pub(super) queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    sent: u64,
    colour: ID3D12Resource,
    depth: ID3D12Resource,
    views: [ID3D12DescriptorHeap; 2],
    read: ID3D12Resource,
}

pub(super) fn device() -> &'static ID3D12Device {
    &crate::host::made().expect("a device").device
}

pub(super) fn resource(desc: &D3D12_RESOURCE_DESC, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let mut made: Option<ID3D12Resource> = None;
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    unsafe { device().CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("a resource");
    made.expect("a resource")
}

fn plane(format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: SIDE.into(),
        Height: SIDE,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    resource(&desc, D3D12_HEAP_TYPE_DEFAULT, state)
}

fn heap(kind: D3D12_DESCRIPTOR_HEAP_TYPE) -> ID3D12DescriptorHeap {
    let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: 1, ..Default::default() };
    unsafe { device().CreateDescriptorHeap(&desc) }.expect("a heap")
}

fn copied(texture: &ID3D12Resource, format: DXGI_FORMAT, pixel: u32, read: &ID3D12Resource, at: u64, list: &ID3D12GraphicsCommandList) {
    let place = |resource: &ID3D12Resource, kind, anonymous| D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(resource) },
        Type: kind,
        Anonymous: anonymous,
    };
    let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        Offset: at,
        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
            Format: format,
            Width: SIDE,
            Height: SIDE,
            Depth: 1,
            RowPitch: SIDE * pixel,
        },
    };
    let from = place(
        texture,
        D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    );
    let to = place(
        read,
        D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
    );
    unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
}

#[derive(Clone, Copy)]
pub(super) struct Draw<'a> {
    pub(super) pipeline: This,
    pub(super) constants: [u32; 4],
    pub(super) what: What<'a>,
}

#[derive(Clone, Copy)]
pub(super) enum What<'a> {
    Groups(u32),
    Records { records: &'a ID3D12Resource, at: u64, stride: u32, most: u32, count: Option<(&'a ID3D12Resource, u64)> },
    Strip,
    Heap(This),
    Other(&'a dyn Fn(&HostList)),
}

impl Canvas {
    pub(super) fn of(pixel: Pixels) -> Self {
        Self::new(Asked { geometry: Geometry::Strip, pixel }.target())
    }

    fn new(colour: DXGI_FORMAT) -> Self {
        let target = plane(colour, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
        let depth = plane(DXGI_FORMAT_R32_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        let views = [heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV), heap(D3D12_DESCRIPTOR_HEAP_TYPE_DSV)];
        let of_depth = D3D12_DEPTH_STENCIL_VIEW_DESC {
            Format: DXGI_FORMAT_D32_FLOAT,
            ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let read = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(SIDE * SIDE * (PIXEL + 4)),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        unsafe {
            device().CreateRenderTargetView(&target, None, views[0].GetCPUDescriptorHandleForHeapStart());
            device().CreateDepthStencilView(&depth, Some(&of_depth), views[1].GetCPUDescriptorHandleForHeapStart());
            Canvas {
                queue: device().CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue"),
                fence: device().CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                sent: 0,
                colour: target,
                depth,
                views,
                read: resource(&read, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST),
            }
        }
    }

    pub(super) fn begun(&self, list: &HostList) {
        let raw: &ID3D12GraphicsCommandList = &list.list;
        unsafe {
            let [target, depth] = self.views.each_ref().map(|heap| heap.GetCPUDescriptorHandleForHeapStart());
            raw.ClearRenderTargetView(target, &[0.0; 4], None);
            raw.ClearDepthStencilView(depth, D3D12_CLEAR_FLAG_DEPTH, 1.0, 0, None);
            raw.OMSetRenderTargets(1, Some(&target), false, Some(&depth));
            raw.RSSetViewports(&[D3D12_VIEWPORT { Width: SIDE as f32, Height: SIDE as f32, MaxDepth: 1.0, ..Default::default() }]);
            raw.RSSetScissorRects(&[RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }]);
        }
    }

    fn read_back(&mut self, list: &HostList) -> Picture {
        let format = unsafe { self.colour.GetDesc() }.Format;
        let pixel = if format == DXGI_FORMAT_R32G32B32A32_UINT { PIXEL } else { 8 };
        let (colour_bytes, depth_at) = (SIDE * SIDE * pixel, u64::from(SIDE * SIDE * PIXEL));
        let swap = |to_read: bool| {
            let of = |resource, used| {
                if to_read {
                    crate::host::transition(resource, used, D3D12_RESOURCE_STATE_COPY_SOURCE)
                } else {
                    crate::host::transition(resource, D3D12_RESOURCE_STATE_COPY_SOURCE, used)
                }
            };
            let raw: &ID3D12GraphicsCommandList = &list.list;
            let both = [of(&self.colour, D3D12_RESOURCE_STATE_RENDER_TARGET), of(&self.depth, D3D12_RESOURCE_STATE_DEPTH_WRITE)];
            unsafe { raw.ResourceBarrier(&both) };
        };
        swap(true);
        copied(&self.colour, format, pixel, &self.read, 0, &list.list);
        copied(&self.depth, DXGI_FORMAT_R32_FLOAT, 4, &self.read, depth_at, &list.list);
        swap(false);
        self.sent_and_done(list);
        let words = |from: u64, bytes: u32| words_of(&self.read, from, bytes as usize / 4);
        Picture { colour: words(0, colour_bytes), depth: words(depth_at, SIDE * SIDE * 4), pixel: pixel as usize / 4 }
    }

    pub(super) fn sent_and_done(&mut self, list: &HostList) {
        unsafe { list.list.lifecycle().Close() }.expect("closed");
        self.goes(list);
    }

    pub(super) fn goes(&mut self, list: &HostList) {
        unsafe {
            self.queue.ExecuteCommandLists(&[Some(list.list.lifecycle().cast().expect("a list"))]);
            self.sent += 1;
            self.queue.Signal(&self.fence, self.sent).expect("signal");
            self.fence.SetEventOnCompletion(self.sent, HANDLE::default()).expect("done");
        }
        crate::host::stop_if_lost(device(), "a list of the tests");
    }

    pub(super) fn drawn(&mut self, draws: &[Draw]) -> Picture {
        self.drawn_with(&[], draws)
    }

    pub(super) fn drawn_with(&mut self, heaps: &[This], draws: &[Draw]) -> Picture {
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        self.begun(&list);
        let _until_it_is_done = recorded_with(&list, heaps, draws);
        self.read_back(&list)
    }
}

const TOLD: &str = "picture| ";

impl Canvas {
    pub(super) fn told(&mut self, what: &str, draws: &[Draw]) {
        let picture = self.drawn(draws);
        println!("{TOLD}{what}: {} covered, {}", picture.covered(), picture.digest());
    }
}

pub(super) fn says_its_card() -> bool {
    for line in this_cards_lines() {
        println!("{line}");
    }
    if !on_warp() {
        let adapter = unsafe { device().GetAdapterLuid() };
        println!("{TOLD}drawn by the adapter {:x}-{:x}", adapter.HighPart, adapter.LowPart);
    }
    crate::host::card_as::sheet().is_some()
}

const SIMULATED: &str = "COROQ_CARD_AS";
const EVEN_SHORT_OF_MEMORY: (&str, &str) = ("COROQ_COMPILE_COMMIT_GUARD", "0");

pub(super) fn both_ways_in_a_process(module: &str, name: &str) {
    both_ways_in_a_process_with(module, name, &[]);
}

pub(super) fn both_ways_in_a_process_with(module: &str, name: &str, more: &[(&str, &str)]) {
    if std::env::var_os(SIMULATED).is_some() {
        return println!("{SIMULATED} is set, both ways are drawn on the whole card only");
    }
    in_a_process_with(module, name, on_warp(), &[&[EVEN_SHORT_OF_MEMORY], more].concat());
}

pub(super) fn the_same_pictures_on(cards: &[&str], module: &str, name: &str) {
    let drawn_as = |card: Option<&str>| {
        let mut test = std::process::Command::new(std::env::current_exe().expect("test executable"));
        test.args(["--exact", &format!("{}::{name}", module.split_once("::").expect("a module").1)])
            .args(["--nocapture", "--test-threads=1", "--include-ignored"])
            .env(CHILD, "1")
            .envs(on_warp().then_some(("COROQ_D3D12_WARP", "1")))
            .envs([EVEN_SHORT_OF_MEMORY])
            .env_remove(SIMULATED)
            .envs(card.map(|card| (SIMULATED, card)));
        let output = test.output().expect("run the test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        let failed = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success() && said.contains("1 passed"), "{card:?}: {}\n{said}\n{failed}", output.status);
        said
    };
    let pictures = |said: &str| -> Vec<String> { said.lines().filter_map(|l| l.strip_prefix(TOLD)).map(str::to_owned).collect() };
    let native = pictures(&drawn_as(None));
    assert!(native.len() > SHAPES.len());
    for card in cards {
        let said = drawn_as(Some(card));
        for line in said.lines().filter(|l| l.starts_with("mesh programs:") || l.starts_with("barycentric weights:")) {
            println!("{card}: {line}");
        }
        assert_eq!(pictures(&said), native, "{card}");
        println!("{card}: the same {} pictures", native.len());
    }
}

pub(super) fn words_of(read: &ID3D12Resource, from: u64, words: usize) -> Vec<u32> {
    unsafe {
        let mut at = std::ptr::null_mut();
        read.Map(0, None, Some(&mut at)).expect("mapped");
        let words = std::slice::from_raw_parts(at.cast::<u8>().add(from as usize).cast::<u32>(), words).to_vec();
        read.Unmap(0, None);
        words
    }
}

pub(super) fn recorded(list: &HostList, draws: &[Draw]) {
    drop(recorded_with(list, &[], draws));
}

fn recorded_with(list: &HostList, heaps: &[This], draws: &[Draw]) -> State {
    let mut state = State::default();
    state.set_topology(list, STRIP);
    state.set_heaps(heaps);
    for draw in draws {
        state.set_pipeline(draw.pipeline);
        state.set_constants(false, 0, &draw.constants, 0);
        match draw.what {
            What::Groups(groups) => state.dispatch_mesh(list, groups),
            What::Strip => state.draw(list, 4, 1, 0, 0),
            What::Heap(heap) => state.set_heaps(&[heap]),
            What::Other(work) => {
                work(list);
                state.host_pipeline = 0;
                state.host_roots[1] = 0;
            }
            What::Records { records, at, stride, most, count } => {
                let p = crate::pipeline::host_pipeline(draw.pipeline).expect("a pipeline");
                let spec = (MESH, stride, most);
                let drawn = match p.emulated {
                    Some(corners) => match state.groups_drawn(list, (&p.name, corners), spec, (records, at)) {
                        None => continue,
                        drawn => drawn,
                    },
                    None => None,
                };
                assert!(state.prepare_raster(list, false, true));
                let (as_mesh, signature, records, at) = match drawn {
                    Some((signature, draws, at)) => {
                        state.pose_triangles(list);
                        (false, signature, draws, at)
                    }
                    None => (true, find_signature(MESH, stride).expect("a signature"), records.clone(), at),
                };
                let run = Execution::of(at, count.map_or(0, |c| c.1), most);
                list.list.notes().next_call(DRAWN | INDIRECT);
                list.list.execute_indirect(as_mesh, signature, &records, count.map(|c| c.0), run);
            }
        }
    }
    state
}

pub(super) struct Picture {
    pub(super) colour: Vec<u32>,
    pub(super) depth: Vec<u32>,
    pixel: usize,
}

impl Picture {
    pub(super) fn covered(&self) -> usize {
        self.colour.chunks(self.pixel).filter(|p| p.iter().any(|&w| w != 0)).count()
    }

    fn digest(&self) -> String {
        let mut all = blake3::Hasher::new();
        for word in self.colour.iter().chain(&self.depth) {
            all.update(&word.to_le_bytes());
        }
        all.finalize().to_hex()[..16].to_owned()
    }

    pub(super) fn unlike(&self, other: &Picture) -> [usize; 2] {
        let pixels = self.colour.chunks(self.pixel).zip(other.colour.chunks(self.pixel)).filter(|(a, b)| a != b).count();
        [pixels, self.depth.iter().zip(&other.depth).filter(|(a, b)| a != b).count()]
    }
}

pub(super) const PLAIN: Meshes = Meshes {
    threads: 64,
    vertices: 64,
    primitives: 64,
    counted: false,
    clipped: false,
    of_primitives: false,
    first_lane: false,
    cut_short: false,
    quads: false,
    shared: false,
    voted: false,
    in_parts: false,
};

pub(super) const SHAPES: [(&str, Meshes, u32); 16] = [
    ("a quad", Meshes { threads: 4, vertices: 4, primitives: 2, ..PLAIN }, 2),
    ("a single triangle", Meshes { threads: 3, vertices: 3, primitives: 1, ..PLAIN }, 2),
    ("more threads than vertices", Meshes { threads: 64, vertices: 24, primitives: 40, ..PLAIN }, 8),
    ("as many of all", PLAIN, 8),
    ("the most threads", Meshes { threads: 128, vertices: 128, primitives: 128, ..PLAIN }, 8),
    ("256 vertices and primitives", Meshes { threads: 128, vertices: 256, primitives: 256, ..PLAIN }, 8),
    ("real counts, some groups empty", Meshes { primitives: 5, counted: true, ..PLAIN }, 8),
    ("real counts of large groups", Meshes { threads: 128, vertices: 128, primitives: 126, counted: true, ..PLAIN }, 8),
    ("clip distances", Meshes { clipped: true, ..PLAIN }, 8),
    ("attributes of primitives", Meshes { of_primitives: true, counted: true, ..PLAIN }, 8),
    ("first lane reads", Meshes { first_lane: true, ..PLAIN }, 8),
    ("values of the quad's lanes", Meshes { quads: true, ..PLAIN }, 8),
    ("values of other threads", Meshes { threads: 128, vertices: 128, primitives: 128, shared: true, ..PLAIN }, 8),
    ("lanes that vote", Meshes { voted: true, ..PLAIN }, 8),
    ("outputs written in parts", Meshes { in_parts: true, ..PLAIN }, 8),
    ("all of it", ALL, 8),
];

pub(super) const ALL: Meshes = Meshes {
    threads: 128,
    vertices: 96,
    primitives: 100,
    counted: true,
    clipped: true,
    of_primitives: true,
    first_lane: true,
    cut_short: false,
    quads: true,
    shared: true,
    voted: true,
    in_parts: true,
};

pub(super) fn programs(mesh: Meshes, pixel: Pixels) -> Programs {
    Programs::of(Asked { geometry: Geometry::Groups(mesh), pixel })
}

pub(super) fn strip(pixel: Pixels) -> Programs {
    Programs::of(Asked { geometry: Geometry::Strip, pixel })
}

pub(super) fn groups(pipeline: This, constants: [u32; 4], groups: u32) -> Draw<'static> {
    Draw { pipeline, constants, what: What::Groups(groups) }
}

pub(super) fn constants(salt: u32, rejected: u32, columns: u32) -> [u32; 4] {
    [salt.wrapping_mul(0x9e37_79b1), rejected, columns, 0]
}

pub(super) fn strips(pipeline: This) -> [Draw<'static>; 3] {
    [1, 2, 3].map(|salt| Draw { pipeline, constants: constants(salt, 0, 0), what: What::Strip })
}

pub(super) fn same(canvas: &mut Canvas, what: &str, native: &[Draw], emulated: &[Draw]) -> usize {
    let (a, b) = (canvas.drawn(native), canvas.drawn(emulated));
    let covered = a.covered();
    assert_eq!(a.unlike(&b), [0, 0], "{what}: pixels unlike in colour, in depth ({covered} drawn natively, {} emulated)", b.covered());
    covered
}

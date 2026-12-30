// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use coroq_shader::emit::emulated::samples::Pixels;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::super::canvas_for_test::{constants, strip, words_of};
use super::super::title_for_test::calls::{self, Call};
use super::super::title_for_test::{Dice, PLANE, buffer, in_a_process_with, is_the_child, made, object, texture, view_heap, words};
use super::pass::Launch;
use super::*;
use crate::device::object::This;
use crate::diag::card_time::name_guest_phase;
use crate::memory::host_pools::Pool;
use crate::pipeline::Shader;
use crate::pipeline::host::emulated::tests::{Asked, Geometry};
use crate::presentation::upscale::rr::bench::Bench;
use crate::presentation::upscale::rr::hit::ENTRY_BYTES;
use crate::submission::barriers::{
    ACCESS_COMMON, GlobalBarrier, LAYOUT_COPY_SOURCE, LAYOUT_RENDER_TARGET, LAYOUT_UNORDERED_ACCESS, SYNC_ALL, TextureBarrier,
    record_groups,
};
use crate::submission::list::missing_tests::program;
use crate::submission::queue::host_queues::GRAPHICS;
use crate::submission::{descriptor, list};
use crate::textures::resource::{PAGEABLE_IIDS, host_copy, host_copy_made};

const TREES_PHASE: &str = "phase 76: g-buffer, trees";
const GRASS_PHASE: &str = "phase 77: g-buffer, grass";
const EVERYTHING: GlobalBarrier = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] };
const EVEN_SHORT_OF_MEMORY: (&str, &str) = ("COROQ_COMPILE_COMMIT_GUARD", "0");
const NOTHING: This = std::ptr::null();
const TRIANGLE_STRIP: u32 = 5;

const THREE_BY_THREE: Sizes = sizes([640, 368], [256, 128], [3, 3], 8);

const fn sizes(depth: [u32; 2], map: [u32; 2], taps: [u32; 2], levels: u32) -> Sizes {
    Sizes { depth, map, taps, levels }
}

#[test]
fn it_follows_the_trees_or_the_phases_named() {
    let has = |value: &str| {
        [TREES_PHASE, "phase 69: g-buffer, props", "phase 7", "sums"].map(|phase| Which::asked(value).has(phase))
    };
    assert_eq!([has("1"), has("on")], [[true, false, false, false]; 2]);
    assert_eq!(has("76, 69"), [true, true, false, false]);
    assert_eq!(has("7"), [false, false, true, false]);
    for off in ["", "0", "off", "trees", "76;69"] {
        assert_eq!((Which::asked(off), has(off)), (Which::None, [false; 4]), "{off}");
    }
}

#[test]
fn four_levels_go_at_once_and_each_launch_reads_the_level_before() {
    let launch = |from, words, groups| Launch { from, words, groups };
    let launches: Vec<_> = THREE_BY_THREE.launches().collect();
    assert_eq!(launches, [launch(0, [640, 368, 256, 128, 3, 3, 4], [32, 16]), launch(4, [32, 16, 16, 8, 3, 3, 4], [2, 1])]);
    let launches: Vec<_> = sizes([2560, 1440], [1024, 512], [3, 3], 10).launches().collect();
    let wanted = [
        launch(0, [2560, 1440, 1024, 512, 3, 3, 4], [128, 64]),
        launch(4, [128, 64, 64, 32, 3, 3, 4], [8, 4]),
        launch(8, [8, 4, 4, 2, 3, 3, 2], [1, 1]),
    ];
    assert_eq!(launches, wanted);
    let last = sizes([1712, 960], [512, 256], [4, 4], 9).launches().last();
    assert_eq!(last, Some(launch(8, [4, 2, 2, 1, 4, 4, 1], [1, 1])));
}

pub(super) fn as_the_title_makes_it(of: &Sizes, depth: &[f32]) -> Vec<Vec<f32>> {
    let pixel = |side: usize, texel: u32, tap: u32| {
        let [read, written] = [of.depth[side] as f32, of.map[side] as f32];
        let at = (tap as f32 + 0.5).mul_add(1.0 / read, texel as f32 * (1.0 / written)) + (1.0 / 512.0) / read;
        ((at * read) as u32).min(of.depth[side] - 1)
    };
    let every = |[across, down]: [u32; 2]| (0..down).flat_map(move |y| (0..across).map(move |x| [x, y]));
    let first = every(of.map).map(|[x, y]| {
        let taps = every(of.taps).map(|[i, j]| depth[(pixel(1, y, j) * of.depth[0] + pixel(0, x, i)) as usize]);
        taps.fold(f32::INFINITY, f32::min)
    });
    let mut levels = vec![first.collect::<Vec<_>>()];
    for level in 1..of.levels {
        let ([across, down], before) = (of.level(level - 1), &levels[level as usize - 1]);
        let next = every(of.level(level)).map(|[x, y]| {
            let four = every([2, 2]).map(|[i, j]| [2 * x + i, 2 * y + j]).filter(|&[x, y]| x < across && y < down);
            four.map(|[x, y]| before[(y * across + x) as usize]).fold(f32::INFINITY, f32::min)
        });
        let next = next.collect();
        levels.push(next);
    }
    levels
}

#[derive(Clone, Copy)]
struct Place {
    subresource: u32,
    offset: u64,
    rows: D3D12_SUBRESOURCE_FOOTPRINT,
}

fn places(format: DXGI_FORMAT, sizes: impl IntoIterator<Item = [u32; 2]>) -> Vec<Place> {
    let mut offset = 0;
    let place = |(subresource, [width, height]): (u32, [u32; 2])| {
        let pitch = (4 * width).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let rows = D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: width, Height: height, Depth: 1, RowPitch: pitch };
        let place = Place { subresource, offset, rows };
        offset = place.end().next_multiple_of(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT.into());
        place
    };
    (0..).zip(sizes).map(place).collect()
}

impl Place {
    fn end(&self) -> u64 {
        self.offset + u64::from(self.rows.RowPitch * self.rows.Height)
    }

    fn copy(&self, list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, buffer: &ID3D12Resource, back: bool) {
        let of = |resource: &ID3D12Resource, kind, anonymous| D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(resource) },
            Type: kind,
            Anonymous: anonymous,
        };
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: self.offset, Footprint: self.rows };
        let there = of(
            texture,
            D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: self.subresource },
        );
        let here = of(
            buffer,
            D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        );
        let (to, from) = if back { (here, there) } else { (there, here) };
        unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
    }

    fn read(&self, buffer: &ID3D12Resource) -> Vec<f32> {
        let across = self.rows.RowPitch as usize / 4;
        let all = words_of(buffer, self.offset, across * self.rows.Height as usize);
        all.chunks(across).flat_map(|row| &row[..self.rows.Width as usize]).map(|&word| f32::from_bits(word)).collect()
    }
}

fn picture_of(format: DXGI_FORMAT, size: [u32; 2], levels: u32, flags: D3D12_RESOURCE_FLAGS) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC { Width: size[0].into(), Height: size[1], Format: format, Flags: flags, ..texture(PLANE, 64, 1, levels as u16) }
}

fn seen_as(format: DXGI_FORMAT) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
    }
}

fn on(device: &ID3D12Device, desc: &D3D12_RESOURCE_DESC, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("a resource");
    made.expect("a resource")
}

struct Alone {
    bench: Bench,
    list: ID3D12GraphicsCommandList7,
    depth: ID3D12Resource,
    map: ID3D12Resource,
}

impl Alone {
    fn new(of: &Sizes) -> Self {
        let bench = Bench::new();
        let list = bench.list.cast().expect("a list with the barriers the engine records");
        let new = |desc: &D3D12_RESOURCE_DESC, state| on(&bench.device, desc, D3D12_HEAP_TYPE_DEFAULT, state);
        let as_drawn = picture_of(DXGI_FORMAT_R32G8X24_TYPELESS, of.depth, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
        let depth = new(&as_drawn, D3D12_RESOURCE_STATE_COPY_DEST);
        let map = new(&map_of(of), D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        Alone { bench, list, depth, map }
    }

    fn draw(&self, of: &Sizes, texels: &[f32]) -> ID3D12Resource {
        let place = places(DXGI_FORMAT_R32_TYPELESS, [of.depth])[0];
        let (upload, at) = self.bench.upload(place.end());
        for (row, texels) in texels.chunks(of.depth[0] as usize).enumerate() {
            let at = unsafe { at.add(row * place.rows.RowPitch as usize) }.cast::<f32>();
            unsafe { at.copy_from_nonoverlapping(texels.as_ptr(), texels.len()) };
        }
        place.copy(&self.list, &self.depth, &upload, false);
        let drawn = crate::host::transition(&self.depth, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        unsafe { self.list.ResourceBarrier(&[drawn]) };
        upload
    }

    fn made_again(&self, of: &Sizes, pass: &Pass) {
        let set = pass.next_set();
        let reads = |at| {
            let view = seen_as(DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS);
            unsafe { self.bench.device.CreateShaderResourceView(&self.depth, Some(&view), at) };
            Some(self.depth.clone())
        };
        assert_eq!(pass.sees(set, reads, &self.map, of.levels).as_ref(), Some(&self.depth));
        pass.record(&self.list, set, *of, &Around { depth: self.depth.clone(), map: self.map.clone() });
    }
}

fn map_of(of: &Sizes) -> D3D12_RESOURCE_DESC {
    picture_of(DXGI_FORMAT_R32_FLOAT, of.map, of.levels, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
}

#[test]
fn each_form_keeps_the_farthest_of_the_points_the_title_reads() {
    let all = [
        sizes([512, 256], [256, 128], [2, 2], 8),
        sizes([480, 368], [256, 128], [2, 3], 8),
        sizes([512, 480], [256, 128], [2, 4], 8),
        sizes([640, 256], [256, 128], [3, 2], 8),
        THREE_BY_THREE,
        sizes([640, 480], [256, 128], [3, 4], 8),
        sizes([1000, 256], [256, 128], [4, 2], 8),
        sizes([1000, 368], [256, 128], [4, 3], 8),
        sizes([1712, 960], [512, 256], [4, 4], 9),
        sizes([853, 479], [256, 128], [4, 4], 8),
        sizes([2560, 1440], [1024, 512], [3, 3], 10),
    ];
    let forms: std::collections::BTreeSet<_> = all.iter().map(|of| of.taps).collect();
    assert_eq!(forms, MAKERS.iter().map(|maker| maker.1).collect());
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    for of in all {
        let texels: Vec<f32> = (0..of.depth[0] * of.depth[1]).map(|_| (dice.roll() >> 40) as f32 / 16_777_216.0).collect();
        let alone = Alone::new(&of);
        let _upload = alone.draw(&of, &texels);
        let pass = Pass::new(&alone.bench.device).expect("the passes");
        alone.made_again(&of, &pass);
        let levels = places(DXGI_FORMAT_R32_FLOAT, (0..of.levels).map(|level| of.level(level)));
        let room = levels.last().expect("a level").end();
        let back = on(&alone.bench.device, &plain(room), D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
        record_groups(&alone.list, &[EVERYTHING], &[]);
        levels.iter().for_each(|level| level.copy(&alone.list, &alone.map, &back, true));
        alone.bench.read::<u32>(&[]);
        for (level, wanted) in levels.iter().zip(as_the_title_makes_it(&of, &texels)) {
            let seen = level.read(&back);
            let unlike = seen.iter().zip(&wanted).filter(|(seen, wanted)| seen.to_bits() != wanted.to_bits()).count();
            assert_eq!((unlike, seen.len()), (0, wanted.len()), "{of:?}, level {}", level.subresource);
        }
    }
}

fn plain(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..buffer(bytes) }
}

#[test]
fn it_waits_for_the_draws_and_what_follows_waits_for_it() {
    if !is_the_child() {
        let name = "it_waits_for_the_draws_and_what_follows_waits_for_it";
        return in_a_process_with(module_path!(), name, true, &[EVEN_SHORT_OF_MEMORY]);
    }
    crate::host::install_warp();
    let of = THREE_BY_THREE;
    let host = crate::host::made().expect("WARP");
    let new = |desc: &D3D12_RESOURCE_DESC| on(&host.device, desc, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON);
    let depth = new(&picture_of(DXGI_FORMAT_R32G8X24_TYPELESS, of.depth, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL));
    let around = Around { depth, map: new(&map_of(&of)) };
    let [depth, map] = [&around.depth, &around.map].map(|texture| texture.as_raw());
    let said = around.barriers().map(|side| side.map(|b| (b.resource, b.sync, b.access, b.layout, b.sub)));
    let [there, back] = [
        [(depth, [0x20, 0x80], [0x20, 0x80], [4, 1], WHOLE), (map, [0x1000, 0x80], [0x80, 0x10], [1, 3], WHOLE)],
        [(map, [0x80, 0x1000], [0x10, 0x80], [3, 1], WHOLE), (depth, [0x80, 0x20], [0x80, 0x20], [1, 4], WHOLE)],
    ];
    assert_eq!(said, [there, back]);

    let pass = Pass::new(&host.device).expect("the passes");
    calls::keep();
    let list = host.new_list().expect("a list");
    let raw: ID3D12GraphicsCommandList7 = list.list.lifecycle().cast().expect("a list with the barriers the engine records");
    calls::taken();
    pass.record(&raw, 0, of, &around);
    let calls = calls::taken_of(raw.as_raw() as usize);
    let kept: Vec<String> = calls
        .iter()
        .filter_map(|call| match call {
            Call::Order(waits) => Some(format!("waits {waits:x?}")),
            Call::Ran(what, [x, y, z, ..]) => Some(format!("{what} {x}x{y}x{z}")),
            _ => None,
        })
        .collect();
    assert_eq!(kept, ["waits []", "dispatch 32x16x1", "waits [[80, 80, 10, 10]]", "dispatch 2x1x1", "waits []"]);
}

struct Scene {
    allocator: This,
    heap: This,
    table: u64,
    drawn_onto: [This; 2],
    depths: [Arc<HostTexture>; 2],
    map: This,
    targets: [u64; 3],
    clears: [D3D12_CPU_DESCRIPTOR_HANDLE; 2],
    _cleared_through: ID3D12DescriptorHeap,
    maker: This,
    strip: This,
}

struct Seen {
    depth: Vec<f32>,
    map: Vec<Vec<f32>>,
}

impl Scene {
    fn new() -> Self {
        crate::host::install_warp();
        let of = THREE_BY_THREE;
        let new = |desc: D3D12_RESOURCE_DESC| {
            let made = object(&desc);
            assert!(host_copy(made).is_some());
            made
        };
        let target = Asked { geometry: Geometry::Strip, pixel: Pixels::Bits }.target();
        let colour = new(picture_of(target, of.depth, 1, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET));
        let depths = [(); 2].map(|()| {
            new(picture_of(DXGI_FORMAT_R32_TYPELESS, of.depth, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL))
        });
        let map = new(map_of(&of));

        let heap = view_heap(16, true);
        let table = descriptor::heap(heap).handle(0).expect("a place of the heap");
        let device = &crate::host::made().expect("WARP").device;
        let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV, NumDescriptors: 2, ..Default::default() };
        let cleared: ID3D12DescriptorHeap = unsafe { device.CreateDescriptorHeap(&desc) }.expect("a heap");
        let step = unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_DSV) } as usize;
        let first = unsafe { cleared.GetCPUDescriptorHandleForHeapStart() }.ptr;
        let clears = [0, 1].map(|n| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + n * step });

        let records = Box::leak(Box::new([[0u64; 8]; 3])).each_ref().map(|record| record.as_ptr() as u64);
        descriptor::create_rtv(NOTHING, colour, std::ptr::null(), records[0]);
        let drawn = D3D12_DEPTH_STENCIL_VIEW_DESC {
            Format: DXGI_FORMAT_D32_FLOAT,
            ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let copies = depths.map(|depth| host_copy_made(depth).expect("its copy"));
        for n in 0..2 {
            descriptor::create_dsv(NOTHING, depths[n], &words(&drawn), records[1 + n]);
            unsafe { device.CreateDepthStencilView(&copies[n].texture, Some(&drawn), clears[n]) };
        }
        let scene = Scene {
            allocator: made(|out| list::create_allocator(NOTHING, 0, &PAGEABLE_IIDS[1], out)),
            heap,
            table,
            drawn_onto: depths,
            depths: copies,
            map,
            targets: records,
            clears,
            _cleared_through: cleared,
            maker: Shader::pipeline_for_test(vec![program(0x2dc6_0219_2abf_6288)], None).expect("a pipeline"),
            strip: strip(Pixels::Bits).native(),
        };
        scene.reads_depth(0);
        scene.writes_level(0);
        let colour = host_copy_made(colour).expect("its copy");
        scene.recorded(None, |list, _| {
            turned(list, &colour, LAYOUT_RENDER_TARGET);
            scene.depths.iter().for_each(|depth| turned(list, depth, LAYOUT_DEPTH_STENCIL_WRITE));
            turned(list, &scene.map(), MADE_IN);
        });
        scene
    }

    fn map(&self) -> Arc<HostTexture> {
        host_copy_made(self.map).expect("its copy")
    }

    fn reads_depth(&self, depth: usize) {
        let view = words(&seen_as(DXGI_FORMAT_R32_FLOAT));
        descriptor::create_srv(NOTHING, self.drawn_onto[depth], &view, self.table + DEPTH.1 * ENTRY_BYTES);
    }

    fn reads_no_level_of(&self, depth: usize) {
        let mut view = seen_as(DXGI_FORMAT_R32_FLOAT);
        view.Anonymous.Texture2D = D3D12_TEX2D_SRV { MostDetailedMip: 1, MipLevels: 1, ..Default::default() };
        descriptor::create_srv(NOTHING, self.drawn_onto[depth], &words(&view), self.table + DEPTH.1 * ENTRY_BYTES);
    }

    fn writes_level(&self, level: u32) {
        let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_FLOAT,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: level, PlaneSlice: 0 } },
        };
        descriptor::create_uav(NOTHING, self.map, NOTHING, &words(&view), self.table + FIRST_LEVEL.1 * ENTRY_BYTES);
    }

    fn recorded(&self, phase: Option<&'static str>, record: impl FnOnce(&HostList, &mut State)) {
        let list = made(|out| list::create_list(NOTHING, 0, 0, self.allocator, NOTHING, &PAGEABLE_IIDS[1], out));
        let before = name_guest_phase(phase);
        list::with_recording(list, record).expect("a list that records");
        name_guest_phase(before);
        let close = unsafe { std::mem::transmute::<*const (), extern "system" fn(This) -> i32>((*list).table().add(9).read()) };
        assert_eq!(close(list), 0);
        let host = crate::host::made().expect("WARP");
        let (taken, order) = list::detach(&[list]);
        host.execute_late(taken, order, GRAPHICS, [0; 2]);
        let (sent, since) = (crate::host::started(), Instant::now());
        while crate::host::finished() < sent {
            assert!(since.elapsed() < Duration::from_secs(60), "not landed");
            std::thread::sleep(Duration::from_millis(2));
        }
        unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
    }

    fn title_makes_its_map(&self, sides: [f32; 4]) {
        self.recorded(None, |list, state| {
            state.set_heaps(&[self.heap]);
            state.set_table(true, DEPTH.0 as u32, self.table);
            state.set_constants(true, SIDES as u32, &sides.map(|side| (1.0 / side).to_bits()), 0);
            state.set_pipeline(self.maker);
            state.dispatch(list, 1, 1, 1, false);
        });
    }

    fn begins(&self, list: &HostList, state: &mut State, depth: usize) {
        let [width, height] = THREE_BY_THREE.depth;
        let at = self.clears[depth];
        list.list.call(move |list| unsafe { list.ClearDepthStencilView(at, D3D12_CLEAR_FLAG_DEPTH, 1.0, 0, None) });
        state.set_targets(list, &self.targets[..1], self.targets[1 + depth]);
        state.set_viewports(list, &[D3D12_VIEWPORT { Width: width as f32, Height: height as f32, MaxDepth: 1.0, ..Default::default() }]);
        state.set_scissors(list, &[RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 }]);
        state.set_topology(list, TRIANGLE_STRIP);
        state.set_pipeline(self.strip);
    }

    fn draws(&self, list: &HostList, state: &mut State, salts: &[u32]) {
        for &salt in salts {
            state.set_constants(false, 0, &constants(salt, 0, 0), 0);
            state.draw(list, 4, 1, 0, 0);
        }
    }

    fn drawn(&self, phase: &'static str, salts: &[u32]) {
        self.recorded(Some(phase), |list, state| {
            self.begins(list, state, 0);
            self.draws(list, state, salts);
        });
    }

    fn seen(&self) -> Seen {
        self.seen_with(0)
    }

    fn seen_with(&self, drawn: usize) -> Seen {
        let of = THREE_BY_THREE;
        let [depth, levels] = [
            places(DXGI_FORMAT_R32_FLOAT, [of.depth]),
            places(DXGI_FORMAT_R32_FLOAT, (0..of.levels).map(|level| of.level(level))),
        ];
        let read_back = |places: &[Place]| {
            let room = places.last().expect("a place").end();
            crate::host::made().expect("WARP").read_back_buffer(Pool::Bind, room).expect("a buffer to read")
        };
        let backs = [read_back(&depth), read_back(&levels)];
        let copies = [self.depths[drawn].texture.clone(), self.map().texture.clone()];
        let (all, onto) = ([depth.clone(), levels.clone()], backs.clone());
        self.recorded(None, |list, _| {
            let turns = [(&self.depths[drawn], LAYOUT_DEPTH_STENCIL_WRITE), (&self.map(), MADE_IN)];
            turns.iter().for_each(|&(texture, _)| turned(list, texture, LAYOUT_COPY_SOURCE));
            list.list.call(move |list| {
                for ((places, texture), back) in all.iter().zip(&copies).zip(&onto) {
                    places.iter().for_each(|place| place.copy(list, texture, back, true));
                }
            });
            turns.iter().for_each(|&(texture, layout)| turned(list, texture, layout));
        });
        Seen { depth: depth[0].read(&backs[0]), map: levels.iter().map(|level| level.read(&backs[1])).collect() }
    }
}

fn turned(list: &HostList, texture: &Arc<HostTexture>, layout: u32) {
    let (copy, from) = (texture.texture.clone(), list.layout_here(texture, 0));
    list.list.call(move |list| {
        let turn = TextureBarrier {
            sync: [SYNC_ALL; 2],
            access: [ACCESS_COMMON; 2],
            layout: [from, layout],
            resource: copy.as_raw(),
            sub: WHOLE,
            flags: 0,
        };
        record_groups(list, &[], &[turn]);
    });
    list.stated(texture, WHOLE, layout, Said { taken: false, written: true });
}

fn told() -> (u64, Vec<&'static str>) {
    (MADE.swap(0, Relaxed), std::mem::take(&mut *lock(&LEFT)).into_keys().collect())
}

fn bits(levels: &[Vec<f32>]) -> Vec<Vec<u32>> {
    levels.iter().map(|level| level.iter().map(|texel| texel.to_bits()).collect()).collect()
}

const ITS_SIDES: [f32; 4] = [256.0, 128.0, 640.0, 368.0];

#[test]
fn the_map_holds_what_the_lists_of_the_phase_have_drawn() {
    if !is_the_child() {
        let name = "the_map_holds_what_the_lists_of_the_phase_have_drawn";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), EVEN_SHORT_OF_MEMORY]);
    }
    let scene = Scene::new();
    assert_eq!(told(), (0, vec![]));
    let untouched = bits(&scene.seen().map);
    scene.drawn(TREES_PHASE, &[1, 2]);
    assert_eq!(told(), (0, vec!["the title has not made its map yet"]));
    assert_eq!(bits(&scene.seen().map), untouched);

    scene.title_makes_its_map(ITS_SIDES);
    let mut before = untouched;
    for salts in [&[1, 2, 3][..], &[4], &[5, 6, 7, 8]] {
        scene.drawn(TREES_PHASE, salts);
        assert_eq!(told(), (1, vec![]), "{salts:?}");
        let Seen { depth, map } = scene.seen();
        let drawn = depth.iter().filter(|&&depth| depth < 1.0).count();
        assert!(drawn > depth.len() / 40, "{salts:?}: {drawn} points drawn onto");
        let map = bits(&map);
        assert_eq!(map, bits(&as_the_title_makes_it(&THREE_BY_THREE, &depth)), "{salts:?}");
        assert_ne!(map, before, "{salts:?}: another picture, another map");
        before = map;
    }

    scene.drawn(GRASS_PHASE, &[9, 10]);
    assert_eq!(told(), (0, vec![]), "another phase");
    assert_eq!(bits(&scene.seen().map), before);

    scene.recorded(Some(GRASS_PHASE), |list, state| {
        scene.begins(list, state, 0);
        for (phase, salt) in [(GRASS_PHASE, 11), (TREES_PHASE, 12), (GRASS_PHASE, 13)] {
            name_guest_phase(Some(phase));
            scene.draws(list, state, &[salt]);
        }
    });
    assert_eq!(told(), (1, vec![]), "a list of several phases");
    let Seen { depth, map } = scene.seen();
    assert_eq!(bits(&map), bits(&as_the_title_makes_it(&THREE_BY_THREE, &depth)), "a list of several phases");
}

#[test]
fn a_title_that_takes_two_depths_in_turn_has_both_followed() {
    if !is_the_child() {
        let name = "a_title_that_takes_two_depths_in_turn_has_both_followed";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), EVEN_SHORT_OF_MEMORY]);
    }
    let scene = Scene::new();
    let sets = || lock(&KNOWN).iter().map(|known| known.set).collect::<Vec<_>>();
    let mut kept = Vec::new();
    for _ in 0..SETS {
        for depth in [0, 1] {
            scene.reads_depth(depth);
            scene.title_makes_its_map(ITS_SIDES);
        }
        kept.push(sets());
    }
    kept.dedup();
    assert_eq!(kept, [[0, 1]], "views written again while a list may still read them");
    for (depth, salts) in [(0, [1, 2]), (1, [3, 4]), (0, [5, 6])] {
        scene.recorded(Some(TREES_PHASE), |list, state| {
            scene.begins(list, state, depth);
            scene.draws(list, state, &salts);
        });
        assert_eq!(told(), (1, vec![]), "depth {depth}");
        let Seen { depth: drawn, map } = scene.seen_with(depth);
        assert_eq!(bits(&map), bits(&as_the_title_makes_it(&THREE_BY_THREE, &drawn)), "depth {depth}");
    }
}

#[test]
fn a_depth_it_cannot_read_takes_no_views_from_the_others() {
    if !is_the_child() {
        let name = "a_depth_it_cannot_read_takes_no_views_from_the_others";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), EVEN_SHORT_OF_MEMORY]);
    }
    let scene = Scene::new();
    scene.title_makes_its_map(ITS_SIDES);
    let many = SETS as usize + 5;
    for _ in 0..many {
        scene.reads_no_level_of(1);
        scene.title_makes_its_map(ITS_SIDES);
    }
    assert_eq!(std::mem::take(&mut *lock(&LEFT)), [("the title reads its depth through another texture", many as u64)].into());
    scene.reads_depth(1);
    scene.title_makes_its_map(ITS_SIDES);
    assert_eq!(lock(&KNOWN).iter().map(|known| known.set).collect::<Vec<_>>(), [0, 1]);
    scene.drawn(TREES_PHASE, &[1, 2]);
    assert_eq!(told(), (1, vec![]));
    let Seen { depth, map } = scene.seen();
    assert_eq!(bits(&map), bits(&as_the_title_makes_it(&THREE_BY_THREE, &depth)));
}

#[test]
fn what_is_drawn_after_it_in_the_same_list_stays_the_same() {
    if !is_the_child() {
        let name = "what_is_drawn_after_it_in_the_same_list_stays_the_same";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "1"), EVEN_SHORT_OF_MEMORY]);
    }
    let scene = Scene::new();
    scene.title_makes_its_map(ITS_SIDES);
    scene.drawn(GRASS_PHASE, &[1, 2]);
    let first = scene.seen().depth;
    scene.drawn(GRASS_PHASE, &[1, 2, 3, 4]);
    let all = scene.seen().depth;
    assert_ne!(first, all);
    scene.recorded(Some(GRASS_PHASE), |list, state| {
        scene.begins(list, state, 0);
        scene.draws(list, state, &[1, 2]);
        assert_eq!(state.depth_map_again(list), Ok(()));
        scene.draws(list, state, &[3, 4]);
    });
    assert_eq!(told(), (1, vec![]));
    let seen = scene.seen();
    assert_eq!(seen.depth, all, "the draws after it");
    assert_eq!(bits(&seen.map), bits(&as_the_title_makes_it(&THREE_BY_THREE, &first)), "the draws before it");
}

#[test]
fn it_leaves_the_title_s_map_where_it_cannot_be_sure() {
    if !is_the_child() {
        let name = "it_leaves_the_title_s_map_where_it_cannot_be_sure";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "76"), EVEN_SHORT_OF_MEMORY]);
    }
    let scene = Scene::new();
    let untouched = bits(&scene.seen().map);
    let left = |why: &'static str| {
        assert_eq!(told(), (0, vec![why]));
        assert_eq!(bits(&scene.seen().map), untouched, "{why}");
    };
    scene.title_makes_its_map([256.0, 128.0, 320.0, 184.0]);
    left("the title does not read its whole depth");
    scene.writes_level(1);
    scene.title_makes_its_map(ITS_SIDES);
    left("the title's map is not one that can be made again");
    scene.writes_level(0);
    scene.recorded(None, |list, state| {
        state.set_pipeline(scene.maker);
        state.dispatch(list, 1, 1, 1, false);
    });
    left("one of the views of the title's map is not there");
    scene.drawn(TREES_PHASE, &[1]);
    left("the title has not made its map yet");

    scene.title_makes_its_map(ITS_SIDES);
    scene.recorded(Some(TREES_PHASE), |list, state| {
        scene.begins(list, state, 1);
        scene.draws(list, state, &[1]);
    });
    left("the depth of the map is not drawn onto in this list");
    let elsewhere = |texture: &Arc<HostTexture>, layout: u32, back: u32| {
        scene.recorded(Some(TREES_PHASE), |list, state| {
            scene.begins(list, state, 0);
            scene.draws(list, state, &[1]);
            turned(list, texture, layout);
        });
        scene.recorded(None, |list, _| turned(list, texture, back));
    };
    elsewhere(&scene.depths[0], MADE_IN, LAYOUT_DEPTH_STENCIL_WRITE);
    left("the depth of the map is not where it is drawn");
    elsewhere(&scene.map(), LAYOUT_UNORDERED_ACCESS, MADE_IN);
    left("the title's map is not where it is read");
    crate::submission::frame::pass_for_test(LIVES + 1);
    scene.drawn(TREES_PHASE, &[1]);
    left("the title no longer makes its map");

    scene.title_makes_its_map(ITS_SIDES);
    crate::submission::frame::pass_for_test(LIVES);
    scene.drawn(TREES_PHASE, &[1]);
    assert_eq!(told(), (1, vec![]));
}

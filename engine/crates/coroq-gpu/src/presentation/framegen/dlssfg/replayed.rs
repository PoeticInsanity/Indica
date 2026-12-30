// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port for frame-generation detail tests (source
// stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::tries::Try;
use super::*;
use crate::presentation::upscale::ngx_for_test;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

pub(super) const PICTURE_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

pub(crate) struct Bench {
    pub(crate) host: &'static Host,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    sent: u64,
}

pub(super) fn pitch(width: u32) -> u32 {
    (4 * width).next_multiple_of(256)
}

impl Bench {
    pub(crate) fn run(&mut self, record: impl FnOnce(&ID3D12GraphicsCommandList)) {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let allocator: ID3D12CommandAllocator = self.host.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = self.host.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            record(&list);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.sent += 1;
            self.queue.Signal(&self.fence, self.sent).expect("a signal");
            self.fence.SetEventOnCompletion(self.sent, HANDLE::default()).expect("done");
            self.host.device.GetDeviceRemovedReason().expect("the card still there");
        }
    }

    fn rows(&self, reads: bool, [width, height]: [u32; 2]) -> ID3D12Resource {
        let (kind, state) = if reads {
            (D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST)
        } else {
            (D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ)
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(pitch(width)) * u64::from(height),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { self.host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }
            .expect("a buffer");
        made.expect("a buffer")
    }

    fn copy(&mut self, texture: (&ID3D12Resource, D3D12_RESOURCE_STATES), rows: &ID3D12Resource, reads: bool, form: (DXGI_FORMAT, [u32; 2])) {
        let (format, [width, height]) = form;
        let footprint = D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: width, Height: height, Depth: 1, RowPitch: pitch(width) };
        let in_rows = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(rows) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: 0, Footprint: footprint },
            },
        };
        let whole = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(texture.0) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let (to, from, state) = if reads {
            (&in_rows, &whole, D3D12_RESOURCE_STATE_COPY_SOURCE)
        } else {
            (&whole, &in_rows, D3D12_RESOURCE_STATE_COPY_DEST)
        };
        self.run(|list| unsafe {
            list.ResourceBarrier(&[transition(texture.0, texture.1, state)]);
            list.CopyTextureRegion(to, 0, 0, 0, from, None);
            list.ResourceBarrier(&[transition(texture.0, state, texture.1)]);
        });
    }

    pub(crate) fn written(&mut self, texture: (&ID3D12Resource, D3D12_RESOURCE_STATES), form: (DXGI_FORMAT, [u32; 2]), bytes: &[u8]) {
        assert_eq!(bytes.len(), (pitch(form.1[0]) * form.1[1]) as usize, "{:?}", form.1);
        let rows = self.rows(false, form.1);
        unsafe {
            let mut data = std::ptr::null_mut();
            rows.Map(0, None, Some(&mut data)).expect("mapped");
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast::<u8>(), bytes.len());
            rows.Unmap(0, None);
        }
        self.copy(texture, &rows, false, form);
    }

    pub(crate) fn read(&mut self, texture: (&ID3D12Resource, D3D12_RESOURCE_STATES), form: (DXGI_FORMAT, [u32; 2])) -> Vec<u8> {
        let rows = self.rows(true, form.1);
        self.copy(texture, &rows, true, form);
        unsafe {
            let mut data = std::ptr::null_mut();
            rows.Map(0, None, Some(&mut data)).expect("mapped");
            let bytes = std::slice::from_raw_parts(data.cast::<u8>(), (pitch(form.1[0]) * form.1[1]) as usize).to_vec();
            rows.Unmap(0, None);
            bytes
        }
    }
}

pub(crate) fn bench(host: &'static Host) -> Bench {
    let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
    Bench {
        host,
        queue: unsafe { host.device.CreateCommandQueue(&desc) }.expect("a queue"),
        fence: unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence"),
        sent: 0,
    }
}

pub(crate) struct Shot {
    pub(crate) picture: Vec<u8>,
    pub(crate) depth: Vec<u8>,
    pub(crate) vectors: Vec<u8>,
    jitter: [f32; 2],
    world: [[f32; 4]; 4],
}

pub(crate) struct Scene {
    pub(crate) picture: [u32; 2],
    pub(crate) render: [u32; 2],
    vectors: [u32; 2],
    room: Option<[u32; 2]>,
    depth: (DXGI_FORMAT, D3D12_RESOURCE_FLAGS),
    scale: [f32; 2],
    camera: [f32; 4],
    count: u32,
    pub(crate) shots: [Shot; 2],
}

pub(super) fn surface([width, height]: [u32; 2], format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    texture(&desc, INPUT_REST).expect("a texture")
}

fn generated(bench: &mut Bench, scene: &Scene, tried: Option<Try>, ngx: bool) -> (Vec<Vec<u8>>, [f32; 4]) {
    let key = (scene.picture[0], scene.picture[1], PICTURE_FORMAT.0);
    let [near, far, fov, aspect] = scene.camera;
    let pictures = planes::prepare(None, key, scene.count as usize, &[], false, texture).expect("pictures");
    let depth = surface(scene.room.unwrap_or(scene.render), scene.depth.0, scene.depth.1);
    let vectors = surface(scene.room.unwrap_or(scene.vectors), DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE);
    let copies = copies_for_test(1, [depth, vectors]);
    let mut feature = None;
    if ngx {
        bench.run(|list| feature = make_ngx(list, Made::by_dlss(key, scene.render)));
        assert!(feature.is_some(), "the feature");
    }
    let mut earlier = None;
    for (at, shot) in scene.shots.iter().enumerate() {
        bench.written((&pictures.kept, PICTURE_REST), (PICTURE_FORMAT, scene.picture), &shot.picture);
        bench.written((&copies.depth, INPUT_REST), (DXGI_FORMAT_R32_FLOAT, scene.render), &shot.depth);
        bench.written((&copies.vectors, INPUT_REST), (DXGI_FORMAT_R16G16_FLOAT, scene.vectors), &shot.vectors);
        let inputs = Inputs {
            vectors_size: scene.vectors,
            vectors_scale: scene.scale,
            jitter: shot.jitter,
            reset: at == 0,
            planes: [near, far],
            fov,
            vectors_at_output: scene.vectors != scene.render,
            ..inputs_for_test(copies.clone(), scene.render, 0)
        };
        let camera = Camera { matrix: shot.world, near, far, fov_degrees: fov.to_degrees(), aspect };
        let view = View::of(&camera, &inputs).expect("a view");
        let motion = view.motion(earlier, at == 0).expect("its motion");
        let mut results = Vec::new();
        bench.run(|list| unsafe {
            let turned = |from, to| pictures.generated.iter().map(|g| transition(g, from, to)).collect::<Vec<_>>();
            list.ResourceBarrier(&turned(PICTURE_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS));
            list.ResourceBarrier(&[transition(&pictures.kept, PICTURE_REST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
            if let Some(feature) = &feature {
                let evaluation = Evaluation {
                    feature,
                    pictures: &pictures,
                    inputs: &inputs,
                    depth: &copies.depth,
                    vectors: &copies.vectors,
                    view: &view,
                    clip_to_earlier: motion.to_previous,
                    earlier_to_clip: motion.to_current,
                    reset: at == 0,
                    count: scene.count,
                    hudless: None,
                    input: &pictures.kept,
                    tried,
                };
                results = (1..=scene.count).map(|index| evaluate(list, &evaluation, index)).collect();
            }
            list.ResourceBarrier(&turned(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, PICTURE_REST));
            list.ResourceBarrier(&[transition(&pictures.kept, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, PICTURE_REST)]);
        });
        assert!(results.iter().all(|&result| succeeded(result)), "{tried:?}: {results:x?}");
        earlier = Some(view);
    }
    let made = pictures.generated.iter().map(|g| bench.read((g, PICTURE_REST), (PICTURE_FORMAT, scene.picture))).collect();
    let told = ["DLSSG.MvecScaleX", "DLSSG.MvecScaleY", "DLSSG.JitterOffsetX", "DLSSG.JitterOffsetY"];
    let stand_in = feature.as_ref().filter(|_| !on_a_card());
    (made, stand_in.map_or([0.0; 4], |f| told.map(|name| ngx_for_test::told(f.params as *const Params, name))))
}

fn on_a_card() -> bool {
    std::env::var("COROQ_D3D12_WARP").ok().is_none_or(|v| v.trim() != "1")
}

const SIZE: [u32; 2] = [256, 144];
const MOVED: [u32; 2] = [20, 8];

fn made_up() -> Scene {
    let [across, down] = [0, 1].map(|axis| half(-(MOVED[axis] as f32)));
    let moved = u32::from(across) | u32::from(down) << 16;
    let words = |of: &dyn Fn(bool) -> u32, [x, y]: [u32; 2]| -> Vec<u8> {
        let inside = |column, row| (x..x + 64).contains(&column) && (y..y + 48).contains(&row);
        (0..SIZE[1]).flat_map(|row| (0..SIZE[0]).flat_map(move |column| of(inside(column, row)).to_le_bytes())).collect()
    };
    let shot = |at: [u32; 2], moved: u32| Shot {
        picture: words(&|object| if object { 0xff28_28c8 } else { 0xff14_1414 }, at),
        depth: words(&|_| 0, at),
        vectors: words(&|object| if object { moved } else { 0 }, at),
        jitter: [0.25, -0.375],
        world: std::array::from_fn(|row| std::array::from_fn(|column| f32::from(row == column))),
    };
    Scene {
        picture: SIZE,
        render: SIZE,
        vectors: SIZE,
        room: None,
        depth: (DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_NONE),
        scale: [1.0; 2],
        camera: [0.1, 1000.0, 1.0, SIZE[0] as f32 / SIZE[1] as f32],
        count: 1,
        shots: [shot([60, 40], 0), shot([60 + MOVED[0], 40 + MOVED[1]], moved)],
    }
}

pub(super) fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    ((bits >> 16 & 0x8000) | ((bits >> 23 & 0xff) - 112) << 10 | bits >> 13 & 0x3ff) as u16
}

fn of_the_object(picture: &[u8]) -> (u8, u8) {
    let reds = (0..48).flat_map(|row| (0..64).map(move |column| [80 + column, 48 + row]));
    let reds = reds.map(|[x, y]: [usize; 2]| picture[4 * (y * SIZE[0] as usize + x)]);
    reds.fold((u8::MAX, 0), |(least, most), red| (least.min(red), most.max(red)))
}

#[test]
fn what_moves_is_one_with_itself_in_a_generated_picture() {
    let name = "what_moves_is_one_with_itself_in_a_generated_picture";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    ngx_for_test::takes_the_place_of_nvidias();
    let mut bench = bench(crate::host::host().expect("the host"));
    let scene = made_up();
    let (made, told) = generated(&mut bench, &scene, None, true);
    assert_eq!(told, [1.0, 1.0, 0.25, -0.375], "both in pixels of the render size");
    let (least, most) = of_the_object(&made[0]);
    assert!(most - least <= 1, "the object laid over what was there: {least} to {most}");
    let (made, _) = generated(&mut bench, &scene, Some(Try::Normal), true);
    let (least, most) = of_the_object(&made[0]);
    assert!(most - least > 50, "vectors of a share of the picture are no motion at all: {least} to {most}");
}

struct Pair<'a>(HashMap<&'a str, &'a str>);

fn listed(folder: &Path) -> String {
    std::fs::read_to_string(folder.join("pairs.txt")).expect("pairs.txt")
}

fn pairs(list: &str) -> impl Iterator<Item = Pair<'_>> {
    let filled = list.lines().filter(|line| !line.trim().is_empty());
    filled.map(|line| Pair(line.split_whitespace().filter_map(|word| word.split_once('=')).collect()))
}

pub(crate) fn scenes(folder: &Path) -> Vec<(String, Scene)> {
    pairs(&listed(folder)).map(|pair| (pair.0["name"].to_owned(), pair.scene(folder))).collect()
}

impl Pair<'_> {
    fn numbers<const N: usize>(&self, name: &str) -> [f32; N] {
        let all: Vec<f32> = self.0[name].split(',').map(|n| n.parse().expect("a number")).collect();
        all.try_into().unwrap_or_else(|all: Vec<f32>| panic!("{name}: {} numbers for {N}", all.len()))
    }

    fn size(&self, name: &str) -> [u32; 2] {
        self.numbers::<2>(name).map(|n| n as u32)
    }

    fn scene(&self, folder: &Path) -> Scene {
        let shot = |at: &str| {
            let file = |what: &str| {
                let path = folder.join(format!("{}-{at}.{what}", self.0["name"]));
                std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            };
            let world: [f32; 16] = self.numbers(&format!("world_{at}"));
            Shot {
                picture: file("picture"),
                depth: file("depth"),
                vectors: file("vectors"),
                jitter: self.numbers(&format!("jitter_{at}")),
                world: std::array::from_fn(|row| std::array::from_fn(|column| world[4 * row + column])),
            }
        };
        let room = self.0.contains_key("room").then(|| self.size("room"));
        let whole_only = if room.is_some() { D3D12_RESOURCE_FLAG_NONE } else { D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL };
        Scene {
            picture: self.size("picture"),
            render: self.size("render"),
            vectors: self.size("vectors"),
            room,
            depth: (DXGI_FORMAT_R32_TYPELESS, whole_only),
            scale: self.numbers("scale"),
            camera: self.numbers("camera"),
            count: self.numbers::<1>("count")[0] as u32,
            shots: [shot("a"), shot("b")],
        }
    }
}

#[test]
#[ignore = "generates again, on this machine's RTX 40 or 50, what COROQ_FG_REPLAY=<folder> kept of a title, a second for each way"]
fn what_a_title_gave_is_generated_again_in_each_way() {
    let folder = PathBuf::from(std::env::var_os("COROQ_FG_REPLAY").expect("COROQ_FG_REPLAY"));
    let card = on_a_card();
    if !card {
        crate::host::install_warp();
    }
    let host = crate::host::host().expect("a device");
    if card {
        crate::presentation::upscale::dlss::prepare().expect("NGX");
    }
    let mut bench = bench(host);
    for pair in pairs(&listed(&folder)) {
        let scene = pair.scene(&folder);
        for way in pair.0["ways"].split(',') {
            let (made, _) = generated(&mut bench, &scene, Try::named(way), card);
            for (index, picture) in (1..).zip(made) {
                std::fs::write(folder.join(format!("{}-{way}-{index}.made", pair.0["name"])), picture).expect("written");
            }
            println!("{} {way}: made", pair.0["name"]);
        }
    }
}

const TIMES: usize = 200;

#[test]
#[ignore = "times, on this machine's card, the correction of the vectors COROQ_FG_REPLAY=<folder> kept of a title, some seconds"]
fn what_correcting_the_vectors_of_a_title_costs() {
    let folder = PathBuf::from(std::env::var_os("COROQ_FG_REPLAY").expect("COROQ_FG_REPLAY"));
    if !on_a_card() {
        crate::host::install_warp();
    }
    let host = crate::host::host().expect("a device");
    assert!(motion_repair::build(host), "its pipelines");
    let mut bench = bench(host);
    let (kind, marks) = (D3D12_QUERY_TYPE_TIMESTAMP, 2 * TIMES as u32);
    let heap = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: marks, NodeMask: 0 };
    let mut clock: Option<ID3D12QueryHeap> = None;
    unsafe { host.device.CreateQueryHeap(&heap, &mut clock) }.expect("a clock");
    let clock = clock.expect("a clock");
    let each_us = 1e6 / unsafe { bench.queue.GetTimestampFrequency() }.expect("its pace") as f64;
    let said = bench.rows(true, [2 * marks, 1]);
    for (name, scene) in scenes(&folder) {
        let guides = [(scene.depth.0, scene.depth.1), (DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE)];
        let copies = copies_for_test(1, guides.map(|(format, flags)| surface(scene.render, format, flags)));
        let [near, far, fov, aspect] = scene.camera;
        let shot = &scene.shots[1];
        bench.written((&copies.depth, INPUT_REST), (DXGI_FORMAT_R32_FLOAT, scene.render), &shot.depth);
        bench.written((&copies.vectors, INPUT_REST), (DXGI_FORMAT_R16G16_FLOAT, scene.render), &shot.vectors);
        let inputs = Inputs { planes: [near, far], fov, ..inputs_for_test(copies, scene.render, 0) };
        let [before, now] = scene.shots.each_ref().map(|shot| {
            let camera = Camera { matrix: shot.world, near, far, fov_degrees: fov.to_degrees(), aspect };
            View::of(&camera, &inputs).expect("a view")
        });
        bench.run(|list| unsafe {
            for n in 0..TIMES as u32 {
                list.EndQuery(&clock, kind, 2 * n);
                assert!(motion_repair::record_direct(list, &inputs, now, before).is_some(), "it runs");
                list.EndQuery(&clock, kind, 2 * n + 1);
            }
            list.ResolveQueryData(&clock, kind, 0, marks, &said, 0);
        });
        let mut data = std::ptr::null_mut();
        unsafe { said.Map(0, None, Some(&mut data)) }.expect("mapped");
        let at = unsafe { std::slice::from_raw_parts(data.cast::<u64>(), marks as usize) }.to_vec();
        unsafe { said.Unmap(0, None) };
        let mut took: Vec<f64> = at.chunks(2).map(|pair| (pair[1] - pair[0]) as f64 * each_us).collect();
        took.sort_unstable_by(f64::total_cmp);
        println!("{name}: {:.0} us in the middle, {:.0} at least", took[TIMES / 2], took[0]);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::core::Interface;

use super::super::{InPlace, LIGHT_LEVEL, light_in_place, rgb9e5, set_clock_source, set_indoors_source, sky};
use super::*;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const TILES: [u32; 2] = [4, 3];
const PROBES: usize = (TILES[0] * TILES[1] * 4) as usize;
const EACH: usize = RAYS as usize;
const SIDE: u32 = 32;
const UP: u32 = 4096 | 4096 << 13;
const DOWN: u32 = 0;
const FOUND: u32 = 0x4000_0000;
const DROPPED: u32 = 0x8000_0000;
const NO_SURFACE: f32 = -1.0;
const SKY: [f32; 3] = [8.0, 8.0, 8.0];
const FAR: f32 = 5.0;

#[derive(Clone)]
struct World {
    heads: Vec<[u32; 3]>,
    requests: Vec<u32>,
    lights: Vec<u32>,
    exposure: f32,
}

impl World {
    fn lit(light: impl Fn(u32) -> [f32; 3]) -> World {
        let mut world = World {
            heads: vec![[0, NO_SURFACE.to_bits(), 0]; PROBES],
            requests: vec![DROPPED; PROBES * EACH],
            lights: vec![rgb9e5([3.0; 3]); PROBES * EACH],
            exposure: 256.0,
        };
        for tile in 0..TILES[0] * TILES[1] {
            world.surface(tile as usize, tile, FAR);
            let found = light(tile % TILES[0]);
            for ray in 0..EACH {
                let at = tile as usize * EACH + ray;
                (world.requests[at], world.lights[at]) = match ray {
                    0..8 => (UP | FOUND, rgb9e5(found)),
                    8..20 => (UP, rgb9e5(SKY)),
                    20..32 => (DOWN, rgb9e5(SKY)),
                    _ => (UP | DROPPED, rgb9e5(SKY)),
                };
            }
        }
        world
    }

    fn surface(&mut self, probe: usize, tile: u32, far: f32) {
        let [x, y] = [tile % TILES[0], tile / TILES[0]].map(|n| n * SIDE + SIDE / 2);
        self.heads[probe] = [x | y << 13, far.to_bits(), 0];
    }

    fn open_above(mut self) -> World {
        for tile in 0..TILES[0] as usize {
            self.heads[tile][1] = NO_SURFACE.to_bits();
        }
        self
    }
}

fn eye() -> Vec<f32> {
    let mut eye = vec![0.0; 72];
    eye[4..13].copy_from_slice(&[0.8, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.6, 0.0]);
    let [w, h] = TILES.map(|n| (n * SIDE) as f32);
    eye[17..21].copy_from_slice(&[w, h, 1.0 / w, 1.0 / h]);
    eye
}

fn grid() -> Vec<u32> {
    let mut grid = vec![0; 511];
    grid[449..451].copy_from_slice(&TILES);
    grid
}

fn once(day: f32, room: f32) -> Now {
    Now { begins: true, follows: [1.0; 2], day, room, least: [0.0; 3] }
}

fn unpacked(word: u32) -> [f32; 3] {
    let scale = 2f32.powi((word >> 27) as i32 - 24);
    [0, 9, 18].map(|at| (word >> at & 511) as f32 * scale)
}

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 0.01 * b.abs().max(0.01))
}

fn light_at(lights: &[u32], tile: usize, ray: usize) -> [f32; 3] {
    unpacked(lights[tile * EACH + ray])
}

#[test]
fn the_switches_are_a_part_or_the_default() {
    for wrong in [None, Some(""), Some("-0.1"), Some("1.1"), Some("nan"), Some("x")] {
        assert_eq!(least_from(wrong), LEAST, "{wrong:?}");
    }
    for (asked, part) in [("0", 0.0), (" 0.5 ", 0.5), ("1", 1.0)] {
        assert_eq!(least_from(Some(asked)), part, "{asked}");
    }
}

#[test]
fn outdoors_by_day_nothing_is_recorded_and_the_floor_is_the_same_to_the_bit() {
    for sky in [1.0, 0.99999, FULL_DAY] {
        assert!(as_before(sky, 0.0));
        assert_eq!(share_of_the_floor(sky, 0.0).to_bits(), sky.to_bits());
    }
    for (sky, room) in [(0.998, 0.0), (1.0, 0.01), (0.0, 0.0), (0.0, 1.0)] {
        assert!(!as_before(sky, room), "{sky} {room}");
    }
    assert_eq!([share_of_the_floor(0.0, 0.0), share_of_the_floor(1.0, 1.0)], [0.0; 2]);
    let dusk = share_of_the_floor(0.3, 0.0);
    assert!(dusk > 0.0 && dusk < 0.3);
}

#[test]
fn the_day_after_a_night_is_as_before_too() {
    for images_a_second in [30, 60, 120, 240] {
        let mut held = (0.0, 0.0);
        let mut whole = None;
        for image in 1..=60 * images_a_second {
            let now = f64::from(image) / f64::from(images_a_second);
            held = (sky::smoothed(Some(held), 1.0, now), now);
            if as_before(held.0, 0.0) {
                whole.get_or_insert(now);
            } else {
                assert_eq!(whole, None, "it stays as before once it is");
            }
        }
        assert!(held.0 < 1.0, "what is settled never comes to the whole day: {}", held.0);
        assert!(whole.is_some_and(|after| after < 15.0), "{images_a_second} images a second: {whole:?}");
    }
}

#[test]
fn the_passes_stand_only_while_they_run() {
    assert!(!answered_lately(NEVER, 0) && !answered_lately(NEVER, u32::MAX));
    for (last, frame, stands) in [(5, 5, true), (5, 5 + RECENT_FRAMES, true), (5, 6 + RECENT_FRAMES, false), (u32::MAX, 3, true)] {
        assert_eq!(answered_lately(u64::from(last), frame), stands, "{last} {frame}");
    }
}

#[test]
fn what_is_kept_is_forgotten_after_a_second_and_follows_slowly_before() {
    let first = at(LIGHT_LEVEL, 0.0, 1.0, None);
    assert!(first.begins && first.follows == [1.0; 2]);
    assert_eq!(at(LIGHT_LEVEL, 0.0, 1.0, Some(FORGOTTEN_S)), first);
    let next = at(LIGHT_LEVEL, 0.0, 1.0, Some(1.0 / 60.0));
    assert!(!next.begins && next.follows[1] < next.follows[0] && next.follows[0] < 0.05, "{next:?}");
    assert_eq!(at(LIGHT_LEVEL, 0.0, 0.0, None).least, [0.0; 3], "outdoors");
    let [noon, night] = [1.0, 0.0].map(|sky| at(LIGHT_LEVEL, sky, 1.0, None).least[0]);
    assert!((noon - LIGHT_LEVEL * LEAST).abs() < 1e-6 && night > 0.0 && night < 0.03, "{noon} {night}");
}

#[test]
fn no_probe_past_what_the_title_made_is_looked_at() {
    let rays = |probes: u64| probes * RAYS * 4;
    assert_eq!(probes(rays(960), rays(960), 960 * HEAD_BYTES), 960);
    assert_eq!(probes(rays(960) - 1, rays(960), 960 * HEAD_BYTES), 959);
    assert_eq!(probes(rays(960), rays(10), 960 * HEAD_BYTES), 10);
    assert_eq!(probes(rays(960), rays(960), 7), 0);
    assert_eq!(probes(u64::MAX, u64::MAX, u64::MAX), MOST);
}

#[test]
fn in_a_room_a_lost_ray_brings_back_what_the_others_found() {
    let found = [2.0, 1.0, 0.5];
    let world = World::lit(|_| found);
    let [(lights, _)] = on_warp([(&world, once(1.0, 1.0))]);
    for tile in 0..PROBES {
        for ray in 0..EACH {
            let (now, was) = (light_at(&lights, tile, ray), light_at(&world.lights, tile, ray));
            let lost = tile < 12 && (8..32).contains(&ray);
            assert!(near(now, if lost { found } else { was }), "probe {tile}, ray {ray}: {now:?}, was {was:?}");
        }
    }
}

#[test]
fn a_dark_corner_stays_darker_than_the_wall_the_lamp_lights() {
    let world = World::lit(|column| if column == 0 { [4.0; 3] } else { [0.05; 3] });
    let [(lights, _)] = on_warp([(&world, once(0.0, 1.0))]);
    let of = |tile| light_at(&lights, tile, 10)[0];
    assert!(of(4) > 2.0 * of(7) && of(7) > 0.05, "{} {}", of(4), of(7));
    assert!(of(4) < 4.0 && of(5) < of(4) && of(7) < 0.5 * of(5), "{} {} {} {}", of(4), of(5), of(6), of(7));
    let least = [0.5, 0.4, 0.3];
    let [(raised, _)] = on_warp([(&World::lit(|_| [0.0; 3]), Now { least, ..once(1.0, 1.0) })]);
    assert!(near(light_at(&raised, 4, 10), least), "a room with no light at all");
}

#[test]
fn at_night_the_sky_comes_from_above_and_as_far_as_the_view_is_open() {
    let found = [1.0; 3];
    let covered = World::lit(|_| found);
    let open = covered.clone().open_above();
    let [(under, _), (wide, kept)] = on_warp([(&covered, once(0.0, 0.0)), (&open, once(0.0, 0.0))]);
    let around = OUTSIDE;
    for (lights, sky) in [(&under, NARROWEST), (&wide, 1.0)] {
        let [up, down] = [10, 25].map(|ray| light_at(lights, 5, ray)[0]);
        assert!((up - (SKY[0] * sky + around * (1.0 - sky))).abs() < 0.05, "{up} {sky}");
        assert!((down - around).abs() < 0.01, "no sky from the ground: {down}");
        assert_eq!(light_at(lights, 5, 3), [1.0; 3], "what a ray found stays");
    }
    assert!((kept[3] - 1.0).abs() < 1e-3, "{kept:?}");
    assert_eq!(wide[..EACH], open.lights[..EACH], "a probe of the sky stays as it was");
}

#[test]
fn by_day_outdoors_every_word_stays_the_same() {
    let world = World::lit(|column| [0.1 + column as f32, 0.3, 7.0]);
    let [(lights, _)] = on_warp([(&world, once(1.0, 0.0))]);
    assert_eq!(lights, world.lights);
}

#[test]
fn the_light_of_all_follows_the_scene_and_not_the_exposure() {
    let first = World::lit(|_| [1.0; 3]);
    let brighter = World { exposure: 128.0, ..World::lit(|_| [4.0; 3]) };
    let none = World { requests: vec![DROPPED; PROBES * EACH], ..first.clone() };
    let next = Now { begins: false, follows: [0.5; 2], ..once(0.0, 1.0) };
    let [(_, a), (_, b), (_, c)] = on_warp([(&first, once(0.0, 1.0)), (&brighter, next), (&none, next)]);
    assert!((a[0] - 256.0).abs() < 1.0 && (b[0] - 384.0).abs() < 2.0, "{a:?} {b:?}");
    assert_eq!(c[0], b[0], "an image whose rays find nothing changes nothing");
}

#[test]
fn one_image_with_no_sound_exposure_leaves_what_is_kept() {
    let sound = World::lit(|_| [1.0; 3]);
    let next = Now { begins: false, follows: [0.5; 2], ..once(0.0, 1.0) };
    for exposure in [f32::INFINITY, f32::NAN, 0.0, -1.0] {
        let wrong = World { exposure, ..sound.clone() };
        let [(_, before), (lights, during), (_, after)] = on_warp([(&sound, once(0.0, 1.0)), (&wrong, next), (&sound, next)]);
        assert_eq!(during, before, "{exposure}");
        assert!(light_at(&lights, 5, 10).iter().all(|part| (0.0..1.1).contains(part)), "{exposure}");
        assert!((after[0] - before[0]).abs() < 1.0, "{exposure}: {before:?} {after:?}");
    }
}

#[test]
fn a_single_bright_ray_does_not_light_the_street() {
    let mut spark = World::lit(|_| [0.1; 3]);
    let calm = spark.clone();
    spark.lights[4 * EACH] = rgb9e5([50_000.0; 3]);
    let next = Now { begins: false, ..once(0.0, 0.0) };
    let [(_, before), (_, after)] = on_warp([(&calm, once(0.0, 0.0)), (&spark, next)]);
    assert!(after[0] < 1.1 * before[0], "{before:?} {after:?}");
}

#[test]
fn the_resolve_keeps_its_own_light_once_the_rays_are_answered() {
    const NAME: &str = "the_resolve_keeps_its_own_light_once_the_rays_are_answered";
    const HOUR: &str = "COROQ_TEST_HOUR";
    if !is_the_child() {
        for (switch, hour) in [("1", "22"), ("1", "12"), ("0", "12")] {
            in_a_process_with(module_path!(), NAME, false, &[(SWITCH, switch), (HOUR, hour)]);
        }
        return;
    }
    crate::raytracing::structures::configure(false);
    set_indoors_source(|| 1.0);
    set_clock_source(|| {
        let mut clock = [0u8; 32];
        let hour = if std::env::var(HOUR).is_ok_and(|hour| hour == "22") { 22 } else { 12 };
        (clock[0x4], clock[0x8], clock[0x10]) = (8, 5, hour);
        Some(clock)
    });
    let before = light_in_place().expect("the uniform light stands until the rays are answered");
    assert_eq!(before.part, 1.0);
    assert!(!follows("34fb51b8a0312e82"));
    let ours = std::env::var(SWITCH).is_ok_and(|v| v == "1");
    assert_eq!(follows(PROGRAM), ours);
    answered();
    assert_eq!(light_in_place(), if ours { None } else { Some(before) });
    left("a test");
    assert_eq!(light_in_place(), Some(before), "what fails gives the uniform light back");
    assert_eq!(before, InPlace { word: before.word, part: 1.0, reflected_too: false });
}

type Seen = (Vec<u32>, [f32; 4]);

fn on_warp<const N: usize>(images: [(&World, Now); N]) -> [Seen; N] {
    unsafe {
        let device = crate::host::software_device();
        let pass = make(&device).expect("the pass");
        let made = |kind, flags, state, bytes: u64| -> ID3D12Resource {
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC { Width: bytes, Flags: flags, ..buffer(&device, 256).expect("a buffer").GetDesc() };
            let mut made: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).expect("a buffer");
            made.expect("a buffer")
        };
        let none = D3D12_RESOURCE_FLAG_NONE;
        let rays = (PROBES * EACH * 4) as u64;
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
        let mut turn = 0;
        images.map(|(world, now)| {
            let words = |values: &[f32]| values.iter().map(|v| v.to_bits()).collect::<Vec<u32>>();
            let exposure = words(&[world.exposure, 1.0 / world.exposure, 8.0, 0.125]);
            let heads = world.heads.as_flattened().to_vec();
            let sent = [&world.requests, &heads, &words(&eye()), &exposure, &grid(), &world.lights].map(|words| {
                let bytes = (words.len() * 4) as u64;
                let upload = made(D3D12_HEAP_TYPE_UPLOAD, none, D3D12_RESOURCE_STATE_GENERIC_READ, bytes);
                let mut to = std::ptr::null_mut();
                upload.Map(0, None, Some(&mut to)).expect("mapped");
                to.cast::<u32>().copy_from_nonoverlapping(words.as_ptr(), words.len());
                upload.Unmap(0, None);
                upload
            });
            let lights = made(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON, rays);
            let back = made(D3D12_HEAP_TYPE_READBACK, none, D3D12_RESOURCE_STATE_COPY_DEST, rays + OF_PROBES);
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
            let moves = |of: &ID3D12Resource, before, after| list.ResourceBarrier(&[crate::host::transition(of, before, after)]);
            list.CopyBufferRegion(&lights, 0, &sent[5], 0, rays);
            moves(&lights, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let read = std::array::from_fn(|n| sent[n].GetGPUVirtualAddress());
            let places = Places { read, lights: lights.GetGPUVirtualAddress(), probes: PROBES as u32 };
            encode(&list, &pass, places, now, || {
                list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }]);
            });
            moves(&lights, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            moves(&pass.kept, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list.CopyBufferRegion(&back, 0, &lights, 0, rays);
            list.CopyBufferRegion(&back, rays, &pass.kept, 0, OF_PROBES);
            list.Close().expect("closed");
            queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            turn += 1;
            queue.Signal(&fence, turn).expect("signal");
            fence.SetEventOnCompletion(turn, windows::Win32::Foundation::HANDLE::default()).expect("done");
            device.GetDeviceRemovedReason().expect("the device is still there");
            let mut from = std::ptr::null_mut();
            back.Map(0, None, Some(&mut from)).expect("mapped");
            let words = std::slice::from_raw_parts(from.cast::<u32>(), PROBES * EACH + 4).to_vec();
            back.Unmap(0, None);
            let (lights, kept) = words.split_at(PROBES * EACH);
            (lights.to_vec(), std::array::from_fn(|n| f32::from_bits(kept[n])))
        })
    }
}

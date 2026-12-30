// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::light_hold::{MADE, SWITCH as HOLD, asked, makes_the_one_that_holds, wanted};
use super::into_view::{FOUR, NOT_TRACED, READ, READS, TONE, Texels, WRITES, WRITTEN, layout, one_ray, words};
use super::*;
use crate::host::transition;
use crate::presentation::upscale::rr::bench::Bench;

const OF_THE_LIGHT: &str = "34fb51b8a0312e82";
const SIZE: [u32; 2] = [256, 32];
const ACROSS: [f32; 2] = [1.0, 0.125];
const WALL: f32 = 10.0;
const POST: f32 = 2.0;
const LEVEL: f32 = 0.2;
const MOST_IMAGES: u32 = 16;
const MIRRORED: f32 = 40.0 * LEVEL;
const METAL: u8 = 0x22;
const PLAIN: u8 = 0x2F;
const MIRRORS: u8 = 1;
const WHOLE: u8 = 7;

const LIGHT: usize = 0;
const SHINE: usize = 1;

struct Scene {
    images: u32,
    kept_from: u32,
    goes: f32,
    nears: fn(u32) -> f32,
    wall: fn(u32) -> f32,
    light: fn(u32) -> f32,
    shine: fn(u32, u32) -> f32,
    post: fn(u32, u32) -> bool,
    metal: fn(u32) -> bool,
    open: u8,
}

const STILL: Scene = Scene {
    images: 160,
    kept_from: 60,
    goes: 0.0,
    nears: |_| 0.0,
    wall: |_| WALL,
    light: |_| LEVEL,
    shine: |_, _| LEVEL,
    post: |_, _| false,
    metal: |_| true,
    open: METAL,
};

struct Image {
    light: Texels,
    shine: Texels,
    notes: Vec<u8>,
}

impl Image {
    fn of(&self, layer: usize) -> &Texels {
        if layer == LIGHT { &self.light } else { &self.shine }
    }

    fn mean(&self, layer: usize, columns: std::ops::Range<u32>) -> f32 {
        let texels = self.of(layer);
        let all = (4..SIZE[1] - 4).flat_map(|y| columns.clone().map(move |x| (y * SIZE[0] + x) as usize));
        let (sum, number) = all.fold((0.0, 0), |(sum, number), at| (sum + texels[at][0], number + 1));
        sum / number as f32
    }
}

fn pictures(bench: &mut Bench, scene: &Scene) -> [ID3D12Resource; 5] {
    [
        bench.picture(FOUR, SIZE, |_, _| [0f32; 4]),
        bench.picture(FOUR, SIZE, |x, _| [if (scene.metal)(x) { 0.0 } else { MIRRORED }; 4]),
        bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |_, _| 0f32),
        bench.picture(DXGI_FORMAT_R32G32_FLOAT, SIZE, |_, _| [0f32; 2]),
        bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |_, _| 0u8),
    ]
}

fn seen(code: &[u8], scene: &Scene) -> Vec<Image> {
    let device = crate::host::host().expect("the software card").device.clone();
    let mut bench = Bench::on(device.clone());
    let count = f32::from_bits;
    let [width, height] = SIZE.map(|side| side as f32);
    let [x, y] = ACROSS;
    let aside = 2.0 * scene.goes / width;
    let buffers = [
        words(
            &bench,
            &[
                (4, &[width, height, 1.0 / width, 1.0 / height]),
                (8, &[count(1)]),
                (31, &[12.0]),
                (33, &[count(MOST_IMAGES), count(MOST_IMAGES), 0.9]),
                (66, &[4.0]),
                (84, &[x]),
                (89, &[y]),
                (94, &[1.0]),
                (122, &[1.0]),
            ],
        ),
        words(&bench, &[(36, &[1.0])]),
        words(&bench, &[]),
        words(&bench, &[(2, &[1.0, 0.0, x, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 1.0]), (19, &[1.0, 1.0])]),
        words(&bench, &[(0, &[1.0, 1.0])]),
    ];
    let before = |nears: f32| words(&bench, &[(104, &[1.0 / x]), (109, &[1.0 / y]), (115, &[1.0]), (116, &[aside * WALL, 0.0, 0.0, nears])]);
    let pasts: Vec<_> = (0..scene.images).map(|image| before((scene.nears)(image))).collect();
    let [rules, given, camera, view, exposure] = buffers.each_ref().map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
    let layout = layout(&device);
    let (program, views): (ID3D12PipelineState, ID3D12DescriptorHeap) = unsafe {
        let program = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&layout),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let views = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: scene.images * (READS + WRITES),
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        (device.CreateComputePipelineState(&program).expect("the program"), device.CreateDescriptorHeap(&views).expect("a heap"))
    };
    let (step, first, first_seen) = unsafe {
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        (step, views.GetCPUDescriptorHandleForHeapStart().ptr, views.GetGPUDescriptorHandleForHeapStart().ptr)
    };

    let marks = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, _| [0, if (scene.metal)(x) { NOT_TRACED } else { MIRRORS }]);
    let open = bench.picture(DXGI_FORMAT_R8_UINT, SIZE, |_, _| scene.open);
    let facing = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |_, _| [255u8; 4]);
    let tone = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| TONE);
    let none = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 0f32);
    let no_number = bench.picture(DXGI_FORMAT_R32_UINT, [1, 1], |_, _| 0u32);
    let unread = bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 0f32);
    unsafe { bench.list.ResourceBarrier(&[transition(&unread, READ, WRITTEN)]) };

    let mut all = vec![pictures(&mut bench, scene)];
    for image in 0..scene.images {
        let post = |x: u32| (scene.post)(image, x);
        let bright = |x: u32, level: f32| if post(x) { 40.0 * LEVEL } else { level };
        let light = bench.picture(FOUR, SIZE, |x, y| [bright(x, (scene.light)(image)) * one_ray(0, image, x, y); 4]);
        let shine = bench.picture(FOUR, SIZE, |x, y| [bright(x, (scene.shine)(image, x)) * one_ray(1, image, x, y); 4]);
        let far = |x: u32| if post(x) { POST } else { (scene.wall)(image) };
        let nears = (scene.nears)(image);
        let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, _| 1.0 - 1.0 / far(x));
        let motion = bench.picture(DXGI_FORMAT_R32G32_FLOAT, SIZE, |x, y| {
            let shrinks = far(x) / (far(x) + nears) - 1.0;
            let [across, down] = [(x as f32 + 0.5) / width - 0.5, (y as f32 + 0.5) / height - 0.5];
            [scene.goes / width * WALL / far(x) + across * shrinks, down * shrinks]
        });
        let now = pictures(&mut bench, scene);
        let before = &all[image as usize];
        let read = [
            &before[SHINE],
            &before[LIGHT],
            &none,
            &tone,
            &none,
            &before[3],
            &no_number,
            &no_number,
            &motion,
            &depth,
            &before[2],
            &facing,
            &none,
            &before[4],
            &open,
            &marks,
            &no_number,
            &shine,
            &no_number,
            &light,
        ];
        let written = [&unread, &unread, &now[2], &now[3], &now[4], &unread, &unread, &now[SHINE], &now[LIGHT], &unread, &unread];
        let slots = image * (READS + WRITES);
        let slot = |at: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + (slots as usize + at) * step as usize };
        let list = &bench.list;
        unsafe {
            for (at, picture) in read.into_iter().enumerate() {
                device.CreateShaderResourceView(picture, None, slot(at));
            }
            for (at, picture) in written.into_iter().enumerate() {
                device.CreateUnorderedAccessView(picture, None, None, slot(READS as usize + at));
            }
            list.ResourceBarrier(&now.each_ref().map(|picture| transition(picture, READ, WRITTEN)));
            list.SetDescriptorHeaps(&[Some(views.clone())]);
            list.SetComputeRootSignature(&layout);
            list.SetPipelineState(&program);
            list.SetComputeRoot32BitConstants(0, 8, [0u32; 8].as_ptr().cast(), 0);
            let past = pasts[image as usize].GetGPUVirtualAddress();
            for (parameter, buffer) in [(1, rules), (2, given), (3, camera), (4, past)] {
                list.SetComputeRootConstantBufferView(parameter, buffer);
            }
            for (parameter, buffer) in [(5, view), (6, exposure), (7, exposure)] {
                list.SetComputeRootShaderResourceView(parameter, buffer);
            }
            let table = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: first_seen + u64::from(slots * step) };
            list.SetComputeRootDescriptorTable(8, table);
            list.Dispatch(SIZE[0] / 8, SIZE[1] / 4, 1);
            list.ResourceBarrier(&now.each_ref().map(|picture| transition(picture, WRITTEN, READ)));
        }
        all.push(now);
    }
    let kept = &all[scene.kept_from as usize + 1..];
    let asked: Vec<_> = kept.iter().flat_map(|image| [(&image[LIGHT], 16), (&image[SHINE], 16), (&image[4], 1)]).collect();
    let texels = |bytes: &[u8]| {
        let number = |at: &[u8]| f32::from_le_bytes(at.try_into().expect("four bytes"));
        bytes.chunks_exact(16).map(|texel| std::array::from_fn(|n| number(&texel[4 * n..4 * n + 4]))).collect()
    };
    let read = bench.read_bytes(&asked);
    let each = read.chunks_exact(3);
    each.map(|image| Image { light: texels(&image[0]), shine: texels(&image[1]), notes: image[2].clone() }).collect()
}

fn today_s_and_held(scene: &Scene) -> [Vec<Image>; 2] {
    [named(OF_THE_LIGHT).code, LIGHT_HOLD.code].map(|code| seen(code, scene))
}

fn flicker(images: &[Image], layer: usize) -> f32 {
    const EDGE: u32 = 4;
    let blocks: Vec<_> = (16..SIZE[0] - 16).step_by(EDGE as usize).map(|x| x..x + EDGE).collect();
    let of = |image: &Image| blocks.iter().map(|block| image.mean(layer, block.clone())).collect::<Vec<_>>();
    let each: Vec<_> = images.iter().map(of).collect();
    let level = each.iter().flatten().sum::<f32>();
    let steps = each.windows(2).flat_map(|two| two[0].iter().zip(&two[1]).map(|(was, now)| (now - was).abs()));
    100.0 * steps.sum::<f32>() / level
}

fn images_until(images: &[Image], layer: usize, near: impl Fn(f32) -> bool) -> usize {
    images.iter().rposition(|image| !near(image.mean(layer, 16..SIZE[0] - 16))).map_or(0, |last| last + 1)
}

#[test]
fn a_steady_light_settles_on_metal_with_the_camera_still_and_on_its_way() {
    if !alone("light_hold::a_steady_light_settles_on_metal_with_the_camera_still_and_on_its_way", &[]) {
        return;
    }
    for (goes, part) in [(0.0, [10.0, 10.0]), (2.7, [3.0, 2.5])] {
        let [today, held] = today_s_and_held(&Scene { goes, ..STILL });
        let [was, is] = [&today, &held].map(|images| [LIGHT, SHINE].map(|layer| flicker(images, layer)));
        println!("{goes} pixels an image, change from one to the next in % (light, shine): today {was:?}, held {is:?}");
        for layer in [LIGHT, SHINE] {
            assert!(part[layer] * is[layer] < was[layer], "{goes}: {was:?} {is:?}");
            let levels = [&today, &held].map(|images| images.iter().map(|image| image.mean(layer, 16..240)).sum::<f32>());
            assert!((levels[1] / levels[0] - 1.0).abs() < 0.25, "{goes}: another level, {levels:?}");
        }
    }
}

const CHANGES: u32 = 60;

fn lamp_goes_out(image: u32) -> f32 {
    if image < CHANGES { LEVEL } else { 0.02 * LEVEL }
}

fn brighter<const TIMES: u32>(image: u32) -> f32 {
    if image < CHANGES { LEVEL } else { TIMES as f32 * LEVEL }
}

#[test]
fn nothing_stays_of_the_light_from_before_a_cut_of_the_camera() {
    const AFTER: f32 = 0.6;
    if !alone("light_hold::nothing_stays_of_the_light_from_before_a_cut_of_the_camera", &[]) {
        return;
    }
    let changes = |image: u32| if image < CHANGES { LEVEL } else { AFTER * LEVEL };
    let cut = Scene {
        images: CHANGES + 12,
        kept_from: CHANGES,
        nears: |image| if image == CHANGES { 3.0 * WALL } else { 0.0 },
        light: changes,
        shine: |image, _| if image < CHANGES { LEVEL } else { AFTER * LEVEL },
        ..STILL
    };
    let there = Scene { images: 12, kept_from: 0, light: |_| AFTER * LEVEL, shine: |_, _| AFTER * LEVEL, ..STILL };
    let levels = |images: &[Image], layer| images.iter().map(|image| image.mean(layer, 16..240)).sum::<f32>() / images.len() as f32;
    let [today, held] = today_s_and_held(&cut);
    let anew = seen(LIGHT_HOLD.code, &there);
    for layer in [LIGHT, SHINE] {
        let [was, is, fresh] = [&today, &held, &anew].map(|images| levels(images, layer));
        println!("layer {layer}, the twelve images from the cut on: today {was}, held {is}, without any past {fresh}");
        assert!((is / fresh - 1.0).abs() < 0.1, "layer {layer}: held {is}, without any past {fresh}");
    }

    let walks = Scene { nears: |_| 0.05, wall: |image| 14.0 - 0.05 * image as f32, ..STILL };
    let [today, held] = today_s_and_held(&walks);
    let whole = |image: &Image| image.notes.iter().filter(|note| WHOLE <= **note & 15).count() as f32 / image.notes.len() as f32;
    let kept = held.iter().map(whole).fold(1.0, f32::min);
    let [was, is] = [&today, &held].map(|images| flicker(images, LIGHT));
    println!("walking up to the wall: {kept} of the points whole at least, change from one image to the next in %: today {was}, held {is}");
    assert!(0.9 < kept && is < was, "{kept} {was} {is}");
}

fn until_three_quarters<const TIMES: u32>(code: &[u8], goes: f32, open: u8) -> [usize; 2] {
    let comes = Scene { images: 200, goes, open, light: brighter::<TIMES>, shine: |image, _| brighter::<TIMES>(image), ..STILL };
    let there = Scene {
        kept_from: 100,
        light: |_| brighter::<TIMES>(CHANGES),
        shine: |_, _| brighter::<TIMES>(CHANGES),
        ..comes
    };
    let [comes, there] = [comes, there].map(|scene| seen(code, &scene));
    [LIGHT, SHINE].map(|layer| {
        let whole = there.iter().map(|image| image.mean(layer, 16..240)).sum::<f32>() / there.len() as f32;
        images_until(&comes, layer, |level| LEVEL + 0.75 * (whole - LEVEL) < level)
    })
}

#[test]
fn a_lamp_that_goes_out_is_gone_within_eight_images() {
    if !alone("light_hold::a_lamp_that_goes_out_is_gone_within_eight_images", &[]) {
        return;
    }
    for goes in [0.0, 2.7] {
        let scene = Scene { images: 120, goes, light: lamp_goes_out, shine: |image, _| lamp_goes_out(image), ..STILL };
        let held = seen(LIGHT_HOLD.code, &scene);
        let took = [LIGHT, SHINE].map(|layer| images_until(&held, layer, |level| level < 0.1 * LEVEL));
        println!("{goes} pixels an image, a lamp goes out: {took:?} images");
        assert!(took.iter().all(|&images| images <= 8), "{goes}: {took:?}");
    }
}

#[test]
fn a_door_that_opens_shows_most_of_its_light_within_eight_images() {
    if !alone("light_hold::a_door_that_opens_shows_most_of_its_light_within_eight_images", &[]) {
        return;
    }
    for (goes, open) in [(0.0, METAL), (0.0, PLAIN), (2.7, METAL)] {
        let [today, held] = [named(OF_THE_LIGHT).code, LIGHT_HOLD.code].map(|code| until_three_quarters::<8>(code, goes, open));
        println!("{goes} pixels an image, {open:#x}, a door opens: three quarters in {today:?} images today, {held:?} held");
        assert!(held.iter().all(|&images| images <= 8), "{goes}, {open:#x}: {held:?}");
    }
}

#[test]
fn a_light_that_doubles_shows_most_of_it_within_sixty_images() {
    if !alone("light_hold::a_light_that_doubles_shows_most_of_it_within_sixty_images", &[]) {
        return;
    }
    for (goes, open) in [(0.0, METAL), (0.0, PLAIN), (2.7, METAL)] {
        let [today, held] = [named(OF_THE_LIGHT).code, LIGHT_HOLD.code].map(|code| until_three_quarters::<2>(code, goes, open));
        println!("{goes} pixels an image, {open:#x}, a light doubles: three quarters in {today:?} images today, {held:?} held");
        assert!(held.iter().all(|&images| images <= 60), "{goes}, {open:#x}: {held:?}");
    }
}

#[test]
fn what_a_metal_mirrors_leaves_no_trail_beyond_sixteen_images_as_the_camera_goes() {
    if !alone("light_hold::what_a_metal_mirrors_leaves_no_trail_beyond_sixteen_images_as_the_camera_goes", &[]) {
        return;
    }
    const BAR: std::ops::Range<u32> = 120..136;
    const GOES: f32 = 2.7;
    let shine = |_: u32, x: u32| if BAR.contains(&x) { 10.0 * LEVEL } else { LEVEL };
    let held = seen(LIGHT_HOLD.code, &Scene { images: 140, kept_from: 80, goes: GOES, shine, ..STILL });
    let level = |columns: std::ops::Range<u32>| {
        held.iter().map(|image| image.mean(SHINE, columns.clone())).sum::<f32>() / held.len() as f32
    };
    let trails: Vec<_> =
        (0..BAR.start).rev().step_by(4).skip(1).map(|x| level(x..x + 4) / level(BAR.end + 40..BAR.end + 60)).collect();
    let length = trails.iter().rposition(|&trail| 1.5 < trail).map_or(0, |last| 4 * (last + 1));
    println!("behind what the metal mirrors, {length} pixels, {:.1} images: {trails:.2?}", length as f32 / GOES);
    assert!(length as f32 <= 16.0 * GOES, "{length} pixels");
}

#[test]
fn a_metal_keeps_nothing_of_what_the_mirror_beside_it_shows() {
    if !alone("light_hold::a_metal_keeps_nothing_of_what_the_mirror_beside_it_shows", &[]) {
        return;
    }
    const MIRROR: std::ops::Range<u32> = 100..124;
    for goes in [0.0, 2.7] {
        let scene = Scene { images: 100, kept_from: 40, goes, metal: |x| !MIRROR.contains(&x), ..STILL };
        let held = seen(LIGHT_HOLD.code, &scene);
        let level = |columns: std::ops::Range<u32>| {
            held.iter().map(|image| image.mean(SHINE, columns.clone())).sum::<f32>() / held.len() as f32
        };
        let [before, after, away] = [MIRROR.start - 4..MIRROR.start, MIRROR.end..MIRROR.end + 4, 160..220].map(level);
        println!("{goes} pixels an image, beside a mirror that shows {MIRRORED}: {before} and {after}, {away} away from it");
        assert!(before.max(after) < 2.0 * away, "{goes}: {before} {after} {away}");
    }
}

fn post(image: u32, x: u32) -> bool {
    let at = 200.0 - 13.5 * image as f32;
    image < 60 && (at.rem_euclid(256.0)..at.rem_euclid(256.0) + 24.0).contains(&(x as f32))
}

fn post_that_goes(image: u32, x: u32) -> bool {
    image < 40 && (100..124).contains(&x)
}

#[test]
fn nothing_of_a_bright_post_stays_on_the_wall_it_uncovers() {
    if !alone("light_hold::nothing_of_a_bright_post_stays_on_the_wall_it_uncovers", &[]) {
        return;
    }
    let scene = Scene { images: 80, kept_from: 40, post: post_that_goes, ..STILL };
    for (image, seen) in seen(LIGHT_HOLD.code, &scene).iter().enumerate() {
        let [come, wall] = [100..124, 160..220].map(|columns| [LIGHT, SHINE].map(|layer| seen.mean(layer, columns.clone())));
        for layer in [LIGHT, SHINE] {
            assert!(come[layer] < 2.0 * wall[layer], "still, image {image}: {come:?} {wall:?}");
        }
    }
    let scene = Scene { images: 60, kept_from: 30, goes: 2.7, post, ..STILL };
    for (image, seen) in seen(LIGHT_HOLD.code, &scene).iter().enumerate() {
        let shown = |x: &u32| !post(30 + image as u32, *x) && (20..200).contains(x);
        for x in (0..SIZE[0]).filter(shown) {
            let level = seen.mean(LIGHT, x..x + 1);
            assert!(level < 8.0 * LEVEL, "on its way, image {image}, column {x}: {level}");
        }
    }
}

#[test]
fn a_memory_counts_one_an_image_and_is_told_whole_by_seven_and_more() {
    if !alone("light_hold::a_memory_counts_one_an_image_and_is_told_whole_by_seven_and_more", &[]) {
        return;
    }
    let held = seen(LIGHT_HOLD.code, &Scene { images: 40, kept_from: 0, ..STILL });
    let inside = |image: &Image| {
        let all = (8..24).flat_map(|y| (16..240).map(move |x| (y * SIZE[0] + x) as usize));
        all.map(|at| image.notes[at] & 15).collect::<Vec<_>>()
    };
    assert!(inside(&held[2]).iter().all(|&note| note == 3), "it counts one an image until it is whole");
    let whole = held[20..].iter().flat_map(inside).filter(|&note| WHOLE <= note).count();
    assert!(9 * 20 * 16 * 224 < 10 * whole, "{whole}");
}

fn digest_of(code: &[u8]) -> String {
    blake3::hash(code).to_hex().to_string()
}

#[test]
fn the_forms_that_run_without_the_hold_are_those_from_before_it() {
    let program = named(OF_THE_LIGHT);
    let cut = program.cuts.iter().find(|cut| cut.switch == "COROQ_GI_DISOCCLUSION_FILL").unwrap();
    assert_eq!(
        [program.code, cut.code, LIGHT_AT_REST.program.code].map(digest_of),
        [
            "121cc64353dbeeadf957218acbd1c484c730411511fb7e05d1a35f9dcc11d7bd",
            "f40b9ad96533ca25c6573c3864156855335cb54ffdbdcbe18714a54bc28e2cc9",
            "60649da7d87dfeb3c8603f0b5529bcdb8b1553ed3a65cdf7220af6101bbae165",
        ]
    );
    assert!(program.code != LIGHT_HOLD.code && program.cuts.iter().all(|cut| cut.code != LIGHT_HOLD.code));
}

#[test]
fn the_hold_is_in_no_key_of_a_prepared_program() {
    let digest = LIGHT_HOLD.digest();
    assert!(every_program().all(|program| program.digest() != digest));
    for vendor in [NVIDIA, AMD, INTEL] {
        assert!(of_the_cards_of(vendor).all(|form| form.digest != digest), "{vendor:x}");
    }
}

#[test]
fn it_is_asked_for_by_one_alone_or_by_its_turns() {
    let values = [None, Some("0"), Some(""), Some(" 1 "), Some("yes")];
    assert_eq!(values.map(|value| asked(value, false)), [false, false, false, true, false]);
    assert_eq!(values.map(|value| asked(value, true)), [true, false, false, true, false]);
}

fn runs_in_turns(name: &str, given: &[(&str, &str)], expected: [bool; 3]) {
    if !alone(name, given) {
        return;
    }
    let pending = Pending::holding(made_of(&ours(named(OF_THE_LIGHT)), OF_THE_LIGHT));
    let made = pending.made.get().and_then(Option::as_ref).expect("made");
    assert_eq!(wanted(), expected[0]);
    if wanted() {
        assert!(MADE.set(made_of(&ours(&LIGHT_HOLD), OF_THE_LIGHT)).is_ok());
    } else {
        makes_the_one_that_holds(&made.stages[0].shader);
        assert!(MADE.get().is_none(), "nothing is made for it");
    }
    let turns = [0, 1, 2].map(|turn| {
        crate::diag::turns::of_a_replay(turn);
        let taken = of_this_turn(&pending, made);
        assert!(std::ptr::eq(taken, made) || MADE.get().is_some_and(|holds| std::ptr::eq(taken, holds)));
        !std::ptr::eq(taken, made)
    });
    assert_eq!(turns, expected);
    let other = named("f0c91b4d2578f5bf");
    let pending = Pending::holding(made_of(&ours(other), other.hash));
    let made = pending.made.get().and_then(Option::as_ref).expect("made");
    assert!(std::ptr::eq(of_this_turn(&pending, made), made), "it is for one program");
}

#[test]
fn nothing_is_made_and_the_same_program_runs_unless_it_is_asked_for() {
    let name = "light_hold::nothing_is_made_and_the_same_program_runs_unless_it_is_asked_for";
    runs_in_turns(name, &[], [false; 3]);
    if !is_the_child() {
        runs_in_turns(name, &[(HOLD, "0")], [false; 3]);
    }
}

#[test]
fn it_runs_in_every_picture_once_asked_for() {
    runs_in_turns("light_hold::it_runs_in_every_picture_once_asked_for", &[(HOLD, "1")], [true; 3]);
}

#[test]
fn it_takes_turns_with_the_program_of_today() {
    let turns = format!("{HOLD}:1f");
    runs_in_turns(
        "light_hold::it_takes_turns_with_the_program_of_today",
        &[("COROQ_TURNS", turns.as_str())],
        [true, false, true],
    );
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Indica integration: selective port of Candy v1.5.1 frame-generation detail (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).
// Candy is the upstream project; adapted into Indica with attribution preserved.

use super::super::replayed::{PICTURE_FORMAT, bench, half, pitch, surface};
use super::super::{PICTURE_REST, copies_for_test, inputs_for_test, planes};
use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const PICTURE: [u32; 2] = [576, 324];
const RENDER: [u32; 2] = [384, 216];
/// How far the walker comes between two frames, the road seen from 4 to 8 away.
const STEP: f32 = 0.05;
const EACH: u32 = 2;
/// Dark in the generated pictures only, as a shadow that moves by itself.
const SHADOW: [std::ops::Range<usize>; 2] = [60..200, 100..240];
/// Another thing, nearer, as bright as the road and on its way to the right.
const THING: [std::ops::Range<usize>; 2] = [430..480, 100..220];
const GONE: usize = 36;

fn grain(x: i32, y: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    n = (n ^ n >> 15).wrapping_mul(0x2c1b_3c6d);
    (n >> 24) as f32 / 255.0
}

/// Grain of about two pixels.
fn road(x: f32, z: f32) -> f32 {
    let (x, z) = (x * 45.0, z * 20.0);
    let (at, down) = (x.floor(), z.floor());
    let (u, v) = (x - at, z - down);
    let g = |i, j| grain(at as i32 + i, down as i32 + j);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    0.3 + 0.4 * mix(mix(g(0, 0), g(1, 0), u), mix(g(0, 1), g(1, 1), u), v)
}

/// Where a place of the picture, from 0 to 1, lies on the road.
fn seen([u, v]: [f32; 2]) -> [f32; 2] {
    let z = 8.0 / (1.0 + v);
    [(u - 0.5) * z, z]
}

fn within(area: &[std::ops::Range<usize>; 2], [x, y]: [usize; 2]) -> bool {
    area[0].contains(&x) && area[1].contains(&y)
}

fn each_place([width, height]: [u32; 2]) -> impl Iterator<Item = [usize; 2]> {
    (0..height as usize).flat_map(move |y| (0..width as usize).map(move |x| [x, y]))
}

fn part([x, y]: [usize; 2], [width, height]: [u32; 2]) -> [f32; 2] {
    [(x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32]
}

/// `turned` is how far everything moves on the picture besides, as the view turns.
fn thing(back: f32, turned: usize) -> [std::ops::Range<usize>; 2] {
    let by = ((GONE + turned) as f32 * back).round() as usize;
    [THING[0].start - by..THING[0].end - by, THING[1].clone()]
}

fn drawn(back: f32, turned: usize) -> Vec<f32> {
    let thing = thing(back, turned);
    each_place(PICTURE)
        .map(|at| {
            let [u, v] = part(at, PICTURE);
            let [x, z] = seen([u + back * turned as f32 / PICTURE[0] as f32, v]);
            if within(&thing, at) { 0.5 } else { road(x, z - back * STEP) }
        })
        .collect()
}

fn blurred(picture: &[f32]) -> Vec<f32> {
    let [width, height] = PICTURE.map(|n| n as usize);
    let read = |x: usize, y: usize| picture[y.min(height - 1) * width + x.min(width - 1)];
    each_place(PICTURE)
        .map(|[x, y]| (0..9).map(|n| read((x + n % 3).saturating_sub(1), (y + n / 3).saturating_sub(1))).sum::<f32>() / 9.0)
        .collect()
}

fn rows<T: Copy>(texels: &[T], [width, _]: [u32; 2], bytes: impl Fn(T) -> [u8; 4]) -> Vec<u8> {
    let empty = (pitch(width) - 4 * width) as usize;
    texels
        .chunks(width as usize)
        .flat_map(|row| row.iter().flat_map(|&t| bytes(t)).chain(std::iter::repeat_n(0, empty)).collect::<Vec<_>>())
        .collect()
}

fn grey(v: f32) -> [u8; 4] {
    let v = (v * 255.0).round() as u8;
    [v, v, v, 255]
}

#[test]
fn a_road_walked_along_keeps_its_grain_and_what_moves_by_itself_stays_as_generated() {
    let name = "a_road_walked_along_keeps_its_grain_and_what_moves_by_itself_stays_as_generated";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    let mut bench = bench(crate::host::host().expect("the host"));
    build();
    assert!(pass().is_some(), "its programs");
    for turned in [0, 96] {
        walked(&mut bench, turned);
    }
}

fn walked(bench: &mut super::super::replayed::Bench, turned: usize) {
    let pictures = planes::prepare(None, (PICTURE[0], PICTURE[1], PICTURE_FORMAT.0), EACH as usize, &[], false, texture).expect("pictures");
    let depth = surface(RENDER, DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_NONE);
    let vectors = surface(RENDER, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE);
    let on_the_thing = |at: [usize; 2]| within(&THING, at.map(|n| n * 3 / 2));
    let near: Vec<f32> = each_place(RENDER).map(|at| if on_the_thing(at) { 0.1 } else { 0.1 / seen(part(at, RENDER))[1] }).collect();
    // From a place now to the same one in the frame before, where it was farther away.
    let moves: Vec<[f32; 2]> = each_place(RENDER)
        .map(|at| {
            if on_the_thing(at) {
                return [-((GONE + turned) as f32) * RENDER[0] as f32 / PICTURE[0] as f32, 0.0];
            }
            // No number, in the shadow.
            if at == [80, 110] {
                return [f32::NAN, 0.0];
            }
            let [u, v] = part(at, RENDER);
            let [x, z] = seen([u, v]);
            let before = z + STEP;
            [(x / before + 0.5 - u) * RENDER[0] as f32 - turned as f32 * RENDER[0] as f32 / PICTURE[0] as f32, (8.0 / before - 1.0 - v) * RENDER[1] as f32]
        })
        .collect();
    // The first is the one nearest to the frame before.
    let truth = [2.0 / 3.0, 1.0 / 3.0].map(|back| drawn(back, turned));
    let smeared = truth.each_ref().map(|picture| {
        let mut picture = blurred(picture);
        each_place(PICTURE).zip(&mut picture).filter(|(at, _)| within(&SHADOW, *at)).for_each(|(_, v)| *v *= 0.5);
        picture
    });
    bench.written((&pictures.kept, PICTURE_REST), (PICTURE_FORMAT, PICTURE), &rows(&drawn(0.0, turned), PICTURE, grey));
    for (made, picture) in pictures.generated.iter().zip(&smeared) {
        bench.written((made, PICTURE_REST), (PICTURE_FORMAT, PICTURE), &rows(picture, PICTURE, grey));
    }
    bench.written((&depth, INPUT_REST), (DXGI_FORMAT_R32_FLOAT, RENDER), &rows(&near, RENDER, f32::to_le_bytes));
    let half = |v: f32| if v.is_nan() { 0x7e00 } else if v.abs() < 1e-3 { 0 } else { u32::from(half(v)) };
    let words = |[x, y]: [f32; 2]| (half(x) | half(y) << 16).to_le_bytes();
    bench.written((&vectors, INPUT_REST), (DXGI_FORMAT_R16G16_FLOAT, RENDER), &rows(&moves, RENDER, words));
    let inputs = inputs_for_test(copies_for_test(1, [depth, vectors]), RENDER, 0);
    let given = |bench: &mut super::super::replayed::Bench| {
        give_detail(bench, &pictures, &inputs);
        [0, 1].map(|n| {
            let bytes = bench.read((&pictures.generated[n], PICTURE_REST), (PICTURE_FORMAT, PICTURE));
            each_place(PICTURE).map(|[x, y]| f32::from(bytes[y * pitch(PICTURE[0]) as usize + 4 * x]) / 255.0).collect::<Vec<f32>>()
        })
    };
    let close = |a: f32, b: f32| (a - b).abs() < 0.6 / 255.0;
    turn(false);
    let off = given(bench);
    assert!(off.iter().flatten().zip(smeared.iter().flatten()).all(|(&a, &b)| close(a, b)), "off, nothing changes");
    turn(true);
    let on = given(bench);
    for n in 0..2 {
        // Away from the borders, the shadow's and the thing's.
        let open = |[x, y]: [usize; 2]| (230..370).contains(&x) && (40..280).contains(&y);
        let away = |picture: &[f32]| {
            let apart = each_place(PICTURE).zip(picture).zip(&truth[n]).filter(|((at, _), _)| open(*at)).map(|((_, a), b)| (a - b).abs());
            apart.sum::<f32>() / (140.0 * 240.0)
        };
        let (before, after) = (away(&smeared[n]), away(&on[n]));
        println!("picture {}, turned {turned}: {before:.4} from the truth, then {after:.4}", n + 1);
        // Turned, the thing or the border hides part of it in the frame.
        assert!(turned > 0 || after < 0.4 * before, "picture {}: {before} from the truth, then {after}", n + 1);
        let inside = |area: &[std::ops::Range<usize>; 2], by: usize| [area[0].start + by..area[0].end - by, area[1].start + by..area[1].end - by];
        let thing = thing([2.0 / 3.0, 1.0 / 3.0][n], turned);
        // At its rim the brightness around it differs a little.
        for (what, area, limit) in [("the shadow", inside(&SHADOW, 12), 0.01), ("the thing", inside(&thing, 9), 0.01), ("its rim", inside(&thing, 3), 0.05)] {
            let places = each_place(PICTURE).zip(on[n].iter().zip(&smeared[n])).filter(|(at, _)| within(&area, *at));
            let most = places.map(|(at, (a, b))| ((a - b).abs(), at)).max_by(|a, b| a.0.total_cmp(&b.0)).expect("places");
            assert!(most.0 < limit, "picture {}, turned {turned}: {what} stays, but for {most:?}", n + 1);
        }
    }
}

fn give_detail(bench: &mut super::super::replayed::Bench, pictures: &Pictures, inputs: &Inputs) {
    bench.run(|list| unsafe {
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let turned = |from, to| pictures.generated.iter().map(|g| transition(g, from, to)).collect::<Vec<_>>();
        list.ResourceBarrier(&turned(PICTURE_REST, WRITTEN));
        list.ResourceBarrier(&[transition(&pictures.kept, PICTURE_REST, read)]);
        record(list, pictures, inputs, &inputs.copies.vectors, EACH);
        list.ResourceBarrier(&turned(WRITTEN, PICTURE_REST));
        list.ResourceBarrier(&[transition(&pictures.kept, read, PICTURE_REST)]);
    });
}

#[test]
fn thin_contrast_stays_on_its_own_frame() {
    let name = "thin_contrast_stays_on_its_own_frame";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    let mut bench = bench(crate::host::host().expect("the host"));
    build();
    assert!(pass().is_some(), "its programs");
    thin_contrast(&mut bench, false);
}

#[cfg(feature = "overlay-shot")]
#[test]
fn thin_contrast_and_road_grain_in_hdr10() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "thin_contrast_and_road_grain_in_hdr10", true);
    }
    crate::host::install_warp();
    let mut bench = bench(crate::host::host().expect("the host"));
    build();
    assert!(pass().is_some(), "its programs");
    crate::presentation::hdr::shot_output_pq(true);
    thin_contrast(&mut bench, true);
    crate::presentation::hdr::shot_output_pq(false);
}

fn thin_contrast(bench: &mut super::super::replayed::Bench, pq: bool) {
    const SIZE: [u32; 2] = [96, 96];
    const RENDER: [u32; 2] = [64, 64];
    let format = if pq { crate::presentation::hdr::FORMAT } else { PICTURE_FORMAT };
    let picture = (format, SIZE);
    let key = (SIZE[0], SIZE[1], format.0);
    let pictures = planes::prepare(None, key, EACH as usize, &[], false, texture).expect("pictures");
    let depth = surface(RENDER, DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_NONE);
    let vectors = surface(RENDER, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE);
    let count = each_place(RENDER).count();
    bench.written((&depth, INPUT_REST), (DXGI_FORMAT_R32_FLOAT, RENDER), &rows(&vec![0.02_f32; count], RENDER, f32::to_le_bytes));
    let pack = |v: f32| {
        if pq {
            let code = (v * 1023.0).round() as u32;
            (code | code << 10 | code << 20 | 2 << 30).to_le_bytes()
        } else {
            let [r, g, b, _] = grey(v);
            [r, g, b, 223]
        }
    };
    bench.written((&vectors, INPUT_REST), (DXGI_FORMAT_R16G16_FLOAT, RENDER), &rows(&vec![u32::from(half(-4.0)); count], RENDER, u32::to_le_bytes));
    let inputs = inputs_for_test(copies_for_test(1, [depth, vectors]), RENDER, 0);
    let span = if pq { 0.14 } else { 0.5 };
    // These stand above/below the road in only one picture, with no separate depth or vector.
    let kept_dot = [[37, 39], [52, 39]];
    let made_dot = [[37, 54], [52, 54]];
    // Two opposite changes in the same 4x4 tile, on night asphalt for the PQ run.
    let road = if pq { 0.125 } else { 0.5 };
    let kept: Vec<_> = each_place(SIZE).map(|at| match at {
        at if at == kept_dot[0] => 0.5 + span,
        at if at == kept_dot[1] => 0.5 - span,
        [_, 60] => road + 0.025,
        [_, 61] => road - 0.025,
        [44, 66] => road + 0.025,
        [45, 66] => road - 0.025,
        [_, y] if y >= 56 => road,
        _ => 0.5,
    }).collect();
    let made: Vec<_> = each_place(SIZE).map(|at| match at {
        at if at == made_dot[0] => 0.5 + span,
        at if at == made_dot[1] => 0.5 - span,
        [_, y] if y >= 56 => road,
        _ => 0.5,
    }).collect();
    bench.written((&pictures.kept, PICTURE_REST), picture, &rows(&kept, SIZE, pack));
    for generated in &pictures.generated {
        bench.written((generated, PICTURE_REST), picture, &rows(&made, SIZE, pack));
    }
    turn(true);
    give_detail(bench, &pictures, &inputs);
    for (generated, by) in pictures.generated.iter().zip([4, 2]) {
        let bytes = bench.read((generated, PICTURE_REST), picture);
        let pixel = |[x, y]: [usize; 2]| {
            let start = y * pitch(SIZE[0]) as usize + 4 * x;
            <[u8; 4]>::try_from(&bytes[start..start + 4]).expect("one pixel")
        };
        for [x, y] in kept_dot {
            assert_eq!(pixel([x - by, y]), pack(0.5), "no detail from a misplaced spot: PQ={pq}, offset {by}");
        }
        for (at, code) in made_dot.into_iter().zip([0.5 + span, 0.5 - span]) {
            assert_eq!(pixel(at), pack(code), "keep the generated spot: PQ={pq}, offset {by}");
        }
        assert_eq!(pixel([44 - by, 66]), pack(road + 0.025), "carry low-contrast detail: PQ={pq}, offset {by}");
        assert_eq!(pixel([45 - by, 66]), pack(road - 0.025), "carry low-contrast detail: PQ={pq}, offset {by}");
    }
    // Horizontal motion over a horizontal stripe. At 1.5x upscale, 1/3 render pixel
    // means half a display pixel, halfway through the SDR ramp. PQ stays at full strength.
    for speed in [0.0, 1.0 / 3.0, 0.6] {
        let value = if speed == 0.0 { 0 } else { u32::from(half(-speed)) };
        let mv = rows(&vec![value; count], RENDER, u32::to_le_bytes);
        bench.written((&inputs.copies.vectors, INPUT_REST), (DXGI_FORMAT_R16G16_FLOAT, RENDER), &mv);
        let original = rows(&made, SIZE, pack);
        for generated in &pictures.generated {
            bench.written((generated, PICTURE_REST), picture, &original);
        }
        give_detail(bench, &pictures, &inputs);
        for generated in &pictures.generated {
            let bytes = bench.read((generated, PICTURE_REST), picture);
            let stripe = 60 * pitch(SIZE[0]) as usize + 44 * 4;
            if pq || speed > 0.5 {
                assert_eq!(&bytes[stripe..stripe + 4], &pack(road + 0.025));
                continue;
            }
            if speed > 0.0 {
                assert!(bytes[stripe].abs_diff(pack(road + 0.0125)[0]) <= 1, "ramp {}", bytes[stripe]);
                continue;
            }
            for y in 0..SIZE[1] as usize {
                let start = y * pitch(SIZE[0]) as usize;
                let range = start..start + 4 * SIZE[0] as usize;
                assert_eq!(bytes[range.clone()], original[range], "stationary row {y}");
            }
        }
    }
}

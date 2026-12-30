// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const SHOWN_AGAIN: &[u8] = include_bytes!("../../../../../../../../shaders/by-hand/71883e40620a567a.rested.dxil");
const SHOWN_FOR: u16 = 7;
const TOLD: u16 = 100;
const JUST_SHOWN: u16 = 1;

struct Shown {
    colour: Vec<[f64; 3]>,
    plain: Vec<[f32; 3]>,
    notes: Vec<u16>,
}

fn pass(before: &Pose, now: &Pose, packed: bool) -> Rows {
    let ([right, above, back], [wide, high], [off, up]) = (before.axes(), LENS.scale, LENS.off);
    let went: V = from_fn(|n| now.at[n] - before.at[n]);
    let size = |[wide, high]: [u32; 2]| [wide as f32, high as f32];
    let whole = size(WHOLE);
    let row = |n: usize| [right[n] / wide, above[n] / high, right[n] * off / wide + above[n] * up / high - back[n]].map(|v| v as f32);
    (0..3)
        .fold(Rows::of(52), |rows, n| rows.put(27 + n, 0, &row(n)))
        .put(0, 0, &size(TRACED))
        .put(3, 0, &[whole[0], whole[1], 1.0 / whole[0], 1.0 / whole[1]])
        .put(30, 0, &went.map(|v| v as f32))
        .word(39, 1, 1)
        .word(42, 0, packed.into())
        .put(48, 1, &[dot(went, back) as f32])
}

fn shown_again(before: &Camera<'_>, now: &Camera<'_>, packed: bool) -> Shown {
    let mut bench = Bench::new();
    let of = |camera: &Camera<'_>, x: u32, y: u32| camera.sees(centre([x, y], WHOLE)).filter(|_| inside([x, y]));
    let shows = |met: &Met| matches!(met.part, Part::Floor | Part::Wall);
    let far = |met: Option<Met>| met.map_or(FARTHEST, |met| if met.part == Part::Card { -met.far as f32 } else { met.far as f32 });
    let facing = |camera: &Camera<'_>, x, y| of(camera, x, y).map_or([0; 4], |met| turned_to_bits(met.part.plane().0));

    let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, y| {
        of(now, x, y).map_or(0.0, |met| (LENS.depth[1] / met.far - LENS.depth[0]) as f32)
    });
    let past_depth = bench.picture(DXGI_FORMAT_R16_FLOAT, SIZE, |x, y| half_of(far(of(before, x, y))));
    let past_normal = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |x, y| facing(before, x, y));
    let marks = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, y| [0, of(now, x, y).map_or(0, |met| met.part.marked())]);
    let motion = bench.picture(DXGI_FORMAT_R32G32_FLOAT, WHOLE, |x, y| moved(before, now, centre([x, y], WHOLE)));
    let hits = bench.picture(HDR, TRACED, |x, y| {
        let low = centre([x, y], TRACED);
        let Some(met) = before.sees(low).filter(shows) else { return [0u16; 4] };
        let (hit, reach) = before.world.reflected(met, before.way(low));
        let went = if hit.is_some_and(|hit| hit.part == Part::Card) { GOES } else { [0.0; 3] };
        [reach, went[0], went[1], went[2]].map(|v| half_of(v as f32))
    });
    let kinds = bench.picture(DXGI_FORMAT_R8G8_UINT, SIZE, |x, y| [0, of(now, x, y).map_or(0, |met| met.part.classed())]);
    let past_note = bench.picture(DXGI_FORMAT_R16_UINT, SIZE, |x, y| {
        of(before, x, y).filter(shows).map_or(0, |met| u16::from(met.part.classed() & 7) << 13 | SHOWN_FOR << 10 | TOLD)
    });
    let past_colour = bench.picture(HDR, SIZE, |x, y| {
        let [r, g, b] = of(before, x, y).filter(shows).map_or([0.0; 3], |_| before.mirrored(centre([x, y], WHOLE)));
        [r, g, b, 0.0].map(half_of)
    });
    let normal = bench.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |x, y| facing(now, x, y));
    let reads = [
        (1, &depth, DXGI_FORMAT_R32_FLOAT),
        (3, &past_depth, DXGI_FORMAT_R16_FLOAT),
        (4, &past_normal, DXGI_FORMAT_R8G8B8A8_UNORM),
        (5, &marks, DXGI_FORMAT_R8G8_UINT),
        (6, &motion, DXGI_FORMAT_R32G32_FLOAT),
        (9, &hits, HDR),
        (10, &kinds, DXGI_FORMAT_R8G8_UINT),
        (11, &past_note, DXGI_FORMAT_R16_UINT),
        (12, &past_colour, HDR),
        (13, &normal, DXGI_FORMAT_R8G8B8A8_UNORM),
    ];
    let notes = bench.picture(DXGI_FORMAT_R16_UINT, SIZE, |_, _| 0xFFFFu16);
    let tight = bench.picture(DXGI_FORMAT_R32_UINT, SIZE, |_, _| 0u32);
    let plain = bench.picture(HDR, SIZE, |_, _| [0u16; 4]);
    let writes = [(2, &notes, DXGI_FORMAT_R16_UINT), (3, &tight, DXGI_FORMAT_R32_UINT), (4, &plain, HDR)];
    let constants = [pass(before.pose, now.pose, packed), with_the_back(now.pose, before.pose), Rows::of(256), Rows::of(256)];
    let exposures = [[1.0 / EXPOSED[0], EXPOSED[0], 0.0, 0.0], [EXPOSED[1], 0.0, 0.0, 0.0]].map(bytes_of);
    let [light, was_light] = exposures;
    let buffers = vec![light, eye(now.pose), was_light];
    let _held = launched(&bench, SHOWN_AGAIN, (&reads, &writes), (constants, buffers), [WHOLE[0].div_ceil(8), WHOLE[1].div_ceil(8), 1]);
    let [notes, tight, plain] = bench.read_bytes(&[(&notes, 2), (&tight, 4), (&plain, 8)]).try_into().expect("three pictures");
    let halves = |bytes: Vec<u8>| bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>();
    Shown {
        colour: tight.chunks_exact(4).map(|b| unpacked(u32::from_le_bytes(b.try_into().expect("a word")))).collect(),
        plain: halves(plain).chunks_exact(4).map(|c| [c[0], c[1], c[2]].map(half)).collect(),
        notes: halves(notes),
    }
}

fn with_the_back(now: &Pose, before: &Pose) -> Rows {
    seen_before(now, before).put(10, 0, &before.axes()[2].map(|v| v as f32))
}

fn far_off_a_mirror(what: &str, [before, now]: &[Camera<'_>; 2], made: &[[f64; 3]]) -> [Off; 2] {
    let (mut all, mut count) = ([Off::default(); 2], 0.0f64);
    for (x, y) in (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y))) {
        let at = centre([x, y], WHOLE);
        if now.sees(at).is_none_or(|met| met.part != Part::Floor) {
            continue;
        }
        let scale = |v: f32| f64::from(EXPOSED[0] * EXPOSED[1] * v);
        let left = before.sees(at).filter(|met| met.part == Part::Floor).map_or([0.0; 3], |_| before.mirrored(at).map(scale));
        let wanted = now.mirrored(at).map(scale);
        count += 1.0;
        for (all, seen) in all.iter_mut().zip([left, made[(y * SIZE[0] + x) as usize]]) {
            let off = (0..3).map(|n| (seen[n] - wanted[n]).abs() / wanted[n].max(0.05)).fold(0.0, f64::max);
            all.mean += off;
            all.wide += f64::from(u8::from(off > 0.1));
        }
    }
    let all = all.map(|all| Off { mean: 100.0 * all.mean / count.max(1.0), wide: 100.0 * all.wide / count.max(1.0) });
    println!("== what the floor mirrors, {what}: left in place {:.2?}, shown again {:.2?}, over {count} points", all[0], all[1]);
    all
}

#[test]
fn a_mirror_at_rest_shows_again_what_it_showed_where_it_is_now() {
    let moves = steps().map(|(name, step)| (name, [step.former, step.title]));
    for (name, poses) in [("nothing but the card moves", [at_rest(); 2])].into_iter().chain(moves) {
        let cameras = cameras(&poses);
        let made = shown_again(&cameras[0], &cameras[1], true);
        let [left, shown] = far_off_a_mirror(name, &cameras, &made.colour);
        assert!(shown.mean < 4.0 && shown.wide < 6.0, "{name}: {shown:?}");
        assert!(name.starts_with("nothing") || shown.mean < left.mean, "{name}: {left:?} {shown:?}");
        let (mut none, mut apart, mut uncovered) = (0u32, 0u32, 0u32);
        for (x, y) in (0..WHOLE[1]).flat_map(|y| (0..WHOLE[0]).map(move |x| (x, y))) {
            let (n, met) = ((y * SIZE[0] + x) as usize, cameras[1].sees(centre([x, y], WHOLE)));
            let Some(met) = met.filter(|met| matches!(met.part, Part::Floor | Part::Wall)) else {
                none += u32::from(made.notes[n] != 0xFFFF || made.colour[n] != [0.0; 3]);
                continue;
            };
            let (note, floor) = (made.notes[n], met.part == Part::Floor);
            apart += u32::from(note >> 13 != u16::from(met.part.classed() & 7) || (floor && note & 127 > TOLD));
            uncovered += u32::from(floor && note >> 10 & 7 == JUST_SHOWN);
        }
        println!("== {name}: {uncovered} points of the floor uncovered");
        assert_eq!((none, apart), (0, 0), "{name}: written where nothing mirrors, not noted as the title does");
        assert!(uncovered < 1_800, "{name}: {uncovered}");
        assert!(made.plain.iter().all(|&c| c == [0.0; 3]), "{name}: the texture the title has not asked for");
    }
}

#[test]
fn what_a_mirror_shows_again_goes_where_the_title_keeps_it() {
    let (_, step) = steps().into_iter().nth(3).expect("a step");
    let poses = [step.former, step.title];
    let cameras = cameras(&poses);
    let [tight, plain] = [true, false].map(|packed| shown_again(&cameras[0], &cameras[1], packed));
    assert!(plain.colour.iter().all(|&c| c == [0.0; 3]), "packed where the title does not ask for it");
    assert_eq!(tight.notes, plain.notes);
    for (n, (tight, plain)) in tight.colour.iter().zip(&plain.plain).enumerate() {
        let most = plain.iter().fold(0.0, |most: f32, &v| most.max(v));
        let near = tight.iter().zip(plain).all(|(&tight, &plain)| (tight - f64::from(plain)).abs() <= f64::from(most) / 200.0);
        assert!(near, "point {n}: {tight:?} {plain:?}");
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;

use super::*;
use crate::host::middle::carried::Pass;
use crate::host::middle::light::tests::{uploaded, written_as};
use crate::host::transition;
use crate::presentation::upscale::rr::bench::{Bench, half};

const SIZE: [u32; 2] = [40, 24];
const LONGEST: f32 = 4.09;
const NEAR: f32 = 3.0;
const FAR: f32 = 40.0;
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(0x40);

type Speed = [f32; 4];
type Picture = fn(u32, u32) -> Speed;

fn halves(speed: Speed) -> [u16; 4] {
    speed.map(|value| {
        let bits = value.to_bits();
        let (sign, power, part) = (bits >> 16 & 0x8000, (bits >> 23 & 0xff) as i32 - 112, bits & 0x7f_ffff);
        if power <= 0 { sign as u16 } else { (sign | (power as u32) << 10 | part >> 13) as u16 }
    })
}

fn body(x: u32, y: u32) -> bool {
    (10..26).contains(&x) && (4..20).contains(&y)
}

fn along(way: [f32; 2], length: f32, far: f32) -> Speed {
    [way[0] * length, way[1] * length, far, length]
}

fn over_the_tiles(speeds: Picture) -> impl Fn(u32, u32) -> Speed {
    move |x, y| {
        let within = (0..GROUP * GROUP).map(|n| speeds(GROUP * x + n % GROUP, GROUP * y + n / GROUP));
        let longest = within.clone().max_by(|one, other| one[3].total_cmp(&other[3])).expect("a tile has points");
        [longest[0], longest[1], longest[3], within.map(|speed| speed[3]).fold(f32::MAX, f32::min)]
    }
}

struct Held {
    speeds: Vec<Speed>,
    tiles: Vec<Speed>,
}

fn held(title: Picture, middle: Picture) -> Held {
    let mut bench = Bench::new();
    let told = uploaded(&bench, &[0; 256]);
    let pass = Pass::on(PASSES.shape(), |_| true, &bench.device, told).expect("the passes");
    let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
    let tiles = SIZE.map(|points| points / GROUP);
    let pictures = [title, middle].map(|speeds| {
        [
            bench.picture(format, tiles, |x, y| halves(over_the_tiles(speeds)(x, y))),
            bench.picture(format, SIZE, |x, y| halves(speeds(x, y))),
        ]
    });
    let words = u64::from(SIZE[0] * SIZE[1]);
    let kept = bench.room(4 * words);
    let list = &bench.list;
    let turns = |from, to| pictures.as_flattened().iter().map(|texture| transition(texture, from, to)).collect::<Vec<_>>();
    let ordered = || D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }),
        },
        ..Default::default()
    };
    unsafe { list.ResourceBarrier(&turns(REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)) };
    for (&(part, _), written) in PARTS.iter().zip(&pictures) {
        let set = pass.next_set(0);
        pass.sees_kept(set, &kept, words);
        written.iter().zip(READS..).for_each(|(texture, at)| written_as(texture, format, &pass, pass.place(set, at)));
        pass.begins(list, set, &[], [SIZE[0], SIZE[1], 0, 0, 0]);
        pass.runs(list, part, [tiles[0], tiles[1], 1]);
        unsafe { list.ResourceBarrier(&[ordered()]) };
    }
    unsafe { list.ResourceBarrier(&turns(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, REST)) };
    let [_, [tiles, speeds]] = &pictures;
    let read: Vec<Vec<[u16; 4]>> = bench.read(&[speeds, tiles]);
    let [speeds, tiles] =
        <[_; 2]>::try_from(read).expect("two pictures").map(|read| read.into_iter().map(|speed| speed.map(half)).collect());
    Held { speeds, tiles }
}

fn as_written(speeds: Picture) -> Held {
    let every = |[width, height]: [u32; 2]| (0..height).flat_map(move |y| (0..width).map(move |x| (x, y)));
    let read = |speed: Speed| halves(speed).map(half);
    let tiles = over_the_tiles(speeds);
    Held {
        speeds: every(SIZE).map(|(x, y)| read(speeds(x, y))).collect(),
        tiles: every(SIZE.map(|points| points / GROUP)).map(|(x, y)| read(tiles(x, y))).collect(),
    }
}

fn the_body_at(length: f32, x: u32, y: u32) -> Speed {
    if body(x, y) { along([0.6, 0.8], length, NEAR) } else { along([1.0, 0.0], 1.0, FAR) }
}

#[test]
fn a_body_the_title_blurs_stays_blurred_as_far_where_it_goes_a_little_too_slowly() {
    let made = held(|x, y| the_body_at(LONGEST, x, y), |x, y| the_body_at(3.1, x, y));
    let wanted = as_written(|x, y| the_body_at(LONGEST, x, y));
    let off = |made: &[Speed], wanted: &[Speed]| {
        made.iter().zip(wanted).flat_map(|(made, wanted)| (0..4).map(|n| (made[n] - wanted[n]).abs())).fold(0.0, f32::max)
    };
    assert!(off(&made.speeds, &wanted.speeds) < 0.02, "the points");
    let tops = |tiles: &[Speed]| tiles.iter().map(|&[x, y, longest, _]| [x, y, longest, 0.0]).collect::<Vec<_>>();
    assert!(off(&tops(&made.tiles), &tops(&wanted.tiles)) < 0.02, "the tiles");
}

#[test]
fn what_the_title_does_not_blur_or_stands_elsewhere_or_nearly_stops_is_left_as_it_is() {
    let cases: [(&str, Picture, Picture); 6] = [
        ("the title does not blur it", |x, y| the_body_at(3.9, x, y), |x, y| the_body_at(3.1, x, y)),
        ("blurred as far already", |x, y| the_body_at(LONGEST, x, y), |x, y| the_body_at(LONGEST, x, y)),
        ("blurred further already", |x, y| the_body_at(LONGEST, x, y), |x, y| the_body_at(5.0, x, y)),
        ("nearly at rest", |x, y| the_body_at(LONGEST, x, y), |x, y| the_body_at(1.9, x, y)),
        ("another thing behind it", |x, y| the_body_at(LONGEST, x, y), |_, _| along([1.0, 0.0], 3.1, FAR)),
        ("far less than in the title", |x, y| the_body_at(8.0, x, y), |x, y| the_body_at(3.1, x, y)),
    ];
    for (name, title, middle) in cases {
        let (made, left) = (held(title, middle), as_written(middle));
        assert_eq!(made.speeds, left.speeds, "{name}: the points");
        assert_eq!(made.tiles, left.tiles, "{name}: the tiles");
    }
}

fn the_road(part: f32, x: u32) -> Speed {
    along([0.0, 1.0], part * (3.0 + 0.125 * x as f32), NEAR)
}

#[test]
fn a_road_is_not_sharper_where_it_goes_faster() {
    let pictures: [Picture; 2] = [|x, _| the_road(1.0, x), |x, _| the_road(0.76, x)];
    let made = held(pictures[0], pictures[1]);
    let [title, middle] = pictures.map(as_written);
    let mut raised = 0;
    for (n, (made, (title, middle))) in made.speeds.iter().zip(title.speeds.iter().zip(&middle.speeds)).enumerate() {
        if title[3] >= 4.0 {
            assert!((title[3] - 0.02..title[3] + 0.4).contains(&made[3]), "{n}: {} in the title, {} in the middle", title[3], made[3]);
            raised += u32::from(middle[3] >= 4.0);
        }
    }
    assert!(raised > 300, "{raised} points were above what the title blurs from, and less far than in it");
    for (made, title) in made.tiles.iter().zip(&title.tiles).filter(|(_, title)| title[2] >= 4.0) {
        assert!(made[2] >= title[2] - 0.02, "a tile: {} in the title, {} in the middle", title[2], made[2]);
    }
}

#[test]
fn a_body_that_went_a_little_further_is_found_again() {
    let made = held(|x, y| the_body_at(LONGEST, x, y), |x, y| the_body_at(3.1, x.wrapping_sub(3), y.wrapping_sub(2)));
    let sharp = |(n, speed): (usize, &Speed)| {
        let (x, y) = (n as u32 % SIZE[0], n as u32 / SIZE[0]);
        body(x.wrapping_sub(3), y.wrapping_sub(2)) && speed[3] < 4.0
    };
    assert_eq!(made.speeds.iter().enumerate().filter(|&at| sharp(at)).count(), 0);
}

#[test]
fn only_the_speeds_and_their_tiles_are_followed() {
    assert_eq!(of_the_speeds(&[[80, 45, 1], [640, 360, 1]]), Some([640, 360]));
    assert_eq!(of_the_speeds(&[[107, 60, 1], [856, 480, 1]]), Some([856, 480]));
    assert_eq!(of_the_speeds(&[[106, 60, 1], [853, 480, 1]]), Some([853, 480]));
    for wrong in [[[640, 360, 1], [80, 45, 1]], [[80, 45, 1], [1280, 720, 1]], [[80, 45, 2], [640, 360, 1]], [[0, 0, 1], [0, 0, 1]]] {
        assert_eq!(of_the_speeds(&wrong), None, "{wrong:?}");
    }
    assert_eq!(PLACES.writes.len() as u32, WRITES);
}

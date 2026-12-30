// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lit::{APART_IN, R16G16B16A16_FLOAT, ROW, TABLE_OF_ALL, VIEWS_OF_ONE, counting_by, half_bits};
use super::*;
use crate::host::middle::{MOVES_FOR_TEST, smears};
use crate::presentation::upscale::rr::bench::half;

const SMEARS: &str = "COROQ_MIDDLE_IMAGE_SMEARS";

const SHARP: &str = "draw an image in the middle after each, a body in it just too slow to be blurred";
const HELD: &str = "draw an image in the middle after each, a body in it blurred as far as in the title's";
const NOT_FOLLOWED: &str = "draw an image in the middle after each, a body in it blurred as in the title's, a view of it gone in some";

const POINTS: [u32; 3] = [32, 16, 1];
const TILES: [u32; 3] = [4, 2, 1];
const TEXEL: u64 = 8;
const TILES_AT: u64 = 0x1_0000;
const POINTS_AT: u64 = 0x2_0000;
const COUNTED_AT: u64 = OWN + 0x300;
const FAR: f32 = 3.0;
const IN_THE_TITLE_S: f32 = 4.0625;
const IN_THE_MIDDLE: f32 = 3.125;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [SHARP, HELD, NOT_FOLLOWED].contains(&role) {
        child.env(SWITCH, "moved").env_remove(SMEARS);
    }
    if role == SHARP {
        child.env(SMEARS, "0");
    }
}

fn speed(length: f32, tile: bool) -> [u8; TEXEL as usize] {
    let [far, last] = if tile { [length, 0.5] } else { [FAR, length] };
    let halves = [0.5 * length, 0.75 * length, far, last].map(half_bits).map(u16::to_le_bytes);
    halves.as_flattened().try_into().expect("four halves")
}

fn rows(size: [u32; 3], length: f32) -> Vec<u8> {
    let tile = size == TILES;
    let row = (0..ROW / TEXEL).flat_map(|_| speed(length, tile));
    row.collect::<Vec<u8>>().repeat(size[1] as usize)
}

fn half_a_step_on(image: &Image<'_>, ahead: f32) -> Vec<Patch> {
    if ahead < 0.0 {
        return Vec::new();
    }
    let slower = |(at, size): (u64, [u32; 3])| {
        let (at, was) = (START as u64 + at, rows(size, IN_THE_TITLE_S));
        let mut read = vec![0; was.len()];
        assert!((image.read_all)(&[(at, read.len())], &mut read));
        assert_eq!(read, was);
        Patch { at, was: was.into(), now: rows(size, IN_THE_MIDDLE).into() }
    };
    [(TILES_AT, TILES), (POINTS_AT, POINTS)].map(slower).into()
}

struct Smeared {
    images: Images,
    views: This,
    launch: This,
    written: [This; 2],
}

impl Smeared {
    fn new() -> Smeared {
        let texture = |[width, height, _]: [u32; 3]| committed(&shaped([width, height, 1], 1, R16G16B16A16_FLOAT, STORES));
        let smeared = Smeared {
            images: Images::new(),
            views: descriptor_heap(0, (2 * VIEWS_OF_ONE) as u32, true),
            launch: compute_pipeline(&counting_by(1)),
            written: [TILES, POINTS].map(texture),
        };
        for set in 0..2 {
            let there = smeared.written.iter().zip(smears::PLACES.writes).take(2 - set);
            there.for_each(|(&texture, &(slot, entry))| stored_view(texture, smeared.table(set, slot) + entry * VIEW));
            let counted = [1 << 32, COUNTED_AT / 4, 1 | 4 << 32, 0, 0];
            call(device(), 19, [smeared.images.buffer as u64, 0, at(&counted), smeared.table(set, 0)]);
        }
        for (at, size) in [(TILES_AT, TILES), (POINTS_AT, POINTS)] {
            write(START as u64 + at, &rows(size, IN_THE_TITLE_S));
        }
        fed_heap::written(START, LEN, Event::WriteBack);
        smeared
    }

    fn table(&self, set: usize, slot: usize) -> u64 {
        slots(self.views) + (set as u64 * VIEWS_OF_ONE + slot as u64 * TABLE_OF_ALL) * VIEW
    }

    fn filled(&self, list: This) {
        for (&texture, (from, [width, height, _])) in self.written.iter().zip([(TILES_AT, TILES), (POINTS_AT, POINTS)]) {
            let pair = |low: u32, high: u32| u64::from(low) | u64::from(high) << 32;
            let from = [self.images.buffer as u64, 1, from, pair(R16G16B16A16_FLOAT, width), pair(height, 1), ROW];
            call(list, 16, [at(&[texture as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(&from), 0]);
        }
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        self.written.iter().for_each(|&texture| turned(list, texture, COMMON, STORED));
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn recorded(&self, list: This, image: u64, role: &str) {
        self.written.iter().for_each(|&texture| turned(list, texture, STORED, COPIED_INTO));
        self.filled(list);
        self.written.iter().for_each(|&texture| turned(list, texture, COPIED_INTO, STORED));
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        let set = usize::from(role == NOT_FOLLOWED && APART_IN.contains(&image));
        call(list, 25, [self.launch as u64]);
        crate::submission::tablefill::filled(self.table(set, 0), at(&ONE_STORED));
        (0..2).for_each(|slot| _ = call(list, 35, [slot as u64, self.table(set, slot)]));
        for _ in 0..2 {
            call(list, 14, [1, 1, 1]);
            passed(list, [SHADERS, SHADERS, STORING, STORING]);
        }
    }

    fn length(&self, of: usize) -> Option<f32> {
        let (texture, tile) = (self.written[of], of == 0);
        let texels = texels(texture);
        let near = |texel: &[u8], wanted: [u8; TEXEL as usize]| {
            let read = |halves: &[u8]| halves.as_chunks::<2>().0.iter().map(|&bits| half(u16::from_le_bytes(bits))).collect::<Vec<_>>();
            read(texel).into_iter().zip(read(&wanted)).all(|(one, other)| (one - other).abs() < 0.005)
        };
        let all = |length: f32| texels.chunks_exact(TEXEL as usize).all(|texel| near(texel, speed(length, tile)));
        [IN_THE_TITLE_S, IN_THE_MIDDLE].into_iter().find(|&length| all(length))
    }
}

fn smeared(role: &str) {
    let scene = Smeared::new();
    crate::pipeline::wait_until_all_made();
    smears::for_test::blurs(crate::pipeline::program_hashes(scene.launch).next().expect("a program"));
    MOVES_FOR_TEST.set(half_a_step_on).expect("set once");
    let host = crate::host::host().expect("a card");
    scene.begun();
    let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
    let said = |image: u64| {
        let [tiles, points] = [0, 1].map(|of| scene.length(of).map_or("elsewhere".to_owned(), |length| length.to_string()));
        let runs = read_back(host, &card, &heap.buffer, heap.offset_in(START as u64 + COUNTED_AT).expect("inside"), 1)[0];
        println!("image {image} ends with sums {tiles} {points} after {}", runs / LANES_IN_A_GROUP);
    };
    scene.images.all(|list, image| scene.recorded(list, image, role), said);
    host.log_messages();
}

#[test]
fn a_body_the_title_blurs_stays_blurred_in_the_image_between() {
    if let Some((role, _)) = role() {
        smeared(&role);
        return;
    }
    let roles = [ONCE, SHARP, HELD, NOT_FOLLOWED];
    let told = told_by("smeared::a_body_the_title_blurs_stays_blurred_in_the_image_between", roles);
    let wanted = |length: &dyn Fn(u64) -> f32, runs: u64| -> Vec<String> {
        let of = |image: u64| format!("{0} {0} after {1}", length(image), 2 * runs * image);
        (1..=ONE_AT_A_TIME).chain([IMAGES]).map(of).collect()
    };
    let each = [
        wanted(&|_| IN_THE_TITLE_S, 1),
        wanted(&|_| IN_THE_MIDDLE, 2),
        wanted(&|_| IN_THE_TITLE_S, 2),
        wanted(&|image| if APART_IN.contains(&image) { IN_THE_MIDDLE } else { IN_THE_TITLE_S }, 2),
    ];
    for ((role, told), wanted) in roles.iter().zip(&told).zip(&each) {
        assert_eq!(&ends(told), wanted, "{role}");
        without_a_fault(told);
    }
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES + 1, IMAGES + 1, IMAGES + 1]);
    let held = |told: &str| most_said(told, " images held in the one between");
    assert_eq!([held(&told[1]), held(&told[2])].map(|images| images > 0.0), [false, true]);
}

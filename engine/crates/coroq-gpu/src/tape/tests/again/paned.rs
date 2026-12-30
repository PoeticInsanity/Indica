// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::lit::{
    APART_IN, CARRIED, EYE_BYTES, FAR, KEEPS, LEFT_OF_IT, Lit, NEAR, R16G16_FLOAT, R32_FLOAT, R32_UINT, RAW, ROW, TABLE_OF_ALL,
    TRACED_TWICE, VIEWS_OF_ONE, WIDE, a_step_aside, counting_by, eye, half_bits,
};
use super::*;
use crate::host::middle::{CAMERA_FOR_TEST, MOVES_FOR_TEST, kept_for_test, panes};

const PANES: &str = "COROQ_MIDDLE_IMAGE_PANES";

const TRACED_AGAIN: &str = "draw an image in the middle after each, what its water and its panes mirror traced again";
const TAKEN_OVER: &str = "draw an image in the middle after each, what its water and its panes mirror carried over";
const NOT_ALL_KNOWN: &str = "draw an image in the middle after each, its panes carried over, launched in a way not known in some";
const WITHOUT_ITS_LIGHT: &str = "draw an image in the middle after each, its panes carried over, its light traced twice in some";

const R32G32_FLOAT: u32 = 16;
const LOW: u32 = WIDE / 2;
const TILE: u32 = 16;
const TILES_IN_IT: u32 = (WIDE / TILE) * (WIDE / TILE);

const EYE_AT: u64 = 0x1000;
const TILES_AT: [u64; 2] = [0x1400, 0x1500];
const SIZES_AT: [u64; 2] = [0x1600, 0x1700];
const SPLIT_AT: u64 = 0x2000;
const FADES_AT: u64 = 0x3000;
const TOLD_BYTES: u64 = 0x800;
const GIVEN_AT: u64 = 0x1_0000;
const PLANE: u64 = 0x8000;
const PATTERNS_AT: [u64; 2] = [0xb_0000, 0xc_0000];
const PATTERN: u64 = ROW * WIDE as u64;
const PATTERNS: u64 = 4;
const COUNTED_AT: u64 = OWN + 0x200;

const TILED: [usize; 2] = [0, 3];
const RAYS: usize = 1;
const ENDS: [usize; 2] = [2, 4];
const PROGRAMS: usize = 5;
const FIRST_BY: u32 = 3;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [TRACED_AGAIN, TAKEN_OVER, NOT_ALL_KNOWN, WITHOUT_ITS_LIGHT].contains(&role) {
        child.env(SWITCH, "moved").env(KEEPS, "light").env(PANES, if role == TRACED_AGAIN { "0" } else { "1" });
    }
}

struct Texture {
    is: This,
    format: u32,
    side: u32,
    pitch: u64,
}

struct Paned {
    lit: Lit,
    views: This,
    programs: [This; PROGRAMS],
    dispatches: This,
    mirrored: [Texture; 2],
    given: [[Texture; 5]; 2],
}

fn pattern(of: usize, image: u64, x: u32, y: u32) -> u32 {
    let [r, g, b] = [256 + 2 * x, 256 + 2 * y, 256 + 40 * (image % PATTERNS) as u32 + 20 * of as u32];
    r | g << 9 | b << 18 | 16 << 27
}

impl Paned {
    fn new() -> Paned {
        let lit = Lit::new();
        let texture = |format: u32, side: u32, flags: u32| {
            let pitch = if format == R32G32_FLOAT { 2 * ROW } else { ROW };
            Texture { is: committed(&shaped([side, side, 1], 1, format, flags)), format, side, pitch }
        };
        let read = |formats: [(u32, u32); 5]| formats.map(|(format, side)| texture(format, side, 0));
        let of_the_rays = [(R16G16_FLOAT, LOW), (R32_UINT, LOW)];
        let paned = Paned {
            lit,
            views: descriptor_heap(0, (PROGRAMS as u64 * VIEWS_OF_ONE) as u32, true),
            programs: std::array::from_fn(|n| compute_pipeline(&counting_by(FIRST_BY + n as u32))),
            dispatches: command_signature(2, 3),
            mirrored: [(); 2].map(|()| texture(R32_UINT, WIDE, STORES)),
            given: [
                read([(R32_FLOAT, WIDE), of_the_rays[0], of_the_rays[1], (RGBA8, WIDE), (RGBA8, WIDE)]),
                read([(R32G32_FLOAT, WIDE), of_the_rays[0], of_the_rays[1], (R16G16_FLOAT, WIDE), (R32_FLOAT, WIDE)]),
            ],
        };
        (0..PROGRAMS).for_each(|n| paned.counts(n));
        (0..2).for_each(|of| paned.described(of));
        paned.given();
        paned
    }

    fn buffer(&self) -> u64 {
        self.lit.images.buffer as u64
    }

    fn table(&self, program: usize, slot: usize) -> u64 {
        slots(self.views) + (program as u64 * VIEWS_OF_ONE + slot as u64 * TABLE_OF_ALL) * VIEW
    }

    fn counted_at(n: usize) -> u64 {
        COUNTED_AT + 0x100 * n as u64
    }

    fn counts(&self, n: usize) {
        let counted = [1 << 32, Paned::counted_at(n) / 4, 1 | 4 << 32, 0, 0];
        call(device(), 19, [self.buffer(), 0, at(&counted), self.table(n, 0)]);
    }

    fn described(&self, of: usize) {
        let launch = &panes::for_test::launches()[of];
        let place_of = |(slot, entry): (usize, u64)| self.table(ENDS[of], slot) + entry * VIEW;
        stored_view(self.mirrored[of].is, place_of(launch.places.writes[0]));
        launch.places.reads.iter().zip(&self.given[of]).for_each(|(&place, texture)| shown_view(texture.is, place_of(place)));
        let through = [(EYE_AT, EYE_BYTES), (TILES_AT[of], u64::from(4 * TILES_IN_IT)), (SPLIT_AT, TOLD_BYTES), (FADES_AT, TOLD_BYTES)];
        for (&(place, _), (from, bytes)) in launch.places.seen.iter().zip(through).take(if of == 0 { 2 } else { 4 }) {
            let raw = [RAW | 1 << 32, 0x1688, from / 4, bytes / 4, 1];
            call(device(), 18, [self.buffer(), at(&raw), place_of(place)]);
        }
    }

    fn given_at(of: usize, n: usize) -> u64 {
        GIVEN_AT + (5 * of + n) as u64 * PLANE
    }

    fn pattern_at(of: usize, image: u64) -> u64 {
        PATTERNS_AT[of] + image % PATTERNS * PATTERN
    }

    fn given(&self) {
        let memory = START as u64;
        write(memory + EYE_AT, &eye());
        for (of, unit) in [(0, 2), (1, 1)] {
            let tiles: [u32; TILES_IN_IT as usize] = std::array::from_fn(|n| {
                let [x, y] = [n as u32 % (WIDE / TILE), n as u32 / (WIDE / TILE)].map(|tile| tile * TILE / unit);
                x | y << 16
            });
            write(memory + TILES_AT[of], &tiles);
            write(memory + SIZES_AT[of], &[if of == 0 { TILES_IN_IT } else { 4 * TILES_IN_IT }, 1, 1]);
        }
        write(memory + SPLIT_AT + 0x520, &[0.0f32, 0.0, 0.0, 1.0]);
        write(memory + FADES_AT + 0x750, &[0.0f32, 1.0, 1.0, 0.0]);
        let near = (NEAR / FAR).to_le_bytes();
        let by_a_whole_step = [half_bits(2.0 * LEFT_OF_IT as f32 / WIDE as f32), 0].map(u16::to_le_bytes).concat();
        let texels: [[Vec<u8>; 5]; 2] = [
            [near.to_vec(), vec![0; 4], vec![1, 0, 0, 0], vec![0, 8, 128, 40], vec![0; 4]],
            [[near, near].concat(), vec![0; 4], vec![1, 0, 0, 0], by_a_whole_step, near.to_vec()],
        ];
        for (of, texels) in texels.iter().enumerate() {
            for (n, texel) in texels.iter().enumerate() {
                let Texture { side, pitch, .. } = self.given[of][n];
                let line = texel.repeat(side as usize);
                (0..u64::from(side)).for_each(|y| write(memory + Paned::given_at(of, n) + y * pitch, &line));
            }
            for image in 0..PATTERNS {
                for y in 0..WIDE {
                    let line: Vec<u32> = (0..WIDE).map(|x| pattern(of, image, x, y)).collect();
                    write(memory + Paned::pattern_at(of, image) + u64::from(y) * ROW, &line);
                }
            }
        }
        fed_heap::written(START, LEN, Event::WriteBack);
    }

    fn filled(&self, list: This, texture: &Texture, from: u64) {
        let &Texture { is, format, side, pitch } = texture;
        let from = [self.buffer(), 1, from, u64::from(format) | u64::from(side) << 32, u64::from(side) | 1 << 32, pitch];
        call(list, 16, [at(&[is as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(&from), 0]);
    }

    fn begun(&self) {
        let list = self.lit.images.opened(PLACES - 1);
        for (of, given) in self.given.iter().enumerate() {
            for (n, texture) in given.iter().enumerate() {
                turned(list, texture.is, COMMON, COPIED_INTO);
                self.filled(list, texture, Paned::given_at(of, n));
                turned(list, texture.is, COPIED_INTO, READ);
            }
            turned(list, self.mirrored[of].is, COMMON, STORED);
        }
        self.lit.images.sent(list, 0);
        self.lit.begun();
    }

    fn runs(&self, list: This, n: usize, sizes: Option<u64>) {
        call(list, 25, [self.programs[n] as u64]);
        crate::submission::tablefill::filled(self.table(n, 0), at(&ONE_STORED));
        (0..2).for_each(|slot| _ = call(list, 35, [slot as u64, self.table(n, slot)]));
        match sizes {
            Some(sizes) => _ = listed(list, 59, [self.dispatches as u64, 1, self.buffer(), sizes, 0, 0]),
            None => _ = call(list, 14, [1, 1, 1]),
        }
        passed(list, [SHADERS, SHADERS, STORING, STORING]);
    }

    fn recorded(&self, list: This, image: u64, role: &str) {
        let apart = |of: &str| role == of && APART_IN.contains(&image);
        self.lit.recorded(list, image, if apart(WITHOUT_ITS_LIGHT) { TRACED_TWICE } else { CARRIED });
        for (of, texture) in self.mirrored.iter().enumerate() {
            turned(list, texture.is, STORED, COPIED_INTO);
            self.filled(list, texture, Paned::pattern_at(of, image));
            turned(list, texture.is, COPIED_INTO, STORED);
        }
        call(list, 32, [2, at(&[self.views, self.lit.images.samplers])]);
        for of in 0..2 {
            self.runs(list, TILED[of], None);
            self.runs(list, RAYS, None);
            let launched_by_hand = of == 1 && apart(NOT_ALL_KNOWN);
            self.runs(list, ENDS[of], (!launched_by_hand).then_some(SIZES_AT[of]));
        }
    }

    fn aside(&self, of: usize, image: u64) -> Option<u32> {
        let read = texels(self.mirrored[of].is);
        let words: Vec<u32> = read.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().expect("a word"))).collect();
        assert_eq!(words.len(), (WIDE * WIDE) as usize);
        let compared = || (0..WIDE).flat_map(|y| (0..WIDE - LEFT_OF_IT).map(move |x| (x, y)));
        (0..=LEFT_OF_IT).find(|by| compared().all(|(x, y)| words[(y * WIDE + x) as usize] == pattern(of, image, x + by, y)))
    }
}

fn paned(role: &str) {
    let scene = Paned::new();
    crate::pipeline::wait_until_all_made();
    scene.lit.known();
    let hash_of = |n: usize| crate::pipeline::program_hashes(scene.programs[n]).next().expect("a program").to_owned();
    for of in 0..2 {
        panes::for_test::mirrors(&hash_of(ENDS[of]), of);
        panes::for_test::mirrors(&hash_of(TILED[of]), 2 + of);
    }
    [RAYS, ENDS[0], ENDS[1]].into_iter().for_each(|n| kept_for_test(&hash_of(n), "panes"));
    MOVES_FOR_TEST.set(|_, _| Vec::new()).expect("set once");
    CAMERA_FOR_TEST.set(a_step_aside).expect("set once");
    let host = crate::host::host().expect("a card");
    scene.begun();
    let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
    let said = |image: u64| {
        let aside = [0, 1].map(|of| scene.aside(of, image).map_or("elsewhere".to_owned(), |by| by.to_string()));
        let word = |at: u64| read_back(host, &card, &heap.buffer, heap.offset_in(START as u64 + at).expect("inside"), 1)[0];
        let lanes: [u32; PROGRAMS] = std::array::from_fn(|n| word(Paned::counted_at(n)) / (FIRST_BY + n as u32) / LANES_IN_A_GROUP);
        println!("image {image} ends with sums {} after {lanes:?} groups", aside.join(" "));
    };
    scene.lit.images.all(|list, image| scene.recorded(list, image, role), said);
    host.log_messages();
}

#[test]
fn what_the_water_and_the_panes_mirror_goes_with_the_camera_and_is_traced_once() {
    if let Some((role, _)) = role() {
        paned(&role);
        return;
    }
    let roles = [ONCE, TRACED_AGAIN, TAKEN_OVER, NOT_ALL_KNOWN, WITHOUT_ITS_LIGHT];
    let told = told_by("paned::what_the_water_and_the_panes_mirror_goes_with_the_camera_and_is_traced_once", roles);
    let groups = |tiled: u32, traced: u32, by_hand: bool| {
        let glass = if by_hand { 1 } else { 4 * TILES_IN_IT };
        [tiled, 2 * traced, traced * TILES_IN_IT, tiled, traced * glass]
    };
    let wanted = |carried: &dyn Fn(u64) -> bool, of_one: &dyn Fn(u64) -> [u32; PROGRAMS]| -> Vec<String> {
        let of = |image: u64| {
            let all = (1..=image).map(of_one).fold([0; PROGRAMS], |sum, one| std::array::from_fn(|n| sum[n] + one[n]));
            let aside = if carried(image) { LEFT_OF_IT } else { 0 };
            format!("{aside} {aside} after {all:?} groups")
        };
        (1..=ONE_AT_A_TIME).chain([IMAGES]).map(of).collect()
    };
    let apart = |image: u64| APART_IN.contains(&image);
    let each = [
        wanted(&|_| false, &|_| groups(1, 1, false)),
        wanted(&|_| false, &|_| groups(2, 2, false)),
        wanted(&|_| true, &|_| groups(2, 1, false)),
        wanted(&|image| !apart(image), &|image| if apart(image) { groups(2, 2, true) } else { groups(2, 1, false) }),
        wanted(&|image| !apart(image), &|image| if apart(image) { groups(2, 2, false) } else { groups(2, 1, false) }),
    ];
    for ((role, told), wanted) in roles.iter().zip(&told).zip(&each) {
        assert_eq!(&ends(told), wanted, "{role}");
        without_a_fault(told);
    }
    let again = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, again, again, again, again]);
    let said = "what the water and the panes mirror carried over in";
    assert_eq!(told.each_ref().map(|told| told.contains(said)), [false, false, true, true, true]);
}

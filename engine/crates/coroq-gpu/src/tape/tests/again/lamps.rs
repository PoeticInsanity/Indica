// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::device::root_size;
use crate::host::middle::by_lamp::for_test as by_lamp;
use crate::presentation::between::going::{Going, Goings};
use crate::tape::tests::prepass::{BOTH_SIDES, made_of, pair, rasterizer};

const LAMP_BY_LAMP: &str = "COROQ_MIDDLE_IMAGE_STILL_LAMPS";
const SLICE_BY_SLICE: &str = "COROQ_MIDDLE_IMAGE_STILL_SUN";

const ALL_AGAIN: &str = "draw an image in the middle, the shadows of both lamps drawn again";
const ONE_KEPT: &str = "draw an image in the middle, the shadows of the lamp nothing moves under kept";
const NOT_KNOWN: &str = "draw an image in the middle, the lamps drawn by a program that says not all it reads";
const BOTH_KEPT: &str = "draw an image in the middle, the shadows of both lamps kept whatever moves";
const TWICE: &str = "draw an image in the middle, one map drawn for a lamp after the other";
const TWICE_AGAIN: &str = "draw an image in the middle, one map drawn for a lamp after the other, drawn again";

const COPIED_AGAIN: &str = "draw an image in the middle, both maps begun with a copy, drawn again";
const COPIED_KEPT: &str = "draw an image in the middle, both maps begun with a copy, one kept";
const COPIED_IN_PACKETS: &str = "draw an image in the middle, both maps begun with a copy, one kept, the twins copied in packets";
const COPIED_BOTH_KEPT: &str = "draw an image in the middle, both maps begun with a copy, both kept whatever moves";
const COPIED_ANEW: &str = "draw an image in the middle, both maps begun with a copy, of what was drawn in the same image";
const COPIED_UNKNOWN: &str = "draw an image in the middle, both maps begun by a program nobody knows";
const COPIED: [&str; 6] = [COPIED_AGAIN, COPIED_KEPT, COPIED_IN_PACKETS, COPIED_BOTH_KEPT, COPIED_ANEW, COPIED_UNKNOWN];

const FILLED_LATE: &str = "draw an image in the middle, a map filled once after it was drawn for a lamp that is looked at";
const FILLED_LATE_AGAIN: &str = "draw an image in the middle, a map filled once after it was drawn for a lamp";

const SEEN_AGAIN: &str = "draw an image in the middle, what one lamp shines on gone further, both drawn again";
const SEEN_BY_CONSTANTS: &str = "draw an image in the middle, the constants of one lamp gone further than anyone fails to see";
const SEEN_KEPT: &str = "draw an image in the middle, what one lamp shines on gone further than anyone fails to see";
const SUN_AGAIN: &str = "draw an image in the middle, every slice of the sun's shadows drawn again";
const SUN_KEPT: &str = "draw an image in the middle, the slices of the sun's shadows nothing goes on in kept";
const SUN_ALL_KEPT: &str = "draw an image in the middle, every slice of the sun's shadows kept whatever goes on";
const BY_SIGHT: [&str; 6] = [SEEN_AGAIN, SEEN_KEPT, SUN_AGAIN, SUN_KEPT, SUN_ALL_KEPT, SEEN_BY_CONSTANTS];
const OF_THE_SUN: [&str; 3] = [SUN_AGAIN, SUN_KEPT, SUN_ALL_KEPT];
const SLICES: u32 = 4;

const R32: u32 = 41;
const D32: u32 = 40;
const LAMPS: u64 = 2;
const FAR: u64 = 0x2_0000;
const NEAR: u32 = 2;
const DEPTH_SEEN: [u32; 10] = [41, 4, 0x1688, 0, 0, 1, 0, 0, 0, 0];
const CORNERS_BYTES: u64 = 48;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [ALL_AGAIN, ONE_KEPT, NOT_KNOWN, BOTH_KEPT, TWICE, TWICE_AGAIN].contains(&role) || COPIED.contains(&role) {
        let by_lamp = if [ALL_AGAIN, TWICE_AGAIN, COPIED_AGAIN].contains(&role) { "0" } else { "1" };
        child.env(SWITCH, "1").env("COROQ_MIDDLE_IMAGE_KEEPS", "").env(LAMP_BY_LAMP, by_lamp).env("COROQ_KEEP_CONTENTS", "1");
    }
    if [FILLED_LATE, FILLED_LATE_AGAIN].contains(&role) {
        let by_lamp = if role == FILLED_LATE { "1" } else { "0" };
        child.env(SWITCH, "1").env("COROQ_MIDDLE_IMAGE_KEEPS", "").env(LAMP_BY_LAMP, by_lamp).env("COROQ_KEEP_CONTENTS", "1");
    }
    if BY_SIGHT.contains(&role) {
        let of = |switch: &str| if [SEEN_AGAIN, SUN_AGAIN].contains(&role) || OF_THE_SUN.contains(&role) != (switch == SLICE_BY_SLICE) { "0" } else { "seen" };
        child.env(SWITCH, "1").env("COROQ_MIDDLE_IMAGE_KEEPS", "").env("COROQ_KEEP_CONTENTS", "1");
        child.env(LAMP_BY_LAMP, of(LAMP_BY_LAMP)).env(SLICE_BY_SLICE, of(SLICE_BY_SLICE));
    }
    if [COPIED_KEPT, COPIED_IN_PACKETS].contains(&role) {
        child.env("COROQ_DEFERRED_TWINS", if role == COPIED_IN_PACKETS { "1" } else { "0" });
    }
}

fn casts() -> Vec<u8> {
    looking_at(&[v_mov(4, ONE), export(COLOUR, [4, 4, 4, 4]), vec![END]].concat(), &[])
}

fn casts_and_reads_what_it_does_not_say() -> Vec<u8> {
    let start = [v_to_integer(2, 2), v_to_integer(3, 3), s_mov(4, 0), s_mov(5, number(0)), s_load8(8, 4, 0)].concat();
    looking_at(&[start, image_load(4, 8, 2), export(COLOUR, [4, 4, 4, 4]), vec![END]].concat(), &[])
}

fn place(image: u64, lamp: u64) -> u64 {
    START as u64 + (image % PLACES * LAMPS + lamp) * FAR + CONSTANTS
}

fn stands(image: u64, lamp: u64) -> [f32; 4] {
    [0.1 * (image % 5) as f32 - 0.3 * lamp as f32, 0.0, 0.0, 0.0]
}

fn goes_on(image: u64) -> [f32; 4] {
    let [x, rest @ ..] = stands(image, 0);
    let [a, b, c] = rest;
    [x + 0.5, a, b, c]
}

fn under_the_first(_: &Image<'_>, ahead: f32) -> Vec<Patch> {
    let image = RECORDED.load(Ordering::Relaxed);
    if image == 0 || ahead < 0.0 {
        return Vec::new();
    }
    let bytes = |of: [f32; 4]| of.into_iter().flat_map(f32::to_le_bytes).collect();
    let still = Patch { at: place(image, 1), was: bytes(stands(image, 1)), now: bytes(stands(image, 1)) };
    let moves = Patch { at: place(image, 0), was: bytes(stands(image, 0)), now: bytes(goes_on(image)) };
    let mut patches = vec![moves, still];
    patches.sort_unstable_by_key(|patch| patch.at);
    patches
}

const CORNERS: [[f32; 4]; 3] = [[-0.5, -0.5, 0.0, 0.0], [0.5, -0.5, 0.0, 0.0], [-0.5, 0.5, 0.0, 0.0]];

fn corners_under_the_first(_: &Image<'_>, ahead: f32) -> Vec<Patch> {
    let image = RECORDED.load(Ordering::Relaxed);
    if image == 0 || ahead < 0.0 {
        return Vec::new();
    }
    let bytes = |by: f32| CORNERS.iter().flat_map(move |[x, rest @ ..]| [x + by, rest[0], rest[1], rest[2]]).flat_map(f32::to_le_bytes);
    let goes = |lamp: u64, by: f32| Patch { at: place(image, lamp) + 0x40, was: bytes(0.0).collect(), now: bytes(by).collect() };
    let mut patches = vec![goes(0, 0.5), goes(1, 0.0)];
    patches.sort_unstable_by_key(|patch| patch.at);
    patches
}

fn far_where_it_changes(patches: &[&[Patch]]) -> Goings {
    let changed = patches.iter().flat_map(|patches| patches.iter()).filter(|patch| patch.was != patch.now);
    let far = |patch: &Patch| Going { from: patch.at, to: patch.at + patch.now.len() as u64, points: 40.0, of_a_lot: false };
    Goings::of(changed.map(far).collect())
}

struct Lit {
    images: Images,
    views: This,
    maps: [This; LAMPS as usize],
    begun_with: [This; LAMPS as usize],
    copying: Option<This>,
    anew: bool,
    filled_late: bool,
    reads_more: bool,
    depths: u64,
    casting: This,
    shading: This,
    shown: This,
    onto: u64,
    one_map: bool,
    of_the_sun: bool,
}

impl Lit {
    fn new(role: &str) -> Lit {
        const ALWAYS: u32 = 8;
        const KEEP: u32 = 1;
        let images = Images::new();
        let pixel = if role == NOT_KNOWN { casts_and_reads_what_it_does_not_say() } else { casts() };
        let vertex = vertex_program();
        let face = [pair(KEEP, KEEP), pair(KEEP, ALWAYS)];
        let casting = made_of(
            &[
                &[1, at(&vertex[..]), vertex.len() as u64, 2, at(&pixel[..]), pixel.len() as u64][..],
                &rasterizer(BOTH_SIDES),
                &[pair(11, 1), pair(1, NEAR), pair(0, 0xffff), face[0], face[1], face[0], face[1]],
                &[pair(15, 0), 0, 0, 0, 0, pair(14, 3), pair(16, D32)],
            ]
            .concat(),
        );
        let filled_late = [FILLED_LATE, FILLED_LATE_AGAIN].contains(&role);
        let copied = COPIED.contains(&role) || filled_late;
        let made = if copied { DEPTH | STORES } else { DEPTH };
        let map = || committed(&shaped([SIDE, SIDE, 1], 1, 39, made));
        let of_the_sun = OF_THE_SUN.contains(&role);
        let of_every_slice = || committed(&shaped([SIDE, SLICES * SIDE, 1], 1, 39, made));
        let scene = Lit {
            images,
            views: descriptor_heap(0, 2 + 2 * LAMPS as u32, true),
            maps: std::array::from_fn(|n| if of_the_sun && n == 0 { of_every_slice() } else { map() }),
            begun_with: std::array::from_fn(|_| map()),
            copying: copied.then(|| compute_pipeline(&copying_program())),
            anew: role == COPIED_ANEW,
            filled_late,
            reads_more: role == NOT_KNOWN,
            depths: slots(descriptor_heap(3, 2 * LAMPS as u32, false)),
            casting,
            shading: drawing_pipeline(&vertex_program(), &pixel_program(), false),
            shown: committed(&plane(SIDE, SIDE, TARGET)),
            onto: slots(descriptor_heap(2, 1, false)),
            one_map: [TWICE, TWICE_AGAIN].contains(&role),
            of_the_sun,
        };
        for (n, map) in scene.maps.into_iter().enumerate() {
            call(device(), 21, [map as u64, at(&[D32, 3, 0, 0, 0, 0]), scene.depths + n as u64 * DRAWN_VIEW]);
            let seen = if scene.one_map || of_the_sun { scene.maps[0] } else { map };
            call(device(), 18, [seen as u64, at(&DEPTH_SEEN), slots(scene.views) + n as u64 * VIEW]);
        }
        for (n, (map, begun_with)) in (0..).zip(scene.maps.into_iter().zip(scene.begun_with)) {
            call(device(), 21, [begun_with as u64, at(&[D32, 3, 0, 0, 0, 0]), scene.source(n)]);
            call(device(), 18, [begun_with as u64, at(&DEPTH_SEEN), scene.from_and_into(n)]);
            if copied {
                call(device(), 19, [map as u64, 0, at(&[R32, 4, 0, 0, 0, 0, 0, 0, 0, 0]), scene.from_and_into(n) + VIEW]);
            } else {
                call(device(), 18, [begun_with as u64, at(&DEPTH_SEEN), scene.from_and_into(n) + VIEW]);
            }
        }
        drawn_view(scene.shown, scene.onto);
        scene
    }

    fn source(&self, lamp: u64) -> u64 {
        self.depths + (LAMPS + lamp) * DRAWN_VIEW
    }

    fn from_and_into(&self, lamp: u64) -> u64 {
        slots(self.views) + (1 + lamp) * 2 * VIEW
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        let read = self.copying.is_some() || self.reads_more;
        for (n, begun_with) in (0..).zip(self.begun_with).filter(|_| read) {
            turned(list, begun_with, COMMON, DEPTHS);
            cleared(list, self.source(n), 0.6 + 0.1 * n as f32);
            turned(list, begun_with, DEPTHS, READ);
        }
        self.maps.into_iter().for_each(|map| turned(list, map, COMMON, READ));
        turned(list, self.shown, COMMON, DRAWN);
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn triangle(&self, list: This, slice: u32, constants: u64, corners: u64) {
        let top = slice * SIDE;
        call(list, 20, [4]);
        call(list, 21, [1, at(&[0.0f32, top as f32, SIDE as f32, SIDE as f32, 0.0, 1.0])]);
        call(list, 22, [1, at(&[0u32, top, SIDE, top + SIDE])]);
        call(list, 42, [0, constants]);
        root_size::learned(false, corners, CORNERS_BYTES);
        call(list, 44, [1, corners]);
        call(list, 12, [3, 1, 0, 0]);
    }

    fn copied(&self, list: This, lamp: u64, copying: This) {
        call(list, 25, [copying as u64]);
        call(list, 35, [0, self.from_and_into(lamp)]);
        call(list, 14, [u64::from(SIDE) / 8, u64::from(SIDE) / 8, 1]);
    }

    fn cast(&self, list: This, image: u64, lamp: u64) {
        let map = if self.one_map || self.of_the_sun { 0 } else { lamp };
        let depth = self.depths + map * DRAWN_VIEW;
        if let Some(copying) = self.copying.filter(|_| !self.filled_late) {
            let begun_with = self.begun_with[lamp as usize];
            if self.anew && lamp == 1 {
                turned(list, begun_with, READ, DEPTHS);
                cleared(list, self.source(lamp), 0.6 + 0.05 * (image % 4) as f32);
                turned(list, begun_with, DEPTHS, READ);
            }
            turned(list, self.maps[map as usize], READ, STORED);
            self.copied(list, lamp, copying);
            turned(list, self.maps[map as usize], STORED, DEPTHS);
        } else if !self.of_the_sun || lamp == 0 {
            turned(list, self.maps[map as usize], READ, DEPTHS);
            cleared(list, depth, 1.0);
        }
        call(list, 25, [self.casting as u64]);
        call(list, 50, [0, 0, 0, at(&[depth])]);
        if self.reads_more {
            crate::submission::tablefill::filled(self.from_and_into(lamp), at(&TWO_SHOWN));
            call(list, 36, [2, self.from_and_into(lamp)]);
        }
        let memory = place(image, lamp);
        self.triangle(list, if self.of_the_sun { 2 * lamp as u32 } else { 0 }, memory, memory + 0x40);
        if let Some(copying) = self.copying.filter(|_| self.filled_late && lamp == 0) {
            turned(list, self.maps[0], DEPTHS, STORED);
            self.copied(list, lamp, copying);
            turned(list, self.maps[0], STORED, DEPTHS);
        }
        if !self.of_the_sun || lamp + 1 == LAMPS {
            turned(list, self.maps[map as usize], DEPTHS, READ);
        }
    }

    fn lit(&self, list: This, image: u64) {
        let memory = place(image, 1) + 0x100;
        call(list, 25, [self.shading as u64]);
        call(list, 50, [1, at(&[self.onto]), 0, 0]);
        crate::submission::tablefill::filled(slots(self.views), at(&TWO_SHOWN));
        call(list, 36, [2, slots(self.views)]);
        self.triangle(list, 0, memory, memory + 0x40);
    }

    fn recorded(&self, list: This, image: u64) {
        RECORDED.store(image, Ordering::Relaxed);
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        for lamp in 0..LAMPS {
            let memory = place(image, lamp);
            write(memory, &stands(image, lamp));
            write(memory + 0x40, &CORNERS);
            write(memory + 0x100, &[0.0f32; 4]);
            write(memory + 0x140, &[[-1.0f32, -1.0, 0.25, 0.5], [3.0, -1.0, 0.75, 0.25], [-1.0, 3.0, 0.5, 0.75]]);
            fed_heap::written(memory as usize, 0x200, Event::WriteBack);
        }
        for lamp in 0..LAMPS {
            self.cast(list, image, lamp);
            if self.one_map && lamp == 0 {
                self.lit(list, image);
            }
        }
        if !self.one_map {
            self.lit(list, image);
        }
    }
}

fn cleared(list: This, view: u64, to: f32) {
    type Clear = extern "system" fn(This, u64, u32, f32, u8, u32, *const [u32; 4]);
    let clear = unsafe { std::mem::transmute::<*const (), Clear>((*list).table().add(51).read()) };
    clear(list, view, 1, to, 0, 0, std::ptr::null());
}

fn lit(role: &str) {
    root_size::hooked();
    let scene = Lit::new(role);
    crate::pipeline::wait_until_all_made();
    let program = |of: This| crate::pipeline::program_hashes(of).next().expect("a program").to_owned();
    match scene.copying {
        Some(copying) if scene.filled_late => crate::host::middle::stands_for_test(&program(copying)),
        Some(copying) if role != COPIED_UNKNOWN => by_lamp::copies_a_map(&program(copying)),
        _ => {}
    }
    if [BOTH_KEPT, COPIED_BOTH_KEPT, SUN_ALL_KEPT].contains(&role) {
        by_lamp::KEPT_WHATEVER_MOVES.set(()).expect("set once");
    }
    let host = crate::host::host().expect("a card");
    crate::host::PresentQueue::for_test(host);
    let moves = if BY_SIGHT.contains(&role) && role != SEEN_BY_CONSTANTS { corners_under_the_first } else { under_the_first };
    crate::host::middle::MOVES_FOR_TEST.set(moves).expect("set once");
    crate::host::middle::GOINGS_FOR_TEST.set(far_where_it_changes).expect("set once");
    scene.begun();
    let said = |image: u64| {
        let [maps, shown] = [scene.maps.map(texels).concat(), texels(scene.shown)].map(|bytes| summed(bytes.into_iter()));
        println!("image {image} ends with sums {maps:016x} and texels {shown:016x}");
    };
    scene.images.all(|list, image| scene.recorded(list, image), said);
    host.log_messages();
}

fn kept_of(told: &str, kept: u64, lamps: u64) -> u64 {
    told.matches(&format!("the shadows of {kept} of {lamps} lamps kept as the title's image drew them, in 1 images")).count() as u64
}

fn kept_of_two(told: &str, kept: u64) -> u64 {
    kept_of(told, kept, LAMPS)
}

#[test]
fn a_map_begun_with_a_copy_of_another_is_kept_where_nobody_drew_that_one_since() {
    if let Some((role, _)) = role() {
        lit(&role);
        return;
    }
    let told = told_by("lamps::a_map_begun_with_a_copy_of_another_is_kept_where_nobody_drew_that_one_since", COPIED);
    let [again, kept, in_packets, both, anew, unknown] = told.each_ref().map(|told| ends(told));
    assert_eq!(again.len(), ONE_AT_A_TIME as usize + 1);
    assert_eq!([&kept, &in_packets, &unknown], [&again; 3]);
    assert!(again.iter().zip(&both).all(|(again, both)| again != both), "nothing moves in the light of the first: {both:?}");
    assert_eq!(anew.len(), again.len());
    assert!(anew.iter().skip(1).zip(again.iter().skip(1)).any(|(anew, again)| anew != again), "what is copied never changed");
    let [_, kept, in_packets, both, anew, unknown] = &told;
    assert_eq!([kept, in_packets].map(|told| kept_of_two(told, 1)), [IMAGES; 2]);
    assert_eq!([kept_of_two(both, 2), kept_of_two(unknown, 0), kept_of(anew, 1, 3)], [IMAGES + 1, IMAGES, IMAGES]);
    assert_eq!(anew.matches("1 as the map they begin with was drawn in the same image").count() as u64, IMAGES);
    assert_eq!(unknown.matches("2 as something else than a draw fills them").count() as u64, IMAGES);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn the_shadows_of_a_lamp_are_kept_where_nothing_moves_in_its_light() {
    if let Some((role, _)) = role() {
        lit(&role);
        return;
    }
    let test = "lamps::the_shadows_of_a_lamp_are_kept_where_nothing_moves_in_its_light";
    let told = told_by(test, [ALL_AGAIN, ONE_KEPT, NOT_KNOWN, BOTH_KEPT, SEEN_BY_CONSTANTS]);
    let [again, kept, not_known, both, by_constants] = told.each_ref().map(|told| ends(told));
    assert_eq!(again.len(), ONE_AT_A_TIME as usize + 1);
    assert_eq!([&kept, &not_known, &by_constants], [&again; 3], "a lamp whose constants go on is drawn again by sight too");
    assert!(again.iter().zip(&both).all(|(again, both)| again != both), "nothing moves in the light of the first: {both:?}");
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [IMAGES + 1; 5]);
    assert_eq!(told.each_ref().map(|told| [0, 1, 2].map(|kept| kept_of_two(told, kept))), [[0; 3], [0, IMAGES, 0], [IMAGES, 0, 1], [0, 0, IMAGES], [0, IMAGES, 0]]);
    assert_eq!(told[1].matches("1 drawn again: 1 as something goes on in their light").count() as u64, IMAGES);
    assert_eq!(told[2].matches("2 as a program that says not all it reads draws in them").count() as u64, IMAGES);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn a_slice_of_the_sun_is_drawn_again_alone_where_something_goes_on_in_it() {
    if let Some((role, _)) = role() {
        lit(&role);
        return;
    }
    let test = "lamps::a_slice_of_the_sun_is_drawn_again_alone_where_something_goes_on_in_it";
    let told = told_by(test, [SEEN_AGAIN, SEEN_KEPT, SUN_AGAIN, SUN_KEPT, SUN_ALL_KEPT]);
    let [again, kept, sun_again, sun_kept, all_kept] = told.each_ref().map(|told| ends(told));
    assert_eq!(again.len(), ONE_AT_A_TIME as usize + 1);
    assert_eq!([&kept, &sun_kept], [&again, &sun_again]);
    assert!(sun_again.iter().zip(&all_kept).all(|(again, kept)| again != kept), "nothing goes on under the sun: {all_kept:?}");
    let slices = |told: &str, kept: u64| {
        told.matches(&format!("the shadows of {kept} of 4 slices of the sun kept as the title's image drew them, in 1 images")).count() as u64
    };
    let told_of = [kept_of_two(&told[1], 1), slices(&told[3], 3), slices(&told[4], 4)];
    assert_eq!(told_of, [IMAGES; 3]);
    let why = "1 drawn again: 1 as something goes on in their light, what goes on in each: 3 under 1.5 points, 1 further";
    assert_eq!(told[3].matches(why).count() as u64, IMAGES);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn a_map_filled_once_after_it_was_drawn_for_a_lamp_is_not_cleared_a_second_time() {
    if let Some((role, _)) = role() {
        lit(&role);
        return;
    }
    let test = "lamps::a_map_filled_once_after_it_was_drawn_for_a_lamp_is_not_cleared_a_second_time";
    let told = told_by(test, [FILLED_LATE_AGAIN, FILLED_LATE]);
    let [again, late] = told.each_ref().map(|told| ends(told));
    assert_eq!(again.len(), ONE_AT_A_TIME as usize + 1);
    assert_eq!(late, again);
    let [refused, refused_late] = told.each_ref().map(|told| told.contains("1 as it clears a texture that was not yet known to be filled"));
    assert_eq!([refused, refused_late], [true; 2]);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn a_map_drawn_for_two_lamps_in_turn_is_drawn_again() {
    if let Some((role, _)) = role() {
        lit(&role);
        return;
    }
    let told = told_by("lamps::a_map_drawn_for_two_lamps_in_turn_is_drawn_again", [TWICE_AGAIN, TWICE]);
    let [again, twice] = told.each_ref().map(|told| ends(told));
    assert_eq!(twice, again);
    let why = "the shadows of 0 of 1 lamps kept as the title's image drew them, in 1 images, 1 drawn again: 1 as they are drawn more than once";
    assert_eq!(told[1].matches(why).count() as u64, IMAGES);
    told.iter().for_each(|told| without_a_fault(told));
}

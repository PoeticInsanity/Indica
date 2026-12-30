// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_image::{self, with_pages, write};
use super::eye::{held_by, turned};
use super::*;

mod models;
mod past;

static ONE_TITLE_AT_A_TIME: Mutex<()> = Mutex::new(());
static ARM_KNOWN: Mutex<Option<[f64; 3]>> = Mutex::new(None);

pub(super) fn arm(_: bool) -> Option<[f64; 3]> {
    *held(&ARM_KNOWN)
}

static CURTAIN: AtomicBool = AtomicBool::new(false);

pub(super) fn hides_the_world() -> bool {
    CURTAIN.load(Relaxed)
}

struct GoesRound;

impl GoesRound {
    fn on(arm: [f64; 3]) -> GoesRound {
        *held(&EYE_ASKED) = Eye::Goes;
        *held(&ARM_KNOWN) = Some(arm);
        GoesRound
    }
}

impl Drop for GoesRound {
    fn drop(&mut self) {
        *held(&EYE_ASKED) = Eye::Stays;
        *held(&ARM_KNOWN) = None;
        ROOMS_ASKED.store(false, Relaxed);
        *held(&ROOMS_SEEN) = None;
        DOORS_FROM.set(None);
        LIST_FROM.set(None);
    }
}

const COPY: usize = 0x800;
const SHAKEN: [usize; 2] = [0x708, 0x70C];
const SEEN: usize = 0x560;
const IN_A_PHASE: usize = 0x20;

#[repr(C, align(32))]
struct Memory([u8; 0x1000]);

impl Memory {
    fn empty() -> Box<Memory> {
        Box::new(Memory([0; 0x1000]))
    }

    fn put(&mut self, at: usize, numbers: &[f32]) {
        for (k, number) in numbers.iter().enumerate() {
            self.0[at + 4 * k..at + 4 * k + 4].copy_from_slice(&number.to_le_bytes());
        }
    }

    fn number(&self, at: usize) -> f32 {
        f32::from_le_bytes(self.0[at..at + 4].try_into().expect("four bytes"))
    }

    fn at(&self) -> usize {
        self.0.as_ptr() as usize
    }
}

const LENS: Lens = Lens { opening: 50.0, shape: 16.0 / 9.0, aside: [0.0, 0.0] };

fn put_a_view(memory: &mut Memory, at: usize) {
    memory.0[at + 0x714] = 1;
    unsafe { LENS.put(memory.at() + at) };
}

fn set(left: f32, right: f32, up: f32, down: f32) {
    *held(&ASKED) = Asked::Of(Margins::up_to(40.0, [left, right, up, down]));
}

fn wider(by: [f32; 4]) -> Lens {
    let [left, right, up, down] = by;
    LENS.wider(Margins::of(left, right, up, down)).expect("a view that is known")
}

#[test]
fn the_title_makes_these_calls() {
    for Call { at, bytes, to } in CALLS.into_iter().chain([RECOMPUTED]) {
        title_image::assert_holds(at, &bytes);
        title_image::assert_aims(&[(to, at + 1, 0)]);
    }
    let part_is_at_its_frame = [(0x524_0B02, [0x48, 0x89, 0xE9]), (0x524_0F3A, [0x49, 0x89, 0xEF]), (0x524_0F41, [0x4C, 0x89, 0xF9])];
    for (at, bytes) in part_is_at_its_frame {
        title_image::assert_holds(at, &bytes);
    }
    let cut_by = [&[0x48, 0x8B, 0x85][..], &(CUT_BY as u32).to_le_bytes()].concat();
    for call in A_DOOR {
        title_image::assert_holds(call.at + 9, &cut_by);
    }
    assert_eq!(title_image::BUILD, IMAGE);
}

fn a_call(at: usize, to: usize) -> [u8; 5] {
    let mut call = [0xE8, 0, 0, 0, 0];
    call[1..].copy_from_slice(&(to as i32 - at as i32 - 5).to_le_bytes());
    call
}

fn a_title() -> usize {
    let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
    let ours = [LIGHTS.at, HIDDEN.at, FIELD.at, PLANTS.at, LAMPS.at, WALKED.at, PREPARED.at];
    let rooms = LAMPS_OF_A_ROOM.map(|call| call.at).into_iter().chain([DOORS.at, ROOMS.at, CUT_TO_THE_OUTSIDE.at]);
    let rooms = rooms.chain([SHADOWS_OUTSIDE.at]).chain(CALLS[16..].iter().flat_map(|call| [call.at, call.to]));
    let theirs = [DOORS_PROJECTED, PART_OF_A_ROOM, OUTSIDE_FOR_THE_CARD, OUTSIDE_COPIED, SHADED_FROM];
    let code = ours.into_iter().chain(rooms).chain(theirs).chain([WALK, COMPUTE, RECOMPUTE, PLANES]);
    let kept = [OUTSIDE, CUT, COPIED[0], BUILDING, MAIN_VIEW, PICTURES].into_iter().chain((0..10).map(|k| MASKS_COPIED + 0x1000 * k));
    let mut pages: Vec<_> = code.chain(kept).map(page).collect();
    pages.sort_by_key(|page| page.start);
    pages.dedup();
    let base = with_pages(PICTURES + 0x2000, &pages);
    for Call { at, bytes, .. } in CALLS {
        if at != SEEN_OUTSIDE.at {
            write(base + at - 4, &[0x48, 0x83, 0xEC, 0x28]);
        }
        write(base + at, &bytes);
        write(base + at + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
    }
    for theirs in [DOORS_PROJECTED, PART_OF_A_ROOM, OUTSIDE_FOR_THE_CARD, OUTSIDE_COPIED] {
        write(base + theirs, &[0x48, 0x89, 0xC8, 0xC3]);
    }
    let on_which_side = [0x31, 0xC0, 0xF3, 0x0F, 0x10, 0x02, 0x0F, 0x2F, 0x01, 0x0F, 0x93, 0xC0, 0xC3];
    write(base + SIDE_OF_A_DOOR, &on_which_side);
    let keep_the_part = [0x41, 0x0F, 0x28, 0x00, 0x0F, 0x11, 0x02, 0x48, 0x89, 0xC8, 0xC3];
    write(base + SHADED_FROM, &keep_the_part);
    let mut prepare = vec![0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0x4C, 0x24, 0x20];
    prepare.extend(a_call(PREPARE + prepare.len(), FIELD.at - 4));
    prepare.extend([0x48, 0x8B, 0x4C, 0x24, 0x20, 0x48, 0x81, 0xC1, 0x00, 0x08, 0x00, 0x00]);
    prepare.extend(a_call(PREPARE + prepare.len(), VOLUME.at - 4));
    prepare.extend([0xB0, 0x01, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
    write(base + PREPARE, &prepare);
    let keep_the_shake = [0xF3, 0x0F, 0x11, 0x89, 0x08, 0x07, 0, 0, 0xF3, 0x0F, 0x11, 0x91, 0x0C, 0x07, 0, 0, 0xC3];
    write(base + COMPUTE, &keep_the_shake);
    write(base + RECOMPUTED.at, &RECOMPUTED.bytes);
    let see_with_the_opening = [0x8B, 0x81, 0xD8, 0x06, 0, 0, 0x89, 0x81, 0x60, 0x05, 0, 0, 0xC3];
    write(base + RECOMPUTE, &see_with_the_opening);
    let mut planes = Vec::new();
    for (k, at) in (0u8..).zip([SEEN as u32, 0x6DC, 0x6F8, 0x6FC, 0x708, 0x70C]) {
        planes.extend([0x8B, 0x82]);
        planes.extend(at.to_le_bytes());
        planes.extend([0x89, 0x41, 4 * k]);
    }
    planes.extend([0x44, 0x88, 0x41, 0x18, 0xC3]);
    write(base + PLANES, &planes);
    write(base + GIVEN_BACK, &[0x48, 0x8B, 0x01, 0xC3]);
    let keep_all_six = [
        0x4C, 0x8B, 0x54, 0x24, 0x28, 0x8B, 0x44, 0x24, 0x30, 0x49, 0x89, 0x0A, 0x49, 0x89, 0x52, 0x08, 0x4D, 0x89, 0x42, 0x10,
        0x45, 0x89, 0x4A, 0x18, 0x41, 0x89, 0x42, 0x1C, 0xC3,
    ];
    write(base + WALK, &keep_all_six);
    base
}

#[test]
fn only_the_main_view_and_what_hides_its_objects_are_wider_for_one_picture_at_a_time() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    let picture = |number: u32| write(base + PICTURES, &number.to_le_bytes());
    let prepared: Prepare = unsafe { std::mem::transmute(base + PREPARED.at - 4) };
    let [field, hidden]: [Compute; 2] = [FIELD.at, HIDDEN.at].map(|at| unsafe { std::mem::transmute(base + at - 4) });
    let lens = |memory: &Memory, at: usize| unsafe { Lens::of(memory.at() + at) }.expect("a perspective");
    let fresh = || {
        let mut memory = Memory::empty();
        [0, COPY].into_iter().for_each(|at| put_a_view(&mut memory, at));
        memory
    };
    let phase_of = |number: u32, main: bool| {
        picture(number);
        let phase = fresh();
        write(base + MAIN_VIEW, &(if main { phase.at() } else { phase.at() + 0x20 }).to_le_bytes());
        assert_eq!(unsafe { prepared(phase.at(), 0, 0) } & 0xFF, 1);
        [0, COPY].map(|at| lens(&phase, at))
    };
    let hides_in = |number: u32| {
        picture(number);
        let view = fresh();
        unsafe { hidden(view.at(), 0.25, -0.5) };
        assert_eq!(SHAKEN.map(|at| view.number(at)), [0.25, -0.5]);
        lens(&view, 0)
    };
    set(1.0, 2.0, 3.0, 4.0);
    let first = wider([1.0, 2.0, 3.0, 4.0]);
    assert_eq!(hides_in(100), first);
    assert_eq!(phase_of(100, true), [first; 2]);
    assert_eq!(phase_of(100, false), [LENS; 2], "the sun, the lamps, the reflections and the map keep their own view");
    let alone = fresh();
    unsafe { field(alone.at(), 0.0, 0.0) };
    assert_eq!(lens(&alone, 0), LENS, "the same code for another view");

    set(8.0, 0.0, 0.0, 0.0);
    assert_eq!(phase_of(100, true), [first; 2], "the picture that has begun keeps the margin it began with");
    let second = wider([8.0, 0.0, 0.0, 0.0]);
    assert_eq!(phase_of(101, true), [second; 2]);
    assert_eq!(hides_in(101), second);

    set(0.0, 0.0, 0.0, 0.0);
    assert_eq!(phase_of(102, true).map(|lens| lens.shape.to_bits()), [LENS.shape.to_bits(); 2]);
    assert_eq!([hides_in(102), phase_of(102, true)[0]], [LENS; 2], "without a margin, the title's own numbers");

    let mut block = Memory::empty();
    let six = [11u64.to_le_bytes(), 12u64.to_le_bytes(), 13u64.to_le_bytes(), [14, 0, 0, 0, 16, 0, 0, 0]].concat();
    CYCLES.store(0, Relaxed);
    unsafe { walk(11, 12, 13, 14, block.at(), 16) };
    assert_eq!((&block.0[..0x20], CYCLES.load(Relaxed)), (&six[..], 0), "the search of another view is not counted");
    block.0[MARKS] = THE_MAIN_ONE;
    unsafe { walk(11, 12, 13, 14, block.at(), 16) };
    assert!(CYCLES.swap(0, Relaxed) > 0);
}

#[test]
fn plants_and_lamps_are_wider_too_where_all_the_outside_is_in_sight() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    set(4.0, 4.0, 4.0, 4.0);
    write(base + PICTURES, &300u32.to_le_bytes());
    let found = |building: u64, outside: [f32; 4], with: Option<&str>| {
        write(base + BUILDING, &building.to_le_bytes());
        write(base + OUTSIDE, &outside.map(f32::to_le_bytes).concat());
        LISTS.iter().zip(lists(with)).for_each(|(list, with)| list.store(with, Relaxed));
        [PLANTS.at, LAMPS.at].map(|at| {
            let mut view = Memory::empty();
            put_a_view(&mut view, 0);
            let call: Compute = unsafe { std::mem::transmute(base + at - 4) };
            unsafe { call(view.at(), 0.0, 0.0) };
            unsafe { Lens::of(view.at()) }.expect("a perspective")
        })
    };
    let (four, whole, door) = (wider([4.0; 4]), [-1.0, -1.0, 1.0, 1.0], [-0.2, -0.6, 0.3, 0.5]);
    assert_eq!(found(0, door, None), [four; 2], "in the open air, what the doors showed last does not count");
    assert_eq!(found(77, whole, Some("1")), [four; 2]);
    ROOMS_ASKED.store(false, Relaxed);
    assert_eq!(found(77, door, None), [LENS; 2], "behind a door, the title's own piece of the picture");
    assert_eq!(found(0, whole, Some("0")), [LENS; 2]);
    assert_eq!([found(0, whole, Some("plants")), found(0, whole, Some(" Lamps"))], [[four, LENS], [LENS, four]]);
}

#[test]
fn rooms_are_looked_for_through_doors_beyond_the_edges_and_drawn_where_the_picture_has_them() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    let by = [9.0, 0.0, 0.0, 0.0];
    let looked = |number: u32, asked: bool, main: bool| {
        ROOMS_ASKED.store(asked, Relaxed);
        set(by[0], by[1], by[2], by[3]);
        write(base + PICTURES, &number.to_le_bytes());
        let mut view = Memory::empty();
        put_a_view(&mut view, 0);
        let call: Compute = unsafe { std::mem::transmute(base + ROOMS.at - 4) };
        OF_THE_MAIN_VIEW.set(main);
        unsafe { call(view.at(), 0.0, 0.0) };
        OF_THE_MAIN_VIEW.set(false);
        unsafe { Lens::of(view.at()) }.expect("a perspective")
    };
    let mut block = Memory::empty();
    let projected = |block: &Memory| {
        let mut work = vec![0u8; BLOCK_OF_THE_DOORS + 8];
        work[BLOCK_OF_THE_DOORS..].copy_from_slice(&block.at().to_le_bytes());
        let call: Project = unsafe { std::mem::transmute(base + DOORS.at - 4) };
        assert_eq!(unsafe { call(work.as_ptr() as usize) }, work.as_ptr() as usize);
        held(&ROOMS_SEEN).is_some()
    };
    let door: Part = [-1.0, -0.25, -0.75, 0.25];
    let drawn = || {
        let put = |at: usize| write(base + at, &door.map(f32::to_le_bytes).concat());
        [CUT, COPIED[0], COPIED[1]].into_iter().for_each(put);
        let call: Copies = unsafe { std::mem::transmute(base + CUT_TO_THE_OUTSIDE.at - 4) };
        unsafe { call() };
        [CUT, COPIED[0], COPIED[1]].map(|at| unsafe { ((base + at) as *const Part).read_unaligned() })
    };
    let lit = || {
        let mut halves: [u16; 8] = [0xBC00, 0xB400, 0xBA00, 0x3400, 0x5C00, 0x5C00, 0xDC00, 0xDC00];
        for Call { at, .. } in LAMPS_OF_A_ROOM {
            let mut part = halves;
            let call: PartOf = unsafe { std::mem::transmute(base + at - 4) };
            unsafe { call(part.as_mut_ptr() as usize, 0) };
            halves = if at == LAMPS_OF_A_ROOM[2].at { part } else { halves };
        }
        halves
    };

    assert_eq!(looked(600, true, false), LENS, "the doors of another view");
    assert_eq!(looked(601, true, true), wider(by));
    assert!(!projected(&block), "the doors of another view are projected, then");
    assert_eq!(drawn(), [door; 3]);
    block.0[MARKS..MARKS + 4].copy_from_slice(&WITH_ITS_DOORS.to_le_bytes());
    assert!(projected(&block));
    let [cut, seen, again] = drawn();
    assert!(cut[0] == -1.0 && cut[2] > -0.78 && cut[2] < -0.77 && [seen, again] == [cut; 2], "{cut:?}");
    let [left, _, right, _, nothing @ ..] = lit();
    assert!(left == 0xBC00 && (0xBA29..0xBA3D).contains(&right), "{left:x} {right:x}");
    assert_eq!(nothing, [0x5C00, 0x5C00, 0xDC00, 0xDC00]);

    assert_eq!(looked(602, false, true), LENS, "as before");
    assert!(!projected(&block));
    assert_eq!((drawn(), lit()[..4].to_vec()), ([door; 3], vec![0xBC00, 0xB400, 0xBA00, 0x3400]));
}

#[test]
fn what_shades_the_street_is_looked_for_where_the_doors_show_it() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    let (by, window): (_, Part) = ([10.0, 1.0, 5.0, 2.0], [-0.3, -0.75, 0.3, 0.5]);
    let shaded = |seen: Option<Seen>, part: Part| {
        #[repr(align(16))]
        struct Own(Part);

        *held(&ROOMS_SEEN) = seen;
        let (part, mut kept) = (Own(part), Own([0.0; 4]));
        let call: Shaded = unsafe { std::mem::transmute(base + SHADOWS_OUTSIDE.at - 4) };
        assert_eq!(unsafe { call(0x5D0, &raw mut kept as usize, &raw const part.0) }, 0x5D0);
        *held(&ROOMS_SEEN) = None;
        kept.0
    };
    let [left, right, up, down] = by;
    let seen = Seen::through(LENS, wider(by), Margins::of(left, right, up, down));
    assert_eq!(shaded(None, window), window);
    for whole in [[-1.0, -1.0, 1.0, 1.0], rooms::NOTHING] {
        assert_eq!(shaded(Some(seen), whole), whole);
    }
    let height = (f64::from(LENS.opening) / 2.0).to_radians().tan();
    let width = height * f64::from(LENS.shape);
    let [at_left, at_right, at_up, at_down] = wider(by).edges();
    for part in [window, [-1.0, -1.0, -0.8, 1.0], [0.7, 0.2, 1.0, 1.0]] {
        let [x0, y0, x1, y1] = part.map(|side| (f64::from(side) + 1.0) / 2.0);
        let across = |x: f64| x * (at_left + at_right) - at_left;
        let above = |y: f64| y * (at_up + at_down) - at_down;
        let asked = [across(x0) / width, above(y0) / height, across(x1) / width, above(y1) / height];
        let given = shaded(Some(seen), part).map(f64::from);
        assert!(given.into_iter().zip(asked).all(|(given, asked)| (given - asked).abs() < 1e-5), "{given:?} {asked:?}");
    }
}

#[test]
fn from_a_room_plants_and_lamps_are_looked_for_in_the_same_view_as_its_doors() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    set(4.0, 4.0, 4.0, 4.0);
    write(base + BUILDING, &77u64.to_le_bytes());
    write(base + OUTSIDE, &[-0.2f32, -0.6, 0.3, 0.5].map(f32::to_le_bytes).concat());
    let four = wider([4.0; 4]);
    for (number, rooms, with, sees) in [(700u32, true, "1", four), (701, true, "0", four), (702, false, "1", LENS)] {
        ROOMS_ASKED.store(rooms, Relaxed);
        write(base + PICTURES, &number.to_le_bytes());
        LISTS.iter().zip(lists(Some(with))).for_each(|(list, with)| list.store(with, Relaxed));
        for at in [PLANTS.at, LAMPS.at] {
            let mut view = Memory::empty();
            put_a_view(&mut view, 0);
            let call: Compute = unsafe { std::mem::transmute(base + at - 4) };
            unsafe { call(view.at(), 0.0, 0.0) };
            assert_eq!(unsafe { Lens::of(view.at()) }, Some(sees), "{number}");
        }
    }
    ROOMS_ASKED.store(false, Relaxed);
}

#[test]
fn the_lights_are_looked_for_as_far_as_the_lamps_and_the_titles_view_stays_its_own() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    set(4.0, 4.0, 4.0, 4.0);
    write(base + PICTURES, &400u32.to_le_bytes());
    let call: Planes = unsafe { std::mem::transmute(base + LIGHTS.at - 4) };
    let looked = |with: &str| {
        LISTS.iter().zip(lists(Some(with))).for_each(|(list, with)| list.store(with, Relaxed));
        let (mut view, planes) = (Memory::empty(), Memory::empty());
        put_a_view(&mut view, 0);
        view.put(SHAKEN[0], &[0.25, -0.5]);
        view.put(SEEN, &[LENS.opening]);
        let before = view.0;
        unsafe { call(planes.at(), view.at(), 1) };
        assert!(view.0 == before, "what the title draws with");
        let [opening, shape, x, y, shake @ ..]: [f32; 6] = std::array::from_fn(|k| planes.number(4 * k));
        assert_eq!((shake, planes.0[0x18]), ([0.25, -0.5], 1));
        Lens { opening, shape, aside: [x, y] }
    };
    assert_eq!(["lamps", "1", "plants", "0"].map(looked), [wider([4.0; 4]), wider([4.0; 4]), LENS, LENS]);
    set(0.0, 0.0, 0.0, 0.0);
    write(base + PICTURES, &401u32.to_le_bytes());
    assert_eq!(looked("1"), LENS);
}

#[test]
fn the_margin_follows_the_camera_from_the_first_view_of_each_picture() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    let hidden: Compute = unsafe { std::mem::transmute(base + HIDDEN.at - 4) };
    let across = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [[cos, 0.0, -sin], [-sin, 0.0, -cos], [0.0, 1.0, 0.0]]
    };
    let widened = |picture: u32, degrees: f32| {
        write(base + PICTURES, &picture.to_le_bytes());
        let mut view = Memory::empty();
        put_a_view(&mut view, 0);
        across(degrees).iter().enumerate().for_each(|(k, row)| view.put(0x40 + 0x10 * k, row));
        unsafe { hidden(view.at(), 0.0, 0.0) };
        let lens = unsafe { Lens::of(view.at()) }.expect("a perspective");
        std::array::from_fn(|side| (lens.edges()[side].atan() - LENS.edges()[side].atan()).to_degrees())
    };
    *held(&ASKED) = Asked::AsItTurns(Turning::new());
    let near = |sides: [f64; 4], by: [f64; 4]| sides.iter().zip(by).all(|(side, by)| (side - by).abs() < 1e-3);
    assert_eq!(widened(500, 10.0), [0.0; 4]);
    let [left, right, up, down] = widened(501, 13.0);
    assert!(near([left, right, up, down], [2.0, 2.25, 2.0, 2.0]), "{left} {right} {up} {down}");
    assert_eq!(widened(501, 99.0), [left, right, up, down], "every list of a picture is as wide as the first");
    let [left, right, ..] = widened(502, 9.0);
    assert!((left - 2.917).abs() < 1e-3 && (right - 2.0).abs() < 1e-3, "{left} {right}");
    assert!(near(widened(503, 9.0), [2.0; 4]), "it stands, and may start");
    assert_eq!(widened(504, 70.0), [0.0; 4], "the title cuts to another place");
}

#[test]
fn the_margin_asked_for_an_image_in_the_middle_goes_with_it() {
    assert_eq!([(true, true), (true, false)].map(|(for_it, follows)| serves(for_it, follows, false)), [true, false]);
    assert_eq!(
        [(false, true), (false, false)].map(|(for_it, follows)| serves(for_it, follows, false)),
        [true, true],
        "asked by itself"
    );
    assert!(serves(true, false, true), "the title's own image is turned by the hand");
}

#[test]
fn the_image_in_the_middle_asks_for_it_by_itself() {
    let asked = |margin: Option<&str>, middle_image: Option<&str>| match wanted(margin, middle_image) {
        Ok(None) => "nothing".to_owned(),
        Ok(Some(Asked::AsItTurns(_))) => "as it turns".to_owned(),
        Ok(Some(Asked::Of(margins))) => format!("{:?}", margins.sides()),
        Err(why) => why,
    };
    assert_eq!([None, Some("0"), Some("price")].map(|middle_image| asked(None, middle_image)), ["nothing"; 3]);
    assert_eq!(["1", "on", "auto"].map(|middle_image| asked(None, Some(middle_image))), ["as it turns"; 3]);
    assert_eq!([asked(Some("0"), Some("1")), asked(Some("off"), Some("1"))], ["nothing"; 2]);
    assert_eq!([asked(Some(" Auto "), None), asked(Some("4"), Some("1"))], ["as it turns", "[4.0, 4.0, 4.0, 4.0]"]);
    assert!(asked(Some("wide"), Some("1")).starts_with("COROQ_VIEW_MARGIN=wide is neither auto"));
}

#[test]
fn nothing_is_placed_in_another_program() {
    let base = a_title();
    write(base + HIDDEN.at + 1, &[HIDDEN.bytes[1] ^ 1]);
    let before = CALLS.map(|call| unsafe { ((base + call.at) as *const [u8; 5]).read_unaligned() });
    let refused = unsafe { place(base) };
    assert_eq!(refused, Err(format!("other code at title+{:#x}", HIDDEN.at)));
    assert_eq!(CALLS.map(|call| unsafe { ((base + call.at) as *const [u8; 5]).read_unaligned() }), before);
}

const TANGENT: usize = 0x679_4710;
const COPIES: usize = 0x679_4358;
const NEXT_IS_KEPT_FOR_A_THREAD: (usize, [u8; 5]) = (0x4FA_2C22, [0xE9, 0x49, 0x00, 0x00, 0x00]);
const DRAWS_FOR_A_THREAD: (usize, [u8; 9]) = (0x51D_1BE2, [0x65, 0x48, 0x8B, 0x04, 0x25, 0x58, 0x00, 0x00, 0x00]);
const FIELD_OF_A_PHASE: usize = 0xD6_E1D0;
const PLANES_OF_A_DOOR: usize = 0xA_DE90;
const LEFT_BY_OTHERS_ON_THE_STACK: std::ops::Range<usize> = 0x84..0x90;

extern "system" fn tangent(angle: f32) -> f32 {
    angle.tan()
}

extern "system" fn copies(to: *mut u8, from: *const u8, len: usize) -> *mut u8 {
    unsafe { std::ptr::copy(from, to, len) };
    to
}

type Vector = [f32; 3];

fn dot(a: Vector, b: Vector) -> f32 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

struct Camera {
    at: Vector,
    right: Vector,
    up: Vector,
    back: Vector,
}

impl Camera {
    fn turned() -> Camera {
        let ((yaw, tilt), (cos, sin)) = ((0.61f32.sin_cos(), (-0.21f32).sin_cos()), (0.12f32.cos(), 0.12f32.sin()));
        let ahead = [yaw.0 * tilt.1, yaw.1 * tilt.1, tilt.0];
        let side = [yaw.1, -yaw.0, 0.0];
        let above = [-yaw.0 * tilt.0, -yaw.1 * tilt.0, tilt.1];
        let mix = |a: Vector, x: f32, b: Vector, y: f32| std::array::from_fn(|k| a[k] * x + b[k] * y);
        Camera {
            at: [120.5, -340.25, 31.0],
            right: mix(side, cos, above, sin),
            up: mix(above, cos, side, -sin),
            back: ahead.map(|one| -one),
        }
    }

    fn sees_at(&self, across: f32, above: f32) -> Vector {
        let (across, above) = (across.to_radians().tan(), above.to_radians().tan());
        std::array::from_fn(|k| self.at[k] + 40.0 * (self.right[k] * across + self.up[k] * above - self.back[k]))
    }

    fn phase(&self) -> Box<Memory> {
        const VIEW: usize = IN_A_PHASE;
        let mut phase = Memory::empty();
        for k in 0..4 {
            phase.put(VIEW + 0x14 * k, &[1.0]);
        }
        let axes = [self.right, self.up, self.back];
        for k in 0..3 {
            phase.put(VIEW + 0x40 + 0x10 * k, &axes.map(|axis| axis[k]));
            phase.put(VIEW + 0xC0 + 0x10 * k, &axes[k]);
        }
        phase.put(VIEW + 0x70, &axes.map(|axis| -dot(axis, self.at)));
        phase.put(VIEW + 0x7C, &[1.0]);
        phase.put(VIEW + 0xF0, &self.at);
        phase.put(VIEW + 0x6D0, &[0.1, 7000.0]);
        phase.put(VIEW + 0x6E0, &[0.1, 7000.0, LENS.opening, LENS.shape]);
        phase.put(VIEW + 0x720, &[3840.0, 2160.0]);
        put_a_view(&mut phase, VIEW);
        phase
    }
}

fn holds(block: &Memory, point: Vector, center: Vector) -> bool {
    let side = |point: Vector, plane: usize| {
        let [x, y, z, w] = std::array::from_fn(|k| block.number(0x10 * k + 4 * plane));
        dot([x, y, z], point) + w
    };
    (0..4).all(|plane| side(point, plane).signum() == side(center, plane).signum())
}

fn differ(one: &Memory, other: &Memory) -> Vec<usize> {
    (0..one.0.len()).step_by(4).filter(|&at| one.0[at..at + 4] != other.0[at..at + 4]).collect()
}

fn lent(base: usize, at: usize, bytes: &[u8]) {
    let now = unsafe { std::slice::from_raw_parts((base + at) as *const u8, bytes.len()) }.to_vec();
    unsafe { coroq_loader::patch(base + at, &now, bytes) }.expect("memory of this test alone");
}

struct Placed(usize);

impl Placed {
    fn on(base: usize) -> Placed {
        unsafe { place(base) }.expect("the title as it was read");
        Placed(base)
    }
}

impl Drop for Placed {
    fn drop(&mut self) {
        CALLS.into_iter().for_each(|Call { at, bytes, .. }| lent(self.0, at, &bytes));
    }
}

fn what_the_title_calls_is_lent(base: usize) {
    lent(base, TANGENT, &(tangent as *const () as usize).to_le_bytes());
    lent(base, COPIES, &(copies as *const () as usize).to_le_bytes());
    title_image::assert_holds(NEXT_IS_KEPT_FOR_A_THREAD.0, &NEXT_IS_KEPT_FOR_A_THREAD.1);
    lent(base, NEXT_IS_KEPT_FOR_A_THREAD.0, &[0xC3]);
    title_image::assert_holds(DRAWS_FOR_A_THREAD.0, &DRAWS_FOR_A_THREAD.1);
    lent(base, DRAWS_FOR_A_THREAD.0, &[0xEB, 0x7B]);
}

#[test]
fn the_titles_own_planes_turn_by_the_margin_on_each_side() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    let lend = |at: usize, bytes: &[u8]| lent(base, at, bytes);
    what_the_title_calls_is_lent(base);

    let camera = Camera::turned();
    let phase = camera.phase();
    let field: unsafe extern "system" fn(usize, usize) = unsafe { std::mem::transmute(base + FIELD_OF_A_PHASE) };
    let planes = |of_the_main_view: bool, picture: u32, by: [f32; 4]| {
        let [left, right, up, down] = by;
        set(left, right, up, down);
        lend(PICTURES, &picture.to_le_bytes());
        let mut block = Memory::empty();
        OF_THE_MAIN_VIEW.set(of_the_main_view);
        unsafe { field(phase.at(), block.at()) };
        OF_THE_MAIN_VIEW.set(false);
        block.0[LEFT_BY_OTHERS_ON_THE_STACK].fill(0);
        block
    };
    let own = planes(true, 1, [0.0; 4]);
    let _placed = Placed::on(base);

    let center = camera.sees_at(0.0, 0.0);
    let height = LENS.opening / 2.0;
    let width = (height.to_radians().tan() * LENS.shape).atan().to_degrees();
    let turned_by = |block: &Memory, by: [f32; 4]| {
        let [left, right, up, down] = by;
        let sides = [(-1.0, 0.0, width + left), (1.0, 0.0, width + right), (0.0, 1.0, height + up), (0.0, -1.0, height + down)];
        sides.into_iter().all(|(across, above, edge)| {
            let sees = |degrees: f32| holds(block, camera.sees_at(across * degrees, above * degrees), center);
            sees(edge - 0.01) && !sees(edge + 0.01)
        })
    };
    assert!(turned_by(&own, [0.0; 4]));
    for (picture, by) in [(2, [1.0, 2.0, 3.0, 4.0]), (3, [4.0; 4]), (4, [8.0; 4]), (5, [0.0, 0.0, 0.0, 8.0])] {
        let wider = planes(true, picture, by);
        assert!(turned_by(&wider, by), "{by:?}");
        assert_eq!(differ(&planes(false, picture, by), &own), [0usize; 0], "another view than the main one, to the bit");
    }
    assert_eq!(differ(&planes(true, 6, [0.0; 4]), &own), [0usize; 0], "without a margin, to the bit");

    let door_of: unsafe extern "system" fn(*const Part, usize, usize, usize) =
        unsafe { std::mem::transmute(base + PLANES_OF_A_DOOR) };
    let through_a_door = |rooms: bool, picture: u32, door: Part| {
        set(8.0, 0.0, 0.0, 0.0);
        ROOMS_ASKED.store(rooms, Relaxed);
        lend(PICTURES, &picture.to_le_bytes());
        let (view, block, part) = (camera.phase(), Memory::empty(), Box::new([door; 2]));
        OF_THE_MAIN_VIEW.set(true);
        unsafe { compute_rooms(view.at() + IN_A_PHASE, 0.0, 0.0) };
        OF_THE_MAIN_VIEW.set(false);
        ROOMS_ASKED.store(false, Relaxed);
        let (part, view) = ((part.as_ptr() as usize + 15) & !15, view.at() + IN_A_PHASE);
        unsafe { door_of(part as *const Part, view + 0x80, view + 0x40, block.at()) };
        block
    };
    let as_wide = |degrees: f32| {
        let [left, right, ..] = wider([8.0, 0.0, 0.0, 0.0]).edges();
        (2.0 * (f64::from(degrees).to_radians().tan() + left) / (left + right) - 1.0) as f32
    };
    let door = [as_wide(-width - 5.0), -0.5, as_wide(-width - 1.0), 0.5];
    let (middle, beyond_it) = (camera.sees_at(-width - 3.0, 0.0), camera.sees_at(-width - 6.0, 0.0));
    let sees = |block: &Memory, point: Vector| holds(block, point, middle);
    let room = through_a_door(true, 7, door);
    assert!(sees(&room, camera.sees_at(-width - 4.9, 0.0)) && sees(&room, camera.sees_at(-width - 1.1, 0.0)));
    assert!(!sees(&room, beyond_it) && !sees(&room, camera.sees_at(-width - 0.9, 0.0)), "the room behind a door beyond the edge");
    let before = through_a_door(false, 8, door);
    let in_its_own = (0.5 * (door[0] + door[2]) * width.to_radians().tan()).atan().to_degrees();
    assert!(!holds(&before, middle, camera.sees_at(in_its_own, 0.0)), "as before, the same door leads elsewhere");

    LISTS[1].store(true, Relaxed);
    let view = phase.at() + IN_A_PHASE;
    let drawn_with = |lens: Lens| {
        unsafe { lens.put(view) };
        unsafe { compute(view, 0.375, -0.25) };
        phase.0
    };
    let of_the_view = || {
        let (block, original): (_, Planes) = (Memory::empty(), unsafe { std::mem::transmute(base + PLANES) });
        unsafe { original(block.at(), view, 1) };
        block.0
    };
    let of_the_lights = |picture: u32, by: f32| {
        set(by, by, by, by);
        lend(PICTURES, &picture.to_le_bytes());
        let block = Memory::empty();
        unsafe { planes_of_the_lights(block.at(), view, 1) };
        block.0
    };
    let own = drawn_with(LENS);
    let (without, four) = (of_the_lights(9, 0.0), of_the_lights(10, 4.0));
    assert!(without == of_the_view() && four != without);
    assert!(phase.0 == own, "what the title draws with");
    drawn_with(wider([4.0; 4]));
    assert!(four == of_the_view(), "the planes of a view that is wider by itself, to the bit");
}

const MATRIX_OF_THE_MASKS: usize = 0xB2_81F0;
const IS_HIDDEN: usize = 0x1_3CE0;
const LAST_LOOKED_THROUGH: usize = 0x752_8E90;

struct Fits;

impl Fits {
    fn on() -> Fits {
        MASKS_ASKED.store(true, Relaxed);
        Fits
    }
}

impl Drop for Fits {
    fn drop(&mut self) {
        MASKS_ASKED.store(false, Relaxed);
        *held(&MASKS) = None;
    }
}

#[test]
fn what_hides_objects_reaches_every_edge_of_the_picture_and_its_margin_whichever_way_it_turns() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    let lend = |at: usize, bytes: &[u8]| lent(base, at, bytes);
    what_the_title_calls_is_lent(base);
    let matrix: unsafe extern "system" fn(usize, usize, u8) -> usize = unsafe { std::mem::transmute(base + MATRIX_OF_THE_MASKS) };
    let is_hidden: unsafe extern "system" fn(*const Point, *const Point, *const Point, usize) -> u8 =
        unsafe { std::mem::transmute(base + IS_HIDDEN) };
    let _placed = Placed::on(base);
    let _fits = Fits::on();

    let camera = Camera::turned();
    let clear = vec![[0.0f32; 4]; 0x1000];
    let nothing_hides = (clear.as_ptr() as usize + 63) & !63;
    let mut picture = 10_000u32;
    let mut looks_through = |by: [f32; 4]| {
        let [left, right, up, down] = by;
        set(left, right, up, down);
        picture += 1;
        lend(PICTURES, &picture.to_le_bytes());
        let (view, looked) = (camera.phase(), Memory::empty());
        unsafe { compute_hidden(view.at() + IN_A_PHASE, 0.0, 0.0) };
        unsafe { matrix(looked.at(), view.at() + IN_A_PHASE, 1) };
        let empty = [64.0f32, 36.0, 0.0, 0.0].map(f32::to_le_bytes).concat();
        for (at, bytes) in [(0, &looked.0[..0x40]), (0xC0, &looked.0[0x6C..0x70]), (0xC8, &looked.0[0x70..0x74]), (0x80, &empty)] {
            lend(LAST_LOOKED_THROUGH + at, bytes);
        }
        lend(LAST_LOOKED_THROUGH + 0xA0, &[0; 16]);
        looked
    };
    let sees = |across: f32, above: f32| {
        let point = camera.sees_at(across, above);
        let [low, high] = [-0.05, 0.05].map(|by| Aligned([point[0] + by, point[1] + by, point[2] + by, 0.0]));
        let eye = Aligned([camera.at[0], camera.at[1], camera.at[2], 0.0]);
        unsafe { is_hidden(&raw const low.0, &raw const high.0, &raw const eye.0, nothing_hides) == 0 }
    };
    let height = LENS.opening / 2.0;
    let width = (height.to_radians().tan() * LENS.shape).atan().to_degrees();
    let wrong = |[left, right, up, down]: [f32; 4]| {
        let sides = [(-1.0, 0.0, width + left), (1.0, 0.0, width + right), (0.0, 1.0, height + up), (0.0, -1.0, height + down)];
        let sides = sides.into_iter().filter(|&(across, above, edge)| {
            let at = |degrees: f32| sees(across * degrees, above * degrees);
            !at(edge - 0.3) || at(edge + 0.5)
        });
        let corners = [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)];
        let corners = corners.into_iter().filter(|(across, above)| !sees(across * (width - 0.3), above * (height - 0.3)));
        sides.count() + corners.count()
    };
    const EACH: [f32; 5] = [0.0, 2.0, 6.5, 12.0, 40.0];
    let mut checked = 0;
    for by in (0..EACH.len().pow(4)).map(|k| [1, 5, 25, 125].map(|step| EACH[k / step % EACH.len()])) {
        let looked = looks_through(by);
        assert_eq!(wrong(by), 0, "{by:?}");
        let Some(masks) = *held(&MASKS) else {
            assert_eq!(by, [0.0; 4]);
            continue;
        };
        for (across, above) in [(0.0, 0.0), (-30.0, 12.0), (25.0, -20.0)] {
            let [x, y, z] = camera.sees_at(across, above);
            let column = |k: usize| dot([0x00, 0x10, 0x20].map(|row| looked.number(row + 4 * k)), [x, y, z]) + looked.number(0x30 + 4 * k);
            let [a, b, w] = [0, 1, 3].map(column);
            let at = masks.finds_at([across, above].map(|degrees| f64::from(degrees).to_radians().tan()));
            let off = at.into_iter().zip([a, b]).map(|(at, found)| (at - f64::from(2.0 * found / w)).abs()).fold(0.0, f64::max);
            assert!(off < 0.02, "{by:?}: {off} cells away from where the title puts it");
        }
        checked += 1;
    }
    assert_eq!(checked, EACH.len().pow(4) - 1);

    let looked = looks_through([2.0, 12.0, 2.0, 2.0]);
    let masks = held(&MASKS).expect("a wider view");
    let [by_the_span, near, far] = [0x6C, 0x70, 0x74].map(|at| f64::from(looked.number(at)));
    for metres in [0.5, 28.5, 900.0] {
        let beyond = near - f64::from(masks.hides_from(metres - near)) * near * far * by_the_span;
        let (depth, as_drawn) = (beyond / (beyond - far), near * (far - metres) / ((far - near) * metres));
        assert!((depth / as_drawn - 1.0).abs() < 1e-3, "{metres} m: the card reads {depth} for {as_drawn}");
    }

    MASKS_ASKED.store(false, Relaxed);
    for by in [[21.0, 2.0, 2.0, 2.0], [2.0, 12.0, 2.0, 2.0], [2.0, 2.0, 2.0, 12.0]] {
        looks_through(by);
        assert!(wrong(by) > 0, "the title counts what is wider on one side twice: {by:?}");
    }
}

#[test]
fn the_card_is_given_what_hides_objects_as_the_picture_has_it() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    let _fits = Fits::on();
    let [hidden]: [Compute; 1] = [unsafe { std::mem::transmute::<usize, Compute>(base + HIDDEN.at - 4) }];
    let gives_back: GiveBack = unsafe { std::mem::transmute(base + MASKS_FOR_THE_CARD.at - 4) };
    let image = (base + MASKS_COPIED) as *mut masks::Image;
    let given = |number: u32, by: f32| {
        write(base + PICTURES, &number.to_le_bytes());
        set(by, 2.0 * by, by, by);
        let mut view = Camera::turned().phase();
        view.put(IN_A_PHASE + SHAKEN[0], &[0.25, -0.5]);
        unsafe { hidden(view.at() + IN_A_PHASE, 0.25, -0.5) };
        let lens = unsafe { Lens::of(view.at() + IN_A_PHASE) }.expect("a perspective");
        let shaken = SHAKEN.map(|at| view.number(IN_A_PHASE + at));
        unsafe { (*image).iter_mut().for_each(|row| row.fill(0.125)) };
        let mut texture = vec![0.125f32; 128 * masks::DOWN];
        let lent = Lent { at: texture.as_mut_ptr(), pitch: 512 };
        assert_eq!(unsafe { gives_back(&raw const lent) }, texture.as_ptr() as usize, "the title's own call is made");
        assert!(unsafe { (*image).iter().flatten().eq(texture.iter()) }, "its smaller copies are made of the same");
        (lens, shaken, texture)
    };
    let (lens, shaken, texture) = given(9_200, 0.0);
    assert_eq!((lens, shaken), (LENS, [0.25, -0.5]));
    assert!(texture.iter().all(|cell| *cell == 0.125), "without a margin, as the title found it");
    let (lens, shaken, texture) = given(9_201, 4.0);
    let wide = wider([4.0, 8.0, 4.0, 4.0]);
    assert_eq!((lens, shaken), (Lens { aside: [0.0; 2], ..wide }, [0.25 + wide.aside[0], -0.5 + wide.aside[1]]));
    assert!(texture[0] == 0.0 && texture[128 * 36 + 64] > 0.0 && texture[128 * 36 + 64] < 0.125);
    MASKS_ASKED.store(false, Relaxed);
    let (lens, shaken, texture) = given(9_202, 4.0);
    assert_eq!((lens, shaken), (wide, [0.25, -0.5]));
    assert!(texture.iter().all(|cell| *cell == 0.125), "as before");
}

const ARM: [f64; 3] = [0.45, 0.2, 2.7];
const AWAY: [f32; 4] = [12.0, 2.0, 3.0, 2.0];
const TO_THE_WORLD: usize = 0x55C_A220;

type Unprojected = unsafe extern "system" fn(usize, f32, f32, *mut Point, *mut Point);

struct Stood {
    at: [f64; 3],
    axes: [[f64; 3]; 3],
}

impl Stood {
    fn at(camera: &Camera) -> Stood {
        let axes = [camera.right, camera.up, camera.back].map(|axis| axis.map(f64::from));
        Stood { at: camera.at.map(f64::from), axes }
    }

    fn round(&self) -> Vec<[f64; 3]> {
        let [left, right, up, down] = AWAY.map(|degrees| f64::from(degrees).to_radians());
        let turns =
            [-right, 0.0, 0.5 * left, left].into_iter().flat_map(|heading| [-down, 0.0, up].map(|pitch| (heading, pitch)));
        let held = held_by(ARM, &self.axes);
        let goes = |(heading, pitch)| held_by(ARM, &turned(&self.axes, heading, pitch));
        turns.map(goes).map(|there| std::array::from_fn(|k| self.at[k] + there[k] - held[k])).collect()
    }

    fn sees(&self, from: [f64; 3], point: [f64; 3]) -> bool {
        let to = std::array::from_fn(|k| point[k] - from[k]);
        let [x, y, z] = self.axes.map(|axis| turning::dot(axis, to));
        let [left, right, up, down] = wider(AWAY).edges().map(|edge| -0.999 * edge * z);
        z < -0.11 && (-left..=right).contains(&x) && (-down..=up).contains(&y)
    }

    fn in_sight(&self) -> Vec<[f64; 3]> {
        let [left, right, up, down] = wider(AWAY).edges();
        let steps = || (0..=6).map(|k| f64::from(k) / 6.0);
        let ways = steps().flat_map(|x| steps().map(move |y| [x * (left + right) - left, y * (up + down) - down]));
        let ways: Vec<_> = ways.map(|way| way.map(|along| 0.998 * along)).collect();
        let far = |from: [f64; 3], [x, y]: [f64; 2]| {
            let to = held_by([x, y, -1.0], &self.axes);
            [0.3, 1.0, 2.5, 8.0, 60.0, 900.0].map(|away| std::array::from_fn(|k| from[k] + away * to[k]))
        };
        let from = self.round();
        from.iter().flat_map(|from| ways.iter().flat_map(|way| far(*from, *way))).collect()
    }

    fn a_door(&self, ahead: f64, aside: f64) -> [[f64; 3]; 4] {
        let (sin, cos) = 0.5f64.sin_cos();
        [[-0.6, -1.1], [0.6, -1.1], [0.6, 1.1], [-0.6, 1.1]].map(|[across, above]| {
            let to = held_by([aside + across * cos, above, across * sin - ahead], &self.axes);
            std::array::from_fn(|k| self.at[k] + to[k])
        })
    }

    fn through_the_middle_of(&self, door: [[f64; 3]; 4]) -> [f64; 3] {
        let seen = door.map(|corner| {
            let to = std::array::from_fn(|k| corner[k] - self.at[k]);
            let [x, y, z] = self.axes.map(|axis| turning::dot(axis, to));
            let [left, right, up, down] = wider(AWAY).edges();
            [(-x / z).clamp(-left, right), (-y / z).clamp(-down, up)]
        });
        let middle = |k: usize| {
            let along = seen.map(|at| at[k]);
            0.5 * (along.into_iter().fold(f64::MAX, f64::min) + along.into_iter().fold(f64::MIN, f64::max))
        };
        let to = held_by([middle(0), middle(1), -1.0], &self.axes);
        std::array::from_fn(|k| self.at[k] + 50.0 * to[k])
    }

    fn behind(&self, door: [[f64; 3]; 4]) -> Vec<[f64; 3]> {
        let steps = || (0..=8).map(|k| f64::from(k) / 8.0);
        let through =
            |x: f64, y: f64| std::array::from_fn(|k| door[0][k] + x * (door[1][k] - door[0][k]) + y * (door[3][k] - door[0][k]));
        let of_the_door: Vec<[f64; 3]> = steps().flat_map(|x| steps().map(move |y| through(x, y))).collect();
        let mut behind = Vec::new();
        for from in self.round() {
            for point in of_the_door.iter().filter(|point| self.sees(from, **point)) {
                behind.extend([1.0, 1.3, 4.0, 60.0].map(|away| std::array::from_fn(|k| from[k] + away * (point[k] - from[k]))));
            }
        }
        behind
    }
}

fn left_out(planes: &Memory, points: &[[f64; 3]], among: [f64; 3]) -> usize {
    let along = |plane: usize, point: &[f64; 3]| {
        let row = |k: usize| f64::from(planes.number(0x10 * k + 4 * plane));
        (0..3).map(|k| row(k) * point[k]).sum::<f64>() + row(3)
    };
    let beyond = |plane: usize, point: &[f64; 3]| along(plane, &among).signum() * along(plane, point) < -0.003;
    points.iter().filter(|point| (0..4).any(|plane| beyond(plane, point))).count()
}

fn in_the_titles_own(points: [[f64; 3]; 4]) -> Aligned<[Point; 4]> {
    Aligned(points.map(|[x, y, z]| [x as f32, y as f32, z as f32, 1.0]))
}

#[test]
fn the_title_finds_what_is_seen_from_wherever_the_eye_may_stand() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    what_the_title_calls_is_lent(base);
    let _placed = Placed::on(base);
    let _goes = GoesRound::on(ARM);
    let [left, right, up, down] = AWAY;
    set(left, right, up, down);
    LISTS.iter().for_each(|list| list.store(true, Relaxed));
    ROOMS_ASKED.store(true, Relaxed);
    let camera = Camera::turned();
    let (stood, view_of) = (Stood::at(&camera), |phase: &Memory| phase.at() + IN_A_PHASE);
    let in_sight = stood.in_sight();
    let begins = |number: u32, goes: bool| {
        *held(&ARM_KNOWN) = goes.then_some(ARM);
        lent(base, PICTURES, &number.to_le_bytes());
        camera.phase()
    };
    let main = |compute: &dyn Fn()| {
        OF_THE_MAIN_VIEW.set(true);
        compute();
        OF_THE_MAIN_VIEW.set(false);
    };
    let planes_of = |view: usize| {
        let (block, original): (_, Planes) = (Memory::empty(), unsafe { std::mem::transmute(base + PLANES) });
        unsafe { original(block.at(), view, 1) };
        block
    };
    let field = |number: u32, goes: bool| {
        let (phase, block) = (begins(number, goes), Memory::empty());
        let field: unsafe extern "system" fn(usize, usize) = unsafe { std::mem::transmute(base + FIELD_OF_A_PHASE) };
        main(&|| unsafe { field(phase.at(), block.at()) });
        block
    };
    let list = |number: u32, goes: bool| {
        let phase = begins(number, goes);
        unsafe { compute_list::<0>(view_of(&phase), 0.0, 0.0) };
        planes_of(view_of(&phase))
    };
    let lights = |number: u32, goes: bool| {
        let (phase, block) = (begins(number, goes), Memory::empty());
        unsafe { compute(view_of(&phase), 0.0, 0.0) };
        unsafe { planes_of_the_lights(block.at(), view_of(&phase), 1) };
        block
    };
    let ahead = held_by([0.0, 0.0, -50.0], &stood.axes);
    let middle = std::array::from_fn(|k| stood.at[k] + ahead[k]);
    let found = [field(1000, true), list(1001, true), lights(1002, true)].map(|planes| left_out(&planes, &in_sight, middle));
    let missed = [field(1003, false), list(1004, false), lights(1005, false)].map(|planes| left_out(&planes, &in_sight, middle));
    assert_eq!(found, [0; 3]);
    assert!(missed.into_iter().all(|missed| missed > 50), "{missed:?} of {}", in_sight.len());

    let volume = |number: u32, goes: bool| {
        let phase = begins(number, goes);
        let view = view_of(&phase);
        main(&|| unsafe { compute_volume(view, 0.0, 0.0) });
        let number = |at: usize| unsafe { ((view + at) as *const f32).read() };
        let (wide, high) = (3840.0, 2160.0);
        let to_its_points =
            [[0.5 * wide, 0.0, 0.0, 0.0], [0.0, -0.5 * high, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.5 * wide, 0.5 * high, 0.0, 1.0]];
        unsafe { ((view + 0x200) as *mut [Point; 4]).write(to_its_points) };
        let to_the_world: Unprojected = unsafe { std::mem::transmute(base + TO_THE_WORLD) };
        let corners = [(0.0, 0.0), (wide, 0.0), (wide, high), (0.0, high)].map(|(x, y)| {
            let mut ends = [Aligned([0.0f32; 4]), Aligned([0.0f32; 4])];
            let [near, far] = &mut ends;
            unsafe { to_the_world(view, x, y, &raw mut near.0, &raw mut far.0) };
            let [x, y, z, _] = ends[1].0.map(f64::from);
            assert!((x + y + z).is_finite());
            [x, y, z]
        });
        let top: [f64; 3] = std::array::from_fn(|k| f64::from(number(PLACE + 4 * k)));
        let from_the_top = |point: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| point[k] - top[k]) };
        let middle = held_by([0.0, 0.0, -1.0], &stood.axes);
        let beyond = |point: &[f64; 3]| {
            (0..4).any(|side| {
                let out = turning::cross(from_the_top(corners[side]), from_the_top(corners[(side + 1) % 4]));
                let along = turning::dot(out, middle).signum() * turning::dot(out, from_the_top(*point));
                along / turning::dot(out, out).sqrt() < -0.01
            })
        };
        in_sight.iter().filter(|point| beyond(point)).count()
    };
    assert_eq!(volume(1006, true), 0, "of {}", in_sight.len());
    let missed = volume(1007, false);
    assert!(missed > 50, "{missed} of {}", in_sight.len());

    let seen_through = |number: u32, goes: bool, door: [[f64; 3]; 4]| {
        let phase = begins(number, goes);
        let view = view_of(&phase);
        main(&|| unsafe { compute_rooms(view, 0.0, 0.0) });
        *held(&ROOMS_SEEN) = *held(&ROOMS_PREPARED);
        DOORS_FROM.set(rooms_seen().and_then(|seen| seen.eye()));
        assert_eq!(DOORS_FROM.get().is_some(), goes);
        let row = |at: usize| unsafe { ((view + at) as *const [[f32; 4]; 4]).read_unaligned() };
        let (to_the_camera, to_the_screen) = (row(0x40), row(0x80));
        let product = Aligned(
            to_the_camera
                .map(|row| -> Point { std::array::from_fn(|k| (0..4).map(|along| row[along] * to_the_screen[along][k]).sum()) }),
        );
        let (mut part, corners) = (Aligned(rooms::NOTHING), in_the_titles_own(door));
        let product = &raw const product as usize;
        unsafe { project_a_door(&raw mut part.0, &raw const corners.0, product) };
        let (room, outside, plants) = (Memory::empty(), Memory::empty(), Memory::empty());
        unsafe { planes_of_a_room(&raw const part as usize, view + 0x80, view + 0x40, room.at()) };
        unsafe { planes_of_the_outside(&raw const part as usize, product, outside.at()) };
        LIST_FROM.set(DOORS_FROM.take());
        unsafe { planes_of_a_list_outside(&raw const part as usize, product, plants.at()) };
        assert_eq!(LIST_FROM.get(), None);
        (part.0, [room, outside, plants])
    };
    let doors = [(1.2, 0.0), (2.0, 0.4), (5.0, -1.5), (2.5, -2.6), (3.0, 2.2)];
    for (number, (ahead, aside)) in (1010..).step_by(2).zip(doors) {
        let door = stood.a_door(ahead, aside);
        let behind = stood.behind(door);
        let among = stood.through_the_middle_of(door);
        let (part, found) = seen_through(number, true, door);
        let (own, missed) = seen_through(number + 1, false, door);
        let [found, missed] = [found, missed].map(|planes| planes.map(|planes| left_out(&planes, &behind, among)));
        assert_eq!(found, [0; 3], "{ahead} {aside}: {part:?} for {own:?}, of {}", behind.len());
        assert!(
            missed.into_iter().all(|missed| missed > 0) && behind.len() > 200,
            "{ahead} {aside}: {missed:?} of {}",
            behind.len()
        );
        assert!(part != [-1.0, -1.0, 1.0, 1.0] && part[0] <= own[0] && part[3] >= own[3], "{part:?} for {own:?}");
    }
    let (doorway, _) = seen_through(1030, true, stood.a_door(0.1, 0.0));
    assert_eq!(doorway, [-1.0, -1.0, 1.0, 1.0], "its eye may be on the other side by then");
    let another = Camera { at: camera.at, right: camera.up, up: camera.right, back: camera.back }.phase();
    let planes = |eye: bool| {
        let (seen, part, block) = (*held(&ROOMS_SEEN), Aligned([-0.2f32, -0.3, 0.4, 0.5]), Memory::empty());
        *held(&ROOMS_SEEN) = seen.filter(|_| eye);
        unsafe { planes_of_a_room(&raw const part as usize, view_of(&another) + 0x80, view_of(&another) + 0x40, block.at()) };
        *held(&ROOMS_SEEN) = seen;
        block.0[..0x80].to_vec()
    };
    assert!(rooms_seen().is_some_and(|seen| seen.eye().is_some()) && planes(true) == planes(false), "the rooms of another view");
}

#[test]
fn a_door_is_seen_from_every_place_at_once_as_the_title_sees_it_from_each() {
    const DOORS: usize = 40_000;
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    what_the_title_calls_is_lent(base);
    let project: Door = unsafe { std::mem::transmute(base + DOOR_PROJECTED) };
    let camera = Camera::turned();
    let (stood, phase) = (Stood::at(&camera), camera.phase());
    let lens = unsafe { Lens::of(phase.at() + IN_A_PHASE) }.expect("a view that is known");
    let stands = unsafe { Stands::of(phase.at() + IN_A_PHASE) };
    let margins = Margins::of(AWAY[0], AWAY[1], AWAY[2], AWAY[3]);
    let eye = stands.reaches(None, ARM, lens, margins).expect("a margin");
    let [left, right, up, down] = wider(AWAY).edges();
    let across = |axis: usize, k: usize| stood.axes[axis][k];
    let row = |k: usize| {
        let ahead = -across(2, k);
        [2.0 / (left + right) * across(0, k), 2.0 / (up + down) * across(1, k), 1.000_01 * ahead, ahead]
    };
    let to_the_eye: [[f64; 4]; 3] = std::array::from_fn(row);
    let away = |k: usize| -(0..3).map(|along| stood.at[along] * to_the_eye[along][k]).sum::<f64>();
    let last = [away(0), away(1), away(2) - 0.1, away(3)];
    let [first, second, third] = to_the_eye;
    let rows = Aligned([first, second, third, last].map(|row| row.map(|one| one as f32)));
    let product = &raw const rows as usize;
    let from = |corners: [Point; 4]| {
        let (mut part, corners) = (Aligned(rooms::NOTHING), Aligned(corners));
        unsafe { project(&raw mut part.0, &raw const corners.0, product) };
        part.0
    };

    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |low: f64, high: f64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        low + (high - low) * (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let (mut at_once, mut left_to_the_title, mut seen) = (0, 0, 0);
    for number in 0..DOORS {
        let ahead = if number % 4 == 0 { next(-3.0, 4.0) } else { next(2.0, 60.0) };
        let (aside, above) = (next(-1.2, 1.2) * ahead.abs(), next(-0.8, 0.8) * ahead.abs());
        let (wide, high, (sin, cos)) = (next(0.2, 2.0), next(0.3, 1.6), next(-3.1, 3.1).sin_cos());
        let door = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[x, y]| {
            let to = held_by([aside + x * wide * cos, above + y * high, x * wide * sin - ahead], &stood.axes);
            std::array::from_fn(|k| stood.at[k] + to[k])
        });
        let corners = in_the_titles_own(door).0;
        let found = unsafe { eight::seen_from(&corners, eye.by_eight(), &rows.0) };
        let each = eye.places().map(|[a, b, c]| from(corners.map(|[x, y, z, w]| [x - a, y - b, z - c, w])));
        let around = |[a, b, c, d]: Part, [left, down, right, up]: Part| [a.min(left), b.min(down), c.max(right), d.max(up)];
        let whole = (0..8).filter(|place| found.cut >> place & 1 == 0).map(|place| each[place]);
        let whole = whole.filter(|part| !rooms::is_nothing(*part)).reduce(around);
        assert_eq!(found.part, whole, "{corners:?} {found:?} {each:?}");

        let own = from(corners);
        let shown = rooms::seen_from_each_place(own, corners, &eye, &rows.0, from);
        let slowly = [own].into_iter().chain(each).filter(|part| !rooms::is_nothing(*part)).reduce(around).unwrap_or(own);
        let slowly = if eye.may_stand_in(corners) { [-1.0, -1.0, 1.0, 1.0] } else { slowly };
        assert_eq!(shown, slowly, "{corners:?}");
        at_once += usize::from(found.cut == 0);
        left_to_the_title += found.cut.count_ones();
        seen += usize::from(found.part.is_some());
    }
    assert!(at_once > DOORS / 2 && left_to_the_title > 1000 && seen > DOORS / 5, "{at_once} {left_to_the_title} {seen}");
}

#[test]
fn only_the_doors_of_the_main_view_are_looked_through_from_each_place() {
    static BASE: AtomicUsize = AtomicUsize::new(0);
    static SIDES: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    extern "system" fn asks_which_side(work: usize) -> usize {
        let side: Side = unsafe { std::mem::transmute(BASE.load(Relaxed) + ITS_SIDE.at - 4) };
        let (door, near, far) = (Aligned([100.0f32; 4]), Aligned([100.02f32, 0.0, 0.0, 1.0]), Aligned([103.0f32, 0.0, 0.0, 1.0]));
        let door = &raw const door as usize;
        *held(&SIDES) = [&near, &far].map(|eye| unsafe { side(door, &raw const eye.0) }).to_vec();
        work
    }

    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    BASE.store(base, Relaxed);
    unsafe { place(base) }.expect("a title that is as it was read");
    let ours = (asks_which_side as *const () as usize).to_le_bytes();
    write(base + DOORS_PROJECTED, &[&[0x48, 0xB8][..], &ours, &[0xFF, 0xE0]].concat());
    let _goes = GoesRound::on(ARM);
    let [left, right, up, down] = AWAY;
    set(left, right, up, down);
    ROOMS_ASKED.store(true, Relaxed);
    let sides = |number: u32, goes: bool, marks: u32| {
        *held(&ARM_KNOWN) = goes.then_some(ARM);
        write(base + PICTURES, &number.to_le_bytes());
        let phase = Camera::turned().phase();
        OF_THE_MAIN_VIEW.set(true);
        unsafe { compute_rooms(phase.at() + IN_A_PHASE, 0.0, 0.0) };
        OF_THE_MAIN_VIEW.set(false);
        let mut block = Memory::empty();
        block.0[MARKS..MARKS + 4].copy_from_slice(&marks.to_le_bytes());
        let mut work = vec![0u8; BLOCK_OF_THE_DOORS + 8];
        work[BLOCK_OF_THE_DOORS..].copy_from_slice(&block.at().to_le_bytes());
        let call: Project = unsafe { std::mem::transmute(base + DOORS.at - 4) };
        unsafe { call(work.as_ptr() as usize) };
        assert_eq!(DOORS_FROM.get(), None);
        held(&SIDES).clone()
    };
    assert_eq!(sides(800, true, WITH_ITS_DOORS), [2, 1], "a door its eye may go through is on neither side");
    assert_eq!(sides(801, true, 0x200), [1, 1], "the doors of another view");
    assert_eq!(sides(802, false, WITH_ITS_DOORS), [1, 1], "what its eye goes round is not known");
    doors::may_add(Some("0"));
    assert_eq!(sides(803, true, WITH_ITS_DOORS), [1, 1], "no door is added: the title's own side");
    doors::may_add(None);
    ROOMS_ASKED.store(false, Relaxed);
}

#[test]
fn the_margin_never_makes_more_doors_than_the_title_can_count() {
    static BASE: AtomicUsize = AtomicUsize::new(0);
    static ASKED_FOR: Mutex<Vec<AskedFor>> = Mutex::new(Vec::new());
    static LET_THROUGH: Mutex<Vec<Part>> = Mutex::new(Vec::new());
    const THE_LIST_HOLDS: u32 = 350;
    const THE_TITLES: Part = [-0.1, -0.1, 0.1, 0.1];
    const AT_THE_EDGE: Part = [-0.95, -0.1, -0.6, 0.1];
    const BEYOND: Part = [-0.95, -0.1, -0.8, 0.1];
    const FROM_BEYOND_TO_THE_TITLES: Part = [-0.95, -0.1, 0.1, 0.1];
    const ELSEWHERE: Part = [0.5, 0.5, 1.0, 1.0];

    #[derive(Clone, Copy)]
    struct AskedFor {
        part: Part,
        cut_by: Part,
        is_open: bool,
    }

    #[repr(C)]
    struct Frame {
        part: Aligned<Part>,
        between: [u8; CUT_BY - size_of::<Aligned<Part>>()],
        cut_by: *const Part,
    }

    extern "system" fn projects_them(work: usize) -> usize {
        let base = BASE.load(Relaxed);
        let door: Door = unsafe { std::mem::transmute(base + A_DOOR[0].at - 4) };
        let listed = (base + DOORS_SEEN) as *mut u32;
        unsafe { listed.write(0) };
        let asked = held(&ASKED_FOR).clone();
        let through = asked.into_iter().map(|AskedFor { part, cut_by, is_open }| {
            let corners = Aligned([part; 4]);
            let mut frame = Frame { part: Aligned(rooms::NOTHING), between: [0; _], cut_by: &raw const cut_by };
            unsafe { door((&raw mut frame).cast(), &raw const corners.0, 0) };
            let there = frame.part.0;
            let [left, down, right, up] = there;
            if is_open && left.max(cut_by[0]) < right.min(cut_by[2]) && down.max(cut_by[1]) < up.min(cut_by[3]) {
                unsafe { listed.write((listed.read() + 1).min(THE_LIST_HOLDS)) };
            }
            there
        });
        *held(&LET_THROUGH) = through.collect();
        work
    }

    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    BASE.store(base, Relaxed);
    let keep_the_first_corner = [0x0F, 0x10, 0x02, 0x0F, 0x11, 0x01, 0x48, 0x89, 0xC8, 0xC3];
    write(base + DOOR_PROJECTED, &keep_the_first_corner);
    unsafe { place(base) }.expect("a title that is as it was read");
    let ours = (projects_them as *const () as usize).to_le_bytes();
    write(base + DOORS_PROJECTED, &[&[0x48, 0xB8][..], &ours, &[0xFF, 0xE0]].concat());
    set(9.0, 0.0, 0.0, 0.0);
    ROOMS_ASKED.store(true, Relaxed);
    let mut number = 900u32;
    let mut shown = |asked: &[AskedFor]| {
        *held(&ASKED_FOR) = asked.to_vec();
        number += 1;
        write(base + PICTURES, &number.to_le_bytes());
        let mut view = Memory::empty();
        put_a_view(&mut view, 0);
        OF_THE_MAIN_VIEW.set(true);
        unsafe { compute_rooms(view.at(), 0.0, 0.0) };
        OF_THE_MAIN_VIEW.set(false);
        let mut block = Memory::empty();
        block.0[MARKS..MARKS + 4].copy_from_slice(&WITH_ITS_DOORS.to_le_bytes());
        let mut work = vec![0u8; BLOCK_OF_THE_DOORS + 8];
        work[BLOCK_OF_THE_DOORS..].copy_from_slice(&block.at().to_le_bytes());
        let call: Project = unsafe { std::mem::transmute(base + DOORS.at - 4) };
        unsafe { call(work.as_ptr() as usize) };
        let through = held(&LET_THROUGH).clone();
        for (AskedFor { part, cut_by, .. }, there) in asked.iter().zip(&through) {
            let is_beyond = *part == BEYOND || *cut_by == BEYOND || *cut_by == ELSEWHERE;
            assert!(there == part || is_beyond && *there == rooms::NOTHING, "{part:?} {there:?}");
        }
        unsafe { of_the_title::<u32>(DOORS_SEEN) }
    };
    let open = |part: Part| AskedFor { part, cut_by: rooms::ALL, is_open: true };
    doors::may_add(None);
    let cut_or_closed = [AskedFor { cut_by: ELSEWHERE, ..open(BEYOND) }, AskedFor { is_open: false, ..open(BEYOND) }].repeat(150);
    let asked = [cut_or_closed, vec![open(BEYOND); 100]].concat();
    assert_eq!(shown(&asked), 64, "a door the title cuts or finds closed takes no place");
    let behind = AskedFor { cut_by: BEYOND, ..open(FROM_BEYOND_TO_THE_TITLES) };
    assert_eq!([shown(&[behind; 100]), shown(&[open(behind.part); 100])], [64, 100], "seen only behind a door of the margin");
    let mut in_sight = |titles: usize, beyond: usize| {
        let all = titles + beyond;
        let is_beyond = |k: usize| k * beyond / all.max(1) != (k + 1) * beyond / all.max(1);
        let edge = |k: usize| if k % 5 == 0 { AT_THE_EDGE } else { THE_TITLES };
        let asked: Vec<_> = (0..all).map(|k| open(if is_beyond(k) { BEYOND } else { edge(k) })).collect();
        assert_eq!(asked.iter().filter(|asked| asked.part == BEYOND).count(), beyond);
        shown(&asked)
    };
    assert_eq!([in_sight(20, 0), in_sight(20, 30), in_sight(0, 64)], [20, 50, 64], "few doors: all that the margin finds");
    assert_eq!([in_sight(10, 300), in_sight(0, 350)], [74, 64]);
    in_sight(200, 150);
    assert_eq!(in_sight(200, 150), 224, "the title's come first, as many as in the last picture");
    in_sight(255, 90);
    assert_eq!([in_sight(255, 90), in_sight(350, 0), in_sight(350, 0)], [255, 350, 350], "the title alone is left as it is");
    doors::may_add(Some(" 0 "));
    assert_eq!([in_sight(20, 30), in_sight(20, 30)], [20; 2]);
    let seen = *held(&ROOMS_SEEN);
    assert!(seen.is_some());
    doors::begins(seen);
    let part = [THE_TITLES, BEYOND].map(|own| doors::let_in(own, || rooms::ALL, 0, |_| rooms::ALL));
    assert_eq!(part, [rooms::ALL, rooms::NOTHING], "a door of the title is looked through from each place all the same");
    doors::ends(0);
    doors::may_add(Some("all"));
    assert_eq!([in_sight(200, 150), in_sight(200, 150)], [350; 2], "as before: past what the title can count");
    let line = doors::since_the_last_line().to_string();
    assert!(line.contains(" on average, 350 at the most, "), "{line}");
    doors::may_add(None);
    ROOMS_ASKED.store(false, Relaxed);
    *held(&ROOMS_SEEN) = None;
}

#[test]
fn nothing_is_wider_while_the_world_is_hidden() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let base = a_title();
    unsafe { place(base) }.expect("a title that is as it was read");
    let hidden: Compute = unsafe { std::mem::transmute(base + HIDDEN.at - 4) };
    let seen = |number: u32, curtain: bool| {
        CURTAIN.store(curtain, Relaxed);
        write(base + PICTURES, &number.to_le_bytes());
        let mut view = Memory::empty();
        put_a_view(&mut view, 0);
        unsafe { hidden(view.at(), 0.0, 0.0) };
        CURTAIN.store(false, Relaxed);
        unsafe { Lens::of(view.at()) }.expect("a perspective")
    };
    set(4.0, 4.0, 4.0, 4.0);
    assert_eq!([seen(1000, true), seen(1001, false)], [LENS, wider([4.0; 4])]);
}

#[test]
fn its_eye_is_followed_as_asked() {
    assert_eq!([None, Some(""), Some("auto")].map(the_eye_asked), [Eye::GoesWithTheMouse; 3]);
    assert_eq!([Some(" 1 "), Some("On")].map(the_eye_asked), [Eye::Goes; 2]);
    assert_eq!([Some("0"), Some("off")].map(the_eye_asked), [Eye::Stays; 2]);
}

struct Card {
    base: usize,
    number: u32,
}

impl Card {
    fn of(base: usize) -> Card {
        extern "system" fn gives(view: usize, given: usize, _: u32) -> usize {
            let nothing = Aligned([0.0f32; 8]);
            let nothing = &raw const nothing as usize;
            let to = given + COPY;
            unsafe { card::copy_the_planes(to, view + SEEN, view + 0x40, view + 0x80, view + PLACE, nothing, nothing) };
            to
        }
        let ours = (gives as *const () as usize).to_le_bytes();
        lent(base, card::GIVEN_TO_THE_CARD.to, &[&[0x48, 0xB8][..], &ours, &[0xFF, 0xE0]].concat());
        CARD_ASKED.store(true, Relaxed);
        Card { base, number: 20_000 }
    }

    fn begins(&mut self, camera: &Camera) {
        self.number += 1;
        lent(self.base, PICTURES, &self.number.to_le_bytes());
        let phase = camera.phase();
        unsafe { of_the_picture(self.number, phase.at() + IN_A_PHASE) };
    }

    fn sorts(&self, camera: &Camera, main: bool) -> Box<Memory> {
        let phase = camera.phase();
        let view = phase.at() + IN_A_PHASE;
        unsafe { compute(view, 0.0, 0.0) };
        lent(self.base, MAIN_VIEW, &(if main { phase.at() } else { 0 }).to_le_bytes());
        let before = phase.0[..COPY].to_vec();
        assert_eq!(unsafe { card::give(view, phase.at(), 35) }, phase.at() + COPY);
        assert!(phase.0[..COPY] == before, "what the title draws with");
        phase
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        CARD_ASKED.store(false, Relaxed);
        lent(self.base, MAIN_VIEW, &0usize.to_le_bytes());
    }
}

fn kept_by_the_card(sorted: &Memory, center: Vector, radius: f32) -> bool {
    let planes = u32::from_le_bytes(sorted.0[COPY + 4..COPY + 8].try_into().expect("four bytes"));
    assert_eq!(planes, 6);
    (0..planes as usize).all(|plane| {
        let at = COPY + card::PLANES_GIVEN + 0x10 * plane;
        dot([0, 4, 8].map(|k| sorted.number(at + k)), center) + sorted.number(at + 12) >= -radius
    })
}

#[test]
fn the_card_sorts_objects_by_every_edge_that_the_margin_moves() {
    const EACH: [f32; 5] = [0.0, 2.0, 6.5, 12.0, 40.0];
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    what_the_title_calls_is_lent(base);
    let _placed = Placed::on(base);
    let mut card = Card::of(base);
    let camera = Camera::turned();
    let given = |sorted: &Memory| sorted.0[COPY..COPY + 0x400].to_vec();
    card::since_the_last_line();
    set(0.0, 0.0, 0.0, 0.0);
    card.begins(&camera);
    let own = given(&card.sorts(&camera, true));
    let height = LENS.opening / 2.0;
    let width = (height.to_radians().tan() * LENS.shape).atan().to_degrees();
    for by in (0..EACH.len().pow(4)).map(|k| [1, 5, 25, 125].map(|step| EACH[k / step % EACH.len()])) {
        let [left, right, up, down] = by;
        set(left, right, up, down);
        card.begins(&camera);
        let sorted = card.sorts(&camera, true);
        let sides = [(-1.0, 0.0, width + left), (1.0, 0.0, width + right), (0.0, 1.0, height + up), (0.0, -1.0, height + down)];
        for (across, above, edge) in sides {
            let kept = |degrees: f32| kept_by_the_card(&sorted, camera.sees_at(across * degrees, above * degrees), 0.0);
            assert!(kept(edge - 0.02) && !kept(edge + 0.02), "{by:?} {across} {above}");
        }
        for (across, above) in [(-width - left, height + up), (width + right, height + up), (-width - left, -height - down)] {
            assert!(kept_by_the_card(&sorted, camera.sees_at(0.999 * across, 0.999 * above), 0.0), "{by:?} {across} {above}");
        }
        assert_eq!(sorted.0[COPY + 0x48..COPY + 0x400], own[0x48..], "its ends, its place and all the rest, to the bit");
        assert_eq!(given(&card.sorts(&camera, false)), own, "the sun, the lamps and the reflections, to the bit");
    }
    let line = card::since_the_last_line()[1].to_string();
    assert!(line.starts_with("626 times, 12.08 degrees") && line.contains(" for 12.08 looked for, 0.00 short"), "{line}");

    set(21.0, 21.0, 21.0, 21.0);
    CARD_ASKED.store(false, Relaxed);
    card.begins(&camera);
    assert_eq!(given(&card.sorts(&camera, true)), own, "as before, to the bit");
    let line = card::since_the_last_line()[0].to_string();
    assert!(line.starts_with("1 times, 0.00 degrees") && line.contains(" for 21.00 looked for, 21.00 short"), "{line}");
}

#[test]
fn a_door_that_enters_an_image_in_the_middle_of_a_turn_is_not_sorted_out() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    what_the_title_calls_is_lent(base);
    let _placed = Placed::on(base);
    let mut card = Card::of(base);
    let straight = Camera { at: [12.0, -7.5, 3.0], right: [1.0, 0.0, 0.0], up: [0.0, 0.0, 1.0], back: [0.0, -1.0, 0.0] };
    let looks = |heading: f64, pitch: f64| {
        let axes = [straight.right, straight.up, straight.back].map(|axis| axis.map(f64::from));
        let [right, up, back] = turned(&axes, heading.to_radians(), pitch.to_radians()).map(|axis| axis.map(|one| one as f32));
        Camera { at: straight.at, right, up, back }
    };
    let height = LENS.opening / 2.0;
    let width = (height.to_radians().tan() * LENS.shape).atan().to_degrees();
    let mut left_out = 0;
    let mut turns = 0;
    for step in 12..=22 {
        for (across, above) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            for asked in [true, false] {
                CARD_ASKED.store(asked, Relaxed);
                *held(&ASKED) = Asked::AsItTurns(Turning::new());
                let by = f64::from(step) * if above == 0.0 { 1.0 } else { 0.6 };
                let at = |picture: f64| looks(across * by * picture, above * by * picture - 10.0 * above);
                card.begins(&at(0.0));
                card.begins(&at(1.0));
                let (now, middle) = (at(1.0), at(1.5));
                let sorted = card.sorts(&now, true);
                let ahead = card.number + 1;
                lent(base, PICTURES, &ahead.to_le_bytes());
                unsafe { of_the_picture(ahead, at(1.0).phase().at() + IN_A_PHASE) };
                let after_the_next_began = card.sorts(&now, true);
                card.number = ahead;
                for inside in [0.5, 2.0, 4.0] {
                    let (x, y) = ((width - inside) * -(across as f32), (height - inside) * above as f32);
                    let far = middle.sees_at(x, y);
                    let door = std::array::from_fn(|k| straight.at[k] + 0.1 * (far[k] - straight.at[k]));
                    let kept = [&sorted, &after_the_next_began].map(|sorted| kept_by_the_card(sorted, door, 0.2));
                    turns += usize::from(asked);
                    assert!(!asked || kept[0], "{step} degrees an image, {across} {above}, {inside} inside");
                    left_out += usize::from(!asked && !kept[0]);
                }
            }
        }
    }
    assert!(turns == 132 && left_out > 60, "the title's own edges leave out {left_out} of {turns}");
}

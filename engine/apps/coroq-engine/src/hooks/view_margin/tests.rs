// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_image::{self, with_pages, write};
use super::*;

static ONE_TITLE_AT_A_TIME: Mutex<()> = Mutex::new(());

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
    *held(&ASKED) = Asked::Of(Margins::of(left, right, up, down));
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
    let code = ours.into_iter().chain([WALK, COMPUTE, RECOMPUTE, PLANES]);
    let pages: Vec<_> = code.chain([OUTSIDE, BUILDING, MAIN_VIEW, PICTURES]).map(page).collect();
    let base = with_pages(PICTURES + 0x2000, &pages);
    for Call { at, bytes, .. } in CALLS {
        write(base + at - 4, &[0x48, 0x83, 0xEC, 0x28]);
        write(base + at, &bytes);
        write(base + at + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
    }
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
    assert_eq!(found(77, door, None), [LENS; 2], "behind a door, the title's own piece of the picture");
    assert_eq!(found(0, whole, Some("0")), [LENS; 2]);
    assert_eq!([found(0, whole, Some("plants")), found(0, whole, Some(" Lamps"))], [[four, LENS], [LENS, four]]);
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
    let still = [0.0; 4];
    assert_eq!(widened(500, 10.0), still);
    let [left, right, up, down] = widened(501, 13.0);
    assert!(left.abs() < 1e-3 && (right - 1.75).abs() < 1e-3 && (0.3..0.9).contains(&up) && (up - down).abs() < 1e-3);
    assert_eq!(widened(501, 99.0), [left, right, up, down], "every list of a picture is as wide as the first");
    let [left, right, ..] = widened(502, 12.0);
    assert!((left - 0.75).abs() < 1e-3 && right.abs() < 1e-3, "{left} {right}");
    assert_eq!([widened(503, 12.0), widened(504, 70.0)], [still; 2], "it stands, then the title cuts to another place");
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
const FIELD_OF_A_PHASE: usize = 0xD6_E1D0;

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
        phase.put(VIEW + 0x6D0, &[7000.0, 0.1]);
        phase.put(VIEW + 0x6E0, &[7000.0, 0.1, LENS.opening, LENS.shape]);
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

#[test]
fn the_titles_own_planes_turn_by_the_margin_on_each_side() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    let lend = |at: usize, bytes: &[u8]| {
        let now = unsafe { std::slice::from_raw_parts((base + at) as *const u8, bytes.len()) }.to_vec();
        unsafe { coroq_loader::patch(base + at, &now, bytes) }.expect("memory of this test alone");
    };
    lend(TANGENT, &(tangent as *const () as usize).to_le_bytes());
    lend(COPIES, &(copies as *const () as usize).to_le_bytes());
    title_image::assert_holds(NEXT_IS_KEPT_FOR_A_THREAD.0, &NEXT_IS_KEPT_FOR_A_THREAD.1);
    lend(NEXT_IS_KEPT_FOR_A_THREAD.0, &[0xC3]);

    let camera = Camera::turned();
    let phase = camera.phase();
    let field: unsafe extern "system" fn(usize, usize) = unsafe { std::mem::transmute(base + FIELD_OF_A_PHASE) };
    let planes = |of_the_main_view: bool, picture: u32, by: [f32; 4]| {
        let [left, right, up, down] = by;
        set(left, right, up, down);
        lend(PICTURES, &picture.to_le_bytes());
        let block = Memory::empty();
        OF_THE_MAIN_VIEW.set(of_the_main_view);
        unsafe { field(phase.at(), block.at()) };
        OF_THE_MAIN_VIEW.set(false);
        block
    };
    let own = planes(true, 1, [0.0; 4]);
    unsafe { place(base) }.expect("the title as it was read");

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
        assert!(planes(false, picture, by).0 == own.0, "another view than the main one, to the bit");
    }
    assert!(planes(true, 6, [0.0; 4]).0 == own.0, "without a margin, to the bit");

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
    let (without, four) = (of_the_lights(7, 0.0), of_the_lights(8, 4.0));
    assert!(without == of_the_view() && four != without);
    assert!(phase.0 == own, "what the title draws with");
    drawn_with(wider([4.0; 4]));
    assert!(four == of_the_view(), "the planes of a view that is wider by itself, to the bit");
}

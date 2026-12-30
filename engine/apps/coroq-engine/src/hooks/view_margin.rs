// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::_rdtsc;
use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;
use coroq_hle::middle_image;

use super::many_doors::DOORS_SEEN;
use super::title_has;

mod card;
mod counted;
mod doors;
mod eight;
mod eye;
mod given;
mod groups;
mod lens;
mod masks;
mod models;
mod rooms;
#[cfg(test)]
mod tests;
mod turning;
mod water;

use counted::{Counted, Drawn};
use eye::{Point, Reaches, Stands};
use given::Given;
use lens::{Lens, Margins};
use masks::{Fitted, Lent, Masks, Room};
use rooms::{Goes, Part, Seen};
use turning::{Reach, TO_THE_CAMERA, Turning, axes};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_VIEW_MARGIN";
const LISTS_SWITCH: &str = "COROQ_VIEW_MARGIN_LISTS";
const ROOMS_SWITCH: &str = "COROQ_VIEW_MARGIN_ROOMS";
const EYE_SWITCH: &str = "COROQ_VIEW_MARGIN_EYE";
const DOORS_SWITCH: &str = "COROQ_VIEW_MARGIN_DOORS";
const MASKS_SWITCH: &str = "COROQ_VIEW_MARGIN_MASKS";
const CARD_SWITCH: &str = "COROQ_VIEW_MARGIN_CARD";
const MODELS_SWITCH: &str = "COROQ_VIEW_MARGIN_MODELS";
const MIDDLE_IMAGE: &str = "COROQ_MIDDLE_IMAGE";

const PREPARE: usize = 0x544_D850;
const COMPUTE: usize = 0x4FA_0510;
const WALK: usize = 0x9_6F50;
const PLANES: usize = 0x525_2BD0;
const RECOMPUTE: usize = 0x4FA_2370;
const DOORS_PROJECTED: usize = 0x520_3D50;
const PART_OF_A_ROOM: usize = 0x4DE_E550;
const OUTSIDE_FOR_THE_CARD: usize = 0x23F_4580;
const OUTSIDE_COPIED: usize = 0x48_79B0;
const SHADED_FROM: usize = 0x543_2EB0;
const DOOR_PROJECTED: usize = 0x524_2920;
const SIDE_OF_A_DOOR: usize = 0x524_1CC0;
const PLANES_OF_A_ROOM: usize = 0xA_DE90;
const PLANES_OF_A_PART: usize = 0x10C_87C0;
const GIVEN_BACK: usize = 0x4E8_ABD0;

#[derive(Clone, Copy)]
struct Call {
    at: usize,
    bytes: [u8; 5],
    to: usize,
}

const PREPARED: Call = Call { at: 0x544_D5EF, bytes: [0xE8, 0x5C, 0x02, 0x00, 0x00], to: PREPARE };
const FIELD: Call = Call { at: 0xD6_E25C, bytes: [0xE8, 0xAF, 0x22, 0x23, 0x04], to: COMPUTE };
const VOLUME: Call = Call { at: 0x544_DA93, bytes: [0xE8, 0x78, 0x2A, 0xB5, 0xFF], to: COMPUTE };
const HIDDEN: Call = Call { at: 0xBC_7207, bytes: [0xE8, 0x04, 0x93, 0x3D, 0x04], to: COMPUTE };
const PLANTS: Call = Call { at: 0x111_6F86, bytes: [0xE8, 0x85, 0x95, 0xE8, 0x03], to: COMPUTE };
const LAMPS: Call = Call { at: 0x35D_2B27, bytes: [0xE8, 0xE4, 0xD9, 0x9C, 0x01], to: COMPUTE };
const LIGHTS: Call = Call { at: 0x4_BAAF, bytes: [0xE8, 0x1C, 0x71, 0x20, 0x05], to: PLANES };
const RECOMPUTED: Call = Call { at: 0x4FA_0546, bytes: [0xE9, 0x25, 0x1E, 0x00, 0x00], to: RECOMPUTE };
const WALKED: Call = Call { at: 0x4F2_C80B, bytes: [0xE8, 0x40, 0xA7, 0x16, 0xFB], to: WALK };

const ROOMS: Call = Call { at: 0x544_D96B, bytes: [0xE8, 0xA0, 0x2B, 0xB5, 0xFF], to: COMPUTE };
const DOORS: Call = Call { at: 0x23D_FFE3, bytes: [0xE8, 0x68, 0x3D, 0xE2, 0x02], to: DOORS_PROJECTED };
const LAMPS_OF_A_ROOM: [Call; 3] = [
    Call { at: 0x13_C121, bytes: [0xE8, 0x2A, 0x24, 0xCB, 0x04], to: PART_OF_A_ROOM },
    Call { at: 0x1F_0C1D, bytes: [0xE8, 0x2E, 0xD9, 0xBF, 0x04], to: PART_OF_A_ROOM },
    Call { at: 0x22_84C5, bytes: [0xE8, 0x86, 0x60, 0xBC, 0x04], to: PART_OF_A_ROOM },
];
const CUT_TO_THE_OUTSIDE: Call = Call { at: 0x3D9_5EB7, bytes: [0xE8, 0xC4, 0xE6, 0x65, 0xFE], to: OUTSIDE_FOR_THE_CARD };
const SEEN_OUTSIDE: Call = Call { at: 0x3D9_5EBC, bytes: [0xE8, 0xEF, 0x1A, 0x6F, 0xFC], to: OUTSIDE_COPIED };
const SHADOWS_OUTSIDE: Call = Call { at: 0x6E_D33E, bytes: [0xE8, 0x6D, 0x5B, 0xD4, 0x04], to: SHADED_FROM };

const A_DOOR: [Call; 2] = [
    Call { at: 0x524_0B0C, bytes: [0xE8, 0x0F, 0x1E, 0x00, 0x00], to: DOOR_PROJECTED },
    Call { at: 0x524_0F47, bytes: [0xE8, 0xD4, 0x19, 0x00, 0x00], to: DOOR_PROJECTED },
];
const CUT_BY: usize = 0x1E8;
const ITS_SIDE: Call = Call { at: 0x524_063B, bytes: [0xE8, 0x80, 0x16, 0x00, 0x00], to: SIDE_OF_A_DOOR };
const A_ROOM: [Call; 2] = [
    Call { at: 0xA_DDAF, bytes: [0xE8, 0xDC, 0x00, 0x00, 0x00], to: PLANES_OF_A_ROOM },
    Call { at: 0xA_DDFE, bytes: [0xE8, 0x8D, 0x00, 0x00, 0x00], to: PLANES_OF_A_ROOM },
];
const THE_OUTSIDE: Call = Call { at: 0x520_402E, bytes: [0xE8, 0x8D, 0x47, 0xEC, 0xFB], to: PLANES_OF_A_PART };
const PLANTS_OUTSIDE: Call = Call { at: 0x111_7030, bytes: [0xE8, 0x8B, 0x17, 0xFB, 0xFF], to: PLANES_OF_A_PART };
const LAMPS_OUTSIDE: Call = Call { at: 0x10C_879E, bytes: [0xE8, 0x1D, 0x00, 0x00, 0x00], to: PLANES_OF_A_PART };

const MASKS_FOR_THE_CARD: Call = Call { at: 0x325_93C1, bytes: [0xE8, 0x0A, 0x18, 0xC3, 0x01], to: GIVEN_BACK };

const MASKS_COPIED: usize = 0x83E_0950;
const MAIN_VIEW: usize = 0xA02_CF00;
const PICTURES: usize = 0xABB_EF44;
const BUILDING: usize = 0x9F1_48D8;
const OUTSIDE: usize = 0x753_1150;
const BLOCK_OF_THE_DOORS: usize = 0x2_7350;
const CUT: usize = 0x753_2D20;
const COPIED: [usize; 2] = [0x77D_8D20, 0x77D_8D30];
const FOUND_PLANTS: [usize; 2] = [0x898_2244, 0x898_2254];
const FOUND_LAMPS: usize = 0x8D3_B7E4;
const FOUND_LIGHTS: usize = 0x88C_E010;
const LIGHTS_OF_THE_PICTURE: usize = 0xA21_0D14;
const TURNED: [usize; 3] = [0x40, 0x50, 0x60];
const PLACE: usize = 0xF0;
const MARKS: usize = 0x708;
const VIEW_LEN: usize = 0x730;
const THE_MAIN_ONE: u8 = 4;
const WITH_ITS_DOORS: u32 = 0x204;

#[repr(align(32))]
struct Aligned<T>(T);

type Prepare = unsafe extern "system" fn(usize, usize, usize) -> usize;
type Compute = unsafe extern "system" fn(usize, f32, f32);
type Recompute = unsafe extern "system" fn(usize);
type Planes = unsafe extern "system" fn(usize, usize, u8);
#[derive(Clone, Copy)]
struct Found {
    pictures: u64,
    objects: u64,
    cycles: u64,
}

impl std::fmt::Display for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Found { pictures, objects, cycles } = *self;
        let [objects, cycles] = [objects, cycles].map(|all| all as f64 / pictures.max(1) as f64);
        write!(f, "{objects:.1} objects in {:.3} million cycles ({pictures} pictures)", cycles / 1e6)
    }
}

type Project = unsafe extern "system" fn(usize) -> usize;
type PartOf = unsafe extern "system" fn(usize, usize) -> usize;
type Copies = unsafe extern "system" fn();
type Shaded = unsafe extern "system" fn(usize, usize, *const Part) -> usize;
type Door = unsafe extern "system" fn(*mut Part, *const [Point; 4], usize) -> usize;
type Side = unsafe extern "system" fn(usize, *const Point) -> u8;
type PlanesOfARoom = unsafe extern "system" fn(usize, usize, usize, usize) -> usize;
type PlanesOfAPart = unsafe extern "system" fn(usize, usize, usize) -> usize;
type GiveBack = unsafe extern "system" fn(*const Lent) -> usize;
type Walk = unsafe extern "system" fn(usize, usize, usize, u32, usize, u32);

static TITLE: AtomicUsize = AtomicUsize::new(0);
static READY: AtomicBool = AtomicBool::new(false);
static ON: Turns = Turns::of(SWITCH);
static FOR_THE_MIDDLE: AtomicBool = AtomicBool::new(false);
static LISTS_ON: Turns = Turns::of(LISTS_SWITCH);
static LISTS: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
static ROOMS_ON: Turns = Turns::of(ROOMS_SWITCH);
static ROOMS_ASKED: AtomicBool = AtomicBool::new(false);
static ROOMS_PREPARED: Mutex<Option<Seen>> = Mutex::new(None);
static ROOMS_SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static LET_IN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static BY_ROOMS: Mutex<[Found; 2]> = Mutex::new([Found { pictures: 0, objects: 0, cycles: 0 }; 2]);
static MASKS_ON: Turns = Turns::of(MASKS_SWITCH);
static MASKS_ASKED: AtomicBool = AtomicBool::new(false);
static CARD_ON: Turns = Turns::of(CARD_SWITCH);
static CARD_ASKED: AtomicBool = AtomicBool::new(false);
static MODELS_ON: Turns = Turns::of(MODELS_SWITCH);
static MODELS_ASKED: AtomicBool = AtomicBool::new(false);
static MASKS: Mutex<Option<Masks>> = Mutex::new(None);
static MASKS_FITTED: Mutex<(Fitted, Option<Room>)> = Mutex::new((Fitted::NONE, None));
static MASKS_LEFT: Once = Once::new();
static EYE_ON: Turns = Turns::of(EYE_SWITCH);
static EYE_ASKED: Mutex<Eye> = Mutex::new(Eye::Stays);
static STOOD: Mutex<Option<(u32, Stands)>> = Mutex::new(None);
static BY_THE_EYE: Mutex<Moved> = Mutex::new(Moved::NONE);
static ASKED: Mutex<Asked> = Mutex::new(Asked::Of(Margins::NONE));
static IN_USE: Mutex<Picture> = Mutex::new(Picture {
    number: None,
    on: false,
    margins: Margins::NONE,
    lists: false,
    rooms: false,
    masks: false,
    card: false,
    models: false,
    eye: None,
});
static CYCLES: AtomicU64 = AtomicU64::new(0);
static COUNTED: Mutex<Counted<3>> =
    Mutex::new(Counted::new(["without the margin", "with it", "with it for plants and lamps too"]));

enum Asked {
    Of(Margins),
    AsItTurns(Turning),
}

impl fmt::Display for Asked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Asked::Of(margins) => margins.fmt(f),
            Asked::AsItTurns(_) => f.write_str("two thirds of what its camera turned since the last picture and a little more"),
        }
    }
}

#[derive(Clone, Copy)]
struct Picture {
    number: Option<u32>,
    on: bool,
    margins: Margins,
    lists: bool,
    rooms: bool,
    masks: bool,
    card: bool,
    models: bool,
    eye: Option<Reaches>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Eye {
    Stays,
    GoesWithTheMouse,
    Goes,
}

#[derive(Clone, Copy)]
struct Moved {
    pictures: u64,
    farthest: f64,
    doors: u64,
    cycles: u64,
}

impl Moved {
    const NONE: Moved = Moved { pictures: 0, farthest: 0.0, doors: 0, cycles: 0 };
}

impl fmt::Display for Moved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Moved { pictures, farthest, doors, cycles } = *self;
        let [doors, cycles] = [doors, cycles].map(|all| all as f64 / pictures.max(1) as f64);
        let cm = 100.0 * farthest;
        write!(f, "up to {cm:.0} cm from it in {pictures} pictures, {doors:.1} doors in {:.4} million cycles each", cycles / 1e6)
    }
}

thread_local! {
    static OF_THE_MAIN_VIEW: Cell<bool> = const { Cell::new(false) };
    static DOORS_FROM: Cell<Option<Reaches>> = const { Cell::new(None) };
    static LIST_FROM: Cell<Option<Reaches>> = const { Cell::new(None) };
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn serves(for_the_middle: bool, an_image_follows: bool, turned_once_more: bool) -> bool {
    !for_the_middle || an_image_follows || turned_once_more
}

unsafe fn of_the_picture(number: u32, view: usize) -> Picture {
    let mut in_use = held(&IN_USE);
    if in_use.number != Some(number) {
        let will_turn = coroq_hle::fresh_camera_will_turn();
        let margins = match &mut *held(&ASKED) {
            Asked::Of(margins) => *margins,
            Asked::AsItTurns(turning) => {
                let reach = will_turn.map_or(Reach::HALF_WAY, |sides| Reach::with_the_hand(sides).as_far_as(coroq_hle::title_looks_at_most()));
                let reach = reach.with_its_corners(coroq_hle::middle_image_stays_within());
                let looked = |lens| turning.margins(number, unsafe { axes(view) }, lens, reach);
                unsafe { Lens::of(view) }.map_or(Margins::NONE, looked)
            }
        };
        let served = serves(FOR_THE_MIDDLE.load(Relaxed), middle_image::follows(), will_turn.is_some());
        let on = ON.on() && served && !hides_the_world();
        let margins = if on { margins } else { Margins::NONE };
        let rooms = ROOMS_ASKED.load(Relaxed) && ROOMS_ON.on();
        let masks = MASKS_ASKED.load(Relaxed) && MASKS_ON.on();
        let card = CARD_ASKED.load(Relaxed) && CARD_ON.on();
        let models = MODELS_ASKED.load(Relaxed) && MODELS_ON.on();
        let eye = unsafe { the_eye(number, view, margins) };
        *in_use = Picture { number: Some(number), on, margins, lists: LISTS_ON.on(), rooms, masks, card, models, eye };
        card::looks(unsafe { axes(view) }, *in_use);
        let row = |at: usize| unsafe { ((view + at) as *const [f32; 3]).read() };
        let scale = unsafe { Lens::of(view) }.filter(|lens| lens.is_known()).map(Lens::scale);
        let eye = eye.map_or(0.0, |eye| eye.farthest());
        coroq_hle::title_looks_from(TURNED.map(row), scale, margins.sides(), eye as f32);
    }
    *in_use
}

unsafe fn the_eye(number: u32, view: usize, margins: Margins) -> Option<Reaches> {
    let asked = *held(&EYE_ASKED);
    if asked == Eye::Stays {
        return None;
    }
    let now = unsafe { Stands::of(view) };
    let before = held(&STOOD).replace((number, now));
    let before = before.filter(|(before, _)| number.wrapping_sub(*before) == 1).map(|(_, stood)| stood);
    let arm = arm(asked == Eye::Goes).filter(|_| EYE_ON.on())?;
    let reaches = now.reaches(before.as_ref(), arm, unsafe { Lens::of(view) }?, margins)?;
    let mut moved = held(&BY_THE_EYE);
    moved.pictures += 1;
    moved.farthest = moved.farthest.max(reaches.farthest());
    Some(reaches)
}

#[cfg(not(test))]
fn arm(whatever_turns_it: bool) -> Option<[f64; 3]> {
    coroq_hle::the_eye_goes_round(whatever_turns_it)
}

#[cfg(not(test))]
use coroq_hle::hides_the_world;

#[cfg(test)]
use tests::{arm, hides_the_world};

unsafe fn of_the_title<T>(rva: usize) -> T {
    unsafe { ((TITLE.load(Acquire) + rva) as *const T).read_volatile() }
}

unsafe fn widen(view: usize, when: impl FnOnce(&Picture) -> bool) -> Option<Picture> {
    if !READY.load(Acquire) {
        return None;
    }
    let picture = unsafe { of_the_picture(of_the_title(PICTURES), view) };
    let wider = || unsafe { Lens::of(view) }.and_then(|lens| lens.wider(picture.margins));
    let wider = when(&picture).then(wider).flatten()?;
    unsafe { wider.put(view) };
    Some(picture)
}

unsafe extern "system" fn prepare(phase: usize, block: usize, room: usize) -> usize {
    let original: Prepare = unsafe { std::mem::transmute(TITLE.load(Acquire) + PREPARE) };
    OF_THE_MAIN_VIEW.set(phase == unsafe { of_the_title::<usize>(MAIN_VIEW) });
    let ready = unsafe { original(phase, block, room) };
    OF_THE_MAIN_VIEW.set(false);
    ready
}

unsafe fn compute(view: usize, x: f32, y: f32) {
    let original: Compute = unsafe { std::mem::transmute(TITLE.load(Acquire) + COMPUTE) };
    unsafe { original(view, x, y) };
}

unsafe fn tell_its_camera(view: usize) {
    let row = |at: usize| unsafe { ((view + at) as *const [f32; 3]).read() };
    let lens = unsafe { Lens::of(view) }.filter(|lens| lens.is_known());
    coroq_hle::title_will_draw_its_body(|| unsafe { super::next_body::stands() });
    coroq_hle::title_chose_its_camera(TURNED.map(row), row(PLACE), lens.map(Lens::scale));
}

unsafe fn compute_the_main_view(view: usize, x: f32, y: f32) -> Option<Reaches> {
    let mut wider = None;
    if OF_THE_MAIN_VIEW.get() {
        unsafe { tell_its_camera(view) };
        wider = unsafe { widen(view, |_| true) };
        let looks = *held(&IN_USE);
        if looks.on {
            coroq_hle::title_looks_beyond(looks.margins.sides());
        }
    }
    unsafe { compute(view, x, y) };
    wider?.eye
}

unsafe extern "system" fn compute_field(view: usize, x: f32, y: f32) {
    if let Some(eye) = unsafe { compute_the_main_view(view, x, y) } {
        unsafe { eye.moves_the_sides_of(view) };
    }
}

unsafe extern "system" fn compute_volume(view: usize, x: f32, y: f32) {
    if let Some(eye) = unsafe { compute_the_main_view(view, x, y) } {
        unsafe { eye.steps_back_in(view) };
    }
}

unsafe extern "system" fn compute_rooms(view: usize, x: f32, y: f32) {
    if OF_THE_MAIN_VIEW.get() {
        let own = unsafe { Lens::of(view) };
        let wider = unsafe { widen(view, |picture| picture.rooms) };
        let through = |picture: Picture| {
            let (own, wider) = own.zip(unsafe { Lens::of(view) })?;
            let eye = picture.eye.map(|eye| unsafe { eye.seen_along(axes(view)) });
            Some(Seen::through(own, wider, picture.margins).from_its_eye(eye))
        };
        *held(&ROOMS_PREPARED) = wider.and_then(through);
    }
    unsafe { compute(view, x, y) };
}

unsafe extern "system" fn project_the_doors(work: usize) -> usize {
    let original: Project = unsafe { std::mem::transmute(TITLE.load(Acquire) + DOORS_PROJECTED) };
    let marks = unsafe { ((((work + BLOCK_OF_THE_DOORS) as *const usize).read() + MARKS) as *const u32).read() };
    if marks & WITH_ITS_DOORS != WITH_ITS_DOORS {
        return unsafe { original(work) };
    }
    let seen = *held(&ROOMS_PREPARED);
    DOORS_FROM.set(seen.and_then(|seen| seen.eye()));
    doors::begins(seen);
    let done = unsafe { original(work) };
    doors::ends(unsafe { of_the_title(DOORS_SEEN) });
    DOORS_FROM.set(None);
    *held(&ROOMS_SEEN) = seen;
    done
}

unsafe extern "system" fn project_a_door(part: *mut Part, corners: *const [Point; 4], product: usize) -> usize {
    let original: Door = unsafe { std::mem::transmute(TITLE.load(Acquire) + DOOR_PROJECTED) };
    let given = unsafe { original(part, corners, product) };
    let wider = |own: Part| {
        let Some(eye) = DOORS_FROM.get() else { return own };
        let began = unsafe { _rdtsc() };
        let corners = unsafe { corners.read_unaligned() };
        let rows = unsafe { (product as *const [Point; 4]).read_unaligned() };
        let from = |corners: [Point; 4]| {
            let (mut there, corners) = (Aligned(rooms::NOTHING), Aligned(corners));
            unsafe { original(&raw mut there.0, &raw const corners.0, product) };
            there.0
        };
        let there = rooms::seen_from_each_place(own, corners, &eye, &rows, from);
        let cycles = unsafe { _rdtsc() }.wrapping_sub(began);
        let mut moved = held(&BY_THE_EYE);
        (moved.doors, moved.cycles) = (moved.doors + 1, moved.cycles + cycles);
        there
    };
    let own = unsafe { part.read_unaligned() };
    let cut_by = || unsafe { part.cast::<u8>().add(CUT_BY).cast::<*const Part>().read_unaligned().read_unaligned() };
    let let_in = doors::let_in(own, cut_by, unsafe { of_the_title(DOORS_SEEN) }, wider);
    if let_in.map(f32::to_bits) != own.map(f32::to_bits) {
        unsafe { part.write_unaligned(let_in) };
    }
    given
}

unsafe extern "system" fn side_of_a_door(door: usize, eye: *const Point) -> u8 {
    const ON_BOTH: u8 = 2;
    let original: Side = unsafe { std::mem::transmute(TITLE.load(Acquire) + SIDE_OF_A_DOOR) };
    let side = unsafe { original(door, eye) };
    let Some(reaches) = DOORS_FROM.get() else { return side };
    let [x, y, z, w] = unsafe { eye.read_unaligned() };
    let there = |[a, b, c]: [f32; 3]| {
        let eye = Aligned([x + a, y + b, z + c, w]);
        unsafe { original(door, &raw const eye.0) }
    };
    let on_one = reaches.places().into_iter().all(|place| there(place) == side);
    if on_one || !doors::seen_from_its_other_side(unsafe { of_the_title(DOORS_SEEN) }) { side } else { ON_BOTH }
}

unsafe extern "system" fn planes_of_a_room(part: usize, to_the_screen: usize, to_the_camera: usize, planes: usize) -> usize {
    let original: PlanesOfARoom = unsafe { std::mem::transmute(TITLE.load(Acquire) + PLANES_OF_A_ROOM) };
    let through = unsafe { (part as *const Part).read_unaligned() };
    let given = unsafe { original(part, to_the_screen, to_the_camera, planes) };
    let eye = rooms_seen().and_then(|seen| seen.eye());
    if let Some(eye) = eye.filter(|eye| eye.looks_along(&unsafe { axes(to_the_camera - TO_THE_CAMERA) })) {
        unsafe { eye.moves_the_planes(planes, through) };
    }
    given
}

unsafe fn planes_of_a_part(part: usize, product: usize, planes: usize, eye: Option<Reaches>) -> usize {
    let original: PlanesOfAPart = unsafe { std::mem::transmute(TITLE.load(Acquire) + PLANES_OF_A_PART) };
    let through = unsafe { (part as *const Part).read_unaligned() };
    let given = unsafe { original(part, product, planes) };
    if let Some(eye) = eye {
        unsafe { eye.moves_the_planes(planes, through) };
    }
    given
}

unsafe extern "system" fn planes_of_the_outside(part: usize, product: usize, planes: usize) -> usize {
    unsafe { planes_of_a_part(part, product, planes, DOORS_FROM.get()) }
}

unsafe extern "system" fn planes_of_a_list_outside(part: usize, product: usize, planes: usize) -> usize {
    unsafe { planes_of_a_part(part, product, planes, LIST_FROM.take()) }
}

fn rooms_seen() -> Option<Seen> {
    *held(&ROOMS_SEEN)
}

unsafe extern "system" fn part_of_a_room(part: usize, of: usize) -> usize {
    let original: PartOf = unsafe { std::mem::transmute(TITLE.load(Acquire) + PART_OF_A_ROOM) };
    let given = unsafe { original(part, of) };
    if let Some(seen) = rooms_seen() {
        let let_in = unsafe { seen.halves_in_the_picture(part as *mut _, Goes::IfItReachesAnEdge) };
        LET_IN[0].fetch_add(1, Relaxed);
        LET_IN[1].fetch_add(u64::from(let_in), Relaxed);
    }
    given
}

unsafe fn in_the_picture(rva: usize) {
    if let Some(seen) = rooms_seen() {
        let part = (TITLE.load(Acquire) + rva) as *mut Part;
        unsafe { part.write_unaligned(seen.in_the_picture(part.read_unaligned(), Goes::Always)) };
    }
}

unsafe extern "system" fn cut_to_the_outside() {
    let original: Copies = unsafe { std::mem::transmute(TITLE.load(Acquire) + OUTSIDE_FOR_THE_CARD) };
    unsafe { original() };
    unsafe { in_the_picture(CUT) };
}

unsafe extern "system" fn copy_the_outside() {
    let original: Copies = unsafe { std::mem::transmute(TITLE.load(Acquire) + OUTSIDE_COPIED) };
    unsafe { original() };
    COPIED.into_iter().for_each(|part| unsafe { in_the_picture(part) });
}

unsafe extern "system" fn shaded_from(sun: usize, planes: usize, part: *const Part) -> usize {
    let original: Shaded = unsafe { std::mem::transmute(TITLE.load(Acquire) + SHADED_FROM) };
    let own = rooms_seen().map(|seen| Aligned(seen.in_its_own_view(unsafe { part.read_unaligned() })));
    unsafe { original(sun, planes, own.as_ref().map_or(part, |own| &raw const own.0)) }
}

unsafe extern "system" fn compute_hidden(view: usize, x: f32, y: f32) {
    let (mut masks, mut asked) = (None, false);
    let wider = unsafe {
        widen(view, |picture| {
            let moves = picture.eye.map_or(0.0, |eye| eye.farthest());
            asked = picture.masks;
            masks = picture.masks.then(|| Masks::of(view, picture.margins, moves)).flatten();
            true
        })
    };
    unsafe { compute(view, x, y) };
    let masks = masks.filter(|_| wider.is_some());
    if masks.is_some() {
        unsafe { Lens::counts_its_side_once(view) };
    } else if asked && wider.is_some() {
        MASKS_LEFT.call_once(|| {
            let [near, far] = unsafe { masks::near_and_far(view) };
            tracing::warn!(
                "view margin: a view from {near} to {far} m is not known: what hides its objects is left as the title has it, and \
                 some may go missing for an image in a turn ({MASKS_SWITCH}; said once)"
            );
        });
    }
    *held(&MASKS) = masks;
}

unsafe extern "system" fn give_back_the_masks(lent: *const Lent) -> usize {
    let original: GiveBack = unsafe { std::mem::transmute(TITLE.load(Acquire) + GIVEN_BACK) };
    if let Some(masks) = *held(&MASKS) {
        let image = unsafe { &mut *((TITLE.load(Acquire) + MASKS_COPIED) as *mut masks::Image) };
        let (fitted, room) = &mut *held(&MASKS_FITTED);
        fitted.one(&masks, image, room.get_or_insert_with(Room::new));
        unsafe { (*lent).takes(image) };
    }
    unsafe { original(lent) }
}

unsafe fn sees_all_the_outside() -> bool {
    let (building, outside): (usize, [f32; 4]) = unsafe { (of_the_title(BUILDING), of_the_title(OUTSIDE)) };
    building == 0 || outside == [-1.0, -1.0, 1.0, 1.0]
}

unsafe extern "system" fn compute_list<const LIST: usize>(view: usize, x: f32, y: f32) {
    let asked = LISTS[LIST].load(Relaxed);
    let is_wider = |picture: &Picture| if unsafe { sees_all_the_outside() } { asked && picture.lists } else { picture.rooms };
    let eye = unsafe { widen(view, is_wider) }.and_then(|picture| picture.eye);
    unsafe { compute(view, x, y) };
    if let Some(eye) = eye {
        unsafe { eye.moves_the_sides_of(view) };
    }
    LIST_FROM.set(eye);
}

#[repr(C, align(32))]
struct View([u8; VIEW_LEN]);

unsafe fn copied(view: usize) -> View {
    let mut copy = View([0; VIEW_LEN]);
    unsafe { std::ptr::copy_nonoverlapping(view as *const u8, copy.0.as_mut_ptr(), VIEW_LEN) };
    copy
}

unsafe fn recompute(view: usize) {
    let original: Recompute = unsafe { std::mem::transmute(TITLE.load(Acquire) + RECOMPUTE) };
    unsafe { original(view) };
}

unsafe fn through(view: usize, lens: Lens) -> View {
    let mut copy = unsafe { copied(view) };
    let at = &raw mut copy as usize;
    unsafe { lens.put(at) };
    unsafe { recompute(at) };
    copy
}

unsafe extern "system" fn planes_of_the_lights(planes: usize, view: usize, near: u8) {
    let original: Planes = unsafe { std::mem::transmute(TITLE.load(Acquire) + PLANES) };
    let mut copy = unsafe { copied(view) };
    let at = &raw mut copy as usize;
    let asked = LISTS[1].load(Relaxed);
    let wider = unsafe { widen(at, |picture| asked && picture.lists) };
    if let Some(picture) = &wider {
        unsafe { recompute(at) };
        if let Some(eye) = picture.eye {
            unsafe { eye.moves_the_sides_of(at) };
        }
    }
    unsafe { original(planes, if wider.is_some() { at } else { view }, near) };
}

unsafe extern "system" fn walk(walked: usize, a: usize, b: usize, c: u32, block: usize, d: u32) {
    let original: Walk = unsafe { std::mem::transmute(TITLE.load(Acquire) + WALK) };
    let began = unsafe { _rdtsc() };
    unsafe { original(walked, a, b, c, block, d) };
    let cycles = unsafe { _rdtsc() }.wrapping_sub(began);
    if unsafe { ((block + MARKS) as *const u8).read() } & THE_MAIN_ONE != 0 {
        CYCLES.fetch_add(cycles, Relaxed);
    }
}

pub(super) fn doors_added() -> u32 {
    doors::added_last()
}

pub(super) fn drawn(objects: usize) {
    if !READY.load(Acquire) {
        return;
    }
    let Picture { on, margins, lists, rooms, .. } = *held(&IN_USE);
    let lists = on && lists && LISTS.iter().any(|list| list.load(Relaxed));
    let margin = f64::from(margins.sides().into_iter().fold(0.0, f32::max));
    let found = |rva: usize| u64::from(unsafe { of_the_title::<u32>(rva) });
    let lights = found(FOUND_LIGHTS + 4 * (found(LIGHTS_OF_THE_PICTURE) as usize & 1));
    let around = [FOUND_PLANTS.map(found).iter().sum(), found(FOUND_LAMPS), lights];
    let picture = Drawn { objects: objects as u64, around, cycles: CYCLES.swap(0, Relaxed), margin };
    let now = (Instant::now(), unsafe { _rdtsc() });
    {
        let found = &mut held(&BY_ROOMS)[usize::from(rooms)];
        found.pictures += 1;
        found.objects += picture.objects;
        found.cycles += picture.cycles;
    }
    let line = held(&COUNTED).picture(now, usize::from(on) + usize::from(lists), picture);
    if let Some(line) = line {
        let [parts, let_in] = [0, 1].map(|k| LET_IN[k].swap(0, Relaxed));
        let [without, with] = *held(&BY_ROOMS);
        let eye = std::mem::replace(&mut *held(&BY_THE_EYE), Moved::NONE);
        let doors = doors::since_the_last_line();
        let masks = std::mem::replace(&mut held(&MASKS_FITTED).0, Fitted::NONE);
        let [as_before, sorted] = card::since_the_last_line();
        let [left_out, kept] = models::since_the_last_line();
        tracing::info!(
            "view margin: a picture {line}; rooms seen through their doors: {with} with them, {without} without; {let_in} of \
             {parts} of their lamps let in from beyond an edge since the last line; looked for from where the eye may stand: \
             {eye}; {doors}; what hides them fitted to the picture for the card: {masks}; the card sorts by the same margin: \
             {sorted}; as before: {as_before}; parts of models that stand beyond the picture, drawn: {kept}; \
             left out: {left_out}"
        );
        past_the_picture();
    }
}

fn past_the_picture() {
    let pieces = coroq_hle::pieces_sorted_since_the_last_line();
    let [groups, bits, water] = [&groups::WIDER, &groups::AS_NEAR, &water::WIDER[0]].map(Given::is_asked);
    if groups || bits || water || pieces.is_some() {
        let [tiles, far, any] = water::WIDER.each_ref().map(Given::since_the_last_line);
        let as_before = || "as before".to_owned();
        let water = if water { format!("tiles {tiles}; far tiles {far}; whether there is any {any}") } else { as_before() };
        tracing::info!(
            "view margin: beyond the picture, the groups of objects ({}): {}; the water ({}): {water}; {}",
            groups::SWITCH,
            groups::Since,
            water::SWITCH,
            pieces.unwrap_or_else(|| "the pieces of objects sorted as before".to_owned())
        );
    }
}

const CALLS: [Call; 27] = [
    PREPARED,
    FIELD,
    VOLUME,
    HIDDEN,
    PLANTS,
    LAMPS,
    LIGHTS,
    WALKED,
    ROOMS,
    DOORS,
    LAMPS_OF_A_ROOM[0],
    LAMPS_OF_A_ROOM[1],
    LAMPS_OF_A_ROOM[2],
    CUT_TO_THE_OUTSIDE,
    SEEN_OUTSIDE,
    SHADOWS_OUTSIDE,
    A_DOOR[0],
    A_DOOR[1],
    ITS_SIDE,
    A_ROOM[0],
    A_ROOM[1],
    THE_OUTSIDE,
    PLANTS_OUTSIDE,
    LAMPS_OUTSIDE,
    MASKS_FOR_THE_CARD,
    card::GIVEN_TO_THE_CARD,
    card::ITS_PLANES,
];

unsafe fn place(base: usize) -> Result<(), String> {
    let known: Vec<_> = CALLS.iter().chain([&RECOMPUTED]).map(|call| (call.at, &call.bytes[..])).collect();
    unsafe { title_has(base, &known)? };
    let ours: [*const (); 27] = [
        prepare as _,
        compute_field as _,
        compute_volume as _,
        compute_hidden as _,
        compute_list::<0> as _,
        compute_list::<1> as _,
        planes_of_the_lights as _,
        walk as _,
        compute_rooms as _,
        project_the_doors as _,
        part_of_a_room as _,
        part_of_a_room as _,
        part_of_a_room as _,
        cut_to_the_outside as _,
        copy_the_outside as _,
        shaded_from as _,
        project_a_door as _,
        project_a_door as _,
        side_of_a_door as _,
        planes_of_a_room as _,
        planes_of_a_room as _,
        planes_of_the_outside as _,
        planes_of_a_list_outside as _,
        planes_of_a_list_outside as _,
        give_back_the_masks as _,
        card::give as _,
        card::copy_the_planes as _,
    ];
    TITLE.store(base, Release);
    for (Call { at, bytes, .. }, ours) in CALLS.iter().zip(ours) {
        unsafe { coroq_loader::call_site(base + at, bytes, ours as usize) }.map_err(|e| format!("title+{at:#x}: {e}"))?;
    }
    READY.store(true, Release);
    Ok(())
}

fn lists(asked: Option<&str>) -> [bool; 2] {
    match asked.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("0" | "off" | "false" | "no") => [false; 2],
        Some("plants") => [true, false],
        Some("lamps") => [false, true],
        _ => [true; 2],
    }
}

fn the_eye_asked(asked: Option<&str>) -> Eye {
    match asked.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("0" | "off" | "false" | "no") => Eye::Stays,
        Some("1" | "on" | "true" | "yes") => Eye::Goes,
        _ => Eye::GoesWithTheMouse,
    }
}

fn with_models(asked: Option<&str>) -> bool {
    !matches!(asked.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn as_asked(placed: Result<(), String>) -> bool {
    MODELS_ASKED.store(placed.is_ok(), Relaxed);
    if let Err(why) = &placed {
        tracing::warn!("view margin: {why}: the parts of a model beyond the picture are left out as before");
    }
    placed.is_ok()
}

fn wanted(margin: Option<&str>, middle_image: Option<&str>) -> Result<Option<Asked>, String> {
    let shown = matches!(middle_image.map(str::trim), Some("1" | "on" | "true" | "auto"));
    let Some(margin) = margin.or(shown.then_some("auto")) else { return Ok(None) };
    match margin.trim().to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => Ok(None),
        "auto" => Ok(Some(Asked::AsItTurns(Turning::new()))),
        _ => lens::degrees(margin)
            .map(|[left, right, up, down]| Some(Asked::Of(Margins::of(left, right, up, down))))
            .ok_or_else(|| format!("{SWITCH}={margin} is neither auto, nor one number of degrees, nor four of them")),
    }
}

unsafe fn look_past_the_picture(base: usize) {
    let said = |switch: &str| std::env::var(switch).ok();
    match groups::asked(said(groups::SWITCH).as_deref()) {
        Ok(asked) => asked.into_iter().for_each(|asked| unsafe { groups::install(base, asked) }),
        Err(why) => tracing::warn!("view margin: {why}: the groups of objects are looked for as before"),
    }
    match water::asked(said(water::SWITCH).as_deref()) {
        Ok(true) => unsafe { water::install(base) },
        Ok(false) => {}
        Err(why) => tracing::warn!("view margin: {why}: the water is looked for as before"),
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "the title looks for its objects in the picture alone";
    let margin = std::env::var(SWITCH).ok();
    let asked = match wanted(margin.as_deref(), Some(middle_image::word())) {
        Ok(Some(asked)) => asked,
        Ok(None) => return,
        Err(why) => return tracing::warn!("view margin: {why}: {AS_BEFORE}"),
    };
    let how = margin.as_ref().map_or_else(
        || format!("while an image is shown in the middle, {MIDDLE_IMAGE}; {SWITCH}=0: as before"),
        |margin| format!("{SWITCH}={margin}"),
    );
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("view margin: not known for this build: {AS_BEFORE} ({how})");
        return;
    }
    FOR_THE_MIDDLE.store(margin.is_none(), Relaxed);
    let further = asked.to_string();
    *held(&ASKED) = asked;
    let with = lists(std::env::var(LISTS_SWITCH).ok().as_deref());
    LISTS.iter().zip(with).for_each(|(list, with)| list.store(with, Relaxed));
    let rooms = !matches!(std::env::var(ROOMS_SWITCH).as_deref().map(str::trim), Ok("0" | "off" | "false" | "no"));
    ROOMS_ASKED.store(rooms, Relaxed);
    let masks = !matches!(std::env::var(MASKS_SWITCH).as_deref().map(str::trim), Ok("0" | "off" | "false" | "no"));
    MASKS_ASKED.store(masks, Relaxed);
    let card = !matches!(std::env::var(CARD_SWITCH).as_deref().map(str::trim), Ok("0" | "off" | "false" | "no"));
    CARD_ASKED.store(card, Relaxed);
    let models = with_models(std::env::var(MODELS_SWITCH).ok().as_deref());
    let eye = the_eye_asked(std::env::var(EYE_SWITCH).ok().as_deref());
    *held(&EYE_ASKED) = eye;
    let doors = doors::may_add(std::env::var(DOORS_SWITCH).ok().as_deref());
    let placed = unsafe { place(base) }.map(|()| models && as_asked(unsafe { models::place(base) }));
    if placed.is_ok() {
        unsafe { look_past_the_picture(base) };
    }
    match placed {
        Ok(models) => tracing::info!(
            "view margin: the title looks for the objects of the main view, and for what hides them, {further} beyond the \
             picture; plants {}, lamps and lights {} ({LISTS_SWITCH}), rooms seen through their doors {} ({ROOMS_SWITCH}); it looks from \
             {} ({EYE_SWITCH}); it adds {doors} doors at the most to those in sight ({DOORS_SWITCH}); what hides them {} \
             ({MASKS_SWITCH}); the card sorts them {} ({CARD_SWITCH}); it draws the parts of a \
             model that stand {} ({MODELS_SWITCH}); what it draws keeps its own view ({how})",
            if with[0] { "too" } else { "without it" },
            if with[1] { "too" } else { "without it" },
            if rooms { "too" } else { "without it" },
            match eye {
                Eye::Stays => "where its eye stands",
                Eye::GoesWithTheMouse => "wherever its eye may stand by then when the mouse takes it round",
                Eye::Goes => "wherever its eye may stand by then",
            },
            if masks { "is fitted to the picture for the card" } else { "goes to the card as it was found" },
            if card { "by the same margin" } else { "by the picture alone" },
            if models { "in the same margin" } else { "in the picture alone" }
        ),
        Err(why) => tracing::warn!("view margin: {why}: {AS_BEFORE} ({how})"),
    }
}

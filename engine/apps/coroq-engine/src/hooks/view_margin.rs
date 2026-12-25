// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::_rdtsc;
use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;

use super::title_has;

mod counted;
mod lens;
#[cfg(test)]
mod tests;
mod turning;

use counted::{Counted, Drawn};
use lens::{Lens, Margins};
use turning::{Turning, axes};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_VIEW_MARGIN";
const LISTS_SWITCH: &str = "COROQ_VIEW_MARGIN_LISTS";
const MIDDLE_IMAGE: &str = "COROQ_MIDDLE_IMAGE";

const PREPARE: usize = 0x544_D850;
const COMPUTE: usize = 0x4FA_0510;
const WALK: usize = 0x9_6F50;
const PLANES: usize = 0x525_2BD0;
const RECOMPUTE: usize = 0x4FA_2370;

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

const MAIN_VIEW: usize = 0xA02_CF00;
const PICTURES: usize = 0xABB_EF44;
const BUILDING: usize = 0x9F1_48D8;
const OUTSIDE: usize = 0x753_1150;
const FOUND_PLANTS: [usize; 2] = [0x898_2244, 0x898_2254];
const FOUND_LAMPS: usize = 0x8D3_B7E4;
const FOUND_LIGHTS: usize = 0x88C_E010;
const LIGHTS_OF_THE_PICTURE: usize = 0xA21_0D14;
const MARKS: usize = 0x708;
const VIEW_LEN: usize = 0x730;
const THE_MAIN_ONE: u8 = 4;

type Prepare = unsafe extern "system" fn(usize, usize, usize) -> usize;
type Compute = unsafe extern "system" fn(usize, f32, f32);
type Recompute = unsafe extern "system" fn(usize);
type Planes = unsafe extern "system" fn(usize, usize, u8);
type Walk = unsafe extern "system" fn(usize, usize, usize, u32, usize, u32);

static TITLE: AtomicUsize = AtomicUsize::new(0);
static READY: AtomicBool = AtomicBool::new(false);
static ON: Turns = Turns::of(SWITCH);
static LISTS_ON: Turns = Turns::of(LISTS_SWITCH);
static LISTS: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
static ASKED: Mutex<Asked> = Mutex::new(Asked::Of(Margins::NONE));
static IN_USE: Mutex<Picture> = Mutex::new(Picture { number: None, on: false, margins: Margins::NONE, lists: false });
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
            Asked::AsItTurns(_) => f.write_str("half of what its camera turned since the last picture and a little more"),
        }
    }
}

#[derive(Clone, Copy)]
struct Picture {
    number: Option<u32>,
    on: bool,
    margins: Margins,
    lists: bool,
}

thread_local! {
    static OF_THE_MAIN_VIEW: Cell<bool> = const { Cell::new(false) };
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe fn of_the_picture(number: u32, view: usize) -> Picture {
    let mut in_use = held(&IN_USE);
    if in_use.number != Some(number) {
        let margins = match &mut *held(&ASKED) {
            Asked::Of(margins) => *margins,
            Asked::AsItTurns(turning) => {
                let looked = |lens| turning.margins(number, unsafe { axes(view) }, lens);
                unsafe { Lens::of(view) }.map_or(Margins::NONE, looked)
            }
        };
        let on = ON.on();
        *in_use = Picture { number: Some(number), on, margins: if on { margins } else { Margins::NONE }, lists: LISTS_ON.on() };
    }
    *in_use
}

unsafe fn of_the_title<T>(rva: usize) -> T {
    unsafe { ((TITLE.load(Acquire) + rva) as *const T).read_volatile() }
}

unsafe fn widen(view: usize, when: impl FnOnce(&Picture) -> bool) -> bool {
    if !READY.load(Acquire) {
        return false;
    }
    let picture = unsafe { of_the_picture(of_the_title(PICTURES), view) };
    let wider = || unsafe { Lens::of(view) }.and_then(|lens| lens.wider(picture.margins));
    let wider = when(&picture).then(wider).flatten();
    wider.inspect(|wider| unsafe { wider.put(view) }).is_some()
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

unsafe extern "system" fn compute_if_main(view: usize, x: f32, y: f32) {
    if OF_THE_MAIN_VIEW.get() {
        unsafe { widen(view, |_| true) };
    }
    unsafe { compute(view, x, y) };
}

unsafe extern "system" fn compute_hidden(view: usize, x: f32, y: f32) {
    unsafe { widen(view, |_| true) };
    unsafe { compute(view, x, y) };
}

unsafe fn sees_all_the_outside() -> bool {
    let (building, outside): (usize, [f32; 4]) = unsafe { (of_the_title(BUILDING), of_the_title(OUTSIDE)) };
    building == 0 || outside == [-1.0, -1.0, 1.0, 1.0]
}

unsafe extern "system" fn compute_list<const LIST: usize>(view: usize, x: f32, y: f32) {
    let asked = LISTS[LIST].load(Relaxed);
    unsafe { widen(view, |picture| asked && picture.lists && sees_all_the_outside()) };
    unsafe { compute(view, x, y) };
}

#[repr(C, align(32))]
struct View([u8; VIEW_LEN]);

unsafe extern "system" fn planes_of_the_lights(planes: usize, view: usize, near: u8) {
    let original: Planes = unsafe { std::mem::transmute(TITLE.load(Acquire) + PLANES) };
    let mut copy = View([0; VIEW_LEN]);
    let at = &raw mut copy as usize;
    unsafe { std::ptr::copy_nonoverlapping(view as *const u8, at as *mut u8, VIEW_LEN) };
    let asked = LISTS[1].load(Relaxed);
    let wider = unsafe { widen(at, |picture| asked && picture.lists) };
    if wider {
        let recompute: Recompute = unsafe { std::mem::transmute(TITLE.load(Acquire) + RECOMPUTE) };
        unsafe { recompute(at) };
    }
    unsafe { original(planes, if wider { at } else { view }, near) };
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

pub(super) fn drawn(objects: usize) {
    if !READY.load(Acquire) {
        return;
    }
    let Picture { on, margins, lists, .. } = *held(&IN_USE);
    let lists = on && lists && LISTS.iter().any(|list| list.load(Relaxed));
    let margin = f64::from(margins.sides().into_iter().fold(0.0, f32::max));
    let found = |rva: usize| u64::from(unsafe { of_the_title::<u32>(rva) });
    let lights = found(FOUND_LIGHTS + 4 * (found(LIGHTS_OF_THE_PICTURE) as usize & 1));
    let around = [FOUND_PLANTS.map(found).iter().sum(), found(FOUND_LAMPS), lights];
    let picture = Drawn { objects: objects as u64, around, cycles: CYCLES.swap(0, Relaxed), margin };
    let now = (Instant::now(), unsafe { _rdtsc() });
    let line = held(&COUNTED).picture(now, usize::from(on) + usize::from(lists), picture);
    if let Some(line) = line {
        tracing::info!("view margin: a picture {line}");
    }
}

const CALLS: [Call; 8] = [PREPARED, FIELD, VOLUME, HIDDEN, PLANTS, LAMPS, LIGHTS, WALKED];

unsafe fn place(base: usize) -> Result<(), String> {
    let known: Vec<_> = CALLS.iter().chain([&RECOMPUTED]).map(|call| (call.at, &call.bytes[..])).collect();
    unsafe { title_has(base, &known)? };
    let ours: [*const (); 8] = [
        prepare as _,
        compute_if_main as _,
        compute_if_main as _,
        compute_hidden as _,
        compute_list::<0> as _,
        compute_list::<1> as _,
        planes_of_the_lights as _,
        walk as _,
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

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "the title looks for its objects in the picture alone";
    let [margin, middle_image] = [SWITCH, MIDDLE_IMAGE].map(|switch| std::env::var(switch).ok());
    let asked = match wanted(margin.as_deref(), middle_image.as_deref()) {
        Ok(Some(asked)) => asked,
        Ok(None) => return,
        Err(why) => return tracing::warn!("view margin: {why}: {AS_BEFORE}"),
    };
    let how = margin.map_or_else(|| format!("{MIDDLE_IMAGE}; {SWITCH}=0: as before"), |margin| format!("{SWITCH}={margin}"));
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("view margin: not known for this build: {AS_BEFORE} ({how})");
        return;
    }
    let further = asked.to_string();
    *held(&ASKED) = asked;
    let with = lists(std::env::var(LISTS_SWITCH).ok().as_deref());
    LISTS.iter().zip(with).for_each(|(list, with)| list.store(with, Relaxed));
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "view margin: the title looks for the objects of the main view, and for what hides them, {further} beyond the \
             picture; plants {}, lamps and lights {} ({LISTS_SWITCH}); what it draws keeps its own view ({how})",
            if with[0] { "too" } else { "without it" },
            if with[1] { "too" } else { "without it" }
        ),
        Err(why) => tracing::warn!("view margin: {why}: {AS_BEFORE} ({how})"),
    }
}

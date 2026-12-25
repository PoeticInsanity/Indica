// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicBool, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;

use super::title_has;

mod drawn;

use drawn::{Drawn, Sorts};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_OBJECT_DISTANCES";
const SMALLER: &str = "series-s";

const READER: usize = 0x3E5_71F0;
const CALLED: (usize, [u8; 5]) = (0x80_D263, [0xE8, 0x88, 0x9F, 0x64, 0x03]);
const TABLE: usize = 0xA15_E080;
const READS: [(usize, [u8; 8], usize); 4] = [
    (0x3E5_7540, [0xC5, 0xFA, 0x10, 0x05, 0x48, 0x6B, 0x30, 0x06], 4),
    (0x3E5_7645, [0xC5, 0xFC, 0x10, 0x05, 0x7B, 0x6A, 0x30, 0x06], 18),
    (0x3E5_7684, [0xC5, 0xF8, 0x10, 0x05, 0x5C, 0x6A, 0x30, 0x06], 26),
    (0x3E5_7591, [0xC5, 0xFB, 0x10, 0x05, 0x5F, 0x6B, 0x30, 0x06], 30),
];

const GRASS: usize = 4;
const TERRAIN: usize = 18;
const ENVIRONMENT: usize = 25;

type Distances = [f32; 12];
const PLACE: [usize; 12] = [
    GRASS,
    TERRAIN,
    TERRAIN + 1,
    TERRAIN + 2,
    TERRAIN + 3,
    TERRAIN + 4,
    TERRAIN + 5,
    ENVIRONMENT,
    ENVIRONMENT + 1,
    ENVIRONMENT + 3,
    ENVIRONMENT + 4,
    ENVIRONMENT + 5,
];
const LARGER_CONSOLE: Distances = [0.8, 0.5, 0.8, 0.8, 0.8, 0.8, 0.9, 0.8, 0.6, 0.5, 0.85, 0.8];
const SMALLER_CONSOLE: Distances = [0.5, 0.3, 0.6, 0.4, 0.4, 0.4, 0.8, 0.7, 0.5, 0.4, 0.4, 0.7];

static TABLE_AT: OnceLock<usize> = OnceLock::new();
static READER_AT: AtomicUsize = AtomicUsize::new(0);
static ON: Turns = Turns::of(SWITCH);
static HELD: AtomicBool = AtomicBool::new(false);
static SAID: AtomicBool = AtomicBool::new(false);
static DRAWN: Mutex<Drawn> = Mutex::new(Drawn::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Larger,
    Smaller,
    Empty,
    Other,
}

fn found(now: Distances) -> Found {
    let same = |of: Distances| now.iter().zip(of).all(|(now, of)| now.to_bits() == of.to_bits());
    match () {
        () if same(LARGER_CONSOLE) => Found::Larger,
        () if same(SMALLER_CONSOLE) => Found::Smaller,
        () if same([0.0; 12]) => Found::Empty,
        () => Found::Other,
    }
}

fn wanted(found: Found, on: bool, held: bool) -> Option<Distances> {
    match (found, on, held) {
        (Found::Larger, true, _) => Some(SMALLER_CONSOLE),
        (Found::Smaller, false, true) => Some(LARGER_CONSOLE),
        _ => None,
    }
}

unsafe fn read(table: usize) -> Distances {
    PLACE.map(|place| unsafe { (table as *const f32).add(place).read_volatile() })
}

unsafe fn keep(table: usize, on: bool, held: &AtomicBool) -> Found {
    let found = found(unsafe { read(table) });
    if let Some(distances) = wanted(found, on, held.load(Relaxed)) {
        for (place, distance) in PLACE.into_iter().zip(distances) {
            unsafe { (table as *mut f32).add(place).write_volatile(distance) };
        }
        held.store(on, Relaxed);
    }
    found
}

fn say_once(found: Found, now: impl FnOnce() -> Distances) {
    let why = match found {
        Found::Smaller if !HELD.load(Relaxed) => "the title already has the smaller console's distances".to_owned(),
        Found::Other => format!("the title holds other distances than those known, {:?}: they stay as they are", now()),
        _ => return,
    };
    if !SAID.swap(true, Relaxed) {
        tracing::warn!("object distances: {why} ({SWITCH}={SMALLER})");
    }
}

extern "system" fn before_the_title_reads_them() {
    if let Some(&table) = TABLE_AT.get() {
        let found = unsafe { keep(table, ON.on(), &HELD) };
        say_once(found, || unsafe { read(table) });
    }
    let original: extern "system" fn() = unsafe { std::mem::transmute(READER_AT.load(Acquire)) };
    original();
}

pub(super) fn drawn(list: usize, objects: usize) {
    if TABLE_AT.get().is_none() {
        return;
    }
    let mut drawn = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(line) = drawn.picture(Instant::now(), HELD.load(Relaxed), objects) else { return };
    let sample = unsafe { Sorts::sample(list, objects) };
    drop(drawn);
    let told = std::thread::Builder::new().name("coroq-distances".into()).spawn(move || {
        tracing::info!("object distances: {line}; {}", Sorts::of(&sample, super::trees::read_into));
    });
    if let Err(e) = told {
        tracing::warn!("object distances: no thread to tell what was drawn: {e}");
    }
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case(SMALLER))
}

unsafe fn place(base: usize) -> Result<(), String> {
    let (at, call) = CALLED;
    let [grass, terrain, environment, last] = &READS;
    let known: [(usize, &[u8]); 5] =
        [(at, &call), (grass.0, &grass.1), (terrain.0, &terrain.1), (environment.0, &environment.1), (last.0, &last.1)];
    unsafe { title_has(base, &known)? };
    READER_AT.store(base + READER, Release);
    unsafe { coroq_loader::call_site(base + at, &call, before_the_title_reads_them as *const () as usize) }
        .map_err(|e| format!("title+{at:#x}: {e}"))?;
    let _ = TABLE_AT.set(base + TABLE);
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "every object keeps the title's own distances";
    if !asked(std::env::var(SWITCH).ok().as_deref()) {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("object distances: not known for this build: {AS_BEFORE} ({SWITCH}={SMALLER})");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "object distances: terrain, environment and grass go to a simpler shape, or out, as near as the title has \
             them do on the smaller console ({SWITCH}={SMALLER})"
        ),
        Err(why) => tracing::warn!("object distances: {why}: {AS_BEFORE} ({SWITCH}={SMALLER})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{self, with_pages, write};
    use super::*;

    const PLACES: usize = 32;
    const FILL: usize = 0x5EF_EEE0;
    const COPY: usize = TABLE + 4 * PLACES;

    fn whole(base: usize, table: usize) -> [f32; PLACES] {
        std::array::from_fn(|place| unsafe { ((base + table) as *const f32).add(place).read_volatile() })
    }

    #[test]
    fn the_title_fills_its_table_with_these_distances_on_either_console() {
        title_image::assert_holds(CALLED.0, &CALLED.1);
        title_image::assert_aims(&[(READER, CALLED.0 + 1, 0)]);
        for (at, bytes, place) in READS {
            title_image::assert_holds(at, &bytes);
            title_image::assert_aims(&[(TABLE + 4 * place, at + 4, 0)]);
        }
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        assert_eq!(title_image::BUILD, IMAGE);
        let fill: extern "system" fn(u8) = unsafe { std::mem::transmute(base + FILL) };
        let [larger, smaller] = [0, 1].map(|smaller| {
            fill(smaller);
            whole(base, TABLE)
        });
        assert_eq!(PLACE.map(|place| larger[place]), LARGER_CONSOLE);
        assert_eq!(PLACE.map(|place| smaller[place]), SMALLER_CONSOLE);
        let apart: Vec<usize> = (0..PLACES).filter(|&place| larger[place] != smaller[place]).collect();
        assert_eq!(apart, PLACE);
        fill(0);
        let held = AtomicBool::new(false);
        assert_eq!(unsafe { keep(base + TABLE, true, &held) }, Found::Larger);
        assert_eq!(whole(base, TABLE), smaller, "as the title itself fills it on the smaller console");
        unsafe { keep(base + TABLE, false, &held) };
        assert_eq!(whole(base, TABLE).map(f32::to_bits), larger.map(f32::to_bits), "back to the bit");
    }

    fn a_title() -> usize {
        let base = with_pages(TABLE + 0x1000, &[0x80_D000..0x80_E000, 0x3E5_7000..0x3E5_8000, 0xA15_E000..0xA15_F000]);
        let put = |rva: usize, bytes: &[u8]| write(base + rva, bytes);
        put(CALLED.0 - 4, &[0x48, 0x83, 0xEC, 0x28]);
        put(CALLED.0, &CALLED.1);
        put(CALLED.0 + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
        READS.into_iter().for_each(|(at, bytes, _)| put(at, &bytes));
        let from = |at: usize, to: usize| (to as i32 - at as i32 - 4).to_le_bytes();
        let mut copies = vec![0x56, 0x57];
        for (lea, to) in [([0x48, 0x8D, 0x35], TABLE), ([0x48, 0x8D, 0x3D], COPY)] {
            copies.extend(lea);
            copies.extend(from(READER + copies.len(), to));
        }
        copies.extend([0xB9, PLACES as u8, 0, 0, 0, 0xF3, 0xA5, 0x5F, 0x5E, 0xC3]);
        put(READER, &copies);
        base
    }

    #[test]
    fn the_title_reads_the_smaller_consoles_distances_in_its_own_table() {
        let base = a_title();
        let fill = |distances: Distances| {
            for place in 0..PLACES {
                let at = PLACE.iter().position(|&one| one == place);
                write(base + TABLE + 4 * place, &at.map_or(1.0f32, |at| distances[at]).to_le_bytes());
            }
        };
        unsafe { place(base) }.expect("a title that is as it was read");
        let picture: extern "system" fn() = unsafe { std::mem::transmute(base + CALLED.0 - 4) };
        let read = |place: usize| whole(base, COPY)[place];
        picture();
        assert!((0..PLACES).all(|place| read(place) == 0.0), "a table not filled yet is left alone");
        for _ in 0..2 {
            fill(LARGER_CONSOLE);
            picture();
            assert_eq!(PLACE.map(read), SMALLER_CONSOLE);
            assert!((0..PLACES).filter(|place| !PLACE.contains(place)).all(|place| read(place) == 1.0));
        }
        let other = std::array::from_fn(|k| if k == 5 { 0.81 } else { LARGER_CONSOLE[k] });
        fill(other);
        picture();
        assert_eq!(PLACE.map(read), other);
    }

    #[test]
    fn it_only_ever_changes_the_distances_it_knows_and_gives_them_back() {
        assert_eq!(wanted(Found::Larger, true, false), Some(SMALLER_CONSOLE));
        assert_eq!(wanted(Found::Larger, true, true), Some(SMALLER_CONSOLE), "the title filled its table again");
        assert_eq!(wanted(Found::Smaller, false, true), Some(LARGER_CONSOLE));
        let left_alone = [
            (Found::Larger, false, false),
            (Found::Larger, false, true),
            (Found::Smaller, true, false),
            (Found::Smaller, true, true),
            (Found::Smaller, false, false),
        ];
        let others = [Found::Empty, Found::Other].into_iter();
        let others = others.flat_map(|found| [(found, true), (found, false)]);
        let others = others.flat_map(|(found, on)| [(found, on, false), (found, on, true)]);
        for (found, on, held) in left_alone.into_iter().chain(others) {
            assert_eq!(wanted(found, on, held), None, "{found:?} {on} {held}");
        }
        let near = std::array::from_fn(|k| f32::from_bits(LARGER_CONSOLE[k].to_bits() + u32::from(k == 11)));
        let known = [LARGER_CONSOLE, SMALLER_CONSOLE, [0.0; 12], near].map(found);
        assert_eq!(known, [Found::Larger, Found::Smaller, Found::Empty, Found::Other]);
    }

    #[test]
    fn it_is_off_unless_asked_by_name() {
        assert!([None, Some(""), Some("0"), Some("1"), Some("series-x")].iter().all(|value| !asked(*value)));
        assert!([Some("series-s"), Some(" Series-S ")].into_iter().all(asked));
    }
}

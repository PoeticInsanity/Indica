// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from Candy v1.5.1 source stand be98f993ba31daf14b76654d35b8aee0ebde0852
// (archive SHA-256 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936),
// where CandyBody was a local change ported from the VODKA / Vodka Continued build. Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better;
// those upstream credits are preserved. The isolated settings path is adapted to Indica's
// active profile graphics folder resolved by settings::graphics_folder() (beside graphics.json,
// never inside it); tests use a disposable directory under the system temp directory.

//! CandyBody: Lucia's and Jason's body shape (F10), ported from Candy / VODKA.
//!
//! The title's character rig has its own float inputs for the shape of a body ([`BODY`]) and a
//! setter for them. Each wanted part is kept at the character's own value plus the menu's offset,
//! on every body of theirs the title has. When the title writes its own value again, that value
//! is the new base. Nothing goes into a save: a part back at default gets the title's value back.
//!
//! [`tick`] runs on the title's thread at the start of every frame (`crate::settings::asking`).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI16, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// The build of the title the addresses below are of.
const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Region {
    Chest,
    Hips,
    Legs,
    Waist,
    Back,
    Arms,
    Neck,
}

impl Region {
    /// Percent all parts of a region may go together, so seams hold.
    fn total(self) -> u16 {
        match self {
            Region::Chest | Region::Hips => 20,
            Region::Neck => 10,
            _ => 15,
        }
    }
}

pub(crate) struct Part {
    pub key: &'static str,
    /// Whether Lucia's body has the input, and Jason's.
    pub on: [bool; 2],
    pub region: Region,
    pub limit: i16,
    /// The input that makes it more.
    more: u32,
    /// The one that makes it less; 0 where `more` goes both ways.
    less: u32,
}

const fn part(key: &'static str, on: [bool; 2], region: Region, limit: i16, more: u32, less: u32) -> Part {
    Part { key, on, region, limit, more, less }
}

pub(crate) const BODY: [Part; 36] = [
    part("bust_size", [true, true], Region::Chest, 20, 0x377b_0101, 0x48f9_0678),
    part("bust_height", [true, true], Region::Chest, 8, 0xf9bc_636e, 0x12b6_dd5f),
    part("bust_spacing", [true, true], Region::Chest, 8, 0xb3e7_142f, 0x36c8_00c8),
    part("bust_roundness", [true, false], Region::Chest, 10, 0x8a7d_0c78, 0),
    part("cleavage", [false, true], Region::Chest, 8, 0xf9dc_7b4c, 0xc771_7edf),
    part("chest_fat", [true, true], Region::Chest, 12, 0xfbc1_8785, 0x4716_4eb7),
    part("chest_muscle", [true, true], Region::Chest, 12, 0xf8ca_1901, 0),
    part("chest_height", [true, true], Region::Chest, 8, 0xa064_c82b, 0x9b89_a2b0),
    part("butt_size", [true, true], Region::Hips, 20, 0x5a50_2ae2, 0),
    part("butt_fat", [true, true], Region::Hips, 12, 0xb65f_7951, 0x1d70_bfc2),
    part("butt_muscle", [true, true], Region::Hips, 12, 0x2267_feeb, 0),
    part("hip_width", [true, false], Region::Hips, 10, 0x6c83_d62b, 0),
    part("hip_height", [true, true], Region::Hips, 8, 0xa64a_2b22, 0xee16_a69c),
    part("hip_fat", [true, true], Region::Hips, 12, 0x0978_bf99, 0x596b_89f1),
    part("hip_muscle", [true, true], Region::Hips, 12, 0xfc1a_aed3, 0),
    part("thigh_fat", [true, true], Region::Legs, 12, 0x525a_6395, 0x7636_ca63),
    part("thigh_muscle", [true, true], Region::Legs, 12, 0x9e37_dc2e, 0),
    part("calf_fat", [true, true], Region::Legs, 12, 0x4c92_b04a, 0xb392_5c52),
    part("calf_muscle", [true, true], Region::Legs, 12, 0x798a_a11f, 0),
    part("belly_fat", [true, true], Region::Waist, 12, 0xefc8_58c0, 0x74a5_940e),
    part("belly_roundness", [true, true], Region::Waist, 10, 0xa1ae_de2a, 0),
    part("belly_muscle", [true, true], Region::Waist, 12, 0x860a_629a, 0),
    part("waist_fat", [true, true], Region::Waist, 12, 0xb0c8_1e7f, 0x9ffe_c641),
    part("waist_muscle", [true, true], Region::Waist, 12, 0x3f08_8cd7, 0),
    part("back_fat", [true, true], Region::Back, 12, 0x722b_3991, 0xe794_22cf),
    part("back_muscle", [true, true], Region::Back, 12, 0x083e_8443, 0),
    part("shoulder_fat", [true, true], Region::Back, 12, 0x6d82_64ca, 0xfb03_9566),
    part("shoulder_muscle", [true, true], Region::Back, 12, 0xab82_da7b, 0),
    part("upper_arm_fat", [true, true], Region::Arms, 12, 0xc8a4_1369, 0x5a70_29e5),
    part("upper_arm_muscle", [true, true], Region::Arms, 12, 0x3765_7a6b, 0),
    part("biceps", [false, true], Region::Arms, 12, 0xc0fd_5915, 0),
    part("triceps", [true, true], Region::Arms, 12, 0xa981_e727, 0),
    part("forearm_fat", [true, true], Region::Arms, 12, 0x7e5f_130b, 0x49c5_ac98),
    part("forearm_muscle", [true, true], Region::Arms, 12, 0x33c4_e1ea, 0),
    part("neck_fat", [true, true], Region::Neck, 8, 0x3346_33c1, 0xefc4_dbff),
    part("neck_muscle", [true, true], Region::Neck, 8, 0x97d1_11cf, 0),
];
pub(crate) const NAMES: [&str; 2] = ["lucia", "jason"];

/// `entity_from_id(id) -> entity`, and the shape inputs' setter
/// `set_float_param(store, id, value)`, which takes the store's own lock.
const ENTITY_FROM_ID: usize = 0x04d9_fa40;
const ENTITY_FROM_ID_PROLOGUE: [u8; 16] =
    [0x48, 0x83, 0xec, 0x28, 0xe8, 0x17, 0, 0, 0, 0x48, 0x85, 0xc0, 0x74, 0x09, 0x48, 0x8b];
const SET_FLOAT_PARAM: usize = 0x04f9_5310;
const SET_FLOAT_PARAM_PROLOGUE: [u8; 16] =
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x58];

/// The pool of every person in the world.
const PED_POOL: u64 = 0x0abb_6918;
/// The component types on the way from a person to the rig's inputs.
const TYPE_OUTER: u64 = 0x0abc_3b18;
const TYPE_INNER: u64 = 0x099a_9fe8;
const TYPE_STORE: u64 = 0x0a95_df30;
/// The type tag of a shape input.
const FLOAT_INPUT: u32 = 0x2dee_fadd;

/// The story's body models: hers, hers as `player_lucia`, his.
const MODELS: [(u64, usize); 3] =
    [(0x6b13_b6b4_3f95_9856, 0), (0xa6b9_10d6_4a40_0959, 0), (0xfbf1_dae4_1545_b75d, 1)];

/// How far an input goes, whatever is asked.
const REACH: (f32, f32) = (-0.5, 1.5);
/// Frames between two looks for new bodies.
const LOOK_EVERY: u32 = 6;
/// Frames a write may take to show in the rig's values.
const IN_FLIGHT: u16 = 10;
/// Writes of one wanted value with no calm of [`CALM`] frames between them
/// after which the input is left to the title.
const TRIES: u8 = 45;
const CALM: u16 = 180;

const PARTS: usize = BODY.len();
/// Percent from the character's own body, by who and part.
static WANTED: [[AtomicI16; PARTS]; 2] = [const { [const { AtomicI16::new(0) }; PARTS] }; 2];
/// Something is wanted, or still to be put back.
static BUSY: AtomicBool = AtomicBool::new(false);
/// The title's base, 0 for a build this is not for.
static BASE: AtomicUsize = AtomicUsize::new(0);
/// For the menu: how many bodies of theirs are there ([`UNKNOWN`] while
/// nothing is wanted), and the parts theirs has.
static BODIES: [AtomicU8; 2] = [const { AtomicU8::new(UNKNOWN) }; 2];
const UNKNOWN: u8 = u8::MAX;
static HAS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn percent(who: usize, part: usize) -> i16 {
    WANTED[who][part].load(Ordering::Relaxed)
}

fn put(who: usize, part: usize, percent: i16) {
    WANTED[who][part].store(percent, Ordering::Relaxed);
    if percent != 0 {
        BUSY.store(true, Ordering::Release);
    }
}

/// How far `part` may go now, with what the other parts of its region already take.
pub(crate) fn limit(who: usize, part: usize) -> i16 {
    limit_in(part, |other| percent(who, other))
}

fn limit_in(part: usize, percent: impl Fn(usize) -> i16) -> i16 {
    let own = &BODY[part];
    let others = (0..PARTS).filter(|&k| k != part && BODY[k].region == own.region);
    let used: u16 = others.map(|k| percent(k).unsigned_abs()).sum();
    own.limit.min(own.region.total().saturating_sub(used) as i16)
}

/// The file is there and could not be read: never written over.
static UNREAD: AtomicBool = AtomicBool::new(false);

/// The isolated CandyBody file beside `graphics.json` in the active Indica profile's graphics
/// folder; tests use a disposable directory under the system temp directory.
pub(crate) fn file() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        if cfg!(test) {
            return std::env::temp_dir().join(format!("coroq-candybody-{}", std::process::id())).join("candybody.ini");
        }
        crate::settings::graphics_folder().join("candybody.ini")
    })
}

/// The lines `lucia_bust_size = 20%` of the file, as in VODKA's `[candybody]`.
fn parse(text: &str) -> [[i16; PARTS]; 2] {
    let mut all = [[0; PARTS]; 2];
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or_default();
        let Some((key, value)) = line.split_once('=') else { continue };
        let Some((who, name)) = NAMES.iter().enumerate().find_map(|(who, n)| Some((who, key.trim().strip_prefix(n)?.strip_prefix('_')?)))
        else {
            continue;
        };
        let Some(part) = BODY.iter().position(|p| p.key == name && p.on[who]) else { continue };
        let Ok(percent) = value.trim().trim_end_matches('%').parse::<i16>() else { continue };
        let limit = limit_in(part, |k| all[who][k]);
        all[who][part] = percent.clamp(-limit, limit);
    }
    all
}

fn text(all: &[[i16; PARTS]; 2]) -> String {
    let mut out = String::from("; CandyBody (F10): offsets from each character's own body.\n[candybody]\n");
    for (who, name) in NAMES.iter().enumerate() {
        for (part, percent) in all[who].iter().enumerate().filter(|(_, percent)| **percent != 0) {
            out.push_str(&format!("{name}_{} = {percent}%\n", BODY[part].key));
        }
    }
    out
}

pub(crate) fn load() {
    let path = file();
    match crate::settings::read_patiently(path) {
        Ok(text) => {
            let all = parse(&text);
            for (who, parts) in all.iter().enumerate() {
                parts.iter().enumerate().for_each(|(part, &percent)| put(who, part, percent));
            }
            tracing::info!("CandyBody: {} values from {}", all.iter().flatten().filter(|p| **p != 0).count(), path.display());
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => {
            UNREAD.store(true, Ordering::Relaxed);
            tracing::warn!("CandyBody: {} not read ({e})", path.display());
        }
    }
}

/// Takes the menu's `changes` (part, percent) of one character and keeps them in the file.
pub(crate) fn change(who: usize, changes: &[(usize, i16)]) -> io::Result<()> {
    if UNREAD.load(Ordering::Relaxed) {
        return Err(io::Error::other("the file could not be read at the start"));
    }
    let mut all: [[i16; PARTS]; 2] = std::array::from_fn(|who| std::array::from_fn(|part| percent(who, part)));
    changes.iter().for_each(|&(part, percent)| all[who][part] = percent);
    crate::settings::replace_file(file(), text(&all))?;
    changes.iter().for_each(|&(part, percent)| put(who, part, percent));
    Ok(())
}

pub(crate) fn hooked() -> bool {
    cfg!(any(test, feature = "overlay-shot")) || BASE.load(Ordering::Acquire) != 0
}

/// The text that says why a part does nothing now.
pub(crate) fn status(who: usize, part: usize) -> Option<&'static str> {
    if BODIES[who].load(Ordering::Relaxed) == 0 {
        return Some("candybody.waiting");
    }
    let has = HAS[who].load(Ordering::Relaxed);
    if has != 0 && has & (1 << part) == 0 {
        return Some("candybody.missing");
    }
    let limit = limit(who, part);
    (limit < BODY[part].limit && percent(who, part).abs() == limit).then_some("candybody.limit")
}

/// Makes [`tick`] work for the build it was made for.
pub fn install_for(blake3_hex: &str, base: usize) {
    if !blake3_hex.eq_ignore_ascii_case(BUILD) {
        tracing::info!("body shape: off (another build)");
        return;
    }
    for (rva, expected) in [(ENTITY_FROM_ID, ENTITY_FROM_ID_PROLOGUE), (SET_FLOAT_PARAM, SET_FLOAT_PARAM_PROLOGUE)] {
        if peek::<[u8; 16]>((base + rva) as u64) != Some(expected) {
            tracing::warn!("body shape: off ({rva:#x} is not the function expected)");
            return;
        }
    }
    BASE.store(base, Ordering::Release);
    tracing::info!("body shape: ready");
}

/// One input of one body.
#[derive(Debug)]
struct Held {
    /// The title's own value.
    base: f32,
    /// Our last write, and what stood there before it.
    last: f32,
    seen: f32,
    delta: f32,
    /// Frames since the write.
    age: u16,
    tries: u8,
}

fn same(a: f32, b: f32) -> bool {
    (a - b).abs() < 5e-4
}

impl Held {
    fn new(own: f32) -> Self {
        Held { base: own, last: own, seen: own, delta: 0.0, age: 0, tries: 0 }
    }

    /// What to write now that the input stands at `current` and is wanted
    /// `delta` from the title's own value.
    fn step(&mut self, current: f32, delta: f32) -> Option<f32> {
        self.age = self.age.saturating_add(1);
        if delta != self.delta {
            self.delta = delta;
            self.tries = 0;
        }
        let between = current > self.seen.min(self.last) - 5e-4 && current < self.seen.max(self.last) + 5e-4;
        if same(current, self.last) {
            self.seen = self.last;
            if self.age > CALM {
                self.tries = 0;
            }
        } else if !between {
            // Neither ours nor what stood there: the title wrote its own.
            self.base = current;
        } else if self.age < IN_FLIGHT {
            return None;
        }
        let target = if delta == 0.0 {
            self.base
        } else {
            (self.base + delta).clamp(REACH.0.min(self.base), REACH.1.max(self.base))
        };
        if same(current, target) {
            (self.last, self.seen) = (current, current);
            return None;
        }
        if self.tries >= TRIES {
            return None;
        }
        self.tries += 1;
        self.age = 0;
        self.seen = current;
        self.last = target;
        Some(target)
    }

    /// Back at the title's own value, with no write of ours under way.
    fn done(&self, current: f32) -> bool {
        self.delta == 0.0 && same(self.last, self.base) && same(current, self.last)
    }
}

/// How far an input is wanted from the title's value: an input that makes a
/// part more or less takes its own direction, one alone takes both.
fn offsets(part: usize, percent: i16) -> [(u32, f32); 2] {
    let (def, d) = (&BODY[part], f32::from(percent) / 100.0);
    if def.less == 0 {
        return [(def.more, d), (0, 0.0)];
    }
    [(def.more, d.max(0.0)), (def.less, (-d).max(0.0))]
}

#[derive(Default)]
struct Body {
    who: usize,
    held: HashMap<u32, Held>,
}

#[derive(Default)]
struct Bodies {
    frame: u32,
    /// By the person's address and entity.
    of: HashMap<(u64, u32), Body>,
}

static STATE: Mutex<Option<Bodies>> = Mutex::new(None);

/// Reads the title's memory through the kernel: an address that is not there
/// gives `None` instead of a fault.
fn peek_into(at: u64, to: *mut u8, len: usize) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut done = 0;
    // SAFETY: `to` has `len` bytes (the callers); the kernel checks `at`.
    at >= 0x1_0000
        && unsafe { ReadProcessMemory(GetCurrentProcess(), at as _, to.cast(), len, &mut done) } != 0
        && done == len
}

/// Only for integers, floats and arrays of them.
fn peek<T: Copy + Default>(at: u64) -> Option<T> {
    let mut value = T::default();
    peek_into(at, (&raw mut value).cast(), size_of::<T>()).then_some(value)
}

fn peek_vec<T: Copy + Default>(at: u64, n: usize) -> Option<Vec<T>> {
    let mut values = vec![T::default(); n];
    peek_into(at, values.as_mut_ptr().cast(), n * size_of::<T>()).then_some(values)
}

/// Whose body the person at `ped` has, if Lucia's or Jason's, and its entity.
fn who(ped: u64) -> Option<(u32, usize)> {
    let model = peek::<u64>(peek::<u64>(ped + 0x20)? + 0x60)?;
    let &(_, who) = MODELS.iter().find(|m| m.0 == model)?;
    Some((peek::<u32>(ped + 0x9c)?, who))
}

/// The persons with a body of Lucia's or Jason's: address, entity, who.
fn look(base: u64) -> Option<Vec<(u64, u32, usize)>> {
    let pool = peek::<u64>(base + PED_POOL)?;
    let storage = peek::<u64>(pool)?;
    let [stride, capacity] = peek::<[u32; 2]>(pool + 8)?;
    let slots = peek::<u64>(pool + 0x28)?;
    let mask = peek::<u32>(pool + 0x30)?;
    if mask == 0 || capacity > 16384 || !(0x100..=0x4000).contains(&stride) {
        return None;
    }
    let mut found = Vec::new();
    for (i, slot) in peek_vec::<u32>(slots, capacity as usize)?.into_iter().enumerate() {
        if slot & mask != mask {
            continue;
        }
        let ped = storage + i as u64 * u64::from(stride);
        if let Some((entity, who)) = who(ped) {
            found.push((ped, entity, who));
        }
    }
    Some(found)
}

/// The component of `kind` of the object at `at`.
fn component(at: u64, kind: u8) -> Option<u64> {
    let slots = peek::<[u8; 6]>(at + 0x18 + u64::from(kind) * 6)?;
    let slot = slots.into_iter().find(|&s| s != 0x1e)?;
    peek::<u64>(at + 0xa0 + u64::from(slot) * 8).filter(|&c| c != 0)
}

/// The rig inputs of entity `entity`.
fn store(base: u64, entity: u32) -> Option<u64> {
    // SAFETY: checked at `install_for`; on the title's own frame thread.
    let from_id: extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(base as usize + ENTITY_FROM_ID) };
    let outer = component(from_id(entity), peek(base + TYPE_OUTER)?)?;
    let inner = component(peek(outer + 8)?, peek(base + TYPE_INNER)?)?;
    let stores = peek::<u64>(inner + 0x18)?;
    let at = peek::<u8>(stores + 0xc0 + u64::from(peek::<u8>(base + TYPE_STORE)?))?;
    if at == 0xff {
        return None;
    }
    peek::<u64>(stores + 0x10 + u64::from(at) * 8).filter(|&s| s != 0)
}

/// The shape inputs of a rig, with their values.
fn values(store: u64) -> Option<HashMap<u32, f32>> {
    let (list, count) = (peek::<u64>(store + 0x20)?, peek::<u32>(store + 0x50)?);
    if count == 0 || count > 50_000 {
        return None;
    }
    // Each entry: id, type, two bytes, its place among the values.
    let places: Vec<(u32, usize)> = peek_vec::<[u32; 3]>(list, count as usize)?
        .into_iter()
        .filter(|e| e[1] == FLOAT_INPUT && BODY.iter().any(|p| p.more == e[0] || p.less == e[0]))
        .map(|e| (e[0], (e[2] >> 16) as usize))
        .collect();
    let last = places.iter().map(|p| p.1).max()?;
    let values = peek_vec::<f32>(peek(store + 0x68)?, last + 1)?;
    Some(places.into_iter().map(|(id, at)| (id, values[at])).filter(|v| v.1.is_finite()).collect())
}

impl Body {
    fn tick(&mut self, base: u64, entity: u32) {
        if self.held.is_empty() && WANTED[self.who].iter().all(|w| w.load(Ordering::Relaxed) == 0) {
            return;
        }
        let Some(store) = store(base, entity) else { return };
        // The setter does nothing while this says no.
        if peek::<u8>(store + 0xe8) != Some(1) {
            return;
        }
        let Some(values) = values(store) else { return };
        // SAFETY: as `from_id`'s.
        let set_param: extern "system" fn(u64, u32, f32) =
            unsafe { std::mem::transmute(base as usize + SET_FLOAT_PARAM) };
        let mut has = 0;
        for part in 0..PARTS {
            let percent = WANTED[self.who][part].load(Ordering::Relaxed);
            for (id, delta) in offsets(part, percent) {
                if id == 0 { continue }
                let Some(&current) = values.get(&id) else { continue };
                has |= 1u64 << part;
                if delta == 0.0 && !self.held.contains_key(&id) {
                    continue;
                }
                let held = self.held.entry(id).or_insert_with(|| Held::new(current));
                if held.tries == 1 && held.seen != held.last && same(current, held.last) {
                    tracing::info!("CandyBody: {} confirmed", BODY[part].key);
                }
                if let Some(value) = held.step(current, delta) {
                    if held.tries == TRIES {
                        tracing::warn!("body shape: the game keeps {} itself, left to it", BODY[part].key);
                    }
                    set_param(store, id, value);
                } else if held.done(current) {
                    self.held.remove(&id);
                }
            }
        }
        HAS[self.who].store(has, Ordering::Relaxed);
    }
}

/// Once a frame, on the title's thread.
pub(crate) fn tick() {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !BUSY.load(Ordering::Acquire) {
        return;
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_default();
    if state.frame.is_multiple_of(LOOK_EVERY) {
        // An unreadable pool is not an empty pool. Keep the original values and retry.
        let Some(found) = look(base as u64) else { return };
        state.of.retain(|&(ped, entity), body| found.contains(&(ped, entity, body.who)));
        for (n, bodies) in BODIES.iter().enumerate() {
            let there = found.iter().filter(|f| f.2 == n).count() as u8;
            if bodies.swap(there, Ordering::Relaxed) != there {
                tracing::info!("body shape: {there} of {}", ["Lucia", "Jason"][n]);
            }
        }
        for (ped, entity, who) in found {
            state.of.entry((ped, entity)).or_insert_with(|| Body { who, ..Body::default() });
        }
    }
    state.frame = state.frame.wrapping_add(1);
    for (&(ped, entity), body) in &mut state.of {
        // Gone since the last look: its entity may be someone else's now.
        if who(ped) == Some((entity, body.who)) {
            body.tick(base as u64, entity);
        }
    }
    if state.of.values().all(|b| b.held.is_empty()) {
        // Idle again, unless a value was set meanwhile.
        BUSY.swap(false, Ordering::SeqCst);
        if WANTED.iter().flatten().any(|w| w.load(Ordering::Acquire) != 0) {
            BUSY.store(true, Ordering::Release);
        } else {
            HAS.iter().for_each(|h| h.store(0, Ordering::Relaxed));
            BODIES.iter().for_each(|b| b.store(UNKNOWN, Ordering::Relaxed));
            *state = Bodies::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body as the title keeps it: a write shows one frame later.
    struct Rig {
        value: f32,
        next: Option<f32>,
        held: Held,
        writes: usize,
    }

    impl Rig {
        fn new(own: f32) -> Self {
            Rig { value: own, next: None, held: Held::new(own), writes: 0 }
        }

        fn run(&mut self, delta: f32, frames: usize) {
            for _ in 0..frames {
                let write = self.held.step(self.value, delta);
                self.writes += usize::from(write.is_some());
                self.value = self.next.take().unwrap_or(self.value);
                self.next = write;
            }
        }
    }

    #[test]
    fn a_part_follows_the_slider_and_goes_back_to_the_characters_own() {
        let mut rig = Rig::new(0.4);
        rig.run(0.35, 5);
        assert!(same(rig.value, 0.75));
        // Dragged through many values, one after the other while one is still under way.
        for step in 0..100 {
            rig.run(step as f32 / 100.0, 1);
        }
        rig.run(0.2, 5);
        assert!(same(rig.value, 0.6), "{rig:?}", rig = rig.held);
        rig.run(0.0, 5);
        assert!(same(rig.value, 0.4) && rig.held.done(rig.value));
        // Back to the own body while the write is still under way.
        rig.run(0.5, 1);
        for _ in 0..6 {
            rig.run(0.0, 1);
            assert!(!rig.held.done(rig.value) || (rig.next.is_none() && same(rig.value, 0.4)));
        }
        assert!(same(rig.value, 0.4) && rig.held.done(rig.value));
        // Past the reach: at its end, and back all the same.
        rig.run(1.5, 5);
        assert!(same(rig.value, 1.5));
        rig.run(0.0, 5);
        assert!(same(rig.value, 0.4));
    }

    #[test]
    fn the_games_new_value_is_the_new_base() {
        let mut rig = Rig::new(0.2);
        rig.run(0.5, 400);
        assert_eq!(rig.writes, 1, "a value that stays is written once");
        rig.value = 0.1; // New clothes.
        rig.run(0.5, 5);
        assert!(same(rig.value, 0.6));
        rig.value = 0.1; // The same again, back at what stood there before.
        rig.run(0.5, 5);
        assert!(same(rig.value, 0.6));
        rig.run(0.0, 5);
        assert!(same(rig.value, 0.1));
    }

    #[test]
    fn an_input_the_game_will_not_give_up_is_left_to_it() {
        let mut held = Held::new(0.3);
        let writes = (0..5000).filter(|_| held.step(0.3, 0.5).is_some()).count();
        assert_eq!(writes, usize::from(TRIES));
        assert!(same(held.base, 0.3));
        // A limit of the title's own below ours is not taken for its value.
        let mut held = Held::new(0.3);
        held.step(0.3, 1.0);
        for _ in 0..5000 {
            held.step(1.0, 1.0);
        }
        assert!(same(held.base, 0.3));
        assert_eq!(held.step(1.0, 0.0), Some(0.3));
    }

    #[test]
    fn each_direction_has_its_input() {
        let part = |key: &str| BODY.iter().position(|p| p.key == key).unwrap();
        let bust = part("bust_size");
        assert_eq!(offsets(bust, 40), [(0x377b_0101, 0.4), (0x48f9_0678, 0.0)]);
        assert_eq!(offsets(bust, -40), [(0x377b_0101, 0.0), (0x48f9_0678, 0.4)]);
        assert_eq!(offsets(part("butt_size"), -40)[0], (0x5a50_2ae2, -0.4));
        assert!(PARTS <= 64, "a bit each in HAS");
    }

    #[test]
    fn the_file_holds_vodkas_lines_and_their_limits() {
        let at = |key: &str| BODY.iter().position(|p| p.key == key).unwrap();
        let vodka = "[candybody]\r\nlucia_bust_size = 20%\r\njason_bust_size = 20%\r\nlucia_butt_size = -10%\r\n\
                     lucia_butt_fat = -5%\r\nlucia_butt_muscle = -4%\r\nlucia_hip_width = -1% ; note\r\n";
        let all = parse(vodka);
        assert_eq!([all[0][at("bust_size")], all[1][at("bust_size")]], [20, 20]);
        assert_eq!(["butt_size", "butt_fat", "butt_muscle", "hip_width"].map(|k| all[0][at(k)]), [-10, -5, -4, -1]);
        assert_eq!(all.iter().flatten().filter(|p| **p != 0).count(), 6);
        assert_eq!(parse(&text(&all)), all);
        let over = parse("lucia_bust_size = 16%\nlucia_bust_spacing = -8%\nlucia_butt_size = 150%\njason_hip_width = 5%\nx = 1%\nlucia_");
        assert_eq!(["bust_size", "bust_spacing", "butt_size"].map(|k| over[0][at(k)]), [16, -4, 20]);
        assert!(over[1].iter().all(|p| *p == 0), "his body has no hip width");
    }

    #[test]
    fn every_part_is_there_once_with_texts() {
        for (i, part) in BODY.iter().enumerate() {
            assert!(BODY[..i].iter().all(|p| p.key != part.key && p.more != part.more), "{}", part.key);
            for key in [format!("candybody.{}", part.key), format!("candybody.{}.help", part.key)] {
                assert!(crate::settings::text_in_every_language(&key), "{key}");
            }
        }
    }

    #[test]
    fn the_body_page_who_reset_and_status_texts_exist_in_all_nine_languages() {
        for key in [
            "menu.tab.candybody", "candybody.who", "candybody.who.help", "candybody.who.lucia",
            "candybody.who.jason", "candybody.reset", "candybody.reset.help", "candybody.reset.again",
            "candybody.reset.done", "candybody.limit", "candybody.waiting", "candybody.missing",
        ] {
            assert!(crate::settings::text_in_every_language(key), "{key}");
        }
        for part in ["chest", "hips", "legs", "waist", "back", "arms", "neck"] {
            for key in [format!("candybody.part.{part}"), format!("candybody.part.{part}.help")] {
                assert!(crate::settings::text_in_every_language(&key), "{key}");
            }
        }
    }
}

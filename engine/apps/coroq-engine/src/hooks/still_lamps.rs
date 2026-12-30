// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Acquire, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;

use super::title_has;

mod nearly;
mod same_map;
mod told;

use same_map::Who;
use told::Told;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_STILL_LAMPS";

const PUSHES: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];
const VIEWS_ENTRY: [u8; 13] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x89, 0xE5];
const DRAW_ENTRY: [u8; 12] = [0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x63, 0x81, 0x2C, 0x16, 0x00, 0x00];
const SORT: usize = 0x25F_C3D0;
const VIEWS: usize = 0xC6_30B0;
const DRAW: usize = 0x200_E910;
const GIVEN: usize = 0x183_D000;
const KNOWN: [(usize, &[u8]); 7] = [
    (SORT, &PUSHES),
    (SORT + PUSHES.len(), &[0x48, 0x81, 0xEC, 0xD8, 0x00, 0x00, 0x00]),
    (VIEWS, &VIEWS_ENTRY),
    (VIEWS + VIEWS_ENTRY.len(), &[0x44, 0x0F, 0xB7, 0x71, 0x08]),
    (DRAW, &DRAW_ENTRY),
    (GIVEN, &PUSHES),
    (GIVEN + PUSHES.len(), &[0x48, 0x81, 0xEC, 0x48, 0x0A, 0x00, 0x00]),
];

const LAMPS: usize = 20;
const IN_ORDER: usize = 0x84C_E040;
const SHEETS: usize = 0x84B_E240;
const PLACES: usize = 0x84C_57C0;
const PLACE_LEN: usize = 0x150;
const PLACE_MARKS: usize = 0x14B;
const PLACE_MARKS_READ: u8 = 0x50;
const PICTURES: usize = 0xABB_EF44;

const NOT_IN_THE_MAP: [Range<usize>; 2] = [0xE8..0xF0, 0x108..0x118];
const FACES: usize = 0x11C;
const SOFTENED: u32 = 0x200;
const LEFT_OUT: (usize, Range<usize>, usize) = (0x16C, 0x170..0x238, 8);
const PLANES: (usize, Range<usize>, usize) = (0x2E0, 0x260..0x2E0, 16);
const LAMP: usize = 0x238;
const MARKS: usize = 0x240;
const PLACE: usize = 0x244;
const MAP: usize = 0x246;
const TO_DRAW: u32 = 1;
const FIRST_MAP: usize = 0x54;

const SLOT: usize = 0x162C;
const KEPT_PART: usize = 0x1620;
const AS_IT_WAS: u8 = 2;

const FACES_OF_A_LAMP: usize = 6;
const LISTS_OF_A_FACE: usize = 22;
const BUILDING: u16 = 0x10;
const WHAT_IT_IS: usize = 0x125;
const LAID: u8 = 1;
const TREE: u8 = 4;
const KIND: usize = 0x138;
const SHOWN: [usize; 10] = [0x20, 0x40, 0x48, 0x50, 0x58, 0x60, 0x68, 0x70, 0x78, 0x90];
const A_TURN: u32 = 16;

static SORT_BODY: AtomicUsize = AtomicUsize::new(0);
static VIEWS_BODY: AtomicUsize = AtomicUsize::new(0);
static DRAW_BODY: AtomicUsize = AtomicUsize::new(0);
static GIVEN_BODY: AtomicUsize = AtomicUsize::new(0);
static TITLE: OnceLock<Title> = OnceLock::new();
static ON: Turns = Turns::of(SWITCH);
static SEEN: [Mutex<Option<Sight>>; LAMPS] = [const { Mutex::new(None) }; LAMPS];
static HELD: Mutex<Held> = Mutex::new(Held::new());
static SPENT_NS: AtomicU64 = AtomicU64::new(0);

#[repr(C)]
struct Order {
    _first: usize,
    lists: usize,
    view: usize,
}

#[repr(C)]
struct List {
    room: u32,
    count: u32,
    entries: *const Entry,
    _rest: [u64; 4],
}

#[repr(C)]
struct Entry {
    object: usize,
    handle: usize,
    _place: u16,
    marks: u16,
    flags: u32,
    _distance: f32,
    fades: u16,
    detail: u16,
}

const _: () = assert!(size_of::<List>() == 0x30 && size_of::<Entry>() == 0x20 && size_of::<Sheet>() == 0x2F0);

unsafe fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

fn mixed(all: u64, word: u64) -> u64 {
    (all ^ word).wrapping_mul(0xFF51_AFD7_ED55_8CCD).rotate_left(31)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Sheet([u32; 0xBC]);

impl Sheet {
    fn half(&self, at: usize) -> i16 {
        (self.0[at / 4] >> (8 * (at % 4))) as u16 as i16
    }

    fn lamp(&self) -> [u32; 2] {
        [self.0[LAMP / 4], self.0[LAMP / 4 + 1]]
    }

    fn faces(&self) -> u8 {
        self.0[FACES / 4] as u8
    }

    fn to_draw(&self) -> bool {
        self.0[MARKS / 4] & TO_DRAW != 0
    }

    fn place(&self) -> Option<usize> {
        usize::try_from(self.half(PLACE)).ok()
    }

    fn map(&self) -> Option<usize> {
        usize::try_from(self.half(MAP)).ok()?.checked_sub(FIRST_MAP).filter(|&map| map < LAMPS)
    }

    fn as_drawn(mut self) -> Sheet {
        for unused in NOT_IN_THE_MAP {
            self.0[unused.start / 4..unused.end / 4].fill(0);
        }
        for (count, range, each) in [LEFT_OUT, PLANES] {
            let used = (self.0[count / 4] as usize).saturating_mul(each).min(range.len());
            self.0[(range.start + used) / 4..range.end / 4].fill(0);
        }
        self.0[FACES / 4] &= !(0xFF | SOFTENED);
        self.0[MARKS / 4] &= !TO_DRAW;
        self
    }

    fn differs_at(&self, other: &Sheet) -> Option<usize> {
        self.0.iter().zip(&other.0).position(|(a, b)| a != b).map(|word| 4 * word)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Awake {
    Tree,
    Alive(u8),
}

type Things = Result<[u64; FACES_OF_A_LAMP], Awake>;

#[derive(Clone, Copy)]
struct Sight {
    things: Things,
    kept_again: bool,
    times: u32,
}

impl Entry {
    unsafe fn awake(&self) -> Option<Awake> {
        let what: u8 = unsafe { read(self.handle + WHAT_IT_IS) };
        match () {
            () if what & TREE != 0 => Some(Awake::Tree),
            () if what & LAID == 0 && self.marks & BUILDING == 0 => Some(Awake::Alive(unsafe { read(self.handle + KIND) })),
            () => None,
        }
    }

    unsafe fn mixed(&self, list: usize) -> u64 {
        let told = u64::from(self.marks) | u64::from(self.detail) << 16 | u64::from(self.fades) << 32 | (list as u64) << 48;
        let named = [self.object as u64, self.handle as u64, u64::from(self.flags), told].into_iter().fold(0x9E37_79B9, mixed);
        SHOWN.into_iter().fold(named, |all, at| mixed(all, unsafe { read(self.object + at) }))
    }
}

impl List {
    unsafe fn entries(&self) -> &[Entry] {
        let count = self.count.min(self.room) as usize;
        if count == 0 || self.entries.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(self.entries, count) } }
    }
}

unsafe fn things(lists: *const List, faces: u8, placed: bool) -> Things {
    let mut all = [0u64; FACES_OF_A_LAMP];
    let drawn = |entry: &&Entry| entry.object != 0 && entry.handle != 0 && (!placed || entry.marks & BUILDING == 0);
    for (face, all) in all.iter_mut().enumerate().filter(|(face, _)| faces >> face & 1 == 1) {
        for list in 0..LISTS_OF_A_FACE {
            let entries = unsafe { (&*lists.add(face * LISTS_OF_A_FACE + list)).entries() };
            for entry in entries.iter().filter(drawn) {
                if let Some(awake) = unsafe { entry.awake() } {
                    return Err(awake);
                }
                *all = all.wrapping_add(unsafe { entry.mixed(list) });
            }
        }
    }
    Ok(all)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Why {
    New,
    Changed(usize),
    Faces,
    Kept,
    Awake(Awake),
    Things,
    Again,
    Turn,
    First,
    Unseen,
}

#[derive(Clone, Copy)]
struct Made {
    sheet: Sheet,
    faces: u8,
    place_marks: u8,
    things: Things,
    twice: bool,
    nearly_twice: [bool; nearly::WAYS],
}

impl Made {
    fn stands(&self, now: &Made) -> Result<(), Why> {
        if self.sheet.lamp() != now.sheet.lamp() {
            return Err(Why::New);
        }
        if let Some(at) = self.sheet.differs_at(&now.sheet) {
            return Err(Why::Changed(at));
        }
        if self.place_marks != now.place_marks {
            return Err(Why::Kept);
        }
        if now.faces & !self.faces != 0 {
            return Err(Why::Faces);
        }
        let things = now.things.map_err(Why::Awake)?;
        let same = |made: &[u64; FACES_OF_A_LAMP]| (0..FACES_OF_A_LAMP).all(|k| now.faces >> k & 1 == 0 || made[k] == things[k]);
        if self.things.as_ref().is_ok_and(same) { Ok(()) } else { Err(Why::Things) }
    }
}

fn why(before: Option<&Made>, map: usize, now: &Made, sight: Option<Sight>, picture: u32) -> Result<(), Why> {
    let sight = sight.filter(|sight| sight.times == 1).ok_or(Why::Unseen)?;
    let before = before.ok_or(Why::New)?;
    before.stands(now)?;
    match () {
        () if sight.kept_again => Err(Why::Kept),
        () if !before.twice => Err(Why::Again),
        () if picture % A_TURN == map as u32 % A_TURN => Err(Why::Turn),
        () => Ok(()),
    }
}

#[derive(Clone, Copy)]
struct Asked {
    sheet_at: usize,
    map: usize,
    made: Made,
    why: Result<(), Why>,
    nearly_rests: [bool; nearly::WAYS],
}

struct Held {
    maps: [Option<Made>; LAMPS],
    asked: [Option<Asked>; LAMPS],
    last: [Option<Who>; LAMPS],
    spared: usize,
    told: Option<Told>,
}

impl Held {
    const fn new() -> Held {
        Held { maps: [None; LAMPS], asked: [None; LAMPS], last: [None; LAMPS], spared: 0, told: None }
    }

    fn why(&self, map: usize, now: &Made, sight: Option<Sight>, picture: u32) -> Result<(), Why> {
        why(self.maps[map].as_ref(), map, now, sight, picture)
    }

    fn settle(&mut self, mut rests: impl FnMut(usize)) {
        let others = self.asked[1..].iter().flatten().any(|asked| asked.why.is_err());
        if let Some(first) = self.asked[0].as_mut().filter(|first| others && first.why.is_ok()) {
            first.why = Err(Why::First);
        }
        for asked in &mut self.asked {
            match asked {
                Some(Asked { map, why: Err(_), .. }) => self.maps[*map] = None,
                Some(resting) => {
                    rests(resting.sheet_at);
                    *asked = None;
                }
                None => {}
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Title(usize);

impl Title {
    unsafe fn sheet_at(self, slot: usize) -> Option<usize> {
        let rank: i32 = unsafe { read(self.0 + IN_ORDER + 4 * slot) };
        let rank = usize::try_from(rank).ok().filter(|&rank| rank < LAMPS)?;
        Some(self.0 + SHEETS + rank * size_of::<Sheet>())
    }

    unsafe fn look(self, order: &Order) {
        let Some(slot) = (unsafe { slot_of(order.view) }) else { return };
        let Some(sheet) = (unsafe { self.sheet_at(slot) }) else { return };
        let placed = unsafe { read::<i16>(sheet + PLACE) } >= 0;
        let [kept, changed]: [u8; 2] = unsafe { read(order.view + KEPT_PART) };
        let things = unsafe { things((order.lists + 0x20) as *const List, read(sheet + FACES), placed) };
        let kept_again = placed && (kept != AS_IT_WAS || changed & 1 != 0);
        let mut seen = lock(&SEEN[slot]);
        let times = seen.map_or(0, |sight| sight.times) + 1;
        *seen = Some(Sight { things, kept_again, times });
    }

    unsafe fn asked(self, held: &Held, slot: usize, picture: u32) -> Option<Asked> {
        let sight = lock(&SEEN[slot]).take();
        let sheet_at = unsafe { self.sheet_at(slot) }?;
        let sheet: Sheet = unsafe { read(sheet_at) };
        let map = sheet.map().filter(|_| sheet.to_draw())?;
        let place_marks = |place: usize| unsafe { read::<u8>(self.0 + PLACES + place * PLACE_LEN + PLACE_MARKS) };
        let mut made = Made {
            sheet: sheet.as_drawn(),
            faces: sheet.faces(),
            place_marks: sheet.place().filter(|&place| place < FIRST_MAP).map_or(0, place_marks) & PLACE_MARKS_READ,
            things: sight.map_or(Err(Awake::Tree), |sight| sight.things),
            twice: false,
            nearly_twice: [false; nearly::WAYS],
        };
        if let Some(before) = &held.maps[map] {
            (made.twice, made.nearly_twice) = (before.stands(&made).is_ok(), before.nearly_stands(&made));
        }
        let why = held.why(map, &made, sight, picture);
        Some(Asked { sheet_at, map, made, why, nearly_rests: held.nearly_rests(map, &made, sight, picture) })
    }

    unsafe fn settles(self, held: &mut Held) {
        let picture = unsafe { read(self.0 + PICTURES) };
        for slot in 0..LAMPS {
            held.asked[slot] = unsafe { self.asked(held, slot, picture) };
        }
        let more_would_rest = held.more_would_rest();
        let mut resting = 0;
        held.settle(|sheet| {
            let marks = (sheet + MARKS) as *mut u32;
            unsafe { marks.write(marks.read() & !TO_DRAW) };
            resting += 1;
        });
        let told = held.told.get_or_insert_with(|| Told::new(Instant::now()));
        told.picture(resting, std::mem::take(&mut held.spared), held.asked.iter().flatten().filter_map(|asked| asked.why.err()));
        told.nearly(more_would_rest);
        if let Some(line) = told.when_due(Instant::now(), &SPENT_NS) {
            tracing::info!("{line}");
        }
    }
}

unsafe fn slot_of(view: usize) -> Option<usize> {
    usize::try_from(unsafe { read::<i32>(view + SLOT) }).ok().filter(|&slot| slot < LAMPS)
}

extern "system" fn sorted(order: *const Order, views: u64) {
    let original: extern "system" fn(*const Order, u64) = unsafe { std::mem::transmute(SORT_BODY.load(Acquire)) };
    original(order, views);
    let Some(title) = TITLE.get().filter(|_| ON.on()) else { return };
    let began = Instant::now();
    unsafe { title.look(&*order) };
    SPENT_NS.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
}

extern "system" fn given(lamps: usize) {
    if let Some(title) = TITLE.get() {
        let mut held = lock(&HELD);
        if ON.on() {
            held.spared = unsafe { title.gives_the_same_maps(&mut held.last) };
        } else {
            held.last.fill(None);
        }
    }
    let original: extern "system" fn(usize) = unsafe { std::mem::transmute(GIVEN_BODY.load(Acquire)) };
    original(lamps);
}

extern "system" fn before_the_views(views: usize) {
    if let Some(title) = TITLE.get() {
        let mut held = lock(&HELD);
        if ON.on() {
            unsafe { title.settles(&mut held) };
        } else {
            held.maps.fill(None);
            held.asked.fill(None);
            SEEN.iter().for_each(|seen| *lock(seen) = None);
        }
    }
    let original: extern "system" fn(usize) = unsafe { std::mem::transmute(VIEWS_BODY.load(Acquire)) };
    original(views);
}

extern "system" fn drawn(view: usize) {
    let original: extern "system" fn(usize) = unsafe { std::mem::transmute(DRAW_BODY.load(Acquire)) };
    original(view);
    let Some(slot) = (unsafe { slot_of(view) }) else { return };
    let mut held = lock(&HELD);
    if let Some(asked) = held.asked[slot].take() {
        held.maps[asked.map] = Some(asked.made);
    }
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    let _ = TITLE.set(Title(base));
    let hooks: [(usize, &[u8], usize, &AtomicUsize); 4] = [
        (DRAW, &DRAW_ENTRY, drawn as *const () as usize, &DRAW_BODY),
        (GIVEN, &PUSHES, given as *const () as usize, &GIVEN_BODY),
        (SORT, &PUSHES, sorted as *const () as usize, &SORT_BODY),
        (VIEWS, &VIEWS_ENTRY, before_the_views as *const () as usize, &VIEWS_BODY),
    ];
    for (at, entry, hook, body) in hooks {
        unsafe { coroq_loader::detour(base + at, entry, &[], hook, body) }.map_err(|e| format!("title+{at:#x}: {e}"))?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "every lamp draws its shadows in every picture";
    if std::env::var(SWITCH).as_deref() != Ok("1") {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        return tracing::warn!("still lamps: not known for this build: {AS_BEFORE} ({SWITCH}=1)");
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "still lamps: a lamp keeps its shadow map as long as neither it nor anything it lights has changed ({SWITCH}=1)"
        ),
        Err(why) => tracing::warn!("still lamps: {why}: {AS_BEFORE} ({SWITCH}=1)"),
    }
}

#[cfg(test)]
mod tests;

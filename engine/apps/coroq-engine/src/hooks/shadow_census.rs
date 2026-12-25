// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::_rdtsc;
use std::cell::Cell;
use std::collections::HashMap;
use std::mem::offset_of;
use std::sync::atomic::{AtomicUsize, Ordering::Acquire};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SHADOW_CENSUS";
const TOLD_EVERY: Duration = Duration::from_secs(10);

const PLAY: usize = 0x13_9BB0;
const LAMP: usize = 0x32A_E9F0;
const ENTRY: [u8; 19] =
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00];
const KNOWN: [(usize, &[u8]); 2] = [(PLAY, &ENTRY), (LAMP, &ENTRY)];
const SORT_OF_THE_LAMPS: usize = 0x32A_E690;
const PICTURES: usize = 0xABB_EF44;
const IN_ORDER: usize = 0x84C_E040;
const LAMPS: usize = 0x84B_E240;
const LAMP_LEN: usize = 0x2F0;
const LAMP_NAME: usize = 0x238;

const OF_THE_LAMPS: u32 = 21;
const OF_THE_SUN: std::ops::RangeInclusive<u32> = 23..=26;
const BUILDING: u16 = 0x10;
const FIRST_OF_TWO: u16 = 8;
const WHAT_IT_IS: usize = 0x125;
const LAID: u8 = 1;
const TREE: u8 = 4;
const SORTS_LAID: u32 = 8;

const KINDS: [&str; 4] = ["buildings", "laid objects", "trees", "things that move"];
const IS_BUILDING: usize = 0;
const IS_LAID: usize = 1;
const IS_TREE: usize = 2;
const MOVES: usize = 3;
const VIEWS: [&str; 6] =
    ["what the lamps keep", "what they draw over it", "the sun's map 1", "its map 2", "its map 3", "its map 4"];
const KEPT: usize = 0;
const AROUND: usize = 1;
const SUN: usize = 2;

type Counts = [u32; KINDS.len()];
type Play = unsafe extern "win64" fn(*const List, u32, u32, u32, u32, u32, *const Slip, u32) -> u64;
type Sort = unsafe extern "win64" fn(u32, u32, u32, u32, u32, f32, *const u8, u32) -> u8;
type Lamp = unsafe extern "win64" fn(*const u8, u8);

static PLAY_BODY: AtomicUsize = AtomicUsize::new(0);
static LAMP_BODY: AtomicUsize = AtomicUsize::new(0);
static TITLE: OnceLock<usize> = OnceLock::new();
static CENSUS: Mutex<Option<Census>> = Mutex::new(None);

thread_local! {
    static OF_THIS_LAMP: Cell<(Counts, bool)> = const { Cell::new(([0; KINDS.len()], false)) };
}

#[repr(C)]
struct List {
    _head: [u32; 9],
    count: i32,
    entries: *const Entry,
}

#[repr(C)]
struct Entry {
    _object: u64,
    handle: *const u8,
    _place: u16,
    marks: u16,
    flags: u32,
    distance: f32,
    _order: u16,
    detail: u16,
}

#[repr(C)]
struct Slip {
    sort: usize,
    _then: usize,
    phase: u32,
    _state: [u32; 11],
    needs: u32,
    refuses: u32,
    needs_marks: u16,
    refuses_marks: u16,
}

const _: () = assert!(offset_of!(List, count) == 0x24 && offset_of!(List, entries) == 0x28);
const _: () = assert!(size_of::<Entry>() == 0x20 && offset_of!(Entry, marks) == 0x12 && offset_of!(Entry, detail) == 0x1E);
const _: () = assert!(offset_of!(Slip, phase) == 0x10 && offset_of!(Slip, needs) == 0x40);
const _: () = assert!(offset_of!(Slip, needs_marks) == 0x48 && offset_of!(Slip, refuses_marks) == 0x4A);

#[derive(Clone, Copy)]
struct Asked {
    mode: u32,
    with: [u32; 3],
}

fn needed_by(mode: u32) -> u32 {
    match mode {
        0 => 4,
        1 => 0x8000_0000,
        2 => 0x10,
        3 => 0x20,
        6 => 0x40,
        7 => 0x80,
        _ => 0,
    }
}

impl Entry {
    fn passes(&self, slip: &Slip, mode: u32) -> bool {
        let needs = slip.needs | needed_by(mode);
        let flags = needs & !self.flags | slip.refuses & self.flags;
        let marks = slip.needs_marks & !self.marks | slip.refuses_marks & self.marks;
        flags == 0 && marks == 0 && !self.handle.is_null()
    }

    unsafe fn kind(&self) -> usize {
        if self.marks & BUILDING != 0 {
            return IS_BUILDING;
        }
        match unsafe { self.handle.add(WHAT_IT_IS).read_volatile() } {
            what if what & TREE != 0 => IS_TREE,
            what if what & LAID != 0 => IS_LAID,
            _ => MOVES,
        }
    }
}

unsafe fn drawn(list: &List, slip: &Slip, asked: Asked, sort: Option<Sort>) -> Counts {
    let mut counts = [0; KINDS.len()];
    let len = usize::try_from(list.count).unwrap_or(0);
    for entry in (0..len).map(|at| unsafe { &*list.entries.add(at) }) {
        let sorted = |sort: Sort| {
            let [c, d, e] = asked.with;
            let detail = u32::from(entry.detail & 0x1F).trailing_zeros();
            unsafe { sort(asked.mode, c, d, e, detail, entry.distance, entry.handle, u32::from(entry.marks)) != 0 }
        };
        if entry.passes(slip, asked.mode) && sort.is_none_or(sorted) {
            counts[unsafe { entry.kind() }] += 1;
        }
    }
    counts
}

fn view_of(slip: &Slip) -> Option<usize> {
    match slip.phase {
        OF_THE_LAMPS if slip.refuses_marks & BUILDING != 0 => Some(AROUND),
        OF_THE_LAMPS => Some(KEPT),
        phase if OF_THE_SUN.contains(&phase) => Some(SUN + (phase - OF_THE_SUN.start()) as usize),
        _ => None,
    }
}

#[derive(Clone, Copy, Default)]
struct View {
    entries: [u64; KINDS.len()],
    cycles: u64,
    alone: [(u64, u64); KINDS.len()],
}

impl View {
    fn add(&mut self, counts: Counts, cycles: u64) {
        self.cycles += cycles;
        for (kind, count) in counts.into_iter().enumerate() {
            self.entries[kind] += u64::from(count);
            if count > 0 && counts.iter().sum::<u32>() == count {
                self.alone[kind].0 += u64::from(count);
                self.alone[kind].1 += cycles;
            }
        }
    }

    fn told(&self, name: &str, pictures: f64, cycles_in_a_us: f64) -> String {
        let of = |kind: usize| {
            let (alone, cycles) = self.alone[kind];
            let each = (alone > 0).then(|| format!(" ({:.2} us each)", cycles as f64 / alone as f64 / cycles_in_a_us));
            format!("{:.1} {}{}", self.entries[kind] as f64 / pictures, KINDS[kind], each.unwrap_or_default())
        };
        let kinds: Vec<String> = (0..KINDS.len()).filter(|&kind| self.entries[kind] > 0).map(of).collect();
        let kinds = if kinds.is_empty() { "nothing".to_owned() } else { kinds.join(", ") };
        format!("{name}: {kinds}, {:.3} ms of the threads", self.cycles as f64 / pictures / cycles_in_a_us / 1000.0)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Shown {
    lamp: u64,
    place: i32,
}

struct Seen {
    shown: Shown,
    card: i32,
    sorts_laid: bool,
    kept_drawn: bool,
    around: Counts,
}

#[derive(Default)]
struct Lamps {
    drawn: u32,
    sort_laid: u32,
    kept_drawn: u32,
    alone: u32,
    alone_again: u32,
    with_laid_only: u32,
    with_trees_only: u32,
}

struct Census {
    since: Instant,
    cycles: u64,
    pictures: u32,
    views: [View; VIEWS.len()],
    lamps: Lamps,
    on_cards: HashMap<i32, Option<Shown>>,
}

impl Census {
    fn begins(pictures: u32) -> Census {
        Census {
            since: Instant::now(),
            cycles: unsafe { _rdtsc() },
            pictures,
            views: [View::default(); VIEWS.len()],
            lamps: Lamps::default(),
            on_cards: HashMap::new(),
        }
    }

    fn lamp(&mut self, seen: Seen) {
        let Seen { shown, card, sorts_laid, kept_drawn, around } = seen;
        let alone = around == [0; KINDS.len()];
        let before = self.on_cards.insert(card, alone.then_some(shown)).flatten();
        let only = |kinds: &[usize]| !alone && (0..KINDS.len()).all(|kind| kinds.contains(&kind) || around[kind] == 0);
        let lamps = &mut self.lamps;
        lamps.drawn += 1;
        lamps.sort_laid += u32::from(sorts_laid);
        lamps.kept_drawn += u32::from(kept_drawn);
        lamps.alone += u32::from(alone);
        lamps.alone_again += u32::from(alone && !kept_drawn && before == Some(shown));
        lamps.with_laid_only += u32::from(only(&[IS_BUILDING, IS_LAID]));
        lamps.with_trees_only += u32::from(only(&[IS_BUILDING, IS_LAID, IS_TREE]) && around[IS_TREE] > 0);
    }

    fn lines(&self, pictures_now: u32, seconds: f64, cycles_in_a_us: f64) -> [String; 2] {
        let count = pictures_now.wrapping_sub(self.pictures);
        let pictures = f64::from(count.max(1));
        let views: Vec<String> =
            self.views.iter().zip(VIEWS).map(|(view, name)| view.told(name, pictures, cycles_in_a_us)).collect();
        let a_picture = |count: u32| f64::from(count) / pictures;
        let lamps = &self.lamps;
        [
            format!(
                "shadow census: {count} pictures, {:.1} a second; the objects a picture draws from its lists, and what that takes: {}",
                pictures / seconds,
                views.join("; ")
            ),
            format!(
                "shadow census: {:.2} lamps a picture, {:.2} of them with laid objects among what they keep; {:.2} had what they \
                 keep drawn again; {:.2} had nothing to draw over it, {:.2} of these as when their map was last drawn; {:.2} had \
                 only laid objects there, {:.2} only trees and laid objects",
                a_picture(lamps.drawn),
                a_picture(lamps.sort_laid),
                a_picture(lamps.kept_drawn),
                a_picture(lamps.alone),
                a_picture(lamps.alone_again),
                a_picture(lamps.with_laid_only),
                a_picture(lamps.with_trees_only),
            ),
        ]
    }
}

fn told_when_due(census: &mut Census, pictures: u32) -> Option<[String; 2]> {
    let passed = census.since.elapsed();
    if passed < TOLD_EVERY {
        return None;
    }
    let cycles = unsafe { _rdtsc() }.wrapping_sub(census.cycles);
    let lines = census.lines(pictures, passed.as_secs_f64(), cycles as f64 / passed.as_secs_f64() / 1e6);
    let on_cards = std::mem::take(&mut census.on_cards);
    *census = Census { on_cards, ..Census::begins(pictures) };
    Some(lines)
}

fn count(title: usize, add: impl FnOnce(&mut Census)) {
    let pictures = unsafe { ((title + PICTURES) as *const u32).read_volatile() };
    let mut census = CENSUS.lock().unwrap_or_else(|e| e.into_inner());
    let census = census.get_or_insert_with(|| Census::begins(pictures));
    add(census);
    for line in told_when_due(census, pictures).into_iter().flatten() {
        tracing::info!("{line}");
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn play(
    list: *const List,
    mode: u32,
    a: u32,
    b: u32,
    c: u32,
    d: u32,
    slip: *const Slip,
    e: u32,
) -> u64 {
    let original: Play = unsafe { std::mem::transmute(PLAY_BODY.load(Acquire)) };
    let began = unsafe { _rdtsc() };
    let answer = unsafe { original(list, mode, a, b, c, d, slip, e) };
    let cycles = unsafe { _rdtsc() }.wrapping_sub(began);
    let (list, slip) = unsafe { (&*list, &*slip) };
    let (Some(view), Some(&title)) = (view_of(slip), TITLE.get()) else { return answer };
    let counts = if slip.needs_marks & FIRST_OF_TWO != 0 {
        [0; KINDS.len()]
    } else {
        let sort = (slip.sort == title + SORT_OF_THE_LAMPS).then(|| unsafe { std::mem::transmute::<usize, Sort>(slip.sort) });
        unsafe { drawn(list, slip, Asked { mode, with: [c, d, e] }, sort) }
    };
    if view < SUN {
        let (mut around, kept_drawn) = OF_THIS_LAMP.get();
        if view == AROUND {
            around.iter_mut().zip(counts).for_each(|(all, count)| *all += count);
        }
        OF_THIS_LAMP.set((around, kept_drawn || view == KEPT));
    }
    count(title, |census| census.views[view].add(counts, cycles));
    answer
}

unsafe fn seen(title: usize, view: *const u8, around: Counts, kept_drawn: bool) -> Seen {
    let field = |at: usize| unsafe { view.add(at).cast::<i32>().read_volatile() };
    let order = usize::try_from(field(0x162C)).unwrap_or(0);
    let number = unsafe { ((title + IN_ORDER) as *const i32).add(order).read_volatile() };
    let lamp = title + LAMPS + usize::try_from(number).unwrap_or(0) * LAMP_LEN + LAMP_NAME;
    Seen {
        shown: Shown { lamp: unsafe { (lamp as *const u64).read_volatile() }, place: field(0x14E0) },
        card: field(0x14E4),
        sorts_laid: field(0x14E8).cast_unsigned() & SORTS_LAID != 0,
        kept_drawn,
        around,
    }
}

unsafe extern "win64" fn lamp(view: *const u8, second: u8) {
    let original: Lamp = unsafe { std::mem::transmute(LAMP_BODY.load(Acquire)) };
    let outer = OF_THIS_LAMP.replace(([0; KINDS.len()], false));
    unsafe { original(view, second) };
    let (around, kept_drawn) = OF_THIS_LAMP.replace(outer);
    let Some(&title) = TITLE.get().filter(|_| second == 0) else { return };
    let seen = unsafe { seen(title, view, around, kept_drawn) };
    count(title, |census| census.lamp(seen));
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    let _ = TITLE.set(base);
    for (at, hook, body) in [(PLAY, play as *const () as usize, &PLAY_BODY), (LAMP, lamp as *const () as usize, &LAMP_BODY)] {
        unsafe { coroq_loader::detour(base + at, &ENTRY, &[], hook, body) }.map_err(|e| format!("title+{at:#x}: {e}"))?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if std::env::var(SWITCH).as_deref() != Ok("1") {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        return tracing::warn!("shadow census: no site for this build ({SWITCH}=1)");
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!("shadow census: every ten seconds, what the shadow maps draw, by kind ({SWITCH}=1)"),
        Err(why) => tracing::warn!("shadow census: {why} ({SWITCH}=1)"),
    }
}

#[cfg(test)]
mod tests;

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod code;
#[cfg(test)]
mod tests;

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch, _rdtsc};
use std::cell::Cell;
use std::ops::Range;
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use coroq_hle::diag::turns::Turns;

use code::{Code, FIRST_GROUPS, GROUP_OF_A_JOB, GROUP_SHIFT, GROUPS, STATES_WANTED, SYSTEM_OF_A_CAPTURE, System};

const SWITCH: &str = "COROQ_SYSTEMS_AHEAD";
const TOGETHER: usize = 16;
const ROOM: usize = 4096;
const FULL: usize = ROOM * 3 / 4;
const COUNT_OF_A_GROUP: usize = 8;
const SIZE_OF_A_THING: usize = 8;
const STATES: usize = 0x28;
const TOLD_EVERY: u64 = 4_000_000;
const HANDED_OVER: u32 = 4096;
const PUT_ASIDE: u64 = 20_000_000;

static TURNS: Turns = Turns::of(SWITCH);
static TITLE_CODE: OnceLock<(usize, usize)> = OnceLock::new();
static MET: [AtomicPtr<Met>; ROOM] = [const { AtomicPtr::new(null_mut()) }; ROOM];

struct Met {
    function: usize,
    system: Option<System>,
}

pub(super) fn asked() -> bool {
    std::env::var(SWITCH).is_ok_and(|value| value.trim() == "1")
}

pub(super) fn start(code: Range<usize>) {
    let _ = TITLE_CODE.set((code.start, code.len()));
    tracing::info!(
        "hook: the data of what each of the title's systems works on is asked for in advance, a whole group at a time ({SWITCH})"
    );
}

pub(super) fn run(function: usize, capture: usize, job: usize, call: impl FnOnce() -> usize) -> usize {
    let Some(system) = met(function) else { return call() };
    let on = TURNS.on();
    let from = unsafe { _rdtsc() };
    let group = unsafe { Group::of(capture, job) };
    if on {
        unsafe { ask(system, group, |at| _mm_prefetch::<_MM_HINT_T0>(at.cast())) };
    }
    let result = call();
    took(on, u32::from(group.count), unsafe { _rdtsc() }.wrapping_sub(from));
    result
}

fn met(function: usize) -> Option<&'static System> {
    let first = (function >> 4).wrapping_mul(0x9E37_79B9) >> 12;
    let mut own: *mut Met = null_mut();
    for place in (first..first + ROOM).map(|place| &MET[place % ROOM]) {
        let mut there = place.load(Acquire);
        if there.is_null() {
            if own.is_null() {
                own = Box::into_raw(Box::new(first_met(function)?));
            }
            match place.compare_exchange(null_mut(), own, Release, Acquire) {
                Ok(_) => return unsafe { (*own).system.as_ref() },
                Err(other) => there = other,
            }
        }
        let there = unsafe { &*there };
        if there.function == function {
            if !own.is_null() {
                drop(unsafe { Box::from_raw(own) });
            }
            return there.system.as_ref();
        }
    }
    None
}

fn first_met(function: usize) -> Option<Met> {
    static FUNCTIONS: AtomicU64 = AtomicU64::new(0);
    let &(at, len) = TITLE_CODE.get()?;
    if FUNCTIONS.fetch_add(1, Relaxed) >= FULL as u64 {
        return None;
    }
    let code = Code { bytes: unsafe { std::slice::from_raw_parts(at as *const u8, len) }, at };
    Some(Met { function, system: code::read(code, function) })
}

#[derive(Clone, Copy)]
struct Group {
    things: *const u16,
    count: u16,
}

unsafe fn word<T>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

impl Group {
    unsafe fn of(capture: usize, job: usize) -> Group {
        unsafe {
            let system: usize = word(capture + SYSTEM_OF_A_CAPTURE);
            let number: i32 = word(job + GROUP_OF_A_JOB);
            let first = i32::from(word::<u16>(system + FIRST_GROUPS));
            let (list, number) =
                if number < first { (GROUPS[0], number) } else { (GROUPS[1], number.wrapping_sub(first)) };
            let group = word::<usize>(system + list) + ((number as u32 as usize) << GROUP_SHIFT);
            Group { things: word(group), count: word(group + COUNT_OF_A_GROUP) }
        }
    }
}

struct Things {
    base: usize,
    size: usize,
    states: usize,
    wanted: u32,
}

impl Things {
    unsafe fn of(system: &System) -> Option<Things> {
        unsafe {
            let pool: usize = word(system.pool);
            let base: usize = if pool == 0 { 0 } else { word(pool) };
            (base != 0).then(|| Things {
                base,
                size: word::<u32>(pool + SIZE_OF_A_THING) as usize,
                states: word(pool + STATES),
                wanted: word(pool + STATES_WANTED),
            })
        }
    }

    fn at(&self, index: u16) -> usize {
        self.base + self.size * usize::from(index)
    }

    fn state(&self, index: u16) -> usize {
        self.states + 4 * usize::from(index)
    }

    unsafe fn is_used(&self, index: u16) -> bool {
        !unsafe { word::<u32>(self.state(index)) } & self.wanted == 0
    }
}

unsafe fn ask(system: &System, group: Group, line: impl Fn(*const u8)) {
    let count = usize::from(group.count);
    let Some(things) = (count != 0).then(|| unsafe { Things::of(system) }).flatten() else { return };
    let index = |k: usize| unsafe { group.things.add(k).read_unaligned() };
    let line = |at: usize| line(at as *const u8);
    let mut before = 0..0;
    for first in (0..count).step_by(TOGETHER) {
        let these = first..(first + TOGETHER).min(count);
        let mut they = [0; TOGETHER];
        for (thing, index) in they.iter_mut().zip(these.clone().map(index)) {
            line(things.state(index));
            *thing = things.at(index);
        }
        for at in &system.of_a_thing {
            they[..these.len()].iter().for_each(|thing| line(thing + *at as usize));
        }
        unsafe { ask_for_what_they_name(system, &things, std::mem::replace(&mut before, these).map(index), line) };
    }
    unsafe { ask_for_what_they_name(system, &things, before.map(index), line) };
}

unsafe fn ask_for_what_they_name(
    system: &System,
    things: &Things,
    these: impl Iterator<Item = u16>,
    line: impl Fn(usize),
) {
    if system.of_what_it_names.is_empty() {
        return;
    }
    let (mut used, mut many) = ([0; TOGETHER], 0);
    for index in these {
        used[many] = things.at(index);
        many += usize::from(unsafe { things.is_used(index) });
    }
    for (field, lines) in &system.of_what_it_names {
        let field = *field as usize;
        if field + size_of::<usize>() > things.size {
            continue;
        }
        let mut named = [0; TOGETHER];
        for (named, thing) in named.iter_mut().zip(&used[..many]) {
            *named = unsafe { word::<usize>(thing + field) } & !15;
        }
        for at in lines {
            let named = named[..many].iter().filter(|named| **named != 0);
            named.for_each(|named| line(named.wrapping_add(*at as usize)));
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Took {
    groups: u32,
    things: u32,
    ticks: u64,
}

fn took(on: bool, things: u32, ticks: u64) {
    thread_local!(static TOOK: Cell<[Took; 2]> = const { Cell::new([Took { groups: 0, things: 0, ticks: 0 }; 2]) });
    if things == 0 || ticks > PUT_ASIDE {
        return;
    }
    let mut both = TOOK.get();
    let one = &mut both[usize::from(on)];
    *one = Took { groups: one.groups + 1, things: one.things + things, ticks: one.ticks + ticks };
    if both[0].things + both[1].things >= HANDED_OVER {
        hand_over(&std::mem::take(&mut both));
    }
    TOOK.set(both);
}

fn hand_over(both: &[Took; 2]) {
    static ALL: [[AtomicU64; 3]; 2] = [const { [const { AtomicU64::new(0) }; 3] }; 2];
    static THINGS: AtomicU64 = AtomicU64::new(0);
    for (all, one) in ALL.iter().zip(both) {
        for (all, one) in all.iter().zip([u64::from(one.groups), u64::from(one.things), one.ticks]) {
            all.fetch_add(one, Relaxed);
        }
    }
    let more: u64 = both.iter().map(|one| u64::from(one.things)).sum();
    let before = THINGS.fetch_add(more, Relaxed);
    if before / TOLD_EVERY == (before + more) / TOLD_EVERY {
        return;
    }
    let [without, with] = ALL.each_ref().map(|all| all.each_ref().map(|one| one.swap(0, Relaxed)));
    tracing::info!(
        "hook: the title's systems: asked in advance, {}; not asked, {} ({SWITCH})",
        told(with),
        told(without)
    );
}

fn told([groups, things, ticks]: [u64; 3]) -> String {
    if things == 0 {
        return "none".to_owned();
    }
    let each = ticks as f64 / things as f64;
    format!("{things} things, {:.1} at a time, {each:.0} processor ticks each", things as f64 / groups.max(1) as f64)
}

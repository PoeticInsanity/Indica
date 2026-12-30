// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod pass;
mod proved;
mod told;

use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::diag::turns::Turns;
use crate::host::middle::hashed;
use crate::raytracing::rested::{LAUNCHES, Place, SORTED, SORTS};
use crate::submission::frame;

pub(crate) use pass::record;

pub(crate) const SWITCH: &str = "COROQ_BINS_PACKED";

pub(crate) const PROGRAMS: usize = 512;
const PLACES: usize = PROGRAMS / 32;
const MOST_CASES: u32 = 520 * 32;
const POINTS_OF_A_GROUP: u32 = 32;
const RECORD: u64 = 32;
const FRAMES: u64 = 1;
const SETS: usize = 16;
const KINDS: usize = 6;
const TIMES: usize = 4;
const PROBED_EVERY: u64 = 32;
const LEARNT_EVERY: u64 = 8;
const LEAST_SAVED: u32 = 4096;
const LEAST_GAIN: u32 = 16;

type Bytes = (u64, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    Counts,
    Packs,
}

fn mode_for(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("1" | "on" | "true") => Mode::Packs,
        Some("count") => Mode::Counts,
        _ => Mode::Off,
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = mode_for(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            ?mode,
            "materials the rays hit: {} ({SWITCH}: off by default, count, 1 on without \"Indica Flow\")",
            match mode {
                Mode::Off => "each is launched as often as the one with the most points, as the title asks",
                Mode::Counts => "the launches without a point are counted from time to time, and stay",
                Mode::Packs => "those with the most points are cut into pieces of one size, so that few launches are without a point",
            }
        );
        mode
    })
}

pub(crate) fn on() -> bool {
    !crate::host::middle::asked() && mode() != Mode::Off
}

pub(crate) fn warm() {
    if on() {
        let _ = pass::pass();
    }
}

pub(crate) struct Sorts {
    pub(crate) launches: Place,
    pub(crate) firsts: Place,
    pub(crate) lists: Place,
}

pub(crate) const SETS_SORTED: [Sorts; 2] = [
    Sorts { launches: LAUNCHES[0], firsts: SORTED[1], lists: (1, 8) },
    Sorts { launches: LAUNCHES[1], firsts: SORTED[0], lists: (1, 3) },
];

#[derive(Debug)]
pub(crate) struct Gathers {
    pub(crate) kind: usize,
    pub(crate) firsts: Place,
    pub(crate) counts: Place,
}

const fn gathers_into(kind: usize, firsts: u64, counts: u64) -> Gathers {
    Gathers { kind, firsts: (1, firsts), counts: (1, counts) }
}

static GATHERS: [(u64, &[Gathers]); 5] = [
    (0xffdb_4344_5541_c981, &[gathers_into(0, 0, 3)]),
    (0xf41a_fb81_0c1e_29c6, &[gathers_into(1, 2, 6), gathers_into(2, 0, 4)]),
    (0x52e4_d3db_5aca_7758, &[gathers_into(3, 4, 6)]),
    (0x0b66_319d_2ec8_ee68, &[gathers_into(4, 4, 6)]),
    (0x2781_ba7c_a7d6_8e34, &[gathers_into(5, 4, 6)]),
];

const SAID: [&str; KINDS] = ["screen probes", "rays", "rays, second set", "light cache", "light cache, first", "light cache, see-through"];

#[derive(Clone, Copy, Debug)]
pub(crate) enum Follows {
    Sorts,
    Gathers(&'static [Gathers]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bins {
    pub(crate) launches: Bytes,
    pub(crate) firsts: Bytes,
    pub(crate) lists: Bytes,
    pub(crate) programs: u32,
    pub(crate) points: u32,
    pub(crate) cases: u32,
}

impl Bins {
    fn holds(&self) -> bool {
        let (programs, cases) = (u64::from(self.programs), u64::from(self.cases));
        (1..=PROGRAMS as u32).contains(&self.programs)
            && self.points == POINTS_OF_A_GROUP
            && (2..=MOST_CASES).contains(&self.cases)
            && self.launches.1 >= RECORD * programs
            && self.firsts.1 >= 4 * cases
            && self.lists.1 >= 2 * cases * programs
    }

    fn counts_hold(&self, counts: Bytes) -> bool {
        counts.1 >= 4 * u64::from(self.cases)
    }

    fn meets(&self, other: &Bins) -> bool {
        [(self.launches, other.launches), (self.firsts, other.firsts), (self.lists, other.lists)]
            .iter()
            .any(|((a, len), (b, other_len))| *a < b + other_len && *b < a + len)
    }

    fn place(&self, launch: u64) -> Option<usize> {
        let at = launch.checked_sub(self.launches.0).filter(|at| at.is_multiple_of(RECORD))? / RECORD;
        (at < u64::from(self.programs)).then_some(at as usize)
    }
}

struct Sorted {
    frame: u64,
    bins: Bins,
    kind: Option<usize>,
    asked: bool,
}

#[derive(Clone, Copy, Default)]
struct Time {
    saved: Option<u32>,
    probed: Option<u64>,
}

#[derive(Clone)]
struct Kind {
    programs: u32,
    seen: Vec<u64>,
    may_be_cut: [u32; PLACES],
    never: [u32; PLACES],
    frame: u64,
    time: usize,
    times: [Time; TIMES],
}

impl Kind {
    const fn new() -> Kind {
        Kind {
            programs: 0,
            seen: Vec::new(),
            may_be_cut: [0; PLACES],
            never: [0; PLACES],
            frame: 0,
            time: 0,
            times: [Time { saved: None, probed: None }; TIMES],
        }
    }

    fn of(&mut self, programs: u32, now: u64) -> usize {
        if self.programs != programs {
            *self = Kind { programs, seen: vec![0; programs as usize], ..Kind::new() };
        }
        self.time = if self.frame == now { self.time + 1 } else { 0 };
        self.frame = now;
        self.time
    }

    fn launched(&mut self, place: usize, program: u64) -> bool {
        let (word, bit) = (place / 32, 1 << (place % 32));
        let before = std::mem::replace(&mut self.seen[place], program);
        let moved = before != 0 && before != program;
        if moved {
            self.may_be_cut = [0; PLACES];
        }
        if moved || !proved::may_be_cut(program) {
            self.never[word] |= bit;
        }
        self.may_be_cut[word] = (self.may_be_cut[word] | bit) & !self.never[word];
        moved
    }

    fn asks(&mut self, time: usize, now: u64, packs: bool) -> bool {
        if time >= TIMES || self.may_be_cut == [0; PLACES] {
            return false;
        }
        let time = &mut self.times[time];
        if time.probed.is_none_or(|probed| now >= probed + PROBED_EVERY || now < probed) {
            time.probed = Some(now);
            return true;
        }
        packs && time.saved.is_some_and(|saved| saved >= LEAST_SAVED)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked {
    pub(crate) bins: Bins,
    kind: usize,
    time: usize,
    may_be_cut: [u32; PLACES],
    packs: bool,
}

struct Noted {
    sets: Vec<Sorted>,
    kinds: [Kind; KINDS],
    moved: u32,
    stopped: bool,
}

impl Noted {
    const fn new() -> Noted {
        Noted { sets: Vec::new(), kinds: [const { Kind::new() }; KINDS], moved: 0, stopped: false }
    }

    fn sorted(&mut self, bins: Bins, now: u64) {
        self.sets.retain(|set| now <= set.frame + FRAMES && !set.bins.meets(&bins));
        if bins.holds() && self.sets.len() < SETS {
            self.sets.push(Sorted { frame: now, bins, kind: None, asked: false });
        }
    }

    fn gathered(&mut self, kind: usize, (firsts, counts): (u64, Bytes), now: u64, packs: bool) -> Option<Asked> {
        let set = self.sets.iter_mut().find(|set| set.bins.firsts.0 == firsts && now <= set.frame + FRAMES)?;
        if set.kind.replace(kind).is_some() {
            self.stopped |= set.asked;
            return None;
        }
        let bins = set.bins;
        let of = &mut self.kinds[kind];
        let time = of.of(bins.programs, now);
        set.asked = !self.stopped && bins.counts_hold(counts) && of.asks(time, now, packs);
        set.asked.then(|| Asked { bins, kind, time, may_be_cut: of.may_be_cut, packs })
    }

    fn launched(&mut self, launch: u64, program: u64) {
        let found = self.sets.iter().find_map(|set| Some((set.kind?, set.bins.programs, set.bins.place(launch)?)));
        if let Some((kind, programs, place)) = found
            && self.kinds[kind].programs == programs
        {
            self.moved += u32::from(self.kinds[kind].launched(place, program));
        }
    }

    fn saved(&mut self, kind: usize, time: usize, saved: u32) {
        self.kinds[kind].times[time].saved = Some(saved);
    }
}

fn noted() -> MutexGuard<'static, Noted> {
    static NOTED: Mutex<Noted> = Mutex::new(Noted::new());
    NOTED.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn sorted(bins: Bins) {
    noted().sorted(bins, frame::current());
}

pub(crate) fn gathered(kind: usize, firsts: u64, counts: Bytes) -> Option<Asked> {
    static TURNS: Turns = Turns::of(SWITCH);
    let packs = mode() == Mode::Packs;
    if packs && !TURNS.on() {
        return None;
    }
    let mut noted = noted();
    let stopped = noted.stopped;
    let asked = noted.gathered(kind, (firsts, counts), frame::current(), packs);
    if noted.stopped && !stopped {
        tracing::warn!("materials the rays hit: points were added to a set already cut, no set is cut any more ({SWITCH})");
    }
    asked
}

pub(crate) fn launched(launch: u64, program: &str) {
    if on()
        && frame::current().is_multiple_of(LEARNT_EVERY)
        && let Some(program) = hashed(program)
    {
        noted().launched(launch, program);
    }
}

pub(crate) fn follows(program: &str) -> Option<Follows> {
    if !on() || !matches!(program.as_bytes().first_chunk(), Some(b"8d" | b"ff" | b"f4" | b"52" | b"0b" | b"27")) {
        return None;
    }
    let program = hashed(program)?;
    if program == SORTS {
        return Some(Follows::Sorts);
    }
    GATHERS.iter().find(|(gathers, _)| *gathers == program).map(|(_, into)| Follows::Gathers(into))
}

#[cfg(test)]
mod tests;

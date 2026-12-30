// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::sky;
use crate::raytracing::structures::{self, Standing};

const BESIDE: [&str; 5] =
    ["2fc5d11ece80c884", "2bed88a03a2f5558", "5053352ac4370ca1", "3b4f6eb5edb79848", "cf76630573822d04"];

const WATCHED: Duration = Duration::from_secs(3);
const FEWEST_IMAGES: u32 = 30;
const MOST_LINES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub number: u32,
    pub at: [f32; 3],
}

static ROOM: OnceLock<fn() -> Option<Room>> = OnceLock::new();
static SUN: OnceLock<fn() -> f32> = OnceLock::new();

pub fn set_room_source(read: fn() -> Option<Room>) {
    let _ = ROOM.set(read);
}

pub fn set_sun_source(read: fn() -> f32) {
    let _ = SUN.set(read);
}

static RAN: AtomicU64 = AtomicU64::new(0);
static SEEKS_ANOTHER: AtomicBool = AtomicBool::new(false);
static PLACED: AtomicU64 = AtomicU64::new(0);
static LEVEL: AtomicU32 = AtomicU32::new(0);
static OTHER: Mutex<Option<String>> = Mutex::new(None);
static REFUSED: Mutex<Option<&'static str>> = Mutex::new(None);

pub(crate) fn ran() {
    RAN.fetch_add(1, Relaxed);
}

pub(crate) fn launched(hash: &str) {
    if !SEEKS_ANOTHER.load(Relaxed) || !BESIDE.contains(&hash) {
        return;
    }
    let mut other = OTHER.lock().unwrap_or_else(|e| e.into_inner());
    if other.as_deref() != Some(hash) {
        *other = Some(hash.to_owned());
    }
}

pub(super) fn placed() {
    PLACED.fetch_add(1, Relaxed);
}

pub(super) fn refused(why: &'static str) {
    *REFUSED.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
}

pub(super) fn at_level(level: f32) {
    LEVEL.store(level.to_bits(), Relaxed);
}

#[derive(Clone, Debug, PartialEq)]
enum Light {
    OfTheRays,
    TurnedOff,
    NeverSetUp,
    Unanswered,
    OtherProgram(Option<String>),
    Refused(&'static str),
    Placed,
}

#[derive(Default)]
struct Seen {
    rays: bool,
    never_set_up: bool,
    wanted: bool,
    answered: bool,
    ran: bool,
    placed: bool,
    other: Option<String>,
    refused: Option<&'static str>,
}

fn light_of(seen: Seen) -> Light {
    match seen {
        Seen { rays: true, .. } => Light::OfTheRays,
        Seen { placed: true, .. } => Light::Placed,
        Seen { wanted: false, .. } => Light::TurnedOff,
        Seen { never_set_up: true, .. } => Light::NeverSetUp,
        Seen { answered: false, .. } => Light::Unanswered,
        Seen { ran: false, other, .. } => Light::OtherProgram(other),
        Seen { refused, .. } => Light::Refused(refused.unwrap_or("its pass was not recorded")),
    }
}

impl Light {
    fn words(&self, level: f32) -> String {
        match self {
            Light::OfTheRays => "not placed, ray tracing runs and brings the room its light".to_owned(),
            Light::TurnedOff => "NOT placed: turned off (\"rt_off_light\", or COROQ_RT_ABSENT_LIGHT)".to_owned(),
            Light::NeverSetUp => "NOT placed: ray tracing is asked for and was never set up, its programs are left out and nothing \
                                  stands in for them"
                .to_owned(),
            Light::Unanswered => "NOT placed: a switch keeps the former path without ray tracing (COROQ_RT_ABSENT, \
                                  COROQ_RT_ABSENT_WALKS or COROQ_RT_ABSENT_FAILED)"
                .to_owned(),
            Light::OtherProgram(Some(hash)) => {
                format!("NOT placed: the title gathers its light with another program here, {hash}, not {}", super::RESOLVE)
            }
            Light::OtherProgram(None) => {
                format!("NOT placed: the title's program that gathers its light, {}, did not run", super::RESOLVE)
            }
            Light::Refused(why) => format!("NOT placed: {why}"),
            Light::Placed => format!("placed, at {:.1} % of noon's level", level * 100.0),
        }
    }
}

struct Watch {
    room: u32,
    since: Instant,
    images: u32,
    ran: u64,
    placed: u64,
}

impl Watch {
    fn from_now(room: u32, now: Instant) -> Watch {
        Watch { room, since: now, images: 0, ran: RAN.load(Relaxed), placed: PLACED.load(Relaxed) }
    }
}

#[derive(Default)]
struct Rooms {
    watch: Option<Watch>,
    told: Vec<(u32, Light)>,
}

impl Rooms {
    fn next(&mut self, room: Option<u32>, now: Instant, light: impl FnOnce(&Watch) -> Light) -> Option<(u32, Light)> {
        let Some(room) = room.filter(|_| self.told.len() < MOST_LINES) else {
            self.watch = None;
            return None;
        };
        let Some(watch) = self.watch.as_mut().filter(|watch| watch.room == room) else {
            self.watch = Some(Watch::from_now(room, now));
            return None;
        };
        watch.images += 1;
        if watch.images < FEWEST_IMAGES || now.saturating_duration_since(watch.since) < WATCHED {
            return None;
        }
        let light = light(watch);
        self.watch = Some(Watch::from_now(room, now));
        let new = (room, light);
        if self.told.contains(&new) {
            return None;
        }
        self.told.push(new.clone());
        Some(new)
    }
}

const NOT_NUMBERED: u32 = u32::MAX;

pub(crate) fn image() {
    static ROOMS: Mutex<Rooms> = Mutex::new(Rooms { watch: None, told: Vec::new() });
    let inside = super::in_a_room() && crate::diag::capture::scene_shown();
    let room = inside.then(|| ROOM.get().and_then(|read| read()));
    let number = room.map(|room| room.map_or(NOT_NUMBERED, |room| room.number));
    static RAN_BEFORE: AtomicU64 = AtomicU64::new(0);
    let ran = RAN.load(Relaxed);
    SEEKS_ANOTHER.store(RAN_BEFORE.swap(ran, Relaxed) == ran && inside, Relaxed);
    let mut rooms = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
    let new = rooms.next(number, Instant::now(), seen_since);
    drop(rooms);
    if let Some((_, light)) = new {
        say(room.flatten(), &light);
    }
}

fn seen_since(watch: &Watch) -> Light {
    let (answered, set_up) = (super::rays_never_come(), structures::set_up());
    let asked_for = structures::standing() == Standing::On && !answered;
    light_of(Seen {
        rays: asked_for && set_up,
        never_set_up: asked_for && !set_up,
        wanted: super::light_level().is_some(),
        answered,
        ran: RAN.load(Relaxed) != watch.ran,
        placed: PLACED.load(Relaxed) != watch.placed,
        other: OTHER.lock().unwrap_or_else(|e| e.into_inner()).take(),
        refused: REFUSED.lock().unwrap_or_else(|e| e.into_inner()).take(),
    })
}

fn degrees(height: f32) -> f32 {
    height.clamp(-1.0, 1.0).asin().to_degrees()
}

fn say(room: Option<Room>, light: &Light) {
    let time = super::CLOCK.get().and_then(|read| read()).and_then(|clock| sky::title_time(&clock));
    let known = |said: Option<String>| said.unwrap_or_else(|| "not known".to_owned());
    tracing::info!(
        room = known(room.map(|room| room.number.to_string())),
        at = known(room.map(|Room { at: [x, y, z], .. }| format!("{x:.0} {y:.0} {z:.0}"))),
        ray_tracing_asked = if structures::requested() { "on" } else { "off" },
        ray_tracing_got = if *light == Light::NeverSetUp { "never_set_up" } else { structures::standing().word() },
        hour = known(time.map(|t| format!("{:02}:{:02}", t.hours as u32, (t.hours.fract() * 60.0) as u32))),
        day = known(time.map(|t| (t.day + 1).to_string())),
        title_sun_deg = known(SUN.get().map(|read| format!("{:.1}", degrees(read())))),
        sun_deg = known(time.map(|t| format!("{:.1}", degrees(sky::sun_height(t))))),
        "uniform light: in this room, {}",
        light.words(f32::from_bits(LEVEL.load(Relaxed)))
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed_by() -> Seen {
        Seen { wanted: true, answered: true, ran: true, placed: true, ..Seen::default() }
    }

    #[test]
    fn each_way_a_room_goes_without_the_light_has_its_own_words() {
        let ways = [
            (Seen { rays: true, ..Seen::default() }, Light::OfTheRays, "ray tracing runs"),
            (placed_by(), Light::Placed, "placed, at 1.5 %"),
            (Seen { wanted: false, placed: false, ..placed_by() }, Light::TurnedOff, "rt_off_light"),
            (Seen { answered: false, placed: false, ..placed_by() }, Light::Unanswered, "COROQ_RT_ABSENT_FAILED"),
            (Seen { never_set_up: true, answered: false, placed: false, ..placed_by() }, Light::NeverSetUp, "never set up"),
            (Seen { ran: false, placed: false, ..placed_by() }, Light::OtherProgram(None), "did not run"),
            (
                Seen { ran: false, placed: false, other: Some(BESIDE[0].to_owned()), ..placed_by() },
                Light::OtherProgram(Some(BESIDE[0].to_owned())),
                BESIDE[0],
            ),
            (Seen { placed: false, refused: Some("no image"), ..placed_by() }, Light::Refused("no image"), "NOT placed: no image"),
            (Seen { placed: false, ..placed_by() }, Light::Refused("its pass was not recorded"), "not recorded"),
        ];
        for (seen, light, words) in ways {
            let found = light_of(seen);
            assert_eq!(found, light);
            let said = found.words(0.015);
            assert!(said.contains(words), "{said}");
            assert_eq!(said.starts_with("NOT placed"), !matches!(light, Light::OfTheRays | Light::Placed), "{said}");
        }
    }

    #[test]
    fn another_program_is_named_only_while_the_known_one_does_not_run() {
        let named = |hash: &str| {
            launched(hash);
            OTHER.lock().unwrap_or_else(|e| e.into_inner()).take()
        };
        assert_eq!(named(BESIDE[0]), None);
        SEEKS_ANOTHER.store(true, Relaxed);
        for hash in BESIDE {
            assert_eq!(named(hash).as_deref(), Some(hash));
        }
        for hash in [super::super::RESOLVE, "577248728544d74b", ""] {
            assert_eq!(named(hash), None, "{hash}");
        }
        SEEKS_ANOTHER.store(false, Relaxed);
    }

    #[test]
    fn a_room_is_told_once_for_each_answer_after_three_seconds_of_its_world() {
        let start = Instant::now();
        let mut rooms = Rooms::default();
        let mut told = Vec::new();
        let mut stay = |from: u64, to: u64, room: Option<u32>, light: Light| {
            for image in from * 60..to * 60 {
                told.extend(rooms.next(room, start + Duration::from_millis(image * 1000 / 60), |_| light.clone()));
            }
        };
        stay(0, 2, Some(7), Light::Placed);
        stay(2, 4, None, Light::Placed);
        stay(4, 6, Some(7), Light::Placed);
        stay(6, 8, Some(9), Light::Placed);
        stay(8, 20, Some(7), Light::Placed);
        stay(20, 30, Some(7), Light::TurnedOff);
        stay(30, 40, Some(7), Light::Placed);
        stay(40, 50, Some(9), Light::Placed);
        assert_eq!(told, [(7, Light::Placed), (7, Light::TurnedOff), (9, Light::Placed)]);
    }

    #[test]
    fn a_picture_that_stands_still_and_a_long_journey_say_nothing_more() {
        let start = Instant::now();
        let mut rooms = Rooms::default();
        for image in 0..FEWEST_IMAGES {
            assert_eq!(rooms.next(Some(1), start + Duration::from_secs(u64::from(image) * 60), |_| Light::Placed), None);
        }
        let mut lines = 0;
        for room in 0..200 {
            for image in 0..=40 {
                let at = start + Duration::from_secs(10_000 + room * 100 + image);
                lines += usize::from(rooms.next(Some(room as u32), at, |_| Light::Placed).is_some());
            }
        }
        assert_eq!(lines, MOST_LINES);
    }
}

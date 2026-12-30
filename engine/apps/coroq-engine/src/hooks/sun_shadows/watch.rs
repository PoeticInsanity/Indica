// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use coroq_hle::diag::turns;

use super::sharper::Reach;

const TIER_SET: (usize, [u8; 6]) = (0x328_211D, [0x89, 0x86, 0x84, 0x01, 0x00, 0x00]);
const FILTERED_SET: (usize, [u8; 6]) = (0x98_06F7, [0x89, 0x3D, 0xDF, 0xD4, 0xB5, 0x07]);
const ONE_OF_TWO: (usize, [u8; 32]) = (
    0x97_DBD3,
    [
        0x48, 0x63, 0x05, 0xB6, 0x9E, 0xBA, 0x07, 0x4C, 0x8D, 0x3D, 0xDF, 0xED, 0xB5, 0x07, 0x48, 0x89, 0xCF, 0x48, 0x89,
        0x94, 0x24, 0x90, 0x00, 0x00, 0x00, 0x4C, 0x69, 0xE0, 0x60, 0x33, 0x00, 0x00,
    ],
);
const POINT_SET: (usize, [u8; 10]) = (0x97_E753, [0xC4, 0xA1, 0x7A, 0x11, 0x94, 0x2F, 0xF0, 0x5D, 0x00, 0x00]);
const DAY_READ: (usize, [u8; 9]) = (0x4D9_DF50, [0xC5, 0xFA, 0x10, 0x05, 0x68, 0xA0, 0x87, 0x03, 0xC3]);
const SOFTNESS_READ: (usize, [u8; 8]) = (0x97_EA72, [0xC5, 0xFA, 0x10, 0x05, 0x8E, 0xA5, 0x1C, 0x0A]);
const SUN_READ: (usize, [u8; 16]) = (
    0x97_EA85,
    [0xC5, 0xFA, 0x10, 0x3D, 0x23, 0xFD, 0xB5, 0x07, 0xC5, 0x7A, 0x10, 0x05, 0x1F, 0xFD, 0xB5, 0x07],
);
pub(super) const KNOWN: [(usize, &[u8]); 7] = [
    (TIER_SET.0, &TIER_SET.1),
    (FILTERED_SET.0, &FILTERED_SET.1),
    (ONE_OF_TWO.0, &ONE_OF_TWO.1),
    (POINT_SET.0, &POINT_SET.1),
    (DAY_READ.0, &DAY_READ.1),
    (SOFTNESS_READ.0, &SOFTNESS_READ.1),
    (SUN_READ.0, &SUN_READ.1),
];

pub(super) const TIER: usize = 0x184;
pub(super) const FILTERED: usize = 0x84D_DBDC;
pub(super) const FRAMES: usize = 0x84D_C9C0;
pub(super) const FRAME: usize = 0x3360;
pub(super) const POINTS: usize = 0x5DF0;
pub(super) const WHICH_FRAME: usize = 0x852_7A90;
pub(super) const DAY: usize = 0x861_7FC0;
pub(super) const SOFTNESS: usize = 0xAB4_9008;
pub(super) const SUN: usize = 0x84D_E7B0;

const TIERS: [&str; 5] = ["off", "lowest", "low", "medium", "high"];
const MAPS: [&str; 3] = ["whole", "half-size", "kept whole"];
const LINES: u32 = 24;
const SETTLES: u32 = 4;
const SOFTER: f32 = 0.05;

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Map {
    Whole,
    Half,
    KeptWhole,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Picked {
    tier: usize,
    map: Map,
    reach: Reach,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Made {
    filtered: i32,
    points: [f32; 4],
    day: f32,
    softness: f32,
    sun: [f32; 2],
}

pub(in crate::hooks) unsafe fn points(base: usize) -> [f32; 4] {
    let number = |rva: usize| unsafe { ((base + rva) as *const u32).read_volatile() };
    let points = FRAMES + FRAME * (number(WHICH_FRAME) & 1) as usize + POINTS;
    std::array::from_fn(|k| f32::from_bits(number(points + 4 * k)))
}

impl Picked {
    unsafe fn of(object: usize, map: Map, reach: Reach) -> Self {
        let tier = unsafe { ((object + TIER) as *const i32).read_volatile() };
        Self { tier: tier.clamp(0, TIERS.len() as i32 - 1) as usize, map, reach }
    }
}

impl Made {
    unsafe fn of(base: usize) -> Self {
        let number = |rva: usize| unsafe { ((base + rva) as *const u32).read_volatile() };
        let real = |rva: usize| f32::from_bits(number(rva));
        Self {
            filtered: number(FILTERED) as i32,
            points: unsafe { points(base) },
            day: real(DAY),
            softness: real(SOFTNESS).max(0.0),
            sun: [real(SUN), real(SUN + 4)],
        }
    }

    fn sun_s_width(&self) -> f32 {
        let [least, most] = self.sun;
        least + self.softness * (most - least)
    }
}

impl fmt::Display for Made {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [first, second, third, last] = self.points.map(|metres| 1000.0 * metres);
        let minutes = (self.day * 1440.0) as i32;
        write!(
            f,
            "{} of 4 cascades fully filtered, points of {first:.1}, {second:.1}, {third:.1} and {last:.1} mm, softness {:.2} for a sun {:.2} degrees wide, {:02}:{:02} in the game",
            self.filtered,
            self.softness,
            self.sun_s_width(),
            minutes / 60,
            minutes % 60
        )
    }
}

fn shares<const N: usize>(names: [&str; N], images: [u32; N]) -> String {
    let all: u32 = images.iter().sum();
    let met = names.iter().zip(images).filter(|&(_, of)| of > 0);
    met.map(|(name, of)| format!(" {name} {:.0}%", 100.0 * f64::from(of) / f64::from(all))).collect()
}

struct Flight {
    zone: Option<usize>,
    changes: u32,
    tiers: [u32; TIERS.len()],
    maps: [u32; MAPS.len()],
    points: [f64; 2],
    softness: [f32; 2],
}

impl Flight {
    const fn over(zone: Option<usize>) -> Self {
        let (tiers, maps) = ([0; TIERS.len()], [0; MAPS.len()]);
        Self { zone, changes: 0, tiers, maps, points: [0.0; 2], softness: [f32::MAX, 0.0] }
    }

    fn add(&mut self, picked: Picked, made: &Made) {
        self.tiers[picked.tier] += 1;
        self.maps[picked.map as usize] += 1;
        self.points.iter_mut().zip(made.points).for_each(|(sum, metres)| *sum += f64::from(metres));
        let [least, most] = self.softness;
        self.softness = [least.min(made.softness), most.max(made.softness)];
    }

    fn total(&self) -> Option<String> {
        let images: u32 = self.tiers.iter().sum();
        let zone = self.zone.filter(|_| images > 0)?;
        let [first, second] = self.points.map(|sum| 1000.0 * sum / f64::from(images));
        let [least, most] = self.softness;
        Some(format!(
            "flight of zone {zone}: images {images}, changes {}, quality{}, map{}, points of {first:.1} and {second:.1} mm on average in the first two cascades, softness {least:.2} to {most:.2}",
            self.changes,
            shares(TIERS, self.tiers),
            shares(MAPS, self.maps)
        ))
    }
}

struct Watch {
    next: Option<Picked>,
    last: Option<(Picked, i32, f32)>,
    softness: f32,
    changes: u32,
    told_in: u32,
    left: u32,
    flight: Flight,
}

impl Watch {
    const fn new() -> Self {
        Self { next: None, last: None, softness: 0.0, changes: 0, told_in: 0, left: LINES, flight: Flight::over(None) }
    }

    fn frame(&mut self, picked: Picked, made_before: Made, zone: Option<usize>) -> Vec<String> {
        let mut said = Vec::new();
        if self.flight.zone != zone {
            said.extend(std::mem::replace(&mut self.flight, Flight::over(zone)).total());
        }
        let Some(before) = self.next.replace(picked) else { return said };
        if (made_before.softness - self.softness).abs() >= SOFTER {
            self.softness = made_before.softness;
        }
        let now = (before, made_before.filtered, self.softness);
        let last = self.last.replace(now);
        if last != Some(now) {
            self.flight.changes += u32::from(last.is_some());
            self.changes += 1;
            self.told_in = if self.told_in == 0 { SETTLES } else { self.told_in };
        }
        self.flight.add(before, &made_before);
        if self.told_in > 0 {
            self.told_in -= 1;
            if self.told_in == 0 && self.left > 0 {
                self.tell(before, &made_before, &mut said);
            }
        }
        said
    }

    fn tell(&mut self, picked: Picked, made: &Made, said: &mut Vec<String>) {
        let more = match std::mem::take(&mut self.changes) {
            0 | 1 => String::new(),
            changes => format!(", {changes} changes since the last line"),
        };
        said.push(format!("quality {}, map {}{}, {made}{more}", TIERS[picked.tier], MAPS[picked.map as usize], picked.reach));
        self.left -= 1;
        if self.left == 0 {
            said.push("the next changes are not told".to_owned());
        }
    }
}

fn watching() -> MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn tell_more() {
    watching().left += 2 * LINES;
}

pub(super) unsafe fn frame(base: usize, object: usize, map: Map) {
    let (picked, made_before) = unsafe { (Picked::of(object, map, Reach::now(base)), Made::of(base)) };
    let said = watching().frame(picked, made_before, turns::zone_in_flight());
    for line in said {
        tracing::info!("sun shadows: {line} ({})", super::LOG);
    }
}

#[cfg(test)]
mod tests;

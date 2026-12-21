// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const QUALITY: &str = "tree_quality";
const TESSELLATION: &str = "tree_tessellation_enabled";

pub const ABOVE_SWITCH: &str = "COROQ_TREES_ABOVE_RETAIL";
pub const AFTER_WORLD_SWITCH: &str = "COROQ_TREES_AFTER_WORLD";
pub const DISTANCE_SWITCH: &str = "COROQ_TREE_DISTANCE";

pub const DISTANCES: [u32; 5] = [100, 150, 200, 300, 400];

const MOVES: u32 = 240;
const SETTLE: Duration = Duration::from_secs(10);
const LATEST: Duration = Duration::from_secs(240);

static DETAIL_PLACED: AtomicBool = AtomicBool::new(false);
static CLOCK_PLACED: AtomicBool = AtomicBool::new(false);
static GIVEN: AtomicBool = AtomicBool::new(false);
static WAIT: Mutex<Wait> = Mutex::new(Wait::new());

pub fn detail_asked() -> bool {
    unless_off(std::env::var(ABOVE_SWITCH).ok().as_deref())
}

pub fn detail_placed() {
    DETAIL_PLACED.store(true, Ordering::Release);
}

pub(super) fn detailed() -> bool {
    DETAIL_PLACED.load(Ordering::Acquire)
}

fn late_with(key: &str, detailed: bool) -> bool {
    key == TESSELLATION || (key == QUALITY && !detailed)
}

pub(super) fn late(key: &str) -> bool {
    late_with(key, detailed())
}

fn unless_off(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn after_world() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| unless_off(std::env::var(AFTER_WORLD_SWITCH).ok().as_deref()))
}

pub(super) fn clock_placed() {
    CLOCK_PLACED.store(true, Ordering::Release);
}

pub(super) fn waits(key: &str, live: bool) -> bool {
    live && late(key)
        && !GIVEN.load(Ordering::Acquire)
        && CLOCK_PLACED.load(Ordering::Acquire)
        && after_world()
        && super::retail_caps::key_lifted(key)
}

pub(super) fn given() -> bool {
    !GIVEN.swap(true, Ordering::AcqRel)
}

#[derive(Debug)]
struct Wait {
    first: Option<Instant>,
    first_move: Option<Instant>,
    last: Option<i64>,
    moves: u32,
}

impl Wait {
    const fn new() -> Self {
        Self { first: None, first_move: None, last: None, moves: 0 }
    }

    fn read(&mut self, clock: i64, now: Instant) -> bool {
        let first = *self.first.get_or_insert(now);
        if self.last.is_some_and(|last| last != clock) {
            self.moves += 1;
            self.first_move.get_or_insert(now);
        }
        self.last = Some(clock);
        let settled = self.first_move.is_some_and(|at| now.duration_since(at) >= SETTLE);
        (self.moves >= MOVES && settled) || now.duration_since(first) >= LATEST
    }
}

fn any_lifted() -> bool {
    static ANY: OnceLock<bool> = OnceLock::new();
    *ANY.get_or_init(|| [QUALITY, TESSELLATION].iter().any(|key| late(key) && super::retail_caps::key_lifted(key)))
}

pub(super) fn due(clock: i64) -> bool {
    if GIVEN.load(Ordering::Acquire) || !after_world() || !any_lifted() {
        return false;
    }
    WAIT.lock().unwrap_or_else(|e| e.into_inner()).read(clock, Instant::now())
}

fn parse_distance(value: Option<&str>) -> Result<u32, String> {
    let Some(text) = value.map(str::trim).filter(|t| !t.is_empty()) else { return Ok(DISTANCES[0]) };
    text.trim_end_matches('%')
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| DISTANCES.contains(n))
        .ok_or_else(|| format!("{DISTANCE_SWITCH}={text} is none of {DISTANCES:?}"))
}

pub fn distance() -> u32 {
    static DISTANCE: OnceLock<u32> = OnceLock::new();
    *DISTANCE.get_or_init(|| match parse_distance(std::env::var(DISTANCE_SWITCH).ok().as_deref()) {
        Ok(percent) => percent,
        Err(why) => {
            tracing::warn!("trees: {why}: the map's own distance");
            DISTANCES[0]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_values_are_due_once_the_clock_has_moved_often_and_long_enough() {
        let start = Instant::now();
        let mut wait = Wait::new();
        for i in 0..10_000 {
            assert!(!wait.read(500, start + Duration::from_millis(i)));
        }
        let moving = start + Duration::from_secs(10);
        for i in 0..MOVES {
            let due = wait.read(501 + i64::from(i), moving + Duration::from_millis(u64::from(i) * 16));
            assert!(!due, "move {i} comes before ten seconds of moves");
        }
        assert!(!wait.read(900, moving + Duration::from_secs(9)));
        assert!(wait.read(901, moving + SETTLE));
    }

    #[test]
    fn a_clock_that_never_moves_gives_them_in_the_end() {
        let start = Instant::now();
        let mut wait = Wait::new();
        assert!(!wait.read(7, start));
        assert!(!wait.read(7, start + LATEST - Duration::from_secs(1)));
        assert!(wait.read(7, start + LATEST));
    }

    #[test]
    fn few_moves_are_not_enough_however_long_they_take() {
        let start = Instant::now();
        let mut wait = Wait::new();
        assert!(!wait.read(1, start));
        assert!(!wait.read(2, start + Duration::from_secs(1)));
        assert!(!wait.read(3, start + Duration::from_secs(60)));
    }

    #[test]
    fn the_distances_start_at_the_maps_own() {
        assert_eq!(DISTANCES[0], 100);
        assert!(DISTANCES.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(parse_distance(None), Ok(100));
        assert_eq!(parse_distance(Some(" ")), Ok(100));
        assert_eq!(parse_distance(Some("150")), Ok(150));
        assert_eq!(parse_distance(Some(" 400% ")), Ok(400));
        assert!(parse_distance(Some("250")).is_err());
        assert!(parse_distance(Some("far")).is_err());
    }

    #[test]
    fn the_trees_wait_for_the_world_unless_turned_off() {
        assert!(unless_off(None) && unless_off(Some("1")));
        assert!(!unless_off(Some("0")) && !unless_off(Some(" Off ")));
    }

    #[test]
    fn a_tree_quality_whose_levels_reach_farther_does_not_wait_for_the_world() {
        assert!(late_with(QUALITY, false) && !late_with(QUALITY, true));
        assert!(late_with(TESSELLATION, false) && late_with(TESSELLATION, true));
        assert!(!late_with("imposter_quality", false));
    }
}

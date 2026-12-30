// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::AVAILABLE;
use crate::diag::turns::Turns;
use crate::host::frame_time::recent;

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_PIPELINE_UNDISPATCHED_AT_ONCE";
const FREE: usize = usize::MAX;
const WAITS_MS: f32 = 1.0;
const FLOWS_MS: f32 = 0.5;
const WAITS: u32 = 2;
const FLOWS: u32 = 4;
const NO_HELP: Duration = Duration::from_secs(20);
const RESPITE: Duration = Duration::from_secs(20);
const SAID_MOST: u32 = 64;

static TURNS: Turns = Turns::of(SWITCH);
static NOW: AtomicUsize = AtomicUsize::new(FREE);
static ROUND: AtomicU64 = AtomicU64::new(0);
static COURSE: Mutex<Option<Course>> = Mutex::new(None);

fn level(word: &str) -> Option<usize> {
    match word.trim() {
        "all" => Some(FREE),
        number => number.parse().ok(),
    }
}

fn levels(value: Option<&str>) -> Vec<usize> {
    let words = value.map(str::trim).filter(|value| !value.is_empty());
    words.and_then(|words| words.split(',').map(level).collect()).unwrap_or_default()
}

fn asked() -> &'static [usize] {
    static ASKED: OnceLock<Vec<usize>> = OnceLock::new();
    ASKED.get_or_init(|| {
        let levels = levels(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on = !levels.is_empty(),
            levels = ?levels.iter().map(|&level| told(level)).collect::<Vec<_>>(),
            by_turns = TURNS.takes_turns(),
            "pipelines: in the world, how many compute programs no run dispatched are made at once while the card waits \
             for our next submission; one a dispatch asks for is made at once as before ({SWITCH}: a number, or a list \
             such as 0,1,4,all for COROQ_TURNS; unset: as many as the memory allows)"
        );
        levels
    })
}

fn told(level: usize) -> String {
    if level == FREE { "all".to_owned() } else { level.to_string() }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pace {
    least: usize,
    most: usize,
    allowed: usize,
    waits: u32,
    flows: u32,
    since: Option<Instant>,
    free_until: Option<Instant>,
}

impl Pace {
    fn of(least: usize, most: usize) -> Pace {
        Pace { least, most, allowed: FREE, waits: 0, flows: 0, since: None, free_until: None }
    }

    fn sample(&mut self, now: Instant, unsent_ms: Option<f32>) -> usize {
        let Some(ms) = unsent_ms else {
            *self = Pace::of(self.least, self.most);
            return FREE;
        };
        if self.free_until.is_some_and(|until| now < until) {
            return FREE;
        }
        self.free_until = None;
        if ms >= WAITS_MS {
            self.flows = 0;
            self.waits += 1;
            if self.waits >= WAITS {
                self.allowed = self.least;
                if now.saturating_duration_since(*self.since.get_or_insert(now)) >= NO_HELP {
                    *self = Pace { free_until: Some(now + RESPITE), ..Pace::of(self.least, self.most) };
                }
            }
        } else if ms < FLOWS_MS {
            self.waits = 0;
            self.since = None;
            self.flows += 1;
            if self.flows >= FLOWS {
                self.flows = 0;
                let more = self.allowed.saturating_mul(2).max(1);
                self.allowed = if more > self.most { FREE } else { more };
            }
        } else {
            self.waits = 0;
            self.flows = 0;
        }
        self.allowed
    }
}

#[derive(Debug)]
struct Course {
    shown: Instant,
    pace: Pace,
    level: usize,
    from: Instant,
    held: Duration,
    made: u64,
    threads: Duration,
    said: u32,
}

impl Course {
    fn begins(now: Instant, least: usize, most: usize) -> Course {
        Course {
            shown: now,
            pace: Pace::of(least, most),
            level: FREE,
            from: now,
            held: Duration::ZERO,
            made: 0,
            threads: Duration::ZERO,
            said: 0,
        }
    }

    fn held(&self, now: Instant) -> Duration {
        let under_way = now.saturating_duration_since(self.from);
        self.held + if self.level == FREE { Duration::ZERO } else { under_way }
    }

    fn goes_to(&mut self, now: Instant, level: usize) -> bool {
        if level == self.level {
            return false;
        }
        self.held = self.held(now);
        self.level = level;
        self.from = now;
        true
    }
}

fn of_turn(levels: &[usize], turn: Option<u32>) -> usize {
    turn.and_then(|turn| levels.get(turn as usize % levels.len().max(1)).copied()).unwrap_or(FREE)
}

fn card(unsent_ms: Option<f32>) {
    let levels = asked();
    if !crate::diag::capture::world_shown() {
        return;
    }
    let now = Instant::now();
    let mut course = COURSE.lock().unwrap_or_else(|e| e.into_inner());
    let least = levels.first().copied().unwrap_or(FREE);
    let course = course.get_or_insert_with(|| Course::begins(now, least, super::logical()));
    let level = if levels.is_empty() {
        FREE
    } else if TURNS.takes_turns() {
        of_turn(levels, TURNS.turn())
    } else {
        course.pace.sample(now, unsent_ms)
    };
    let before = course.level;
    if !course.goes_to(now, level) {
        return;
    }
    NOW.store(level, Relaxed);
    if level > before {
        AVAILABLE.notify_all();
    }
    course.said += 1;
    if course.said <= SAID_MOST {
        tracing::info!(
            at_once = told(level),
            before = told(before),
            unsent_ms = unsent_ms.map_or(-1.0, |ms| (ms * 100.0).round() / 100.0),
            s = now.saturating_duration_since(course.shown).as_secs(),
            "pipelines: the compute programs no run dispatched, made at once in the world ({SWITCH})"
        );
    }
}

pub(super) fn most() -> usize {
    let round = recent::rounds();
    if ROUND.swap(round, Relaxed) != round {
        card(recent::unsent());
    }
    NOW.load(Relaxed)
}

pub(super) fn made(took: Duration, none_left: bool) {
    let mut course = COURSE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(course) = course.as_mut() else { return };
    course.made += 1;
    course.threads += took;
    if !none_left {
        return;
    }
    let now = Instant::now();
    if course.made >= 10 {
        tracing::info!(
            made = course.made,
            threads_s = course.threads.as_secs(),
            s = now.saturating_duration_since(course.shown).as_secs(),
            held_s = course.held(now).as_secs(),
            "pipelines: all those made behind the game are made, so many seconds after the world showed ({SWITCH})"
        );
    }
    course.made = 0;
    course.threads = Duration::ZERO;
}

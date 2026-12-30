// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::next_camera::counters_a_second;
use super::hand_film::{self, Told};
use super::{gesture, lock, pace};
use crate::host::frame_time::counter;

const PACKETS: usize = 512;
const READS: usize = 8;
const LATELY: usize = 4;
const PACE_OVER_US: i64 = 10_000;
const A_NEW_MOVE_US: i64 = 20_000;
const STILL_AFTER_US: i64 = 2_000;
const FARTHEST_US: i64 = 12_000;
const LAID_AFTER: f64 = 0.013;
const A_STEP: f64 = 0.033;
const LONGEST_STEP: f64 = 0.066;
const QUICKENS: f64 = 1.5;
const SPARE: f64 = 0.004;
const READ_LATELY_US: i64 = 100_000;
const MOVED_LATELY_US: i64 = 100_000;
const RESTS_AFTER_US: i64 = 300_000;
const SLOW: f64 = 1.75;
const QUICK_OVER_US: i64 = 8_000;
const QUICK_FROM: f64 = 1.05;
const TIMES_AS_FAST: f64 = 2.0;
const LEANS: f32 = 0.2;
const A_STICK_KEEPS_IT_US: i64 = 250_000;
const FIRST_OF_A_START_US: i64 = 30_000;
const A_START: f64 = 1.0;
const STARTS_TOLD: usize = 20;

static FOLLOWED: AtomicBool = AtomicBool::new(false);
static MOUSE: Mutex<Mouse> = Mutex::new(Mouse::NEW);
#[cfg(test)]
pub(crate) static READ_AT_ANY_TIME_FOR_TEST: std::sync::OnceLock<()> = std::sync::OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq)]
struct Read {
    image: u32,
    at: i64,
    after: Option<i64>,
    counts: [i64; 2],
    moved: [i64; 2],
    turns_by: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Since {
    pub(super) read: i64,
    pub(super) at: i64,
    pub(super) radians: [f64; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Turned {
    pub(super) counts: [f64; 2],
    pub(super) radians: [f64; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Shown {
    pub(super) step: Option<f64>,
    pub(super) after_read: f64,
    pub(super) later: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Known {
    Now,
    AtItsLastWord,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pace {
    last: i64,
    half_apart: i64,
    over: i64,
    by: [i64; 2],
}

struct Mouse {
    turns: bool,
    turned_it_last: bool,
    leaned: Option<i64>,
    moved: [i64; 2],
    taken: [i64; 2],
    packets: VecDeque<(i64, [i64; 2])>,
    reads: VecDeque<Read>,
    turns_by: [f64; 2],
    start: Option<(i64, i64)>,
    starts: Vec<f64>,
}

impl Read {
    fn turned(&self) -> Turned {
        let counts = self.counts.map(|count| count as f64);
        Turned { counts, radians: from_fn(|n| counts[n] * self.turns_by[n]) }
    }
}

fn mean(all: impl Iterator<Item = i64>) -> Option<i64> {
    let (sum, many) = all.take(LATELY).fold((0, 0), |(sum, many), one| (sum + one, many + 1));
    (many > 0).then(|| sum / many)
}

impl Mouse {
    const NEW: Mouse = Mouse {
        turns: false,
        turned_it_last: false,
        leaned: None,
        moved: [0; 2],
        taken: [0; 2],
        packets: VecDeque::new(),
        reads: VecDeque::new(),
        turns_by: [0.0; 2],
        start: None,
        starts: Vec::new(),
    };

    fn tells_its_starts(&mut self, at: i64, a_second: i64) {
        let ticks = |us: i64| us * a_second / 1_000_000;
        let last = self.packets.back().map(|&(last, _)| last);
        let rested = last.is_none_or(|last| at - last > ticks(A_NEW_MOVE_US));
        if let (Some((from, was)), Some(last)) = (self.start, last)
            && (rested || last - from >= ticks(FIRST_OF_A_START_US))
        {
            let part = (ticks(FIRST_OF_A_START_US) as f64 / (last - from).max(1) as f64).min(1.0);
            let degrees = (part * (self.moved[0] - was) as f64 * self.turns_by[0]).abs().to_degrees();
            self.start = None;
            if self.turns && degrees >= A_START && self.starts.len() < PACKETS {
                self.starts.push(degrees);
            }
        }
        if rested {
            self.start = Some((at, self.moved[0]));
        }
    }

    fn starts_told(&mut self) -> Option<[f64; 4]> {
        let count = self.starts.len();
        if count < STARTS_TOLD {
            return None;
        }
        self.starts.sort_by(f64::total_cmp);
        let told = [count as f64, self.starts[count / 2], self.starts[count * 9 / 10], self.starts[count - 1]];
        self.starts.clear();
        Some(told)
    }

    fn moves(&mut self, by: [i32; 2], at: i64) {
        self.moved = from_fn(|n| self.moved[n] + i64::from(by[n]));
        if self.packets.len() == PACKETS {
            self.packets.pop_front();
        }
        self.packets.push_back((at, self.moved));
    }

    fn taken(&mut self, counts: [i32; 2], image: u32, at: i64, began: Option<i64>) {
        (self.turns, self.taken) = (true, self.moved);
        self.turned_it_last |= counts != [0; 2];
        if self.reads.len() == READS {
            self.reads.pop_front();
        }
        let (counts, after) = (counts.map(i64::from), began.map(|began| at - began));
        self.reads.push_back(Read { image, at, after, counts, moved: self.moved, turns_by: self.turns_by });
    }

    fn turns_by(&mut self, radians: [f32; 2], image: u32) {
        self.turns_by = radians.map(f64::from);
        if let Some(read) = self.reads.back_mut().filter(|read| read.image == image) {
            read.turns_by = self.turns_by;
        }
    }

    fn lets_go(&mut self) {
        (self.turns, self.taken) = (false, self.moved);
    }

    fn leaves_it_to_a_stick(&mut self, at: i64) {
        (self.turned_it_last, self.leaned) = (false, Some(at));
    }

    fn is_read(&self, now: i64, a_second: i64) -> bool {
        let lately = |read: &Read| now - read.at <= READ_LATELY_US * a_second / 1_000_000;
        #[cfg(test)]
        let lately = |read: &Read| lately(read) || READ_AT_ANY_TIME_FOR_TEST.get().is_some();
        self.turns && self.reads.back().is_some_and(lately)
    }

    fn turns_the_view(&self, now: i64, a_second: i64) -> bool {
        let left = |leaned: i64| now - leaned > A_STICK_KEEPS_IT_US * a_second / 1_000_000;
        self.turned_it_last && self.leaned.is_none_or(left) && self.is_read(now, a_second)
    }

    fn pace(&self, now: i64, a_second: i64) -> Option<Pace> {
        let ticks = |us: i64| us * a_second / 1_000_000;
        let &(last, moved) = self.packets.back()?;
        let (mut first, mut packets) = ((last, moved), 0);
        for &(at, moved) in self.packets.iter().rev().skip(1) {
            if last - first.0 >= ticks(PACE_OVER_US) || first.0 - at > ticks(A_NEW_MOVE_US) {
                break;
            }
            (first, packets) = ((at, moved), packets + 1);
        }
        let over = last - first.0;
        let goes_on = over > 0 && now - last <= 2 * over / packets + ticks(STILL_AFTER_US);
        goes_on.then(|| Pace { last, half_apart: over / (2 * packets), over, by: from_fn(|n| moved[n] - first.1[n]) })
    }

    fn goes_on(&self, now: i64, until: i64, a_second: i64) -> [f64; 2] {
        let Some(Pace { last, half_apart, over, by }) = self.pace(now, a_second) else { return [0.0; 2] };
        let to_come = (until - last - half_apart).max(0) as f64 / over as f64;
        by.map(|by| by as f64 * to_come)
    }

    fn moved_at(&self, at: i64, now: i64, a_second: i64) -> [f64; 2] {
        let (ticks, counts) = (|us: i64| us * a_second / 1_000_000, |moved: [i64; 2]| moved.map(|count| count as f64));
        let Some(&(last, moved)) = self.packets.back() else { return counts(self.moved) };
        if at >= last {
            let to_come = if at > now { self.goes_on(now, at.min(now + ticks(FARTHEST_US)), a_second) } else { [0.0; 2] };
            return from_fn(|n| moved[n] as f64 + to_come[n]);
        }
        let after = self.packets.partition_point(|&(when, _)| when <= at);
        let (when, moved) = self.packets[after];
        match after.checked_sub(1).map(|before| self.packets[before]) {
            Some((from, before)) if when - from <= ticks(A_NEW_MOVE_US) => {
                let part = (at - from) as f64 / (when - from) as f64;
                from_fn(|n| before[n] as f64 + part * (moved[n] - before[n]) as f64)
            }
            Some((_, before)) => counts(before),
            None => counts(moved),
        }
    }

    fn is_in_use(&self, now: i64, a_second: i64) -> bool {
        self.packets.back().is_some_and(|&(last, _)| now - last <= RESTS_AFTER_US * a_second / 1_000_000)
    }

    fn slows(&self, now: i64, a_second: i64) -> bool {
        let before = |us: i64| now - us * a_second / 1_000_000;
        let across = |at: i64| self.moved_at(at, now, a_second)[0];
        let from = across(before(MOVED_LATELY_US));
        let mut lately = self.packets.iter().rev().take_while(|(at, _)| *at > before(MOVED_LATELY_US));
        let pace = (across(now) - across(before(PACE_OVER_US))) * self.turns_by[0] * 1e6 / PACE_OVER_US as f64;
        self.turns_by[0] != 0.0 && pace.abs() < SLOW && lately.any(|(_, moved)| moved[0] as f64 != from)
    }

    fn quickens(&self, now: i64, a_second: i64) -> Option<f64> {
        let turned = |us: i64| self.moved_at(now - us * a_second / 1_000_000, now, a_second)[0] * self.turns_by[0];
        let pace = |ago: i64| (turned(ago) - turned(ago + QUICK_OVER_US)) * 1e6 / QUICK_OVER_US as f64;
        let [now, before] = [pace(0), pace(2 * QUICK_OVER_US)];
        let as_before = (before * now.signum()).max(0.0);
        (now.abs() > QUICK_FROM && now.abs() > TIMES_AS_FAST * as_before).then_some(now.signum())
    }

    fn will_turn(&self, image: u32, shown: Shown, known: Known, now: i64, a_second: i64) -> [[f64; 2]; 2] {
        let Shown { step, after_read, later } = shown;
        let read = self.reads.iter().rev().find(|read| read.image == image);
        let gone = read.map_or(f64::INFINITY, |read| (now - read.at) as f64 / a_second as f64);
        let so_far = read.map_or([0; 2], |read| from_fn(|n| self.moved[n] - read.moved[n])).map(|counts| counts as f64);
        let last = self.pace(now, a_second).filter(|_| known == Known::AtItsLastWord).map(|pace| pace.last);
        let at = |us: i64| self.moved_at(last.unwrap_or(now) - us * a_second / 1_000_000, now, a_second);
        let unknown = last.map_or(0.0, |last| (now - last) as f64 / a_second as f64 + SPARE);
        let [now, lately, before] = [0, PACE_OVER_US, 2 * PACE_OVER_US].map(at);
        let until_shown = (LAID_AFTER + 0.5 * step.unwrap_or(A_STEP).min(LONGEST_STEP)).max(after_read - gone) + later + unknown;
        let paces = until_shown * 1e6 / PACE_OVER_US as f64;
        let to_come: [f64; 2] = from_fn(|n| {
            let [last, first] = [now[n] - lately[n], lately[n] - before[n]];
            let quicker = (last.abs() - first.abs()).max(0.0).copysign(last);
            paces * (last + QUICKENS * quicker)
        });
        [so_far, from_fn(|n| so_far[n] + to_come[n])].map(|counts| from_fn(|n| counts[n] * self.turns_by[n]))
    }

    fn since(&self, image: u32, at: i64, now: i64, a_second: i64) -> Option<Since> {
        let read = self.reads.iter().rev().find(|read| read.image == image)?;
        let at = at.max(read.at);
        let moved = self.moved_at(at, now, a_second);
        let radians = from_fn(|n| (moved[n] - read.moved[n] as f64) * self.turns_by[n]);
        Some(Since { read: read.at, at, radians })
    }

    fn went(&self, [from, to]: [i64; 2], now: i64, a_second: i64) -> [f64; 2] {
        let [from, to] = [from, to].map(|at| self.moved_at(at, now, a_second));
        from_fn(|n| (to[n] - from[n]) * self.turns_by[n])
    }

    fn reads_at(&self, began: Option<i64>) -> Option<i64> {
        let last = self.reads.back()?.at;
        let after = || mean(self.reads.iter().rev().filter_map(|read| read.after));
        let steps = || mean(self.reads.iter().zip(self.reads.iter().skip(1)).rev().map(|(before, read)| read.at - before.at));
        began.and_then(|began| Some(began + after()?)).or_else(|| Some(last + steps()?))
    }

    fn ahead(&self, now: i64, began: Option<i64>, a_second: i64) -> i64 {
        self.reads_at(began).map_or(0, |at| (at - now).clamp(0, FARTHEST_US * a_second / 1_000_000))
    }

    fn read_after(&self, image: u32, now: i64, began: Option<i64>, a_second: i64) -> i64 {
        let mut reads = self.reads.iter().rev();
        match reads.next() {
            Some(last) if last.image == image => reads.next().map_or(0, |before| last.at - before.at),
            Some(last) => now + self.ahead(now, began, a_second) - last.at,
            None => 0,
        }
    }

    fn turned(&self, image: u32) -> Turned {
        self.reads.iter().rev().find(|read| read.image == image).map_or(Turned::default(), Read::turned)
    }

    fn to_come(&self, image: u32, now: i64, began: Option<i64>, a_second: i64) -> Turned {
        if self.reads.back().is_some_and(|read| read.image == image) {
            return self.turned(image);
        }
        if !self.is_read(now, a_second) {
            return Turned::default();
        }
        let to_come = self.goes_on(now, now + self.ahead(now, began, a_second), a_second);
        let counts = from_fn(|n| (self.moved[n] - self.taken[n]) as f64 + to_come[n]);
        Turned { counts, radians: from_fn(|n| counts[n] * self.turns_by[n]) }
    }
}

pub fn title_mouse_is_followed() -> bool {
    FOLLOWED.load(Relaxed)
}

pub fn title_mouse_moved(counts: [i32; 2]) {
    if counts != [0; 2] && title_mouse_is_followed() {
        let at = counter();
        let mut mouse = lock(&MOUSE);
        mouse.tells_its_starts(at, counters_a_second());
        mouse.moves(counts, at);
    }
}

pub fn title_camera_took_the_mouse(counts: [i32; 2]) {
    if title_mouse_is_followed() {
        let (image, at) = (pace::now(), counter());
        let began = pace::tick(image).map(|(began, _)| began);
        let moved = {
            let mut mouse = lock(&MOUSE);
            mouse.taken(counts, image, at, began);
            mouse.moved
        };
        let told = || [began.map_or(f64::NAN, |began| began as f64), at as f64, moved[0] as f64, moved[1] as f64];
        hand_film::tells(image, Told::Read, told);
    }
}

pub fn title_mouse_turns_by(radians: [f32; 2]) {
    if title_mouse_is_followed() && radians.iter().all(|radians| radians.is_finite()) {
        let image = pace::now();
        lock(&MOUSE).turns_by(radians, image);
    }
}

pub fn title_let_the_mouse_go() {
    if title_mouse_is_followed() {
        lock(&MOUSE).lets_go();
    }
}

pub fn title_stick_leans([x, y]: [f32; 2]) {
    if !title_mouse_is_followed() {
        return;
    }
    gesture::stick_leans([x, y]);
    if x.hypot(y) > LEANS {
        let at = counter();
        lock(&MOUSE).leaves_it_to_a_stick(at);
    }
}

pub(super) fn follow(on: bool) {
    if on != FOLLOWED.swap(on, Relaxed) && on {
        *lock(&MOUSE) = Mouse::NEW;
    }
}

pub(super) fn turns_the_view() -> bool {
    let mouse = lock(&MOUSE);
    mouse.turns_the_view(counter(), counters_a_second())
}

pub(super) fn is_in_use() -> bool {
    lock(&MOUSE).is_in_use(counter(), counters_a_second())
}

pub(super) fn slows() -> bool {
    lock(&MOUSE).slows(counter(), counters_a_second())
}

pub(super) fn quickens() -> Option<f64> {
    lock(&MOUSE).quickens(counter(), counters_a_second())
}

pub(super) fn will_turn(image: u32, shown: Shown, known: Known) -> [[f64; 2]; 2] {
    let mouse = lock(&MOUSE);
    let (now, a_second) = (counter(), counters_a_second());
    let [so_far, will_turn] = mouse.will_turn(image, shown, known, now, a_second);
    hand_film::tells(image, Told::Foreseen, || {
        let last = mouse.packets.back().map_or(f64::NAN, |&(last, _)| last as f64);
        let [[count_x, count_y], [so_far_x, so_far_y], [will_x, will_y]] =
            [mouse.turns_by, so_far, will_turn].map(|turned| turned.map(f64::to_degrees));
        let step_ms = shown.step.map_or(f64::NAN, |step| 1e3 * step);
        [now as f64, last, step_ms, 1e3 * shown.after_read, count_x, count_y, so_far_x, so_far_y, will_x, will_y]
    });
    [so_far, will_turn]
}

pub(super) fn starts_told() -> String {
    lock(&MOUSE).starts_told().map_or_else(String::new, |[count, half, one_in_ten, most]| {
        format!(
            "; the last {count:.0} times the hand started from rest, it turned the view {half:.1} degrees across in the first {} ms at \
             the median, {one_in_ten:.1} in one of ten and {most:.1} at most",
            FIRST_OF_A_START_US / 1_000
        )
    })
}

pub(super) fn turned(image: u32) -> Turned {
    lock(&MOUSE).turned(image)
}

pub(super) fn since(image: u32, at: i64) -> Option<Since> {
    lock(&MOUSE).since(image, at, counter(), counters_a_second())
}

pub(super) fn went(from: i64, to: i64) -> [f64; 2] {
    lock(&MOUSE).went([from, to], counter(), counters_a_second())
}

pub(super) fn to_come(image: u32) -> (Turned, u64) {
    let began = pace::tick(image).map(|(began, _)| began);
    let mouse = lock(&MOUSE);
    let (now, a_second) = (counter(), counters_a_second());
    let after = mouse.read_after(image, now, began, a_second) * 1_000_000 / a_second;
    (mouse.to_come(image, now, began, a_second), after.max(1).unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A_SECOND: i64 = 1_000_000;

    fn moved(packets: impl IntoIterator<Item = (i64, [i32; 2])>) -> Mouse {
        let mut mouse = Mouse::NEW;
        packets.into_iter().for_each(|(at, by)| mouse.moves(by, at));
        mouse
    }

    fn shown(step: Option<f64>, after_read: f64) -> Shown {
        Shown { step, after_read, later: 0.0 }
    }

    #[test]
    fn what_the_camera_took_is_known_for_each_image() {
        let mut mouse = moved([(1_000, [10, -4]), (2_000, [6, 0])]);
        mouse.taken([16, -4], 7, 2_500, Some(1_500));
        mouse.turns_by([-0.25, -0.5], 7);
        mouse.moves([3, 3], 3_000);
        mouse.taken([3, 3], 8, 9_000, Some(7_000));
        assert_eq!(mouse.turned(7), Turned { counts: [16.0, -4.0], radians: [-4.0, 2.0] });
        assert_eq!(mouse.turned(8).radians, [-0.75, -1.5], "as much for a count as the image before until it is said");
        mouse.turns_by([-0.5, -0.5], 8);
        assert_eq!((mouse.turned(8).radians[0], mouse.turned(7).radians[0]), (-1.5, -4.0));
        assert_eq!(mouse.turned(9), Turned::default());
        assert_eq!(mouse.to_come(8, 9_500, None, A_SECOND), mouse.turned(8), "it was read for that image already");
    }

    #[test]
    fn how_far_a_hand_goes_as_it_starts_from_rest_is_told() {
        let mut mouse = Mouse::NEW;
        mouse.turns_by([-0.01_f32.to_radians(), 0.0], 0);
        let mut strokes = |strokes: i64, ms: i64, by: i32, from: i64| {
            mouse.turns = from < 30_000;
            for stroke in 0..strokes {
                for ms in 0..ms {
                    let at = (from + 200 * stroke + ms) * 1_000;
                    mouse.tells_its_starts(at, A_SECOND);
                    mouse.moves([if stroke % 2 == 0 { by } else { -by }, 0], at);
                }
            }
            mouse.starts_told()
        };
        assert_eq!(strokes(19, 60, 40, 1_000), None, "too few to say");
        let [count, half, one_in_ten, most] = strokes(2, 10, 100, 9_000).expect("twenty");
        assert_eq!(count, 20.0, "the last one still goes on");
        assert!((half - 12.4).abs() < 0.5 && (one_in_ten - half).abs() < 0.01 && (most - half).abs() < 0.01, "{half} {one_in_ten} {most}");
        assert_eq!(strokes(30, 60, 1, 20_000), None, "a hand that trembles does not start");
        assert_eq!(strokes(30, 60, 40, 30_000), None, "a mouse in a menu turns no view");
    }

    #[test]
    fn what_the_hand_did_between_two_moments_is_known() {
        let mut mouse = moved((1..=30).map(|ms| (ms * 1_000, [if ms <= 20 { 5 } else { -5 }, 0])));
        mouse.taken([50, 0], 1, 30_000, None);
        mouse.turns_by([-0.001, -0.001], 1);
        let went = |from: i64, to: i64| (mouse.went([from * 1_000, to * 1_000], 30_000, A_SECOND)[0] * 1e6).round() / 1e6;
        assert_eq!([went(5, 15), went(15, 25), went(22, 28)], [-0.05, 0.0, 0.03]);
        assert_eq!(went(12, 12), 0.0);
    }

    #[test]
    fn what_came_since_and_its_pace_until_the_next_read_are_foreseen() {
        let mut mouse = moved((1..=30).map(|ms| (ms * 1_000, [5, 0])));
        mouse.taken([150, 0], 1, 30_000, Some(26_000));
        mouse.turns_by([-0.001, -0.001], 1);
        (31..=50).for_each(|ms| mouse.moves([5, 0], ms * 1_000));
        let counts = |now: i64, began: Option<i64>| mouse.to_come(2, now, began, A_SECOND).counts[0];
        assert_eq!(counts(50_000, Some(46_000)), 100.0, "it reads now");
        assert!((counts(50_000, Some(52_000)) - 130.0).abs() < 3.0, "six ms more");
        assert!((counts(50_900, Some(52_000)) - 130.0).abs() < 3.0, "the time since the last packet counts too");
        assert!((counts(50_000, Some(90_000)) - 160.0).abs() < 3.0, "never more than twelve");
        assert_eq!(counts(50_000, None), 100.0, "one read tells no pace of reads");
        assert_eq!(counts(55_000, Some(60_000)), 100.0, "the hand has stopped");
    }

    #[test]
    fn how_far_a_hand_goes_until_its_image_is_shown_is_told_before() {
        let will_turn = |pace: fn(i64) -> i32| {
            let mut mouse = moved((1..=40).map(|ms| (ms * 1_000, [pace(ms), -pace(ms)])));
            mouse.turns_by([-0.001, -0.001], 1);
            mouse.will_turn(1, shown(Some(0.030), 0.0), Known::Now, 40_000, A_SECOND)[1]
        };
        let near = |[across, up]: [f64; 2], by: f64| (across - by).abs() < 1e-6 && (up + by).abs() < 1e-6;
        assert!(near(will_turn(|_| 0), 0.0), "a hand at rest");
        assert!(near(will_turn(|_| 5), -0.140), "one as fast as before: {:?}", will_turn(|_| 5));
        assert!(near(will_turn(|ms| if ms > 30 { 5 } else { 3 }), -0.224), "one that quickens goes further");
        assert!(near(will_turn(|ms| if ms > 30 { 3 } else { 5 }), -0.084), "one that slows does not");
        let mut mouse = moved((1..=40).map(|ms| (ms * 1_000, [5, -5])));
        mouse.turns_by([-0.001, -0.001], 1);
        for (step, by) in [(Some(0.050), -0.190), (Some(0.9), -0.230), (None, -0.1475)] {
            assert!(near(mouse.will_turn(1, shown(step, 0.0), Known::Now, 40_000, A_SECOND)[1], by), "a step of {step:?}");
        }
    }

    #[test]
    fn what_the_hand_did_since_the_title_read_it_counts_too() {
        let mut mouse = moved((1..=30).map(|ms| (ms * 1_000, [5, 0])));
        mouse.taken([150, 0], 7, 30_000, None);
        mouse.turns_by([-0.001, -0.001], 7);
        (31..=40).for_each(|ms| mouse.moves([5, 0], ms * 1_000));
        let across = |after_read| mouse.will_turn(7, shown(Some(0.030), after_read), Known::Now, 40_000, A_SECOND).map(|by| by[0]);
        let near = |by: [f64; 2], so_far: f64, shown: f64| (by[0] - so_far).abs() < 1e-6 && (by[1] - shown).abs() < 1e-6;
        assert!(near(across(0.0), -0.050, -0.190), "ten ms gone and twenty-eight to come: {:?}", across(0.0));
        assert!(near(across(0.050), -0.050, -0.250), "the image in the middle was shown fifty ms after the read lately");
        let long_gone = mouse.will_turn(6, shown(Some(0.030), 0.050), Known::Now, 40_000, A_SECOND).map(|by| by[0]);
        assert!(near(long_gone, 0.0, -0.140), "a read long gone");
    }

    #[test]
    fn an_image_that_may_come_later_is_looked_for_further_while_the_hand_goes() {
        let across = |pace: i32, later: f64| {
            let mut mouse = moved((1..=40).map(|ms| (ms * 1_000, [pace, 0])));
            mouse.turns_by([-0.001, -0.001], 1);
            mouse.will_turn(1, Shown { step: Some(0.030), after_read: 0.0, later }, Known::Now, 40_000, A_SECOND)[1][0]
        };
        assert!((across(5, 0.0) + 0.140).abs() < 1e-6);
        assert!((across(5, 0.012) + 0.200).abs() < 1e-6, "twelve ms more at the same pace: {}", across(5, 0.012));
        assert_eq!(across(0, 0.012), 0.0, "a hand at rest");
    }

    #[test]
    fn a_mouse_is_in_use_until_it_has_rested_for_a_while() {
        assert!(!moved([]).is_in_use(1_000_000, A_SECOND));
        let mut mouse = moved([(10_000, [0, 1])]);
        assert_eq!([10_000, 310_000, 310_001].map(|now| mouse.is_in_use(now, A_SECOND)), [true, true, false]);
        mouse.moves([1, 0], 900_000);
        assert!(mouse.is_in_use(900_000, A_SECOND), "from the first count of its next move");
    }

    #[test]
    fn a_hand_slows_from_its_last_quick_move_until_a_tenth_of_a_second_after() {
        let mut mouse = moved((1..=40).map(|ms| (ms * 1_000, [5, 0])));
        assert!(!mouse.slows(40_000, A_SECOND), "how far a count turns the view is not known yet");
        mouse.turns_by([-0.001, -0.001], 1);
        assert_eq!([40_000, 45_000].map(|now| mouse.slows(now, A_SECOND)), [false; 2], "286 degrees a second, then half as many");
        assert_eq!([49_000, 60_000, 139_000].map(|now| mouse.slows(now, A_SECOND)), [true; 3]);
        assert!(!mouse.slows(141_000, A_SECOND), "at rest");
        (1..=20).for_each(|ms| mouse.moves([0, 5], (200 + ms) * 1_000));
        assert!(!mouse.slows(220_000, A_SECOND), "up or down only");
        mouse.moves([1, 0], 300_000);
        assert!(mouse.slows(300_500, A_SECOND), "it starts again");
        (1..=10).for_each(|ms| mouse.moves([5, 0], (300 + ms) * 1_000));
        assert!(!mouse.slows(310_000, A_SECOND), "and goes");
    }

    #[test]
    fn a_hand_quickens_where_it_starts_or_turns_back_and_not_where_it_rests_shakes_or_aims() {
        const FAST: i32 = 10;
        let hand = |counts: &dyn Fn(i64) -> [i32; 2]| {
            let mut mouse = moved((1..=100).map(|ms| (ms * 1_000, counts(ms))).filter(|(_, counts)| *counts != [0; 2]));
            mouse.turns_by([-0.001, -0.001], 1);
            mouse
        };
        let seen = |mouse: &Mouse, ms: std::ops::RangeInclusive<i64>| -> Vec<Option<f64>> {
            ms.map(|ms| mouse.quickens(ms * 1_000, A_SECOND)).collect()
        };
        let none = |mouse: &Mouse, ms: std::ops::RangeInclusive<i64>| seen(mouse, ms).iter().all(Option::is_none);
        assert!(none(&moved((1..=100).map(|ms| (ms * 1_000, [FAST, 0]))), 1..=100), "how far a count turns the view is not known yet");
        assert!(none(&hand(&|_| [0, 0]), 1..=100), "at rest");
        assert!(none(&hand(&|ms| [if ms % 10 < 5 { 1 } else { -1 }, 1]), 1..=100), "a hand that shakes");
        assert!(none(&hand(&|_| [1, 0]), 1..=100), "57 degrees a second, a slow aim");
        assert!(none(&hand(&|_| [0, FAST]), 1..=100), "up or down only");
        let starts = hand(&|ms| [if ms > 50 { FAST } else { 0 }, 0]);
        assert!(none(&starts, 1..=50));
        assert_eq!(seen(&starts, 52..=58), [Some(-1.0); 7], "573 degrees a second, from rest, a hundredth of a second after");
        assert!(none(&starts, 75..=100), "it goes on at the same pace");
        let turns_back = hand(&|ms| [if ms > 50 { -FAST } else { FAST }, 0]);
        assert!(none(&turns_back, 30..=54), "it slows first");
        assert_eq!(seen(&turns_back, 56..=66), [Some(1.0); 11], "then goes the other way");
        for each in [125, 1_000, 8_000] {
            let from_rest = (1..=100_000 / each).map(|n| n * each).filter(|at| *at > 50_000);
            let mut seldom = moved(from_rest.map(|at| (at, [(each / 100) as i32, 0])));
            seldom.turns_by([0.001, 0.001], 1);
            assert_eq!(seldom.quickens(66_000, A_SECOND), Some(1.0), "a mouse that tells it every {each} us");
        }
    }

    #[test]
    fn a_hand_is_looked_for_as_far_as_it_goes_however_seldom_the_mouse_tells_it() {
        for each in [125, 500, 1_000, 2_000, 8_000] {
            for now in [48_000, 49_300, 51_700, 55_900] {
                let mut mouse = moved((1..=now / each).map(|n| (n * each, [each as i32, -each as i32])));
                mouse.turns_by([1e-6; 2], 1);
                let will_turn = |known: Known, now: i64| mouse.will_turn(1, shown(Some(0.030), 0.0), known, now, A_SECOND)[1];
                let (since, last) = ((now % each) as f64 * 1e-6, now - now % each);
                let ([across, up], [before, _]) = (will_turn(Known::AtItsLastWord, now), will_turn(Known::Now, now));
                assert!((across - since - 0.028 - SPARE).abs() < 1e-6, "{each} {now}: {across} and {since} since its last word");
                assert!((up + across).abs() < 1e-6);
                assert!((since + 0.028 - before - 3.8 * since).abs() < 1e-6, "{each} {now}: short by that much before: {before}");
                let still = last + 2 * each + STILL_AFTER_US + 1;
                assert_eq!(will_turn(Known::AtItsLastWord, still), will_turn(Known::Now, still), "a hand that has stopped");
            }
        }
        assert_eq!(moved([]).will_turn(1, shown(None, 0.0), Known::AtItsLastWord, 40_000, A_SECOND), [[0.0; 2]; 2]);
    }

    #[test]
    fn a_slow_mouse_is_followed_as_well_as_a_fast_one() {
        for each in [125, 500, 1_000, 2_000, 8_000] {
            for now in [30_000, 31_300, 33_700, 38_900] {
                let mouse = moved((0..=now / each).map(|n| (n * each, [1, -1])));
                let to_come = mouse.goes_on(now, now + 6_000, A_SECOND);
                let since = (now % each) as f64 / each as f64;
                let true_ones = 6_000.0 / each as f64 + since - 0.5;
                assert!((to_come[0] - true_ones).abs() < 0.2, "{each} {now}: {to_come:?} and {true_ones}");
                assert_eq!(to_come[1], -to_come[0]);
            }
        }
    }

    #[test]
    fn a_new_move_is_followed_from_its_start() {
        let mut mouse = moved((0..40).map(|ms| (ms * 1_000, [9, 0])));
        (0..4).for_each(|ms| mouse.moves([3, 0], 500_000 + ms * 1_000));
        assert!((mouse.goes_on(503_000, 508_000, A_SECOND)[0] - 13.5).abs() < 0.01);
        assert_eq!(moved([(0, [9, 0])]).goes_on(1_000, 5_000, A_SECOND), [0.0; 2], "one packet tells no pace");
    }

    #[test]
    fn what_the_hand_did_since_a_read_is_known_at_any_time() {
        let mut mouse = moved((1..=30).map(|ms| (ms * 1_000, [5, -1])));
        mouse.taken([150, -30], 1, 30_000, None);
        mouse.turns_by([-0.001, -0.001], 1);
        (31..=60).for_each(|ms| mouse.moves([5, -1], ms * 1_000));
        let since = |image: u32, at: i64| mouse.since(image, at, 60_000, A_SECOND).map(|since| since.radians.map(|n| (n * 1e5).round()));
        assert_eq!(since(1, 50_000), Some([-10_000.0, 2_000.0]));
        assert_eq!(since(1, 45_500), Some([-7_750.0, 1_550.0]), "between two packets");
        assert_eq!(since(1, 60_000), Some([-15_000.0, 3_000.0]));
        assert_eq!(since(1, 20_000), Some([0.0; 2]), "never before the read");
        let [to_come, _] = since(1, 66_000).unwrap();
        assert!((to_come + 18_000.0).abs() < 300.0, "six ms to come at the same pace: {to_come}");
        assert_eq!(since(1, 90_000), since(1, 72_000), "never more than twelve");
        assert_eq!(since(2, 50_000), None, "an image that read nothing");
        mouse.moves([90, 0], 400_000);
        let still = mouse.since(1, 300_000, 400_000, A_SECOND).unwrap().radians[0];
        assert!((still + 0.15).abs() < 1e-6, "a hand that stood still until then: {still}");
    }

    #[test]
    fn a_read_is_foreseen_by_the_reads_before_it() {
        let mut mouse = Mouse::NEW;
        for image in 1..=6 {
            mouse.taken([0, 0], image, 28_000 * i64::from(image), None);
        }
        assert_eq!(mouse.reads_at(None), Some(7 * 28_000));
        mouse.taken([0, 0], 7, 200_000, Some(195_000));
        assert_eq!(mouse.reads_at(Some(220_000)), Some(225_000));
        let after = |image: u32, now: i64| mouse.read_after(image, now, Some(220_000), A_SECOND);
        assert_eq!([after(8, 216_000), after(8, 224_000), after(8, 231_000)], [25_000, 25_000, 31_000]);
        assert_eq!(after(8, 205_000), 17_000, "as far as the mouse is foreseen");
        assert_eq!((after(7, 216_000), Mouse::NEW.read_after(7, 216_000, None, A_SECOND)), (32_000, 0));
    }

    #[test]
    fn a_mouse_that_does_not_turn_the_camera_foresees_nothing() {
        let mut mouse = moved([(1_000, [50, 0])]);
        assert_eq!(mouse.to_come(1, 2_000, None, A_SECOND), Turned::default(), "no camera read it yet");
        mouse.taken([50, 0], 1, 2_000, None);
        mouse.turns_by([1.0, 1.0], 1);
        mouse.moves([20, 0], 3_000);
        assert_eq!(mouse.to_come(2, 30_000, None, A_SECOND).counts, [20.0, 0.0]);
        mouse.lets_go();
        mouse.moves([40, 0], 4_000);
        assert_eq!(mouse.to_come(2, 30_000, None, A_SECOND), Turned::default(), "a menu has it");
        mouse.taken([0, 0], 3, 40_000, None);
        assert_eq!(mouse.to_come(4, 41_000, None, A_SECOND).counts, [0.0; 2], "what the menu had does not turn it later");
    }

    #[test]
    fn the_view_is_the_mouses_until_a_stick_turns_it() {
        let mut mouse = moved([(1_000, [50, 0])]);
        let turns = |mouse: &Mouse, now: i64| mouse.turns_the_view(now, A_SECOND);
        assert!(!turns(&mouse, 1_500), "no camera read it yet");
        mouse.taken([0, 0], 1, 2_000, None);
        assert!(!turns(&mouse, 2_500), "it lies there, as beside a pad");
        mouse.taken([50, 0], 2, 30_000, None);
        assert!(turns(&mouse, 30_500));
        mouse.taken([0, 0], 3, 58_000, None);
        assert!(turns(&mouse, 80_000), "a hand that stops keeps it");
        mouse.leaves_it_to_a_stick(85_000);
        mouse.taken([-1, 0], 4, 86_000, None);
        assert!(!turns(&mouse, 86_500), "a mouse the pad shakes");
        mouse.taken([0, 0], 5, 400_000, None);
        assert!(turns(&mouse, 400_500), "it moved since the stick came to rest");
        mouse.leaves_it_to_a_stick(401_000);
        mouse.taken([0, 0], 6, 700_000, None);
        assert!(!turns(&mouse, 700_500), "no one has turned it since");
        mouse.taken([-1, 0], 7, 728_000, None);
        assert!(turns(&mouse, 728_500));
        mouse.lets_go();
        assert!(!turns(&mouse, 729_000), "a menu has it");
        mouse.taken([0, 0], 8, 756_000, None);
        assert!(turns(&mouse, 756_500), "out of the menu it goes on");
    }

    #[test]
    fn a_mouse_the_title_reads_no_more_foresees_nothing() {
        let mut mouse = moved([(1_000, [30, 0])]);
        mouse.taken([30, 0], 1, 2_000, None);
        mouse.turns_by([-0.001, -0.001], 1);
        (0..50).for_each(|n| mouse.moves([10, 0], 2_500 + 1_000 * n));
        assert_eq!(mouse.to_come(2, 102_000, None, A_SECOND).counts, [500.0, 0.0], "a long image, read when it ends");
        assert!(mouse.turns_the_view(102_000, A_SECOND));
        assert_eq!(mouse.to_come(2, 302_000, None, A_SECOND), Turned::default(), "a scene the title plays");
        assert!(!mouse.turns_the_view(302_000, A_SECOND));
    }

    #[test]
    fn more_packets_than_are_kept_lose_no_count() {
        let mut mouse = moved((0..1_000).map(|n| (125 * n, [1, 0])));
        mouse.taken([1_000, 0], 1, 125_000, None);
        assert_eq!((mouse.packets.len(), mouse.moved), (PACKETS, [1_000, 0]));
        assert!((mouse.goes_on(124_875, 129_875, A_SECOND)[0] - 40.0).abs() < 1.0, "eight counts a ms");
    }
}

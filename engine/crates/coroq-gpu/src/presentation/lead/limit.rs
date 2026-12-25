// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use crate::diag::turns::Turns;
use crate::host::frame_time::{Early, recent};

const SWITCH: &str = "COROQ_TICK_PACE_LIMIT";
const HELD_OF_8: u32 = 6;
const READY_PART: i64 = 2;
const FIRST_MARGIN_US: i64 = 2_000;
const MARGINS_US: [i64; 2] = [1_500, 10_000];
const LATE_US: i64 = 20;
const MOST_LATE_US: i64 = 3_000;

pub(super) const MOST_WAIT: Duration = Duration::from_millis(100);

static SUMS: Mutex<[Sum; 2]> = Mutex::new([Sum::NONE; 2]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sum {
    images: i64,
    held: i64,
    early_us: i64,
    late: i64,
    late_us: i64,
    courses: i64,
    course_us: i64,
    waited: i64,
    waited_us: i64,
    margin_us: i64,
}

impl Sum {
    const NONE: Self = Self {
        images: 0,
        held: 0,
        early_us: 0,
        late: 0,
        late_us: 0,
        courses: 0,
        course_us: 0,
        waited: 0,
        waited_us: 0,
        margin_us: 0,
    };

    fn add(&mut self, turn: &Early) {
        self.images += 1;
        self.held += i64::from(turn.held);
        self.early_us += turn.early;
        self.late += i64::from(turn.early < 0);
        self.late_us += (-turn.early).max(0);
        self.courses += i64::from(turn.course_us.is_some());
        self.course_us += turn.course_us.unwrap_or(0);
    }

    fn said(&self) -> String {
        let ms = |us: i64, of: i64| us as f64 / 1e3 / of.max(1) as f64;
        format!(
            "{} of {} images waited for their turn, {:.1} ms from the start of the game tick to it, the card had done \
             with them {:.1} ms before, {} came late by {:.1} ms; {} ticks held back by {:.1} ms, to be {:.1} ms early",
            self.held,
            self.images,
            ms(self.course_us, self.courses),
            ms(self.early_us, self.images),
            self.late,
            ms(self.late_us, self.late),
            self.waited,
            ms(self.waited_us, self.waited),
            ms(self.margin_us, 1),
        )
    }
}

fn sums() -> MutexGuard<'static, [Sum; 2]> {
    SUMS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn asked_by(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("1") => Some(true),
        Some("0") => Some(false),
        _ => None,
    }
}

fn asked() -> Option<bool> {
    static ASKED: OnceLock<Option<bool>> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            "low latency: under a frame limit an image {} ({SWITCH}: 1 always, 0 never, else while the layer \
             generates frames)",
            match asked {
                Some(false) => "waits for its turn once drawn",
                Some(true) => "is started late enough to be done just before its turn",
                None => "is started late enough to be done just before its turn, while the layer generates frames",
            }
        );
        asked
    })
}

pub(crate) fn watched() -> bool {
    asked() != Some(false)
}

#[derive(Debug)]
pub(super) struct Limit {
    interval: i64,
    spare: i64,
    margin: i64,
    held: u8,
    seen: u8,
    on: bool,
}

impl Limit {
    pub(super) const fn new() -> Self {
        Self { interval: 0, spare: 0, margin: FIRST_MARGIN_US, held: 0, seen: 0, on: false }
    }

    pub(super) fn period_now(&mut self, may_hold: bool) -> Option<Duration> {
        static TURNS: Turns = Turns::of(SWITCH);
        if !watched() {
            return None;
        }
        let turns = recent::take_turns();
        self.on = may_hold && asked().unwrap_or_else(super::layer_generates) && TURNS.on();
        let sum = &mut sums()[usize::from(self.on)];
        turns.iter().for_each(|turn| sum.add(turn));
        let period = self.period(turns);
        sum.margin_us = self.margin;
        period.filter(|_| self.on)
    }

    pub(super) fn waited(&self, us: u64) {
        let sum = &mut sums()[usize::from(self.on)];
        sum.waited += 1;
        sum.waited_us += us as i64;
    }

    fn period(&mut self, turns: VecDeque<Early>) -> Option<Duration> {
        self.seen = self.seen << 1 | u8::from(!turns.is_empty());
        for turn in turns {
            self.held = self.held << 1 | u8::from(turn.held);
            let ready = turn.after_us.map_or(0, |after| (turn.interval_us / READY_PART - after).max(0));
            (self.interval, self.spare) = (turn.interval_us, turn.early + ready);
            if self.holds() {
                let late = turn.idle.min(-turn.early).clamp(0, MOST_LATE_US);
                self.margin = (self.margin + (late - LATE_US) / 4).clamp(MARGINS_US[0], MARGINS_US[1]);
            }
        }
        (self.holds() && self.seen.count_ones() >= HELD_OF_8).then(|| {
            let over = (self.spare - self.margin) * 3 / 20;
            Duration::from_micros((self.interval + over.min(self.interval / 16)).max(0).unsigned_abs())
        })
    }

    fn holds(&self) -> bool {
        self.held.count_ones() >= HELD_OF_8
    }
}

pub(super) fn line() {
    if !watched() {
        return;
    }
    let [off, on] = std::mem::replace(&mut *sums(), [Sum::NONE; 2]);
    for (sum, state) in [(on, "on"), (off, "off")] {
        if sum.images > 0 {
            tracing::info!("low latency under a frame limit, {SWITCH} {state}: {}", sum.said());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pace::left;
    use super::*;

    const KNOWN_AFTER: usize = 3;

    #[derive(Clone, Copy)]
    struct Chain {
        interval: f64,
        update: f64,
        lists: [(f64, f64); 4],
        render: f64,
        card: f64,
        generation: f64,
        send: f64,
        uneven: f64,
        hitch: Option<(usize, f64)>,
    }

    const GENERATED: Chain = Chain {
        interval: 33.333,
        update: 12.5,
        lists: [(2.0, 0.1), (5.0, 0.15), (13.0, 0.6), (16.0, 0.15)],
        render: 17.0,
        card: 24.4,
        generation: 2.5,
        send: 0.5,
        uneven: 0.05,
        hitch: None,
    };
    const NATIVE: Chain = Chain {
        interval: 16.667,
        update: 9.0,
        lists: [(1.0, 0.1), (2.0, 0.1), (3.0, 0.1), (11.0, 0.7)],
        render: 13.0,
        card: 11.0,
        generation: 0.3,
        send: 0.5,
        uneven: 0.1,
        hitch: None,
    };

    #[derive(Default, Debug)]
    struct Course {
        image_ms: f64,
        delay_ms: f64,
        longest_ms: f64,
        late: usize,
        wait_ms: f64,
    }

    fn part(uneven: f64, image: usize, of: usize) -> f64 {
        let mut x = ((image * 8 + of) as u32).wrapping_mul(0x9E37_79B1);
        x = (x ^ x >> 15).wrapping_mul(0x85EB_CA77);
        1.0 + uneven * (f64::from(x ^ x >> 13) / f64::from(u32::MAX) * 2.0 - 1.0)
    }

    fn course(chain: Chain, on: bool, images: std::ops::Range<usize>) -> Course {
        let mut limit = Limit::new();
        let mut known = Vec::new();
        let (mut began, mut rendered, mut passed, mut card, mut shown) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let (mut sum, mut first) = (Course::default(), 0.0);
        for image in 0..images.end {
            let [update, record, work] = [0, 1, 2].map(|of| part(chain.uneven, image, of));
            let hitch = chain.hitch.filter(|(at, _)| *at == image).map_or(0.0, |(_, ms)| ms);
            let taken = (began + chain.update * update + hitch).max(rendered);
            let (last, mut came, mut idle) = (passed, passed, 0.0);
            for (at, share) in chain.lists {
                came = (came + chain.send).max(taken + at * record);
                idle += (came - card).max(0.0);
                card = card.max(came) + share * chain.card * work;
            }
            let due = last + chain.interval;
            passed = due.max(came);
            let now = passed.max(card);
            let us = |ms: f64| (ms * 1e3) as i64;
            known.push(Early {
                interval_us: us(chain.interval),
                early: us(due - card.max(came)),
                idle: us(idle),
                held: came < due,
                after_us: Some(us(came - last)),
                course_us: None,
            });
            card = now + chain.generation;
            rendered = (taken + chain.render * record).max(last);
            let turns = image.checked_sub(KNOWN_AFTER).map(|image| known[image]).into_iter().collect();
            let since = Duration::from_secs_f64((taken - began).max(0.0) / 1e3);
            let wait = left(limit.period(turns).filter(|_| on), Some(since), MOST_WAIT).as_secs_f64() * 1e3;
            if image == images.start {
                first = shown;
            }
            if images.contains(&image) {
                sum.delay_ms += now - began;
                sum.longest_ms = sum.longest_ms.max(now - shown);
                sum.late += usize::from(now > passed + 1.0);
                sum.wait_ms += wait;
            }
            (shown, began) = (now, taken + wait);
        }
        let n = images.len() as f64;
        Course { image_ms: (shown - first) / n, delay_ms: sum.delay_ms / n, wait_ms: sum.wait_ms / n, ..sum }
    }

    fn both(chain: Chain, images: std::ops::Range<usize>) -> [Course; 2] {
        [false, true].map(|on| course(chain, on, images.clone()))
    }

    const TURN: Early =
        Early { interval_us: 33_333, early: 0, idle: 0, held: true, after_us: None, course_us: None };

    #[test]
    fn an_image_no_longer_waits_two_intervals_for_its_turn_and_none_is_lost() {
        let synced = Chain { interval: 27.8, card: 21.0, generation: 4.0, ..GENERATED };
        let slow = Chain { interval: 66.667, ..GENERATED };
        let chains = [(GENERATED, 50.0, 50.0), (slow, 50.0, 100.0), (synced, 46.0, 35.0), (NATIVE, 32.0, 18.0)];
        for (chain, most_ms, less_ms) in chains {
            for uneven in [0.0, chain.uneven, 0.1] {
                let [free, held] = both(Chain { uneven, ..chain }, 600..1_800);
                assert!(held.delay_ms < most_ms, "{uneven}: {free:?} {held:?}");
                assert!(held.delay_ms < free.delay_ms - less_ms, "{uneven}: {free:?} {held:?}");
                assert!((held.image_ms - chain.interval).abs() < 0.02, "{uneven}: {free:?} {held:?}");
                assert!(held.late < 24 && held.longest_ms < chain.interval + 3.0, "{uneven}: {free:?} {held:?}");
            }
        }
    }

    #[test]
    fn it_works_too_where_the_card_needs_nearly_the_whole_interval() {
        let nearly = [
            (Chain { card: 30.0, ..GENERATED }, 60.0),
            (Chain { interval: 27.8, card: 23.5, generation: 4.0, ..GENERATED }, 56.0),
            (Chain { card: 15.5, uneven: 0.05, ..NATIVE }, 36.0),
        ];
        for (chain, most_ms) in nearly {
            let [free, held] = both(chain, 600..1_800);
            assert!(held.delay_ms < most_ms && held.delay_ms < free.delay_ms - 13.0, "{free:?} {held:?}");
            assert!((held.image_ms - free.image_ms).abs() < 0.02, "{free:?} {held:?}");
            assert!(held.late <= free.late + 40, "{free:?} {held:?}");
        }
    }

    #[test]
    fn it_works_too_where_the_title_takes_long_to_send_its_lists() {
        let road = Chain { card: 29.0, send: 2.0, render: 20.0, ..GENERATED };
        for chain in [road, Chain { card: 30.2, send: 2.2, render: 22.0, uneven: 0.08, ..GENERATED }] {
            let [free, held] = both(chain, 90..150);
            assert!(free.delay_ms > 99.0 && held.delay_ms < 60.0, "{free:?} {held:?}");
            let [free, held] = both(chain, 600..1_800);
            assert!(held.delay_ms < 53.0, "{free:?} {held:?}");
            assert!((held.image_ms - free.image_ms).abs() < 0.02, "{free:?} {held:?}");
            assert!(held.late <= free.late + 40, "{free:?} {held:?}");
        }
    }

    #[test]
    fn the_time_it_takes_away_is_gone_in_three_seconds_and_no_tick_is_long() {
        let [_, start] = both(GENERATED, 0..90);
        let [_, after] = both(GENERATED, 90..150);
        assert!(after.delay_ms < 50.0, "{start:?} {after:?}");
        let mut limit = Limit { held: u8::MAX, seen: u8::MAX, ..Limit::new() };
        let turn = Early { early: 30_000, after_us: Some(500), ..TURN };
        assert_eq!(limit.period(VecDeque::from([turn])), Some(Duration::from_micros(33_333 + 33_333 / 16)));
    }

    #[test]
    fn it_does_nothing_where_the_limit_is_out_of_reach() {
        for chain in [Chain { interval: 22.0, ..GENERATED }, Chain { interval: 15.0, render: 18.0, ..NATIVE }] {
            let [free, held] = both(chain, 600..1_800);
            assert!((held.image_ms - free.image_ms).abs() < 0.05, "{free:?} {held:?}");
        }
        let mut limit = Limit::new();
        let late = Early { interval_us: 22_000, early: -4_000, held: false, after_us: Some(23_000), ..TURN };
        assert!((0..64).all(|_| limit.period(VecDeque::from([late])).is_none()));
        assert_eq!(limit.margin, FIRST_MARGIN_US);
    }

    #[test]
    fn a_long_update_costs_its_own_time_once() {
        const LONGER: f64 = 40.0;
        for chain in [GENERATED, NATIVE] {
            let chain = Chain { hitch: Some((700, LONGER)), ..chain };
            let [_, held] = both(chain, 690..760);
            assert!(held.longest_ms < chain.interval + LONGER, "{held:?}");
            let [_, after] = both(chain, 715..760);
            assert!(after.longest_ms < chain.interval + 3.0 && after.late < 6, "{after:?}");
        }
    }

    #[test]
    fn the_margin_grows_only_where_the_card_waited_for_the_lists() {
        let turn = |early, idle| Early { early, idle, ..TURN };
        let mut limit = Limit { held: u8::MAX, ..Limit::new() };
        limit.period(VecDeque::from([turn(-2_020, 9_000)]));
        assert_eq!(limit.margin, FIRST_MARGIN_US + 500);
        limit.period(VecDeque::from([turn(-2_020, 0)]));
        assert_eq!(limit.margin, FIRST_MARGIN_US + 495, "the card was late by itself");
        for _ in 0..400 {
            limit.period(VecDeque::from([turn(-90_000, 90_000)]));
        }
        assert_eq!(limit.margin, MARGINS_US[1]);
        for _ in 0..4_000 {
            limit.period(VecDeque::from([turn(9_000, 9_000)]));
        }
        assert_eq!(limit.margin, MARGINS_US[0]);
    }

    #[test]
    fn turns_that_stop_coming_or_come_every_other_tick_hold_nothing() {
        let turn = Early { early: 2_000, ..TURN };
        let mut limit = Limit::new();
        let mut period = |known: bool| limit.period(known.then_some(turn).into_iter().collect()).is_some();
        assert!((0..64).all(|tick| !period(tick % 2 == 0)));
        assert_eq!((0..8).filter(|_| period(true)).count(), 5);
        assert_eq!((0..8).filter(|_| period(false)).count(), 2);
    }

    #[test]
    fn it_follows_the_generated_frames_unless_told() {
        let values = [None, Some(""), Some("on"), Some(" 1 "), Some(" 0 ")];
        assert_eq!(values.map(asked_by), [None, None, None, Some(true), Some(false)]);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::host::frame_time::{Pace, recent};
use crate::presentation::reflex;

const WORKS: usize = 4;
const IDLE_US: i64 = 150;
const MOST_IDLE_US: i64 = 3_000;
const FIRST_SPARE_US: i64 = 2_000;
const SPARE_US: [i64; 2] = [-10_000, 20_000];
const SEEN_OF_8: u32 = 6;
const LEAST_WAIT: Duration = Duration::from_micros(200);
const MOST_WAIT: Duration = Duration::from_millis(50);

static TICKS: Mutex<(Law, Option<Instant>)> = Mutex::new((Law::new(), None));
static WAITED: AtomicU64 = AtomicU64::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);
static PACES: AtomicU64 = AtomicU64::new(0);
static WORK_US: AtomicI64 = AtomicI64::new(0);
static IDLE_SUM_US: AtomicI64 = AtomicI64::new(0);
static SPARE_SUM_US: AtomicI64 = AtomicI64::new(0);

#[derive(Debug)]
struct Law {
    works: VecDeque<i64>,
    spare: i64,
    wanted: i64,
    seen: u8,
    held: u8,
}

impl Law {
    const fn new() -> Self {
        Self { works: VecDeque::new(), spare: 0, wanted: FIRST_SPARE_US, seen: 0, held: 0 }
    }

    fn period(&mut self, paces: impl IntoIterator<Item = Pace>) -> Option<Duration> {
        let mut seen = false;
        for pace in paces {
            seen = true;
            if self.works.len() == WORKS {
                self.works.pop_front();
            }
            self.works.push_back(pace.work);
            self.spare = pace.spare;
            if self.held != 0 {
                let over = pace.idle.min(MOST_IDLE_US) - IDLE_US;
                self.wanted = (self.wanted + over / 4).clamp(SPARE_US[0], SPARE_US[1]);
            }
        }
        self.seen = self.seen << 1 | u8::from(seen);
        if self.seen.count_ones() < SEEN_OF_8 {
            return None;
        }
        let work = self.works.iter().sum::<i64>() / self.works.len() as i64;
        let us = work + (self.spare - self.wanted) * 3 / 20;
        Some(Duration::from_micros(us.max(0).unsigned_abs()))
    }

    fn wait(&mut self, paces: impl IntoIterator<Item = Pace>, since_last: Option<Duration>) -> Duration {
        let left = match (self.period(paces), since_last) {
            (Some(period), Some(since)) => period.saturating_sub(since).min(MOST_WAIT),
            _ => Duration::ZERO,
        };
        let wait = if left < LEAST_WAIT { Duration::ZERO } else { left };
        self.held = self.held << 1 | u8::from(!wait.is_zero());
        wait
    }
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_TICK_PACE").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!(
                "low latency: the engine's own wait before a game tick, which counts every list of an image and leaves \
                 the card with work (COROQ_TICK_PACE)"
            );
        }
        on
    })
}

pub(super) fn wait() {
    if !on() {
        return;
    }
    let paces = recent::take_paces();
    PACES.fetch_add(paces.len() as u64, Relaxed);
    for (sum, of) in [(&WORK_US, |p: &Pace| p.work), (&IDLE_SUM_US, |p: &Pace| p.idle), (&SPARE_SUM_US, |p: &Pace| p.spare)] as [(_, fn(&Pace) -> i64); 3] {
        sum.fetch_add(paces.iter().map(of).sum(), Relaxed);
    }
    let mut ticks = TICKS.lock().unwrap_or_else(PoisonError::into_inner);
    let (law, last) = &mut *ticks;
    if reflex::requested() == reflex::Mode::Off {
        (*law, *last) = (Law::new(), None);
        return;
    }
    let wait = law.wait(paces, last.map(|at| at.elapsed()));
    if !wait.is_zero() {
        let _zone = coroq_telemetry::zone!("low latency: the engine's wait before the game tick");
        let began = Instant::now();
        std::thread::sleep(wait);
        let us = began.elapsed().as_micros() as u64;
        crate::overlay::perf::tick_held(us);
        WAITED.fetch_add(1, Relaxed);
        WAITED_US.fetch_add(us, Relaxed);
    }
    *last = Some(Instant::now());
}

pub(super) fn line(ticks: u64) {
    if !on() {
        return;
    }
    let images = PACES.swap(0, Relaxed);
    let mean = |sum: &AtomicI64| sum.swap(0, Relaxed) as f64 / 1e3 / images.max(1) as f64;
    let (work, idle, spare) = (mean(&WORK_US), mean(&IDLE_SUM_US), mean(&SPARE_SUM_US));
    tracing::info!(
        "low latency, the engine's own wait: {} of {ticks} game ticks waited, {:.1} ms on average over all of them; over \
         {images} images the card worked {work:.1} ms, was without work {idle:.2} ms, and the list that came last was \
         there {spare:.1} ms before the card asked for it",
        WAITED.swap(0, Relaxed),
        WAITED_US.swap(0, Relaxed) as f64 / 1e3 / ticks.max(1) as f64,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATE: usize = 3;
    const AHEAD: usize = 2;

    #[derive(Clone, Copy)]
    struct Load {
        update: f64,
        lists: [(f64, f64); 4],
        render: f64,
        uneven: f64,
    }

    const LOAD: Load = Load { update: 8.0, lists: [(1.0, 0.1), (2.0, 0.1), (3.0, 0.1), (11.0, 0.7)], render: 13.0, uneven: 0.0 };

    #[derive(Default, Debug)]
    struct Course {
        image_ms: f64,
        latency_ms: f64,
        idle_ms: f64,
        wait_ms: f64,
    }

    fn course(load: Load, card: impl Fn(usize) -> f64, paced: bool, images: std::ops::Range<usize>) -> Course {
        let mut law = Law::new();
        let (mut ends, mut paces) = (vec![0.0f64], Vec::new());
        let (mut rendered, mut began) = (0.0f64, 0.0f64);
        let mut sum = Course::default();
        let mut first_end = 0.0;
        for image in 0..images.end {
            let swing = 1.0 + load.uneven * [0.0, 1.0, -0.6, 0.4, -1.0, 0.2][image % 6];
            let taken = (began + load.update * swing).max(rendered);
            rendered = taken + load.render * swing;
            let before = *ends.last().unwrap();
            let (mut end, mut spare, mut idle) = (before, f64::MAX, 0.0);
            for (at, share) in load.lists {
                let sent = taken + at * swing;
                spare = spare.min(end - sent);
                idle += (sent - end).max(0.0);
                end = end.max(sent) + share * card(image);
            }
            ends.push(end);
            paces.push(Pace { work: (card(image) * 1e3) as i64, idle: (idle * 1e3) as i64, spare: (spare * 1e3) as i64 });
            let soonest = taken.max(ends[(image + 2).saturating_sub(AHEAD + 1)]);
            let known = image.checked_sub(LATE).map(|k| paces[k]).filter(|_| paced);
            let wait = law.wait(known, Some(Duration::from_secs_f64((soonest - began).max(0.0) / 1e3))).as_secs_f64() * 1e3;
            if image == images.start {
                first_end = before;
            }
            if images.contains(&image) {
                sum.latency_ms += end - began;
                sum.idle_ms += idle;
                sum.wait_ms += wait;
            }
            began = soonest + wait;
        }
        let n = images.len() as f64;
        Course {
            image_ms: (ends.last().unwrap() - first_end) / n,
            latency_ms: sum.latency_ms / n,
            idle_ms: sum.idle_ms / n,
            wait_ms: sum.wait_ms / n,
        }
    }

    fn pace(work: i64, idle: i64, spare: i64) -> Pace {
        Pace { work, idle, spare }
    }

    #[test]
    fn a_tick_follows_the_last_by_the_card_s_time_and_a_part_of_what_is_spare() {
        let mut law = Law::new();
        for _ in 1..SEEN_OF_8 {
            assert_eq!(law.period([pace(20_000, 0, FIRST_SPARE_US)]), None);
        }
        assert_eq!(law.period([pace(20_000, 0, FIRST_SPARE_US)]), Some(Duration::from_millis(20)));
        assert_eq!(law.period([pace(20_000, 0, FIRST_SPARE_US + 10_000)]), Some(Duration::from_micros(21_500)));
        assert_eq!(law.period([pace(20_000, 0, FIRST_SPARE_US - 10_000)]), Some(Duration::from_micros(18_500)));
        assert_eq!(law.period([pace(24_000, 0, FIRST_SPARE_US)]), Some(Duration::from_millis(21)));
        assert_eq!(law.period([pace(1_000, 0, -900_000)]), Some(Duration::ZERO));
    }

    #[test]
    fn only_the_time_past_since_the_last_tick_is_taken_off() {
        let mut law = Law { seen: u8::MAX, ..Law::new() };
        let ms = Duration::from_millis;
        let even = || [pace(20_000, 0, FIRST_SPARE_US)];
        assert_eq!(law.wait(even(), Some(ms(15))), ms(5));
        assert_eq!(law.wait(even(), Some(ms(30))), Duration::ZERO);
        assert_eq!(law.wait(even(), None), Duration::ZERO);
        assert_eq!(law.wait([pace(900_000, 0, FIRST_SPARE_US)], Some(ms(1))), MOST_WAIT);
    }

    #[test]
    fn the_spare_it_wants_follows_the_card_s_idle_time_while_it_waits_and_no_further_than_a_hitch() {
        let mut law = Law { seen: u8::MAX, ..Law::new() };
        law.period([pace(20_000, 9_000, -9_000)]);
        assert_eq!(law.wanted, FIRST_SPARE_US, "it did not wait: the processor is late by itself");
        law.held = 1;
        law.period([pace(20_000, 900_000, -900_000)]);
        assert_eq!(law.wanted, FIRST_SPARE_US + (MOST_IDLE_US - IDLE_US) / 4);
        for _ in 0..1_000 {
            law.period([pace(20_000, 0, 0)]);
        }
        assert_eq!(law.wanted, SPARE_US[0]);
    }

    #[test]
    fn two_ticks_an_image_or_times_that_stop_coming_never_wait() {
        let mut law = Law::new();
        let since = Some(Duration::ZERO);
        for tick in 0..64 {
            let known = (tick % 2 == 0).then(|| pace(20_000, 0, 9_000));
            assert_eq!(law.wait(known, since), Duration::ZERO, "tick {tick}");
        }
        let waits = |law: &mut Law, known: bool| !law.wait(known.then(|| pace(20_000, 0, 9_000)), since).is_zero();
        assert_eq!((0..8).filter(|_| waits(&mut law, true)).count(), 5);
        assert_eq!((0..8).filter(|_| waits(&mut law, false)).count(), 2);
    }

    #[test]
    fn it_takes_the_queue_away_and_no_image() {
        for uneven in [0.0, 0.15, 0.3] {
            let load = Load { uneven, ..LOAD };
            let [free, paced] = [false, true].map(|paced| course(load, |_| 21.0, paced, 600..1_200));
            assert!(paced.image_ms < free.image_ms * 1.01, "{uneven}: {free:?} {paced:?}");
            assert!(paced.latency_ms < free.latency_ms - 20.0, "{uneven}: {free:?} {paced:?}");
        }
    }

    #[test]
    fn it_does_nothing_where_the_card_waits_for_the_processor() {
        let [free, paced] = [false, true].map(|paced| course(LOAD, |_| 9.0, paced, 600..1_200));
        assert_eq!((paced.wait_ms, paced.image_ms), (0.0, free.image_ms), "{free:?} {paced:?}");
    }

    #[test]
    fn a_scene_suddenly_lighter_costs_three_images_at_most() {
        let card = |image| if image < 600 { 26.0 } else { 16.0 };
        let before = course(LOAD, card, true, 400..600);
        let after = course(LOAD, card, true, 600..660);
        assert!(before.wait_ms > 10.0, "{before:?}");
        assert!(after.idle_ms * 60.0 < 3.0 * 26.0, "{after:?}");
    }
}

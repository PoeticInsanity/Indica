// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::camera;
use super::card::{self, Card};
use super::lately::Lately;
use super::limit::{self, Limit};
use super::update;
use crate::diag::turns::Turns;
use crate::host::frame_time::{Pace, clock_us, recent};
use crate::presentation::framegen::dlssfg;
use crate::presentation::low_latency::{self, By, InUse, OwnWait, Row};
use crate::presentation::middle_image;
use crate::presentation::reflex;

const IDLE_US: i64 = 150;
const MOST_IDLE_US: i64 = 3_000;
const LONGEST_ASKED_US: i64 = 2_000;
const FIRST_SPARE_US: i64 = 2_000;
const BACK: &str = "COROQ_TICK_PACE_BACK";
const ALONE: &str = "COROQ_TICK_PACE_ALONE";
const BACK_OVER_US: i64 = 2_000;
const BACK_UNDER_US: i64 = 1_500;
const HELD_LATELY: u32 = 8;
const HELD_OF_8: u32 = 4;
const SPARE_US: [i64; 2] = [-10_000, 20_000];
const SEEN_OF_8: u32 = 6;
const LEAST_WAIT: Duration = Duration::from_micros(200);
const MOST_WAIT: Duration = Duration::from_millis(50);
const LOOKS_AGAIN: Duration = Duration::from_millis(2);

static TICKS: LazyLock<Mutex<Ticks>> =
    LazyLock::new(|| Mutex::new(Ticks { law: Law::new(idle_us()), card: Card::new(), limit: Limit::new(), last: None, alone: false }));
static SUMS: Mutex<[Sum; 2]> = Mutex::new([Sum::NONE; 2]);
static CHOSEN_US: AtomicI64 = AtomicI64::new(0);
static AGAIN_US: AtomicI64 = AtomicI64::new(0);
static SOONER_US: AtomicI64 = AtomicI64::new(0);
static CAMERA_IN_TIME: AtomicBool = AtomicBool::new(false);

struct Ticks {
    law: Law,
    card: Card,
    limit: Limit,
    last: Option<Instant>,
    alone: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sum {
    ticks: u64,
    waited: u64,
    waited_us: u64,
    images: u64,
    paces: Pace,
    wanted: i64,
}

impl Sum {
    const NONE: Self =
        Self { ticks: 0, waited: 0, waited_us: 0, images: 0, paces: Pace { work: 0, idle: 0, spare: 0 }, wanted: 0 };

    fn add(&mut self, paces: impl IntoIterator<Item = Pace>) {
        for pace in paces {
            self.paces.work += pace.work;
            self.paces.idle += pace.idle;
            self.paces.spare += pace.spare;
            self.images += 1;
        }
    }

    fn and(mut self, other: Self) -> Self {
        let images = self.images + other.images;
        self.add([other.paces]);
        Self {
            ticks: self.ticks + other.ticks,
            waited: self.waited + other.waited,
            waited_us: self.waited_us + other.waited_us,
            wanted: if other.ticks > 0 { other.wanted } else { self.wanted },
            images,
            ..self
        }
    }

    fn mean_ms(&self, us: i64) -> f64 {
        us as f64 / 1e3 / self.images.max(1) as f64
    }

    fn said(&self) -> String {
        format!(
            "{} of {} game ticks waited, {:.2} ms on average over all of them, over {} images the card was without work \
             {:.3} ms, the list that came last was there {:.2} ms before, and it wants {:.1} ms",
            self.waited,
            self.ticks,
            self.waited_us as f64 / 1e3 / self.ticks.max(1) as f64,
            self.images,
            self.mean_ms(self.paces.idle),
            self.mean_ms(self.paces.spare),
            self.wanted as f64 / 1e3,
        )
    }
}

fn sums() -> MutexGuard<'static, [Sum; 2]> {
    SUMS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn idle_by(value: Option<&str>) -> i64 {
    value.and_then(|v| v.trim().parse().ok()).filter(|us| (0..=LONGEST_ASKED_US).contains(us)).unwrap_or(IDLE_US)
}

fn idle_us() -> i64 {
    static US: OnceLock<i64> = OnceLock::new();
    *US.get_or_init(|| idle_by(std::env::var("COROQ_TICK_PACE_IDLE_US").ok().as_deref()))
}

#[derive(Debug)]
pub(crate) struct Law {
    idle: i64,
    works: Lately,
    spare: i64,
    wanted: i64,
    comes_back: bool,
    takes_back: bool,
    other: Option<i64>,
    seen: u8,
    held: u128,
    by_the_card: bool,
}

impl Law {
    pub(crate) const fn new(idle: i64) -> Self {
        Self {
            idle,
            works: Lately::new(),
            spare: 0,
            wanted: FIRST_SPARE_US,
            comes_back: false,
            takes_back: false,
            other: None,
            seen: 0,
            held: 0,
            by_the_card: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn led_for_test() -> Self {
        Self { comes_back: true, takes_back: true, ..Self::new(IDLE_US) }
    }

    fn take_turn(&mut self, comes_back: bool) {
        if self.comes_back != comes_back {
            self.comes_back = comes_back;
            self.wanted = self.other.replace(self.wanted).unwrap_or(self.wanted);
        }
    }

    fn period(&mut self, paces: impl IntoIterator<Item = Pace>) -> Option<Duration> {
        let mut seen = false;
        for pace in paces {
            seen = true;
            self.works.add(pace.work);
            self.spare = pace.spare;
            let calm = self.held.trailing_zeros();
            if calm < HELD_LATELY && (pace.idle < MOST_IDLE_US || !self.comes_back || self.holds()) {
                let over = pace.idle.min(MOST_IDLE_US) - self.idle;
                self.wanted = (self.wanted + over / 4).clamp(SPARE_US[0], SPARE_US[1]);
            } else if self.comes_back && calm == u128::BITS {
                let back = if self.takes_back { self.spare - BACK_UNDER_US } else { self.spare.max(FIRST_SPARE_US) + BACK_OVER_US };
                self.wanted = self.wanted.min(back.max(SPARE_US[0]));
            }
        }
        self.seen = self.seen << 1 | u8::from(seen);
        if self.seen.count_ones() < SEEN_OF_8 {
            return None;
        }
        let work = self.works.mean()?;
        let us = work + (self.spare - self.wanted).min(2 * work) * 3 / 20;
        Some(Duration::from_micros(us.max(0).unsigned_abs()))
    }

    fn holds(&self) -> bool {
        (self.held as u8).count_ones() >= HELD_OF_8
    }

    pub(crate) fn wait(&mut self, paces: impl IntoIterator<Item = Pace>, since_last: Option<Duration>) -> Duration {
        let wait = left(self.period(paces), since_last, MOST_WAIT);
        self.held = self.held << 1 | u128::from(!wait.is_zero());
        wait
    }

    fn stand_by(&mut self, paces: impl IntoIterator<Item = Pace>) {
        self.held = 0;
        self.period(paces);
    }

    fn paced(
        &mut self, limited: Option<Duration>, by_the_card: bool, paces: impl IntoIterator<Item = Pace>, since_last: Option<Duration>,
    ) -> Duration {
        if std::mem::replace(&mut self.by_the_card, by_the_card) && !by_the_card {
            *self = Self { comes_back: self.comes_back, takes_back: self.takes_back, ..Self::new(self.idle) };
        }
        if limited.is_none() && !by_the_card {
            return self.wait(paces, since_last);
        }
        self.stand_by(paces);
        left(limited, since_last, limit::MOST_WAIT)
    }
}

pub(super) fn left(period: Option<Duration>, since_last: Option<Duration>, most: Duration) -> Duration {
    let left = match (period, since_last) {
        (Some(period), Some(since)) => period.saturating_sub(since).min(most),
        _ => Duration::ZERO,
    };
    if left < LEAST_WAIT { Duration::ZERO } else { left }
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let own = low_latency::own_wait();
        let on = own != OwnWait::Never;
        if on {
            tracing::info!(
                idle_us = idle_us(),
                "low latency: the engine's own wait before a game tick{}, which counts every list of an image and \
                 leaves the card with work (COROQ_TICK_PACE: 0 never, frames only while the layer generates frames, 1 \
                 also in place of the driver's sleep; COROQ_TICK_PACE_IDLE_US: the time without work it lets the card \
                 have in an image, {IDLE_US} if not said)",
                if own == OwnWait::Generating { ", while the layer generates frames" } else { "" }
            );
        }
        on
    })
}

pub(in crate::presentation) fn turn() -> bool {
    static TURNS: Turns = Turns::of("COROQ_TICK_PACE");
    TURNS.on()
}

fn back_by(value: Option<&str>, generating: bool) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => generating,
    }
}

fn comes_back() -> bool {
    static ASKED: OnceLock<Option<String>> = OnceLock::new();
    static TURNS: Turns = Turns::of(BACK);
    let asked = ASKED.get_or_init(|| std::env::var(BACK).ok());
    back_by(asked.as_deref(), super::images_added()) && TURNS.on_in_flight()
}

fn alone_by(value: Option<&str>) -> bool {
    value.is_none_or(|value| value.trim() != "0")
}

fn alone_since() -> Option<i64> {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(ALONE);
    let asked = *ASKED.get_or_init(|| {
        let on = alone_by(std::env::var(ALONE).ok().as_deref());
        if !on {
            tracing::info!("low latency: a game tick learns that the image in the middle is gone from the images drawn alone ({ALONE}=0)");
        }
        on
    });
    middle_image::alone_since().filter(|_| asked && TURNS.on())
}

fn led_by(the_title: bool, generates: bool, from_the_middle_too: impl FnOnce() -> bool) -> bool {
    the_title && (!generates || from_the_middle_too())
}

pub(super) fn wait() {
    if !on() {
        return;
    }
    let paces = recent::take_paces();
    let mut ticks = TICKS.lock().unwrap_or_else(PoisonError::into_inner);
    let Ticks { law, card, limit, last, alone } = &mut *ticks;
    if std::mem::replace(alone, reflex::resting()) != *alone {
        *law = Law::new(idle_us());
    }
    let limited = limit.period_now(low_latency::may_hold_a_tick());
    if limited.is_none() && !low_latency::own_at_work() {
        sums()[0].add(paces);
        (*law, *last) = (Law::new(idle_us()), None);
        card.follows_the_camera(0, 0);
        update::forgets();
        return;
    }
    let by_the_title = crate::host::middle::led_by_the_title() && !middle_image::turned_off();
    let led = led_by(by_the_title, super::layer_generates(), dlssfg::serves_the_middle);
    let by_the_card = card.takes_over(card::on(led));
    let most = match by_the_card && crate::host::middle::goes_to_the_next_camera() {
        true if crate::host::middle::foresees_the_next_camera() => camera::less_soon(card.sooner_for_the_camera()),
        true => camera::sooner_at_most(),
        false => 0,
    };
    card.follows_the_camera(most, AGAIN_US.load(Relaxed));
    if alone_since().is_some() {
        update::one_image_a_step();
    }
    law.take_turn(comes_back());
    law.takes_back = led && middle_image::running().is_some();
    let side = usize::from(law.comes_back);
    sums()[side].add(paces.iter().copied());
    let since = last.map(|at| at.elapsed());
    let own = law.paced(limited, by_the_card, paces, since);
    let wait = own.max(Some(update::asks(!by_the_card)).filter(|asked| *asked >= LEAST_WAIT).unwrap_or_default());
    let waited = holds([own, wait], by_the_card.then_some(card));
    let more = wait.min(Duration::from_micros(waited.unwrap_or(0))).saturating_sub(own);
    if let Some(us) = waited {
        crate::overlay::perf::tick_held(us);
        if limited.is_some() {
            limit.waited(us);
        }
    }
    update::held(waited.unwrap_or(0));
    *last = if by_the_card { Some(Instant::now()) } else { Instant::now().checked_sub(more) };
    let sum = &mut sums()[side];
    sum.ticks += 1;
    sum.waited += u64::from(waited.is_some());
    sum.waited_us += waited.unwrap_or(0);
    sum.wanted = if by_the_card { ticks.card.margin() } else { ticks.law.wanted };
}

fn holds([own, with_the_update]: [Duration; 2], mut card: Option<&mut Card>) -> Option<u64> {
    let began = Instant::now();
    let mut asked = || {
        let Some(card) = card.as_deref_mut() else { return Duration::ZERO };
        card.chose(CHOSEN_US.load(Relaxed));
        card.is_alone_since(alone_since());
        recent::take_drawn().into_iter().for_each(|image| card.drawn(image));
        let left = card.starts().map_or(0, |at| at - clock_us());
        Duration::from_micros(left.max(0).unsigned_abs())
    };
    let mut left = || {
        let held = began.elapsed();
        let least = if alone_since().is_some() { own } else { with_the_update };
        let left = least.saturating_sub(held).max(asked().min(MOST_WAIT.saturating_sub(held)));
        (left >= LEAST_WAIT).then_some(left)
    };
    let mut next = left()?;
    let _zone = coroq_telemetry::zone!("low latency: the engine's wait before the game tick");
    loop {
        std::thread::sleep(if next > 2 * LOOKS_AGAIN { LOOKS_AGAIN } else { next });
        match left() {
            Some(more) => next = more,
            None => return Some(began.elapsed().as_micros() as u64),
        }
    }
}

pub(in crate::presentation) fn began() {
    if on() && card::watched() {
        let mut ticks = TICKS.lock().unwrap_or_else(PoisonError::into_inner);
        ticks.card.chose(CHOSEN_US.load(Relaxed));
        ticks.card.is_alone_since(alone_since());
        recent::take_drawn().into_iter().for_each(|image| ticks.card.drawn(image));
        SOONER_US.store(ticks.card.sooner_for_the_camera(), Relaxed);
        ticks.card.begins(clock_us());
        CAMERA_IN_TIME.store(ticks.card.has_the_next_camera_in_time(), Relaxed);
        ticks.card.tells();
    }
}

pub(crate) fn chose_its_camera() {
    if on() && card::watched() {
        CHOSEN_US.store(clock_us(), Relaxed);
    }
}

pub(crate) fn placed_again(took: Duration) {
    let took = i64::try_from(took.as_micros()).unwrap_or(i64::MAX / 16);
    let before = AGAIN_US.load(Relaxed);
    AGAIN_US.store(if before == 0 { took } else { before + (took - before) / 8 }, Relaxed);
}

#[cfg(test)]
pub(crate) fn camera_comes_in_time_for_test() {
    CAMERA_IN_TIME.store(true, Relaxed);
}

pub(crate) fn has_the_next_camera_in_time() -> bool {
    CAMERA_IN_TIME.load(Relaxed)
}

pub(crate) fn sooner_for_the_camera() -> Duration {
    Duration::from_micros(SOONER_US.load(Relaxed).unsigned_abs())
}

pub(in crate::presentation) fn handed_over(stood: Duration) -> Duration {
    if on() && card::watched() {
        let mut ticks = TICKS.lock().unwrap_or_else(PoisonError::into_inner);
        ticks.card.taken(clock_us(), i64::try_from(stood.as_micros()).unwrap_or(i64::MAX / 2));
    }
    update::handed_over(stood)
}

pub(super) fn line(ticks: u64) {
    if !on() {
        return;
    }
    limit::line();
    update::line();
    card::line();
    let [before, back] = std::mem::replace(&mut *sums(), [Sum::NONE; 2]);
    let sum = before.and(back);
    let Sum { waited, waited_us, images, paces, wanted, .. } = sum;
    let [work, idle, spare] = [paces.work, paces.idle, paces.spare].map(|us| sum.mean_ms(us));
    if sum.ticks == 0 && low_latency::own_wait() == OwnWait::Generating {
        if let Some(maker @ InUse { by: By::Maker(Row::AntiLag | Row::Xell), .. }) = low_latency::in_use() {
            tracing::info!(
                "low latency, the maker's own wait ({}): over {images} images the card worked {work:.1} ms, was without work \
                 {idle:.2} ms, and the list that came last was there {spare:.1} ms before the card asked for it",
                maker.name(),
            );
        }
        return;
    }
    tracing::info!(
        "low latency, the engine's own wait: {waited} of {ticks} game ticks waited, {:.1} ms on average over all of them; over \
         {images} images the card worked {work:.1} ms, was without work {idle:.2} ms, and the list that came last was \
         there {spare:.1} ms before the card asked for it; it wants {:.1} ms",
        waited_us as f64 / 1e3 / ticks.max(1) as f64,
        wanted as f64 / 1e3,
    );
    if crate::diag::turns::taken(BACK) {
        tracing::info!("low latency, by turns, {BACK} on: {}; off: {}", back.said(), before.said());
    }
}

#[cfg(test)]
mod held;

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
        ahead: usize,
        kept: usize,
        again: fn(usize) -> f64,
        counted: bool,
    }

    const LOAD: Load = Load {
        update: 8.0,
        lists: [(1.0, 0.1), (2.0, 0.1), (3.0, 0.1), (11.0, 0.7)],
        render: 13.0,
        uneven: 0.0,
        ahead: AHEAD,
        kept: 0,
        again: |_| 0.0,
        counted: true,
    };
    const GENERATED: Load = Load {
        update: 12.5,
        lists: [(2.0, 0.1), (5.0, 0.15), (13.0, 0.6), (16.0, 0.15)],
        render: 17.0,
        uneven: 0.0,
        ahead: 3,
        kept: 0,
        again: |_| 0.0,
        counted: true,
    };
    const KEPT_MS: f64 = 30.48;

    #[derive(Default, Debug)]
    struct Course {
        image_ms: f64,
        longest_ms: f64,
        latency_ms: f64,
        idle_ms: f64,
        wait_ms: f64,
    }

    fn course(load: Load, card: impl Fn(usize) -> f64, idle: Option<i64>, images: std::ops::Range<usize>) -> Course {
        course_by(load, card, idle.map(Law::new), images)
    }

    fn course_by(load: Load, card: impl Fn(usize) -> f64, law: Option<Law>, images: std::ops::Range<usize>) -> Course {
        let waits = law.is_some();
        let mut law = law.unwrap_or(Law::new(IDLE_US));
        let (mut ends, mut paces) = (vec![0.0f64], Vec::new());
        let (mut rendered, mut began) = (0.0f64, 0.0f64);
        let mut sum = Course::default();
        let mut first_end = 0.0;
        let nothing = (0.0f64, 0.0f64, f64::MAX);
        let mut second = nothing;
        for image in 0..images.end {
            let swing = 1.0 + load.uneven * [0.0, 1.0, -0.6, 0.4, -1.0, 0.2][image % 6];
            let taken = (began + load.update * swing).max(rendered);
            rendered = taken + load.render * swing;
            let before = *ends.last().unwrap();
            let (mut end, mut spare, mut hole) = (before, f64::MAX, 0.0);
            for (at, share) in load.lists {
                let sent = taken + at * swing;
                spare = spare.min(end - sent);
                hole += (sent - end).max(0.0);
                end = end.max(sent) + share * card(image);
            }
            let shown = end;
            let (work, idle, least) = if load.counted { second } else { nothing };
            let of_the_step = [card(image) + work, hole + idle, spare.min(least)].map(|ms| (ms * 1e3) as i64);
            paces.push(pace(of_the_step[0], of_the_step[1], of_the_step[2]));
            let again = (load.again)(image);
            second = if again > 0.0 { (again, (rendered - end).max(0.0), end - rendered) } else { nothing };
            end += second.1 + again;
            hole += second.1;
            ends.push(end);
            let kept = if image < load.kept { KEPT_MS } else { 0.0 };
            let soonest = taken.max(ends[(image + 2).saturating_sub(load.ahead + 1)]).max(began + kept);
            let known = image.checked_sub(LATE).map(|k| paces[k]).filter(|_| waits);
            let wait = law.wait(known, Some(Duration::from_secs_f64((soonest - began).max(0.0) / 1e3))).as_secs_f64() * 1e3;
            if image == images.start {
                first_end = before;
            }
            if images.contains(&image) {
                sum.longest_ms = sum.longest_ms.max(end - before);
                sum.latency_ms += shown - began;
                sum.idle_ms += hole;
                sum.wait_ms += wait;
            }
            began = soonest + wait;
        }
        let n = images.len() as f64;
        Course {
            image_ms: (ends.last().unwrap() - first_end) / n,
            longest_ms: sum.longest_ms,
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
        let mut law = Law::new(IDLE_US);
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
        let mut law = Law { seen: u8::MAX, ..Law::new(IDLE_US) };
        let ms = Duration::from_millis;
        let even = || [pace(20_000, 0, FIRST_SPARE_US)];
        assert_eq!(law.wait(even(), Some(ms(15))), ms(5));
        assert_eq!(law.wait(even(), Some(ms(30))), Duration::ZERO);
        assert_eq!(law.wait(even(), None), Duration::ZERO);
        let mut law = Law { seen: u8::MAX, ..Law::new(IDLE_US) };
        assert_eq!(law.wait([pace(900_000, 0, FIRST_SPARE_US)], Some(ms(1))), MOST_WAIT);
    }

    #[test]
    fn a_law_that_stood_by_for_the_card_begins_again_once_it_takes_the_ticks_back() {
        let mut law = Law::led_for_test();
        for _ in 0..1_800 {
            assert_eq!(law.paced(None, true, [pace(25_000, 0, -9_000)], None), Duration::ZERO);
        }
        assert_eq!(law.wanted, SPARE_US[0], "what it would have wanted once nothing it asks for is done");
        law.paced(None, false, [], None);
        assert_eq!((law.wanted, law.seen, law.comes_back, law.takes_back), (FIRST_SPARE_US, 0, true, true));
        law.wanted = 1;
        law.paced(None, false, [], None);
        assert_eq!(law.wanted, 1, "once");
    }

    #[test]
    fn a_limit_that_lets_go_leaves_the_law_what_it_had_learnt() {
        let ms = Duration::from_millis;
        let even = || [pace(16_000, IDLE_US, 9_000)];
        let mut law = Law { wanted: 5_000, seen: u8::MAX, ..Law::new(IDLE_US) };
        assert_eq!(law.paced(None, false, even(), Some(ms(10))), Duration::from_micros(6_600));
        for _ in 0..10 {
            assert_eq!(law.paced(Some(ms(20)), false, even(), Some(ms(10))), ms(10), "the limit holds the tick");
        }
        assert_eq!(law.paced(None, false, even(), Some(ms(10))), Duration::from_micros(6_600));
    }

    #[test]
    fn a_heavier_image_counts_whole_where_it_comes_back_and_a_new_one_for_half_more_than_the_others() {
        let counts = |law: &mut Law, work: i64| law.period([pace(work, 0, FIRST_SPARE_US)]).unwrap().as_micros() as i64;
        for every in 1..=4 {
            let mut law = Law { seen: u8::MAX, ..Law::new(IDLE_US) };
            let work = |image: i64| if image % every == 0 { 60_000 } else { 15_000 };
            for image in 0..40 {
                let counted = counts(&mut law, work(image));
                let mean = (image - 3..=image).map(work).sum::<i64>() / 4;
                assert!(image < 8 || counted == mean, "one in {every}, image {image}: {counted} for {mean}");
            }
        }
        let mut law = Law { seen: u8::MAX, ..Law::new(IDLE_US) };
        for _ in 0..8 {
            counts(&mut law, 20_000);
        }
        assert_eq!(counts(&mut law, 900_000), 22_500);
        assert_eq!([20_000; 4].map(|work| counts(&mut law, work)), [22_500, 22_500, 22_500, 20_000]);
        for _ in 0..8 {
            counts(&mut law, 20_000);
        }
        assert_eq!([40_000; 5].map(|work| counts(&mut law, work)), [22_500, 25_000, 27_500, 30_000, 40_000], "a heavier scene");
    }

    #[test]
    fn the_spare_it_wants_follows_the_card_s_idle_time_while_it_waits_and_no_further_than_a_hitch() {
        let mut law = Law { seen: u8::MAX, ..Law::new(IDLE_US) };
        law.period([pace(20_000, 9_000, -9_000)]);
        assert_eq!(law.wanted, FIRST_SPARE_US, "it did not wait: the processor is late by itself");
        law.held = 1;
        law.period([pace(20_000, 900_000, -900_000)]);
        assert_eq!(law.wanted, FIRST_SPARE_US + (MOST_IDLE_US - IDLE_US) / 4);
        for (held, more) in [(0b111, 0), (0b1000_1101, (MOST_IDLE_US - IDLE_US) / 4)] {
            let mut law = Law { held, comes_back: true, ..Law::new(IDLE_US) };
            law.period([pace(20_000, 900_000, -900_000)]);
            assert_eq!(law.wanted, FIRST_SPARE_US + more, "where it comes back, half of the updates wait: {held:b}");
        }
        for (updates, wanted) in [(7, FIRST_SPARE_US + (900 - IDLE_US) / 4), (8, FIRST_SPARE_US)] {
            let mut law = Law { held: 1 << updates, ..Law::new(IDLE_US) };
            law.period([pace(20_000, 900, 0)]);
            assert_eq!(law.wanted, wanted, "the last wait was {updates} updates ago");
        }
        for _ in 0..1_000 {
            law.period([pace(20_000, 0, 0)]);
        }
        assert_eq!(law.wanted, SPARE_US[0]);
    }

    #[test]
    fn a_tick_is_told_that_no_image_follows_any_more_unless_refused() {
        assert_eq!([None, Some(""), Some("1"), Some("0"), Some(" 0 ")].map(alone_by), [true, true, true, false, false]);
    }

    #[test]
    fn a_lead_grown_out_of_reach_comes_back_to_what_is_spare_where_that_is_asked() {
        let asked = |value| [false, true].map(|generating| back_by(value, generating));
        assert_eq!([None, Some("on")].map(asked), [[false, true]; 2], "with generated frames");
        assert_eq!([Some("0"), Some(" 1 ")].map(asked), [[false; 2], [true; 2]]);
        let grown = |comes_back| Law { wanted: SPARE_US[1], comes_back, seen: u8::MAX, ..Law::new(IDLE_US) };
        for (spare, back) in [(-900_000, 4_000), (0, 4_000), (2_500, 4_500), (9_000, 11_000), (900_000, SPARE_US[1])] {
            let [mut as_before, mut law] = [false, true].map(grown);
            as_before.period([pace(16_000, 900, spare)]);
            law.period([pace(16_000, 900, spare)]);
            assert_eq!([as_before.wanted, law.wanted], [SPARE_US[1], back], "{spare}");
        }
        for updates in [0, 1, 7, 8, 63, 127] {
            let mut law = Law { held: 1 << updates, ..grown(true) };
            let wanted = [(); 2].map(|()| {
                law.wait([pace(16_000, 900, 0)], None);
                law.wanted
            });
            let then = if updates == 127 { 4_000 } else { SPARE_US[1] };
            assert_eq!(wanted, [SPARE_US[1], then], "a wait {updates} updates ago");
        }
        let mut law = Law { wanted: SPARE_US[0], ..grown(true) };
        law.period([pace(16_000, 0, 9_000)]);
        assert_eq!(law.wanted, SPARE_US[0], "it only comes down");
        for (spare, back) in [(-900_000, SPARE_US[0]), (0, -1_500), (900, -600), (9_000, 7_500)] {
            let mut law = Law { takes_back: true, ..grown(true) };
            law.period([pace(16_000, 900, spare)]);
            assert_eq!(law.wanted, back, "the wait itself takes it back: {spare}");
            assert_eq!(law.wait([pace(16_000, 900, spare)], Some(Duration::from_millis(16))).is_zero(), spare < 0, "{spare}");
        }
    }

    #[test]
    fn a_loading_and_a_driver_that_keeps_the_images_teach_no_lead_where_it_comes_back() {
        for (comes_back, lead) in [(true, FIRST_SPARE_US), (false, SPARE_US[1])] {
            let mut law = Law { comes_back, ..Law::new(IDLE_US) };
            for (updates, waited, image_us, seen) in [
                (63, 4, 33_300, pace(9_100, 24_840, -19_500)),
                (174, 10, 29_100, pace(22_200, 6_710, -2_300)),
                (165, 0, 30_480, pace(22_300, 8_170, -3_000)),
            ] {
                let every = if waited > 0 { updates / waited } else { updates + 1 };
                let waits = (1..=updates).filter(|update| {
                    let since = if update % every == 0 { 1_000 } else { image_us };
                    !law.wait([seen], Some(Duration::from_micros(since))).is_zero()
                });
                assert_eq!(waits.count(), waited);
                assert_eq!(law.wanted, lead, "{waited} waits in {updates} updates, {seen:?}");
            }
        }
    }

    #[test]
    fn only_a_pause_of_the_driver_s_sleep_gives_the_images_it_kept_back() {
        for wanted in [FIRST_SPARE_US, SPARE_US[1]] {
            let law = || Some(Law { wanted, comes_back: true, ..Law::new(IDLE_US) });
            let course = |kept| course_by(Load { kept, ..GENERATED }, |_| 22.3, law(), 600..1_200);
            let [stays, pauses] = [1_200, 132].map(course);
            assert!(stays.image_ms > 30.4 && stays.idle_ms > 8.0 && stays.wait_ms == 0.0, "{stays:?}");
            assert!(pauses.image_ms < 22.5 && pauses.idle_ms < 0.3 && pauses.wait_ms > 1.0, "{pauses:?}");
        }
    }

    #[test]
    fn a_lead_grown_while_loading_leaves_the_queue_to_itself_until_it_comes_back() {
        for uneven in [0.1, 0.2] {
            let load = Load { render: 15.9, uneven, ..LOAD };
            let grown = |comes_back| Some(Law { wanted: SPARE_US[1], comes_back, ..Law::new(IDLE_US) });
            let [free, stays, back] = [None, grown(false), grown(true)].map(|law| course_by(load, |_| 16.0, law, 120..1_200));
            assert_eq!((stays.wait_ms, stays.latency_ms), (0.0, free.latency_ms), "{uneven}: a thousand images without a wait");
            assert!(back.latency_ms < free.latency_ms - 10.0, "{uneven}: {free:?} {back:?}");
            assert!(back.image_ms < free.image_ms * 1.01, "{uneven}: {free:?} {back:?}");
        }
    }

    #[test]
    fn with_an_image_in_the_middle_a_lead_grown_while_loading_comes_back() {
        for uneven in [0.1, 0.2] {
            let load = Load { uneven, again: |_| 12.0, ..LOAD };
            let grown = |comes_back| Some(Law { wanted: SPARE_US[1], comes_back, ..Law::new(IDLE_US) });
            let [free, stays, back] = [None, grown(false), grown(true)].map(|law| course_by(load, |_| 15.0, law, 120..480));
            assert!(back.latency_ms < stays.latency_ms - 5.0, "{uneven}: {stays:?} {back:?}");
            assert!(back.latency_ms < free.latency_ms - 30.0, "{uneven}: {free:?} {back:?}");
            assert!(back.image_ms < free.image_ms * 1.01, "{uneven}: {free:?} {back:?}");
        }
    }

    #[test]
    fn each_side_of_the_turns_keeps_the_lead_it_wants() {
        let mut law = Law { wanted: SPARE_US[1], seen: u8::MAX, ..Law::new(IDLE_US) };
        let wanted = [true, false, true, true, false].map(|comes_back| {
            law.take_turn(comes_back);
            law.period([pace(16_000, 900, 1_000)]);
            law.wanted
        });
        assert_eq!(wanted, [4_000, SPARE_US[1], 4_000, 4_000, SPARE_US[1]]);
    }

    #[test]
    fn two_ticks_an_image_or_times_that_stop_coming_never_wait() {
        let mut law = Law::new(IDLE_US);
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
            let [free, paced] = [None, Some(IDLE_US)].map(|idle| course(load, |_| 21.0, idle, 600..1_200));
            assert!(paced.image_ms < free.image_ms * 1.01, "{uneven}: {free:?} {paced:?}");
            assert!(paced.latency_ms < free.latency_ms - 20.0, "{uneven}: {free:?} {paced:?}");
        }
    }

    #[test]
    fn with_generated_frames_it_takes_the_deeper_queue_away_too() {
        for uneven in [0.0, 0.05, 0.1] {
            let load = Load { uneven, ..GENERATED };
            let [free, paced] = [None, Some(IDLE_US)].map(|idle| course(load, |_| 24.4, idle, 600..1_200));
            assert!(paced.image_ms < free.image_ms * 1.01, "{uneven}: {free:?} {paced:?}");
            assert!(paced.latency_ms < free.latency_ms - 24.4, "{uneven}: {free:?} {paced:?}");
        }
    }

    #[test]
    fn with_an_image_in_the_middle_the_queue_goes_only_where_both_images_of_a_step_count() {
        let always: fn(usize) -> f64 = |_| 12.0;
        let three_in_four: fn(usize) -> f64 = |image| if image % 4 == 3 { 0.0 } else { 12.0 };
        let by_turns: fn(usize) -> f64 = |image| if image / 200 % 2 == 0 { 12.0 } else { 0.0 };
        for (what, again) in [("always", always), ("three in four", three_in_four), ("by turns", by_turns)] {
            for uneven in [0.0, 0.15, 0.3] {
                let run = |counted, idle| course(Load { uneven, again, counted, ..LOAD }, |_| 15.0, idle, 600..1_000);
                let [free, alone, both] = [run(true, None), run(false, Some(IDLE_US)), run(true, Some(IDLE_US))];
                assert!(both.latency_ms < alone.latency_ms - 15.0, "{what}, {uneven}: {alone:?} {both:?}");
                assert!(both.image_ms < free.image_ms * 1.015, "{what}, {uneven}: {free:?} {both:?}");
            }
        }
    }

    #[test]
    fn a_longer_hole_left_to_the_card_takes_more_of_the_delay_away() {
        for uneven in [0.15, 0.3] {
            let load = Load { uneven, ..LOAD };
            let [short, long] = [IDLE_US, 500].map(|idle| course(load, |_| 21.0, Some(idle), 600..1_200));
            assert!(long.latency_ms < short.latency_ms - 0.5, "{uneven}: {short:?} {long:?}");
            assert!(long.idle_ms > short.idle_ms && long.image_ms < short.image_ms * 1.03, "{uneven}: {short:?} {long:?}");
        }
    }

    #[test]
    fn the_hole_is_read_in_microseconds_and_the_longest_still_gives_time_back() {
        let read = [None, Some(""), Some(" 500 "), Some("0"), Some("2000"), Some("2001"), Some("-1"), Some("0.5")].map(idle_by);
        assert_eq!(read, [IDLE_US, IDLE_US, 500, 0, LONGEST_ASKED_US, IDLE_US, IDLE_US, IDLE_US]);
        for uneven in [0.0, 0.15, 0.3] {
            let load = Load { uneven, ..LOAD };
            let [free, held] = [None, Some(LONGEST_ASKED_US)].map(|idle| course(load, |_| 21.0, idle, 600..1_200));
            assert!(held.image_ms < free.image_ms + 2.5 && held.idle_ms < 2.5, "{uneven}: {free:?} {held:?}");
        }
    }

    fn waited_so_far() -> u64 {
        sums().iter().map(|sum| sum.waited).sum()
    }

    #[test]
    fn beside_generated_frames_the_titles_lists_lead_only_where_the_image_in_the_middle_has_its_own_too() {
        let led = |generates: bool, too: bool| led_by(true, generates, || too);
        assert_eq!([led(false, false), led(true, false), led(true, true)], [true, false, true]);
        assert!([false, true].into_iter().all(|generates| !led_by(false, generates, || true)));
    }

    #[test]
    fn the_update_waits_while_the_layer_generates_frames_and_no_longer() {
        use crate::presentation::framegen::dlssfg::generated_by_swap_chain as generate;
        use crate::presentation::{antilag, reflex, reflex::Mode};
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), "the_update_waits_while_the_layer_generates_frames_and_no_longer", false);
            return;
        }
        unsafe { std::env::set_var("COROQ_TICK_PACE", "frames") };
        let waited = || {
            let (before, began) = (waited_so_far(), Instant::now());
            for _ in 0..20 {
                recent::paced(pace(20_000, 0, 9_000));
                wait();
            }
            (waited_so_far() - before, began.elapsed())
        };
        for level in [Mode::On, Mode::Off, Mode::Boost] {
            low_latency::set_level(level);
            generate(0);
            assert_eq!(waited().0, 0, "{level:?}: no generated frame");
            assert!(!low_latency::own_held_on(), "{level:?}: nothing holds it on");
            generate(1);
            let (n, took) = waited();
            assert!((10..=15).contains(&n), "{level:?}: {n} waits in 20 updates");
            assert!(took >= Duration::from_millis(18) * n as u32, "{level:?}: {took:?} for {n} waits of about 20 ms");
            assert!(low_latency::own_held_on(), "{level:?}: the menu says that generated frames hold it on");
        }
        let makers: [(&str, fn(bool)); 2] = [("Anti-Lag 2", antilag::hold_for_test), ("XeLL", reflex::hold_through_xell_for_test)];
        for (maker, hold) in makers {
            hold(true);
            assert_eq!(waited().0, 0, "{maker} holds the update");
            assert!(!low_latency::own_held_on(), "{maker} works alone, the menu says nothing of ours");
            hold(false);
            assert!(waited().0 >= 10, "{maker} let it go");
        }
        generate(0);
        assert_eq!(waited().0, 0, "no generated frame any more");
        for level in [Mode::On, Mode::Off] {
            low_latency::set_level(level);
            crate::presentation::middle_image::drawn(12.0);
            assert!(waited().0 >= 10, "{level:?}: an image is drawn in the middle");
            std::thread::sleep(Duration::from_millis(1_100));
            assert_eq!(waited().0, 0, "{level:?}: none is any more");
        }
    }

    #[test]
    fn the_update_waits_beside_xe_low_latency_while_xess_generates_from_an_image_in_the_middle_too() {
        use crate::presentation::{middle_image, reflex, reflex::Mode};
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            let name = "the_update_waits_beside_xe_low_latency_while_xess_generates_from_an_image_in_the_middle_too";
            in_a_process_of_its_own(module_path!(), name, false);
            return;
        }
        unsafe { std::env::set_var("COROQ_TICK_PACE", "frames") };
        let waited = |drawn: bool| {
            let before = waited_so_far();
            for _ in 0..20 {
                if drawn {
                    middle_image::drawn(12.0);
                }
                recent::paced(pace(20_000, 0, 9_000));
                wait();
            }
            waited_so_far() - before
        };
        low_latency::set_level(Mode::On);
        reflex::hold_through_xell_for_test(true);
        assert_eq!(waited(true), 0, "an image XeSS does not generate from changes nothing");
        low_latency::XESS_SERVES_THE_MIDDLE_FOR_TEST.store(true, Relaxed);
        assert!(waited(true) >= 10, "Xe Low Latency does not count the image in the middle");
        std::thread::sleep(Duration::from_millis(1_100));
        assert_eq!(waited(false), 0, "without that image Xe Low Latency works alone");
    }

    #[test]
    fn told_so_xe_low_latency_holds_the_update_alone_beside_an_image_in_the_middle() {
        use crate::presentation::{middle_image, reflex, reflex::Mode};
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        if !is_the_child() {
            let name = "told_so_xe_low_latency_holds_the_update_alone_beside_an_image_in_the_middle";
            let said = [("COROQ_TICK_PACE", "frames"), ("COROQ_XEFG_MIDDLE_WAIT", "0")];
            in_a_process_with(module_path!(), name, false, &said);
            return;
        }
        low_latency::set_level(Mode::On);
        reflex::hold_through_xell_for_test(true);
        low_latency::XESS_SERVES_THE_MIDDLE_FOR_TEST.store(true, Relaxed);
        let before = waited_so_far();
        for _ in 0..20 {
            middle_image::drawn(12.0);
            recent::paced(pace(20_000, 0, 9_000));
            wait();
        }
        assert_eq!(waited_so_far() - before, 0);
    }

    #[test]
    fn a_frame_limit_holds_the_update_beside_xe_low_latency_only_with_an_image_in_the_middle_xess_generates_from() {
        use crate::host::frame_time::Early;
        use crate::presentation::{middle_image, reflex, reflex::Mode};
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            let name = "a_frame_limit_holds_the_update_beside_xe_low_latency_only_with_an_image_in_the_middle_xess_generates_from";
            in_a_process_of_its_own(module_path!(), name, false);
            return;
        }
        unsafe { std::env::set_var("COROQ_TICK_PACE", "frames") };
        unsafe { std::env::set_var("COROQ_TICK_PACE_LIMIT", "1") };
        let waits = || sums().iter().fold((0, 0), |(waits, us), sum| (waits + sum.waited, us + sum.waited_us));
        let waited = |drawn: bool| {
            let before = waits();
            for _ in 0..20 {
                if drawn {
                    middle_image::drawn(12.0);
                }
                recent::paced(pace(12_000, 8_000, -8_000));
                recent::turned(Early { interval_us: 20_000, early: 2_000, idle: 0, held: true, after_us: None, course_us: None });
                wait();
            }
            let after = waits();
            (after.0 - before.0, Duration::from_micros(after.1 - before.1))
        };
        low_latency::set_level(Mode::On);
        reflex::hold_through_xell_for_test(true);
        low_latency::XESS_SERVES_THE_MIDDLE_FOR_TEST.store(true, Relaxed);
        assert_eq!(waited(false).0, 0, "Xe Low Latency holds the limit alone");
        let (times, took) = waited(true);
        assert!((10..=20).contains(&times), "{times}");
        assert!(took <= Duration::from_millis(25) * times as u32, "about the 20 ms the limit asks for each: {took:?} for {times}");
    }

    fn apart_beside_a_sleep_that_comes_and_goes(name: &str, one_wait: &str) -> Option<[f64; 2]> {
        use crate::presentation::framegen::xefg::XELL_SLEEPS_MS_FOR_TEST;
        use crate::presentation::{lead, middle_image, reflex, reflex::Mode};
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        if !is_the_child() {
            let said = [("COROQ_TICK_PACE", "frames"), ("COROQ_XEFG_MIDDLE_ONE_WAIT", one_wait)];
            in_a_process_with(module_path!(), name, false, &said);
            return None;
        }
        low_latency::set_level(Mode::On);
        reflex::hold_through_xell_for_test(true);
        low_latency::XESS_SERVES_THE_MIDDLE_FOR_TEST.store(true, Relaxed);
        let (mut began, mut apart) = (Instant::now(), [Vec::new(), Vec::new()]);
        for tick in 0..90usize {
            middle_image::drawn(12.0);
            recent::paced(pace(30_000, 0, 9_000));
            XELL_SLEEPS_MS_FOR_TEST.store([1, 12][tick % 2], Relaxed);
            lead::at_tick();
            reflex::tick_begin();
            let last = std::mem::replace(&mut began, Instant::now());
            reflex::tick_end();
            if tick >= 30 {
                apart[tick % 2].push((began - last).as_secs_f64() * 1e3);
            }
        }
        let middle = |apart: &mut Vec<f64>| {
            apart.sort_by(f64::total_cmp);
            apart[apart.len() / 2]
        };
        let [short, long] = &mut apart;
        let both = [middle(short), middle(long)];
        println!("a tick after the one before, with 1 ms of sleep then with 12: {both:.1?} ms");
        Some(both)
    }

    #[test]
    fn beside_xe_low_latency_the_ticks_stay_as_far_apart_however_long_its_sleep_is() {
        let name = "beside_xe_low_latency_the_ticks_stay_as_far_apart_however_long_its_sleep_is";
        let Some([short, long]) = apart_beside_a_sleep_that_comes_and_goes(name, "1") else { return };
        assert!((long - short).abs() < 4.0, "{short:.1} and {long:.1} ms");
    }

    #[test]
    fn after_the_engine_s_own_wait_its_sleep_makes_one_tick_late_and_the_next_early() {
        let name = "after_the_engine_s_own_wait_its_sleep_makes_one_tick_late_and_the_next_early";
        let Some([short, long]) = apart_beside_a_sleep_that_comes_and_goes(name, "0") else { return };
        assert!(long - short > 12.0, "{short:.1} and {long:.1} ms");
    }

    #[test]
    fn a_tick_starts_later_by_what_the_update_stands_while_an_image_is_drawn_in_the_middle() {
        use crate::presentation::middle_image;
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            in_a_process_of_its_own(
                module_path!(),
                "a_tick_starts_later_by_what_the_update_stands_while_an_image_is_drawn_in_the_middle",
                false,
            );
            return;
        }
        unsafe { std::env::set_var("COROQ_TICK_PACE", "frames") };
        let ticks = |drawn: bool, count: usize| {
            let began = Instant::now();
            for _ in 0..count {
                if drawn {
                    middle_image::drawn(12.0);
                }
                wait();
                middle_image::update_waited(Duration::from_millis(9).saturating_sub(Duration::from_micros(update::held_us())));
            }
            began.elapsed()
        };
        ticks(false, 20);
        assert_eq!(update::asked_us(), 0, "nothing is drawn in the middle");
        let took = ticks(true, 30);
        assert!((5_000..=7_500).contains(&update::asked_us()), "{}", update::asked_us());
        assert!(took >= Duration::from_millis(60), "{took:?}");
        std::thread::sleep(Duration::from_millis(1_100));
        ticks(false, 6);
        assert_eq!(update::asked_us(), 0, "nothing is drawn any more");
    }

    #[test]
    fn a_frame_limit_holds_the_update_beside_the_driver_s_sleep_too_and_not_where_low_latency_is_off() {
        use crate::host::frame_time::Early;
        use crate::presentation::framegen::dlssfg::generated_by_swap_chain as generate;
        use crate::presentation::{antilag, reflex::Mode};
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            in_a_process_of_its_own(
                module_path!(),
                "a_frame_limit_holds_the_update_beside_the_driver_s_sleep_too_and_not_where_low_latency_is_off",
                false,
            );
            return;
        }
        unsafe { std::env::set_var("COROQ_TICK_PACE", "frames") };
        unsafe { std::env::set_var("COROQ_TICK_PACE_LIMIT", "1") };
        let waited = |held| {
            let before = waited_so_far();
            for _ in 0..20 {
                recent::paced(pace(12_000, 8_000, -8_000));
                let turn = Early { interval_us: 20_000, early: 2_000, idle: 0, held, after_us: None, course_us: None };
                recent::turned(turn);
                wait();
            }
            waited_so_far() - before
        };
        low_latency::set_level(Mode::On);
        generate(0);
        assert!(!low_latency::own_at_work(), "no wait of ours without a limit");
        assert!((10..=19).contains(&waited(true)));
        assert!(waited(false) <= 3, "the images come after their turn: the limit holds nothing");
        antilag::hold_for_test(true);
        assert_eq!(waited(true), 0, "the maker's own holds the update");
        antilag::hold_for_test(false);
        low_latency::set_level(Mode::Off);
        assert_eq!(waited(true), 0, "low latency is off");
        generate(1);
        assert!(waited(true) >= 10, "generated frames hold it on");
    }

    #[test]
    fn a_long_image_of_the_card_is_paid_once() {
        for (load, even) in [(LOAD, 21.0), (GENERATED, 24.4)] {
            for (long, images, more_ms) in [(60.0, 600..601, 0.5), (100.0, 600..601, 0.5), (300.0, 600..601, 0.5), (100.0, 600..602, 1.5)] {
                let card = |image| if images.contains(&image) { long } else { even };
                let [free, paced] = [None, Some(IDLE_US)].map(|idle| course(load, card, idle, 600..640));
                assert!(paced.image_ms < free.image_ms + more_ms, "{long} {images:?}: {free:?} {paced:?}");
                let after = course(load, card, Some(IDLE_US), 602..640);
                assert!(images.len() > 1 || after.longest_ms < 30.0, "{long} {images:?}: {after:?}");
            }
        }
    }

    #[test]
    fn a_heavier_image_in_every_two_to_four_adds_no_delay() {
        for (load, light, heavy, every, most_ms) in [
            (LOAD, 15.0, 30.0, 2, 38.0),
            (LOAD, 16.0, 32.0, 3, 38.0),
            (LOAD, 20.0, 40.0, 4, 42.0),
            (LOAD, 15.0, 60.0, 4, 52.0),
            (GENERATED, 17.0, 34.0, 2, 49.0),
            (GENERATED, 23.0, 46.0, 4, 53.0),
        ] {
            let card = |image| if image % every == 0 { heavy } else { light };
            let [free, paced] = [None, Some(IDLE_US)].map(|idle| course(load, card, idle, 600..1_200));
            assert!(paced.latency_ms < most_ms, "one in {every}, {light} and {heavy}: {free:?} {paced:?}");
            assert!(paced.image_ms < free.image_ms * 1.01, "one in {every}, {light} and {heavy}: {free:?} {paced:?}");
        }
    }

    #[test]
    fn it_does_nothing_where_the_card_waits_for_the_processor() {
        let [free, paced] = [None, Some(IDLE_US)].map(|idle| course(LOAD, |_| 9.0, idle, 600..1_200));
        assert_eq!((paced.wait_ms, paced.image_ms), (0.0, free.image_ms), "{free:?} {paced:?}");
    }

    #[test]
    fn a_scene_suddenly_lighter_costs_three_images_at_most() {
        let card = |image| if image < 600 { 26.0 } else { 16.0 };
        let before = course(LOAD, card, Some(IDLE_US), 400..600);
        let after = course(LOAD, card, Some(IDLE_US), 600..660);
        assert!(before.wait_ms > 10.0, "{before:?}");
        assert!(after.idle_ms * 60.0 < 3.0 * 26.0, "{after:?}");
    }
}

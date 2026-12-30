// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::presentation::framegen::{dlssfg, fsrswap, streamline, xefg};
use crate::presentation::reflex;

const KEPT: usize = 16;
const HALF: Duration = Duration::from_millis(500);
const STALE: Duration = Duration::from_secs(2);
const MOST: Duration = Duration::from_secs(1);
const LEAST_MS: f32 = 1.0;

fn on_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) fn on() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = on_by(std::env::var("COROQ_PANEL_LATENCY").ok().as_deref());
        tracing::info!(on, "overlay: the performance panel tells the latency, from the reading of the controls to the image's present (COROQ_PANEL_LATENCY, =0 it is not measured)");
        on
    });
    *ON
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Latency {
    pub ms: f32,
    pub estimated: bool,
}

impl Latency {
    fn behind(self, frame_ms: f32, generated_each: u32) -> Option<Latency> {
        let ms = self.ms + held_back_ms(frame_ms, generated_each)?;
        (ms.is_finite() && ms >= LEAST_MS).then_some(Latency { ms, estimated: self.estimated || generated_each > 0 })
    }
}

fn held_back_ms(frame_ms: f32, generated_each: u32) -> Option<f32> {
    if generated_each == 0 {
        return Some(0.0);
    }
    (frame_ms > 0.0).then_some(frame_ms * generated_each as f32 / (generated_each + 1) as f32)
}

struct Image {
    began: Instant,
    frame: Option<u64>,
    shown: Option<Duration>,
    planned: bool,
    drawn: Option<Drawn>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Drawn {
    pub frame: u64,
    pub took: Duration,
    pub looked_after: Option<Duration>,
    pub one_in_the_middle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SinceTheLook {
    pub ms: f64,
    pub one_in_the_middle: bool,
}

#[derive(Clone, Copy)]
struct Part {
    images: u32,
    took: Duration,
    planned: bool,
}

impl Part {
    const NONE: Part = Part { images: 0, took: Duration::ZERO, planned: false };

    fn and(self, other: Part) -> Part {
        Part { images: self.images + other.images, took: self.took + other.took, planned: self.planned || other.planned }
    }
}

struct Meter {
    images: VecDeque<Image>,
    since: Option<Instant>,
    parts: [Part; 2],
    mean: Option<(Latency, Instant)>,
}

impl Meter {
    const fn new() -> Meter {
        Meter { images: VecDeque::new(), since: None, parts: [Part::NONE; 2], mean: None }
    }

    fn image(&mut self, began: Instant) -> &mut Image {
        let at = self.images.iter().position(|image| image.began == began).unwrap_or_else(|| {
            if self.images.len() == KEPT {
                self.images.pop_front();
            }
            self.images.push_back(Image { began, frame: None, shown: None, planned: false, drawn: None });
            self.images.len() - 1
        });
        &mut self.images[at]
    }

    fn sent(&mut self, began: Instant, frame: u64) {
        self.image(began).frame = Some(frame);
    }

    fn shown(&mut self, began: Instant, at: Instant, planned: bool) {
        let image = self.image(began);
        image.shown = image.shown.max(Some(at.saturating_duration_since(began)));
        image.planned |= planned;
    }

    fn drawn(&mut self, drawn: Drawn) {
        if let Some(image) = self.images.iter_mut().find(|image| image.frame == Some(drawn.frame)) {
            image.drawn = Some(drawn);
        }
    }

    fn settle(&mut self, now: Instant) -> Vec<SinceTheLook> {
        let elapsed = now.saturating_duration_since(*self.since.get_or_insert(now));
        if elapsed >= STALE {
            (self.parts, self.since) = ([Part::NONE; 2], Some(now));
        }
        let ([_, this], mut since_the_look) = (&mut self.parts, Vec::new());
        self.images.retain(|image| {
            let Some((shown, drawn)) = image.shown.zip(image.drawn) else { return true };
            let took = shown.max(drawn.took);
            if took <= MOST {
                *this = this.and(Part { images: 1, took, planned: image.planned });
                let ms = drawn.looked_after.map(|after| 1e3 * took.saturating_sub(after).as_secs_f64());
                since_the_look.extend(ms.map(|ms| SinceTheLook { ms, one_in_the_middle: drawn.one_in_the_middle }));
            }
            false
        });
        if (HALF..STALE).contains(&elapsed) {
            let [before, this] = self.parts;
            let Part { images, took, planned } = before.and(this);
            if images > 0 {
                self.mean = Some((Latency { ms: (took / images).as_secs_f32() * 1000.0, estimated: planned }, now));
            }
            (self.parts, self.since) = ([this, Part::NONE], Some(now));
        }
        since_the_look
    }

    fn mean(&self, now: Instant) -> Option<Latency> {
        let (mean, at) = self.mean?;
        (now.saturating_duration_since(at) < STALE).then_some(mean)
    }
}

static METER: Mutex<Meter> = Mutex::new(Meter::new());

fn meter() -> MutexGuard<'static, Meter> {
    METER.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn tick() -> Option<Instant> {
    if on() { reflex::present_tick() } else { None }
}

pub(crate) fn sent(began: Instant, frame: u64) {
    if on() {
        meter().sent(began, frame);
    }
}

pub(crate) fn shown(began: Option<Instant>) {
    if let Some(began) = began {
        meter().shown(began, Instant::now(), false);
    }
}

pub(crate) fn title_shown() {
    shown(tick());
}

pub(crate) fn planned(began: Option<Instant>, at: Instant) {
    if let Some(began) = began {
        meter().shown(began, at, true);
    }
}

pub(crate) fn drawn(images: &[Drawn]) -> Vec<SinceTheLook> {
    if !on() {
        return Vec::new();
    }
    let mut meter = meter();
    images.iter().for_each(|image| meter.drawn(*image));
    meter.settle(Instant::now())
}

pub(crate) fn figure(frame_ms: f32) -> Option<Latency> {
    let mean = meter().mean(Instant::now())?;
    let by_another = streamline::live() || xefg::live() || fsrswap::taken();
    mean.behind(frame_ms, if by_another { dlssfg::generated_each() } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EACH: Duration = Duration::from_millis(20);

    fn ends_after(frame: u64, ms: u64) -> Drawn {
        Drawn { frame, took: Duration::from_millis(ms), ..Drawn::default() }
    }

    struct Game {
        meter: Meter,
        start: Instant,
    }

    impl Game {
        fn new() -> Game {
            Game { meter: Meter::new(), start: Instant::now() }
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        fn image(&mut self, frame: u64, shown_ms: u64, drawn_ms: u64) {
            let began = self.start + EACH * frame as u32;
            self.meter.sent(began, frame);
            self.meter.shown(began, began + Duration::from_millis(shown_ms), false);
            if let Some(ended) = frame.checked_sub(2) {
                self.meter.drawn(ends_after(ended, drawn_ms));
            }
            self.meter.settle(began + Duration::from_millis(shown_ms));
        }

        fn mean(&self, ms: u64) -> Option<f32> {
            self.meter.mean(self.at(ms)).map(|mean| mean.ms.round())
        }
    }

    #[test]
    fn it_is_the_later_of_the_card_s_end_and_the_picture_s_present() {
        let mut card_last = Game::new();
        (0..120).for_each(|frame| card_last.image(frame, 30, 41));
        assert_eq!(card_last.mean(2_500), Some(41.0));
        let mut present_last = Game::new();
        (0..120).for_each(|frame| present_last.image(frame, 52, 41));
        assert_eq!(present_last.mean(2_500), Some(52.0));
    }

    #[test]
    fn it_follows_the_last_second_and_no_more() {
        let mut game = Game::new();
        (0..100).for_each(|frame| game.image(frame, 10, 40));
        assert_eq!(game.mean(2_050), Some(40.0));
        (100..126).for_each(|frame| game.image(frame, 10, 60));
        let between = game.mean(2_550).unwrap();
        assert!((45.0..=55.0).contains(&between), "{between}");
        (126..180).for_each(|frame| game.image(frame, 10, 60));
        assert_eq!(game.mean(3_650), Some(60.0));
    }

    #[test]
    fn a_picture_shown_twice_counts_its_later_time() {
        let mut meter = Meter::new();
        let start = Instant::now();
        let after = |ms: u64| start + Duration::from_millis(ms);
        meter.settle(start);
        meter.shown(start, after(48), false);
        meter.shown(start, after(31), false);
        meter.sent(start, 7);
        meter.drawn(ends_after(7, 29));
        assert_eq!(meter.settle(after(600)), [], "nothing says when the title looked");
        assert_eq!(meter.mean(after(600)), Some(Latency { ms: 48.0, estimated: false }));
        assert!(meter.images.is_empty());
    }

    #[test]
    fn from_the_mouse_to_the_screen_counts_what_an_image_waits_behind_the_generated_ones() {
        let mut meter = Meter::new();
        let start = Instant::now();
        let after = |ms: u64| start + Duration::from_millis(ms);
        let looked = |frame, took_ms, one_in_the_middle| Drawn {
            looked_after: Some(Duration::from_millis(12)),
            one_in_the_middle,
            ..ends_after(frame, took_ms)
        };
        let mut told = Vec::new();
        for (n, one_in_the_middle, shown_ms, drawn_ms) in [(0, false, 48, 45), (1, true, 66, 57), (2, true, 40, 57)] {
            let began = after(100 * n);
            meter.sent(began, n);
            meter.drawn(looked(n, drawn_ms, one_in_the_middle));
            assert_eq!(meter.settle(began), [], "not shown yet");
            meter.shown(began, began + Duration::from_millis(shown_ms), false);
            told.extend(meter.settle(began + Duration::from_millis(80)));
        }
        let ms = |ms, one_in_the_middle| SinceTheLook { ms, one_in_the_middle };
        assert_eq!(told, [ms(36.0, false), ms(54.0, true), ms(45.0, true)], "9 ms behind the generated one; the card's end when it is last");
    }

    #[test]
    fn a_time_that_is_only_planned_makes_it_an_estimate_for_as_long_as_it_counts() {
        let (mut game, mut told) = (Game::new(), Vec::new());
        for frame in 0..200 {
            game.image(frame, 10, 40);
            let began = game.at(frame * 20);
            game.meter.shown(began, began + Duration::from_millis(45), frame < 60);
            if matches!(frame, 99 | 199) {
                told.push(game.meter.mean.map(|(mean, _)| (mean.ms.round(), mean.estimated)));
            }
        }
        assert_eq!(told, [Some((45.0, true)), Some((45.0, false))]);
    }

    #[test]
    fn an_image_the_card_was_not_timed_for_says_nothing() {
        let mut meter = Meter::new();
        let start = Instant::now();
        meter.settle(start);
        for frame in 0..40 {
            let began = start + EACH * frame;
            meter.sent(began, u64::from(frame));
            meter.shown(began, began + EACH, false);
            meter.settle(began + EACH);
        }
        assert_eq!(meter.mean(start + EACH * 41), None);
        assert_eq!(meter.images.len(), KEPT);
    }

    #[test]
    fn a_load_leaves_no_figure_of_several_seconds() {
        let mut game = Game::new();
        game.image(0, 30_000, 31_000);
        game.meter.drawn(ends_after(0, 31_000));
        (1_600..1_700).for_each(|frame| game.image(frame, 10, 40));
        assert_eq!(game.mean(34_100), Some(40.0));
    }

    #[test]
    fn a_figure_no_image_renews_goes_away() {
        let mut game = Game::new();
        (0..100).for_each(|frame| game.image(frame, 10, 40));
        assert_eq!((game.mean(3_000), game.mean(4_200)), (Some(40.0), None));
        (400..425).for_each(|frame| game.image(frame, 10, 25));
        assert_eq!(game.mean(8_450), None, "not half a second yet");
        (425..430).for_each(|frame| game.image(frame, 10, 25));
        assert_eq!(game.mean(8_600), Some(25.0), "nothing of before the pause");
    }

    const MEASURED: Latency = Latency { ms: 30.0, estimated: false };

    #[test]
    fn generated_pictures_of_another_swap_chain_hold_the_title_s_back() {
        let told = |frame_ms, each| MEASURED.behind(frame_ms, each).map(|told| (told.ms, told.estimated));
        assert_eq!(told(20.0, 0), Some((30.0, false)));
        assert_eq!([told(20.0, 1), told(24.0, 2), told(24.0, 3)], [40.0, 46.0, 48.0].map(|ms| Some((ms, true))));
        let planned = Latency { estimated: true, ..MEASURED };
        assert_eq!(planned.behind(20.0, 0), Some(planned));
    }

    #[test]
    fn nothing_is_told_rather_than_a_zero_or_a_guess() {
        for unknown in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(MEASURED.behind(unknown, 1), None, "{unknown}");
            assert_eq!(MEASURED.behind(unknown, 0), Some(MEASURED), "a time that is not needed");
        }
        for ms in [0.0, 0.6, f32::NAN] {
            assert_eq!(Latency { ms, ..MEASURED }.behind(20.0, 0), None, "{ms}");
        }
    }

    #[test]
    fn on_unless_zero() {
        assert!(on_by(None) && on_by(Some("1")) && !on_by(Some(" 0 ")));
    }

    #[test]
    fn an_image_costs_less_than_the_panel_may() {
        let mut meter = Meter::new();
        let start = Instant::now();
        const IMAGES: u32 = 20_000;
        for frame in 0..IMAGES {
            let began = start + EACH * frame;
            meter.sent(began, u64::from(frame));
            meter.shown(began, began + EACH, false);
            meter.drawn(ends_after(u64::from(frame.saturating_sub(4)), 20));
            meter.settle(began + EACH);
        }
        let each = start.elapsed() / IMAGES;
        println!("measuring an image: {each:?}");
        assert!(meter.mean.is_some() && each < Duration::from_micros(5), "{each:?}");
    }
}

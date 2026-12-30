// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::{asked, film, lock};
use crate::host::frame_time::counter;

const HALF: f32 = 0.5;
const LEAST: f32 = 0.25;
const MOST: f32 = 1.0;
const KEPT: usize = 8;
const LATELY: u32 = 5;

static CLOCK: Mutex<Clock> = Mutex::new(Clock::NEW);
static NOW: AtomicU32 = AtomicU32::new(0);
#[cfg(test)]
static PRESENTS_FOR_TEST: Mutex<Option<u64>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Tick {
    number: u32,
    seconds: f32,
    began: i64,
}

#[derive(Clone, Copy)]
struct Built {
    image: u64,
    number: u32,
}

struct Told {
    by_the_clock: u32,
    by_half: u32,
    two_begun: u32,
    ahead: f64,
}

struct Clock {
    ticks: VecDeque<Tick>,
    built: VecDeque<Built>,
    presents: Option<u32>,
    shown: Option<u32>,
    told: Told,
}

impl Told {
    const NONE: Told = Told { by_the_clock: 0, by_half: 0, two_begun: 0, ahead: 0.0 };
}

fn kept<T>(all: &mut VecDeque<T>, one: T) {
    if all.len() == KEPT {
        all.pop_front();
    }
    all.push_back(one);
}

impl Clock {
    const NEW: Clock = Clock { ticks: VecDeque::new(), built: VecDeque::new(), presents: None, shown: None, told: Told::NONE };

    fn now(&self) -> u32 {
        self.ticks.back().map_or(0, |tick| tick.number)
    }

    fn moves(&mut self, seconds: f32) {
        let number = self.now().wrapping_add(1).max(1);
        kept(&mut self.ticks, Tick { number, seconds, began: counter() });
    }

    fn built(&mut self, image: u64) {
        let number = self.now();
        kept(&mut self.built, Built { image, number });
    }

    fn presents(&mut self, image: u64) {
        let built = self.built.iter().rposition(|built| built.image == image);
        let one_move_each = |&n: &usize| n == 0 || self.built[n].number == self.built[n - 1].number.wrapping_add(1);
        self.presents = built.filter(one_move_each).map(|n| self.built[n].number);
    }

    fn step(&self, number: u32) -> Option<f32> {
        self.ticks.iter().find(|tick| tick.number == number).map(|tick| tick.seconds)
    }

    fn lately(&self, number: u32) -> Option<f64> {
        let steps = (0..LATELY).map_while(|before| self.step(number.wrapping_sub(before)));
        let (sum, many) = steps.fold((0.0, 0), |(sum, many), seconds| (sum + f64::from(seconds), many + 1));
        (many > 0).then(|| sum / f64::from(many))
    }

    fn longer_than_the_one_before(&self, number: u32) -> Option<f32> {
        let longer = self.step(number)? / self.step(number.wrapping_sub(1))?;
        (longer.is_finite() && longer > 0.0).then_some(longer)
    }

    fn next(&self) -> Option<u32> {
        self.shown.map(|shown| shown.wrapping_add(1))
    }

    fn half_way_to_the_next(&mut self) -> f32 {
        self.shown = self.presents.take();
        let next = self.next();
        let longer = next.and_then(|next| self.longer_than_the_one_before(next));
        let two_begun = next.is_some_and(|next| self.now() != next && self.step(next).is_some());
        let ahead = longer.map_or(HALF, |longer| (HALF * longer).clamp(LEAST, MOST));
        let told = &mut self.told;
        *(if longer.is_some() { &mut told.by_the_clock } else { &mut told.by_half }) += 1;
        told.two_begun += u32::from(two_begun);
        told.ahead += f64::from(ahead);
        ahead
    }
}

pub fn title_clock_moved(seconds: f32) {
    let mut clock = lock(&CLOCK);
    clock.moves(seconds);
    NOW.store(clock.now(), Relaxed);
}

pub(super) fn now_without_a_wait() -> u32 {
    NOW.load(Relaxed)
}

pub(crate) fn image_built(image: u64) {
    if asked() || film::wanted() {
        lock(&CLOCK).built(image);
    }
}

pub(crate) fn image_presented(image: u64) {
    if !asked() && !film::wanted() {
        return;
    }
    #[cfg(test)]
    let image = lock(&PRESENTS_FOR_TEST).take().unwrap_or(image);
    lock(&CLOCK).presents(image);
}

#[cfg(test)]
pub(crate) fn presents_for_test(image: u64) {
    *lock(&PRESENTS_FOR_TEST) = Some(image);
}

pub(super) fn now() -> u32 {
    lock(&CLOCK).now()
}

pub(in crate::host) fn presenting() -> Option<u32> {
    lock(&CLOCK).presents
}

pub(super) fn shown() -> Option<u32> {
    lock(&CLOCK).shown
}

pub(super) fn tick(number: u32) -> Option<(i64, f32)> {
    lock(&CLOCK).ticks.iter().find(|tick| tick.number == number).map(|tick| (tick.began, tick.seconds))
}

pub(super) fn a_step_lately(number: u32) -> Option<f64> {
    lock(&CLOCK).lately(number)
}

pub(super) fn next() -> Option<u32> {
    lock(&CLOCK).next()
}

pub(super) fn half_way_to_the_next() -> f32 {
    lock(&CLOCK).half_way_to_the_next()
}

pub(super) fn longer_than_the_step_before() -> f32 {
    let clock = lock(&CLOCK);
    clock.shown.and_then(|shown| clock.longer_than_the_one_before(shown)).unwrap_or(1.0)
}

pub(super) fn taken() -> String {
    let Told { by_the_clock, by_half, two_begun, ahead } = std::mem::replace(&mut lock(&CLOCK).told, Told::NONE);
    let mean = ahead / f64::from((by_the_clock + by_half).max(1));
    format!(
        "{mean:.2} of a step ahead on average, by the title's clock for {by_the_clock} images and by half for {by_half}, \
         {two_begun} of them shown after the title had begun the next image but one"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    fn ticked(steps: &[f32]) -> Clock {
        let mut clock = Clock::NEW;
        for (image, &seconds) in (1..).zip(steps) {
            clock.moves(seconds);
            clock.built(image);
        }
        clock
    }

    fn ahead(clock: &mut Clock, image: u64) -> f32 {
        clock.presents(image);
        clock.half_way_to_the_next()
    }

    #[test]
    fn the_middle_is_half_of_the_step_to_come() {
        let longer = [([0.016, 0.016], 0.5), ([0.016, 0.024], 0.75), ([0.016, 0.066], 1.0)];
        let shorter = [([0.02, 0.015], 0.375), ([0.066, 0.016], 0.25)];
        for (steps, by) in longer.into_iter().chain(shorter) {
            assert_eq!(ahead(&mut ticked(&steps), 1), by, "{steps:?}");
        }
    }

    #[test]
    fn a_step_is_as_long_as_the_last_five() {
        let clock = ticked(&[0.5, 0.030, 0.040, 0.030, 0.040, 0.035]);
        assert!((clock.lately(6).unwrap() - 0.035).abs() < 1e-6);
        assert!((clock.lately(1).unwrap() - 0.5).abs() < 1e-6, "one alone");
        assert_eq!(clock.lately(7), None, "one the title has not begun");
    }

    #[test]
    fn it_is_the_step_after_the_image_shown_however_many_the_title_has_begun() {
        let steps = [0.016, 0.024, 0.012, 0.036, 0.009];
        for begun in 2..=steps.len() {
            let mut clock = ticked(&steps[..begun]);
            assert_eq!(ahead(&mut clock, 1), 0.75, "{begun} begun");
            assert_eq!((clock.next(), clock.told.two_begun), (Some(2), u32::from(begun > 2)));
            assert_eq!(ahead(&mut clock, 2), if begun > 2 { 0.25 } else { HALF }, "{begun} begun");
        }
    }

    #[test]
    fn an_image_no_one_followed_goes_on_by_half() {
        let mut clock = ticked(&[0.016, 0.024]);
        assert_eq!((ahead(&mut clock, 9), clock.next()), (HALF, None));
        assert_eq!((clock.half_way_to_the_next(), clock.next()), (HALF, None));
        assert_eq!((clock.told.by_the_clock, clock.told.by_half), (0, 2));
        for steps in [[0.016, 0.0], [0.0, 0.016], [0.016, f32::NAN]] {
            assert_eq!(ahead(&mut ticked(&steps), 1), HALF, "{steps:?}");
        }
    }

    #[test]
    fn a_clock_that_moves_twice_or_not_at_all_for_an_image_says_nothing() {
        let mut twice = ticked(&[0.016]);
        twice.moves(0.004);
        twice.moves(0.012);
        twice.built(2);
        twice.moves(0.016);
        assert_eq!(ahead(&mut twice, 2), HALF);
        let mut never = ticked(&[0.016]);
        never.built(2);
        never.moves(0.032);
        assert_eq!(ahead(&mut never, 2), HALF);
    }

    #[test]
    fn a_step_is_told_against_the_one_before_it() {
        let mut clock = ticked(&[0.016, 0.024, 0.012, 0.012]);
        clock.shown = Some(2);
        assert_eq!(clock.longer_than_the_one_before(2), Some(1.5));
        assert_eq!(clock.longer_than_the_one_before(3), Some(0.5));
        assert_eq!(clock.longer_than_the_one_before(1), None);
        clock.ticks.clear();
        assert_eq!(clock.longer_than_the_one_before(2), None);
    }

    #[test]
    fn each_move_of_the_clock_has_a_number_of_its_own_and_the_last_ones_are_kept() {
        let mut clock = ticked(&[0.016; 3 * KEPT]);
        assert_eq!((clock.now(), clock.ticks.len(), clock.built.len()), (3 * KEPT as u32, KEPT, KEPT));
        assert_eq!(ahead(&mut clock, 1), HALF);
        clock.ticks.back_mut().unwrap().number = u32::MAX;
        clock.moves(0.016);
        assert_eq!(clock.now(), 1);
    }

    #[test]
    fn the_present_asks_for_the_step_after_its_own_image() {
        use crate::presentation::reflex::{
            frame_built, frame_posted, present_finish, present_prepare, submit_begin, tick_begin, tick_end,
        };
        const NAME: &str = "the_present_asks_for_the_step_after_its_own_image";
        if !is_the_child() {
            return in_a_process_with(module_path!(), NAME, false, &[("COROQ_MIDDLE_IMAGE", "1"), ("COROQ_HOST_DEVICE", "0")]);
        }
        let ticks = |seconds: f32| {
            tick_begin();
            title_clock_moved(seconds);
            let number = now();
            frame_built();
            tick_end();
            frame_posted(0);
            number
        };
        let steps = [0.016, 0.024, 0.012, 0.036, 0.018];
        let numbers = steps.map(|seconds| {
            let number = ticks(seconds);
            if number < 3 {
                return number;
            }
            submit_begin();
            let frame = present_prepare();
            let ahead = half_way_to_the_next();
            let shown = number as usize - 3;
            assert_eq!(ahead, (HALF * steps[shown + 1] / steps[shown]).clamp(LEAST, MOST), "image {shown}");
            assert_eq!(next(), Some(shown as u32 + 2));
            present_finish(frame);
            number
        });
        assert_eq!(numbers, [1, 2, 3, 4, 5]);
        let told = taken();
        let counted = "by the title's clock for 3 images and by half for 0, 3 of them shown after the title had begun";
        assert!(told.contains(counted), "{told}");
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{for_test, lock, on_the_software_card};

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_TRIAL_BATCHES";
const BEFORE_THE_FIRST: Duration = Duration::from_secs(20);
const LOOKED_AT: Duration = Duration::from_secs(10);
const PART_BY_PART_UP_TO: u32 = 10;

static STEPS: Mutex<Option<Steps>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Care {
    Usual,
    Whole,
    PartByPart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Now {
    Looks(Option<Instant>),
    Draws(u32),
    Over,
}

struct Steps {
    images: Vec<u32>,
    step: usize,
    now: Now,
    waits: [Duration; 2],
}

impl Steps {
    fn of(value: Option<&str>, waits: [Duration; 2]) -> Steps {
        let number = |one: &str| one.trim().parse().ok().filter(|&images: &u32| images > 0);
        let images: Vec<u32> = value.unwrap_or_default().split(',').filter_map(number).collect();
        let now = if images.is_empty() { Now::Over } else { Now::Looks(None) };
        Steps { images, step: 0, now, waits }
    }

    fn asked() -> Steps {
        let waits = if for_test("steps") || for_test("steps stopped") { [Duration::ZERO; 2] } else { [BEFORE_THE_FIRST, LOOKED_AT] };
        let steps = Steps::of(std::env::var(SWITCH).ok().as_deref(), waits);
        if steps.now != Now::Over {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle, a few at a time: {:?} of them, the first {} s after a measured flight begins, {} s without \
                 any after each step; up to {PART_BY_PART_UP_TO} in a step, each part of one waits for the one before; what the card \
                 has not finished after {} ms ends the program ({SWITCH})",
                steps.images,
                waits[0].as_secs(),
                waits[1].as_secs(),
                most().as_millis()
            );
        }
        steps
    }

    fn next(&mut self, in_flight: bool, now: Instant) -> Option<Care> {
        if self.now == Now::Over {
            return Some(Care::Usual);
        }
        if !in_flight {
            return None;
        }
        if let Now::Looks(since) = &mut self.now {
            if now.saturating_duration_since(*since.get_or_insert(now)) < self.waits[self.step.min(1)] {
                return None;
            }
            self.now = if self.step < self.images.len() { Now::Draws(0) } else { Now::Over };
        }
        Some(match self.images.get(self.step) {
            None => Care::Usual,
            Some(&images) if images <= PART_BY_PART_UP_TO => Care::PartByPart,
            Some(_) => Care::Whole,
        })
    }

    fn drawn(&mut self, now: Instant) -> bool {
        let Now::Draws(drawn) = &mut self.now else { return false };
        *drawn += 1;
        let ends = *drawn >= self.images[self.step];
        if ends {
            self.step += 1;
            self.now = Now::Looks(Some(now));
        }
        ends
    }
}

fn with<T>(of: impl FnOnce(&mut Steps) -> T) -> T {
    of(lock(&STEPS).get_or_insert_with(Steps::asked))
}

pub(super) fn next() -> Option<Care> {
    with(|steps| {
        let (before, care) = (steps.now, steps.next(crate::overlay::bench::flight_second().is_some(), Instant::now()));
        if before != Now::Over && matches!(before, Now::Looks(_)) && care.is_some() {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle, a few at a time: {} ({SWITCH})",
                match steps.images.get(steps.step) {
                    Some(images) => format!("step {} of {}, {images} of them", steps.step + 1, steps.images.len()),
                    None => "every step went well, the others follow".to_owned(),
                }
            );
        }
        care
    })
}

pub(super) fn drawn() -> bool {
    with(|steps| {
        let ends = steps.drawn(Instant::now());
        if ends {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle, a few at a time: step {} of {} drawn, the card is looked at for {} s ({SWITCH})",
                steps.step,
                steps.images.len(),
                steps.waits[1].as_secs()
            );
        }
        ends
    })
}

pub(super) fn most() -> Duration {
    if on_the_software_card() { Duration::from_secs(120) } else { Duration::from_millis(500) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    const WAITS: [Duration; 2] = [BEFORE_THE_FIRST, LOOKED_AT];

    #[test]
    fn without_steps_every_image_is_drawn() {
        for value in [None, Some(""), Some("0"), Some("no")] {
            let mut steps = Steps::of(value, WAITS);
            assert_eq!(steps.next(false, Instant::now()), Some(Care::Usual));
            assert!(!steps.drawn(Instant::now()));
        }
    }

    #[test]
    fn what_the_rule_of_the_title_s_steps_is_asked_starts_no_trial() {
        const NAME: &str = "what_the_rule_of_the_title_s_steps_is_asked_starts_no_trial";
        const ASKED: &str = "COROQ_TEST_BATCHES";
        const OF_THE_RULE: &str = "COROQ_MIDDLE_IMAGE_STEPS";
        if !is_the_child() {
            in_a_process_with(module_path!(), NAME, false, &[(OF_THE_RULE, "1"), (ASKED, "")]);
            return in_a_process_with(module_path!(), NAME, false, &[(OF_THE_RULE, "strict"), (SWITCH, "1,10"), (ASKED, "1,10")]);
        }
        let batches = std::env::var(ASKED).expect("what the test asks for");
        assert_eq!(Steps::asked().images, Steps::of(Some(&batches), WAITS).images);
    }

    #[test]
    fn a_step_is_drawn_and_then_looked_at_before_the_next() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut steps = Steps::of(Some("1, 2,40"), WAITS);
        assert_eq!([0, 90_000].map(|ms| steps.next(false, at(ms))), [None; 2], "no flight");
        assert_eq!([100_000, 119_999].map(|ms| steps.next(true, at(ms))), [None; 2]);
        assert_eq!([120_000, 120_020].map(|ms| steps.next(true, at(ms))), [Some(Care::PartByPart); 2], "the first was refused");
        assert!(steps.drawn(at(120_040)));
        assert!(!steps.drawn(at(120_050)), "none was asked for");
        assert_eq!(steps.next(true, at(130_039)), None);
        assert_eq!(steps.next(true, at(130_040)), Some(Care::PartByPart));
        assert!(!steps.drawn(at(130_060)));
        assert_eq!(steps.next(false, at(130_070)), None, "between two flights");
        assert_eq!(steps.next(true, at(150_000)), Some(Care::PartByPart));
        assert!(steps.drawn(at(150_020)));
        assert_eq!(steps.next(true, at(160_019)), None);
        for image in 0..40 {
            assert_eq!(steps.next(true, at(160_020 + image)), Some(Care::Whole));
            assert_eq!(steps.drawn(at(160_020 + image)), image == 39);
        }
        assert_eq!(steps.next(true, at(170_058)), None);
        assert_eq!(steps.next(true, at(170_059)), Some(Care::Usual));
        assert_eq!(steps.next(false, at(170_060)), Some(Care::Usual), "for good");
    }
}

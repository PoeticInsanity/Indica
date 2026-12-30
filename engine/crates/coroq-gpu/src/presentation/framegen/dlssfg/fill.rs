// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::Duration;

const LOOKS: &str = "COROQ_FG_DYNAMIC_LOOKS";
const FEWER: &str = "COROQ_MIDDLE_IMAGE_FEWER_GENERATED";
const HOLD: u32 = 30;
const OVER: f64 = 1.05;
const HELD: f64 = 0.985;
const FIRST_LOOK: u32 = 60;
const LAST_LOOK: u32 = 3840;
const SETTLED: u32 = 300;

#[derive(Clone, Copy, Debug)]
pub(super) struct Shown {
    pub(super) fills: f64,
    pub(super) holds: Option<f64>,
}

#[derive(Debug)]
pub(super) struct Fill {
    now: u32,
    next: u32,
    asked_for: u32,
    held_for: u32,
    waits: u32,
    looked: Option<u32>,
}

impl Default for Fill {
    fn default() -> Fill {
        Fill { now: 0, next: 0, asked_for: 0, held_for: 0, waits: FIRST_LOOK, looked: None }
    }
}

fn looks_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(LOOKS).ok().is_none_or(|v| v.trim() != "0"))
}

pub(super) fn fewer_beside_the_middle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(FEWER).ok().is_none_or(|v| v.trim() != "0"))
}

pub(super) fn with_as_many_steps_as_alone(generated: u32) -> u32 {
    (generated + 1).div_ceil(2).max(2) - 1
}

pub(super) fn that_fit(hz: f64, given: f64, ceiling: u32) -> u32 {
    ((hz * OVER / given).floor() as u32).saturating_sub(1).clamp(1, ceiling.max(1))
}

impl Fill {
    pub(super) fn dynamic(&mut self, between: Duration, most: u32, shown: Shown) -> u32 {
        let shown = Shown { holds: shown.holds.filter(|_| looks_on()), ..shown };
        self.fills(1.0 / between.as_secs_f64().max(1e-3), [1, most], shown)
    }

    pub(super) fn without_the_middle_once(&self, most: u32) -> Option<u32> {
        (self.now != 0).then(|| self.now.min(most.max(1)))
    }

    pub(super) fn beside_the_middle(&mut self, between: Duration, generated: u32, most: u32, cap: f64) -> u32 {
        let few = with_as_many_steps_as_alone(generated).min(most.max(1));
        if self.now == 0 {
            self.now = few;
        }
        self.fills(1.0 / between.as_secs_f64().max(1e-3), [few, most], Shown { fills: cap, holds: Some(cap) })
    }

    fn fills(&mut self, given: f64, [few, most]: [u32; 2], shown: Shown) -> u32 {
        let most = most.max(few);
        let fits = that_fit(shown.fills, given, most).max(few);
        if self.now == 0 {
            self.now = fits;
        }
        if self.now > most {
            self.goes_to(most, given);
        }
        let held = self.now > few && shown.holds.is_some_and(|cap| given * f64::from(self.now + 1) >= HELD * cap);
        if held && self.looked.is_some() {
            (self.waits, self.looked) = (FIRST_LOOK, None);
        }
        self.held_for = if held { self.held_for + 1 } else { 0 };
        if self.held_for > self.waits {
            self.goes_to(self.now - 1, given);
            self.looked = Some(0);
        } else if fits == self.now {
            self.asked_for = 0;
        } else {
            self.asked_for = if fits == self.next { self.asked_for + 1 } else { 1 };
            self.next = fits;
            if self.asked_for > HOLD {
                if fits > self.now && self.looked.is_some() {
                    self.waits = (self.waits * 2).min(LAST_LOOK);
                }
                self.goes_to(fits, given);
            }
        }
        self.looked = self.looked.map(|kept| kept + u32::from(fits <= self.now));
        if self.looked.is_some_and(|kept| kept > SETTLED) {
            (self.waits, self.looked) = (FIRST_LOOK, None);
        }
        self.now
    }

    fn goes_to(&mut self, each: u32, given: f64) {
        tracing::debug!(
            from = self.now + 1,
            to = each + 1,
            given_fps = format_args!("{given:.1}"),
            "frame generation: another multiple, for what the screen or the limit shows"
        );
        (self.now, self.next, self.asked_for, self.held_for, self.looked) = (each, 0, 0, 0, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Title {
        fill: Fill,
        interval: f64,
        cap: f64,
        changes: u32,
        each: u32,
        few: u32,
    }

    impl Title {
        fn under(cap: f64) -> Title {
            Title { fill: Fill::default(), interval: 0.0, cap, changes: 0, each: 0, few: 1 }
        }

        fn plays(&mut self, images: u32, alone: impl Fn(u32) -> f64) -> (u32, f64) {
            for image in 0..images {
                let held = f64::from(self.each + 1) / self.cap;
                let step = (1.0 / alone(image)).max(held);
                self.interval = if self.interval == 0.0 { step } else { (self.interval * 3.0 + step) / 4.0 };
                let shown = Shown { fills: self.cap, holds: Some(self.cap) };
                let each = self.fill.fills(1.0 / self.interval, [self.few, 5], shown);
                self.changes += u32::from(each != self.each);
                self.each = each;
            }
            (self.each, 1.0 / self.interval)
        }
    }

    #[test]
    fn a_title_that_was_slow_for_a_while_is_not_held_there() {
        let mut title = Title::under(224.0);
        assert_eq!(title.plays(120, |_| 36.0).0, 5, "6x for 36 images a second");
        let (each, images) = title.plays(600, |_| 110.0);
        assert_eq!(each, 1, "{images} images a second, where the title makes 110");
        assert!(images > 106.0, "{images}");
        let (each, _) = title.plays(600, |_| 36.0);
        assert_eq!(each, 5, "slow again");
    }

    #[test]
    fn without_a_look_it_stays_held() {
        let mut fill = Fill::default();
        let shown = Shown { fills: 224.0, holds: None };
        assert_eq!(fill.fills(36.0, [1, 5], shown), 5);
        assert!((0..2_000).all(|_| fill.fills(224.0 / 6.0, [1, 5], shown) == 5), "the title held at 37.3 looks like one that makes 37.3");
    }

    #[test]
    fn what_fills_the_screen_stays_and_is_looked_over_less_and_less() {
        let mut title = Title::under(224.0);
        title.plays(300, |_| 76.0);
        assert_eq!(title.each, 2, "228 pictures of 224");
        title.changes = 0;
        title.plays(60 * 76, |_| 76.0);
        assert!(title.changes <= 12, "{} changes in a minute", title.changes);
        title.changes = 0;
        title.plays(5 * 60 * 76, |_| 76.0);
        assert!(title.changes <= 14, "{} changes in five minutes", title.changes);
        assert_eq!(title.each, 2);
    }

    #[test]
    fn an_uneven_title_at_the_edge_is_looked_over_less_and_less_too() {
        for images in [58.2, 76.5, 77.0, 77.3, 77.6] {
            let mut title = Title::under(224.0);
            let mut drawn = 1u32;
            let uneven: Vec<f64> = (0..5 * 60 * 77)
                .map(|_| {
                    drawn = drawn.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    images * (0.95 + 0.1 * f64::from(drawn >> 16) / 65_536.0)
                })
                .collect();
            title.plays(300, |image| uneven[image as usize]);
            title.changes = 0;
            title.plays(uneven.len() as u32, |image| uneven[image as usize]);
            assert!(title.changes <= 20, "{} changes in five minutes at {images} images a second, 5 % apart", title.changes);
        }
    }

    #[test]
    fn an_uneven_title_does_not_make_it_go_up_and_down() {
        let mut title = Title::under(224.0);
        let uneven = |image: u32| 60.0 * [1.0, 1.06, 0.94, 1.03, 0.97, 1.0, 1.08, 0.92][image as usize % 8];
        title.plays(300, uneven);
        title.changes = 0;
        title.plays(60 * 60, uneven);
        assert_eq!((title.each, title.changes), (2, 0), "180 pictures of 224, 240 would be too many");
    }

    #[test]
    fn with_the_image_in_the_middle_the_title_makes_as_many_steps_as_with_the_generator_alone() {
        assert_eq!([1, 2, 3, 4, 5].map(with_as_many_steps_as_alone), [1, 1, 1, 2, 2]);
        let steps = |cap: f64, alone: f64| {
            let mut fill = Fill::default();
            let (mut step, mut each) = (2.0 / alone, 5);
            for _ in 0..1_200 {
                step = (1.0 / alone).max(f64::from(2 * (each + 1)) / cap);
                each = fill.beside_the_middle(Duration::from_secs_f64(step / 2.0), 5, 5, cap);
            }
            (each, (1.0 / step).round())
        };
        assert_eq!(steps(360.0, 100.0), (2, 60.0), "as many as 6x alone, one picture in three drawn instead of one in six");
        assert_eq!(steps(224.0, 35.0), (2, 35.0), "the same 210 pictures as 6x alone");
        assert_eq!(steps(360.0, 35.0), (4, 35.0), "350 pictures, where 6x alone shows 210");
        assert_eq!(steps(1_000.0, 35.0), (5, 35.0), "nothing holds it: as chosen");
    }

    #[test]
    fn a_step_without_the_image_in_the_middle_keeps_the_multiple() {
        let mut fill = Fill::default();
        assert_eq!(fill.without_the_middle_once(5), None, "none came yet: as chosen");
        let step = Duration::from_secs_f64(3.0 / 224.0);
        for image in 0..1_200 {
            let each = if image % 10 == 9 { fill.without_the_middle_once(5) } else { Some(fill.beside_the_middle(step, 5, 5, 224.0)) };
            assert_eq!(each, Some(2), "{image}");
        }
        assert_eq!([5, 1, 0].map(|most| fill.without_the_middle_once(most)), [Some(2), Some(1), Some(1)]);
    }

    #[test]
    fn never_more_than_the_most() {
        let mut fill = Fill::default();
        let shown = Shown { fills: 240.0, holds: None };
        assert_eq!([5, 3, 1].map(|most| fill.fills(30.0, [1, most], shown)), [5, 3, 1]);
        assert_eq!([30.0, 60.0].map(|given| that_fit(120.0, given, 5)), [3, 1]);
        assert_eq!([100.0, 200.0].map(|given| that_fit(120.0, given, 5)), [1; 2], "one at least");
    }
}

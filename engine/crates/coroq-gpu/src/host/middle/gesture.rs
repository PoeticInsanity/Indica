// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use super::{fresh, lock, pace};
use crate::diag::turns::Turns;
use crate::presentation::between::STARTS_SHOWN;
use crate::presentation::middle_image;

type Angles = [f64; 2];

const OFF_BY: f64 = 0.0175;
const OFF_PART: f64 = 0.1;
const FASTER: f64 = 1.25;
const LEANS: f64 = 0.2;
const LEANINGS: usize = 8;
const STEADY: f64 = 0.25;
const KNOWN_FROM: u8 = 3;
const SLOWS: f64 = 0.1;
const LEARNT_UP_TO: f64 = 0.35;
const KEPT: usize = 8;
const STILL_LEANS_FOR: u32 = 2;

static STICK: Mutex<Stick> = Mutex::new(Stick::NEW);

#[derive(Clone, Copy, Debug)]
pub(super) struct Hand {
    pub(super) mouse: Angles,
    pub(super) seconds: f64,
}

#[derive(Clone, Copy)]
struct Speed {
    a_second: f64,
    seen: u8,
}

struct Stick {
    leans: VecDeque<(u32, Angles)>,
    fastest: [[Speed; LEANINGS]; 2],
    last: Option<(u32, Angles)>,
}

fn size([across, up]: Angles) -> f64 {
    across.hypot(up)
}

fn may_be_off_by(turned: Angles) -> f64 {
    OFF_BY + OFF_PART * size(turned)
}

fn leaning(lean: f64) -> Option<usize> {
    let past = (lean.abs() - LEANS) / (1.0 - LEANS);
    (past > 0.0).then(|| ((past * LEANINGS as f64) as usize).min(LEANINGS - 1))
}

fn is_by_the_mouse(turned: Angles, by_hand: Angles) -> bool {
    by_hand != [0.0; 2] && size(from_fn(|n| turned[n] - by_hand[n])) <= may_be_off_by(turned)
}

impl Stick {
    const NEW: Stick =
        Stick { leans: VecDeque::new(), fastest: [[Speed { a_second: 0.0, seen: 0 }; LEANINGS]; 2], last: None };

    fn leans(&mut self, image: u32, lean: Angles) {
        self.leans.retain(|(of, _)| *of != image);
        if self.leans.len() == KEPT {
            self.leans.pop_front();
        }
        self.leans.push_back((image, lean));
    }

    fn of(&self, image: u32) -> Angles {
        let lately = |(of, _): &&(u32, Angles)| image.wrapping_sub(*of) < STILL_LEANS_FOR;
        self.leans.iter().rev().find(lately).map_or([0.0; 2], |(_, lean)| *lean)
    }

    fn learns(&mut self, image: u32, turned: Angles, seconds: f64) {
        let speed = turned.map(|turned| turned / seconds);
        let before = self.last.replace((image, speed)).filter(|(of, _)| image.wrapping_sub(*of) == 1);
        let Some((_, before)) = before.filter(|_| size(turned) <= LEARNT_UP_TO && speed.iter().all(|speed| speed.is_finite())) else {
            return;
        };
        let lean = self.of(image);
        for n in 0..2 {
            let Some(place) = leaning(lean[n]) else { continue };
            let by = speed[n] * lean[n].signum();
            if by == 0.0 || (speed[n] - before[n]).abs() > STEADY * by.abs() {
                continue;
            }
            let Speed { a_second, seen } = &mut self.fastest[n][place];
            let goes_the_same_way = *a_second * by >= 0.0;
            *seen = if goes_the_same_way { seen.saturating_add(1) } else { 1 };
            *a_second = if by.abs() >= a_second.abs() || !goes_the_same_way { by } else { *a_second + SLOWS * (by - *a_second) };
        }
    }

    fn fastest(&self, n: usize, lean: f64) -> f64 {
        let Some(place) = leaning(lean) else { return 0.0 };
        let known = |speed: &&Speed| speed.seen >= KNOWN_FROM;
        let (below, from) = self.fastest[n].split_at(place);
        let speed = from.iter().find(known).or_else(|| below.iter().rev().find(known));
        speed.map_or(0.0, |speed| FASTER * speed.a_second * lean.signum())
    }

    fn explains(&self, image: u32, turned: Angles, seconds: f64) -> bool {
        let lean = self.of(image);
        let most: Angles = from_fn(|n| self.fastest(n, lean[n]) * seconds);
        let off = from_fn(|n| turned[n] - turned[n].clamp(most[n].min(0.0), most[n].max(0.0)));
        most != [0.0; 2] && size(off) <= may_be_off_by(turned)
    }
}

pub(super) fn starts_are_shown() -> bool {
    static TURNS: Turns = Turns::of(STARTS_SHOWN);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let asked = *ASKED.get_or_init(|| {
        let asked = middle_image::brings(STARTS_SHOWN);
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: where the camera turns much faster at once and the counts of the mouse, or how far the stick \
                 leans, account for that turn within {:.0} degree and {:.0} %, it goes towards the next camera, as far as the title \
                 looked, and is not left out ({STARTS_SHOWN}=0: left out)",
                OFF_BY.to_degrees(),
                1e2 * OFF_PART
            );
        }
        asked
    });
    asked && TURNS.on()
}

pub(super) fn stick_leans(lean: [f32; 2]) {
    let image = pace::now();
    if lean.iter().all(|lean| lean.is_finite()) {
        lock(&STICK).leans(image, lean.map(f64::from));
    }
}

pub(super) fn learns(image: u32, turned: Angles, Hand { mouse, seconds }: Hand) {
    if mouse == [0.0; 2] {
        lock(&STICK).learns(image, turned, seconds);
    }
}

pub(super) fn explains(image: u32, turned: Angles, Hand { mouse, seconds }: Hand) -> bool {
    let [taken] = fresh::as_the_title_takes_them([mouse]);
    is_by_the_mouse(turned, mouse) || is_by_the_mouse(turned, taken) || lock(&STICK).explains(image, turned, seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f64 = 0.033;

    fn by(degrees: Angles) -> Angles {
        degrees.map(f64::to_radians)
    }

    #[test]
    fn a_turn_is_the_mouses_where_its_counts_account_for_it() {
        for (turned, hand, is_its) in [
            ([26.0, 0.0], [26.0, 0.0], true),
            ([26.0, 1.0], [23.0, -0.5], true),
            ([26.0, 0.0], [22.0, 0.0], false),
            ([26.0, 0.0], [-26.0, 0.0], false),
            ([26.0, 0.0], [0.0, 0.0], false),
            ([0.0, 26.0], [26.0, 0.0], false),
            ([80.0, 5.0], [26.0, 0.0], false),
        ] {
            assert_eq!(is_by_the_mouse(by(turned), by(hand)), is_its, "{turned:?} by {hand:?}");
        }
    }

    fn turned_by_a_stick(speed: f64) -> Stick {
        let mut stick = Stick::NEW;
        for image in 0..12 {
            stick.leans(image, [1.0, 0.0]);
            stick.learns(image, by([speed * STEP, 0.0]), STEP);
        }
        stick
    }

    #[test]
    fn a_turn_is_the_sticks_where_it_leans_that_far_and_that_way() {
        let mut stick = turned_by_a_stick(-540.0);
        let mut turns = |lean: Angles, turned: Angles, seconds: f64| {
            stick.leans(20, lean);
            stick.explains(20, by(turned), seconds)
        };
        assert!(turns([1.0, 0.0], [-17.8, 0.0], STEP));
        assert!(turns([1.0, 0.0], [-6.0, 0.0], STEP), "it sets off little by little");
        assert!(turns([-1.0, 0.0], [17.8, 0.0], STEP), "the other way");
        assert!(turns([1.0, 0.0], [-26.0, 0.0], 0.049), "a longer image");
        assert!(turns([1.0, 0.05], [-17.8, 1.5], STEP));
        assert!(!turns([1.0, 0.0], [-28.0, 0.0], STEP), "faster than it ever turned");
        assert!(!turns([1.0, 0.0], [17.8, 0.0], STEP), "against it");
        assert!(!turns([0.1, 0.0], [-17.8, 0.0], STEP), "it hardly leans");
        assert!(!turns([1.0, 0.0], [0.0, 17.8], STEP), "up, while it leans aside");
    }

    #[test]
    fn a_stick_that_never_turned_the_view_accounts_for_nothing() {
        let mut stick = Stick::NEW;
        stick.leans(7, [1.0, 0.0]);
        assert!(!stick.explains(7, by([-17.8, 0.0]), STEP));
        stick.learns(6, by([-2.0, 0.0]), STEP);
        stick.learns(7, by([-19.0, 0.0]), STEP);
        assert!(!stick.explains(7, by([-19.0, 0.0]), STEP), "one leap teaches it nothing");
        assert!(turned_by_a_stick(90.0).explains(11, by([3.0, 0.0]), STEP));
        assert!(!turned_by_a_stick(90.0).explains(11, by([26.0, 0.0]), STEP));
    }

    #[test]
    fn a_stick_let_go_accounts_for_nothing_two_images_later() {
        let stick = turned_by_a_stick(300.0);
        assert!([11, 12].into_iter().all(|image| stick.explains(image, by([9.0, 0.0]), STEP)));
        assert!(!stick.explains(13, by([9.0, 0.0]), STEP));
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::last_look::{Awaits, When};
use super::{lock, next_body, next_camera};
use crate::diag::turns::Turns;
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_POSE_WAITS";
const KEPT: usize = 8;

static TURNS: Turns = Turns::of(SWITCH);
static PASSED: Mutex<Passed> = Mutex::new(Passed::NONE);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Nothing,
    Counts,
    Waits,
}

#[derive(Clone, Copy, Debug)]
struct Ended {
    free: Option<Instant>,
    idle: Duration,
}

#[derive(Clone, Copy, Debug)]
struct Look {
    image: u32,
    at: Instant,
    waits: bool,
    posed: Option<Instant>,
    ended: Option<Ended>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Told {
    in_time: u32,
    since_the_look: Duration,
    until_free: Duration,
    later: u32,
    past: Duration,
    never: u32,
    unseen: u32,
    idle: Duration,
    longest: Duration,
}

struct Passed {
    looks: VecDeque<Look>,
    told: [Told; 2],
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("1" | "on" | "true") => Asked::Waits,
        Some("count") => Asked::Counts,
        _ => Asked::Nothing,
    }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(middle_image::given(SWITCH).as_deref());
        if asked != Asked::Nothing {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: with nothing left to wait for but the player's pose, it {} ({SWITCH}: 1 waits, count only \
                 tells what waiting would bring)",
                if asked == Asked::Waits {
                    "waits for it until the card is free"
                } else {
                    "leaves a little before the card is free, and what comes after is counted"
                }
            );
        }
        asked
    })
}

impl Told {
    fn adds(&mut self, look: &Look) {
        let ended = look.ended.unwrap_or(Ended { free: None, idle: Duration::ZERO });
        self.idle += ended.idle;
        self.longest = self.longest.max(ended.idle);
        match (look.posed, ended.free) {
            (None, _) => self.never += 1,
            (Some(posed), Some(free)) if posed > free => {
                self.later += 1;
                self.past += posed - free;
            }
            (Some(_), None) => self.unseen += 1,
            (Some(posed), Some(free)) => {
                self.in_time += 1;
                self.since_the_look += posed.saturating_duration_since(look.at);
                self.until_free += free - posed;
            }
        }
    }

    fn said(&self, waits: bool) -> String {
        let Told { in_time, later, never, unseen, .. } = *self;
        let looks = in_time + later + never + unseen;
        if looks == 0 {
            return String::new();
        }
        let ms = |sum: Duration, of: u32| sum.as_secs_f64() * 1e3 / f64::from(of.max(1));
        format!(
            "; {looks} {} ({SWITCH}): it came before the card was free in {in_time}, {:.2} ms after that look and {:.2} before the \
             card was free on average, after it in {later}, by {:.2} ms, never in {never}, and when the card was free was not seen in \
             {unseen}; the card stood without work for {:.2} ms at most in each, {:.2} in the longest",
            if waits { "waited for the player's pose past the last look" } else { "left at the last look without the player's pose" },
            ms(self.since_the_look, in_time),
            ms(self.until_free, in_time),
            ms(self.past, later),
            ms(self.idle, looks),
            ms(self.longest, 1),
        )
    }
}

impl Passed {
    const NONE: Passed = Passed {
        looks: VecDeque::new(),
        told: [Told {
            in_time: 0,
            since_the_look: Duration::ZERO,
            until_free: Duration::ZERO,
            later: 0,
            past: Duration::ZERO,
            never: 0,
            unseen: 0,
            idle: Duration::ZERO,
            longest: Duration::ZERO,
        }; 2],
    };

    fn begins(&mut self, image: u32, at: Instant, waits: bool) {
        if self.looks.len() == KEPT {
            self.looks.pop_front().into_iter().for_each(|look| self.told[usize::from(look.waits)].adds(&look));
        }
        self.looks.push_back(Look { image, at, waits, posed: None, ended: None });
    }

    fn awaits(&self, image: u32) -> bool {
        self.looks.iter().any(|look| look.image == image && look.posed.is_none())
    }

    fn is_posed(&mut self, image: u32, at: Instant) {
        let look = self.looks.iter_mut().find(|look| look.image == image && look.posed.is_none());
        look.into_iter().for_each(|look| look.posed = Some(at));
        self.tells();
    }

    fn has_one_to_end(&self) -> bool {
        self.looks.back().is_some_and(|look| look.ended.is_none())
    }

    fn ends(&mut self, ended: Ended) {
        self.looks.back_mut().filter(|look| look.ended.is_none()).into_iter().for_each(|look| look.ended = Some(ended));
        self.tells();
    }

    fn tells(&mut self) {
        let told = &mut self.told;
        self.looks.retain(|look| {
            let is_known = look.posed.is_some() && look.ended.is_some();
            if is_known {
                told[usize::from(look.waits)].adds(look);
            }
            !is_known
        });
    }
}

pub(super) fn waits_on(before: Awaits, awaits: Awaits, when: When) -> bool {
    if (before, awaits, when) != (Awaits::Pose, Awaits::Pose, When::TheLast) || asked() == Asked::Nothing {
        return false;
    }
    let waits = asked() == Asked::Waits && TURNS.on();
    if let Some(image) = next_camera::next_image() {
        lock(&PASSED).begins(image, Instant::now(), waits);
        came(image);
    }
    waits
}

pub(super) fn came(image: u32) {
    if asked() != Asked::Nothing && lock(&PASSED).awaits(image) && next_body::has_its_pose(image) {
        lock(&PASSED).is_posed(image, Instant::now());
    }
}

#[cfg(test)]
pub(crate) fn awaits_its_pose_past_the_last_look_for_test() -> bool {
    next_camera::next_image().is_some_and(|image| lock(&PASSED).awaits(image))
}

pub(super) fn has_one_to_end() -> bool {
    asked() != Asked::Nothing && lock(&PASSED).has_one_to_end()
}

pub(super) fn ends(free: Option<Instant>, idle: Duration) {
    if asked() != Asked::Nothing {
        lock(&PASSED).ends(Ended { free, idle });
    }
}

pub(super) fn taken() -> String {
    if asked() == Asked::Nothing {
        return String::new();
    }
    let [left, waited] = std::mem::take(&mut lock(&PASSED).told);
    left.said(false) + &waited.said(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(ms: f64) -> Duration {
        Duration::from_secs_f64(ms / 1e3)
    }

    fn free_at(at: Instant) -> Ended {
        Ended { free: Some(at), idle: Duration::ZERO }
    }

    #[test]
    fn it_waits_only_where_it_is_asked_to() {
        let asked = [None, Some("0"), Some("off"), Some(" count "), Some("1"), Some("on")].map(asked_by);
        assert_eq!(asked, [Asked::Nothing, Asked::Nothing, Asked::Nothing, Asked::Counts, Asked::Waits, Asked::Waits]);
    }

    #[test]
    fn a_pose_is_told_by_when_the_card_was_free_whichever_is_known_first() {
        let start = Instant::now();
        let mut passed = Passed::NONE;
        passed.begins(4, start, false);
        assert!(passed.has_one_to_end() && passed.awaits(4) && !passed.awaits(5));
        passed.is_posed(4, start + ms(0.5));
        assert_eq!((passed.awaits(4), passed.told[0]), (false, Told::default()), "when the card was free is not known yet");
        passed.ends(free_at(start + ms(1.5)));
        let first = Told { in_time: 1, since_the_look: ms(0.5), until_free: ms(1.0), ..Told::default() };
        assert_eq!((passed.told, passed.looks.len()), ([first, Told::default()], 0));
        passed.begins(5, start + ms(20.0), false);
        passed.ends(free_at(start + ms(21.0)));
        assert!(!passed.has_one_to_end());
        passed.is_posed(6, start + ms(23.0));
        assert_eq!(passed.told[0], first, "another image was posed");
        passed.is_posed(5, start + ms(23.0));
        assert_eq!(passed.told[0], Told { later: 1, past: ms(2.0), ..first });
        assert_eq!(passed.told[1], Told::default());
    }

    #[test]
    fn a_pose_that_never_comes_is_told_as_such_and_so_is_a_card_whose_end_was_not_seen() {
        let start = Instant::now();
        let mut passed = Passed::NONE;
        for image in 0..KEPT as u32 {
            passed.begins(image, start, true);
            passed.ends(Ended { free: Some(start), idle: ms(0.25) });
        }
        assert_eq!(passed.told[1], Told::default(), "they may still be posed");
        passed.begins(KEPT as u32, start, true);
        assert_eq!(passed.told[1], Told { never: 1, idle: ms(0.25), longest: ms(0.25), ..Told::default() });
        passed.ends(Ended { free: None, idle: ms(0.5) });
        passed.is_posed(KEPT as u32, start + ms(1.0));
        let told = Told { never: 1, unseen: 1, idle: ms(0.75), longest: ms(0.5), ..Told::default() };
        assert_eq!(passed.told, [Told::default(), told]);
    }

    #[test]
    fn what_waiting_brings_is_told() {
        assert_eq!(Told::default().said(true), "");
        let told = Told {
            in_time: 2,
            since_the_look: ms(1.0),
            until_free: ms(0.4),
            later: 1,
            past: ms(3.0),
            never: 1,
            unseen: 0,
            idle: ms(2.0),
            longest: ms(0.9),
        };
        let rest = " (COROQ_MIDDLE_IMAGE_POSE_WAITS): it came before the card was free in 2, 0.50 ms after that look and 0.20 before \
                    the card was free on average, after it in 1, by 3.00 ms, never in 1, and when the card was free was not seen in 0; \
                    the card stood without work for 0.50 ms at most in each, 0.90 in the longest";
        assert_eq!(told.said(true), format!("; 4 waited for the player's pose past the last look{rest}"));
        assert_eq!(told.said(false), format!("; 4 left at the last look without the player's pose{rest}"));
    }
}

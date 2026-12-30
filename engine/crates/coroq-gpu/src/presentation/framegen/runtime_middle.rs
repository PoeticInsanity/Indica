// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::dlssfg::NotAgain;
use crate::host::middle::{Around, middle_given_to_the_generator};

const IN_VAIN: u32 = 3;
const MISSED_IN_A_ROW: u32 = 3;
const RESTS_FOR: Duration = Duration::from_secs(10);
const COUNTED_OVER: u32 = 60;
const DOUBLED_AT_MOST: u32 = 6;

static MISSED: AtomicU32 = AtomicU32::new(MISSED_IN_A_ROW);
static GIVEN: AtomicU64 = AtomicU64::new(0);
static ANEW: AtomicU64 = AtomicU64::new(0);
static LEFT: [AtomicU64; Left::ALL.len()] = [const { AtomicU64::new(0) }; Left::ALL.len()];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Left {
    NotNumbered,
    NotFollowed,
    Paused,
    Camera,
    Motion,
    Refused,
}

impl Left {
    const ALL: [Left; 6] = [Left::NotNumbered, Left::NotFollowed, Left::Paused, Left::Camera, Left::Motion, Left::Refused];

    fn why(self) -> &'static str {
        match self {
            Left::NotNumbered => "no number had been left for it",
            Left::NotFollowed => "the runtime had not taken the image before it",
            Left::Paused => "a menu is open",
            Left::Camera => "its camera cannot be told",
            Left::Motion => "its motion does not lead to an image the mouse turned",
            Left::Refused => "the runtime refused its inputs",
        }
    }
}

impl From<NotAgain> for Left {
    fn from(why: NotAgain) -> Left {
        match why {
            NotAgain::Camera => Left::Camera,
            NotAgain::Motion => Left::Motion,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Made {
    steps: u32,
    pub(super) generated: u32,
    pub(super) asked: u32,
}

impl Made {
    const NONE: Made = Made { steps: 0, generated: 0, asked: 0 };

    fn is_short(self) -> bool {
        4 * self.generated < 3 * self.asked
    }
}

pub(super) struct Middle<T> {
    goes_on: Option<T>,
    given: bool,
    failed: bool,
    in_vain: u32,
    made: Made,
    short: u32,
    rests_until: Option<Instant>,
}

impl<T> Middle<T> {
    pub(super) const NONE: Middle<T> =
        Middle { goes_on: None, given: false, failed: false, in_vain: 0, made: Made::NONE, short: 0, rests_until: None };

    pub(super) fn title_comes(&mut self, now: Instant) -> bool {
        self.goes_on = None;
        let [given, failed] = [&mut self.given, &mut self.failed].map(std::mem::take);
        self.in_vain = if failed { self.in_vain + 1 } else if given { 0 } else { self.in_vain };
        if self.in_vain == IN_VAIN {
            (self.in_vain, self.rests_until) = (0, Some(now + RESTS_FOR));
        }
        if !given {
            self.made = Made::NONE;
        }
        given
    }

    pub(super) fn counted(&mut self, generated: u32, asked: u32, now: Instant) -> Option<(Made, Duration)> {
        self.made.generated += generated;
        if !self.given {
            return None;
        }
        self.made.steps += 1;
        self.made.asked += 2 * asked;
        if self.made.steps < COUNTED_OVER {
            return None;
        }
        let made = std::mem::replace(&mut self.made, Made::NONE);
        if !made.is_short() {
            self.short = 0;
            return None;
        }
        let rests_for = RESTS_FOR * (1 << self.short);
        self.short = (self.short + 1).min(DOUBLED_AT_MOST);
        self.rests_until = Some(now + rests_for);
        Some((made, rests_for))
    }

    pub(super) fn not_counted(&mut self) {
        self.made = Made::NONE;
    }

    pub(super) fn goes_on_from(&mut self, title: Option<T>) {
        LEFT[Left::NotNumbered as usize].fetch_add(u64::from(title.is_none()), Relaxed);
        self.goes_on = title;
    }

    pub(super) fn follows(&self) -> bool {
        self.goes_on.is_some()
    }

    pub(super) fn left(&self) -> Option<&T> {
        self.goes_on.as_ref()
    }

    pub(super) fn takes(&mut self) -> Option<T> {
        self.goes_on.take()
    }

    pub(super) fn went(&mut self, taken: bool) {
        self.given = taken;
        self.failed |= !taken;
    }

    pub(super) fn made(&mut self, generated: u32) {
        self.failed |= generated == 0 && (self.given || self.follows());
    }

    pub(super) fn failed(&mut self) {
        self.failed = true;
    }

    pub(super) fn rests(&self, now: Instant) -> bool {
        self.rests_until.is_some_and(|until| now < until)
    }
}

pub(super) struct RestsUntil(AtomicU64);

impl RestsUntil {
    pub(super) const NEVER: RestsUntil = RestsUntil(AtomicU64::new(0));

    pub(super) fn told_by<T>(&self, middle: &Middle<T>) {
        self.0.store(middle.rests_until.map_or(0, |until| since_the_start(until).max(1)), Relaxed);
    }

    pub(super) fn rests(&self, now: Instant) -> bool {
        let until = self.0.load(Relaxed);
        until != 0 && since_the_start(now) < until
    }
}

fn since_the_start(at: Instant) -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    at.saturating_duration_since(*START.get_or_init(Instant::now)).as_micros() as u64
}

pub(super) fn begins_anew(around: Around, after_one: bool) -> bool {
    let anew = around.one_before != after_one;
    ANEW.fetch_add(u64::from(anew), Relaxed);
    anew
}

pub(super) fn unless_off(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

pub(super) fn only_if_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

fn missed_then(in_a_row: u32, one_after: bool) -> u32 {
    if one_after { 0 } else { in_a_row.saturating_add(1) }
}

pub(super) fn one_comes_after_the_title(one_after: bool) {
    MISSED.store(missed_then(MISSED.load(Relaxed), one_after), Relaxed);
}

pub(super) fn kept_coming() -> bool {
    MISSED.load(Relaxed) < MISSED_IN_A_ROW
}

pub(super) fn counts(given: Result<(), Left>) {
    match given {
        Ok(()) => {
            GIVEN.fetch_add(1, Relaxed);
            middle_given_to_the_generator();
        }
        Err(left) => _ = LEFT[left as usize].fetch_add(1, Relaxed),
    }
}

pub(super) fn line(switch: &str) -> Option<String> {
    let [given, anew] = [&GIVEN, &ANEW].map(|count| count.swap(0, Relaxed));
    let left = Left::ALL.map(|why| (why, LEFT[why as usize].swap(0, Relaxed)));
    (given + anew + left.iter().map(|(_, times)| times).sum::<u64>() > 0).then(|| said(given, &left, anew, switch))
}

fn said(given: u64, left: &[(Left, u64)], anew: u64, switch: &str) -> String {
    let left: Vec<String> = left.iter().filter(|(_, times)| *times > 0).map(|(why, times)| format!("{times} as {}", why.why())).collect();
    let left = if left.is_empty() { "none".to_owned() } else { left.join(", ") };
    format!("{given} of them given to the runtime, drawn and not given: {left}; {anew} times it began anew for one ({switch})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_begins_anew_only_when_the_image_before_is_not_the_one_it_took() {
        let mut middle = Middle::<()>::NONE;
        let mut title = |one_before: bool, taken: Option<bool>| {
            let anew = begins_anew(Around { one_before, one_after: taken.is_some() }, middle.title_comes(Instant::now()));
            taken.into_iter().for_each(|taken| middle.went(taken));
            anew
        };
        assert!(!title(false, None), "the title's images alone");
        assert!(!title(false, Some(true)), "the first one comes after this image");
        assert!(!title(true, Some(true)), "each took the one before");
        assert!(!title(true, Some(false)), "this one took it, the next one in the middle is not taken");
        assert!(title(true, Some(true)), "what leads to that one cannot follow an image it never took");
        assert!(!title(true, None), "the last one was taken");
        assert!(!title(false, Some(true)), "none was drawn since");
        assert!(title(false, None), "it took one this image does not lead to");
    }

    #[test]
    fn the_rest_told_without_the_lock_is_the_one_under_it() {
        let (told, start) = (RestsUntil::NEVER, Instant::now());
        let mut middle = Middle::<()>::NONE;
        let mut rests = |middle: &Middle<()>| {
            told.told_by(middle);
            [0, 1, 9_999, 10_001].map(|ms| {
                let now = start + Duration::from_millis(ms);
                assert_eq!(told.rests(now), middle.rests(now), "{ms} ms");
                told.rests(now)
            })
        };
        assert_eq!(rests(&middle), [false; 4]);
        for _ in 0..=IN_VAIN {
            middle.title_comes(start);
            middle.went(false);
        }
        assert_eq!(rests(&middle), [true, true, true, false]);
        assert_eq!(rests(&Middle::NONE), [false; 4]);
    }

    #[test]
    fn what_no_game_has_shown_yet_waits_for_its_switch() {
        for (value, unless_told_off, only_when_told) in
            [(None, true, false), (Some(""), true, false), (Some("0"), false, false), (Some(" On "), true, true), (Some("1"), true, true)]
        {
            assert_eq!((unless_off(value), only_if_on(value)), (unless_told_off, only_when_told), "{value:?}");
        }
    }

    #[test]
    fn three_steps_in_vain_in_a_row_let_the_mode_rest() {
        let now = Instant::now();
        let rests_after = |steps: &[(bool, u32)]| {
            let mut middle = Middle::<()>::NONE;
            for &(taken, generated) in steps {
                middle.went(taken);
                middle.made(generated);
                middle.title_comes(now);
            }
            assert!(!middle.rests(now + RESTS_FOR));
            middle.rests(now)
        };
        let [well, refused, nothing] = [(true, 1), (false, 0), (true, 0)];
        assert!(!rests_after(&[refused, nothing, well, refused, nothing]));
        assert!([[refused; 3], [nothing; 3], [refused, nothing, refused]].iter().all(|steps| rests_after(steps)));
        let mut alone = Middle::<()>::NONE;
        (0..9).for_each(|_| {
            alone.made(0);
            alone.title_comes(now);
        });
        assert!(!alone.rests(now), "a title's image with none after it is not the mode's");
    }

    #[test]
    fn a_runtime_that_generates_nothing_after_the_ones_in_the_middle_lets_the_mode_rest_longer_each_time() {
        let now = Instant::now();
        let plays = |middle: &mut Middle<()>, asked: u32, steps: u32, more: &dyn Fn(u32) -> [u32; 2]| {
            let told = (0..steps).filter_map(|step| {
                let [title, between] = more(step);
                middle.title_comes(now);
                let early = middle.counted(title, asked, now);
                assert_eq!(early, None, "only once both are counted");
                middle.went(true);
                middle.counted(between, asked, now).map(|(_, rests_for)| rests_for)
            });
            told.collect::<Vec<_>>()
        };
        for asked in [1, 3, 5] {
            let mut middle = Middle::<()>::NONE;
            assert_eq!(plays(&mut middle, asked, 600, &|_| [asked, asked]), [], "each is multiplied");
            assert_eq!(plays(&mut middle, asked, 600, &|step| [asked, if step % 3 == 0 { 0 } else { asked }]), [], "one missed in six");
            assert_eq!(plays(&mut middle, asked, 600, &|step| [if step == 0 { 0 } else { 2 * asked }, 0]), [], "told one image late");
            assert!(!middle.rests(now));
            let rests = plays(&mut middle, asked, 9 * COUNTED_OVER, &|_| [asked, 0]);
            assert_eq!(rests, [10, 20, 40, 80, 160, 320, 640, 640, 640].map(Duration::from_secs), "the title's alone are multiplied");
            assert!(middle.rests(now + Duration::from_secs(639)));
            assert_eq!(plays(&mut middle, asked, COUNTED_OVER, &|_| [asked, asked]), []);
            assert_eq!(plays(&mut middle, asked, COUNTED_OVER, &|_| [asked, 0]), [RESTS_FOR], "it had gone well since");
        }
        let mut middle = Middle::<()>::NONE;
        for _ in 0..COUNTED_OVER {
            assert_eq!(plays(&mut middle, 1, COUNTED_OVER - 1, &|_| [1, 0]), []);
            middle.went(false);
            middle.title_comes(now);
        }
        for _ in 0..COUNTED_OVER {
            assert_eq!(plays(&mut middle, 1, COUNTED_OVER - 1, &|_| [0, 0]), []);
            middle.not_counted();
        }
        assert!(!middle.rests(now), "only steps in a row count, and none of those where the runtime shows no more by itself");
    }

    #[test]
    fn no_number_is_left_any_more_once_the_images_stop_coming() {
        let left = |drawn: &[bool]| {
            let after = drawn.iter().scan(MISSED_IN_A_ROW, |missed, one_after| {
                *missed = missed_then(*missed, *one_after);
                Some(*missed < MISSED_IN_A_ROW)
            });
            after.collect::<Vec<_>>()
        };
        assert_eq!(left(&[false, true, false, true, false, false, true]), [false, true, true, true, true, true, true]);
        assert_eq!(left(&[true, false, false, false, false, true]), [true, true, true, false, false, true]);
    }

    #[test]
    fn the_line_tells_how_many_were_given_and_why_the_others_were_not() {
        let left = [(Left::NotFollowed, 0), (Left::Paused, 2), (Left::Refused, 1)];
        assert_eq!(
            said(180, &left, 3, "COROQ_XEFG_MIDDLE"),
            "180 of them given to the runtime, drawn and not given: 2 as a menu is open, 1 as the runtime refused its inputs; \
             3 times it began anew for one (COROQ_XEFG_MIDDLE)"
        );
        assert!(said(5, &[(Left::Camera, 0)], 0, "").contains("drawn and not given: none; 0 times"));
    }
}

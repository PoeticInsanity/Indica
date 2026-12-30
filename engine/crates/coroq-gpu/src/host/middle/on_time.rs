// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{lock, mouse};
use crate::diag::turns::Turns;
use crate::host::present_queue::refreshes::{self, Refreshes};

const SWITCH: &str = "COROQ_SHOWN_ON_REFRESH";
const MARGIN: Duration = Duration::from_micros(1_200);
const KEPT: usize = 9;
const KNOWN_FROM: usize = 4;
const AGES: usize = 30;
const ON_THEIR_WAY: usize = 8;
const STEPS_AHEAD: u32 = 3;
const USUAL: f64 = 0.7;
const SURE: f64 = 0.85;
const RETURNS: f64 = 0.1;
const EARLIER_AT_MOST_S: f64 = 0.012;
const FURTHER_AT_MOST_S: f64 = 0.003;
const HELD_AT_MOST: Duration = Duration::from_millis(20);
const FEWER_THAN_THE_REFRESHES: f64 = 1.15;
const A_PAUSE_S: f64 = 0.12;

static ON_TIME: Mutex<OnTime> = Mutex::new(OnTime::NEW);
static TURNS: Turns = Turns::of(SWITCH);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Taken {
    pub(super) earlier_s: f64,
}

#[derive(Clone, Copy, Debug)]
struct Aim {
    image: u32,
    looked: Option<i64>,
    read: [Option<Instant>; 2],
    waits: [bool; 2],
    whole: Instant,
    middle: Option<Instant>,
    held: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Told {
    whole: u32,
    middle: u32,
    late: u32,
    held_s: f64,
    longest_s: f64,
    read: u32,
    earlier_s: f64,
    further_s: f64,
}

struct OnTime {
    aims: VecDeque<Aim>,
    whole: Option<(u32, Instant)>,
    steps_s: VecDeque<f64>,
    middles_s: VecDeque<f64>,
    drawn_after_s: [VecDeque<f64>; 2],
    ages_s: VecDeque<f64>,
    age_s: Option<f64>,
    one_between: [bool; 2],
    shown: Option<Instant>,
    told: Told,
}

impl Taken {
    const AT_ONCE: Taken = Taken { earlier_s: 0.0 };
}

fn kept<T>(all: &mut VecDeque<T>, one: T, most: usize) {
    if all.len() == most {
        all.pop_front();
    }
    all.push_back(one);
}

fn seconds(from: Instant, to: Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64() - from.saturating_duration_since(to).as_secs_f64()
}

fn at_share(all: &VecDeque<f64>, share: f64) -> Option<f64> {
    let mut all: Vec<f64> = all.iter().copied().collect();
    all.sort_unstable_by(f64::total_cmp);
    let place = share * all.len().checked_sub(1)? as f64;
    let (below, above) = (all[place.floor() as usize], all[place.ceil() as usize]);
    Some(below + place.fract() * (above - below))
}

fn lasts(known: &VecDeque<f64>) -> Option<Duration> {
    at_share(known, 0.5).filter(|_| known.len() >= KNOWN_FROM).and_then(|s| Duration::try_from_secs_f64(s).ok())
}

fn after(foreseen: Instant, taken: Option<Instant>, refreshes: Refreshes) -> Instant {
    let (at, every) = (refreshes.first_from(foreseen + MARGIN), refreshes.every());
    taken.filter(|taken| at < *taken + every / 2).map_or(at, |taken| refreshes.nearest(taken + every))
}

impl OnTime {
    const NEW: OnTime = OnTime {
        aims: VecDeque::new(),
        whole: None,
        steps_s: VecDeque::new(),
        middles_s: VecDeque::new(),
        drawn_after_s: [const { VecDeque::new() }; 2],
        ages_s: VecDeque::new(),
        age_s: None,
        one_between: [false; 2],
        shown: None,
        told: Told { whole: 0, middle: 0, late: 0, held_s: 0.0, longest_s: 0.0, read: 0, earlier_s: 0.0, further_s: 0.0 },
    };

    fn aims_at(&mut self, image: u32, not_before: Option<Instant>, refreshes: Refreshes) -> Option<Aim> {
        if let Some(aim) = self.aims.iter().find(|aim| aim.image == image) {
            return Some(*aim);
        }
        let (last, drawn) = self.whole?;
        let steps = image.wrapping_sub(last);
        let (step, every) = (lasts(&self.steps_s)?, refreshes.every());
        let middle = lasts(&self.middles_s).filter(|_| self.one_between.contains(&true));
        let each = if middle.is_some() { step / 2 } else { step };
        if !(1..=STEPS_AHEAD).contains(&steps) || each < every.mul_f64(FEWER_THAN_THE_REFRESHES) {
            return None;
        }
        let foreseen = match not_before {
            Some(now) => self.will_be_drawn(0, now).unwrap_or((drawn + steps * step).max(now)),
            None => drawn + steps * step,
        };
        let taken = self.aims.iter().map(|aim| aim.middle.unwrap_or(aim.whole)).max();
        let whole = after(foreseen, taken, refreshes);
        let middle = middle.map(|middle| {
            let next = after(foreseen + step, Some(whole), refreshes);
            after(foreseen + middle, Some(whole), refreshes).max(refreshes.nearest(whole + (next - whole) / 2))
        });
        let aim = Aim { image, looked: None, read: [not_before, None], waits: [false; 2], whole, middle, held: Duration::ZERO };
        kept(&mut self.aims, aim, ON_THEIR_WAY);
        Some(aim)
    }

    fn will_be_drawn(&self, which: usize, read: Instant) -> Option<Instant> {
        let known = &self.drawn_after_s[which];
        let after_s = at_share(known, SURE).filter(|_| known.len() >= KNOWN_FROM)?;
        Some(read + Duration::try_from_secs_f64(after_s).ok()?)
    }

    fn was_drawn(&mut self, which: usize, image: u32, drawn: Instant) {
        let read = self.aims.iter().find(|aim| aim.image == image).and_then(|aim| aim.read[which]);
        let after_s = read.map(|read| seconds(read, drawn)).filter(|after_s| (0.0..A_PAUSE_S).contains(after_s));
        if let Some(after_s) = after_s {
            kept(&mut self.drawn_after_s[which], after_s, KEPT);
        }
    }

    fn takes(&mut self, image: u32, now: Instant, refreshes: Refreshes, in_use: bool) -> Option<Taken> {
        let to_come = seconds(now, self.aims_at(image, Some(now), refreshes)?.whole);
        self.aims.iter_mut().filter(|aim| aim.image == image).for_each(|aim| aim.waits[0] = in_use);
        kept(&mut self.ages_s, to_come, AGES);
        let usual = at_share(&self.ages_s, USUAL).filter(|_| self.ages_s.len() >= KNOWN_FROM)?;
        let age = self.age_s.map_or(usual, |age| age + RETURNS * (usual - age));
        self.age_s = Some(age);
        in_use.then(|| Taken { earlier_s: (age - to_come).clamp(-FURTHER_AT_MOST_S, EARLIER_AT_MOST_S) })
    }

    fn is_read(&mut self, image: u32, looked: i64, taken: Taken) {
        if let Some(aim) = self.aims.iter_mut().find(|aim| aim.image == image) {
            aim.looked = Some(looked);
            if aim.waits[0] {
                self.told.read += 1;
                self.told.earlier_s += taken.earlier_s.max(0.0);
                self.told.further_s += (-taken.earlier_s).max(0.0);
            }
        }
    }

    fn middle_looks_at(&mut self, image: u32, now: Instant, refreshes: Refreshes, in_use: bool) -> Option<Instant> {
        let foreseen = self.will_be_drawn(1, now);
        let aim = self.aims.iter_mut().find(|aim| aim.image == image)?;
        if aim.read[1].is_none() {
            (aim.read[1], aim.waits[1]) = (Some(now), in_use);
            aim.middle = foreseen.map(|foreseen| after(foreseen, Some(aim.whole), refreshes)).or(aim.middle);
        }
        let looks_at = aim.middle.filter(|_| aim.waits[1])?.checked_sub(Duration::try_from_secs_f64(self.age_s?).ok()?)?;
        let [earliest, latest] = [EARLIER_AT_MOST_S, FURTHER_AT_MOST_S].map(Duration::from_secs_f64);
        let read = aim.read[1]?;
        Some(looks_at.clamp(read.checked_sub(earliest)?, read + latest))
    }

    fn waits(&self, image: u32) -> bool {
        self.aims.iter().any(|aim| aim.image == image && aim.waits[0])
    }

    fn goes(&mut self, at: Instant) {
        self.shown = Some(self.shown.map_or(at, |last| last.max(at)));
    }

    fn held(&self, looked: Option<i64>) -> Option<Duration> {
        let its_own = self.aims.iter().find(|aim| looked.is_some() && aim.looked == looked);
        let the_last = || self.whole.and_then(|(last, _)| self.aims.iter().find(|aim| aim.image == last));
        its_own.or_else(the_last).map(|aim| aim.held)
    }

    fn shown_at(&mut self, aim: Instant, drawn: Instant, every: Duration) -> Option<Instant> {
        let after = self.shown.map(|last| last + every / 2);
        let mut until = aim;
        while until > drawn + (2 * every).min(HELD_AT_MOST) && after.is_none_or(|after| until > after + every) {
            until -= every;
        }
        while until > drawn && after.is_some_and(|after| until < after) {
            until += every;
        }
        until = until.min(drawn + HELD_AT_MOST);
        let at = until.max(drawn);
        self.goes(at);
        self.told.late += u32::from(until <= drawn);
        let held_s = seconds(drawn, until).max(0.0);
        self.told.held_s += held_s;
        self.told.longest_s = self.told.longest_s.max(held_s);
        (until > drawn).then_some(until)
    }

    fn whole_is_drawn(&mut self, image: u32, drawn: Instant, refreshes: Option<Refreshes>) -> Option<Instant> {
        let aim = refreshes.and_then(|refreshes| Some((self.aims_at(image, None, refreshes)?, refreshes.every())));
        self.was_drawn(0, image, drawn);
        self.one_between = [false, self.one_between[0]];
        let before = self.whole.replace((image, drawn));
        if let Some((last, at)) = before {
            let (steps, step_s) = (image.wrapping_sub(last), seconds(at, drawn));
            if (1..=STEPS_AHEAD).contains(&steps) && (0.0..A_PAUSE_S).contains(&step_s) {
                kept(&mut self.steps_s, step_s / f64::from(steps), KEPT);
            } else if step_s >= A_PAUSE_S {
                (self.steps_s, self.middles_s, self.drawn_after_s, self.ages_s, self.age_s) = Default::default();
            }
        }
        let Some((aim, every)) = aim.filter(|(aim, _)| aim.waits[0]) else {
            self.goes(drawn);
            return None;
        };
        self.told.whole += 1;
        let until = self.shown_at(aim.whole, drawn, every);
        for on_its_way in self.aims.iter_mut().filter(|other| other.image == image) {
            on_its_way.held = until.map_or(Duration::ZERO, |until| until - drawn);
        }
        until
    }

    fn middle_is_drawn(&mut self, drawn: Instant, refreshes: Option<Refreshes>) -> Option<Option<Instant>> {
        let (image, whole) = self.whole?;
        let after_s = seconds(whole, drawn);
        if (0.0..A_PAUSE_S).contains(&after_s) {
            kept(&mut self.middles_s, after_s, KEPT);
        }
        self.was_drawn(1, image, drawn);
        self.one_between[0] = true;
        let every = refreshes?.every();
        let aim = self.aims.iter().find(|aim| aim.image == image).filter(|aim| aim.waits[1])?.middle?;
        self.told.middle += 1;
        Some(self.shown_at(aim, drawn, every))
    }
}

pub(in crate::host) fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = std::env::var(SWITCH).is_ok_and(|value| value.trim() == "1");
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                margin_ms = MARGIN.as_secs_f64() * 1e3,
                "images shown on time: while the mouse turns the camera, each one is meant for the refresh of the screen it will be \
                 ready for, turned by where the mouse is then, and is kept until that refresh; one that comes too late for it is \
                 shown at once, and so are all of them with a mouse at rest or a controller. Not \
                 with vertical sync, a screen that follows the game, generated frames or a window the desktop composes \
                 ({SWITCH}: off unless 1)"
            );
        }
        asked
    })
}

fn now() -> Option<Refreshes> {
    if asked() && TURNS.on() { refreshes::now() } else { None }
}

pub(in crate::host) fn stands() -> bool {
    now().is_some()
}

pub(super) fn takes(image: u32, at: Instant) -> Taken {
    now().and_then(|refreshes| lock(&ON_TIME).takes(image, at, refreshes, mouse::is_in_use())).unwrap_or(Taken::AT_ONCE)
}

pub(super) fn is_read(image: u32, looked: i64, taken: Taken) {
    if asked() {
        lock(&ON_TIME).is_read(image, looked, taken);
    }
}

pub(super) fn middle_looks_at(image: u32) -> Option<Instant> {
    now().and_then(|refreshes| lock(&ON_TIME).middle_looks_at(image, Instant::now(), refreshes, mouse::is_in_use()))
}

pub(in crate::host) fn held(looked: Option<i64>) -> Duration {
    if asked() { lock(&ON_TIME).held(looked).unwrap_or_default() } else { Duration::ZERO }
}

pub(in crate::host) fn waits(image: Option<u32>) -> bool {
    stands() && image.is_some_and(|image| lock(&ON_TIME).waits(image))
}

pub(in crate::host) fn is_drawn(image: Option<u32>, drawn: Instant) -> Option<Instant> {
    let image = image.filter(|_| asked())?;
    lock(&ON_TIME).whole_is_drawn(image, drawn, now())
}

pub(in crate::host) fn middle_is_drawn(drawn: Instant) -> Option<Option<Instant>> {
    if asked() { lock(&ON_TIME).middle_is_drawn(drawn, now()) } else { None }
}

pub(in crate::host) fn middle_goes(at: Instant) {
    if asked() {
        lock(&ON_TIME).goes(at);
    }
}

pub(super) fn taken() -> String {
    if !asked() {
        return String::new();
    }
    let Told { whole, middle, late, held_s, longest_s, read, earlier_s, further_s } = std::mem::take(&mut lock(&ON_TIME).told);
    let every = match now() {
        Some(now) => format!("{:.4} ms each", now.every().as_secs_f64() * 1e3),
        None if !TURNS.on() => "off for now, by turns".to_owned(),
        None => format!("nothing is foreseen of it now, as {}", refreshes::why_not()),
    };
    let each_ms = |sum_s: f64, of: u32| 1e3 * sum_s / f64::from(of.max(1));
    format!(
        "; {whole} of the title's images and {middle} in the middle were each meant for a refresh of the screen ({every}), kept {:.2} ms \
         for it and {:.2} at most, and {late} came too late and were shown at once; the mouse of {read} of them was taken {:.2} ms \
         before they left the processor, or {:.2} ms further than it had gone ({SWITCH})",
        each_ms(held_s, whole + middle),
        1e3 * longest_s,
        each_ms(earlier_s, read),
        each_ms(further_s, read),
    )
}

#[cfg(test)]
mod tests;

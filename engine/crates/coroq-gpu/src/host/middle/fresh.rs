// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::hand_film::{self, Told as Filmed};
use super::next_camera::{self, counters_a_second};
use super::{departs, lock, mouse, notes, on_time, pace};
use crate::diag::turns::Turns;
use crate::host::frame_time::counter;
use crate::presentation::between::{ByHand, Stance};
use crate::presentation::framegen::dlssfg;
use crate::presentation::framewarp;
use crate::presentation::middle_image::{self, SORTED_MOST};
use crate::presentation::upscale::rr;

pub(super) const SWITCH: &str = "COROQ_FRESH_CAMERA";
const GENERATED: &str = "COROQ_FRESH_CAMERA_GENERATED";
const LAST_LOOK: &str = "COROQ_FRESH_CAMERA_LAST_LOOK";
const EYE: &str = "COROQ_FRESH_CAMERA_EYE";
const SHARE: &str = "COROQ_FRESH_CAMERA_SHARE";
const ONWARD: &str = "COROQ_FRESH_CAMERA_ONWARD";
const ONE_CAMERA: &str = "COROQ_FRESH_CAMERA_WHOLE";
const FOR_FRAME_WARP: &str = "COROQ_FRESH_CAMERA_FOR_FRAME_WARP";
const STARTS: &str = "COROQ_VIEW_MARGIN_STARTS";
const EDGE: &str = "COROQ_MIDDLE_IMAGE_EDGE";
const PACE: &str = "COROQ_VIEW_MARGIN_PACE";
const IN_USE: &str = "COROQ_VIEW_MARGIN_IN_USE";
const FAR: &str = "COROQ_VIEW_MARGIN_FAR";
const LATE: &str = "COROQ_VIEW_MARGIN_LATE";
const SLOWS: &str = "COROQ_VIEW_MARGIN_SLOWS";
const QUICKENS: &str = "COROQ_VIEW_MARGIN_QUICKENS";

const KEPT: usize = 4;
const FORGETS: f64 = 0.9;
const EXPLAINED: f64 = 0.5;
const UNEVEN: f64 = 0.004;
const A_CUT: f64 = 0.6;
const LEAST: f64 = 1e-5;
const TAKEN: f64 = 0.1;
const TAKES_IT_ALL_FROM: f64 = 0.8;
const CHANGES_BY: f64 = 1.0 / 3.0;
const WHOLE: f64 = 0.99;
const LETS_GO_BY: f64 = 0.25;
const TELLS: f64 = 2e-3;
const ELSEWHERE_FROM: u32 = 2;
const AT_REST: f64 = 0.02;
const LONGEST_AFTER: f64 = 0.060;
const A_START: f64 = 0.025;
const MOST_OF_A_START: f64 = 0.2;
const STARTS_KEPT: Duration = Duration::from_secs(30);
const LOOKS_ASIDE: f64 = 8.0;
const LOOKS_FAR: f64 = 40.0;
const MOST_FAR: f64 = 40.0;
const AS_FAR_AS_IT_MAY: f32 = 0.01;
static AS_FAR: AtomicU64 = AtomicU64::new(0);
const MOST_ASIDE: f64 = 12.0;
const MOST_AS_IT_SLOWS: f64 = 25.0;
const MOST_AS_IT_QUICKENS: f64 = 30.0;
const COMES_BACK_BY: f64 = 180.0;
const LATER_MS: f64 = 8.0;
const LATEST_MS: f64 = 30.0;
const TURNS_IT: f64 = 0.005;
const IN_USE_FOR: Duration = Duration::from_secs(3);
const COMES_BACK_IN: f64 = 2.0;
const ELSEWHERE: f64 = 1.8e-3;
const RESTS: Duration = Duration::from_secs(2);

static FRESH: Mutex<Fresh> = Mutex::new(Fresh::NEW);
#[cfg(test)]
pub(crate) static STOPS_FOR_TEST: OnceLock<Angles> = OnceLock::new();
#[cfg(test)]
pub(crate) static ARM_FOR_TEST: OnceLock<Arm> = OnceLock::new();
#[cfg(test)]
pub(crate) static OFF_FOR_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HELD_BACK: [AtomicU64; Not::ALL.len()] = [const { AtomicU64::new(0) }; Not::ALL.len()];

type Angles = [f64; 2];
type Arm = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Not {
    AnotherQueue,
    Reconstructed,
    Generated,
    Warped,
    NotTheMouse,
    Unexplained,
    NoMargin,
    Failed,
}

impl Not {
    const ALL: [Not; 8] = [
        Not::AnotherQueue,
        Not::Reconstructed,
        Not::Generated,
        Not::Warped,
        Not::NotTheMouse,
        Not::Unexplained,
        Not::NoMargin,
        Not::Failed,
    ];

    fn said(self) -> &'static str {
        match self {
            Not::AnotherQueue => "another queue of the card had work of the title's",
            Not::Reconstructed => "the ray reconstruction is told the title's own camera",
            Not::Generated => "images are generated",
            Not::Warped => "Frame Warp moves the images",
            Not::NotTheMouse => "the mouse does not turn the view",
            Not::Unexplained => "the camera did not turn as the mouse did",
            Not::NoMargin => "the title looks for nothing beyond the picture",
            Not::Failed => "one of them could not be laid whole",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    No,
    WithTheImageInTheMiddle,
    Always,
}

impl Asked {
    fn by(brought: bool, by_name: bool) -> Asked {
        match (brought, by_name) {
            (false, _) => Asked::No,
            (true, false) => Asked::WithTheImageInTheMiddle,
            (true, true) => Asked::Always,
        }
    }

    fn serves(self, one_is_shown: bool) -> bool {
        match self {
            Asked::No => false,
            Asked::WithTheImageInTheMiddle => one_is_shown,
            Asked::Always => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Laid {
    image: u32,
    read: i64,
    pub(super) at: i64,
    pub(super) by_hand: Angles,
    pub(super) arm: Arm,
    held: bool,
    whole: f64,
    radians: Angles,
    looks: Angles,
    kept: bool,
}

#[derive(Clone, Copy)]
struct Stood {
    looks: Angles,
    moved: Angles,
}

#[derive(Clone, Copy)]
struct Guessed {
    image: u32,
    at: i64,
    radians: Angles,
    to_come: Angles,
}

struct Told {
    images: u32,
    ms: f64,
    degrees: f64,
    most: f64,
    swung: f64,
    farthest: f64,
    between: u32,
    between_ms: f64,
    at_the_edge: u32,
    short_by: f64,
    between_held: u32,
    between_short_by: f64,
    in_part: u32,
    parts: f64,
    kept: u32,
    waited: u32,
    elsewhere: u32,
    elsewhere_by: f64,
    quickened: u32,
    begun_without: u32,
    left_whole: u32,
    refused_first: u32,
    turned_after: u32,
    refused_after: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Begun {
    image: u32,
    told: bool,
}

struct Fresh {
    tried: Option<Laid>,
    laid: [Option<Laid>; 2],
    between: Option<Laid>,
    guessed: Option<Guessed>,
    beyond: VecDeque<(u32, [f64; 4])>,
    will_turn: Option<(u32, Angles)>,
    shown_after: f64,
    starts: [Option<(Instant, f64)>; 2],
    in_use: Option<Instant>,
    quickened: [Option<Instant>; 2],
    own: Option<Angles>,
    stopped: Angles,
    refused: [u32; 2],
    begun_without: Option<Begun>,
    refused_first: Option<u32>,
    by_share: bool,
    share: Angles,
    went: Angles,
    onward: bool,
    unexplained: f64,
    turned: f64,
    rests: Option<(Instant, Not)>,
    told: Told,
}

fn size([heading, pitch]: Angles) -> f64 {
    heading.hypot(pitch)
}

fn turned_from(from: Angles, to: Angles) -> Angles {
    let turn = std::f64::consts::TAU;
    [(to[0] - from[0] + 0.5 * turn).rem_euclid(turn) - 0.5 * turn, to[1] - from[1]]
}

fn within([left, right, up, down]: [f64; 4], turned: Angles) -> Angles {
    let sides = [[right, left], [down, up]];
    from_fn(|n| turned[n].clamp(-sides[n][0], sides[n][1]))
}

type Looked = ([f64; 4], Option<[f64; 4]>);

impl Told {
    const NONE: Told = Told {
        images: 0,
        ms: 0.0,
        degrees: 0.0,
        most: 0.0,
        swung: 0.0,
        farthest: 0.0,
        between: 0,
        between_ms: 0.0,
        at_the_edge: 0,
        short_by: 0.0,
        between_held: 0,
        between_short_by: 0.0,
        in_part: 0,
        parts: 0.0,
        kept: 0,
        waited: 0,
        elsewhere: 0,
        elsewhere_by: 0.0,
        quickened: 0,
        begun_without: 0,
        left_whole: 0,
        refused_first: 0,
        turned_after: 0,
        refused_after: 0,
    };

    fn of_those_that_quickened(&self) -> String {
        match self.quickened {
            0 => String::new(),
            quickened => format!("; it looked further for a hand that quickened in {quickened} images ({QUICKENS})"),
        }
    }

    fn of_the_parts(&self) -> String {
        match self.in_part {
            0 => String::new(),
            in_part => format!(
                "; in {in_part} of them by {:.0} % of the hand, as the title's own camera took no more of it ({SHARE})",
                100.0 * self.parts / f64::from(in_part)
            ),
        }
    }

    fn of_those_kept(&self) -> String {
        match self.kept {
            0 => String::new(),
            kept => format!("; in {kept} of all these the view was kept from going back while the hand went on ({ONWARD})"),
        }
    }

    fn of_those_begun_without(&self) -> String {
        match self.begun_without {
            0 => String::new(),
            begun => format!(
                "; {begun} had begun with the title's own camera when the mouse could turn it, {} of them left with it to their end \
                 ({ONE_CAMERA})",
                self.left_whole
            ),
        }
    }

    fn of_those_refused(&self) -> String {
        match (self.refused_first, self.refused_after) {
            (0, 0) => String::new(),
            (first, after) => format!(
                "; {first} had a list refused before the mouse turned any, {} of them turned after it all the same, and {after} lists \
                 were refused once theirs was turned",
                self.turned_after
            ),
        }
    }

    fn of_the_last_looks(&self) -> String {
        match self.waited {
            0 => String::new(),
            waited => format!(
                "; {waited} in the middle waited to see where the hand went, {} placed again {:.2} degrees from where it was going \
                 ({LAST_LOOK})",
                self.elsewhere,
                self.elsewhere_by / f64::from(self.elsewhere.max(1))
            ),
        }
    }
}

impl Guessed {
    fn is_worth_a_look(&self) -> bool {
        size(self.to_come) > ELSEWHERE
    }

    fn off(&self, went: Angles) -> f64 {
        size(from_fn(|n| went[n] - self.radians[n]))
    }
}

impl Fresh {
    const NEW: Fresh = Fresh {
        tried: None,
        laid: [None; 2],
        between: None,
        guessed: None,
        beyond: VecDeque::new(),
        will_turn: None,
        shown_after: 0.0,
        starts: [None; 2],
        in_use: None,
        quickened: [None; 2],
        own: None,
        stopped: [0.0; 2],
        refused: [0; 2],
        begun_without: None,
        refused_first: None,
        by_share: true,
        share: [1.0; 2],
        went: [0.0; 2],
        onward: true,
        unexplained: 0.0,
        turned: 0.0,
        rests: None,
        told: Told::NONE,
    };

    fn looks_beyond(&mut self, image: u32, sides: [f32; 4]) -> bool {
        let first = self.beyond(image).is_none();
        self.beyond.retain(|(of, _)| *of != image);
        if self.beyond.len() == KEPT {
            self.beyond.pop_front();
        }
        self.beyond.push_back((image, sides.map(|degrees| f64::from(degrees).to_radians())));
        first
    }

    fn beyond(&self, image: u32) -> Option<[f64; 4]> {
        self.beyond.iter().find(|(of, _)| *of == image).map(|(_, sides)| *sides)
    }

    fn learns(&mut self, before: &Stance, now: &Stance, by_hand: Angles) {
        let step = turned_from(before.looks(), now.looks());
        if size(step) > A_CUT {
            (self.own, self.stopped, self.refused) = (None, [0.0; 2], [0; 2]);
            (self.share, self.went) = ([1.0; 2], [0.0; 2]);
            return;
        }
        let refused = |n: usize| by_hand[n].abs() > LEAST && step[n].abs() < TAKEN * by_hand[n].abs();
        self.stopped = from_fn(|n| if refused(n) { by_hand[n].signum() } else { 0.0 });
        let again = |n: usize| if refused(n) { self.refused[n].saturating_add(1) } else { 0 };
        self.refused = from_fn(|n| if by_hand[n].abs() > TELLS { again(n) } else { self.refused[n] });
        for n in (0..2).filter(|&n| by_hand[n].abs() > TELLS) {
            let (taken, before) = ((step[n] / by_hand[n] / TAKES_IT_ALL_FROM).clamp(0.0, 1.0), self.part(n, by_hand[n]));
            self.share[n] = taken.clamp(before - CHANGES_BY, before + CHANGES_BY);
            self.went[n] = by_hand[n].signum();
        }
        let own = [step[0] - by_hand[0], step[1] - by_hand[1]];
        if let Some(before) = self.own.replace(own) {
            self.unexplained = FORGETS * self.unexplained + size([own[0] - before[0], own[1] - before[1]]);
            self.turned = FORGETS * self.turned + size(by_hand);
        }
    }

    fn turns_as_the_mouse(&self) -> bool {
        self.unexplained <= EXPLAINED * self.turned + UNEVEN
    }

    fn part(&self, n: usize, by_hand: f64) -> f64 {
        let elsewhere = self.refused[0] >= ELSEWHERE_FROM && (n == 0 || self.refused[1] > 0);
        match self.by_share {
            true if elsewhere || by_hand * self.went[n] > 0.0 => self.share[n],
            false if elsewhere || by_hand * self.stopped[n] > 0.0 => 0.0,
            _ => 1.0,
        }
    }

    fn as_taken(&self, by_hand: Angles) -> Angles {
        from_fn(|n| by_hand[n] * self.part(n, by_hand[n]))
    }

    fn shown_lately(&mut self, follows: bool) -> f64 {
        self.shown_after = if follows { self.shown_after } else { 0.0 };
        self.shown_after
    }

    fn goes_on(&self, own: Angles, taken: Angles, whole: Angles, stood: Option<Stood>) -> Angles {
        let Some(Stood { looks, moved }) = stood.filter(|_| self.onward) else { return taken };
        let there = turned_from(own, looks);
        from_fn(|n| {
            let way = moved[n].signum();
            let back = (there[n] - taken[n]) * way;
            if moved[n].abs() <= TELLS || back <= 0.0 {
                return taken[n];
            }
            let kept = if self.stopped[n] * way > 0.0 { 1.0 - LETS_GO_BY } else { 1.0 };
            (taken[n] + kept * back * way).clamp(whole[n].min(taken[n]).min(0.0), whole[n].max(taken[n]).max(0.0))
        })
    }

    fn starts(&self, now: Instant) -> Angles {
        self.starts.map(|start| start.filter(|(at, _)| now.saturating_duration_since(*at) < STARTS_KEPT).map_or(0.0, |(_, by)| by))
    }

    fn may_turn(&mut self, image: u32, [so_far, will_turn]: [Angles; 2], now: Option<Instant>) -> [f64; 4] {
        self.will_turn = Some((image, will_turn));
        let starts = now.filter(|_| size(will_turn) < AT_REST).map_or([0.0; 2], |now| self.starts(now));
        let [[left, right], [up, down]]: [[f64; 2]; 2] =
            from_fn(|n| [1.0, -1.0].map(|way| (way * so_far[n]).max(way * will_turn[n]).max(starts[n])));
        [left, right, up, down]
    }

    fn aside(&mut self, turns: bool, by: f64, now: Instant) -> f64 {
        self.in_use = if turns { Some(now) } else { self.in_use };
        let left_for = self.in_use.map(|used| now.saturating_duration_since(used).saturating_sub(IN_USE_FOR));
        left_for.map_or(0.0, |left_for| by * (1.0 - left_for.as_secs_f64() / COMES_BACK_IN).max(0.0))
    }

    fn quickened(&mut self, quickens: Option<f64>, by: f64, now: Instant) -> [f64; 2] {
        if let Some(side) = quickens {
            self.quickened[usize::from(side < 0.0)] = Some(now);
            self.told.quickened += 1;
        }
        self.quickened.map(|last| {
            let since = last.map(|last| now.saturating_duration_since(last).as_secs_f64());
            since.map_or(0.0, |since| (by - COMES_BACK_BY.to_radians() * since).max(0.0))
        })
    }

    fn starts_by(&mut self, image: u32, by_hand: Angles, now: Instant) {
        let from_rest = self.will_turn.is_some_and(|(of, will_turn)| of == image && size(will_turn) < AT_REST);
        let lately = self.starts(now);
        for n in (0..2).filter(|_| from_rest) {
            let by = by_hand[n].abs().min(MOST_OF_A_START);
            if by > A_START && by >= lately[n] {
                self.starts[n] = Some((now, by));
            }
        }
    }

    fn of(&self, image: u32) -> Option<Laid> {
        self.laid.into_iter().flatten().find(|laid| laid.image == image)
    }

    fn had_begun_without(&self, image: u32) -> bool {
        self.begun_without.is_some_and(|begun| begun.image == image)
    }

    fn begins_without(&mut self, image: u32) {
        if self.of(image).is_none() && !self.had_begun_without(image) {
            self.begun_without = Some(Begun { image, told: false });
        }
    }

    fn a_list_was_refused(&mut self, image: u32) {
        match self.of(image) {
            Some(laid) => self.told.refused_after += u32::from(laid.by_hand != [0.0; 2]),
            None if self.refused_first == Some(image) || self.had_begun_without(image) => {}
            None => {
                self.refused_first = Some(image);
                self.told.refused_first += 1;
            }
        }
    }

    fn could_be_turned_now(&mut self, stays: bool) {
        if let Some(Begun { told: told @ false, .. }) = &mut self.begun_without {
            *told = true;
            self.told.begun_without += 1;
            self.told.left_whole += u32::from(stays);
        }
    }

    fn last_shown(&self, image: u32) -> Option<Laid> {
        let before = image.wrapping_sub(1);
        self.between.filter(|between| between.image == before).or_else(|| self.of(before))
    }

    fn tries(&mut self, image: u32, beyond: [f64; 4], arm: Arm, since: mouse::Since, (own, stood): (Angles, Option<Stood>)) -> Laid {
        let mouse::Since { read, at, radians } = since;
        let reached = within(beyond, radians);
        let held = reached != radians;
        self.told.at_the_edge += u32::from(held);
        self.told.short_by += size(from_fn(|n| radians[n] - reached[n])).to_degrees();
        let taken = self.as_taken(reached);
        let by_hand = self.goes_on(own, taken, reached, stood);
        let kept = by_hand != taken;
        let by_hand = if size(by_hand) < LEAST { [0.0; 2] } else { by_hand };
        let looks = from_fn(|n| own[n] + by_hand[n]);
        *self.tried.insert(Laid { image, read, at, by_hand, arm, held, whole: size(reached), radians, looks, kept })
    }

    fn is_laid(&mut self) -> Option<u32> {
        let laid = self.tried.take()?;
        let degrees = size(laid.by_hand).to_degrees();
        self.told.turned_after += u32::from(self.refused_first == Some(laid.image) && laid.by_hand != [0.0; 2]);
        self.told.images += 1;
        self.told.ms += ms(laid.at - laid.read);
        self.told.degrees += degrees;
        self.told.most = self.told.most.max(degrees);
        let swung = 1e2 * size(laid.by_hand) * size([laid.arm[0].hypot(laid.arm[1]), laid.arm[2]]);
        self.told.swung += swung;
        self.told.farthest = self.told.farthest.max(swung);
        self.told.kept += u32::from(laid.kept);
        let part = size(laid.by_hand) / laid.whole.max(LEAST);
        if laid.whole > TELLS && part < WHOLE {
            self.told.in_part += 1;
            self.told.parts += part;
        }
        self.laid = [Some(laid), self.laid[0]];
        Some(laid.image)
    }

    fn goes_between(&mut self, laid: Laid, (beyond, looked): Looked, since: mouse::Since, by_next: Angles, step: Angles) -> ByHand {
        let half = by_next.map(|by| 0.5 * by);
        let as_shown: Angles = from_fn(|n| half[n].abs().max((laid.by_hand[n] + half[n]).abs()));
        let reached = match looked {
            Some(_) => since.radians,
            None => within(from_fn(|side| beyond[side].max(as_shown[side / 2])), since.radians),
        };
        let [turned, goes] = [reached, half].map(|by| self.as_taken(by));
        let own = from_fn(|n| laid.looks[n] - laid.by_hand[n] + 0.5 * step[n]);
        let (taken, all) = (from_fn(|n| turned[n] - goes[n]), from_fn(|n| reached[n] - half[n]));
        let stood = Stood { looks: laid.looks, moved: from_fn(|n| since.radians[n] - laid.radians[n]) };
        let half_way = self.goes_on(own, taken, all, Some(stood));
        self.between = Some(Laid {
            image: laid.image,
            read: since.read,
            at: since.at,
            by_hand: half_way,
            arm: laid.arm,
            held: reached != since.radians,
            whole: size(reached),
            radians: since.radians,
            looks: from_fn(|n| own[n] + half_way[n]),
            kept: half_way != taken,
        });
        let sorted = self.as_taken(within(beyond, since.radians));
        let by_next = self.as_taken(by_next);
        ByHand { drawn: laid.by_hand, half_way, sorted, by_next, arm: laid.arm, looked, ..ByHand::NONE }
    }

    fn between_was_not_shown(&mut self, image: u32) {
        self.between = self.between.filter(|between| between.image != image);
    }

    fn was_shown_at(&mut self, image: u32, looks: Angles) {
        self.between.iter_mut().filter(|between| between.image == image).for_each(|between| between.looks = looks);
    }
}

fn ticks(seconds: f64) -> i64 {
    (seconds * counters_a_second() as f64) as i64
}

fn counted(at: Instant) -> i64 {
    let now = Instant::now();
    counter() + ticks(at.saturating_duration_since(now).as_secs_f64()) - ticks(now.saturating_duration_since(at).as_secs_f64())
}

fn ms(ticks: i64) -> f64 {
    ticks as f64 * 1e3 / counters_a_second() as f64
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = Asked::by(middle_image::brings(SWITCH) && super::moves(), middle_image::asked_by_name(SWITCH));
        if asked != Asked::No {
            tracing::info!(
                target: "coroq_gpu::host",
                always = asked == Asked::Always,
                "while an image is shown in the middle, the camera of each image is turned by what the mouse did since the title \
                 read it, as its first list goes to the card, and that of the image in the middle by what it did until then \
                 ({SWITCH}=0: never; 1: without such an image too)"
            );
        }
        asked
    })
}

pub(super) fn fresh_camera_asked() -> bool {
    asked() != Asked::No
}

pub(super) fn goes_without_the_middle() -> bool {
    asked() == Asked::Always
}

pub(super) fn fresh_camera_on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    #[cfg(test)]
    if OFF_FOR_TEST.load(Relaxed) {
        return false;
    }
    asked().serves(middle_image::shown() || on_time::stands() || takes_the_place_of_frame_warp()) && TURNS.on()
}

fn takes_the_place_of_frame_warp() -> bool {
    stands_in_for_frame_warp() && notes::are_whole()
}

pub(super) fn needs_the_notes() -> bool {
    stands_in_for_frame_warp() && !rr::expected()
}

fn stands_in_for_frame_warp() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(FOR_FRAME_WARP);
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var(FOR_FRAME_WARP).is_ok_and(|value| matches!(value.trim(), "1" | "on" | "true"));
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "frame warp: while it rests in third person, the camera of each image is turned by the mouse as its first list goes to \
                 the card, without an image in the middle too ({FOR_FRAME_WARP}: off unless 1)"
            );
        }
        asked
    });
    asked && TURNS.on() && framewarp::rests_in_third_person()
}

fn looks_for_a_start() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(STARTS);
    let asked = *ASKED.get_or_init(|| {
        let asked = middle_image::brings(STARTS);
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "view margin: while the mouse rests, the title looks as far beyond the picture as its quickest start of the last {} \
                 seconds went before the title looked again, {:.0} degrees at most ({STARTS}: 2 degrees unless 1)",
                STARTS_KEPT.as_secs(),
                MOST_OF_A_START.to_degrees()
            );
        }
        asked
    });
    asked && TURNS.on()
}

fn degrees_aside(said: Option<&str>) -> [f64; 2] {
    let mut said = said.unwrap_or_default().split(',').map(|one| one.trim().parse::<f64>().ok().filter(|degrees| degrees.is_finite()));
    [LOOKS_ASIDE, 0.0].map(|unless| said.next().flatten().unwrap_or(unless).clamp(0.0, MOST_ASIDE))
}

fn looks_aside() -> f64 {
    static ASKED: OnceLock<[f64; 2]> = OnceLock::new();
    static TURNS: Turns = Turns::of(IN_USE);
    let [degrees, in_the_other_turns] = *ASKED.get_or_init(|| {
        let [degrees, in_the_other_turns] = degrees_aside(std::env::var(IN_USE).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            "view margin: while the mouse turns the view, and for {} seconds after, the title looks {degrees} degrees beyond the left \
             and the right of the picture at least, for the hand that starts again ({IN_USE}=<degrees>, 0: only as far as the hand goes; \
             <degrees>,<degrees>: the second in the turns without it, now {in_the_other_turns})",
            IN_USE_FOR.as_secs()
        );
        [degrees, in_the_other_turns]
    });
    (if TURNS.on() { degrees } else { in_the_other_turns }).to_radians()
}

fn number(said: Option<&str>, unless: f64, [least, most]: [f64; 2]) -> f64 {
    let said = said.and_then(|said| said.trim().parse::<f64>().ok()).filter(|number| number.is_finite());
    said.unwrap_or(unless).clamp(least, most)
}

fn later_by(said: Option<&str>) -> f64 {
    number(said, LATER_MS, [0.0, LATEST_MS])
}

fn may_come_later() -> f64 {
    static ASKED: OnceLock<f64> = OnceLock::new();
    static TURNS: Turns = Turns::of(LATE);
    let ms = *ASKED.get_or_init(|| {
        let ms = later_by(std::env::var(LATE).ok().as_deref());
        if ms > 0.0 {
            tracing::info!(
                target: "coroq_gpu::host",
                "view margin: the title looks as far as the hand goes in {ms} ms more than the images before took to follow it, for one \
                 that comes later ({LATE}=<ms>, 0: as the images before)"
            );
        }
        ms
    });
    if TURNS.on() { ms / 1e3 } else { 0.0 }
}

fn looks_as_it_slows() -> f64 {
    static ASKED: OnceLock<f64> = OnceLock::new();
    static TURNS: Turns = Turns::of(SLOWS);
    let degrees = *ASKED.get_or_init(|| {
        let degrees = number(std::env::var(SLOWS).ok().as_deref(), 0.0, [0.0, MOST_AS_IT_SLOWS]);
        if degrees > 0.0 {
            tracing::info!(
                target: "coroq_gpu::host",
                "view margin: where the hand slows, starts or changes sides, the title looks {degrees} degrees beyond the left and the \
                 right of the picture at least ({SLOWS}=<degrees>, 0: as while the mouse is in use)"
            );
        }
        degrees
    });
    if degrees > 0.0 && TURNS.on() && mouse::slows() { degrees.to_radians() } else { 0.0 }
}

fn looks_as_it_quickens() -> f64 {
    static ASKED: OnceLock<f64> = OnceLock::new();
    static TURNS: Turns = Turns::of(QUICKENS);
    let degrees = *ASKED.get_or_init(|| {
        let degrees = number(std::env::var(QUICKENS).ok().as_deref(), 0.0, [0.0, MOST_AS_IT_QUICKENS]);
        if degrees > 0.0 {
            tracing::info!(
                target: "coroq_gpu::host",
                "view margin: where the hand quickens all at once, the title looks {degrees} degrees at least beyond the side it goes to, \
                 and {COMES_BACK_BY} degrees a second less after ({QUICKENS}=<degrees>, 0: as the hand went until then)"
            );
        }
        degrees
    });
    if TURNS.on() { degrees.to_radians() } else { 0.0 }
}

pub fn middle_image_stays_within() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(EDGE);
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var(EDGE).map_or(true, |value| value.trim() != "0");
        if !asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle may show what the title did not look for: the hand is counted from when the title looks, not \
                 from when it read it, and the corners of the view are not ({EDGE}=0)"
            );
        }
        asked
    });
    asked && TURNS.on()
}

fn hand_is_known() -> mouse::Known {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(PACE);
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var(PACE).map_or(true, |value| value.trim() != "0");
        if !asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "view margin: what the hand did since the mouse last told it is not counted in how far the title looks ({PACE}=0)"
            );
        }
        asked
    });
    if asked && TURNS.on() { mouse::Known::AtItsLastWord } else { mouse::Known::Now }
}

pub fn fresh_camera_will_turn() -> Option<[f64; 4]> {
    if !fresh_camera_on() {
        return None;
    }
    if refused().is_some() {
        if !middle_goes_as_far_as_the_hand() {
            return None;
        }
        lock(&FRESH).shown_after = 0.0;
    }
    let image = pace::now();
    let all_of_it = middle_image_stays_within();
    let after_read = lock(&FRESH).shown_lately(all_of_it && middle_image::follows());
    let shown = mouse::Shown { step: pace::a_step_lately(image), after_read, later: may_come_later() };
    let [so_far, shown] = mouse::will_turn(image, shown, hand_is_known());
    let will_turn = if all_of_it { [so_far, shown] } else { [[0.0; 2], from_fn(|n| shown[n] - so_far[n])] };
    let (now, aside, as_it_slows) = (Instant::now(), looks_aside(), looks_as_it_slows());
    let as_it_quickens = looks_as_it_quickens();
    let quickens = if as_it_quickens > 0.0 { mouse::quickens() } else { None };
    let mut fresh = lock(&FRESH);
    let [left, right, up, down] = fresh.may_turn(image, will_turn, looks_for_a_start().then_some(now));
    let aside = fresh.aside(size(will_turn[1]) > TURNS_IT, aside, now).max(as_it_slows);
    let quickened = fresh.quickened(quickens, as_it_quickens, now);
    let sides = [left.max(aside).max(quickened[0]), right.max(aside).max(quickened[1]), up, down];
    hand_film::tells(image, Filmed::Wanted, || sides.map(f64::to_degrees));
    Some(sides)
}

fn degrees_far(said: Option<&str>) -> f64 {
    number(said, LOOKS_FAR, [SORTED_MOST, MOST_FAR])
}

pub fn title_looks_at_most() -> f32 {
    static ASKED: OnceLock<f64> = OnceLock::new();
    static TURNS: Turns = Turns::of(FAR);
    let degrees = *ASKED.get_or_init(|| {
        let degrees = degrees_far(std::env::var(FAR).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            "view margin: where the mouse turns the view fast, the title looks as far as {degrees} degrees beyond the side it turns to \
             ({FAR}=<degrees>, {SORTED_MOST}: as with a controller)"
        );
        degrees
    });
    (if TURNS.on() { degrees } else { SORTED_MOST }) as f32
}

pub fn title_looks_beyond(sides: [f32; 4]) {
    if super::asked() || fresh_camera_on() {
        let as_far = sides.into_iter().fold(0.0, f32::max) >= title_looks_at_most() - AS_FAR_AS_IT_MAY;
        let image = pace::now();
        let first = lock(&FRESH).looks_beyond(image, sides);
        AS_FAR.fetch_add(u64::from(as_far && first), Relaxed);
        if first {
            let [left, right, up, down] = sides.map(f64::from);
            hand_film::tells(image, Filmed::Looked, || [counter() as f64, left, right, up, down]);
        }
    }
}

fn middle_goes_as_far_as_the_hand() -> bool {
    const HAND: &str = "COROQ_VIEW_MARGIN_HAND";
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(HAND);
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var(HAND).map_or(true, |value| value.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            asked,
            "view margin: where the mouse is not read once more, with Frame Warp, images generated or their rays rebuilt, the title \
             looks as far as the mouse will have turned the image in the middle too ({HAND}=0: as far as its own last turn says)"
        );
        asked
    });
    asked && TURNS.on() && middle_image_stays_within() && middle_image::follows() && mouse::turns_the_view()
}

fn the_generator_follows() -> bool {
    static ASKED: OnceLock<Option<dlssfg::WithTheMouse>> = OnceLock::new();
    static TURNS: Turns = Turns::of(GENERATED);
    let asked = *ASKED.get_or_init(|| {
        let asked = dlssfg::WithTheMouse::asked_by(std::env::var(GENERATED).ok().as_deref());
        if let Some(with) = asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the camera turned by the mouse: with images generated by {}, the generator is told each image from where it is shown \
                 ({GENERATED}=dlss-2x: DLSS at 2x alone; dlss: DLSS at any multiple; 1: FSR and XeSS too; 0: the mouse as the title \
                 read it)",
                with.said()
            );
        }
        asked
    });
    asked.is_some_and(|with| TURNS.on() && dlssfg::follows_the_mouse(with))
}

fn refused() -> Option<Not> {
    let all = [
        (rr::expected(), Not::Reconstructed),
        (crate::host::images_are_generated() && !the_generator_follows(), Not::Generated),
        (framewarp::moves_images(), Not::Warped),
        (!mouse::turns_the_view(), Not::NotTheMouse),
    ];
    all.into_iter().find(|(refused, _)| *refused).map(|(_, why)| why)
}

fn stands_back() -> Option<Not> {
    refused().or_else(|| {
        let fresh = lock(&FRESH);
        let rests = fresh.rests.filter(|(until, _)| Instant::now() < *until).map(|(_, why)| why);
        rests.or_else(|| (!fresh.turns_as_the_mouse()).then_some(Not::Unexplained))
    })
}

pub(in crate::host) fn mouse_is_read_again() -> bool {
    fresh_camera_on() && refused().is_none()
}

pub(super) fn reads_the_mouse_again() -> bool {
    fresh_camera_on() && stands_back().is_none()
}

fn held_back(image: u32) -> Result<[f64; 4], Not> {
    if let Some(why) = stands_back() {
        return Err(why);
    }
    lock(&FRESH).beyond(image).filter(|sides| sides.iter().any(|side| *side > 0.0)).ok_or(Not::NoMargin)
}

pub(super) fn eye_goes_round() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(EYE);
    let asked = *ASKED.get_or_init(|| {
        let asked = middle_image::brings(EYE);
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the camera turned by the mouse: its eye goes round what the title turns it around, as far as the title's own cameras \
                 show it to be, in place of turning where it stands ({EYE}=0: where it stands)"
            );
        }
        asked
    });
    asked && TURNS.on()
}

fn one_camera_an_image() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(ONE_CAMERA);
    let asked = *ASKED.get_or_init(|| !matches!(std::env::var(ONE_CAMERA).as_deref().map(str::trim), Ok("0" | "off" | "false" | "no")));
    asked && TURNS.on()
}

pub(super) fn begins_without(image: u32) {
    lock(&FRESH).begins_without(image);
}

pub(super) fn a_list_was_refused(image: u32) {
    lock(&FRESH).a_list_was_refused(image);
}

pub(super) fn turns(image: u32, own: &Stance, arm: Arm) -> Option<Laid> {
    if !fresh_camera_on() {
        begins_without(image);
        return None;
    }
    if let Some(laid) = lock(&FRESH).of(image) {
        return Some(laid);
    }
    let had_begun = lock(&FRESH).had_begun_without(image);
    if had_begun {
        let (stays, now) = (one_camera_an_image(), held_back(image));
        if now.is_ok() {
            lock(&FRESH).could_be_turned_now(stays);
        }
        if stays {
            stays_as_it_is(image, now.map_err(stood_back).err());
            return None;
        }
    }
    let turned = turned_by_the_mouse(image, own, arm);
    if turned.is_none() {
        begins_without(image);
    }
    turned
}

fn stood_back(why: Not) -> Not {
    HELD_BACK[why as usize].fetch_add(1, Relaxed);
    why
}

fn stays_as_it_is(image: u32, why: Option<Not>) {
    hand_film::tells(image, Filmed::NotTurned, || [counter() as f64, why.map_or(Not::ALL.len(), |why| why as usize) as f64]);
}

fn turned_by_the_mouse(image: u32, own: &Stance, arm: Arm) -> Option<Laid> {
    let beyond = held_back(image).map_err(|why| stays_as_it_is(image, Some(stood_back(why)))).ok()?;
    let (sent, now) = (Instant::now(), counter());
    let taken = on_time::takes(image, sent);
    let since = mouse::since(image, now - ticks(taken.earlier_s))?;
    on_time::is_read(image, since.at, on_time::Taken { earlier_s: ms(now - since.at) / 1e3 });
    departs::mouse_is_read();
    #[cfg(test)]
    let arm = ARM_FOR_TEST.get().copied().unwrap_or(arm);
    let arm = if eye_goes_round() { arm } else { [0.0; 3] };
    let last = lock(&FRESH).last_shown(image);
    let stood = last.map(|last| Stood { looks: last.looks, moved: mouse::went(last.at, since.at) });
    let mut fresh = lock(&FRESH);
    fresh.starts_by(image, since.radians, sent);
    let laid = fresh.tries(image, beyond, arm, since, (own.looks(), stood));
    drop(fresh);
    hand_film::tells(image, Filmed::Turned, || {
        let (left, stood) = departs::left();
        let left = left.map_or(f64::NAN, |left| counted(left) as f64);
        let [[own_x, own_y], [hand_x, hand_y], [by_x, by_y]] =
            [own.looks(), laid.radians, laid.by_hand].map(|turned| turned.map(f64::to_degrees));
        [left, 1e3 * stood.as_secs_f64(), laid.at as f64, own_x, own_y, hand_x, hand_y, by_x, by_y]
    });
    Some(laid)
}

pub(super) fn is_laid() -> Option<u32> {
    lock(&FRESH).is_laid()
}

pub(super) fn rests() {
    HELD_BACK[Not::Failed as usize].fetch_add(1, Relaxed);
    lock(&FRESH).rests = Some((Instant::now() + RESTS, Not::Failed));
}

pub(super) fn another_queue_works() {
    if fresh_camera_asked() {
        lock(&FRESH).rests = Some((Instant::now() + RESTS, Not::AnotherQueue));
    }
}

pub(super) fn laid(image: u32) -> Option<Laid> {
    if fresh_camera_asked() { lock(&FRESH).of(image) } else { None }
}

pub(super) fn between(image: u32, [from, to]: [&Stance; 2], by_next: Angles, seconds: f64) -> ByHand {
    let beyond = {
        let mut fresh = lock(&FRESH);
        fresh.guessed = None;
        fresh.beyond(image)
    };
    let looked = beyond.filter(|_| middle_image_stays_within());
    let Some(laid) = laid(image) else { return ByHand { looked, ..ByHand::NONE } };
    let as_drawn = ByHand { drawn: laid.by_hand, arm: laid.arm, looked, ..ByHand::NONE };
    let at = on_time::middle_looks_at(image).map_or_else(|| laid.at + ticks(0.5 * seconds), |at| counted(at).max(laid.at));
    let Some(since) = mouse::since(image, at) else { return as_drawn };
    let so_far = mouse::since(image, at.min(counter())).map_or(since.radians, |so_far| so_far.radians);
    #[cfg(test)]
    let since = gone_too_far_for_test(image, since);
    let mut fresh = lock(&FRESH);
    let Some(beyond) = beyond else { return as_drawn };
    let to_come = from_fn(|n| since.radians[n] - so_far[n]);
    fresh.guessed = Some(Guessed { image, at, radians: since.radians, to_come });
    fresh.starts_by(image, since.radians, Instant::now());
    let step = turned_from(from.looks(), to.looks());
    let by_hand = fresh.goes_between(laid, (beyond, looked), since, by_next, step);
    drop(fresh);
    hand_film::tells(image, Filmed::Between, || {
        let [[goes_x, goes_y], [went_x, went_y], [next_x, next_y], [steps_x, steps_y]] =
            [since.radians, by_hand.half_way, by_next, step].map(|turned| turned.map(f64::to_degrees));
        [counter() as f64, since.at as f64, goes_x, goes_y, went_x, went_y, next_x, next_y, steps_x, steps_y]
    });
    by_hand
}

#[cfg(test)]
fn gone_too_far_for_test(image: u32, since: mouse::Since) -> mouse::Since {
    static GUESSED: AtomicU64 = AtomicU64::new(0);
    match STOPS_FOR_TEST.get() {
        Some(by) if GUESSED.swap(image.into(), Relaxed) != u64::from(image) => {
            mouse::Since { radians: from_fn(|n| since.radians[n] + by[n]), ..since }
        }
        _ => since,
    }
}

fn looks_once_more() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(LAST_LOOK);
    let asked = *ASKED.get_or_init(|| {
        let asked = middle_image::brings(LAST_LOOK);
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the camera turned by the mouse: while the hand moves, the image in the middle stands ready until just before the \
                 card has room for it, and is placed again if the hand did not go where it was going ({LAST_LOOK}=0: never)"
            );
        }
        asked
    });
    asked && TURNS.on()
}

pub(super) fn waits_for_the_hand() -> bool {
    looks_once_more() && lock(&FRESH).guessed.is_some_and(|guessed| guessed.is_worth_a_look())
}

pub(super) fn hand_went_elsewhere() -> bool {
    let Some(guessed) = lock(&FRESH).guessed else { return false };
    let off = mouse::since(guessed.image, guessed.at).map_or(0.0, |since| guessed.off(since.radians));
    let (mut fresh, elsewhere) = (lock(&FRESH), off > ELSEWHERE);
    fresh.told.waited += 1;
    if elsewhere {
        fresh.told.elsewhere += 1;
        fresh.told.elsewhere_by += off.to_degrees();
    }
    elsewhere
}

pub(super) fn hand_between(image: u32) -> Option<i64> {
    lock(&FRESH).between.filter(|between| between.image == image).map(|between| between.at)
}

pub(super) fn between_as_placed() -> Option<Laid> {
    lock(&FRESH).between
}

pub(super) fn between_stays_as_placed(before: Option<Laid>) {
    lock(&FRESH).between = before;
}

pub(super) fn between_was_not_shown(image: u32) {
    lock(&FRESH).between_was_not_shown(image);
}

pub(super) fn between_is_drawn(image: u32, stance: Option<&Stance>, short_by: f64) {
    let mut fresh = lock(&FRESH);
    stance.into_iter().for_each(|stance| fresh.was_shown_at(image, stance.looks()));
    if let Some(between) = fresh.between.filter(|between| between.image == image) {
        let after = ms(between.at - between.read);
        fresh.told.between += 1;
        fresh.told.between_ms += after;
        fresh.told.between_held += u32::from(between.held);
        fresh.told.kept += u32::from(between.kept);
        fresh.shown_after = (0.95 * fresh.shown_after).max(1e-3 * after).min(LONGEST_AFTER);
    }
    fresh.told.between_held += u32::from(short_by > 0.0);
    fresh.told.between_short_by += short_by;
    let held = fresh.between.is_some_and(|between| between.image == image && between.held);
    drop(fresh);
    hand_film::tells(image, Filmed::Drawn, || [counter() as f64, short_by, f64::from(u8::from(held))]);
}

fn lays_the_share_taken() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SHARE);
    let asked = *ASKED.get_or_init(|| {
        let asked = middle_image::brings(SHARE);
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the camera turned by the mouse: no further than the part of the hand the title's own camera took last, a third more \
                 or less from one image to the next ({SHARE}=0: by the whole of it, or not at all where the title takes less than a \
                 tenth)"
            );
        }
        asked
    });
    asked && TURNS.on()
}

fn keeps_going_on() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(ONWARD);
    let asked = *ASKED.get_or_init(|| {
        let asked = middle_image::brings(ONWARD);
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the camera turned by the mouse: while the hand goes on, no image looks further back than the one shown before it, as \
                 far as the whole of the hand reaches; where the title takes none of the hand, it goes back a quarter of the way in \
                 each image ({ONWARD}=0: as the part of the hand alone says)"
            );
        }
        asked
    });
    asked && TURNS.on()
}

pub(super) fn learns(before: &Stance, now: &Stance, by_hand: Angles) {
    let (by_share, onward) = (lays_the_share_taken(), keeps_going_on());
    let mut fresh = lock(&FRESH);
    (fresh.by_share, fresh.onward) = (by_share, onward);
    fresh.learns(before, now, by_hand);
    if !next_camera::stays_after_a_leap() {
        fresh.refused = [0; 2];
    }
}

pub(super) fn as_the_title_takes_them<const MANY: usize>(hands: [Angles; MANY]) -> [Angles; MANY] {
    let fresh = lock(&FRESH);
    hands.map(|by_hand| fresh.as_taken(by_hand))
}

fn each_of(sum: f64, of: u32) -> f64 {
    sum / f64::from(of.max(1))
}

pub(super) fn taken() -> String {
    if !fresh_camera_asked() {
        return String::new();
    }
    let (told, unexplained, [across, above]) = {
        let mut fresh = lock(&FRESH);
        let part = if fresh.turned > 0.0 { fresh.unexplained / fresh.turned } else { 0.0 };
        let starts = fresh.starts(Instant::now()).map(f64::to_degrees);
        (std::mem::replace(&mut fresh.told, Told::NONE), part, starts)
    };
    let (last_looks, in_part, kept) = (told.of_the_last_looks(), told.of_the_parts(), told.of_those_kept());
    let (begun_without, refused) = (told.of_those_begun_without(), told.of_those_refused());
    let quickened = told.of_those_that_quickened();
    let Told { images, ms, degrees, most, swung, farthest, between, between_ms, at_the_edge, between_held, .. } = told;
    let short_by = each_of(told.short_by, at_the_edge);
    let between_short_by = each_of(told.between_short_by, between_held);
    let each = each_of;
    let not: String = Not::ALL
        .into_iter()
        .map(|why| (why, HELD_BACK[why as usize].swap(0, Relaxed)))
        .filter(|(_, count)| *count > 0)
        .map(|(why, count)| format!(", {count} times not turned as {}", why.said()))
        .collect();
    format!(
        "; the title's own camera turned once more by the mouse in {images} images, {:.2} degrees each and {most:.2} at most, the \
         mouse on the screen {:.1} ms younger for it, and its eye went {:.1} cm round with it, {farthest:.1} at most ({EYE}){in_part}; \
         {between} images in the middle with the mouse {:.1} ms after the title read it, half a step among them; {at_the_edge} of \
         the title's stopped at the edge of what it looked for, {short_by:.1} degrees short each, and {between_held} in the middle, \
         {between_short_by:.1} degrees short each; it looked as far as it may for {} images ({FAR}){quickened}{kept}{not}{begun_without}{refused}; {:.0} % of its last turns not \
         as the mouse said ({SWITCH}){last_looks}; from rest it started by {across:.1} degrees across and {above:.1} up or down \
         at the quickest lately ({STARTS}){}",
        each(degrees, images),
        each(ms, images),
        each(swung, images),
        each(between_ms, between),
        AS_FAR.swap(0, Relaxed),
        100.0 * unexplained,
        mouse::starts_told()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::between::{Foresight, Went};

    const STILL: Stance = Stance { turn: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]], place: [0.0; 3] };

    const NO_ARM: Arm = [0.0; 3];

    fn told(turns: impl Fn(usize) -> (Angles, Angles)) -> Vec<bool> {
        let (mut fresh, mut at) = (Fresh::NEW, STILL);
        let mut trusted = Vec::new();
        for n in 0..40 {
            let (by_hand, own) = turns(n);
            let next = at.turned(from_fn(|k| by_hand[k] + own[k]), NO_ARM);
            fresh.learns(&at, &next, by_hand);
            at = next;
            trusted.push(fresh.turns_as_the_mouse());
        }
        trusted
    }

    #[test]
    fn it_comes_and_goes_with_the_image_in_the_middle_unless_asked_by_name() {
        for (brought, by_name, without, with) in
            [(false, false, false, false), (false, true, false, false), (true, false, false, true), (true, true, true, true)]
        {
            let asked = Asked::by(brought, by_name);
            assert_eq!([false, true].map(|shown| asked.serves(shown)), [without, with], "{asked:?}");
        }
    }

    fn since(at: i64, radians: Angles) -> mouse::Since {
        mouse::Since { read: 100, at, radians }
    }

    const NOT_SHOWN_YET: (Angles, Option<Stood>) = ([0.0; 2], None);

    #[test]
    fn a_camera_that_turns_as_the_mouse_does_is_turned_once_more() {
        let hand = |n: usize| [0.05 * (0.7 * n as f64).sin(), 0.02 * (0.4 * n as f64).cos()];
        assert_eq!(told(|n| (hand(n), [0.0; 2])), [true; 40]);
        assert_eq!(told(|n| (hand(n), [0.03, 0.0])), [true; 40], "one that turns by itself too, always as fast");
        assert_eq!(told(|n| ([0.0; 2], [0.02 * (0.9 * n as f64).sin(), 0.0]))[10..], [false; 30], "one that sways");
        let held = told(|n| (hand(n), hand(n).map(|by| -by)));
        assert!(!held[5..].iter().any(|trusted| *trusted), "one that does not follow the mouse: {held:?}");
    }

    #[test]
    fn a_camera_that_looks_up_as_far_as_it_may_is_not_turned_any_higher() {
        let mut fresh = Fresh { by_share: false, onward: false, ..Fresh::NEW };
        let (beyond, up, down) = ([0.2; 4], [0.01, 0.02], [0.01, -0.02]);
        fresh.learns(&STILL, &STILL.turned([0.01, 0.0], NO_ARM), up);
        assert_eq!(fresh.tries(7, beyond, NO_ARM, since(200, up), NOT_SHOWN_YET).by_hand, [0.01, 0.0]);
        assert_eq!(fresh.tries(7, beyond, NO_ARM, since(200, down), NOT_SHOWN_YET).by_hand, down);
        fresh.is_laid();
        let laid = fresh.of(7).unwrap();
        let up_there = fresh.goes_between(laid, (beyond, Some(beyond)), since(300, [0.02, 0.05]), [0.0, 0.02], [0.0; 2]);
        assert_eq!([0.5, 0.3].map(|part| up_there.at(part)[1]), [0.0; 2]);
        let hastens = fresh.goes_between(laid, (beyond, Some(beyond)), since(300, [0.02, 0.01]), [0.0, 0.08], [0.0; 2]);
        assert_eq!([0.5, 0.3].map(|part| hastens.at(part)[1]), [0.0; 2], "the title's own camera does not go up for it either");
        let back_down = fresh.goes_between(laid, (beyond, Some(beyond)), since(300, [0.02, -0.03]), [0.0, 0.02], [0.0; 2]);
        assert_eq!([0.5, 0.3].map(|part| back_down.at(part)[1]), [-0.03; 2]);
        fresh.learns(&STILL, &STILL.turned(up, NO_ARM), up);
        assert_eq!(fresh.tries(8, beyond, NO_ARM, since(200, up), NOT_SHOWN_YET).by_hand, up, "it follows the hand again");
    }

    #[test]
    fn a_camera_of_the_title_alone_is_left_to_it_whichever_way_the_hand_goes() {
        let mut fresh = Fresh { by_share: false, ..Fresh::NEW };
        let (right, left) = ([-0.12, 0.0], [0.12, 0.03]);
        fresh.learns(&STILL, &STILL.turned([0.001, 0.0], NO_ARM), right);
        assert_eq!(fresh.as_taken(left), left, "once may be the end of what it can turn");
        fresh.learns(&STILL, &STILL.turned([0.001, 0.0], NO_ARM), left);
        assert_eq!([right, left].map(|by| fresh.as_taken(by)), [[0.0; 2]; 2]);
        fresh.learns(&STILL, &STILL, [0.0; 2]);
        assert_eq!(fresh.as_taken(right), [0.0; 2], "a hand that rests does not take it back");
        fresh.learns(&STILL, &STILL.turned([0.0, 0.05], NO_ARM), [0.0, 0.05]);
        assert_eq!(fresh.as_taken(left), [0.0, left[1]], "it may still be turned up and down");
        fresh.learns(&STILL, &STILL.turned([-0.11, 0.0], NO_ARM), right);
        assert_eq!([right, left].map(|by| fresh.as_taken(by)), [right, left]);
    }

    #[test]
    fn a_camera_that_does_not_take_the_hand_is_foreseen_where_it_stands() {
        let went = |by_hand| Went { stance: STILL, by_hand, seconds: 0.03 };
        let (across, up) = ([0.14, 0.0], [0.0, 0.07]);
        for (seen, now, to_come) in [(2, across, across), (2, across, [-0.1, 0.0]), (1, up, up), (1, up, [0.0; 2])] {
            let mut fresh = Fresh { by_share: false, ..Fresh::NEW };
            (0..seen).for_each(|_| fresh.learns(&STILL, &STILL, now));
            let taken = [now, to_come].map(|by| fresh.as_taken(by));
            assert_eq!(taken, [[0.0; 2]; 2]);
            for (hand, anyway) in [(Some(taken[1]), true), (None, true), (None, false)] {
                let foreseen = Foresight::NEW.tries(9, [&went([0.0; 2]), &went(taken[0])], hand, 0.03, anyway, true);
                assert_eq!(foreseen.is_some(), anyway);
                let looks = foreseen.map_or(STILL, |foreseen| foreseen.stance).looks();
                assert!(size(from_fn(|n| looks[n] - STILL.looks()[n])) < 1e-6, "{now:?} {to_come:?}: {looks:?}");
            }
        }
    }

    fn shown_by(rules: [bool; 2], hand: &[f64], own: &[f64]) -> Vec<f64> {
        let [by_share, onward] = rules;
        let mut fresh = Fresh { by_share, onward, ..Fresh::NEW };
        let (at, beyond) = (|own: f64| STILL.turned([own.to_radians(), 0.0], NO_ARM), [10.0; 4]);
        let went = |image: usize, part: f64| part * hand.get(image).map_or(0.0, |by| by.to_radians());
        let (mut stands, mut shown) = (0.0, Vec::new());
        for (n, step) in own.iter().enumerate() {
            let (image, before) = (n as u32, stands);
            stands += step;
            let read = [hand[n].to_radians(), 0.0];
            fresh.learns(&at(before), &at(stands), read);
            if let Some(laid) = image.checked_sub(1).and_then(|image| fresh.of(image)) {
                let by_then = [went(n, 1.0) + went(n + 1, 0.1), 0.0];
                fresh.goes_between(laid, (beyond, Some(beyond)), since(300, by_then), read, [step.to_radians(), 0.0]);
                shown.push(fresh.between.unwrap().looks[0]);
            }
            let stood = fresh.last_shown(image).map(|last| Stood { looks: last.looks, moved: [went(n + 1, 0.5), 0.0] });
            fresh.tries(image, beyond, NO_ARM, since(200, [went(n + 1, 0.6), 0.0]), (at(stands).looks(), stood));
            fresh.is_laid();
            shown.push(fresh.laid[0].unwrap().looks[0]);
        }
        shown.into_iter().map(f64::to_degrees).collect()
    }

    fn furthest_back(rules: [bool; 2], takes: &[f64]) -> f64 {
        let hand = vec![11.0; takes.len() + 1];
        let shown = shown_by(rules, &hand, &takes.iter().map(|takes| 11.0 * takes).collect::<Vec<_>>());
        shown.windows(2).map(|two| two[0] - two[1]).fold(0.0, f64::max)
    }

    const WHOLE_OR_NONE: [bool; 2] = [false, false];
    const BY_SHARE: [bool; 2] = [true, false];
    const ONWARD_TOO: [bool; 2] = [true, true];

    #[test]
    fn a_camera_that_takes_less_and_less_of_the_hand_does_not_go_back_all_at_once() {
        let in_a_car = [1.0, 0.92, 0.77, 0.67, 0.44, 0.48, 0.24, 0.22, 0.11, 0.06, 0.0, 0.0, 0.0];
        let [whole_or_none, by_share] = [WHOLE_OR_NONE, BY_SHARE].map(|rules| furthest_back(rules, &in_a_car));
        assert!(whole_or_none > 6.0, "{whole_or_none}");
        assert!(by_share < 1.0, "{by_share}");
        let at_once = [1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let [whole_or_none, by_share] = [WHOLE_OR_NONE, BY_SHARE].map(|rules| furthest_back(rules, &at_once));
        assert!(whole_or_none > 6.0 && by_share < 2.3, "{whole_or_none} {by_share}");
        assert!(furthest_back(ONWARD_TOO, &at_once) < 0.75 * by_share, "a camera that stops is left as softly");
        for rules in [BY_SHARE, ONWARD_TOO] {
            assert!(furthest_back(rules, &[1.0, 0.97, 1.03, 0.9, 1.0, 0.85, 1.1]) < 1e-3, "one that follows the hand");
        }
    }

    #[test]
    fn the_view_does_not_go_back_while_the_hand_goes_on() {
        let flick = [1.07, 1.02, 0.91, 0.97, 0.71, 0.6, 0.69, 0.63, 0.23, 0.55, 0.13, 0.27, 0.23, 0.11];
        let [by_share, onward] = [BY_SHARE, ONWARD_TOO].map(|rules| furthest_back(rules, &flick));
        assert!(by_share > 1.0, "{by_share}");
        assert!(onward < 1e-3, "{onward}");
    }

    #[test]
    fn a_hand_that_turns_back_or_rests_is_shown_as_soon_as_without_it() {
        let hand = [11.0, 11.0, 11.0, 11.0, -11.0, -11.0, -11.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let takes = [11.0, 10.0, 5.0, 4.0, -9.0, -10.0, -8.0, 6.0, 7.0, 6.0, 5.0];
        let [without, with] = [BY_SHARE, ONWARD_TOO].map(|rules| shown_by(rules, &hand, &takes));
        let turns_back = 2 * 3;
        assert!(with[turns_back] < with[turns_back - 1], "at the first image after it turned: {with:?}");
        for n in turns_back..with.len() {
            assert!(with[n] <= without[n] + 1e-3, "image {n}: {with:?}, {without:?}");
        }
        let rests = 2 * 7 - 1;
        assert_eq!(with[rests..], without[rests..], "the camera that comes back by itself is the title's own");
    }

    #[test]
    fn it_is_kept_no_further_than_the_whole_of_the_hand() {
        let fresh = Fresh { by_share: true, ..Fresh::NEW };
        let kept = |[whole, taken, there, moved]: [f64; 4]| {
            let stood = Stood { looks: [there, 0.0], moved: [moved, 0.0] };
            fresh.goes_on([0.0; 2], [taken, 0.0], [whole, 0.0], Some(stood))[0]
        };
        for (given, laid, why) in [
            ([0.2, 0.05, 0.1, 0.1], 0.1, "where the last image looked"),
            ([0.2, 0.05, 0.3, 0.1], 0.2, "the whole of the hand"),
            ([0.2, 0.05, 0.02, 0.1], 0.05, "it is ahead of it already"),
            ([0.2, 0.05, 0.1, 0.0], 0.05, "the hand rests"),
            ([0.2, 0.05, 0.1, -0.1], 0.05, "the hand comes back, and so does the view"),
            ([0.2, 0.05, 0.02, -0.1], 0.02, "the hand comes back, and the view does not go on"),
            ([-0.2, -0.05, -0.1, -0.1], -0.1, "the other way"),
        ] {
            assert!((kept(given) - laid).abs() < 1e-12, "{why}: {}", kept(given));
        }
        let round = std::f64::consts::TAU - 0.05;
        let stood = Stood { looks: [0.05, 0.0], moved: [0.1, 0.0] };
        assert!((fresh.goes_on([round, 0.0], [0.01, 0.0], [0.2, 0.0], Some(stood))[0] - 0.1).abs() < 1e-12, "a heading goes round");
        let off = Fresh { onward: false, ..Fresh::NEW };
        assert_eq!(off.goes_on([0.0; 2], [0.05, 0.0], [0.2, 0.0], Some(stood)), [0.05, 0.0]);
    }

    #[test]
    fn the_hand_is_laid_by_the_part_the_title_takes_of_it() {
        let mut fresh = Fresh::NEW;
        let (beyond, up, down) = ([0.2; 4], [0.01, 0.02], [0.01, -0.02]);
        let laid = |fresh: &mut Fresh, by| {
            fresh.tries(7, beyond, NO_ARM, since(200, by), NOT_SHOWN_YET).by_hand.map(|by| (by * 1e5).round() / 1e5)
        };
        let parts: Vec<Angles> = (0..4)
            .map(|_| {
                fresh.learns(&STILL, &STILL.turned([0.01, 0.0], NO_ARM), up);
                assert_eq!(laid(&mut fresh, [0.0; 2]), [0.0; 2], "a hand that rests turns nothing");
                laid(&mut fresh, up)
            })
            .collect();
        assert_eq!(parts, [[0.01, 0.01333], [0.01, 0.00667], [0.01, 0.0], [0.01, 0.0]]);
        assert_eq!(laid(&mut fresh, down), down, "it may still look down");
        fresh.learns(&STILL, &STILL, [0.0; 2]);
        assert_eq!(laid(&mut fresh, up), [0.01, 0.0], "a hand that rests does not take it back");
        fresh.learns(&STILL, &STILL.turned(down, NO_ARM), down);
        assert_eq!(laid(&mut fresh, down), down);
        assert_eq!(laid(&mut fresh, up), up, "nothing stops it on the way back until it is there again");
        let (right, left) = ([-0.12, 0.0], [0.12, 0.0]);
        for by in [right, left, right] {
            fresh.learns(&STILL, &STILL, by);
        }
        assert_eq!([right, left].map(|by| laid(&mut fresh, by)), [[0.0; 2]; 2], "a camera of the title alone, whichever way");
        fresh.is_laid();
        assert_eq!(fresh.told.in_part, 1);
        assert!(fresh.told.of_the_parts().contains("in 1 of them by 0 % of the hand"));
    }

    #[test]
    fn how_late_the_image_in_the_middle_was_is_forgotten_once_none_follows() {
        let mut fresh = Fresh { shown_after: 0.045, ..Fresh::NEW };
        assert_eq!(fresh.shown_lately(true), 0.045);
        assert_eq!(fresh.shown_lately(false), 0.0);
        assert_eq!(fresh.shown_lately(true), 0.0, "until one is shown again");
    }

    #[test]
    fn a_start_from_rest_is_looked_for_as_far_as_the_last_ones_went() {
        let (mut fresh, now) = (Fresh::NEW, Instant::now());
        let after = |seconds: u64| now + Duration::from_secs(seconds);
        assert_eq!(fresh.may_turn(7, [[0.0; 2]; 2], Some(now)), [0.0; 4]);
        fresh.starts_by(7, [0.19, -0.01], now);
        fresh.starts_by(7, [0.12, -0.04], now);
        assert_eq!(fresh.may_turn(8, [[0.0; 2], [0.01, 0.0]], Some(after(20))), [0.19, 0.19, 0.04, 0.04], "either way");
        assert_eq!(fresh.may_turn(8, [[0.0; 2], [0.01, 0.0]], None), [0.01, 0.0, 0.0, 0.0], "off");
        let moves = fresh.may_turn(9, [[0.0; 2], [0.1, -0.02]], Some(after(21)));
        assert_eq!(moves, [0.1, 0.0, 0.0, 0.02], "a hand that moves is told by itself");
        let turned_back = fresh.may_turn(9, [[0.03, 0.0], [-0.1, 0.02]], None);
        assert_eq!(turned_back, [0.03, 0.1, 0.02, 0.0], "both where it went and where it goes");
        fresh.starts_by(9, [0.5, 0.5], after(21));
        fresh.starts_by(6, [0.5, 0.5], after(21));
        let at_rest = fresh.may_turn(10, [[0.0; 2]; 2], Some(after(25)));
        assert_eq!(at_rest, [0.19, 0.19, 0.04, 0.04], "neither it nor an image unknown is a start");
        assert_eq!(fresh.may_turn(11, [[0.0; 2]; 2], Some(after(31))), [0.0; 4], "none lately");
        fresh.starts_by(11, [-0.9, 0.0], after(31));
        assert_eq!(fresh.may_turn(12, [[0.0; 2]; 2], Some(after(32))), [MOST_OF_A_START, MOST_OF_A_START, 0.0, 0.0]);
    }

    #[test]
    fn a_mouse_in_use_is_looked_for_aside_and_less_and_less_once_it_is_left() {
        let (mut fresh, now) = (Fresh::NEW, Instant::now());
        let after = |ms: u64| now + Duration::from_millis(ms);
        assert_eq!(fresh.aside(false, 0.14, now), 0.0, "a mouse nobody used");
        assert_eq!(fresh.aside(true, 0.14, after(100)), 0.14);
        assert_eq!([500, 3_100].map(|ms| fresh.aside(false, 0.14, after(ms))), [0.14; 2], "the hand rests before it starts again");
        let [half, none] = [4_100, 5_100].map(|ms| fresh.aside(false, 0.14, after(ms)));
        assert!((half - 0.07).abs() < 1e-9 && none == 0.0, "{half} {none}");
        assert_eq!(fresh.aside(true, 0.0, after(9_000)), 0.0, "off, the hand is still seen");
        assert_eq!(fresh.aside(false, 0.14, after(9_500)), 0.14);
        let said = [None, Some("4"), Some("0"), Some("90"), Some("wide"), Some("12, 8"), Some("8,-3")];
        let looks = [[8.0, 0.0], [4.0, 0.0], [0.0; 2], [12.0, 0.0], [8.0, 0.0], [12.0, 8.0], [8.0, 0.0]];
        assert_eq!(said.map(degrees_aside), looks);
        assert_eq!([None, Some("25"), Some("0"), Some("90"), Some("far")].map(degrees_far), [40.0, 25.0, 21.0, 40.0, 40.0]);
        assert_eq!([None, Some("12"), Some("0"), Some("90"), Some("late")].map(later_by), [8.0, 12.0, 0.0, 30.0, 8.0]);
        assert_eq!([(); 2].map(|()| fresh.looks_beyond(7, [31.0, 2.0, 23.0, 23.0])), [true, false], "each image counts once");
        let looked = fresh.beyond(7).map(|sides| sides.map(|side| side.to_degrees().round()));
        assert_eq!(looked, Some([31.0, 2.0, 23.0, 23.0]), "what the pieces are sorted by and where the image in the middle stops");
    }

    #[test]
    fn a_hand_that_quickens_is_looked_for_on_its_side_then_less_and_less() {
        let (mut fresh, now) = (Fresh::NEW, Instant::now());
        let after = |ms: u64| now + Duration::from_millis(ms);
        let mut looks = |quickens, by: f64, ms| fresh.quickened(quickens, by.to_radians(), after(ms)).map(|by| by.to_degrees().round());
        assert_eq!(looks(None, 25.0, 0), [0.0; 2], "a hand that never quickened");
        assert_eq!(looks(Some(1.0), 25.0, 10), [25.0, 0.0], "to the left");
        assert_eq!([60, 110, 149, 500].map(|ms| looks(None, 25.0, ms)[0]), [16.0, 7.0, 0.0, 0.0]);
        assert_eq!(looks(Some(1.0), 25.0, 1_000), [25.0, 0.0]);
        assert_eq!(looks(Some(-1.0), 25.0, 1_050), [16.0, 25.0], "it turned back");
        assert_eq!(looks(None, 0.0, 1_060), [0.0; 2], "off");
        assert_eq!(fresh.told.quickened, 3);
        assert!(fresh.told.of_those_that_quickened().contains("in 3 images"));
        assert!(Told::NONE.of_those_that_quickened().is_empty());
    }

    #[test]
    fn a_heading_goes_round() {
        let mut fresh = Fresh::NEW;
        let mut at = STILL;
        for _ in 0..200 {
            let next = at.turned([0.1, 0.0], NO_ARM);
            fresh.learns(&at, &next, [0.1, 0.0]);
            at = next;
        }
        assert!(fresh.unexplained < 1e-4 && fresh.turned > 0.9, "{} of {}", fresh.unexplained, fresh.turned);
    }

    #[test]
    fn it_never_turns_further_than_the_title_looked() {
        let mut fresh = Fresh::NEW;
        fresh.looks_beyond(7, [2.0, 4.0, 1.0, 3.0]);
        let beyond = fresh.beyond(7).unwrap();
        assert_eq!(fresh.beyond(8), None);
        let degrees = |turned: Angles| turned.map(|n| n.to_degrees().round());
        assert_eq!(degrees(fresh.tries(7, beyond, NO_ARM, since(200, [1.0, 1.0]), NOT_SHOWN_YET).by_hand), [2.0, 1.0]);
        assert_eq!(degrees(fresh.tries(7, beyond, NO_ARM, since(200, [-1.0, -1.0]), NOT_SHOWN_YET).by_hand), [-4.0, -3.0]);
        assert_eq!(fresh.tries(7, beyond, NO_ARM, since(200, [0.01, -0.02]), NOT_SHOWN_YET).by_hand, [0.01, -0.02]);
        assert_eq!(fresh.told.at_the_edge, 2);
        assert_eq!(fresh.of(7), None, "tried only");
        fresh.is_laid();
        fresh.tries(8, beyond, NO_ARM, since(300, [0.0; 2]), NOT_SHOWN_YET);
        fresh.is_laid();
        assert_eq!(fresh.of(7).map(|laid| (laid.at, laid.by_hand)), Some((200, [0.01, -0.02])));
        assert_eq!(fresh.of(8).map(|laid| laid.at), Some(300), "one whose hand did not move is known too");
    }

    #[test]
    fn an_image_in_the_middle_waits_for_a_hand_that_moves_and_is_placed_again_where_it_stops() {
        let guessed = |to_come| Guessed { image: 7, at: 0, radians: [0.010, 0.0], to_come };
        assert!(guessed([0.003, 0.0]).is_worth_a_look());
        assert!(!guessed([0.0; 2]).is_worth_a_look(), "the hand is there already, or rests");
        assert!(!guessed([4e-4, -4e-4]).is_worth_a_look(), "too slow to be seen off");
        let off = [[0.010, 0.0], [0.0102, 0.0], [0.007, 0.0], [0.010, 0.002]].map(|went| guessed([0.003, 0.0]).off(went) > ELSEWHERE);
        assert_eq!(off, [false, false, true, true]);
    }

    #[test]
    fn what_the_last_looks_changed_is_told() {
        assert_eq!(Told::NONE.of_the_last_looks(), "");
        let told = Told { waited: 40, elsewhere: 4, elsewhere_by: 0.6, ..Told::NONE };
        assert_eq!(
            told.of_the_last_looks(),
            "; 40 in the middle waited to see where the hand went, 4 placed again 0.15 degrees from where it was going \
             (COROQ_FRESH_CAMERA_LAST_LOOK)"
        );
    }

    #[test]
    fn a_list_refused_is_counted_by_whether_its_image_was_turned() {
        assert_eq!(Told::NONE.of_those_refused(), "");
        let mut fresh = Fresh::NEW;
        let mut goes = |image, by, refused: [u32; 2]| {
            (0..refused[0]).for_each(|_| fresh.a_list_was_refused(image));
            fresh.tries(image, [1.0; 4], NO_ARM, since(200, [by, 0.0]), NOT_SHOWN_YET);
            fresh.is_laid();
            (0..refused[1]).for_each(|_| fresh.a_list_was_refused(image));
            [fresh.told.refused_first, fresh.told.turned_after, fresh.told.refused_after]
        };
        assert_eq!(goes(7, 0.1, [0, 0]), [0; 3]);
        assert_eq!(goes(8, 0.1, [2, 0]), [1, 1, 0], "an image is counted once");
        assert_eq!(goes(9, 0.0, [1, 3]), [2, 1, 0], "the mouse did not move: one camera all the same");
        assert_eq!(goes(10, 0.1, [0, 2]), [2, 1, 2]);
        fresh.begins_without(11);
        fresh.a_list_was_refused(11);
        assert_eq!(fresh.told.refused_first, 2, "it keeps its camera to its end already");
    }

    #[test]
    fn those_kept_from_going_back_are_told() {
        let mut fresh = Fresh { share: [0.5; 2], went: [1.0; 2], ..Fresh::NEW };
        let (beyond, stood) = ([0.2; 4], Stood { looks: [0.08, 0.0], moved: [0.05, 0.0] });
        fresh.tries(7, beyond, NO_ARM, since(200, [0.1, 0.0]), ([0.0; 2], Some(stood)));
        fresh.is_laid();
        fresh.tries(8, beyond, NO_ARM, since(300, [0.1, 0.0]), ([0.06, 0.0], Some(stood)));
        fresh.is_laid();
        let laid = fresh.laid.map(|laid| laid.map(|laid| ((laid.by_hand[0] * 1e6).round() / 1e6, laid.kept)));
        assert_eq!(laid, [Some((0.05, false)), Some((0.08, true))]);
        let said = "; in 1 of all these the view was kept from going back while the hand went on (COROQ_FRESH_CAMERA_ONWARD)";
        assert_eq!((fresh.told.of_those_kept().as_str(), Told::NONE.of_those_kept().as_str()), (said, ""));
    }

    #[test]
    fn the_next_image_follows_the_one_in_the_middle_from_where_it_was_shown() {
        let mut fresh = Fresh::NEW;
        fresh.tries(7, [10.0; 4], NO_ARM, since(200, [0.02, 0.0]), NOT_SHOWN_YET);
        fresh.is_laid();
        let laid = fresh.of(7).unwrap();
        fresh.goes_between(laid, ([0.03; 4], Some([0.03; 4])), since(300, [0.09, 0.0]), [0.08, 0.0], [0.08, 0.0]);
        let last = |fresh: &Fresh| (fresh.last_shown(8).unwrap().looks[0] * 1e6).round() / 1e6;
        assert_eq!(last(&fresh), 0.09, "as far as the hand went");
        fresh.was_shown_at(6, [0.01, 0.0]);
        assert_eq!(last(&fresh), 0.09, "another image");
        fresh.was_shown_at(7, [0.05, 0.0]);
        assert_eq!(last(&fresh), 0.05, "stopped where the title stopped looking");
        assert!(fresh.last_shown(9).is_none());
    }

    #[test]
    fn an_image_in_the_middle_that_nobody_saw_is_not_the_last_one_shown() {
        let mut fresh = Fresh::NEW;
        fresh.tries(7, [10.0; 4], NO_ARM, since(200, [0.02, 0.0]), NOT_SHOWN_YET);
        fresh.is_laid();
        let laid = fresh.of(7).unwrap();
        let last = |fresh: &Fresh| fresh.last_shown(8).map(|last| (last.at, (last.looks[0] * 1e6).round() / 1e6));
        fresh.goes_between(laid, ([0.2; 4], Some([0.2; 4])), since(300, [0.09, 0.0]), [0.08, 0.0], [0.08, 0.0]);
        assert_eq!(last(&fresh), Some((300, 0.09)));
        fresh.between_was_not_shown(6);
        assert_eq!(last(&fresh), Some((300, 0.09)), "another one was left out");
        fresh.between_was_not_shown(7);
        assert_eq!(last(&fresh), Some((200, 0.02)), "it was placed, then left out");
        let stood = |fresh: &Fresh| fresh.last_shown(8).map(|last| Stood { looks: last.looks, moved: [0.03, 0.0] });
        let from_it = fresh.goes_on([0.05, 0.0], [0.0; 2], [0.06, 0.0], stood(&fresh));
        assert_eq!(from_it, [0.0; 2], "nothing to hold on to: the next one is further than the last one seen already");
    }

    #[test]
    fn the_image_in_the_middle_takes_the_mouse_half_a_step_later() {
        let mut fresh = Fresh::NEW;
        fresh.looks_beyond(7, [10.0; 4]);
        let beyond = fresh.beyond(7).unwrap();
        fresh.tries(7, beyond, NO_ARM, since(200, [0.02, 0.0]), NOT_SHOWN_YET);
        fresh.is_laid();
        let laid = fresh.of(7).unwrap();
        let by_hand = fresh.goes_between(laid, (beyond, Some(beyond)), since(300, [0.06, 0.0]), [0.08, 0.0], [0.08, 0.0]);
        assert_eq!(by_hand.drawn, [0.02, 0.0]);
        assert!((by_hand.at(0.5)[0] - 0.02).abs() < 1e-12, "half of the title's step is in the camera half way already: {by_hand:?}");
        let edge = fresh.goes_between(laid, ([0.03; 4], Some([0.03; 4])), since(300, [0.09, 0.0]), [0.08, 0.0], [0.08, 0.0]);
        assert_eq!(edge.looked, Some([0.03; 4]), "what the title looked for goes with it, for the camera to stop there");
        assert!((edge.at(0.5)[0] - 0.05).abs() < 1e-12, "and the hand as it goes: {edge:?}");
        let off = fresh.goes_between(laid, ([0.03; 4], None), since(300, [0.09, 0.0]), [0.08, 0.0], [0.08, 0.0]);
        assert!((off.at(0.5)[0] - 0.02).abs() < 1e-12, "off, never less than half way between the two as they are shown: {off:?}");
        let back = fresh.goes_between(laid, ([0.03; 4], None), since(300, [-0.09, 0.0]), [-0.08, 0.0], [-0.08, 0.0]);
        assert!(back.at(0.5)[0].abs() < 1e-12, "nor less than half of the title's step, when the hand turns back: {back:?}");
        assert!((edge.at(0.3)[0] - 0.006).abs() < 1e-12, "a camera that stops short of it ends where the title stopped looking");
        assert_eq!(fresh.between.map(|between| between.at), Some(300));
    }
}

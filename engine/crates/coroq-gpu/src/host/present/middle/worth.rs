// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use super::{Refused, SWITCH, by_itself, halfway};
use crate::diag::capture::world_drawn_for;
use crate::diag::turns::Turns;
use crate::host::middle::{led_by_the_title, mouse_is_read_again};
use crate::overlay::latency::SinceTheLook;
use crate::platform::processors;
use crate::presentation::framegen::dlssfg;
use crate::presentation::middle_image;
use crate::presentation::upscale::dlss;
use crate::raytracing::structures::rays_off;
use crate::submission::frame::{limit_holds, on_a_slow_screen, title_rate_allowed};

const WORTH_SWITCH: &str = "COROQ_MIDDLE_IMAGE_WORTH";
const STEPS_SWITCH: &str = "COROQ_MIDDLE_IMAGE_STEPS";
const LEAST_SWITCH: &str = "COROQ_MIDDLE_IMAGE_LEAST_STEPS";
const GAIN_SWITCH: &str = "COROQ_MIDDLE_IMAGE_GAIN";
const GAIN_ALONE_SWITCH: &str = "COROQ_MIDDLE_IMAGE_GAIN_ALONE";
const TO_THE_SCREEN_SWITCH: &str = "COROQ_MIDDLE_IMAGE_DELAY_SHOWN";
const LIMIT_ALONE_SWITCH: &str = "COROQ_MIDDLE_IMAGE_LIMIT_ALONE";
const RETURNS_SWITCH: &str = "COROQ_MIDDLE_IMAGE_FEWER_RETURNS";
const LOOKED_OVER: Duration = Duration::from_secs(5);
const LOOKS_EVERY: Duration = Duration::from_millis(250);
const HOLDS_FOR: Duration = Duration::from_secs(10);
const LEFT_ALONE: Alone = Alone { least: Duration::from_secs(60), doubled: 4 };
const NONE_CAME: Alone = Alone { least: Duration::from_secs(10), doubled: 4 };
const GONE_SOON: Alone = Alone { least: BARELY_HELD, doubled: 4 };
const HAS_HELD: Duration = Duration::from_secs(60);
const A_PAUSE: Duration = Duration::from_secs(1);
const TOLD_AHEAD: u32 = 2;
const KNOWN_FROM: usize = 10;
const SECOND_OF_FIRST: f64 = 0.8;
const SECOND_WITHIN: [f64; 2] = [0.5, 1.5];
const SECOND_REMEMBERED_WITHIN: [f64; 2] = [SECOND_OF_FIRST, 1.0];
const LATER_BY: f64 = 0.45;
const LATER_FOR: Duration = Duration::from_secs(3);
const JUST_CAME: Duration = Duration::from_secs(9);
const AS_LONG: f64 = 1.02;
const JUST_UNDER: f64 = 1.06;
const MOST_UNSEEN: f64 = 1.2;
const NO_LONGER_THAN: f64 = 1.05;
const MOST_BESIDE_ITS_IMAGE: f64 = 3.0;
const AS_LONG_ALONE_MS: f64 = 3.0;
const HEAVIER: f64 = 2.0;
const LIGHTER: f64 = 0.8;
const NEW_FROM: usize = 15;
const NEW_LOOKED_OVER: Duration = Duration::from_secs(1);
const AS_HEAVY: f64 = 1.5;
const ONCE_KNOWN: Duration = Duration::from_secs(1);
const LOOKED_AT_AGAIN: Duration = Duration::from_secs(5);
const BARELY_HELD: Duration = Duration::from_secs(15);
const OF_THE_TITLE_S_IMAGES: f64 = 0.95;
const FEWER_FOR: Duration = Duration::from_secs(10);
const LONGEST_STEP_MS: f64 = 50.0;
const LONGEST_TO_COME_BACK_MS: f64 = 44.0;
const LONGER_FOR: Duration = Duration::from_secs(5);
const FILLED_FOR: Duration = Duration::from_secs(15);
const FILLED_NO_LONGER: f64 = 1.1;
const FILLED_IN_A_MENU: f64 = 0.9;
const ROOM_FOR: Duration = Duration::from_secs(5);
const OF_THE_CARD_ALONE: f64 = 0.92;
const OF_THE_CARD_ALONE_WITHIN: [f64; 2] = [0.85, 1.0];
const ON_MANY_PROCESSORS: f64 = 1.05;
const OF_THE_THREADS_ALONE_WITHIN: [f64; 2] = [0.85, 1.4];
const LATER_BESIDE_A_GENERATOR_MS: f64 = 5.0;
const SLOW_FOR: Duration = Duration::from_secs(2);
const LITTLE_FOR: Duration = Duration::from_secs(8);
const BACK_AT_ONCE: Duration = Duration::from_secs(30);
const MOST_LEFT_WRONGLY: u32 = 3;
const ALONE_LOOKED_AT_AGAIN: Duration = Duration::from_secs(10);
const LOOKS: [(Duration, f64); 3] =
    [(Duration::from_millis(1_250), 0.05), (Duration::from_millis(2_500), 0.02), (Duration::from_secs(4), 0.0)];
const BEFORE_A_LOOK: Duration = Duration::from_secs(2);
const NO_HEAVIER: f64 = 1.05;
const IN_DOUBT_FOR: Duration = Duration::from_secs(3);
const LIVED_FROM: Duration = Duration::from_secs(8);
const LOOKS_AGAIN_AFTER: Duration = Duration::from_secs(20);
const SLOWED_LOOKED_AT_AGAIN: Duration = Duration::from_secs(6);
const LATELY: Duration = Duration::from_secs(1);
const SETTLED_AFTER: Duration = Duration::from_secs(6);
const SETTLED_OVER: Duration = Duration::from_secs(3);
const SETTLED_FROM: Duration = Duration::from_millis(4_500);
const REMEMBERED_FOR: Duration = Duration::from_secs(240);
const REMEMBERED_WHERE_IT_PAID: Duration = Duration::from_secs(600);
const PAID_WELL: f64 = 1.25;
const TRIED_AGAIN: Alone = Alone { least: Duration::from_secs(60), doubled: 2 };
const LEFT_AS_BEFORE: u32 = 2;
const REASONS: usize = Verdict::Pays as usize;
const COMES_BACK_EVERY: Duration = Duration::from_secs(300);
const NOT_IN_VAIN: Duration = Duration::from_secs(30);
const ANOTHER_PACE: f64 = 1.15;
const ANOTHER_PACE_FOR: Duration = Duration::from_secs(3);
const MOST_UNFORESEEN: f64 = 2.0;
const JUST_PAST_MS: f64 = 0.3;
const MORE_TO_BE_FREE: i32 = 3;
const MORE_TO_BE_BACK_FREE: i32 = 5;
const A_LITTLE_UNDER: i32 = -2;
const MORE_IMAGES: f64 = 1.1;
const MANY_MORE_IMAGES: f64 = 1.15;
const GAIN_BESIDE_A_GENERATOR: f64 = 0.05;
const MORE_GAIN_TO_COME: f64 = 0.05;
const GAIN_ALONE: f64 = 0.18;
const GAIN_ALONE_TO_COME: f64 = 0.22;
const MORE_GAIN_TO_COME_ALONE: f64 = GAIN_ALONE_TO_COME - GAIN_ALONE;

struct Rule {
    images: f64,
    later_ms: f64,
    step_ms: f64,
    of_the_screen: f64,
}

const COMES_ON: Rule = Rule { images: 1.35, later_ms: 8.0, step_ms: f64::INFINITY, of_the_screen: 1.1 };
const STAYS_ON: Rule = Rule { images: 1.1, later_ms: 10.0, step_ms: f64::INFINITY, of_the_screen: 1.0 };
const COMES_ON_ONCE_LED: Rule = Rule { images: 1.08, later_ms: f64::INFINITY, step_ms: 44.0, of_the_screen: 1.1 };
const STAYS_ON_ONCE_LED: Rule = Rule { images: 1.03, later_ms: f64::INFINITY, step_ms: 50.0, of_the_screen: 1.0 };

struct Pace {
    step_ms: f64,
    images: f64,
}

impl Pace {
    fn of(steps: u32, images: f64) -> Pace {
        Pace { step_ms: 1e3 / f64::from(steps) + JUST_PAST_MS, images }
    }
}

const COMES_AT_STRICTLY: &[Pace] =
    &[Pace { step_ms: 25.5, images: 0.0 }, Pace { step_ms: 34.0, images: 1.15 }, Pace { step_ms: 42.0, images: 1.2 }];
const STAYS_AT_STRICTLY: &[Pace] =
    &[Pace { step_ms: 28.0, images: 0.0 }, Pace { step_ms: 37.0, images: 1.05 }, Pace { step_ms: 46.0, images: 1.1 }];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Steps {
    Unwatched,
    Enough,
    Strict,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Weight,
    Loss,
    Room(f64),
}

impl By {
    fn room(self) -> Option<f64> {
        if let By::Room(room) = self { Some(room) } else { None }
    }
}

struct Alone {
    least: Duration,
    doubled: u32,
}

impl Alone {
    fn after(&self, in_vain: u32) -> Duration {
        self.least * (1 << in_vain.min(self.doubled))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Unknown,
    CardShort,
    TooFewSteps,
    AddsTooLittle,
    ScreenFed,
    LimitFed,
    NoneDrawn,
    Later,
    Announced,
    Pays,
}

static WORTH: Mutex<Worth> = Mutex::new(Worth::new());
static VERDICT: AtomicU8 = AtomicU8::new(Verdict::Unknown as u8);
static COSTS_STEPS: AtomicBool = AtomicBool::new(false);

thread_local! {
    static RETURNED: Cell<Option<Instant>> = const { Cell::new(None) };
    static TURN_WAITED: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

struct Recent(VecDeque<(Instant, f64)>);

impl Recent {
    const fn new() -> Recent {
        Recent(VecDeque::new())
    }

    fn add(&mut self, at: Instant, ms: f64) {
        self.forgets(at);
        self.0.push_back((at, ms));
    }

    fn forgets(&mut self, now: Instant) {
        while self.0.pop_front_if(|(at, _)| now.saturating_duration_since(*at) > LOOKED_OVER).is_some() {}
    }

    fn many(&mut self, now: Instant) -> usize {
        self.forgets(now);
        self.0.len()
    }

    fn middle(&mut self, now: Instant) -> Option<f64> {
        self.forgets(now);
        self.middle_of_the_newest(self.0.len())
    }

    fn middle_of_the_time(&mut self, now: Instant) -> Option<f64> {
        self.forgets(now);
        let from = self.0.front()?.0;
        let until_the_next = self.0.iter().skip(1).map(|(at, _)| *at).chain([now]);
        let mut known: Vec<(f64, Duration)> =
            self.0.iter().zip(until_the_next).map(|((at, ms), next)| (*ms, next.saturating_duration_since(*at))).collect();
        known.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let (half, mut past) = (now.saturating_duration_since(from) / 2, Duration::ZERO);
        let middle = known.iter().find(|(_, lasted)| {
            past += *lasted;
            past >= half
        });
        middle.filter(|_| known.len() >= KNOWN_FROM).map(|(ms, _)| *ms)
    }

    fn middle_of_the_newest(&self, many: usize) -> Option<f64> {
        let mut known: Vec<f64> = self.0.iter().rev().take(many).map(|(_, ms)| *ms).collect();
        let half = known.len() / 2;
        (known.len() >= KNOWN_FROM).then(|| *known.select_nth_unstable_by(half, f64::total_cmp).1)
    }

    fn middle_of_the_last(&self, now: Instant, time: Duration) -> Option<f64> {
        let since = |at: &Instant| now.saturating_duration_since(*at) <= time;
        self.middle_of_the_newest(self.0.iter().rev().take_while(|(at, _)| since(at)).count())
    }

    fn all_new(&self, are: impl Fn(f64) -> bool) -> bool {
        self.0.len() >= NEW_FROM && self.0.iter().rev().take(NEW_FROM).all(|(_, ms)| are(*ms))
    }

    fn covers(&self, now: Instant, time: Duration) -> bool {
        self.0.front().is_some_and(|(at, _)| now.saturating_duration_since(*at) >= time)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Expected {
    without: f64,
    with: f64,
}

impl Expected {
    fn follows(self, rule: &Rule) -> bool {
        let longest = rule.step_ms.max(self.without + AS_LONG_ALONE_MS).min(self.without + rule.later_ms);
        2.0 * self.without >= rule.images * self.with && self.with <= longest
    }

    fn images(self) -> f64 {
        2.0 * self.without / self.with.max(f64::MIN_POSITIVE)
    }

    fn lacks(self, paces: &[Pace]) -> f64 {
        if self.with <= self.without + AS_LONG_ALONE_MS {
            return 0.0;
        }
        paces.iter().find(|pace| self.with <= pace.step_ms).map_or(f64::INFINITY, |pace| pace.images - self.images())
    }

    fn costs_more_steps_than_it_adds_images(self, pictures: f64) -> bool {
        (2.0 * pictures + 1.0) * self.images() < 2.0 * (pictures + 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Decided {
    verdict: Verdict,
    first: f64,
    waits: Option<f64>,
    expected: Expected,
    later: Option<f64>,
    again: Option<Duration>,
    for_a_menu: bool,
    judged_on: Option<JudgedOn>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct JudgedOn {
    expected: Expected,
    learned: Option<Learned>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Learned {
    of_the_card: f64,
    of_the_threads: f64,
    longer: f64,
    longest: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Weighs {
    Steps,
    Gain,
}

#[derive(Clone, Copy)]
struct Answered {
    after: f64,
    shown_after: Option<f64>,
    step: f64,
    first: f64,
}

impl Answered {
    fn speaks_for(&self, first: f64) -> bool {
        first <= AS_HEAVY * self.first && self.first <= AS_HEAVY * first
    }
}

type Setting = ([u32; 2], u32, bool);

#[derive(Clone, Copy)]
struct Look {
    with: f64,
    first: f64,
    looked: usize,
}

struct Worth {
    steps: Recent,
    renders: Recent,
    update_waits: Recent,
    firsts: Recent,
    seconds: Recent,
    answers: Recent,
    shown_answers: Recent,
    to_the_screen: bool,
    without_a_world: Recent,
    presented: Option<Instant>,
    led: bool,
    sooner: f64,
    least: [f64; 2],
    second_of_first: f64,
    unseen: f64,
    beside_its_image: f64,
    step_alone: f64,
    alone: Option<Answered>,
    later_since: Option<Instant>,
    screen: Option<(Instant, f64)>,
    pictures: f64,
    verdict: Verdict,
    announced: u32,
    judged: Option<Instant>,
    said: bool,
    since: Option<Instant>,
    waits: Duration,
    came_on: Option<Instant>,
    in_vain: u32,
    stays_away: Option<(Verdict, f64)>,
    looked: Option<Instant>,
    always: bool,
    beside: u32,
    by_gain: bool,
    room: Option<f64>,
    slower_alone: f64,
    by_steps: Steps,
    least_steps: u32,
    least_gain: f64,
    least_gain_alone: f64,
    only_told: bool,
    costs_steps: bool,
    in_a_world: bool,
    in_a_menu: Option<Instant>,
    counts: bool,
    rests: bool,
    in_the_world: Option<(Expected, f64)>,
    setting: Option<Setting>,
    waits_since: Option<Instant>,
    fewer_since: Option<Instant>,
    longer_since: Option<Instant>,
    slow_since: Option<Instant>,
    slow_lately_since: Option<Instant>,
    little_since: Option<Instant>,
    slowed_at: Option<Instant>,
    added_too_little: bool,
    judged_at: Option<f64>,
    another_pace_since: Option<Instant>,
    first_alone: Option<f64>,
    of_the_card_alone: f64,
    threads_alone: Option<f64>,
    of_the_threads_alone: Option<f64>,
    lived_at_first: Option<[f64; 3]>,
    another_scene_since: Option<Instant>,
    in_doubt_since: Option<Instant>,
    looked_again_at: Option<Instant>,
    look: Option<Look>,
    images_at_first: f64,
    left_for_little_at: Option<Instant>,
    left_wrongly: u32,
    left_a_card_of: Option<(Instant, f64)>,
    another_card_since: Option<Instant>,
    unforeseen: f64,
    filled_since: Option<Instant>,
    went_for_its_steps: bool,
    lit: Duration,
    on_a_screen_nobody_knows: bool,
    screens: u32,
    left_for: [u32; REASONS],
}

impl Worth {
    const fn new() -> Worth {
        Worth {
            steps: Recent::new(),
            renders: Recent::new(),
            update_waits: Recent::new(),
            firsts: Recent::new(),
            seconds: Recent::new(),
            answers: Recent::new(),
            shown_answers: Recent::new(),
            to_the_screen: false,
            without_a_world: Recent::new(),
            presented: None,
            led: false,
            sooner: 0.0,
            least: [0.0; 2],
            second_of_first: SECOND_OF_FIRST,
            unseen: 1.0,
            beside_its_image: 1.0,
            step_alone: f64::INFINITY,
            alone: None,
            later_since: None,
            screen: None,
            pictures: 1.0,
            verdict: Verdict::Unknown,
            announced: 0,
            judged: None,
            said: false,
            since: None,
            waits: Duration::ZERO,
            came_on: None,
            in_vain: 0,
            stays_away: None,
            looked: None,
            always: false,
            beside: 0,
            by_gain: false,
            room: None,
            slower_alone: 1.0,
            by_steps: Steps::Unwatched,
            least_steps: middle_image::STEPS_LEFT[0],
            least_gain: GAIN_BESIDE_A_GENERATOR,
            least_gain_alone: GAIN_ALONE,
            only_told: false,
            costs_steps: false,
            in_a_world: true,
            in_a_menu: None,
            counts: true,
            rests: false,
            in_the_world: None,
            setting: None,
            waits_since: None,
            fewer_since: None,
            longer_since: None,
            slow_since: None,
            slow_lately_since: None,
            little_since: None,
            slowed_at: None,
            added_too_little: false,
            judged_at: None,
            another_pace_since: None,
            first_alone: None,
            of_the_card_alone: OF_THE_CARD_ALONE,
            threads_alone: None,
            of_the_threads_alone: None,
            lived_at_first: None,
            another_scene_since: None,
            in_doubt_since: None,
            looked_again_at: None,
            look: None,
            images_at_first: 0.0,
            left_for_little_at: None,
            left_wrongly: 0,
            left_a_card_of: None,
            another_card_since: None,
            unforeseen: 1.0,
            filled_since: None,
            went_for_its_steps: false,
            lit: Duration::ZERO,
            on_a_screen_nobody_knows: false,
            screens: 0,
            left_for: [0; REASONS],
        }
    }

    fn on(&self) -> bool {
        self.only_told || self.verdict == Verdict::Pays
    }

    fn begins(&mut self, now: Instant, waits: Duration) {
        let known = [&mut self.steps, &mut self.renders, &mut self.update_waits, &mut self.firsts, &mut self.seconds];
        known.into_iter().chain([&mut self.answers, &mut self.shown_answers]).for_each(|recent| recent.0.clear());
        (self.since, self.waits, self.later_since) = (Some(now), waits, None);
        (self.waits_since, self.fewer_since, self.longer_since, self.filled_since) = (None, None, None, None);
        (self.slow_since, self.slow_lately_since, self.little_since, self.another_pace_since) = (None, None, None, None);
        self.look = None;
    }

    fn is_in_another_scene(&self) -> bool {
        self.stays_away.is_some_and(|(why, then)| match why {
            Verdict::ScreenFed | Verdict::LimitFed => self.firsts.all_new(|first| first >= HEAVIER * then),
            _ => self.firsts.all_new(|first| first <= LIGHTER * then),
        })
    }

    fn scene_of(&self, verdict: Verdict) -> Option<(Verdict, f64)> {
        self.firsts.middle_of_the_newest(NEW_FROM).filter(|first| *first > 0.0).map(|first| (verdict, first))
    }

    fn begins_again(&mut self, now: Instant) {
        let past = self.since.map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        let least = if self.always { ONCE_KNOWN } else { LOOKED_OVER };
        let just_came = self.came_on.is_some_and(|at| now.saturating_duration_since(at) < JUST_CAME);
        if self.beside > 0 && self.comes() && just_came {
            self.knows_nothing();
        }
        self.alone = None;
        self.begins(now, self.waits.saturating_sub(past).max(least));
    }

    fn is_set_to(&mut self, now: Instant, setting: Setting) {
        let before = self.setting.replace(setting);
        if before.is_some_and(|before| before != setting) {
            self.forgets_what_was_seen_before();
        }
        if self.goes_by_its_loss() && before.is_some_and(|before| before != setting) {
            (self.in_vain, self.went_for_its_steps, self.second_of_first) = (0, false, SECOND_OF_FIRST);
            self.begins(now, ONCE_KNOWN);
        }
    }

    fn leaves_at_least(&mut self, now: Instant, steps: u32) {
        if std::mem::replace(&mut self.least_steps, steps) == steps {
            return;
        }
        (self.slow_since, self.slow_lately_since, self.little_since) = (None, None, None);
        self.left_for = [0; REASONS];
        if !self.on() && self.is_slowed() {
            (self.in_vain, self.slowed_at, self.stays_away) = (0, None, None);
            self.begins(now, ONCE_KNOWN);
        }
    }

    fn is_only_told(&mut self, now: Instant, only_told: bool) {
        if std::mem::replace(&mut self.only_told, only_told) != only_told {
            self.left_for = [0; REASONS];
            (self.stays_away, self.in_vain, self.second_of_first, self.slowed_at) = (None, 0, SECOND_OF_FIRST, None);
            self.held_by_another(now);
        }
    }

    fn waits_for(&mut self, screens: u32, nobody_knows_its_rate: bool, least: [f64; 2]) {
        let another_screen = std::mem::replace(&mut self.screens, screens) != screens;
        if another_screen || std::mem::replace(&mut self.least, least) != least {
            self.left_for = [0; REASONS];
        }
        self.on_a_screen_nobody_knows = nobody_knows_its_rate;
    }

    fn rests_for(&self, now: Instant) -> Duration {
        let often = self.on_a_screen_nobody_knows && self.left_for.iter().any(|&times| times > LEFT_AS_BEFORE);
        let last = self.came_on.filter(|_| often);
        last.map_or(Duration::ZERO, |at| COMES_BACK_EVERY.saturating_sub(now.saturating_duration_since(at)))
    }

    fn leaves_once_more(&mut self) {
        if self.verdict != Verdict::NoneDrawn {
            self.left_for[self.verdict as usize] += 1;
        }
    }

    fn goes_beside(&mut self, now: Instant, generated: u32) {
        if std::mem::replace(&mut self.beside, generated) != generated {
            self.forgets_what_was_seen_before();
            (self.stays_away, self.in_vain, self.second_of_first, self.alone) = (None, 0, SECOND_OF_FIRST, None);
            self.slowed_at = None;
            self.begins(now, LOOKED_OVER);
            if generated > 0 {
                self.knows_nothing();
            }
        }
    }

    fn counts_again(&mut self, now: Instant) -> bool {
        let (a_menu, before) = (self.always && !self.in_a_world, self.in_a_menu);
        self.in_a_menu = a_menu.then(|| before.unwrap_or(now));
        self.counts = self.on() || !a_menu;
        match (before, a_menu) {
            (Some(since), false) => self.leaves_the_menu(now, since),
            (None, true) if self.on() => self.begins(now, ONCE_KNOWN),
            _ => {}
        }
        self.counts && before.is_some() == a_menu
    }

    fn leaves_the_menu(&mut self, now: Instant, since: Instant) {
        if now.saturating_duration_since(since) >= A_PAUSE {
            (self.waits, self.went_for_its_steps) = (Duration::ZERO, false);
        }
        self.begins_again(now);
    }

    fn comes_back(&mut self, now: Instant) -> Option<Decided> {
        if !self.in_a_world || !std::mem::take(&mut self.rests) {
            return None;
        }
        let (expected, first) = self.in_the_world?;
        (self.verdict, self.announced, self.came_on) = (Verdict::Announced, 0, Some(now));
        (self.in_a_menu, self.counts) = (None, true);
        let verdict = Verdict::Pays;
        Some(Decided { verdict, first, waits: None, expected, later: None, again: None, for_a_menu: true, judged_on: None })
    }

    fn held_by_another(&mut self, now: Instant) {
        self.costs_steps = false;
        self.knows_nothing();
        self.begins_again(now);
    }

    fn knows_nothing(&mut self) {
        (self.verdict, self.judged, self.said, self.rests) = (Verdict::Unknown, None, false, false);
    }

    fn comes(&self) -> bool {
        self.only_told || matches!(self.verdict, Verdict::Announced | Verdict::Pays)
    }

    fn goes_by_its_loss(&self) -> bool {
        let beside_a_generator = self.by_gain && self.beside > 0 && self.led;
        self.always || (beside_a_generator && self.by_steps != Steps::Unwatched && by() != By::Weight)
    }

    fn is_the_generator_s(&self, why: Verdict) -> bool {
        self.beside > 0 && matches!(why, Verdict::Later | Verdict::NoneDrawn)
    }

    fn has_no_world(&mut self, now: Instant) -> bool {
        2 * self.without_a_world.many(now) > self.steps.many(now)
    }

    fn wants_the_screen(&self, now: Instant) -> bool {
        !self.comes() && self.screen.is_none_or(|(read, ms)| ms == 0.0 || now.saturating_duration_since(read) >= HOLDS_FOR)
    }

    fn presents(&mut self, now: Instant, render_ms: Option<f64>) -> Option<Decided> {
        let before = self.presented.replace(now);
        let took = before.map(|before| now.saturating_duration_since(before));
        let Some(took) = took.filter(|took| *took < A_PAUSE) else {
            self.begins_again(now);
            return None;
        };
        if self.verdict == Verdict::Announced {
            self.announced += 1;
            if self.announced == TOLD_AHEAD {
                self.verdict = Verdict::Pays;
                self.begins(now, if self.goes_by_its_loss() { ONCE_KNOWN } else { LOOKED_OVER });
            }
            return None;
        }
        if let Some(back) = self.comes_back(now) {
            return Some(back);
        }
        if self.beside > 0 && !self.in_a_world && !self.comes() {
            self.begins_again(now);
            return None;
        }
        if !self.counts_again(now) {
            return None;
        }
        self.lit += if self.on() && self.in_a_menu.is_none() { took } else { Duration::ZERO };
        self.steps.add(now, ms(took));
        render_ms.into_iter().for_each(|ms| self.renders.add(now, ms));
        self.looks(now)
    }

    fn judges_the_delay_by(&self, [since_its_step, since_its_camera]: [Option<f64>; 2]) -> Option<f64> {
        if self.beside > 0 { since_its_camera } else { since_its_step }
    }

    fn timed(&mut self, now: Instant, first_ms: f64, second_ms: Option<f64>, answered_ms: Option<f64>) {
        if !self.counts {
            return;
        }
        self.firsts.add(now, first_ms);
        second_ms.into_iter().for_each(|ms| self.seconds.add(now, ms));
        answered_ms.into_iter().for_each(|ms| self.answers.add(now, ms));
    }

    fn shown_after(&mut self, now: Instant, SinceTheLook { ms, one_in_the_middle }: SinceTheLook) {
        if self.counts && one_in_the_middle == self.on() {
            self.shown_answers.add(now, ms);
        }
    }

    fn looks(&mut self, now: Instant) -> Option<Decided> {
        if self.looked.is_some_and(|at| now.saturating_duration_since(at) < LOOKS_EVERY) {
            return None;
        }
        self.looked = Some(now);
        let by_the_scene = !self.goes_by_its_loss() || self.stays_away.is_some_and(|(why, _)| self.is_the_generator_s(why));
        if by_the_scene && self.slowed_at.is_none() && self.is_in_another_scene() {
            (self.stays_away, self.in_vain, self.second_of_first) = (None, 0, SECOND_OF_FIRST);
            self.begins(now, NEW_LOOKED_OVER);
        }
        self.follows_the_pace(now);
        self.trusts_less_what_it_cost_long_ago(now);
        if let Some(back) = self.saw_it_pay(now) {
            return Some(back);
        }
        if now.saturating_duration_since(self.since?) < self.waits {
            return None;
        }
        if self.only_told {
            self.tells_its_cost(now);
            return None;
        }
        if self.in_a_menu.is_some() {
            return self.goes_to_rest(now);
        }
        let was_on = self.on();
        if was_on && self.has_no_world(now) {
            self.begins_again(now);
            return None;
        }
        let Some((expected, first)) = self.expects(now) else {
            let long_enough = !self.goes_by_its_loss() || now.saturating_duration_since(self.since?) >= LOOKED_OVER;
            return (was_on && long_enough).then(|| self.none_was_drawn(now)).flatten();
        };
        self.in_the_world = Some((expected, first));
        let later = self.answers_later(now, expected.without, first);
        let verdict = match (self.goes_by_its_loss(), self.beside) {
            (false, _) => self.judges(now, expected, later),
            (true, 0) => self.loses(now, expected, first),
            (true, _) => self.loses_or_answers_later(now, expected, first, later),
        };
        if verdict == Verdict::Unknown || verdict == Verdict::Pays && !was_on && !self.rests_for(now).is_zero() {
            return None;
        }
        let (changes, said) = ((verdict == Verdict::Pays) != was_on, std::mem::replace(&mut self.said, true));
        let judged_on = if changes || !said { self.judged_on(now, verdict) } else { None };
        if changes || self.judged.is_none_or(|at| now.saturating_duration_since(at) >= HOLDS_FOR) {
            (self.verdict, self.judged) = (verdict, Some(now));
        }
        if verdict != Verdict::Pays && self.came_on.is_some() {
            self.stays_away = self.stays_away.or(self.scene_of(verdict));
        }
        if changes {
            self.turned(now);
        }
        let again = (changes && was_on).then(|| self.waits.max(self.rests_for(now)));
        let waits = (self.room.is_some() && !was_on).then(|| 1.0 - first / expected.without.max(f64::MIN_POSITIVE));
        (changes || !said).then_some(Decided { verdict, first, waits, expected, later, again, for_a_menu: false, judged_on })
    }

    fn saw_it_pay(&mut self, now: Instant) -> Option<Decided> {
        let look = self.look?;
        let (least, clearly) = LOOKS[look.looked];
        if now.saturating_duration_since(self.since?) < least {
            return None;
        }
        self.look = None;
        if self.in_a_menu.is_some() || self.has_no_world(now) {
            return None;
        }
        let (step, first, threads) = self.sees(now)?;
        let heavier = first / (self.of_the_card_alone * look.first).max(f64::MIN_POSITIVE);
        let heavier = if heavier > NO_HEAVIER { heavier } else { 1.0 };
        let expected = Expected { without: step, with: heavier * look.with };
        let pays = expected.images() >= 1.0 + self.gain_asked() + MORE_GAIN_TO_COME_ALONE + clearly;
        if !pays || self.is_slow(expected) || self.fed(step / FILLED_NO_LONGER).is_some() {
            self.look = Some(Look { looked: look.looked + 1, ..look }).filter(|look| look.looked < LOOKS.len());
            return None;
        }
        self.sees_it_alone(step, first, threads);
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: seen alone for {:.1} s, the title takes {step:.1} ms a step, {:.1} ms with it: it is back",
            least.as_secs_f64(),
            expected.with
        );
        (self.verdict, self.judged) = (Verdict::Pays, Some(now));
        let left_wrongly = &mut self.left_for[Verdict::AddsTooLittle as usize];
        *left_wrongly = left_wrongly.saturating_sub(1);
        self.turned(now);
        let verdict = Verdict::Pays;
        Some(Decided { verdict, first, waits: None, expected, later: None, again: None, for_a_menu: false, judged_on: None })
    }

    fn sees_it_alone(&mut self, step: f64, first: f64, threads: Option<f64>) {
        if step > AS_LONG * self.least[0] {
            let longer = threads.map_or(1.0, |threads| step / threads.max(first).max(f64::MIN_POSITIVE));
            if (1.0..=MOST_UNSEEN).contains(&longer) {
                self.unseen = longer;
            }
            (self.beside_its_image, self.step_alone) = (longer.clamp(1.0, MOST_BESIDE_ITS_IMAGE), step);
        }
    }

    fn judged_on(&mut self, now: Instant, verdict: Verdict) -> Option<JudgedOn> {
        if !self.by_gain || !self.goes_by_its_loss() || self.by_steps == Steps::Unwatched {
            return None;
        }
        let (weighs, expected) = match verdict {
            Verdict::TooFewSteps => {
                let lasting = self.by_its_parts(now, Weighs::Steps);
                (Weighs::Steps, lasting.filter(|expected| self.is_slow(*expected)).or_else(|| self.lately(now)).or(lasting)?)
            }
            Verdict::AddsTooLittle => (Weighs::Gain, self.by_its_parts(now, Weighs::Gain)?),
            Verdict::Pays if self.has_to_be_worth_it() => (Weighs::Gain, self.by_its_parts(now, Weighs::Gain)?),
            _ => return None,
        };
        Some(JudgedOn { expected, learned: self.learned(self.counted_as(weighs, expected.with)) })
    }

    fn tells_its_cost(&mut self, now: Instant) {
        let in_the_world = self.in_a_menu.is_none() && !self.has_no_world(now);
        let known = self.expects(now).filter(|_| in_the_world);
        let costs = known
            .and_then(|_| self.by_its_parts(now, Weighs::Steps))
            .is_some_and(|expected| self.is_slow(expected) && expected.costs_more_steps_than_it_adds_images(self.pictures));
        if lasts(&mut self.slow_since, costs != self.costs_steps, now, SLOW_FOR) {
            (self.costs_steps, self.slow_since) = (costs, None);
        }
    }

    fn goes_to_rest(&mut self, now: Instant) -> Option<Decided> {
        let (step, first, threads) = self.sees(now)?;
        let seen = threads?.max(first);
        let without = self.alone_with_it(step, seen);
        let fed = self.fed(self.unseen * seen / FILLED_IN_A_MENU);
        let verdict = fed.filter(|_| lasts(&mut self.filled_since, true, now, ONCE_KNOWN));
        if fed.is_none() {
            self.filled_since = None;
        }
        let verdict = verdict?;
        (self.verdict, self.judged, self.rests) = (verdict, Some(now), true);
        let expected = Expected { without, with: step };
        Some(Decided { verdict, first, waits: None, expected, later: None, again: None, for_a_menu: true, judged_on: None })
    }

    fn none_was_drawn(&mut self, now: Instant) -> Option<Decided> {
        let step = self.steps.middle(now)?;
        if self.seconds.middle(now).is_some() {
            return None;
        }
        let (verdict, first) = (Verdict::NoneDrawn, self.firsts.middle(now).unwrap_or_default());
        (self.verdict, self.judged, self.stays_away) = (verdict, Some(now), self.scene_of(verdict));
        self.turned(now);
        let expected = Expected { without: step, with: step };
        let again = Some(self.waits.max(self.rests_for(now)));
        Some(Decided { verdict, first, waits: None, expected, later: None, again, for_a_menu: false, judged_on: None })
    }

    fn answers_later(&mut self, now: Instant, without: f64, first: f64) -> Option<f64> {
        let (after, shown_after) = (self.answers.middle(now)?, self.shown_answers.middle(now));
        if !self.on() {
            let long_enough = self.answers.covers(now, LATER_FOR);
            self.alone = long_enough.then_some(Answered { after, shown_after, step: without, first });
            return None;
        }
        let just_came = self.came_on.is_some_and(|at| now.saturating_duration_since(at) < JUST_CAME);
        let alone = self.alone.filter(|alone| just_came && alone.speaks_for(first))?;
        let to_the_screen = shown_after.zip(alone.shown_after).filter(|_| self.beside > 0 && self.to_the_screen);
        let (after, before) = to_the_screen.unwrap_or((after, alone.after));
        Some(after - before * without / alone.step.max(f64::MIN_POSITIVE))
    }

    fn stays_later(&mut self, now: Instant, later: Option<f64>) -> bool {
        let most = match self.beside {
            0 => self.alone.map_or(0.0, |alone| LATER_BY * alone.after) + self.sooner,
            _ => LATER_BESIDE_A_GENERATOR_MS,
        };
        if !self.led || later.is_none_or(|ms| ms <= most) {
            self.later_since = None;
            return false;
        }
        now.saturating_duration_since(*self.later_since.get_or_insert(now)) >= LATER_FOR
    }

    fn rule(&self) -> &'static Rule {
        match (self.on(), self.led) {
            (false, false) => &COMES_ON,
            (true, false) => &STAYS_ON,
            (false, true) => &COMES_ON_ONCE_LED,
            (true, true) => &STAYS_ON_ONCE_LED,
        }
    }

    fn is_slowed(&self) -> bool {
        matches!(self.verdict, Verdict::TooFewSteps | Verdict::AddsTooLittle)
    }

    fn gain_asked(&self) -> f64 {
        match self.beside {
            _ if !self.by_gain => 0.0,
            0 if self.always && self.room.is_none() && self.by_steps == Steps::Enough => self.least_gain_alone,
            0 => 0.0,
            _ => self.least_gain,
        }
    }

    fn has_to_be_worth_it(&self) -> bool {
        self.gain_asked() > 0.0
    }

    fn remembers_for(&self) -> Duration {
        if self.has_to_be_worth_it() { TRIED_AGAIN.after(self.in_vain.saturating_sub(1)) } else { REMEMBERED_FOR }
    }

    fn follows_the_pace(&mut self, now: Instant) {
        if self.on() || self.slowed_at.is_none() || !self.has_to_be_worth_it() {
            return;
        }
        let Some(pace) = self.steps.middle_of_the_last(now, LATELY).filter(|_| self.steps.covers(now, LATELY)) else { return };
        let judged = *self.judged_at.get_or_insert(pace);
        let another = pace.max(judged) > ANOTHER_PACE * pace.min(judged);
        let lasting = lasts(&mut self.another_pace_since, another, now, ANOTHER_PACE_FOR);
        let rested = !self.is_worth_it_alone()
            || self.slowed_at.is_none_or(|at| now.saturating_duration_since(at) >= ALONE_LOOKED_AT_AGAIN);
        if lasting && rested && self.came_on.is_none_or(|at| now.saturating_duration_since(at) >= TRIED_AGAIN.least) {
            self.forgets_the_place_it_left();
            self.slowed_at = None;
            self.waits = Duration::ZERO;
        }
    }

    fn adds_too_little(&mut self, now: Instant) -> bool {
        if !self.has_to_be_worth_it() {
            return false;
        }
        let (on, free) = (self.on(), Pace::of(self.least_steps.saturating_add_signed(MORE_TO_BE_FREE), 0.0));
        let (more, leaves_after) = match self.beside {
            0 => (MORE_GAIN_TO_COME_ALONE, LITTLE_FOR * (1 << self.left_wrongly)),
            _ => (MORE_GAIN_TO_COME, FEWER_FOR),
        };
        let least = 1.0 + self.gain_asked() + if on { 0.0 } else { more };
        let weighed_to = if self.beside == 0 { f64::INFINITY } else { free.step_ms };
        let little = self.by_its_parts(now, Weighs::Gain).is_some_and(|expected| {
            expected.with > expected.without + AS_LONG_ALONE_MS && expected.with <= weighed_to && expected.images() < least
        });
        let little = lasts(&mut self.little_since, little, now, if on { leaves_after } else { Duration::ZERO });
        if !on || self.beside > 0 {
            return little;
        }
        if self.little_since.is_none() && self.may_pay_no_longer(now) {
            self.looked_again_at = Some(now);
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: what it adds here is in doubt: it goes to see what the title shows alone, for {:.1} to {:.0} s \
                 where it pays, for {} s or more where it does not",
                LOOKS[0].0.as_secs_f64(),
                LOOKS[LOOKS.len() - 1].0.as_secs_f64(),
                ALONE_LOOKED_AT_AGAIN.as_secs()
            );
            return true;
        }
        little && self.came_on.is_none_or(|at| now.saturating_duration_since(at) >= ALONE_LOOKED_AT_AGAIN)
    }

    fn forgets_the_place_it_left(&mut self) {
        let [least, most] = SECOND_REMEMBERED_WITHIN;
        self.unforeseen = 1.0;
        self.second_of_first =
            if self.is_worth_it_alone() { self.second_of_first.clamp(least, most) } else { SECOND_OF_FIRST };
    }

    fn trusts_less_what_it_cost_long_ago(&mut self, now: Instant) {
        let Some((left, was)) = self.left_a_card_of.filter(|_| !self.on() && self.is_worth_it_alone()) else { return };
        let Some(is) = self.firsts.middle_of_the_last(now, LATELY) else { return };
        let another = was.max(is) > ANOTHER_PACE * was.min(is);
        let lasting = lasts(&mut self.another_card_since, another, now, ANOTHER_PACE_FOR);
        if lasting && now.saturating_duration_since(left) >= REMEMBERED_FOR {
            self.left_a_card_of = Some((now, was));
            self.second_of_first = f64::midpoint(self.second_of_first, SECOND_OF_FIRST);
        }
    }

    fn learns_what_the_card_took_alone(&mut self, first: f64) {
        if let Some(alone) = self.first_alone.take() {
            let [least, most] = OF_THE_CARD_ALONE_WITHIN;
            self.of_the_card_alone = (alone / first.max(f64::MIN_POSITIVE)).clamp(least, most);
        }
    }

    fn forgets_what_was_seen_before(&mut self) {
        (self.threads_alone, self.of_the_threads_alone) = (None, None);
        (self.left_for_little_at, self.left_wrongly, self.left_a_card_of, self.left_for) = (None, 0, None, [0; REASONS]);
    }

    fn learns_what_the_threads_took_alone(&mut self, now: Instant, threads: f64) {
        let Some(alone) = self.threads_alone else { return };
        let settled = self.came_on.is_some_and(|at| now.saturating_duration_since(at) >= SETTLED_AFTER);
        let settled = settled && self.steps.covers(now, SETTLED_FROM);
        let once_settled = self.threads_over(now, SETTLED_OVER).filter(|_| settled);
        if once_settled.is_some() {
            self.threads_alone = None;
        }
        let (least, [_, most]) = (self.least_of_the_threads_alone(), OF_THE_THREADS_ALONE_WITHIN);
        let threads = once_settled.unwrap_or(threads).max(f64::MIN_POSITIVE);
        self.of_the_threads_alone = Some((alone / threads).clamp(least, most));
    }

    fn may_pay_no_longer(&mut self, now: Instant) -> bool {
        let Some(came) = self.came_on.filter(|_| self.is_worth_it_alone()) else { return false };
        let Some((step, first, Some(threads))) = self.sees(now) else { return false };
        let shown_for = now.saturating_duration_since(came);
        if shown_for < LIVED_FROM {
            (self.lived_at_first, self.another_scene_since, self.in_doubt_since) = (None, None, None);
            return false;
        }
        let lived = [step, first, threads];
        if self.lived_at_first.is_none() {
            self.images_at_first = (Expected { without: self.step_alone, with: step }).images();
        }
        let at_first = *self.lived_at_first.get_or_insert(lived);
        let another = at_first.iter().zip(lived).any(|(was, is)| was.max(is) > ANOTHER_PACE * was.min(is));
        let another_scene = lasts(&mut self.another_scene_since, another, now, ANOTHER_PACE_FOR);
        let at_least = (OF_THE_CARD_ALONE * first).max(self.least_of_the_threads_alone() * threads);
        let could_be_back = self.slow_since.is_none() && step <= Pace::of(self.least_steps, 0.0).step_ms;
        let doubt = could_be_back && (Expected { without: at_least, with: step }).images() < 1.0 + self.gain_asked();
        if !lasts(&mut self.in_doubt_since, doubt, now, IN_DOUBT_FOR) {
            return false;
        }
        let not_lately = self.looked_again_at.is_none_or(|at| now.saturating_duration_since(at) >= REMEMBERED_FOR);
        let many_processors = self.slower_alone <= ON_MANY_PROCESSORS;
        let paid_well = !many_processors && !another_scene && self.images_at_first > PAID_WELL;
        let remembered_for = if paid_well { REMEMBERED_WHERE_IT_PAID } else { REMEMBERED_FOR };
        let at_once = many_processors && another_scene && not_lately && shown_for >= LOOKS_AGAIN_AFTER;
        at_once || shown_for >= remembered_for
    }

    fn least_of_the_threads_alone(&self) -> f64 {
        if self.slower_alone > ON_MANY_PROCESSORS { self.slower_alone } else { OF_THE_THREADS_ALONE_WITHIN[0] }
    }

    fn threads_lately(&self, now: Instant) -> Option<f64> {
        self.threads_over(now, LATELY)
    }

    fn threads_over(&self, now: Instant, time: Duration) -> Option<f64> {
        let last = |recent: &Recent| recent.middle_of_the_last(now, time);
        let (step, renders) = (last(&self.steps)?, last(&self.renders)?);
        Some(renders.max(last(&self.update_waits).map_or(0.0, |waits| step - waits)))
    }

    fn is_slow(&self, expected: Expected) -> bool {
        let at = |more: i32, images: f64| Pace::of(self.least_steps.saturating_add_signed(more), images);
        let (free, freed) = (at(MORE_TO_BE_FREE, 0.0), at(MORE_TO_BE_BACK_FREE, 0.0));
        let (little_under, chosen) = (at(A_LITTLE_UNDER, MANY_MORE_IMAGES), at(0, MANY_MORE_IMAGES));
        let lacks = match (self.by_steps, self.on(), self.slowed_at.is_some() && !self.added_too_little) {
            (Steps::Strict, false, _) => expected.lacks(COMES_AT_STRICTLY),
            (Steps::Strict, true, _) => expected.lacks(STAYS_AT_STRICTLY),
            (_, true, _) => expected.lacks(&[free, at(0, MORE_IMAGES), little_under]),
            (_, false, false) => expected.lacks(&[free, little_under]),
            (_, false, true) => expected.lacks(&[freed, chosen]),
        };
        lacks > 0.0
    }

    fn leaves_too_few_steps(&mut self, now: Instant) -> bool {
        if self.by_steps == Steps::Unwatched {
            return false;
        }
        let slow = self.by_its_parts(now, Weighs::Steps).is_some_and(|expected| self.is_slow(expected));
        if !self.on() {
            return slow;
        }
        let lately = self.lately(now).is_some_and(|lately| self.is_slow(lately));
        let lately = lasts(&mut self.slow_lately_since, lately, now, SLOW_FOR);
        lasts(&mut self.slow_since, slow, now, SLOW_FOR) || lately
    }

    fn short_or_slowed(&self) -> Verdict {
        let slow = self.on() && (self.slow_since.is_some() || self.slow_lately_since.is_some());
        if slow { Verdict::TooFewSteps } else { Verdict::CardShort }
    }

    fn by_its_parts(&mut self, now: Instant, weighs: Weighs) -> Option<Expected> {
        let (step, first, threads) = self.sees(now)?;
        if self.on() {
            let threads = threads?;
            self.learns_what_the_card_took_alone(first);
            self.learns_what_the_threads_took_alone(now, threads);
            return Some(Expected { without: self.alone_by_its_parts(step, first, threads, weighs), with: step });
        }
        Some(Expected { without: step, with: self.with_it(step, first / OF_THE_CARD_ALONE) })
    }

    fn with_it(&self, step: f64, first: f64) -> f64 {
        let longer = if self.slowed_at.is_some() { self.unforeseen } else { 1.0 };
        (longer * step.max(first * (1.0 + self.second_of_first))).max(self.least[1])
    }

    fn lately(&self, now: Instant) -> Option<Expected> {
        let last = |recent: &Recent| recent.middle_of_the_last(now, LATELY);
        let (step, first, _) = (last(&self.steps)?, last(&self.firsts)?, last(&self.seconds)?);
        let threads = self.threads_lately(now)?;
        Some(Expected { without: self.alone_by_its_parts(step, first, threads, Weighs::Steps), with: step })
    }

    fn longer_than_foreseen(&self, now: Instant) -> Option<f64> {
        let last = |recent: &Recent| recent.middle_of_the_last(now, LATELY);
        let once_alone = if self.added_too_little { self.of_the_card_alone } else { 1.0 };
        let both = once_alone * (last(&self.firsts)? + last(&self.seconds)?) / OF_THE_CARD_ALONE;
        let Expected { without, with } = self.lately(now)?;
        Some((with / without.max(both).max(f64::MIN_POSITIVE)).clamp(1.0, MOST_UNFORESEEN))
    }

    fn judges(&mut self, now: Instant, expected: Expected, later: Option<f64>) -> Verdict {
        let (rule, stays_later) = (self.rule(), self.stays_later(now, later));
        let [alone, both] = self.least;
        if self.leaves_too_few_steps(now) {
            return self.fed_or_slowed(expected);
        }
        let counts_both = both > alone;
        if !expected.follows(rule) {
            let by_the_limit = counts_both && expected.with <= AS_LONG * both;
            return if by_the_limit { self.fed_by_the_limit() } else { self.short_or_slowed() };
        }
        if counts_both && expected.without <= rule.of_the_screen * alone {
            return self.fed_by_the_limit();
        }
        if expected.without <= rule.of_the_screen * self.screen_ms() {
            return Verdict::ScreenFed;
        }
        if stays_later { Verdict::Later } else { Verdict::Pays }
    }

    fn loses(&mut self, now: Instant, Expected { without, with }: Expected, first: f64) -> Verdict {
        let on = self.on();
        let slowed = self.leaves_too_few_steps(now);
        let (fed, lasting) =
            if on { (self.fed(without), FILLED_FOR) } else { (self.fed(without / FILLED_NO_LONGER), Duration::ZERO) };
        if let (true, Some(fed)) = (lasts(&mut self.filled_since, fed.is_some(), now, lasting), fed) {
            self.waits_since = None;
            return fed;
        }
        if slowed {
            return self.fed_or_slowed(Expected { without, with });
        }
        if self.adds_too_little(now) {
            return Verdict::AddsTooLittle;
        }
        let longest = if self.went_for_its_steps { LONGEST_TO_COME_BACK_MS } else { LONGEST_STEP_MS };
        let longer = with > longest.max(without + AS_LONG_ALONE_MS);
        if !on {
            let room = self.finds_room(now, first, without);
            return if longer { Verdict::CardShort } else { room };
        }
        let least = if self.room.is_some() { 1.0 } else { OF_THE_TITLE_S_IMAGES };
        let fewer = (self.beside == 0 || !self.has_to_be_worth_it()) && 2.0 * without < least * with;
        self.went_for_its_steps = lasts(&mut self.longer_since, longer, now, LONGER_FOR);
        let too_few = lasts(&mut self.fewer_since, fewer, now, FEWER_FOR);
        if self.went_for_its_steps || too_few { self.short_or_slowed() } else { Verdict::Pays }
    }

    fn loses_or_answers_later(&mut self, now: Instant, expected: Expected, first: f64, later: Option<f64>) -> Verdict {
        let answers_later = self.stays_later(now, later);
        let just_looked = self.since.is_some_and(|since| now.saturating_duration_since(since) < LOOKED_OVER);
        let compares_with_nothing = !self.on() && self.alone.is_none() && just_looked;
        match self.loses(now, expected, first) {
            Verdict::Pays if compares_with_nothing => Verdict::Unknown,
            Verdict::Pays if answers_later => Verdict::Later,
            verdict => verdict,
        }
    }

    fn finds_room(&mut self, now: Instant, first: f64, step: f64) -> Verdict {
        let Some(room) = self.room else { return Verdict::Pays };
        let waits = first <= (1.0 - room) * step;
        if lasts(&mut self.waits_since, waits, now, ROOM_FOR) {
            return Verdict::Pays;
        }
        if waits && self.verdict == Verdict::Unknown { Verdict::Unknown } else { Verdict::CardShort }
    }

    fn is_worth_it_alone(&self) -> bool {
        self.beside == 0 && self.has_to_be_worth_it()
    }

    fn goes_for_a_loss(&mut self, now: Instant) {
        if self.lit >= HAS_HELD {
            self.in_vain = 0;
        }
        let slowed = self.is_slowed();
        if !slowed {
            self.second_of_first = SECOND_OF_FIRST;
        }
        let least = match slowed {
            true if self.has_to_be_worth_it() => NOT_IN_VAIN,
            _ if self.room.is_some() || slowed => HAS_HELD,
            _ => BARELY_HELD,
        };
        let barely_held = (self.verdict == Verdict::CardShort || slowed) && self.lit < least;
        let waits = match self.verdict {
            _ if barely_held => GONE_SOON.after(self.in_vain),
            _ if slowed && self.is_worth_it_alone() => ALONE_LOOKED_AT_AGAIN,
            _ if slowed => SLOWED_LOOKED_AT_AGAIN,
            Verdict::CardShort | Verdict::NoneDrawn => LOOKED_AT_AGAIN,
            _ => ONCE_KNOWN,
        };
        self.in_vain += u32::from(barely_held);
        self.begins(now, waits);
    }

    fn fed(&self, without: f64) -> Option<Verdict> {
        let [alone, both] = self.least;
        if both > alone && without <= alone {
            return Some(self.fed_by_the_limit());
        }
        (without <= self.screen_ms()).then_some(Verdict::ScreenFed)
    }

    fn fed_or_slowed(&self, Expected { without, with }: Expected) -> Verdict {
        let [alone, both] = self.least;
        if both > alone && with <= AS_LONG * both {
            return self.fed_by_the_limit();
        }
        self.fed(without).unwrap_or(Verdict::TooFewSteps)
    }

    fn screen_ms(&self) -> f64 {
        self.screen.map_or(0.0, |(_, ms)| self.pictures * ms)
    }

    fn fed_by_the_limit(&self) -> Verdict {
        if self.least[0] <= JUST_UNDER * self.screen_ms() { Verdict::ScreenFed } else { Verdict::LimitFed }
    }

    fn turned(&mut self, now: Instant) {
        self.said = false;
        if self.on() {
            if let Some(left) = self.left_for_little_at.take() {
                let wrongly = now.saturating_duration_since(left) <= BACK_AT_ONCE;
                self.left_wrongly = if wrongly { (self.left_wrongly + 1).min(MOST_LEFT_WRONGLY) } else { 0 };
            }
            (self.verdict, self.announced, self.came_on, self.stays_away) = (Verdict::Announced, 0, Some(now), None);
            (self.lit, self.first_alone) = (Duration::ZERO, self.firsts.middle_of_the_last(now, LATELY));
            let not_held = self.steps.middle_of_the_last(now, LATELY).is_some_and(|step| step > AS_LONG * self.least[0]);
            self.threads_alone = self.threads_lately(now).filter(|_| not_held);
            return;
        }
        self.leaves_once_more();
        (self.added_too_little, self.judged_at) = (self.verdict == Verdict::AddsTooLittle, None);
        self.left_a_card_of =
            self.firsts.middle_of_the_last(now, LATELY).map(|first| (now, self.of_the_card_alone * first));
        self.another_card_since = None;
        self.left_for_little_at = (self.added_too_little && self.looked_again_at != Some(now)).then_some(now);
        let last = |recent: &Recent| recent.middle_of_the_last(now, BEFORE_A_LOOK).filter(|_| self.is_worth_it_alone());
        let look = last(&self.steps).zip(last(&self.firsts)).filter(|_| self.added_too_little);
        let (slowed, soon) = (self.is_slowed(), self.lit < HAS_HELD || self.added_too_little);
        self.slowed_at = slowed.then_some(now);
        self.unforeseen = self.longer_than_foreseen(now).filter(|_| soon).unwrap_or(1.0);
        if slowed || (self.goes_by_its_loss() && !self.is_the_generator_s(self.verdict)) {
            self.goes_for_a_loss(now);
            self.look = look.map(|(with, first)| Look { with, first, looked: 0 });
            return;
        }
        if self.came_on.is_none_or(|at| now.saturating_duration_since(at) >= HAS_HELD) {
            self.in_vain = 0;
        }
        if matches!(self.verdict, Verdict::CardShort | Verdict::Later) {
            self.second_of_first = SECOND_OF_FIRST;
        }
        if matches!(self.verdict, Verdict::ScreenFed | Verdict::LimitFed) {
            return self.begins(now, LEFT_ALONE.least);
        }
        let alone = if self.verdict == Verdict::NoneDrawn { NONE_CAME } else { LEFT_ALONE };
        self.begins(now, alone.after(self.in_vain));
        self.in_vain = self.in_vain.saturating_add(1);
    }

    fn middle(&self) -> fn(&mut Recent, Instant) -> Option<f64> {
        if self.goes_by_its_loss() { Recent::middle_of_the_time } else { Recent::middle }
    }

    fn sees(&mut self, now: Instant) -> Option<(f64, f64, Option<f64>)> {
        let middle = self.middle();
        let (step, first) = (middle(&mut self.steps, now)?, middle(&mut self.firsts, now)?);
        let update = middle(&mut self.update_waits, now).map_or(0.0, |waits| step - waits);
        Some((step, first, middle(&mut self.renders, now).map(|title| title.max(update))))
    }

    fn alone_with_it(&self, step: f64, seen: f64) -> f64 {
        (self.unseen * seen).max(self.least[0]).min(step)
    }

    fn counted_as(&self, weighs: Weighs, step: f64) -> Weighs {
        let enough = self.beside == 0 && step <= Pace::of(self.least_steps, 0.0).step_ms;
        if enough { Weighs::Gain } else { weighs }
    }

    fn learned(&self, weighs: Weighs) -> Option<Learned> {
        let longer = match weighs {
            Weighs::Steps => self.beside_its_image.min(MOST_UNSEEN),
            Weighs::Gain => self.beside_its_image,
        };
        let counts = self.has_to_be_worth_it() && (self.beside > 0 || weighs == Weighs::Gain);
        let [longest, of_the_threads] = match self.beside {
            0 => [NO_LONGER_THAN * self.step_alone, self.of_the_threads_alone.unwrap_or(self.slower_alone)],
            _ => [f64::INFINITY, self.slower_alone],
        };
        counts.then_some(Learned { of_the_card: self.of_the_card_alone, of_the_threads, longer, longest })
    }

    fn alone_by_its_parts(&self, step: f64, first: f64, threads: f64, weighs: Weighs) -> f64 {
        let (of_the_card, of_the_threads) = (OF_THE_CARD_ALONE, self.slower_alone);
        let unless_learned = Learned { of_the_card, of_the_threads, longer: 1.0, longest: f64::INFINITY };
        let Learned { of_the_card, of_the_threads, longer, longest } =
            self.learned(self.counted_as(weighs, step)).unwrap_or(unless_learned);
        let works = (of_the_card * first).max(of_the_threads * threads);
        (longer * works).min(longest).max(works).max(self.least[0]).min(step)
    }

    fn expects(&mut self, now: Instant) -> Option<(Expected, f64)> {
        let (step, first, threads) = self.sees(now)?;
        let by_its_parts = self.room.is_some() || self.by_steps == Steps::Strict;
        if !self.on() {
            if self.slowed_at.is_some_and(|at| now.saturating_duration_since(at) >= self.remembers_for()) {
                self.forgets_the_place_it_left();
            }
            self.sees_it_alone(step, first, threads);
            let first_of_two = if by_its_parts { first / OF_THE_CARD_ALONE } else { first };
            return Some((Expected { without: step, with: self.with_it(step, first_of_two) }, first));
        }
        let ([least, most], middle) = (SECOND_WITHIN, self.middle());
        self.second_of_first = (middle(&mut self.seconds, now)? / first.max(f64::MIN_POSITIVE)).clamp(least, most);
        let threads = threads?;
        let without = match by_its_parts {
            true => self.alone_by_its_parts(step, first, threads, Weighs::Gain),
            false => self.alone_with_it(step, threads.max(first)),
        };
        Some((Expected { without, with: step }, first))
    }
}

fn lasts(since: &mut Option<Instant>, so: bool, now: Instant, time: Duration) -> bool {
    if !so {
        *since = None;
        return false;
    }
    now.saturating_duration_since(*since.get_or_insert(now)) >= time
}

fn ms(time: Duration) -> f64 {
    1e3 * time.as_secs_f64()
}

fn judged_by(value: Option<&str>) -> By {
    let percent = |said: &str| said.parse().ok().filter(|percent| (2.0..100.0).contains(percent));
    match value.map(str::trim) {
        Some("1" | "on" | "true") => By::Weight,
        said => said.and_then(percent).map_or(By::Loss, |percent: f64| By::Room(percent / 1e2)),
    }
}

fn by() -> By {
    static BY: std::sync::OnceLock<By> = std::sync::OnceLock::new();
    *BY.get_or_init(|| judged_by(std::env::var(WORTH_SWITCH).ok().as_deref()))
}

fn steps_by(value: &str) -> Option<Steps> {
    match value {
        "0" | "off" | "false" => Some(Steps::Unwatched),
        "strict" => Some(Steps::Strict),
        "1" | "on" | "true" => Some(Steps::Enough),
        _ => None,
    }
}

fn left_by(value: &str) -> Option<u32> {
    value.parse().ok().filter(|steps| middle_image::STEPS_LEFT.contains(steps))
}

fn gain_by(value: &str) -> Option<f64> {
    value.parse().ok().filter(|percent| (0.0..=50.0).contains(percent)).map(|percent: f64| percent / 1e2)
}

fn taken<T>(switch: &str, value: Option<&str>, read: fn(&str) -> Option<T>, takes: &str) -> Option<T> {
    let value = value.map(str::trim).filter(|value| !value.is_empty())?;
    let read = read(value);
    if read.is_none() {
        tracing::warn!(target: "coroq_gpu::host", value, "the image in the middle: {switch} takes {takes}: it stays as usual");
    }
    read
}

fn by_hand() -> (Steps, Option<u32>, [f64; 2]) {
    static BY_HAND: std::sync::OnceLock<(Steps, Option<u32>, [f64; 2])> = std::sync::OnceLock::new();
    *BY_HAND.get_or_init(|| {
        let [steps, least, gain, alone] =
            [STEPS_SWITCH, LEAST_SWITCH, GAIN_SWITCH, GAIN_ALONE_SWITCH].map(|switch| std::env::var(switch).ok());
        let steps = taken(STEPS_SWITCH, steps.as_deref(), steps_by, "0, 1 or strict").unwrap_or(Steps::Enough);
        let left = taken(LEAST_SWITCH, least.as_deref(), left_by, &format!("one of {:?}", middle_image::STEPS_LEFT));
        let gains = [(GAIN_SWITCH, gain, GAIN_BESIDE_A_GENERATOR), (GAIN_ALONE_SWITCH, alone, GAIN_ALONE)];
        let gains = gains.map(|(switch, said, usual)| {
            taken(switch, said.as_deref(), gain_by, "a number of percent from 0 to 50, without the sign").unwrap_or(usual)
        });
        (steps, left, gains)
    })
}

fn looks_as_far_as_the_screen() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static TURNS: Turns = Turns::of(TO_THE_SCREEN_SWITCH);
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var(TO_THE_SCREEN_SWITCH).map_or(true, |said| said.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            asked,
            "the image in the middle: beside a generator told the camera as the mouse turned it last, how much later the mouse shows is \
             counted until the title's image is given to the screen ({TO_THE_SCREEN_SWITCH}=0: until the card has drawn it)"
        );
        asked
    });
    asked && TURNS.on()
}

fn minds_a_limit_alone() -> bool {
    static MINDS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MINDS.get_or_init(|| {
        let minds = std::env::var(LIMIT_ALONE_SWITCH).map_or(true, |said| said.trim() != "0");
        tracing::info!(
            minds,
            "the image in the middle: always shown, it stays away where a frame rate limit counts both images of a step and would leave \
             the title fewer than 28.5 of its own a second ({LIMIT_ALONE_SWITCH}=0: beside a generator only)"
        );
        minds
    })
}

fn comes_back_less_often() -> bool {
    static LESS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LESS.get_or_init(|| {
        let less = std::env::var(RETURNS_SWITCH).map_or(true, |said| said.trim() != "0");
        tracing::info!(
            less,
            "the image in the middle, on Auto, on a screen whose refresh rate nobody can tell: once it has left more than {LEFT_AS_BEFORE} \
             times for the same reason, it is back once in {} s at the most, unless it sees that it left by mistake, until a setting or \
             the screen changes ({RETURNS_SWITCH}=0: as often as it seems to pay)",
            COMES_BACK_EVERY.as_secs()
        );
        less
    })
}

fn by_steps() -> Steps {
    by_hand().0
}

fn least_steps() -> u32 {
    by_hand().1.unwrap_or_else(middle_image::least_steps)
}

fn slower_alone(processors: usize) -> f64 {
    match processors {
        ..=12 => 1.28,
        ..=16 => 1.15,
        _ => ON_MANY_PROCESSORS,
    }
}

fn in_force() -> Setting {
    (dlss::render_size_after_reset(), dlss::upscaler(), rays_off())
}

fn worth() -> MutexGuard<'static, Worth> {
    WORTH.lock().unwrap_or_else(|e| e.into_inner())
}

fn only_told() -> bool {
    by_steps() != Steps::Unwatched && !by_itself() && super::asked() && !middle_image::turned_off()
}

fn looked_at() -> bool {
    by_itself() || only_told()
}

pub(crate) fn costs_steps() -> bool {
    COSTS_STEPS.load(Ordering::Relaxed) && only_told()
}

pub(super) fn refuses() -> Option<Refused> {
    const PAYS: u8 = Verdict::Pays as u8;
    const CARD_SHORT: u8 = Verdict::CardShort as u8;
    const TOO_FEW_STEPS: u8 = Verdict::TooFewSteps as u8;
    const ADDS_TOO_LITTLE: u8 = Verdict::AddsTooLittle as u8;
    const SCREEN_FED: u8 = Verdict::ScreenFed as u8;
    const NONE_DRAWN: u8 = Verdict::NoneDrawn as u8;
    const LATER: u8 = Verdict::Later as u8;
    const LIMIT_FED: u8 = Verdict::LimitFed as u8;
    const ANNOUNCED: u8 = Verdict::Announced as u8;
    match VERDICT.load(Ordering::Relaxed) {
        _ if !by_itself() => too_many_for_the_limit(dlssfg::fewest_with_the_middle(), limit_holds, minds_a_limit_alone),
        PAYS => None,
        CARD_SHORT | ADDS_TOO_LITTLE => Some(Refused::CardShort),
        TOO_FEW_STEPS => Some(Refused::TooFewSteps),
        SCREEN_FED => Some(Refused::ScreenFed),
        NONE_DRAWN => Some(Refused::NoneDrawn),
        LATER => Some(Refused::Later),
        LIMIT_FED => Some(Refused::LimitFed),
        ANNOUNCED => Some(Refused::Announced),
        _ => Some(Refused::NotKnown),
    }
}

fn too_many_for_the_limit(generated: u32, holds: impl FnOnce(u32) -> bool, minds_it_alone: impl FnOnce() -> bool) -> Option<Refused> {
    match holds(2 * (generated + 1)) {
        true => None,
        false if generated > 0 => Some(Refused::LimitTooLow),
        false => minds_it_alone().then_some(Refused::LimitTooLowAlone),
    }
}

pub(super) fn held_by_another() {
    if looked_at() {
        VERDICT.store(Verdict::Unknown as u8, Ordering::Relaxed);
        worth().held_by_another(Instant::now());
    }
}

pub(in crate::host) fn shows_no_world() {
    if looked_at() {
        worth().without_a_world.add(Instant::now(), 0.0);
    }
}

pub(crate) struct Presenting(());

impl Drop for Presenting {
    fn drop(&mut self) {
        VERDICT.store(worth().verdict as u8, Ordering::Relaxed);
        crate::host::middle::stood_on_this_thread();
        TURN_WAITED.set(Duration::ZERO);
        RETURNED.set(Some(Instant::now()));
    }
}

fn comes_or_goes(from: u8, to: Verdict) -> bool {
    (from == Verdict::Pays as u8) != (to == Verdict::Pays)
}

pub(crate) fn title_presents() -> Option<Presenting> {
    let only_told = only_told();
    if !by_itself() && !only_told {
        if COSTS_STEPS.swap(false, Ordering::Relaxed) {
            worth().costs_steps = false;
        }
        return None;
    }
    let now = Instant::now();
    let stood = crate::host::middle::stood_on_this_thread() + TURN_WAITED.take();
    let generated = dlssfg::generated_with_the_middle();
    let beside = if dlssfg::serves_the_middle() { dlssfg::asked_each() } else { 0 };
    let alone = dlssfg::fewer_than_chosen().map_or(generated, |[_, chosen]| chosen);
    let by_gain = middle_image::by_gain();
    let to_the_screen = by_gain && beside > 0 && mouse_is_read_again() && looks_as_far_as_the_screen();
    let least = [alone, 2 * dlssfg::generated_once_held(generated, alone) + 1].map(|more| title_rate_allowed(more).map_or(0.0, |images| 1e3 / images));
    let render_ms = RETURNED.take().map(|returned| ms(now.saturating_duration_since(returned).saturating_sub(stood)));
    let wants_the_screen = worth().wants_the_screen(now);
    let screen = wants_the_screen.then(|| (now, super::interval_waited_for().map_or(0.0, ms)));
    let (decided, verdict, always, room) = {
        let mut worth = worth();
        let led = led_by_the_title() && !on_a_slow_screen(2 * (1 + generated));
        (worth.screen, worth.led) = (screen.or(worth.screen), led);
        worth.waits_for(super::screen_clock::screens(), comes_back_less_often() && super::waits_for_a_rate_nobody_knows(), least);
        (worth.pictures, worth.to_the_screen) = (f64::from(1 + alone), to_the_screen);
        worth.sooner = ms(crate::presentation::lead::sooner_for_the_camera());
        worth.goes_beside(now, beside);
        worth.is_only_told(now, only_told);
        (worth.by_steps, worth.by_gain, [worth.least_gain, worth.least_gain_alone]) = (by_steps(), by_gain, by_hand().2);
        (worth.always, worth.in_a_world) = (worth.led && beside == 0 && by() != By::Weight, world_drawn_for().is_some());
        worth.room = by().room().filter(|_| worth.always);
        if worth.room.is_some() || worth.by_steps != Steps::Unwatched {
            worth.slower_alone = slower_alone(processors::fast());
        }
        worth.is_set_to(now, in_force());
        worth.leaves_at_least(now, least_steps());
        let decided = worth.presents(now, render_ms);
        COSTS_STEPS.store(worth.costs_steps, Ordering::Relaxed);
        (decided, worth.verdict, worth.goes_by_its_loss(), worth.room)
    };
    if !comes_or_goes(VERDICT.load(Ordering::Relaxed), verdict) {
        VERDICT.store(verdict as u8, Ordering::Relaxed);
    }
    if let Some(decided) = decided {
        if verdict == Verdict::Announced {
            halfway::expects(Duration::from_secs_f64(decided.expected.with / 1e3), now);
        }
        say(decided, always, room, beside > 0);
    }
    Some(Presenting(()))
}

pub(crate) fn update_waited(waited: Duration) {
    if looked_at()
        && let Ok(mut worth) = WORTH.try_lock()
        && worth.counts
    {
        worth.update_waits.add(Instant::now(), ms(waited));
    }
}

pub(crate) fn turn_waited(waited: Duration) {
    if looked_at() {
        TURN_WAITED.set(TURN_WAITED.get() + waited);
    }
}

pub(in crate::host) fn timed(first_ms: f64, second_ms: Option<f64>, since_its_step_and_its_camera_ms: [Option<f64>; 2]) {
    if looked_at() {
        let mut worth = worth();
        let answered_ms = worth.judges_the_delay_by(since_its_step_and_its_camera_ms);
        worth.timed(Instant::now(), first_ms, second_ms, answered_ms);
    }
}

pub(in crate::host) fn shown_after(shown: SinceTheLook) {
    if looked_at() {
        worth().shown_after(Instant::now(), shown);
    }
}

fn at_the_log_s_time(later: Duration) -> String {
    let since_midnight = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().saturating_add(later).as_secs() % 86_400;
    format!("{:02}:{:02}:{:02}Z", since_midnight / 3600, since_midnight / 60 % 60, since_midnight % 60)
}

fn say(
    Decided { verdict, first, waits, expected, later, again, for_a_menu, judged_on }: Decided,
    always: bool,
    room: Option<f64>,
    by_the_mouse: bool,
) {
    let Expected { without, with } = judged_on.map_or(expected, |judged_on| judged_on.expected);
    let learned = judged_on.and_then(|judged_on| judged_on.learned).map_or(String::new(), |learned| {
        let Learned { of_the_card, of_the_threads, longer, .. } = learned;
        format!(
            " (alone it is counted {:.0} % of its time beside the extra image, the title's threads {of_the_threads:.2} times \
             theirs, and the title waits {longer:.2} times as long as its work: learned while that image was off)",
            1e2 * of_the_card
        )
    });
    let who = if by_the_mouse { "mouse" } else { "player" };
    let fed = matches!(verdict, Verdict::ScreenFed | Verdict::LimitFed);
    let in_a_menu = if for_a_menu && fed { "; back as soon as the world is shown" } else { "" };
    let again = again.map_or(in_a_menu.to_owned(), |waits| {
        let sooner = match verdict {
            Verdict::ScreenFed | Verdict::LimitFed if always => ", and until the title alone gives less than 90 % of it",
            _ if always && by_the_mouse && !matches!(verdict, Verdict::Later | Verdict::NoneDrawn) => {
                ", or when the size, the upscaler or ray tracing changes"
            }
            _ if always && !by_the_mouse => {
                ", after a menu or a loading screen, or when the size, the upscaler or ray tracing changes"
            }
            Verdict::ScreenFed | Verdict::LimitFed => ", or as soon as the title's image takes the card twice as long",
            _ => ", or as soon as the title's image takes the card a fifth less",
        };
        let if_it_waits = room.map_or(String::new(), |room| format!(", once the card waits {:.0} % of the time", 1e2 * room));
        format!("; tried again in {} s, at {}{sooner}{if_it_waits}", waits.as_secs(), at_the_log_s_time(waits))
    });
    if verdict == Verdict::NoneDrawn {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: none was drawn in {} seconds, so the title goes on alone for a while; the line on what \
             is not drawn says why ({SWITCH}=auto){again}",
            LOOKED_OVER.as_secs()
        );
        return;
    }
    let images = |a_step: f64, step_ms: f64| 1e3 * a_step / step_ms.max(f64::MIN_POSITIVE);
    let later = later.map_or(String::new(), |ms| format!(", and what the {who} does shows {ms:+.1} ms from where it did without it"));
    let waits = waits.zip(room).map_or(String::new(), |(waits, room)| {
        let (waits, room, seconds) = (1e2 * waits, 1e2 * room, ROOM_FOR.as_secs());
        format!(" and waits {waits:.0} % of the time (it comes after {seconds} s of {room:.0} % or more: {WORTH_SWITCH})")
    });
    let [beside, alone] = if middle_image::by_gain() { by_hand().2 } else { [0.0; 2] };
    let (where_it_is, gain, more, switch) = match by_the_mouse {
        true => ("beside the generator ", beside, MORE_GAIN_TO_COME, GAIN_SWITCH),
        false => ("", alone, MORE_GAIN_TO_COME_ALONE, GAIN_ALONE_SWITCH),
    };
    let (stays, comes) = (1e2 * gain, 1e2 * (gain + more));
    let too_few = match by_steps() {
        Steps::Strict => "it would leave the title too few steps a second for what it adds (COROQ_MIDDLE_IMAGE_STEPS=strict)".to_owned(),
        _ => {
            let least = least_steps();
            let [stays_at_least, comes_at_least] = if by_the_mouse || gain <= 0.0 { [0.0; 2] } else { [stays, comes] };
            let more = |images: f64| (1e2 * (images - 1.0)).max(stays_at_least);
            let [for_stays, stays_more, for_comes] = match gain > 0.0 {
                true => [format!(" for {stays:.0} % more images"), String::new(), format!(" for {comes:.0} %")],
                false => [String::new(), " more images".to_owned(), String::new()],
            };
            format!(
                "it would leave the title too few steps a second for the images it adds ({least} in the settings: from {} on, it \
                 stays{for_stays}; down to {least}, for {:.0} %{stays_more}; down to {}, for {:.0} %; it is back from {} \
                 on{for_comes}, or from {least} for {:.0} %)",
                least.saturating_add_signed(MORE_TO_BE_FREE),
                more(MORE_IMAGES),
                least.saturating_add_signed(A_LITTLE_UNDER),
                more(MANY_MORE_IMAGES),
                least.saturating_add_signed(MORE_TO_BE_BACK_FREE),
                more(MANY_MORE_IMAGES).max(comes_at_least)
            )
        }
    };
    let weighed_from = match by_the_mouse {
        true => format!("from {} steps a second on, ", least_steps().saturating_add_signed(MORE_TO_BE_FREE)),
        false => String::new(),
    };
    let too_little = format!(
        "{where_it_is}it would add too few images for the steps it takes from the title ({weighed_from}it stays for {stays:.0} % \
         more images and comes for {comes:.0} %: {switch})"
    );
    tracing::info!(
        target: "coroq_gpu::host",
        "the image in the middle: {}: with it, {:.0} images a second and steps of {with:.1} ms, without it, {:.0} and \
         {without:.1} ms; the card takes {first:.1} ms for the title's image{learned}{waits}{later} \
         ({SWITCH}=auto; 1 always shows it){again}",
        match verdict {
            Verdict::Announced | Verdict::Pays if for_a_menu => "the world is shown again and it comes back, as before the menu",
            Verdict::Announced | Verdict::Pays => "it pays",
            Verdict::Unknown | Verdict::CardShort | Verdict::NoneDrawn => "it would not pay",
            Verdict::TooFewSteps => &too_few,
            Verdict::AddsTooLittle => &too_little,
            Verdict::Later if by_the_mouse => "what the mouse does would show later",
            Verdict::Later => "what the player does would show later",
            Verdict::ScreenFed => "the title alone gives as many images as the screen shows",
            Verdict::LimitFed => "the title alone gives as many images as the frame limit lets through",
        },
        images(2.0, with),
        images(1.0, without),
    );
}

#[cfg(test)]
pub(crate) fn chosen_for_test(shown: bool) {
    let mut worth = worth();
    worth.begins(Instant::now(), LEFT_ALONE.least);
    worth.verdict = if shown { Verdict::Pays } else { Verdict::CardShort };
}

#[cfg(test)]
pub(super) fn announced_for_test() {
    VERDICT.store(Verdict::Announced as u8, Ordering::Relaxed);
}

#[cfg(test)]
pub(super) fn pays_for_test() {
    VERDICT.store(Verdict::Pays as u8, Ordering::Relaxed);
}

#[cfg(test)]
mod tests;

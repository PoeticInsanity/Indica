// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod fights;
mod room;
mod steps;

use super::*;

const SECOND: f64 = 0.87;
const PRESENT_MS: f64 = 1.0;
const AT_144_HZ: f64 = 1e3 / 144.0;
const AT_60_HZ: f64 = 1e3 / 60.0;

#[derive(Clone, Copy)]
struct Pc {
    update: f64,
    render: f64,
    card: f64,
}

const fn pc(update: f64, render: f64, card: f64) -> Pc {
    Pc { update, render, card }
}

const SLOW: Pc = pc(22.0, 16.0, 14.0);
const QUICK: Pc = pc(9.0, 10.0, 14.0);
const TOWN_WITH_RAYS: Pc = pc(12.0, 14.7, 13.0);
const WITH_RAYS: [(Pc, f64, f64); 3] = [(TOWN_WITH_RAYS, 0.86, 1.7), (pc(12.0, 14.9, 13.5), 0.9, 1.7), (pc(13.0, 15.6, 13.9), 0.86, 1.8)];

const SIX_CORES: [(f64, f64, f64); 47] = [
    (20.2, 11.3, 22.9), (20.6, 11.4, 24.7), (21.8, 12.0, 24.0), (21.1, 12.4, 25.0), (21.1, 12.8, 26.0), (21.9, 12.4, 25.1),
    (22.6, 12.2, 24.2), (20.7, 11.7, 22.9), (19.7, 11.5, 22.8), (19.0, 11.5, 24.0), (19.5, 12.1, 23.9), (21.2, 13.1, 26.4),
    (19.4, 12.1, 24.7), (17.3, 11.9, 24.1), (17.1, 11.4, 22.4), (16.9, 11.5, 23.5), (17.1, 12.4, 24.5), (19.0, 13.6, 26.9),
    (20.4, 12.9, 26.0), (22.6, 13.4, 28.6), (26.5, 14.2, 30.6), (23.6, 14.5, 28.9), (20.6, 13.3, 27.3), (20.8, 13.1, 27.0),
    (19.0, 12.6, 24.1), (21.6, 12.9, 26.4), (23.4, 14.0, 27.6), (23.7, 15.3, 30.8), (22.3, 13.9, 27.6), (24.0, 13.2, 27.5),
    (24.5, 12.1, 25.7), (25.0, 12.6, 28.9), (27.3, 13.8, 33.6), (27.0, 13.5, 31.3), (25.9, 13.3, 34.0), (26.3, 13.7, 34.1),
    (25.3, 13.1, 31.3), (25.3, 12.9, 32.0), (22.9, 12.5, 29.6), (27.6, 13.4, 35.3), (29.4, 13.0, 35.1), (27.3, 12.7, 32.9),
    (24.6, 11.1, 28.0), (24.7, 11.9, 30.6), (23.1, 11.8, 28.2), (23.1, 11.7, 28.2), (18.5, 11.1, 23.3),
];

const EIGHT_CORES: [(f64, f64, f64); 47] = [
    (16.1, 11.4, 22.5), (15.9, 11.6, 23.0), (16.5, 12.1, 24.2), (16.8, 12.5, 24.3), (17.1, 13.0, 24.4), (16.8, 12.7, 24.1),
    (16.9, 12.2, 23.6), (16.3, 11.7, 22.3), (15.9, 11.5, 21.3), (16.1, 11.6, 22.6), (16.0, 12.7, 25.1), (15.9, 13.5, 26.7),
    (16.2, 12.4, 28.3), (13.7, 12.6, 25.9), (13.0, 11.8, 25.1), (13.1, 11.8, 25.3), (13.0, 12.5, 25.1), (14.2, 13.5, 26.3),
    (16.6, 13.7, 27.9), (17.6, 13.7, 30.9), (19.0, 14.5, 33.3), (18.2, 14.2, 30.8), (16.5, 14.1, 28.7), (16.1, 13.7, 28.3),
    (14.4, 12.7, 25.2), (16.1, 13.0, 26.8), (18.3, 14.2, 28.7), (18.7, 15.7, 30.7), (17.7, 14.4, 29.8), (18.0, 13.7, 30.2),
    (19.7, 12.7, 31.8), (19.2, 13.1, 31.3), (22.1, 14.1, 34.2), (20.3, 13.0, 32.4), (20.6, 14.1, 32.7), (21.1, 13.8, 34.4),
    (19.7, 13.3, 32.8), (19.5, 13.0, 32.4), (18.6, 13.1, 29.9), (21.3, 13.0, 35.4), (22.8, 13.7, 38.2), (20.3, 12.4, 33.6),
    (19.1, 11.5, 29.3), (19.3, 12.0, 31.3), (18.3, 12.1, 29.0), (17.8, 12.0, 29.0), (16.7, 11.5, 24.2),
];

const TEN_MINUTES: &[(u32, f64, f64)] = &[
    (1, 12.7, 0.0), (5, 27.0, 0.0), (1, 40.1, 0.0), (1, 6.2, 0.0), (4, 1.0, 0.0), (4, 1.4, 0.0), (1, 7.2, 0.0), (1, 21.1, 0.82),
    (6, 21.2, 0.89), (1, 3.3, 0.0), (1, 0.7, 0.0), (1, 1.8, 0.0), (9, 19.7, 0.87), (1, 15.9, 0.84), (2, 17.8, 0.86),
    (5, 16.7, 0.86), (2, 15.1, 0.86), (7, 16.8, 0.87), (1, 13.0, 0.86), (5, 7.5, 0.0), (1, 9.0, 0.86), (1, 7.6, 0.0),
    (1, 6.5, 0.86), (2, 7.3, 0.0), (1, 15.4, 0.92), (10, 18.3, 0.87), (1, 15.4, 0.88), (1, 13.7, 0.88), (4, 17.6, 0.88),
    (1, 15.8, 0.85), (33, 18.0, 0.87), (1, 17.5, 0.75), (2, 17.4, 0.85), (1, 12.1, 0.0), (5, 7.5, 0.0), (1, 6.8, 0.85),
    (4, 17.1, 0.85), (5, 19.5, 0.85), (1, 7.5, 0.85), (4, 7.6, 0.0), (1, 4.2, 0.85), (1, 19.3, 0.85), (9, 20.2, 0.85),
    (27, 17.7, 0.85), (2, 14.0, 0.85), (3, 16.7, 0.84), (10, 15.2, 0.80), (23, 17.6, 0.83), (1, 13.3, 0.0), (26, 7.5, 0.0),
    (16, 15.6, 0.84), (11, 13.7, 0.84), (4, 12.4, 0.84), (19, 14.1, 0.84), (7, 15.1, 0.84), (3, 14.1, 0.84), (3, 15.7, 0.84),
    (4, 17.7, 0.84), (1, 14.8, 0.84), (9, 15.5, 0.84), (12, 17.7, 0.84), (6, 14.9, 0.84), (6, 16.4, 0.84), (1, 18.6, 0.73),
    (4, 20.1, 0.81), (10, 17.5, 0.81), (3, 20.1, 0.78), (1, 22.6, 0.74), (7, 19.9, 0.79), (2, 21.4, 0.75), (10, 16.7, 0.82),
    (28, 15.2, 0.81), (6, 17.8, 0.83), (5, 19.5, 0.83), (4, 16.4, 0.82), (15, 21.6, 0.83), (1, 18.9, 0.84), (3, 23.0, 0.79),
    (2, 19.9, 0.77), (4, 1.0, 0.0), (1, 2.1, 0.0), (7, 17.6, 0.90), (2, 1.1, 0.0), (6, 12.9, 0.88), (45, 13.2, 0.88),
    (7, 14.0, 0.88), (1, 14.2, 0.67), (11, 13.5, 0.87), (21, 9.1, 0.83), (1, 11.4, 0.85), (5, 13.8, 0.85), (4, 11.7, 0.84),
    (1, 13.7, 0.85), (7, 10.9, 0.81), (5, 14.7, 0.85), (8, 14.2, 0.80), (4, 13.2, 0.87), (13, 14.7, 0.81), (39, 13.9, 0.82),
    (2, 15.4, 0.82), (4, 8.7, 0.0), (1, 8.2, 0.90), (9, 15.0, 0.82),
];

const FIVE_MINUTES: &[(u32, f64, f64)] = &[
    (1, 12.4, 0.0), (1, 18.6, 0.0), (1, 35.7, 0.0), (1, 20.9, 0.0), (1, 37.1, 0.0), (1, 7.8, 0.0), (1, 1.8, 0.0), (2, 1.1, 0.0),
    (1, 3.8, 0.0), (1, 1.1, 0.0), (1, 1.6, 0.0), (1, 2.3, 0.0), (1, 1.0, 0.0), (1, 11.2, 0.0), (1, 24.8, 0.77), (6, 25.3, 0.79),
    (1, 6.7, 0.75), (1, 0.9, 0.0), (1, 1.6, 0.0), (29, 20.0, 0.73), (7, 21.6, 0.73), (7, 18.7, 0.73), (4, 17.3, 0.73),
    (10, 19.8, 0.75), (13, 21.7, 0.73), (42, 21.4, 0.72), (14, 22.2, 0.71), (3, 27.1, 0.67), (7, 21.6, 0.68), (5, 19.5, 0.68),
    (7, 16.5, 0.68), (21, 20.4, 0.68), (21, 22.1, 0.68), (66, 24.0, 0.72),
];

const THREE_MINUTES: &[(u32, f64, f64)] = &[
    (1, 13.0, 0.0), (7, 22.5, 0.0), (1, 14.2, 0.0), (1, 2.4, 0.0), (5, 1.1, 0.0), (3, 1.3, 0.0), (1, 2.0, 0.0), (3, 23.0, 0.85),
    (1, 17.1, 0.85), (1, 17.6, 0.66), (3, 17.8, 0.74), (2, 0.9, 0.0), (23, 16.6, 0.69), (20, 21.8, 0.73), (2, 20.4, 0.74),
    (8, 21.0, 0.74), (9, 18.2, 0.74), (7, 17.5, 0.75), (27, 23.4, 0.75), (1, 26.4, 0.75), (9, 24.5, 0.75), (11, 26.1, 0.75),
    (11, 23.8, 0.75), (10, 24.4, 0.75), (40, 19.5, 0.73), (4, 20.6, 0.76),
];

struct Played {
    worth: Worth,
    start: Instant,
    ms: f64,
    longer: f64,
    more: f64,
    second: f64,
    answers: [f64; 2],
    shown: Option<[f64; 2]>,
    limit: f64,
    by_the_pacer: bool,
    draws_none: bool,
    screen_ms: f64,
    screen_read: u32,
    a_world: bool,
    went_in_the_world: usize,
    behind: usize,
    on_the_card: VecDeque<(f64, Option<f64>, f64)>,
    changes: Vec<(f64, bool)>,
}

impl Played {
    fn new() -> Played {
        Played::on_a_screen(AT_144_HZ)
    }

    fn on_a_screen(screen_ms: f64) -> Played {
        let (worth, start) = (Worth::new(), Instant::now());
        Played {
            worth,
            start,
            ms: 0.0,
            longer: 0.0,
            more: 0.0,
            second: SECOND,
            answers: [33.0; 2],
            shown: None,
            limit: 0.0,
            by_the_pacer: false,
            draws_none: false,
            screen_ms,
            screen_read: 0,
            a_world: true,
            went_in_the_world: 0,
            behind: 0,
            on_the_card: VecDeque::new(),
            changes: Vec::new(),
        }
    }

    fn led(second: f64, more: f64) -> Played {
        let mut played = Played::new();
        (played.worth.led, played.second, played.more) = (true, second, more);
        played
    }

    fn always(second: f64) -> Played {
        let mut played = Played::led(second, 0.6);
        played.worth.always = true;
        played
    }

    fn stays_in_a_menu(&mut self, pc: Pc, seconds: f64) -> bool {
        self.a_world = false;
        self.plays(pc, seconds);
        self.a_world = true;
        self.worth.on()
    }

    fn away_in_the_world(&mut self, session: &[(u32, f64, f64)]) -> [f64; 2] {
        let mut ms = [0.0; 2];
        for &(seconds, ms_each, second) in session {
            (self.a_world, self.second) = (second > 0.0, second.max(0.5));
            let the_card_s = if self.a_world { ms_each } else { 0.3 * ms_each };
            let scene = pc(0.8 * ms_each, if self.a_world { ms_each + 0.4 } else { ms_each }, the_card_s);
            let until = self.ms + 1e3 * f64::from(seconds);
            while self.ms < until {
                let (on, before) = (self.worth.on(), self.ms);
                self.step(scene, 0.0);
                let took = if self.a_world { self.ms - before } else { 0.0 };
                ms = [ms[0] + if on { 0.0 } else { took }, ms[1] + took];
            }
        }
        ms.map(|ms| ms / 1e3)
    }

    fn step(&mut self, pc: Pc, longer: f64) {
        self.longer = longer;
        self.decides(pc);
        self.longer = 0.0;
    }

    fn decides(&mut self, Pc { update, render, card }: Pc) -> Option<Decided> {
        let on = self.worth.on();
        let twice = on && !self.draws_none;
        let both = if twice { card * (1.0 + self.second) + self.more } else { card };
        let mut step = update.max(render).max(both).max(if twice { 2.0 * self.limit } else { self.limit });
        self.worth.least = [self.limit, 2.0 * self.limit];
        if self.by_the_pacer {
            use crate::presentation::middle_image;
            use crate::submission::frame;
            middle_image::may_follow(on);
            if on {
                middle_image::drawn(11.0);
            }
            frame::screen_waited_for(Some((60, 1)), false, None);
            self.worth.least = [0, 1].map(|more| frame::title_rate_allowed(more).map_or(0.0, |images| 1e3 / images));
            step = step.max(frame::paced_interval().as_secs_f64() * 1e3).max(AT_60_HZ);
        }
        self.ms += step + self.longer;
        let now = self.now();
        let from_one_present_to_the_next = if on && step > update.max(render) { render } else { step };
        self.worth.update_waits.add(now, step - update);
        if self.worth.wants_the_screen(now) {
            self.screen_read += 1;
            self.worth.screen = Some((now, self.screen_ms));
        }
        self.worth.in_a_world = self.a_world;
        let decided = self.worth.presents(now, Some(from_one_present_to_the_next - PRESENT_MS));
        self.on_the_card.push_back((card, twice.then_some(self.second * card), self.answers[usize::from(twice)]));
        if self.on_the_card.len() > self.behind {
            let (first, second, answered) = self.on_the_card.pop_front().unwrap();
            self.worth.timed(now, first, second, Some(answered));
        }
        if let Some(shown) = self.shown {
            self.worth.shown_after(now, SinceTheLook { ms: shown[usize::from(twice)], one_in_the_middle: twice });
        }
        self.went_in_the_world += usize::from(self.a_world && on && !self.worth.on());
        let comes = decided.map(|decided| decided.verdict == Verdict::Pays);
        self.changes.extend(comes.filter(|comes| *comes != on).map(|comes| (self.ms / 1e3, comes)));
        decided
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_secs_f64(self.ms / 1e3)
    }

    fn plays(&mut self, pc: Pc, seconds: f64) -> bool {
        let until = self.ms + 1e3 * seconds;
        while self.ms < until {
            self.step(pc, 0.0);
        }
        self.worth.on()
    }

    fn plays_what_was_measured(&mut self, five_seconds_each: &[(f64, f64, f64)]) -> f64 {
        let (start, mut shown) = (self.ms, 0.0);
        for (scene, &(alone, card, with_both)) in five_seconds_each.iter().enumerate() {
            self.more = with_both - card * (1.0 + self.second);
            while self.ms < start + 5e3 * (scene + 1) as f64 {
                let (on, before) = (self.worth.on(), self.ms);
                self.step(pc(alone, 0.9 * alone, card), 0.0);
                shown += if on { self.ms - before } else { 0.0 };
            }
        }
        shown / (self.ms - start)
    }

    fn between_changes(&self) -> Vec<(bool, f64)> {
        self.changes.windows(2).map(|two| (two[0].1, two[1].0 - two[0].0)).collect()
    }
}

#[test]
fn it_is_shown_where_the_card_waits_for_the_title() {
    for pc in [pc(22.0, 16.0, 14.5), pc(10.0, 22.0, 14.5), pc(18.0, 18.0, 11.0), pc(33.0, 20.0, 15.0), pc(12.0, 9.0, 6.0)] {
        let mut played = Played::new();
        assert!(played.plays(pc, 90.0), "{:?}", (pc.update, pc.render, pc.card));
        assert_eq!(played.changes.len(), 1);
        assert!((5.0..5.6).contains(&played.changes[0].0), "{:?}", played.changes);
    }
}

#[test]
fn it_is_not_where_it_would_give_little_or_slow_the_title_down() {
    let little = pc(15.0, 12.0, 12.6);
    for pc in [little, pc(9.0, 12.0, 14.5), pc(14.9, 11.0, 14.5), pc(20.0, 14.0, 30.0), pc(22.0, 20.0, 18.0), pc(30.0, 25.0, 28.0)] {
        let mut played = Played::new();
        assert!(!played.plays(pc, 90.0), "{:?}", (pc.update, pc.render, pc.card));
        assert_eq!(played.changes, []);
    }
}

#[test]
fn it_goes_when_the_title_needs_less_time_and_comes_back_a_minute_later_at_the_soonest() {
    let mut played = Played::new();
    assert!(played.plays(SLOW, 90.0));
    assert!(!played.plays(QUICK, 4.0));
    assert!(!played.plays(SLOW, 56.0), "too soon");
    assert!(played.plays(SLOW, 6.0));
    let (times, ons): (Vec<f64>, Vec<bool>) = played.changes.iter().copied().unzip();
    assert_eq!(ons, [true, false, true]);
    assert!((92.0..94.0).contains(&times[1]) && (60.0..60.6).contains(&(times[2] - times[1])), "{times:?}");
}

#[test]
fn it_goes_when_the_card_needs_more_time() {
    let mut played = Played::new();
    assert!(played.plays(pc(22.0, 16.0, 13.0), 20.0));
    assert!(!played.plays(pc(22.0, 16.0, 20.0), 4.0), "the title's steps would last 15 ms more");
}

#[test]
fn it_goes_after_a_scene_that_the_title_held_back() {
    let mut played = Played::new();
    assert!(played.plays(pc(33.3, 6.0, 10.0), 30.0), "twice as many images for nothing");
    assert!(!played.plays(pc(9.0, 10.0, 14.5), 4.0), "neither thread of the title needs the step any more");
}

#[test]
fn a_title_whose_update_is_not_known_is_judged_by_its_render_thread() {
    let (start, mut now) = (Instant::now(), 0.0);
    let mut worth = Worth::new();
    worth.screen = Some((start, AT_144_HZ));
    let mut plays = |render: f64, seconds: f64| {
        let until = now + 1e3 * seconds;
        while now < until {
            let second = worth.on().then_some(SECOND * 14.5);
            now += render.max(14.5 + second.unwrap_or_default());
            let at = start + Duration::from_secs_f64(now / 1e3);
            worth.presents(at, Some(render - PRESENT_MS));
            worth.timed(at, 14.5, second, None);
        }
        worth.on()
    };
    assert!(plays(22.0, 90.0));
    assert!(!plays(12.0, 4.0));
}

#[test]
fn it_does_not_come_and_go_around_its_own_bounds() {
    let mut played = Played::new();
    let mut dice = 7u64;
    while played.ms < 300_000.0 {
        dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let some = (dice >> 40) as f64 / (1u64 << 24) as f64;
        played.step(pc(22.0 + 4.0 * some, 16.0 + some, 16.3 + some), if dice >> 59 == 0 { 40.0 } else { 0.0 });
    }
    assert!(played.changes.len() <= 2, "{:?}", played.changes);
}

#[test]
fn a_town_and_a_road_by_night_turn_it_on_once_on_six_cores_and_rarely_on_eight() {
    let mut played = Played::new();
    let shown = played.plays_what_was_measured(&SIX_CORES);
    assert_eq!(played.changes.len(), 1, "{:?}", played.changes);
    assert!(shown > 0.95, "{shown}");
    let mut played = Played::new();
    let (town, road) = EIGHT_CORES.split_at(12);
    assert!(played.plays_what_was_measured(town) > 0.8, "{:?}", played.changes);
    let in_town = played.changes.len();
    let shown = played.plays_what_was_measured(road);
    assert!(played.changes.len() <= in_town + 2, "{:?}", played.changes);
    assert!(shown < 0.1, "twelve milliseconds later for a fifth more images: {shown}");
}

#[test]
fn a_tenth_more_images_is_enough_once_the_title_s_lists_lead_the_step() {
    for (pc, second, more) in WITH_RAYS {
        let mut played = Played::led(second, more);
        assert!(played.plays(pc, 300.0), "{:?}", (pc.card, &played.changes));
        assert_eq!(played.changes.len(), 1, "{:?}", (pc.card, &played.changes));
        played.worth.led = false;
        assert!(!played.plays(pc, 4.0), "it was not worth it before");
        assert!(!Played::new().plays(pc, 30.0));
    }
    let twenty_two_steps_a_second = pc(20.0, 25.5, 25.0);
    assert!(!Played::led(0.75, 0.6).plays(twenty_two_steps_a_second, 30.0), "the title itself would slow down too much");
    let mut played = Played::led(0.8, 1.0);
    let by_the_processor = [pc(42.0, 20.0, 15.0), pc(46.0, 20.0, 15.0)];
    assert!(by_the_processor.into_iter().all(|pc| played.plays(pc, 30.0)), "it is not what slows them down: {:?}", played.changes);
    assert_eq!(played.changes.len(), 1, "{:?}", played.changes);
    let mut played = Played::led(0.95, 1.7);
    played.plays(pc(12.0, 14.0, 13.5), 7.0);
    assert!(!played.plays(pc(12.0, 14.0, 13.5), 5.0), "three images more in a hundred: {:?}", played.changes);
}

#[test]
fn at_the_console_s_own_size_with_rays_it_stays_in_town_by_the_sea_and_on_a_road() {
    let measured = [
        (pc(14.0, 16.0, 17.8), 0.78, [38.3, 42.4]),
        (pc(14.0, 16.0, 19.8), 0.88, [34.2, 40.5]),
        (pc(16.0, 17.0, 18.9), 0.85, [42.9, 50.8]),
    ];
    for (pc, second, answers) in measured {
        let mut played = Played::led(second, 1.0);
        played.answers = answers;
        assert!(played.plays(pc, 300.0), "{:?}", (pc.card, &played.changes));
        assert_eq!(played.changes.len(), 1, "{:?}", (pc.card, &played.changes));
    }
}

#[test]
fn a_frame_limit_keeps_it_out_only_where_the_title_reaches_it_alone() {
    let (town, second, more) = WITH_RAYS[0];
    let under = |images_a_second: f64| {
        let mut played = Played::led(second, more);
        played.limit = 1e3 / images_a_second;
        played.plays(town, 60.0);
        played
    };
    for (images_a_second, verdict) in [(138.0, Verdict::Pays), (90.0, Verdict::Pays), (80.0, Verdict::Pays), (60.0, Verdict::LimitFed)] {
        let played = under(images_a_second);
        assert_eq!(played.worth.verdict, verdict, "{images_a_second}: {:?}", played.changes);
        assert_eq!(played.changes.len(), usize::from(verdict == Verdict::Pays), "{images_a_second}: {:?}", played.changes);
    }
    let mut played = under(80.0);
    assert!(!played.plays(pc(9.0, 10.0, 10.5), 4.0), "the title now reaches it alone");
    assert_eq!(played.worth.verdict, Verdict::LimitFed);
    let mut counts_the_title_s_own = Played::led(second, more);
    counts_the_title_s_own.worth.least = [16.7; 2];
    let expected = Expected { without: 16.7, with: 24.0 };
    assert_eq!(counts_the_title_s_own.worth.judges(Instant::now(), expected, None), Verdict::Pays, "what is added to them is not limited");
}

#[test]
fn a_screen_each_image_waits_for_is_named_and_not_a_limit() {
    let (town, second, more) = WITH_RAYS[0];
    let hair = |hz: f64, share: f64| 1e3 / (hz * share);
    for (screen_ms, limit, verdict) in [
        (AT_60_HZ, hair(60.0, 0.998), Verdict::ScreenFed),
        (AT_144_HZ, hair(144.0, 0.998), Verdict::Pays),
        (AT_144_HZ, hair(144.0, 0.96), Verdict::Pays),
        (AT_144_HZ, 1e3 / 60.0, Verdict::LimitFed),
        (1e3 / 70.0, hair(70.0, 0.96), Verdict::ScreenFed),
    ] {
        let mut played = Played::on_a_screen(screen_ms);
        (played.worth.led, played.second, played.more, played.limit) = (true, second, more, limit);
        played.plays(town, 60.0);
        assert_eq!(played.worth.verdict, verdict, "{screen_ms} {limit}: {:?}", played.changes);
    }
}

#[test]
fn on_a_synced_screen_it_goes_once_the_title_alone_fills_it() {
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "on_a_synced_screen_it_goes_once_the_title_alone_fills_it", false);
    }
    crate::submission::frame::set_rate(Some(1000.0), false);
    let mut played = Played::on_a_screen(AT_60_HZ);
    (played.worth.led, played.second, played.more, played.by_the_pacer) = (true, 0.86, 1.7, true);
    assert!(played.plays(pc(14.0, 22.0, 14.0), 30.0), "45 images a second alone, 60 with it: {:?}", played.changes);
    assert!(!played.plays(pc(9.0, 10.0, 9.0), 120.0), "{:?} {:?}", played.worth.least, played.changes);
}

#[test]
fn what_the_second_image_took_on_a_heavy_road_is_forgotten_once_it_goes() {
    let (town, second, more) = WITH_RAYS[0];
    let mut played = Played::led(second, more);
    assert!(played.plays(town, 60.0));
    played.second = 1.2;
    assert!(!played.plays(pc(13.0, 17.0, 17.0), 30.0), "it does not pay there");
    played.second = second;
    assert!(played.plays(town, 36.0), "{:?}", played.changes);
    assert!(played.plays(town, 300.0));
    assert_eq!(played.changes.len(), 3, "{:?}", played.changes);
}

#[test]
fn it_goes_where_what_the_player_does_shows_later_with_it() {
    let (town, second, more) = WITH_RAYS[0];
    let after = |answers: [f64; 2], led: bool| {
        let mut played = Played::led(second, more);
        (played.answers, played.worth.led) = (answers, led);
        played.plays(if led { town } else { SLOW }, 20.0);
        (played.worth.verdict, played.changes)
    };
    assert_eq!(after([35.0, 35.0 + 7.3 + 8.0], true).0, Verdict::Pays, "measured, and a step that begins up to 8 ms sooner");
    let (verdict, changes) = after([33.0, 49.0], true);
    assert_eq!(verdict, Verdict::Later);
    let took = changes[1].0 - changes[0].0;
    assert!((8.0..9.0).contains(&took), "{changes:?}");
    assert_eq!(after([33.0, 49.0], false).0, Verdict::Pays, "as before while the title's lists do not lead the step");
    let mut played = Played::led(second, more);
    (played.answers, played.worth.sooner) = ([33.0, 49.0], 5.0);
    assert!(played.plays(town, 20.0), "but not for what a tick begins sooner by to have the next camera");
}

#[test]
fn what_is_not_seen_of_a_step_alone_is_added_to_what_is_seen_of_it_with_the_image() {
    let (town, second, more) = WITH_RAYS[0];
    let mut played = Played::led(second, more);
    let expected = |played: &mut Played| {
        let now = played.now();
        played.worth.expects(now).unwrap().0
    };
    assert!(!played.plays(town, 4.0));
    let alone = expected(&mut played).without;
    assert!(played.plays(town, 20.0), "{:?}", played.changes);
    let with = expected(&mut played);
    assert!((with.without - alone).abs() < 0.1 && with.with > 25.0, "{alone} {with:?}");
    let mut limited = Played::led(second, more);
    limited.limit = 40.0;
    assert!(!limited.plays(town, 20.0) && limited.worth.unseen == 1.0, "a limit is no part of the title's own step");
    let mut in_a_menu = Played::led(second, more);
    for _ in 0..240 {
        in_a_menu.ms += AT_60_HZ;
        let now = in_a_menu.now();
        in_a_menu.worth.update_waits.add(now, AT_60_HZ - 4.0);
        in_a_menu.worth.presents(now, Some(4.0));
        in_a_menu.worth.timed(now, 4.0, None, None);
    }
    assert!(expected(&mut in_a_menu).without > 16.0 && in_a_menu.worth.unseen == 1.0, "nor is what a menu waits for");
}

#[test]
fn elsewhere_the_title_alone_would_answer_later_too_and_nothing_says_by_how_much() {
    let mut played = Played::led(0.8, 0.6);
    played.answers = [26.1; 2];
    assert!(played.plays(pc(11.0, 13.0, 12.0), 30.0), "{:?}", played.changes);
    played.answers = [43.3; 2];
    assert!(played.plays(pc(14.0, 17.0, 15.7), 60.0), "{:?}", played.changes);
    assert_eq!(played.changes.len(), 1, "{:?}", played.changes);
}

#[test]
fn how_soon_the_title_alone_answered_is_forgotten_after_a_pause() {
    let (town, second, more) = WITH_RAYS[0];
    let mut played = Played::led(second, more);
    played.answers = [20.0, 33.0];
    played.plays(town, 5.0);
    assert!(played.worth.alone.is_none_or(|alone| alone.after == 20.0));
    assert!(played.plays(town, 1.0), "{:?}", played.changes);
    played.step(town, 2_500.0);
    assert!(played.worth.alone.is_none());
    assert!(played.plays(town, 30.0), "{:?}", played.changes);
}

#[test]
fn where_it_disappoints_each_new_try_waits_twice_as_long() {
    let mut played = Played::new();
    played.more = 14.0;
    played.plays(pc(22.0, 16.0, 12.5), 2_000.0);
    let (ons, offs): (Vec<_>, Vec<_>) = played.between_changes().into_iter().partition(|(on, _)| *on);
    let doubled = [60.0, 120.0, 240.0, 480.0, 960.0, 960.0];
    assert!(offs.len() >= doubled.len() - 1, "{offs:?}");
    assert!(offs.iter().zip(doubled).all(|((_, off), waits)| (waits..waits + 0.6).contains(off)), "{offs:?}");
    assert!(ons.iter().all(|(_, on)| (5.0..5.6).contains(on)), "five seconds are enough to know: {ons:?}");
}

#[test]
fn where_none_is_drawn_it_goes_too_and_each_new_try_waits_twice_as_long() {
    let mut played = Played::new();
    played.draws_none = true;
    played.plays(SLOW, 900.0);
    let (ons, offs): (Vec<_>, Vec<_>) = played.between_changes().into_iter().partition(|(on, _)| *on);
    let doubled = [10.0, 20.0, 40.0, 80.0, 160.0, 160.0];
    assert!(offs.len() >= doubled.len(), "{offs:?}");
    assert!(offs.iter().zip(doubled).all(|((_, off), waits)| (waits..waits + 0.6).contains(off)), "{offs:?}");
    assert!(ons.iter().all(|(_, on)| (5.0..5.6).contains(on)), "five seconds are enough to know: {ons:?}");
    while played.worth.verdict != Verdict::NoneDrawn {
        played.step(SLOW, 0.0);
    }
    played.draws_none = false;
    assert!(played.plays(SLOW, 170.0));
}

#[test]
fn a_menu_without_a_world_does_not_count_against_it() {
    let mut played = Played::new();
    assert!(played.plays(SLOW, 10.0));
    played.draws_none = true;
    for _ in 0..2_000 {
        played.step(SLOW, 0.0);
        played.worth.without_a_world.add(played.now(), 0.0);
        assert!(played.worth.on());
    }
    played.draws_none = false;
    assert!(played.plays(SLOW, 60.0));
    assert_eq!(played.changes.len(), 1, "{:?}", played.changes);
}

#[test]
fn after_a_menu_it_is_back_within_two_seconds_however_many_there_were() {
    let (town, menu, open_menu) = (pc(12.0, 15.9, 15.2), pc(4.0, 6.9, 2.1), pc(4.0, 7.7, 1.8));
    let mut played = Played::led(0.86, 0.6);
    assert!(played.plays(town, 10.0), "{:?}", played.changes);
    for (visit, seconds) in [18.0, 60.0, 4.0, 75.0, 18.0, 200.0].into_iter().enumerate() {
        played.second = 1.1;
        played.plays(menu, seconds);
        played.plays(if visit % 2 == 0 { menu } else { open_menu }, 6.0);
        played.second = 0.86;
        assert!(played.plays(town, 2.0), "{visit}: {:?}", played.changes);
        assert!(played.plays(town, 20.0), "{visit}: {:?}", played.changes);
    }
    assert_eq!(played.worth.in_vain, 0, "a menu is no try in vain");
}

#[test]
fn a_scene_that_grows_a_little_heavier_does_not_bring_it_back_sooner() {
    let mut played = Played::led(0.86, 0.6);
    assert!(played.plays(pc(12.0, 14.7, 13.0), 10.0));
    assert!(!played.plays(pc(5.0, 6.5, 6.0), 20.0), "{:?}", played.changes);
    let heavier = pc(9.0, 13.0, 11.0);
    assert!(!played.plays(heavier, 30.0), "less than twice as long on the card: {:?}", played.changes);
    assert!(played.plays(heavier, 30.0), "{:?}", played.changes);
}

#[test]
fn how_soon_a_menu_answers_says_nothing_of_the_world() {
    let (town, second, more) = (pc(14.0, 18.0, 19.5), 0.7, 1.15);
    let mut played = Played::led(second, more);
    played.answers = [14.9, 14.9];
    assert!(played.plays(pc(5.0, 7.7, 1.8), 7.0), "{:?}", played.changes);
    assert!(played.worth.alone.is_some_and(|alone| alone.after == 14.9));
    played.answers = [37.0, 45.0];
    assert!(played.plays(town, 60.0), "{:?}", played.changes);
    let mut after_a_menu = Played::led(second, more);
    after_a_menu.answers = [37.0, 45.0];
    assert!(after_a_menu.plays(town, 10.0), "{:?}", after_a_menu.changes);
    assert!(!after_a_menu.plays(pc(4.0, 6.5, 2.0), 18.0), "{:?}", after_a_menu.changes);
    after_a_menu.answers = [25.0, 45.0];
    assert!(after_a_menu.plays(town, 2.0), "{:?}", after_a_menu.changes);
    assert!(after_a_menu.worth.alone.is_none(), "a second is no measure");
    assert!(after_a_menu.plays(town, 30.0), "{:?}", after_a_menu.changes);
}

#[test]
fn it_stays_up_to_steps_of_fifty_milliseconds_and_comes_up_to_forty_four() {
    let scene = |first: f64| pc(16.0, 19.0, first);
    let mut played = Played::led(0.66, 0.6);
    assert!(played.plays(scene(20.2), 10.0), "{:?}", played.changes);
    assert!(played.plays(scene(26.2), 60.0), "steps of 44.1 ms: {:?}", played.changes);
    assert!(played.plays(scene(29.0), 60.0), "steps of 48.7 ms: {:?}", played.changes);
    assert!(!played.plays(scene(31.0), 5.0), "steps of 52.1 ms");
    assert!(Played::led(0.66, 0.6).plays(scene(24.2), 10.0), "43.6 ms are expected");
    assert!(!Played::led(0.66, 0.6).plays(scene(24.8), 10.0), "44.6 ms are expected");
}

#[test]
fn a_setting_that_makes_the_image_lighter_brings_it_back_within_two_seconds() {
    let (native, lighter, menu) = (pc(14.0, 19.0, 26.2), pc(12.0, 14.5, 14.0), pc(4.0, 6.5, 2.0));
    for through_a_menu in [false, true] {
        let mut played = Played::led(0.77, 0.6);
        assert!(played.plays(lighter, 10.0), "{:?}", played.changes);
        for change in 1..=3 {
            played.second = 0.9;
            assert!(!played.plays(native, 20.0), "steps of 50.4 ms: {:?}", played.changes);
            assert_eq!(played.worth.stays_away, Some((Verdict::CardShort, 26.2)), "{change}: not of the scene before");
            assert_eq!(played.worth.in_vain, 1, "{change}: the changes before were of another scene");
            if through_a_menu {
                assert!(!played.plays(menu, 12.0), "{:?}", played.changes);
            }
            played.second = 0.77;
            assert!(played.plays(lighter, 2.0), "{change} {through_a_menu}: {:?}", played.changes);
            assert!(played.plays(lighter, 20.0), "{change} {through_a_menu}: {:?}", played.changes);
        }
    }
    let mut a_little = Played::led(0.9, 0.6);
    assert!(a_little.plays(pc(14.0, 19.0, 19.0), 10.0), "{:?}", a_little.changes);
    assert!(!a_little.plays(native, 10.0), "{:?}", a_little.changes);
    assert!(!a_little.plays(pc(14.0, 19.0, 22.0), 40.0), "a sixth less: {:?}", a_little.changes);
}

#[test]
fn when_it_goes_it_says_when_it_is_tried_again() {
    let mut played = Played::led(0.86, 0.6);
    assert!(played.plays(pc(12.0, 14.7, 13.0), 10.0));
    let mut said = None;
    while said.is_none() {
        assert!(played.ms < 30e3);
        said = played.decides(pc(4.0, 6.5, 2.0)).filter(|decided| decided.again.is_some());
    }
    assert_eq!(said.map(|decided| (decided.verdict, decided.again)), Some((Verdict::ScreenFed, Some(Duration::from_secs(60)))));
    assert!(at_the_log_s_time(Duration::ZERO).len() == 9);
}

#[test]
fn an_image_without_a_world_now_and_then_hides_nothing() {
    for (more, draws_none) in [(14.0, false), (0.0, true)] {
        let (mut played, mut without_a_world) = (Played::new(), 0.0);
        (played.more, played.draws_none) = (more, draws_none);
        while played.changes.len() < 2 {
            assert!(played.ms < 12e3, "{:?}", played.changes);
            played.step(pc(22.0, 16.0, 12.5), 0.0);
            if played.ms - without_a_world > 500.0 {
                played.worth.without_a_world.add(played.now(), 0.0);
                without_a_world = played.ms;
            }
        }
    }
}

#[test]
fn a_pause_is_not_a_step_and_what_was_known_before_it_is_forgotten() {
    let mut played = Played::new();
    played.plays(SLOW, 4.9);
    played.step(SLOW, 5_000.0);
    assert!(!played.plays(SLOW, 4.9), "five seconds again");
    assert!(played.plays(SLOW, 0.6));
    played.step(SLOW, 5_000.0);
    assert!(played.plays(SLOW, 10.0), "a pause changes nothing by itself");
    assert_eq!(played.changes.len(), 1);
}

#[test]
fn nothing_is_learnt_while_another_reason_holds_it() {
    let mut played = Played::new();
    assert!(played.plays(SLOW, 10.0));
    for _ in 0..600 {
        played.step(pc(33.3, 10.0, 14.0), 0.0);
        played.worth.held_by_another(played.now());
        assert!(!played.worth.on());
        assert_eq!(played.worth.verdict, Verdict::Unknown);
    }
    played.changes.clear();
    assert!(!played.plays(QUICK, 60.0), "the steps were long because of the other reason");
    assert_eq!(played.changes, []);
    assert!(played.plays(SLOW, 4.5));
}

#[test]
fn without_the_time_of_the_card_or_of_the_title_nothing_is_decided() {
    let start = Instant::now();
    for on in [false, true] {
        let mut worth = Worth::new();
        worth.verdict = if on { Verdict::Pays } else { Verdict::Unknown };
        for step in 0..1_000 {
            let now = start + Duration::from_millis(20 * step);
            assert_eq!(worth.presents(now, None), None);
            if on {
                worth.timed(now, 10.0, Some(9.0), Some(40.0));
            }
        }
        assert_eq!(worth.verdict, if on { Verdict::Pays } else { Verdict::Unknown });
    }
}

#[test]
fn it_is_announced_two_steps_ahead() {
    let mut played = Played::new();
    while played.changes.is_empty() {
        played.step(SLOW, 0.0);
    }
    for verdict in [Verdict::Announced, Verdict::Announced, Verdict::Pays] {
        assert_eq!(played.worth.verdict, verdict);
        played.step(SLOW, 0.0);
    }
    while played.worth.verdict != Verdict::Announced {
        assert!(played.changes.len() < 3, "{:?}", played.changes);
        played.step(if played.ms < 20e3 { QUICK } else { SLOW }, 0.0);
    }
    played.worth.held_by_another(played.now());
    assert!(!played.plays(SLOW, 1.9), "announced no longer");
}

#[test]
fn it_is_not_where_the_title_alone_gives_as_many_images_as_the_screen_shows() {
    for (screen_ms, pc, verdict) in [
        (AT_60_HZ, pc(14.0, 10.0, 6.0), Verdict::ScreenFed),
        (AT_60_HZ, pc(18.0, 10.0, 6.0), Verdict::ScreenFed),
        (AT_60_HZ, pc(19.0, 10.0, 6.0), Verdict::Pays),
        (AT_144_HZ, pc(14.0, 10.0, 6.0), Verdict::Pays),
        (0.0, pc(14.0, 10.0, 6.0), Verdict::Pays),
        (AT_60_HZ, pc(12.0, 10.0, 14.0), Verdict::CardShort),
    ] {
        let mut played = Played::on_a_screen(screen_ms);
        played.plays(pc, 30.0);
        assert_eq!(played.worth.verdict, verdict, "{:?} on {screen_ms}", (pc.update, pc.render, pc.card));
    }
}

#[test]
fn on_a_screen_of_fifty_hertz_it_comes_only_where_a_third_more_images_are_shown() {
    for (alone, comes) in [(34.0, true), (32.5, true), (30.5, false), (27.0, false), (22.0, false), (19.0, false)] {
        let mut played = Played::on_a_screen(20.0);
        played.limit = 20.0 / 0.998;
        played.plays(pc(alone, 0.6 * alone, 16.0), 60.0);
        let verdict = played.worth.verdict;
        assert_eq!(verdict == Verdict::Pays, comes, "{alone} ms alone: {verdict:?}, {:?}", played.changes);
    }
    let mut full = Played::on_a_screen(20.0);
    (full.limit, full.answers) = (20.0 / 0.998, [33.0, 60.0]);
    full.plays(pc(19.2, 11.5, 16.0), 60.0);
    assert_eq!(full.worth.verdict, Verdict::ScreenFed, "52 images a second alone: that is told before the delay");
}

#[test]
fn it_goes_once_the_title_alone_reaches_the_screen_s_rate() {
    let mut played = Played::on_a_screen(AT_60_HZ);
    assert!(played.plays(pc(20.0, 10.0, 6.0), 30.0));
    assert!(played.plays(pc(17.5, 10.0, 6.0), 30.0), "still less than the screen");
    assert!(!played.plays(pc(16.0, 10.0, 6.0), 4.0));
    assert_eq!(played.worth.verdict, Verdict::ScreenFed);
}

#[test]
fn the_screen_is_read_every_ten_seconds_at_most_and_never_while_it_is_shown() {
    let mut played = Played::on_a_screen(AT_60_HZ);
    assert!(!played.plays(pc(14.0, 10.0, 6.0), 61.0));
    assert!((6..=7).contains(&played.screen_read), "{}", played.screen_read);
    let mut played = Played::new();
    assert!(played.plays(SLOW, 60.0));
    assert_eq!(played.screen_read, 1);
}

#[test]
fn the_reason_it_is_not_shown_does_not_change_more_often_than_every_ten_seconds() {
    let mut played = Played::on_a_screen(AT_60_HZ);
    let mut reasons = vec![];
    for scene in 0..40 {
        let until = played.ms + 3e3;
        while played.ms < until {
            played.step(if scene % 2 == 0 { pc(14.0, 10.0, 6.0) } else { pc(14.0, 10.0, 13.0) }, 0.0);
            if reasons.last().is_none_or(|(_, last)| *last != played.worth.verdict) {
                reasons.push((played.ms / 1e3, played.worth.verdict));
            }
        }
    }
    assert_eq!(reasons[0].1, Verdict::Unknown);
    assert!((5.0..5.6).contains(&reasons[1].0), "{reasons:?}");
    assert!(reasons.len() > 3, "{reasons:?}");
    assert!(reasons[1..].windows(2).all(|two| two[1].0 - two[0].0 >= 10.0), "{reasons:?}");
    assert!(reasons[1..].iter().all(|(_, verdict)| [Verdict::ScreenFed, Verdict::CardShort].contains(verdict)));
}

const PAUSED: Pc = pc(4.0, 7.4, 2.0);

#[test]
fn in_three_sessions_of_a_player_it_is_on_from_the_world_s_second_second_to_its_last() {
    for session in [TEN_MINUTES, FIVE_MINUTES, THREE_MINUTES] {
        let mut played = Played::always(0.85);
        let [away, world] = played.away_in_the_world(session);
        assert!(world > 180.0 && away < 1.6, "{away} s of {world}: {:?}", played.changes);
        assert_eq!(played.went_in_the_world, 0, "{:?}", played.changes);
    }
}

#[test]
fn a_menu_that_fills_the_screen_or_the_limit_rests_it_until_the_world_is_back() {
    let (town, menu) = (pc(14.0, 19.0, 18.5), pc(4.0, 5.0, 2.0));
    for (limit, screen_ms) in [(AT_60_HZ, AT_144_HZ), (0.0, AT_60_HZ), (0.0, AT_144_HZ)] {
        let mut played = Played::always(0.86);
        (played.limit, played.screen_ms, played.behind) = (limit, screen_ms, 3);
        assert!(played.plays(town, 70.0), "{:?}", played.changes);
        let lit = played.worth.lit;
        for seconds in [60.0, 1.7, 3.1, 30.0] {
            let (from, rests) = (played.ms / 1e3, seconds > 3.0);
            assert_eq!(played.stays_in_a_menu(menu, seconds), !rests, "{limit} {seconds}: {:?}", played.changes);
            assert!(!rests || played.changes.last().is_some_and(|(at, on)| !on && (1.9..2.7).contains(&(at - from))));
            assert!(played.plays(town, 0.12), "four images later: {:?}", played.changes);
        }
        assert!(played.worth.lit >= lit && played.plays(town, 20.0), "{:?}", played.changes);
        assert_eq!(played.changes.len(), 7, "{:?}", played.changes);
    }
}

#[test]
fn neither_a_short_dark_moment_nor_one_that_does_not_fill_the_screen_rests_it() {
    let town = pc(14.0, 19.0, 18.5);
    let mut played = Played::always(0.86);
    assert!(played.plays(town, 5.0));
    for moment in [pc(4.0, 5.0, 2.0), pc(9.0, 10.0, 9.0), pc(4.0, 7.4, 2.0)] {
        for _ in 0..20 {
            assert!(played.stays_in_a_menu(moment, if moment.card > 8.0 { 20.0 } else { 0.9 }));
            assert!(played.plays(town, 0.5));
        }
    }
    assert_eq!(played.changes.len(), 1, "{:?}", played.changes);
}

#[test]
fn a_title_that_fills_the_screen_now_and_then_does_not_send_it_away() {
    let mut played = Played::on_a_screen(AT_60_HZ);
    (played.worth.led, played.worth.always, played.second, played.more) = (true, true, 0.8, 0.6);
    for _ in 0..25 {
        played.plays(pc(14.0, 19.0, 15.0), 6.0);
        played.plays(pc(11.0, 16.0, 13.0), 6.0);
    }
    assert_eq!(played.changes.len(), 1, "{:?}", played.changes);
}

#[test]
fn a_menu_does_not_bring_it_where_its_steps_would_be_too_long() {
    let mut played = Played::always(0.8);
    let heavy = pc(14.0, 19.0, 31.0);
    assert!(played.plays(pc(12.0, 14.0, 13.5), 10.0) && !played.plays(heavy, 10.0), "{:?}", played.changes);
    let went = played.ms;
    while played.ms < went + 40e3 {
        assert!(!played.stays_in_a_menu(pc(4.0, 5.0, 2.0), 4.0) && !played.plays(heavy, 4.0), "{:?}", played.changes);
    }
    assert!(!played.worth.rests);
}

#[test]
fn a_menu_neither_brings_it_nor_sends_it_away() {
    let town = pc(12.0, 15.9, 15.2);
    let mut played = Played::always(0.86);
    played.behind = 3;
    assert!(!played.stays_in_a_menu(pc(0.5, 1.0, 0.2), 20.0), "nor does what loads before the world: {:?}", played.changes);
    assert!(!played.plays(town, 0.9) && played.plays(town, 0.7), "{:?}", played.changes);
    for menu in 0..40 {
        let seconds = if menu % 8 == 0 { 60.0 } else { 3.0 } + 0.007 * f64::from(menu);
        assert!(played.stays_in_a_menu(if menu % 2 == 0 { PAUSED } else { pc(4.0, 9.2, 3.5) }, seconds));
        assert!(played.plays(town, 2.0 + 0.011 * f64::from(menu)));
    }
    assert_eq!(played.changes.len(), 1, "{:?}", played.changes);
}

#[test]
fn it_goes_only_for_a_loss_that_lasts() {
    let scene = |first: f64| pc(14.0, 18.0, first);
    let went = |scenes: &[(Pc, f64, f64)]| {
        let mut played = Played::always(0.8);
        assert!(played.plays(pc(12.0, 14.0, 13.5), 70.0), "{:?}", played.changes);
        for &(pc, second, seconds) in scenes {
            played.second = second;
            played.plays(pc, seconds);
        }
        played.changes.get(1).map(|(at, _)| at - 70.0)
    };
    assert_eq!(went(&[(pc(12.0, 14.0, 13.5), 1.11, 60.0)]), None, "96 images for each hundred of the title alone");
    assert!(went(&[(pc(12.0, 14.0, 13.5), 1.3, 60.0)]).is_some_and(|after| (10.0..14.0).contains(&after)), "89 for each hundred");
    assert_eq!(went(&[(pc(12.0, 14.0, 13.5), 1.3, 9.0), (pc(12.0, 14.0, 13.5), 0.8, 60.0)]), None, "for nine seconds");
    assert_eq!(went(&[(scene(27.0), 0.8, 60.0)]), None, "steps of 49.2 ms");
    assert!(went(&[(scene(29.0), 0.8, 60.0)]).is_some_and(|after| (5.0..9.0).contains(&after)), "steps of 52.8 ms");
    assert_eq!(went(&[(scene(29.0), 0.8, 4.0), (scene(24.0), 0.8, 60.0)]), None, "for four seconds");
    assert_eq!(went(&[(pc(55.0, 20.0, 15.0), 0.8, 60.0)]), None, "it is not what makes these steps last 55 ms");
}

#[test]
fn it_comes_without_a_gain_to_show_but_not_for_steps_that_are_too_long() {
    for (scene, comes) in [(pc(9.0, 11.0, 14.5), true), (pc(14.0, 18.0, 27.0), true), (pc(14.0, 18.0, 28.5), false)] {
        let mut played = Played::always(0.95);
        assert_eq!(played.plays(scene, 1.6), comes, "{:?}", (scene.card, &played.changes));
        assert_eq!(played.changes.len(), usize::from(comes));
    }
}

#[test]
fn what_it_loses_right_after_it_came_keeps_it_away_twice_as_long_each_time() {
    let mut played = Played::always(0.66);
    let (bears, does_not) = (pc(14.0, 19.0, 24.2), pc(14.0, 19.0, 31.0));
    played.plays(bears, 10.0);
    for _ in 0..30 {
        played.plays(does_not, 6.0);
        played.plays(bears, 6.0);
    }
    assert!(played.changes.len() <= 12, "{:?}", played.changes);
    let aways: Vec<f64> = played.between_changes().into_iter().filter(|(on, _)| !on).map(|(_, seconds)| seconds).collect();
    assert!(aways.iter().skip(1).zip([15.0, 30.0, 60.0, 120.0]).all(|(away, least)| *away >= least), "{aways:?}");
}

#[test]
fn a_heavy_scene_before_a_loading_screen_says_nothing_of_the_world_behind_it() {
    let (start_page, loading, on_foot) = (pc(20.0, 26.7, 26.3), pc(0.5, 1.5, 0.2), pc(14.0, 23.4, 23.0));
    let mut played = Played::always(0.94);
    played.behind = 3;
    assert!(!played.stays_in_a_menu(loading, 25.0));
    assert!(!played.plays(start_page, 9.0) && played.changes.len() == 2, "{:?}", played.changes);
    assert!(!played.stays_in_a_menu(loading, 3.0));
    assert!(played.plays(on_foot, 1.7) && played.plays(on_foot, 60.0), "{:?}", played.changes);
    assert_eq!((played.changes.len(), played.went_in_the_world), (3, 1), "{:?}", played.changes);
}

#[test]
fn another_setting_is_looked_at_a_second_later_whatever_came_before() {
    let (native, quality) = (([2560, 1440], 1, false), ([1712, 960], 1, false));
    let mut played = Played::always(0.9);
    let is_set_to = |played: &mut Played, setting| {
        let now = played.now();
        played.worth.is_set_to(now, setting);
    };
    is_set_to(&mut played, quality);
    assert!(played.plays(pc(12.0, 14.5, 14.0), 3.0));
    is_set_to(&mut played, native);
    assert!(!played.plays(pc(14.0, 19.0, 31.0), 20.0), "{:?}", played.changes);
    assert_eq!(played.worth.in_vain, 1);
    is_set_to(&mut played, quality);
    assert!(played.plays(pc(12.0, 14.5, 14.0), 1.6), "{:?}", played.changes);
    is_set_to(&mut played, ([1712, 960], 1, true));
    assert!(played.plays(pc(12.0, 14.5, 12.0), 20.0));
    assert_eq!(played.changes.len(), 3, "a setting that it bears does not send it away: {:?}", played.changes);
}

#[test]
fn it_stays_away_only_as_long_as_the_title_alone_fills_the_screen() {
    let mut played = Played::always(0.86);
    assert!(played.plays(pc(12.0, 14.0, 13.5), 20.0));
    assert!(!played.plays(pc(5.0, 6.5, 6.0), 30.0));
    assert_eq!(played.worth.verdict, Verdict::ScreenFed);
    assert!(played.plays(pc(5.0, 8.0, 7.5), 4.0), "125 images a second on a screen of 144: {:?}", played.changes);
    let mut limited = Played::always(0.86);
    limited.limit = 1e3 / 60.0;
    assert!(!limited.plays(pc(12.0, 14.0, 13.5), 30.0));
    assert_eq!(limited.worth.verdict, Verdict::LimitFed);
    assert!(limited.plays(pc(12.0, 19.0, 18.5), 4.0), "{:?}", limited.changes);
}

#[test]
fn beside_a_generator_the_screen_is_full_once_the_title_and_what_is_generated_fill_it() {
    let mut played = Played::always(0.86);
    played.worth.pictures = 2.0;
    assert!(!played.plays(pc(8.0, 12.5, 12.0), 30.0), "80 images and as many generated on a screen of 144");
    assert_eq!(played.worth.verdict, Verdict::ScreenFed);
    assert!(played.plays(pc(8.0, 16.5, 16.0), 4.0), "60 and as many generated: {:?}", played.changes);
    let mut without = Played::always(0.86);
    assert!(without.plays(pc(8.0, 12.5, 12.0), 30.0), "80 images alone on the same screen");
}

const BY_BOTH_RULES: [bool; 2] = [false, true];

fn beside_by(by_gain: bool, generated: u32, answers: [f64; 2]) -> Played {
    let mut played = beside(generated, answers);
    (played.worth.by_gain, played.worth.by_steps) = (by_gain, Steps::Enough);
    played
}

fn beside(generated: u32, answers: [f64; 2]) -> Played {
    let mut played = Played::led(0.86, 0.6);
    (played.worth.pictures, played.answers, played.screen_ms) = (f64::from(1 + generated), answers, 1e3 / 480.0);
    played.worth.goes_beside(played.now(), generated);
    played
}

#[test]
fn beside_a_generator_it_stays_only_where_it_gives_more_and_answers_no_more_than_5_ms_later() {
    let town = pc(12.0, 17.1, 15.0);
    for (generated, later, verdict) in [(1, 2.9, Verdict::Pays), (1, 4.3, Verdict::Pays), (3, 6.9, Verdict::Later), (3, 11.3, Verdict::Later)] {
        for by_gain in BY_BOTH_RULES {
            let mut played = beside_by(by_gain, generated, [50.0, 50.0 + later]);
            played.plays(town, 20.0);
            assert_eq!(played.worth.verdict, verdict, "{by_gain}, {generated} generated, {later} ms: {:?}", played.changes);
        }
    }
    let mut alone = Played::led(0.86, 0.6);
    (alone.answers, alone.screen_ms) = ([50.0, 61.3], 1e3 / 480.0);
    assert!(alone.plays(town, 20.0), "nothing is generated: as before");
    let mut little = beside(3, [50.0; 2]);
    (little.second, little.more) = (0.95, 1.5);
    assert!(!little.plays(pc(12.0, 14.0, 13.9), 60.0), "its two images take the card as long as two steps of the title alone");
    assert_eq!(little.worth.verdict, Verdict::CardShort, "{:?}", little.changes);
}

#[test]
fn another_multiplier_is_looked_at_anew_whatever_came_of_the_one_before() {
    let town = pc(12.0, 17.1, 15.0);
    let mut played = beside(3, [50.0, 61.3]);
    assert!(!played.plays(town, 60.0) && played.worth.verdict == Verdict::Later);
    (played.answers, played.worth.pictures) = ([50.0, 52.9], 2.0);
    played.worth.goes_beside(played.now(), 1);
    assert!(played.plays(town, 6.0), "{:?}", played.changes);
    assert!(played.plays(town, 60.0), "{:?}", played.changes);
    for (generated, later, verdict) in [(3, 11.3, Verdict::Later), (1, 2.9, Verdict::Pays), (3, 3.0, Verdict::Pays), (2, 6.9, Verdict::Later)] {
        (played.answers, played.worth.pictures) = ([50.0, 50.0 + later], f64::from(1 + generated));
        played.worth.goes_beside(played.now(), generated);
        assert!(!played.worth.on(), "it stays without its delay being known at {generated} generated");
        played.plays(town, 20.0);
        assert_eq!(played.worth.verdict, verdict, "{generated} generated, {later} ms: {:?}", played.changes);
    }
    played.worth.goes_beside(played.now(), 1);
    played.answers = [50.0, 52.9];
    assert!(played.plays(town, 20.0), "{:?}", played.changes);
    played.worth.goes_beside(played.now(), 0);
    assert!(played.worth.on(), "nothing to look at when the generator goes");
}

#[test]
fn a_generator_turned_on_in_a_menu_has_its_delay_looked_at_once_the_world_is_back() {
    let (town, menu) = (pc(12.0, 17.1, 15.0), pc(4.0, 5.0, 2.0));
    for (generated, later, verdict) in [(1, 11.3, Verdict::Later), (3, 11.3, Verdict::Later), (1, 2.9, Verdict::Pays)] {
        for in_the_menu_s in [0.0, 0.5, 30.0] {
            let mut played = Played::always(0.86);
            assert!(played.plays(town, 20.0) && !played.stays_in_a_menu(menu, 10.0) && played.worth.rests);
            (played.answers, played.worth.pictures) = ([50.0, 50.0 + later], f64::from(1 + generated));
            (played.worth.always, played.screen_ms, played.worth.screen) = (false, 1e3 / 480.0, None);
            played.worth.goes_beside(played.now(), generated);
            assert!(!played.stays_in_a_menu(menu, in_the_menu_s));
            assert!(!played.plays(town, 4.5), "back without its delay being known: {:?}", played.changes);
            played.plays(town, 20.0);
            assert_eq!(played.worth.verdict, verdict, "{generated} generated, {later} ms, {in_the_menu_s} s: {:?}", played.changes);
        }
    }
}

#[test]
fn beside_a_generator_it_is_not_back_before_the_title_s_own_delay_is_known() {
    let town = pc(12.0, 17.1, 15.0);
    let anew: [fn(&mut Worth, Instant); 3] = [
        |worth, now| worth.leaves_at_least(now, 20),
        |worth, now| worth.is_set_to(now, ([1280, 720], 1, true)),
        |worth, now| worth.goes_for_a_loss(now),
    ];
    for looks_anew in anew {
        for (later, verdict) in [(20.0, Verdict::Later), (2.9, Verdict::Pays)] {
            let mut played = beside_by(true, 1, [33.0, 33.0 + later]);
            played.worth.is_set_to(played.now(), ([1920, 1080], 1, true));
            played.plays(town, 3.0);
            (played.worth.verdict, played.worth.alone) = (Verdict::TooFewSteps, None);
            let now = played.now();
            looks_anew(&mut played.worth, now);
            assert!(!played.plays(town, 2.5), "its delay is not known yet: {:?}", played.changes);
            played.plays(town, 20.0);
            assert_eq!(played.worth.verdict, verdict, "{later} ms: {:?}", played.changes);
        }
    }
    let mut unanswered = beside_by(true, 1, [33.0, 53.0]);
    let start = unanswered.now();
    unanswered.worth.alone = None;
    let expected = Expected { without: 25.0, with: 27.5 };
    let told = |worth: &mut Worth, seconds: f64| {
        worth.since = Some(start);
        worth.loses_or_answers_later(start + Duration::from_secs_f64(seconds), expected, 13.0, None)
    };
    assert_eq!([1.0, 4.9, 5.1].map(|at| told(&mut unanswered.worth, at)), [Verdict::Unknown, Verdict::Unknown, Verdict::Pays]);
}

#[test]
fn beside_a_generator_a_lighter_scene_ends_the_wait_of_what_showed_later() {
    let (town, lighter) = (pc(12.0, 17.1, 15.0), pc(12.0, 14.0, 11.0));
    for by_gain in BY_BOTH_RULES {
        let mut played = beside_by(by_gain, 3, [50.0, 61.3]);
        assert!(!played.plays(town, 40.0) && played.worth.verdict == Verdict::Later, "{by_gain}: {:?}", played.changes);
        played.answers = [50.0, 52.0];
        assert!(!played.plays(town, 10.0), "{by_gain}: {:?}", played.changes);
        assert!(played.plays(lighter, 9.0), "{by_gain}: {:?}", played.changes);
    }
}

#[test]
fn beside_a_generator_what_the_title_waits_before_it_looks_is_no_delay() {
    let [alone, with] = [(67.0, 17.0), (78.0, 33.0)].map(|(since_its_step, looked_after)| [Some(since_its_step), Some(since_its_step - looked_after)]);
    for (generated, verdict) in [(1, Verdict::Pays), (3, Verdict::Pays)] {
        let mut played = beside(generated, [0.0; 2]);
        played.answers = [alone, with].map(|answered| played.worth.judges_the_delay_by(answered).expect("told"));
        assert_eq!(played.answers, [50.0, 45.0]);
        played.plays(pc(12.0, 17.1, 15.0), 20.0);
        assert_eq!(played.worth.verdict, verdict, "{generated} generated: {:?}", played.changes);
    }
    let mut by_the_step = beside(1, [67.0, 78.0]);
    by_the_step.plays(pc(12.0, 17.1, 15.0), 20.0);
    assert_eq!(by_the_step.worth.verdict, Verdict::Later, "counted from its step, the same title answers 11 ms later");
    let nothing_generated = beside(0, [0.0; 2]);
    assert_eq!([alone, with].map(|answered| nothing_generated.worth.judges_the_delay_by(answered)), [Some(67.0), Some(78.0)], "as before");
}

#[test]
fn beside_a_generator_the_mouse_is_judged_where_its_image_is_shown() {
    let town = pc(12.0, 17.1, 15.0);
    let plays = |generated, later_on_the_card, later_on_the_screen: Option<f64>, to_the_screen| {
        let mut played = beside(generated, [50.0, 50.0 + later_on_the_card]);
        played.shown = later_on_the_screen.map(|later| [57.0, 57.0 + later]);
        played.worth.to_the_screen = to_the_screen;
        played.plays(town, 20.0);
        played.worth.verdict
    };
    assert_eq!(plays(1, 4.0, Some(9.3), true), Verdict::Later, "its image waits behind the generated ones");
    assert_eq!(plays(1, 6.5, Some(-7.0), true), Verdict::Pays, "the mouse, read once more, shows sooner than without it");
    assert_eq!(plays(1, 4.0, Some(9.3), false), Verdict::Pays, "as before, where the mouse is not read once more");
    assert_eq!(plays(1, 6.5, Some(-7.0), false), Verdict::Later, "as before, where the mouse is not read once more");
    let untold = [4.0, 6.5].map(|later| plays(1, later, None, true));
    assert_eq!(untold, [Verdict::Pays, Verdict::Later], "as before, where no image told when it was shown");
    assert_eq!(plays(0, 2.0, Some(60.0), true), Verdict::Pays, "nothing is generated: as before");
}

#[test]
fn beside_a_generator_it_does_not_come_in_a_menu_nor_stay_after_a_pause_that_hid_its_delay() {
    let (town, menu) = (pc(12.0, 17.1, 15.0), pc(12.0, 17.1, 12.0));
    let mut played = beside(1, [50.0, 61.3]);
    assert!(!played.stays_in_a_menu(menu, 60.0) && played.changes.is_empty(), "{:?}", played.changes);
    assert!(played.plays(town, 7.0), "{:?}", played.changes);
    played.step(town, 1.5e3);
    assert!(!played.worth.on(), "its delay was not known yet");
    played.plays(town, 20.0);
    assert_eq!(played.worth.verdict, Verdict::Later, "{:?}", played.changes);
    let mut known = beside(1, [50.0, 52.9]);
    assert!(known.plays(town, 30.0) && known.stays_in_a_menu(menu, 30.0), "{:?}", known.changes);
    known.step(town, 1.5e3);
    assert!(known.plays(town, 30.0) && known.changes.len() == 1, "{:?}", known.changes);
}

#[test]
fn neither_a_longer_delay_nor_a_window_left_for_a_while_keeps_it_away() {
    let town = pc(12.0, 14.0, 13.5);
    let mut played = Played::always(0.86);
    played.answers = [33.0, 60.0];
    assert!(played.plays(town, 60.0), "{:?}", played.changes);
    for _ in 0..300 {
        played.step(town, 0.0);
        played.worth.held_by_another(played.now());
        assert!(!played.worth.on());
    }
    assert!(played.plays(town, 1.6), "{:?}", played.changes);
    played.draws_none = true;
    played.plays(town, 61.0);
    let tries = played.between_changes();
    assert!(tries.iter().rev().take(8).all(|(_, seconds)| (5.0..5.6).contains(seconds)), "{tries:?}");
    played.draws_none = false;
    assert!(played.plays(town, 6.0), "{:?}", played.changes);
}

#[test]
fn turned_on_it_leaves_a_generator_alone_only_where_a_limit_would_hold_the_title_back() {
    let held = |generated: u32, most: u32| too_many_for_the_limit(generated, |pictures| most / pictures >= 29, || false);
    assert_eq!([1, 2, 3, 5].map(|generated| held(generated, u32::MAX)), [None; 4], "without a limit, six are generated for each");
    assert_eq!([1, 2, 3, 5].map(|generated| held(generated, 232)), [None, None, None, Some(Refused::LimitTooLow)]);
    assert_eq!([1, 2].map(|generated| held(generated, 138)), [None, Some(Refused::LimitTooLow)]);
    assert_eq!(held(0, 40), None, "nothing is generated, and a limit alone is not minded");
    let alone = |most: u32| too_many_for_the_limit(0, |pictures| most / pictures >= 29, || true);
    let too_low = Some(Refused::LimitTooLowAlone);
    assert_eq!([20, 30, 40, 60, 75, u32::MAX].map(alone), [too_low, too_low, too_low, None, None, None]);
}

#[test]
fn turned_on_it_comes_and_goes_once_for_each_limit_the_player_chooses() {
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    use crate::submission::frame::{paced_interval, set_cap_frames, set_rate, title_rate_allowed};
    const NAME: &str = "turned_on_it_comes_and_goes_once_for_each_limit_the_player_chooses";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, false);
    }
    let (mut on, mut played) = (true, Vec::new());
    let mut chooses = |limit: f64| {
        set_rate(Some(limit), false);
        let mut turns = 0;
        for _ in 0..600 {
            let goes_on = refuses().is_none();
            turns += u32::from(goes_on != on);
            on = goes_on;
            middle_image::may_follow(on);
            if on {
                middle_image::drawn(8.0);
            }
            crate::submission::frame::counts_what_is_shown_for_test();
        }
        let title = title_rate_allowed(0).map_or(0.0, |_| 1.0 / paced_interval().as_secs_f64());
        played.push((limit as u32, on, turns, title.round() as u32));
    };
    for limit in [60.0, 30.0, 40.0, 60.0, 40.0, 120.0, 30.0, 1000.0] {
        chooses(limit);
    }
    let expected = [
        (60, true, 0, 30),
        (30, false, 1, 30),
        (40, false, 0, 40),
        (60, true, 1, 30),
        (40, false, 1, 40),
        (120, true, 1, 60),
        (30, false, 1, 30),
        (1000, true, 1, 0),
    ];
    assert_eq!(played, expected, "the limit, whether it is shown, how often that changed, and the title's own images");
    set_cap_frames(false);
    set_rate(Some(30.0), false);
    assert_eq!(refuses(), None, "a limit on the title's own images leaves it all of them");
}

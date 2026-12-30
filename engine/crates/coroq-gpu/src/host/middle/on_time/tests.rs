// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const EVERY_MS: f64 = 1e3 / 144.0;
const SHAKEN_MS: [f64; 7] = [0.0, 0.7, -0.9, 0.3, -0.4, 1.0, -0.8];

fn ms(ms: f64) -> Duration {
    Duration::from_secs_f64(ms / 1e3)
}

struct Shown {
    image: u32,
    whole: bool,
    drawn_ms: f64,
    at_ms: f64,
    mouse_ms: Option<f64>,
}

struct Played {
    on_time: OnTime,
    started: Instant,
    refreshes: Option<Refreshes>,
    shown: Vec<Shown>,
    drawn_ms: f64,
    images: u32,
    in_use: bool,
    halfway_ms: f64,
}

impl Played {
    fn new() -> Played {
        let started = Instant::now();
        let refreshes = Some(Refreshes::for_test(started, ms(EVERY_MS)));
        Played { on_time: OnTime::NEW, started, refreshes, shown: Vec::new(), drawn_ms: 100.0, images: 0, in_use: true, halfway_ms: 0.0 }
    }

    fn at(&self, at_ms: f64) -> Instant {
        self.started + ms(at_ms)
    }

    fn step(&mut self, lasts_ms: f64, middle_ms: Option<f64>, sent_before_ms: Option<f64>) {
        self.images += 1;
        self.drawn_ms += lasts_ms;
        let (image, drawn_ms) = (self.images, self.drawn_ms);
        let off = |at: Instant, from: Instant| 1e3 * seconds(from, at);
        let mut looks = [None; 2];
        if let Some((before_ms, refreshes)) = sent_before_ms.zip(self.refreshes) {
            let sent_ms = drawn_ms - before_ms;
            let taken = self.on_time.takes(image, self.at(sent_ms), refreshes, self.in_use).unwrap_or(Taken::AT_ONCE);
            self.on_time.is_read(image, i64::from(image), taken);
            let middle = middle_ms.and_then(|middle_ms| {
                let read = self.at((drawn_ms + middle_ms - before_ms).max(sent_ms));
                self.on_time.middle_looks_at(image, read, refreshes, self.in_use)
            });
            looks = [Some(sent_ms - 1e3 * taken.earlier_s), middle.map(|at| off(at, self.started))];
        }
        let whole = self.on_time.whole_is_drawn(image, self.at(drawn_ms), self.refreshes);
        let at_ms = whole.map_or(drawn_ms, |at| off(at, self.started));
        self.shown.push(Shown { image, whole: true, drawn_ms, at_ms, mouse_ms: looks[0] });
        if let Some(middle_ms) = middle_ms {
            let drawn_ms = drawn_ms + middle_ms;
            let middle = self.on_time.middle_is_drawn(self.at(drawn_ms), self.refreshes).flatten();
            let at_ms = middle.map_or(drawn_ms + self.halfway_ms, |at| off(at, self.started));
            self.on_time.goes(self.at(at_ms));
            self.shown.push(Shown { image, whole: false, drawn_ms, at_ms, mouse_ms: looks[1] });
        }
    }

    fn steps(&mut self, many: usize, lasts_ms: f64, middle_ms: Option<f64>, sent_before_ms: Option<f64>) {
        let shaken = |n: usize| SHAKEN_MS[n % SHAKEN_MS.len()];
        for n in 0..many {
            let sent = sent_before_ms.map(|before| before + 2.0 * shaken(n + 3));
            self.step(lasts_ms + shaken(n + 1) - shaken(n), middle_ms.map(|middle| middle + 0.5 * shaken(n + 2)), sent);
        }
    }

    fn since(&self, image: u32) -> impl Iterator<Item = &Shown> {
        self.shown.iter().filter(move |shown| shown.image > image)
    }
}

fn off_a_refresh_ms(at_ms: f64) -> f64 {
    let nth = at_ms / EVERY_MS;
    (nth - nth.round()).abs() * EVERY_MS
}

const KEPT_AT_MOST_MS: f64 = 2.0 * EVERY_MS;

#[test]
fn each_image_is_shown_at_a_refresh_with_a_mouse_of_the_same_age() {
    let mut played = Played::new();
    played.steps(160, 33.4, Some(16.5), Some(21.0));
    let ages: Vec<f64> = played.since(60).map(|shown| shown.at_ms - shown.mouse_ms.expect("it was read")).collect();
    assert!(played.since(60).all(|shown| off_a_refresh_ms(shown.at_ms) < 0.01));
    assert!(played.since(60).all(|shown| shown.at_ms >= shown.drawn_ms && shown.at_ms <= shown.drawn_ms + KEPT_AT_MOST_MS));
    let near = ages.windows(2).filter(|two| (two[1] - two[0]).abs() < 0.3).count();
    assert!(near as f64 > 0.9 * ages.len() as f64, "{ages:?}");
    let mean = ages.iter().sum::<f64>() / ages.len() as f64;
    assert!((21.0..31.0).contains(&mean), "{mean} ms from the mouse to the refresh");
    assert_eq!(played.on_time.told.late, 0);
}

#[test]
fn no_two_images_are_meant_for_the_same_refresh_and_the_one_between_is_near_the_middle() {
    let mut played = Played::new();
    played.steps(160, 33.4, Some(16.5), Some(21.0));
    let at: Vec<f64> = played.since(20).map(|shown| shown.at_ms).collect();
    assert!(at.windows(2).all(|two| two[1] - two[0] > 0.9 * EVERY_MS), "{at:?}");
    for (n, three) in played.shown.windows(3).enumerate().skip(40).filter(|(_, three)| three[0].whole) {
        let off = three[1].at_ms - 0.5 * (three[0].at_ms + three[2].at_ms);
        assert!(off.abs() < EVERY_MS, "{n}: {off} ms off the middle");
    }
}

#[test]
fn one_that_comes_too_late_for_its_refresh_is_shown_at_once() {
    let mut played = Played::new();
    played.steps(60, 33.4, Some(16.5), Some(21.0));
    let late = played.on_time.told.late;
    played.step(45.0, Some(16.5), Some(33.0));
    let whole = played.shown.iter().rev().find(|shown| shown.whole).expect("it was shown");
    assert_eq!(whole.at_ms, whole.drawn_ms);
    assert!((late + 1..=late + 2).contains(&played.on_time.told.late));
}

#[test]
fn a_camera_the_mouse_does_not_turn_is_shown_at_once() {
    let mut played = Played::new();
    played.steps(60, 33.4, Some(16.5), None);
    played.in_use = false;
    played.steps(60, 33.4, Some(16.5), Some(21.0));
    assert!(played.since(0).all(|shown| shown.at_ms == shown.drawn_ms), "with a controller, then a mouse at rest");
    assert_eq!(played.on_time.told, Told::default(), "and nothing is told of them");
    assert!(!played.on_time.waits(played.images));
}

#[test]
fn a_mouse_that_moves_again_is_shown_at_a_refresh_from_its_first_image() {
    let mut played = Played::new();
    played.steps(60, 33.4, Some(16.5), Some(21.0));
    for _ in 0..3 {
        (played.in_use, played.halfway_ms) = (false, 11.0);
        played.steps(40, 33.4, Some(16.5), Some(21.0));
        assert_eq!(played.on_time.shown, Some(played.at(played.shown[played.shown.len() - 1].at_ms)), "as late as it was let go");
        let (rested, before) = (played.images, played.shown.len());
        (played.in_use, played.halfway_ms) = (true, 0.0);
        played.steps(40, 33.4, Some(16.5), Some(21.0));
        assert!(played.since(rested).all(|shown| off_a_refresh_ms(shown.at_ms) < 0.01));
        let at: Vec<f64> = played.shown[before - 1..].iter().map(|shown| shown.at_ms).collect();
        assert!(at.windows(2).all(|two| two[1] - two[0] > 0.5 * EVERY_MS), "{at:?}");
        let ages: Vec<f64> = played.since(rested).map(|shown| shown.at_ms - shown.mouse_ms.expect("it was read")).collect();
        assert!(ages.windows(2).take(6).all(|two| (two[1] - two[0]).abs() < 1.0), "no leap as it starts: {ages:?}");
    }
}

#[test]
fn the_game_alone_is_shown_at_a_refresh_with_a_mouse_of_the_same_age() {
    let mut played = Played::new();
    played.steps(160, 18.1, None, Some(14.0));
    assert!(played.since(60).all(|shown| off_a_refresh_ms(shown.at_ms) < 0.01));
    let ages: Vec<f64> = played.since(60).map(|shown| shown.at_ms - shown.mouse_ms.expect("it was read")).collect();
    let near = ages.windows(2).filter(|two| (two[1] - two[0]).abs() < 0.3).count();
    assert!(near as f64 > 0.9 * ages.len() as f64, "{ages:?}");
    assert!(played.on_time.aims.iter().all(|aim| aim.middle.is_none()));
}

#[test]
fn images_as_many_as_the_refreshes_and_a_screen_nobody_foresees_are_left_alone() {
    let mut quick = Played::new();
    quick.steps(60, 7.2, None, Some(6.0));
    let mut unknown = Played::new();
    unknown.refreshes = None;
    unknown.steps(60, 33.4, Some(16.5), Some(21.0));
    for played in [quick, unknown] {
        assert!(played.since(0).all(|shown| shown.at_ms == shown.drawn_ms));
        assert_eq!((played.on_time.told.whole, played.on_time.told.middle), (0, 0));
    }
}

#[test]
fn after_a_pause_nothing_is_foreseen_from_before_it() {
    let mut played = Played::new();
    played.steps(60, 33.4, Some(16.5), Some(21.0));
    played.step(900.0, Some(16.5), Some(21.0));
    let known = &played.on_time;
    assert!(known.steps_s.is_empty() && known.ages_s.is_empty() && known.age_s.is_none());
    played.steps(KNOWN_FROM + 60, 25.0, Some(12.0), Some(18.0));
    assert!(played.since(66 + KNOWN_FROM as u32).all(|shown| off_a_refresh_ms(shown.at_ms) < 0.01));
}

#[test]
fn on_a_slow_screen_nothing_is_kept_past_the_limit_and_the_order_stays() {
    let mut played = Played::new();
    let every_ms = 1e3 / 60.0;
    played.refreshes = Some(Refreshes::for_test(played.started, ms(every_ms)));
    played.steps(300, 40.0, Some(12.0), Some(21.0));
    let most_ms = HELD_AT_MOST.as_secs_f64() * 1e3 + 1e-3;
    assert!(played.since(0).all(|shown| shown.at_ms - shown.drawn_ms <= most_ms));
    let at: Vec<f64> = played.since(0).map(|shown| shown.at_ms).collect();
    assert!(at.windows(2).all(|two| two[1] > two[0]), "{at:?}");
}

#[test]
fn how_long_an_image_was_kept_is_known_by_its_mouse() {
    let mut played = Played::new();
    played.steps(60, 33.4, Some(16.5), Some(21.0));
    let last = played.shown.iter().rev().find(|shown| shown.whole).expect("it was shown");
    let was_kept = |held: Duration| (held.as_secs_f64() * 1e3 - (last.at_ms - last.drawn_ms)).abs() < 1e-3;
    assert!(was_kept(played.on_time.held(Some(i64::from(last.image))).expect("its mouse is known")));
    assert!(was_kept(played.on_time.held(None).expect("the last one shown, with a controller")));
    assert_eq!(OnTime::NEW.held(None), None, "none was shown");
}

#[test]
fn quick_steps_are_not_kept_longer_and_longer() {
    for (lasts_ms, middle_ms) in [(28.0, 13.0), (24.0, 10.0), (20.0, 8.0), (18.0, 7.0)] {
        let mut played = Played::new();
        played.steps(400, lasts_ms, Some(middle_ms), Some(16.0));
        let kept: Vec<f64> = played.since(60).map(|shown| shown.at_ms - shown.drawn_ms).collect();
        let mean = kept.iter().sum::<f64>() / kept.len() as f64;
        assert!(mean < 1.4 * EVERY_MS, "{lasts_ms} ms a step: {mean} ms on average");
        let at: Vec<f64> = played.since(60).map(|shown| shown.at_ms).collect();
        assert!(at.windows(2).all(|two| two[1] > two[0]), "{lasts_ms} ms a step: shown in order");
    }
}

#[test]
fn an_image_whose_work_changes_much_is_meant_for_a_refresh_it_reaches() {
    const WORKS_MS: [f64; 11] = [0.0, 3.1, 1.2, 5.8, 0.6, 2.2, 7.0, 1.7, 0.3, 4.4, 2.7];
    let mut played = Played::new();
    for n in 0..220 {
        let (work, before) = (WORKS_MS[n % 11], WORKS_MS[(n + 10) % 11]);
        played.step(34.0 + work - before, Some(17.5 - 0.3 * work), Some(20.0 + work));
    }
    let read: Vec<&Shown> = played.since(60).filter(|shown| shown.mouse_ms.is_some()).collect();
    let off = read.iter().filter(|shown| off_a_refresh_ms(shown.at_ms) > 0.01).count();
    assert!((off as f64) < 0.12 * read.len() as f64, "{off} of {} came too late for their refresh", read.len());
    let ages: Vec<f64> = read.iter().map(|shown| shown.at_ms - shown.mouse_ms.expect("it was read")).collect();
    let even = ages.windows(2).filter(|two| (two[1] - two[0]).abs() < 0.6).count();
    assert!(even as f64 > 0.75 * ages.len() as f64, "{even} of {}: {ages:?}", ages.len());
}

#[test]
fn the_image_in_the_middle_is_meant_for_a_refresh_once_when_its_mouse_is_read() {
    let mut played = Played::new();
    played.steps(60, 33.4, Some(16.5), Some(21.0));
    let refreshes = played.refreshes.expect("known");
    let image = played.images + 1;
    let sent = played.at(played.drawn_ms + 12.0);
    played.on_time.takes(image, sent, refreshes, true).expect("it is foreseen");
    let aim = |played: &Played| played.on_time.aims.iter().find(|aim| aim.image == image).and_then(|aim| aim.middle).expect("one between");
    let read = sent + ms(24.0);
    let looks_at = played.on_time.middle_looks_at(image, read, refreshes, true).expect("it is foreseen");
    let meant = aim(&played);
    assert!(seconds(read, meant) > 0.021, "after what such an image takes: {}", seconds(read, meant));
    assert_eq!(played.on_time.middle_looks_at(image, read + ms(9.0), refreshes, false), Some(looks_at), "asked again, nothing moves");
    assert_eq!(aim(&played), meant);
    assert!(looks_at <= read + ms(1e3 * FURTHER_AT_MOST_S) && looks_at >= read - ms(1e3 * EARLIER_AT_MOST_S));
}

#[test]
fn an_image_in_the_middle_that_comes_back_after_two_left_out_is_meant_for_a_refresh_at_once() {
    let mut played = Played::new();
    played.steps(60, 33.4, Some(16.5), Some(21.0));
    played.steps(2, 18.0, None, Some(14.0));
    let before = played.shown.len();
    played.step(33.4, Some(16.5), Some(21.0));
    let middle = &played.shown[before + 1];
    assert!(!middle.whole && middle.mouse_ms.is_some(), "its mouse is taken for that refresh");
    assert!(off_a_refresh_ms(middle.at_ms) < 0.01, "{} ms off", off_a_refresh_ms(middle.at_ms));
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::present::screen_clock::at_play::Untold;

pub(super) type Moment = (f64, f64, f64, f64, f64);

const ROOM: f64 = 0.13;

pub(super) const ON_SIX_CORES: [Moment; 44] = [
    (21.6, 15.0, 30.1, 16.2, 17.0), (21.1, 15.5, 31.3, 17.3, 17.4), (21.4, 16.0, 33.3, 18.1, 17.2),
    (22.2, 16.6, 33.1, 18.1, 16.9), (22.9, 16.8, 33.0, 17.9, 17.4), (22.6, 16.3, 32.0, 17.3, 18.6),
    (21.4, 14.8, 30.2, 16.5, 17.0), (20.6, 14.5, 28.3, 16.1, 16.5), (20.4, 14.7, 28.9, 16.5, 15.7),
    (21.4, 16.1, 31.1, 17.4, 15.9), (22.0, 17.6, 34.8, 18.7, 16.8), (17.8, 15.2, 29.6, 16.6, 13.7),
    (16.8, 14.2, 28.2, 15.8, 13.1), (17.1, 14.4, 29.3, 16.5, 13.5), (17.3, 15.5, 30.4, 17.2, 12.5),
    (18.5, 16.6, 32.7, 18.3, 13.6), (21.6, 16.9, 35.1, 18.2, 17.0), (22.9, 17.5, 37.4, 19.3, 17.7),
    (25.5, 18.4, 39.1, 19.8, 18.9), (22.6, 17.9, 36.5, 19.3, 17.4), (20.8, 17.1, 34.4, 18.9, 15.4),
    (20.3, 16.8, 34.3, 18.2, 15.2), (18.7, 15.6, 29.9, 17.1, 13.8), (22.0, 17.2, 33.7, 18.3, 16.2),
    (23.5, 18.1, 37.9, 19.5, 17.5), (24.5, 19.6, 38.8, 20.8, 17.8), (22.4, 17.3, 37.2, 18.7, 16.6),
    (23.9, 16.9, 38.7, 18.3, 18.6), (25.8, 17.1, 40.0, 17.8, 19.7), (24.5, 17.0, 42.4, 18.8, 20.4),
    (26.4, 17.0, 42.6, 18.7, 20.9), (26.8, 18.3, 43.2, 19.8, 20.5), (26.7, 18.1, 41.0, 18.9, 19.6),
    (26.3, 17.8, 39.9, 19.2, 20.0), (25.8, 16.8, 39.7, 18.0, 19.9), (25.6, 17.3, 38.6, 18.5, 19.4),
    (22.6, 16.5, 35.8, 18.6, 18.4), (30.5, 18.0, 37.8, 18.2, 27.1), (29.0, 16.5, 32.1, 17.4, 30.2),
    (26.2, 16.2, 36.2, 17.0, 21.2), (26.3, 15.5, 33.6, 16.9, 22.9), (25.0, 15.8, 37.6, 16.7, 19.6),
    (22.2, 15.5, 36.0, 17.2, 18.7), (23.2, 15.9, 37.1, 17.2, 18.3),
];

pub(super) const AT_DLSS_QUALITY: [Moment; 42] = [
    (13.3, 12.0, 24.2, 13.7, 13.0), (14.0, 12.6, 25.1, 14.0, 13.1), (13.9, 13.1, 25.7, 14.5, 13.0),
    (13.7, 13.3, 26.3, 14.8, 13.3), (14.2, 13.1, 26.2, 14.8, 13.6), (14.0, 12.7, 25.9, 14.6, 14.9),
    (13.4, 12.1, 24.3, 13.8, 13.2), (13.0, 11.5, 23.6, 13.5, 12.9), (13.0, 12.0, 24.6, 14.0, 12.6),
    (13.3, 13.0, 25.2, 14.3, 12.4), (12.5, 12.4, 24.2, 13.3, 10.2), (11.8, 11.7, 22.8, 12.9, 9.2),
    (12.1, 12.0, 23.8, 13.4, 9.9), (13.4, 13.3, 25.8, 14.5, 9.9), (14.4, 14.3, 28.7, 15.9, 10.4),
    (14.5, 14.3, 27.0, 15.2, 11.6), (14.8, 14.7, 29.2, 16.3, 12.3), (15.4, 14.9, 30.7, 16.7, 13.4),
    (15.7, 15.6, 30.2, 16.8, 12.2), (14.4, 14.3, 28.0, 15.8, 11.2), (14.4, 14.3, 29.4, 16.1, 11.6),
    (13.4, 13.2, 25.7, 14.5, 10.2), (15.1, 15.0, 28.4, 15.8, 12.5), (15.4, 15.0, 30.6, 16.4, 13.2),
    (17.2, 16.9, 33.2, 17.6, 12.8), (14.9, 14.7, 29.5, 15.7, 12.5), (15.4, 14.1, 31.1, 15.6, 14.2),
    (14.9, 12.8, 31.8, 15.0, 14.5), (16.0, 14.1, 33.5, 15.9, 15.0), (17.5, 14.4, 34.7, 16.3, 15.6),
    (16.4, 14.3, 33.1, 16.4, 15.2), (17.5, 14.7, 31.5, 15.7, 15.1), (17.0, 14.7, 33.7, 16.5, 15.3),
    (15.7, 13.5, 30.0, 15.3, 14.5), (14.5, 13.4, 31.0, 15.8, 13.9), (14.2, 13.6, 30.2, 15.7, 14.2),
    (18.4, 14.4, 35.3, 16.3, 16.8), (17.4, 13.5, 31.6, 15.1, 15.8), (15.5, 12.8, 28.7, 14.3, 14.6),
    (15.6, 13.0, 30.6, 14.5, 14.3), (15.2, 12.7, 29.2, 14.3, 14.6), (14.2, 12.9, 30.0, 14.4, 13.6),
];

pub(super) const AT_ITS_OWN_SIZE: [Moment; 44] = [
    (14.9, 14.4, 28.8, 16.4, 13.3), (14.9, 14.4, 30.2, 17.1, 13.8), (15.7, 15.3, 31.2, 17.6, 16.0),
    (16.4, 16.1, 32.9, 18.1, 18.3), (16.4, 16.0, 32.6, 18.0, 17.9), (16.5, 16.1, 31.2, 17.6, 19.3),
    (15.2, 14.8, 30.5, 16.9, 18.9), (14.4, 14.0, 29.7, 16.4, 18.6), (14.8, 14.4, 29.5, 16.2, 17.6),
    (15.4, 15.0, 30.9, 16.9, 16.5), (16.6, 16.1, 35.0, 18.7, 15.4), (15.8, 15.4, 30.6, 17.2, 11.1),
    (14.1, 13.7, 28.2, 15.9, 11.1), (14.4, 14.1, 27.8, 15.6, 15.5), (15.3, 14.9, 29.2, 16.5, 15.5),
    (15.9, 15.5, 30.4, 17.2, 15.5), (17.2, 16.9, 33.8, 18.9, 10.8), (16.8, 16.3, 32.3, 18.2, 11.8),
    (17.6, 17.2, 35.0, 19.5, 12.3), (17.3, 16.9, 35.1, 19.3, 13.7), (17.2, 16.8, 34.0, 19.1, 11.9),
    (16.9, 16.5, 32.8, 18.6, 11.3), (16.9, 16.8, 31.4, 17.8, 11.2), (15.6, 15.2, 29.9, 17.0, 10.2),
    (17.9, 17.6, 34.2, 19.3, 12.6), (19.1, 18.3, 36.6, 19.6, 13.2), (18.9, 18.5, 37.9, 20.3, 13.0),
    (17.4, 17.0, 33.9, 18.4, 12.7), (16.9, 16.3, 36.6, 18.2, 14.9), (16.3, 15.5, 34.5, 17.6, 14.7),
    (17.6, 16.8, 40.1, 18.6, 15.7), (17.5, 16.4, 36.9, 18.9, 15.6), (17.6, 17.3, 40.1, 19.9, 15.8),
    (17.4, 16.5, 37.1, 19.0, 15.8), (16.9, 16.3, 35.0, 18.7, 14.9), (16.5, 15.2, 31.9, 17.4, 14.1),
    (16.6, 16.1, 35.3, 18.6, 14.0), (16.7, 15.9, 33.9, 18.3, 14.2), (18.4, 16.7, 36.5, 18.5, 16.1),
    (17.4, 15.6, 34.6, 17.4, 15.1), (15.8, 14.3, 33.0, 16.8, 14.7), (16.7, 15.2, 34.9, 17.6, 15.2),
    (16.8, 14.9, 33.4, 16.9, 14.7), (16.2, 15.2, 33.2, 17.7, 13.8),
];

const BY_THE_PROCESSOR: Moment = (19.0, 15.0, 31.0, 16.5, 18.0);
const BY_THE_CARD: Moment = (16.9, 16.5, 34.5, 18.2, 11.0);
const FOR_NOTHING: Moment = (17.0, 14.5, 36.0, 16.3, 14.0);

pub(super) struct Drive {
    pub(super) worth: Worth,
    start: Instant,
    pub(super) ms: f64,
    pub(super) dice: u64,
    images: f64,
    pub(super) with_it_ms: f64,
    pub(super) second_ms: Option<f64>,
    pub(super) threads_alone_ms: Option<f64>,
    pub(super) changes: Vec<(f64, bool)>,
    screen_ms: f64,
    waits_for_ms: f64,
    untold: Option<Untold>,
    pub(super) returns_less: bool,
}

impl Drive {
    pub(super) fn with(processors: usize) -> Drive {
        let (mut worth, start) = (Worth::new(), Instant::now());
        (worth.led, worth.always, worth.room, worth.slower_alone) = (true, true, Some(ROOM), slower_alone(processors));
        worth.by_gain = true;
        Drive {
            worth,
            start,
            ms: 0.0,
            dice: 7,
            images: 0.0,
            with_it_ms: 0.0,
            second_ms: None,
            threads_alone_ms: None,
            changes: Vec::new(),
            screen_ms: AT_144_HZ,
            waits_for_ms: 0.0,
            untold: None,
            returns_less: true,
        }
    }

    pub(super) fn waits_for_a_screen(mut self, hz: f64, is_told: bool) -> Drive {
        (self.screen_ms, self.waits_for_ms) = (1e3 / hz, 1e3 / hz);
        self.untold = (!is_told).then(|| Untold::of(hz));
        self
    }

    pub(super) fn whose_rate_moved(mut self) -> Drive {
        self.untold = self.untold.map(Untold::that_moved);
        self
    }

    fn more_or_less(&mut self) -> f64 {
        self.dice = self.dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        0.94 + 0.12 * (self.dice >> 40) as f64 / (1u64 << 24) as f64
    }

    pub(super) fn now(&self) -> Instant {
        self.start + Duration::from_secs_f64(self.ms / 1e3)
    }

    fn image(&mut self, (alone, card_alone, with, card_with, update): Moment) -> Option<Decided> {
        let on = self.worth.on();
        let threads_alone = self.threads_alone_ms.unwrap_or(alone.min(1.2 * update));
        let (step, first, threads) = if on { (with, card_with, update) } else { (alone, card_alone, threads_alone) };
        let (step, first) = (step * self.more_or_less(), first * self.more_or_less());
        let step = step.max(if on { 2.0 } else { 1.0 } * self.waits_for_ms);
        self.ms += step;
        let now = self.now();
        if let Some(untold) = &mut self.untold {
            untold.shows(if on { 2 } else { 1 }, self.ms);
            self.screen_ms = untold.interval_ms();
            self.worth.on_a_screen_nobody_knows = self.returns_less && self.screen_ms == 0.0;
        }
        if self.worth.wants_the_screen(now) {
            self.worth.screen = Some((now, self.screen_ms));
        }
        self.worth.update_waits.add(now, step - threads);
        let decided = self.worth.presents(now, Some(0.7 * threads));
        self.worth.timed(now, first, on.then_some(self.second_ms.unwrap_or(with - card_with)), None);
        self.images += if on { 2.0 } else { 1.0 };
        self.with_it_ms += if on { step } else { 0.0 };
        let comes = decided.map(|decided| decided.verdict == Verdict::Pays);
        self.changes.extend(comes.filter(|comes| *comes != on).map(|comes| (self.ms / 1e3, comes)));
        decided
    }

    pub(super) fn lives(&mut self, moment: Moment, seconds: f64) -> bool {
        let until = self.ms + 1e3 * seconds;
        while self.ms < until {
            self.image(moment);
        }
        self.worth.on()
    }

    pub(super) fn goes_through(&mut self, moments: &[Moment]) -> f64 {
        let (images, alone) = (self.images, moments.iter().map(|moment| 5e3 / moment.0).sum::<f64>());
        for moment in moments {
            self.lives(*moment, 5.0);
        }
        (self.images - images) / alone
    }

    pub(super) fn stays_in_a_menu(&mut self, seconds: f64) {
        self.worth.in_a_world = false;
        self.lives((5.0, 2.0, 7.0, 2.2, 3.0), seconds);
        self.worth.in_a_world = true;
    }
}

#[test]
fn on_six_cores_it_comes_after_five_seconds_of_waiting_and_stays_for_the_whole_drive() {
    let mut drive = Drive::with(12);
    let images = drive.goes_through(&ON_SIX_CORES);
    assert_eq!(drive.changes.len(), 1, "{:?}", drive.changes);
    assert!((6.0..6.6).contains(&drive.changes[0].0), "{:?}", drive.changes);
    assert!(images > 1.25, "{images}");
}

#[test]
fn where_the_card_is_busy_it_never_comes_at_the_game_s_own_size_nor_in_town_with_dlss() {
    let mut drive = Drive::with(32);
    drive.goes_through(&AT_ITS_OWN_SIZE);
    drive.goes_through(&AT_DLSS_QUALITY[..26]);
    assert_eq!((drive.changes.as_slice(), drive.worth.verdict), (&[][..], Verdict::CardShort));
}

#[test]
fn on_the_road_by_night_it_comes_where_the_update_holds_the_game_and_never_costs_images() {
    let mut drive = Drive::with(32);
    let by_night = &AT_DLSS_QUALITY[26..];
    let images = drive.goes_through(by_night);
    assert!((1..=4).contains(&drive.changes.len()), "{:?}", drive.changes);
    assert!(images > 0.995, "{images} {:?}", drive.changes);
}

#[test]
fn it_goes_once_it_has_given_no_more_images_for_ten_seconds() {
    let mut drive = Drive::with(32);
    assert!(drive.lives(BY_THE_PROCESSOR, 70.0), "{:?}", drive.changes);
    assert!(drive.lives(BY_THE_CARD, 9.0) && drive.lives(BY_THE_PROCESSOR, 20.0), "for nine seconds: {:?}", drive.changes);
    let since = drive.ms / 1e3;
    assert!(!drive.lives(BY_THE_CARD, 14.0), "{:?}", drive.changes);
    assert!((10.0..13.6).contains(&(drive.changes[1].0 - since)), "{since} {:?}", drive.changes);
    assert!(!drive.lives(BY_THE_CARD, 300.0) && drive.changes.len() == 2, "{:?}", drive.changes);
    assert!(drive.lives(BY_THE_PROCESSOR, 8.5), "{:?}", drive.changes);
}

#[test]
fn the_card_has_to_wait_for_five_seconds_in_a_row() {
    let mut drive = Drive::with(32);
    for _ in 0..40 {
        drive.lives(BY_THE_CARD, 4.0);
        drive.lives(BY_THE_PROCESSOR, 4.0);
    }
    drive.lives(BY_THE_CARD, 6.0);
    assert_eq!(drive.changes, []);
    let since = drive.ms / 1e3;
    assert!(drive.lives(BY_THE_PROCESSOR, 9.0));
    assert!((7.4..8.4).contains(&(drive.changes[0].0 - since)), "{since} {:?}", drive.changes);
}

#[test]
fn where_the_card_waits_and_it_gives_nothing_each_new_try_waits_twice_as_long() {
    let mut drive = Drive::with(32);
    drive.lives(FOR_NOTHING, 900.0);
    let apart: Vec<(bool, f64)> = drive.changes.windows(2).map(|two| (two[0].1, two[1].0 - two[0].0)).collect();
    let (ons, offs): (Vec<_>, Vec<_>) = apart.into_iter().partition(|(on, _)| *on);
    assert!(ons.iter().all(|(_, on)| (10.0..13.0).contains(on)), "{ons:?}");
    let least = [15.0, 30.0, 60.0, 120.0, 240.0];
    assert!(offs.len() >= least.len(), "{offs:?}");
    assert!(offs.iter().zip(least).all(|((_, off), least)| (least + 5.0..least + 6.5).contains(off)), "{offs:?}");
}

#[test]
fn a_menu_leaves_it_as_it_was() {
    let mut drive = Drive::with(12);
    assert!(drive.lives(BY_THE_PROCESSOR, 20.0));
    for seconds in [0.6, 5.0, 60.0] {
        drive.stays_in_a_menu(seconds);
        assert!(drive.lives(BY_THE_PROCESSOR, 0.2), "{seconds}: {:?}", drive.changes);
        assert!(drive.lives(BY_THE_PROCESSOR, 20.0), "{seconds}: {:?}", drive.changes);
    }
    let mut busy = Drive::with(32);
    assert!(!busy.lives(BY_THE_CARD, 20.0));
    for seconds in [0.6, 5.0, 60.0] {
        busy.stays_in_a_menu(seconds);
        assert!(!busy.lives(BY_THE_CARD, 20.0), "a menu's waits say nothing of the world: {:?}", busy.changes);
    }
    assert_eq!(busy.changes, []);
}

#[test]
fn a_screen_that_the_title_fills_is_no_waiting_and_what_comes_after_it_counts_anew() {
    let mut drive = Drive::with(32);
    assert!(!drive.lives((6.9, 4.0, 9.0, 4.4, 4.0), 60.0));
    assert_eq!(drive.worth.verdict, Verdict::ScreenFed);
    let since = drive.ms / 1e3;
    assert!(drive.lives(BY_THE_PROCESSOR, 9.0), "{:?}", drive.changes);
    assert!((5.0..8.6).contains(&(drive.changes[0].0 - since)), "{since} {:?}", drive.changes);
}

#[test]
fn it_does_not_come_for_steps_that_would_be_too_long() {
    let mut drive = Drive::with(32);
    assert!(!drive.lives((38.0, 29.0, 58.0, 31.0, 30.0), 60.0), "{:?}", drive.changes);
    assert!(drive.lives((38.0, 24.0, 47.0, 26.0, 36.0), 9.0), "{:?}", drive.changes);
}

#[test]
fn another_setting_is_looked_at_six_seconds_later_whatever_came_before() {
    let mut drive = Drive::with(32);
    let sizes = [([2560, 1440], 1, false), ([1712, 960], 1, false)];
    let is_set_to = |drive: &mut Drive, at: usize| {
        let now = drive.now();
        drive.worth.is_set_to(now, sizes[at]);
    };
    is_set_to(&mut drive, 0);
    drive.lives(FOR_NOTHING, 200.0);
    assert!(drive.worth.in_vain > 1, "{:?}", drive.changes);
    is_set_to(&mut drive, 1);
    let since = drive.ms / 1e3;
    assert!(drive.lives(BY_THE_PROCESSOR, 7.0), "{:?}", drive.changes);
    assert!((6.0..6.7).contains(&(drive.changes.last().unwrap().0 - since)), "{since} {:?}", drive.changes);
}

#[test]
fn what_is_said_of_it_says_how_long_the_card_waits() {
    let said = |moment: Moment| {
        let mut drive = Drive::with(32);
        loop {
            assert!(drive.ms < 10e3);
            if let Some(decided) = drive.image(moment) {
                return (drive.ms / 1e3, decided.verdict, decided.waits.unwrap());
            }
        }
    };
    let (at, verdict, waits) = said(BY_THE_CARD);
    assert!((1.0..1.4).contains(&at) && (0.0..0.05).contains(&waits), "{at} {waits}");
    assert_eq!(verdict, Verdict::CardShort);
    let (at, verdict, waits) = said(BY_THE_PROCESSOR);
    assert!((6.0..6.6).contains(&at) && (0.18..0.24).contains(&waits), "{at} {waits}");
    assert_eq!(verdict, Verdict::Pays);
}

#[test]
fn it_is_judged_by_the_waits_of_the_card_only_where_a_percentage_asks_for_it() {
    for unsaid in [None, Some(""), Some("later"), Some("0"), Some("250")] {
        assert_eq!(judged_by(unsaid), By::Loss, "{unsaid:?}");
    }
    let words = [("1", By::Weight), ("on", By::Weight), (" 9 ", By::Room(0.09)), ("13", By::Room(ROOM)), ("20", By::Room(0.2))];
    for (said, by) in words {
        assert_eq!(judged_by(Some(said)), by, "{said}");
    }
    assert_eq!([By::Weight, By::Loss, By::Room(ROOM)].map(By::room), [None, None, Some(ROOM)]);
}

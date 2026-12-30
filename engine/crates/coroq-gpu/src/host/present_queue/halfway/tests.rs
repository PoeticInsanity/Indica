// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

struct Played {
    pace: Pace,
    started: Instant,
    at_ms: f64,
}

impl Played {
    fn new() -> Played {
        Played { pace: Pace::new(), started: Instant::now(), at_ms: 0.0 }
    }

    fn at(&self, ms: f64) -> Instant {
        self.started + Duration::from_secs_f64((self.at_ms + ms) / 1e3)
    }

    fn step(&mut self, lasts_ms: f64, middle_ms: Option<f64>) -> Option<f64> {
        let whole = self.at(0.0);
        self.pace.whole(whole, whole);
        let until = middle_ms.and_then(|ms| self.pace.middle(self.at(ms), None));
        self.at_ms += lasts_ms;
        until.map(|until| (until - whole).as_secs_f64() * 1e3)
    }

    fn steps(&mut self, count: usize, lasts_ms: f64, middle_ms: Option<f64>) -> Vec<Option<f64>> {
        (0..count).map(|_| self.step(lasts_ms, middle_ms)).collect()
    }
}

fn near(found: Option<f64>, expected: f64) {
    assert!(found.is_some_and(|found| (found - expected).abs() < 0.01), "{found:?} instead of {expected}");
}

#[test]
fn it_is_shown_half_a_step_after_the_whole_image_once_the_step_is_known() {
    let mut played = Played::new();
    let shown = played.steps(12, 27.0, Some(12.6));
    assert_eq!(shown[..KNOWN_FROM], [None; KNOWN_FROM], "shown as soon as it is drawn");
    shown[KNOWN_FROM..].iter().for_each(|&shown| near(shown, 13.5));
    let told = played.pace.told;
    assert_eq!((told.whole, told.middle, told.steps, told.late), (12, 12, 11, 0));
    assert_eq!(told.held as usize, 12 - KNOWN_FROM);
}

#[test]
fn one_drawn_after_the_middle_of_its_step_is_shown_at_once() {
    let mut played = Played::new();
    played.steps(8, 27.0, Some(12.6));
    assert_eq!(played.step(27.0, Some(13.6)), None);
    assert_eq!(played.pace.told.late, 1);
    near(played.step(27.0, Some(12.6)), 13.5);
}

#[test]
fn a_long_step_does_not_change_the_pace_and_a_new_one_is_followed() {
    let mut played = Played::new();
    played.steps(10, 27.0, Some(12.6));
    played.step(70.0, Some(12.6));
    near(played.step(27.0, Some(12.6)), 13.5);
    played.steps(KEPT, 22.0, Some(10.0));
    near(played.step(22.0, Some(10.0)), 11.0);
}

#[test]
fn the_card_has_room_for_the_next_image_once_the_one_in_the_middle_is_drawn() {
    let mut played = Played::new();
    let room = |played: &Played| played.pace.card_has_room_at().map(|at| (at - played.at(-27.0)).as_secs_f64() * 1e3);
    played.steps(10, 27.0, Some(12.6));
    assert_eq!(room(&played), None, "none is on its way");
    played.pace.one_is_on_its_way = true;
    near(room(&played), 27.0 + 12.6);
    played.pace.whole(played.at(1.0), played.at(1.0));
    near(room(&played), 28.0 + 12.6);
    played.pace.middle(played.at(13.0), None);
    assert_eq!(room(&played), None, "it is drawn");
}

#[test]
fn nobody_knows_when_the_card_has_room_before_a_few_were_drawn() {
    let mut played = Played::new();
    for middles in 0..KNOWN_FROM {
        played.pace.whole(played.at(0.0), played.at(0.0));
        played.pace.one_is_on_its_way = true;
        assert_eq!(played.pace.card_has_room_at(), None, "{middles}");
        played.pace.middle(played.at(12.6), None);
        played.at_ms += 27.0;
    }
    played.pace.whole(played.at(0.0), played.at(0.0));
    played.pace.one_is_on_its_way = true;
    assert!(played.pace.card_has_room_at().is_some());
}

#[test]
fn a_step_without_one_teaches_nothing() {
    let mut played = Played::new();
    played.steps(10, 27.0, Some(12.6));
    assert_eq!(played.steps(6, 14.5, None), [None; 6]);
    assert_eq!(played.pace.told.steps, 10);
    near(played.step(27.0, Some(12.6)), 13.5);
}

#[test]
fn after_a_second_without_one_the_step_is_learned_again() {
    let mut played = Played::new();
    played.steps(10, 27.0, Some(12.6));
    played.steps(80, 14.5, None);
    assert_eq!(played.steps(KNOWN_FROM, 40.0, Some(18.0)), [None; KNOWN_FROM]);
    near(played.step(40.0, Some(18.0)), 20.0);
}

#[test]
fn a_step_told_in_advance_is_the_pace_from_the_first_image() {
    let mut played = Played::new();
    played.steps(10, 27.0, Some(12.6));
    played.at_ms += 60e3;
    played.pace.expects(Duration::from_millis(33), played.at(-66.0));
    played.steps(3, 33.0, Some(9.0)).into_iter().for_each(|shown| near(shown, 16.5));
    assert_eq!(played.pace.told.steps, 9 + 2, "a minute without one is no step");
    played.steps(KEPT, 22.0, Some(8.0));
    near(played.step(22.0, Some(8.0)), 11.0);
}

#[test]
fn none_is_held_longer_than_the_most() {
    let mut played = Played::new();
    played.steps(10, 60.0, Some(2.0));
    near(played.step(60.0, Some(2.0)), 2.0 + HELD_AT_MOST.as_secs_f64() * 1e3);
    assert!(HELD_AT_MOST < LET_GO_AFTER && LET_GO_AFTER < LET_GO_FOR_A_REFRESH_AFTER, "the title's thread lets go of none before its time");
}

#[test]
fn the_line_counts_both_images_and_tells_them_apart() {
    let mut played = Played::new();
    played.steps(38, 27.0, Some(12.6));
    let line = said(played.pace.told, Duration::from_secs(1));
    let begins = "76.0 images calculated and shown a second, 38.0 at the game's own steps and 38.0 between two of them; a step \
                  with one lasts 27.00 ms and shows it after 13.4";
    assert!(line.starts_with(begins), "{line}");
    assert!(line.contains("at 50 % of the step; 35 of 38 were held, 0.90 ms on average and 0.90 ms at most"), "{line}");
}

#[test]
fn an_image_windows_did_not_take_is_told_apart() {
    let mut played = Played::new();
    played.steps(38, 27.0, Some(12.6));
    played.pace.told.refused = 8;
    let line = said(played.pace.told, Duration::from_secs(1));
    assert!(line.starts_with("68.0 images calculated and shown a second, 38.0 at the game's own steps and 30.0 between two of them;"), "{line}");
    assert!(line.contains("35 of 38 were held") && line.ends_with(", 8 more were not taken by Windows and are not counted"), "{line}");
}

#[test]
fn an_image_the_gate_lost_is_counted_all_the_same_unless_windows_refused_it() {
    let row = |middle| Some(crate::diag::frame_file::shown_later(0, middle));
    drop(Row { row: row(false), asks: None });
    for taken in [true, false] {
        let [answer, asks] = Answer::two_ends();
        drop(Row { row: row(true), asks: Some(asks) });
        assert_eq!(answer.answered(taken).is_some(), taken);
    }
}

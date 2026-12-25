// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

struct Played {
    state: State,
    at: Instant,
    shown: Vec<Instant>,
    held: Vec<Duration>,
    picture: u32,
}

impl Played {
    fn new() -> Played {
        Played { state: State::new(), at: Instant::now(), shown: Vec::new(), held: Vec::new(), picture: 0 }
    }

    fn picture(&mut self, took_ms: f64, turn: Option<Turn>, on: bool, busy_share: f64) -> Duration {
        self.at += Duration::from_secs_f64(took_ms / 1e3);
        let gated = turn.is_some_and(|turn| on && !self.state.cycle.hold(turn).is_zero());
        let busy_s = busy_share * self.state.cycle.picture_s();
        let shown = self.state.drawn(self.at, Seen { turn, on, gated }, Some(busy_s)).unwrap_or(self.at);
        self.shown.push(shown);
        self.held.push(shown - self.at);
        shown - self.at
    }

    fn cycles(&mut self, took_ms: &[f64], cycles: usize) {
        let of = took_ms.len() as u32;
        for _ in 0..cycles * took_ms.len() {
            let place = self.picture % of;
            let sway = [0.0, 0.3, -0.2, 0.1, -0.3, 0.2, 0.0][self.picture as usize % 7];
            self.picture(took_ms[place as usize] + sway, Turn::new(place, of), true, 0.97);
            self.picture += 1;
        }
    }

    fn last_holds_ms(&self, of: usize) -> Vec<f64> {
        let cycles: Vec<_> = self.held.rchunks(of).take(14).collect();
        let held_ms = |place: usize| cycles.iter().map(|cycle| 1e3 * cycle[place].as_secs_f64()).sum::<f64>();
        (0..of).map(|place| held_ms(place) / cycles.len() as f64).collect()
    }

    fn last_apart_ms(&self, of: usize) -> Vec<f64> {
        let shown = &self.shown[self.shown.len() - 14 * of - 1..];
        let apart: Vec<f64> = shown.windows(2).map(|two| 1e3 * (two[1] - two[0]).as_secs_f64()).collect();
        (0..of).map(|place| apart.iter().skip(place).step_by(of).sum::<f64>() / 14.0).collect()
    }
}

fn near(found: &[f64], expected: &[f64], by: f64) {
    let far = found.iter().zip(expected).any(|(found, expected)| (found - expected).abs() > by);
    assert!(!far && found.len() == expected.len(), "{found:.3?} for {expected:.3?}");
}

#[test]
fn the_picture_that_is_done_early_waits_half_of_what_it_saved() {
    let mut played = Played::new();
    played.cycles(&[16.6, 15.4], 60);
    near(&played.last_holds_ms(2), &[0.0, 0.6], 0.08);
    near(&played.last_apart_ms(2), &[16.0, 16.0], 0.12);
}

#[test]
fn of_three_pictures_each_is_brought_back_on_the_same_line() {
    for (took_ms, holds_ms) in [([11.2, 10.0, 10.0], [0.0, 0.4, 0.8]), ([20.0, 20.0, 18.8], [0.4, 0.0, 0.8])] {
        let mut played = Played::new();
        played.cycles(&took_ms, 60);
        near(&played.last_holds_ms(3), &holds_ms, 0.1);
        let even = took_ms.iter().sum::<f64>() / 3.0;
        near(&played.last_apart_ms(3), &[even; 3], 0.15);
    }
}

#[test]
fn nothing_is_held_more_than_a_millisecond_nor_for_less_than_a_tenth() {
    let mut played = Played::new();
    played.cycles(&[19.0, 13.0], 60);
    near(&played.last_holds_ms(2), &[0.0, 1.0], 0.001);
    assert_eq!(played.held.iter().max(), Some(&MOST));
    let mut played = Played::new();
    played.cycles(&[16.05, 15.95], 60);
    assert!(played.held.iter().all(Duration::is_zero));
}

#[test]
fn a_picture_late_for_another_reason_is_not_held_nor_the_turn_after_it() {
    let mut played = Played::new();
    played.cycles(&[16.6, 15.4], 60);
    let place = |played: &Played| Turn::new(played.picture % 2, 2);
    for (took_ms, held) in [(16.6, false), (31.0, false), (16.6, false), (15.4, false), (16.6, false), (15.4, true)] {
        let turn = place(&played);
        let hold = played.picture(took_ms, turn, true, 0.97);
        assert_eq!(!hold.is_zero(), held, "{took_ms}");
        played.picture += 1;
    }
    let left = played.picture(15.4, None, true, 0.97);
    assert!(left.is_zero(), "no turn for this picture");
    played.picture = 0;
    let mut first = Vec::new();
    for took_ms in [16.6, 15.4, 16.6, 15.4] {
        let turn = place(&played);
        first.push(!played.picture(took_ms, turn, true, 0.97).is_zero());
        played.picture += 1;
    }
    assert_eq!(first, [false, false, false, true], "a whole turn first");
}

#[test]
fn nothing_is_held_when_the_card_is_not_the_limit_or_the_switch_is_off() {
    let ready = || {
        let mut played = Played::new();
        played.cycles(&[16.6, 15.4], 60);
        played.picture(16.6, Turn::new(0, 2), true, 0.97);
        played
    };
    assert!(!ready().picture(15.4, Turn::new(1, 2), true, 0.9).is_zero());
    assert!(ready().picture(15.4, Turn::new(1, 2), true, 0.8).is_zero());
    assert!(ready().picture(15.4, Turn::new(1, 2), false, 0.97).is_zero());
    let mut played = ready();
    played.at += Duration::from_secs_f64(15.4e-3);
    let seen = Seen { turn: Turn::new(1, 2), on: true, gated: true };
    assert_eq!(played.state.drawn(played.at, seen, None), None, "nothing known of the card");
}

#[test]
fn a_new_turn_is_learned_from_the_start_and_a_new_pace_is_followed() {
    let mut played = Played::new();
    played.cycles(&[16.6, 15.4], 60);
    let held = played.held.len();
    played.picture = 0;
    played.cycles(&[11.0, 9.8, 9.8], 6);
    assert!(played.held[held..].iter().all(Duration::is_zero), "eight pictures of each place first");
    played.cycles(&[11.0, 9.8, 9.8], 60);
    near(&played.last_holds_ms(3), &[0.0, 0.4, 0.8], 0.1);
    played.cycles(&[16.0, 13.6, 13.6], 60);
    near(&played.last_holds_ms(3), &[0.0, 0.8, 1.0], 0.1);
}

#[test]
fn the_line_tells_the_two_sides_apart() {
    let mut played = Played::new();
    played.cycles(&[16.6, 15.4], 60);
    let [off, on] = &played.state.sides;
    assert_eq!((off.pictures, on.pictures, on.of), (0, 120, 2));
    assert!((40..=60).contains(&on.held) && on.in_turn > 100, "{} {}", on.held, on.in_turn);
    let told = |apart: &Apart| apart.told().split(" / ").map(|ms| ms.parse::<f64>().expect("a time")).collect::<Vec<_>>();
    near(&told(&on.apart[0]), &[16.6, 15.4], 0.1);
    near(&told(&on.apart[1]), &[16.0, 16.0], 0.15);
}

#[test]
fn only_one_turns_it_on() {
    assert_eq!([None, Some("0"), Some(""), Some("yes")].map(asked_by), [false; 4]);
    assert!(asked_by(Some(" 1 ")));
}

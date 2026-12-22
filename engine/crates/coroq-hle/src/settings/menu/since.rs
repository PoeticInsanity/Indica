// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::model::Item;

const EVERY: Duration = Duration::from_millis(100);
const BEFORE: Duration = Duration::from_secs(2);
const BEFORE_LEAST: Duration = Duration::from_millis(700);
const SETTLE: Duration = Duration::from_secs(1);
const AFTER: Duration = Duration::from_secs(3);
const STILL: Duration = Duration::from_millis(400);
const NOTHING: f32 = 0.02;
const AT_LIMIT: f32 = 0.03;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Count {
    pub at: Instant,
    pub pictures: [u64; 2],
    pub by_displayed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rates {
    rendered: f32,
    shown: f32,
}

impl Rates {
    fn between(one: &Count, other: &Count) -> Option<Rates> {
        let seconds = other.at.checked_duration_since(one.at)?.as_secs_f32();
        let [rendered, displayed] = [0, 1].map(|k| other.pictures[k].saturating_sub(one.pictures[k]) as f32 / seconds.max(1e-3));
        (rendered > 0.).then_some(Rates { rendered, shown: if other.by_displayed { displayed } else { rendered } })
    }

    fn held(self, limit: f32) -> bool {
        [self.rendered, self.shown].into_iter().any(|rate| (rate / limit - 1.).abs() < AT_LIMIT)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Change {
    on: Option<Item>,
    before: Rates,
    in_force: Option<Instant>,
    from: Option<Count>,
    after: Option<Rates>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Since {
    Measuring,
    Rates(u32, u32),
    Held(u32),
    Nothing,
}

#[derive(Default)]
pub(super) struct Watch {
    past: VecDeque<Count>,
    change: Option<Change>,
}

impl Watch {
    pub fn changed(&mut self, on: Option<Item>, now: Count) {
        let measured = |change: &Change| change.on != on || change.after.is_some();
        let before = match self.change.take() {
            Some(change) if !measured(&change) => Some(change.before),
            _ => self.past.front().filter(|first| now.at.duration_since(first.at) >= BEFORE_LEAST).and_then(|first| Rates::between(first, &now)),
        };
        self.change = before.map(|before| Change { on, before, in_force: None, from: None, after: None });
    }

    pub fn look(&mut self, now: Count, applied: bool) {
        let fresh = self.past.back().is_none_or(|last| last.pictures[0] != now.pictures[0]);
        let still = !fresh && self.past.back().is_some_and(|last| now.at.duration_since(last.at) > STILL);
        if fresh && self.past.back().is_none_or(|last| now.at.duration_since(last.at) >= EVERY) {
            self.past.push_back(now);
        }
        while self.past.front().is_some_and(|first| now.at.duration_since(first.at) > BEFORE) {
            self.past.pop_front();
        }
        let Some(change) = self.change.as_mut().filter(|change| change.after.is_none()) else { return };
        if !applied || still && change.from.is_none() {
            change.in_force = None;
            return;
        }
        let since = *change.in_force.get_or_insert(now.at);
        if now.at.duration_since(since) < SETTLE {
            return;
        }
        let from = *change.from.get_or_insert(now);
        if now.at.duration_since(from.at) >= AFTER {
            change.after = Rates::between(&from, &now);
        }
    }

    pub fn on(&self, focus: Option<Item>, limit: Option<f32>) -> Option<Since> {
        let change = self.change.as_ref().filter(|change| change.on == focus)?;
        let Some(after) = change.after else { return Some(Since::Measuring) };
        let before = change.before;
        Some(if (after.shown / before.shown - 1.).abs() >= NOTHING {
            Since::Rates(before.shown.round() as u32, after.shown.round() as u32)
        } else {
            match limit.filter(|&limit| before.held(limit) && after.held(limit)) {
                Some(limit) => Since::Held(limit.round() as u32),
                None => Since::Nothing,
            }
        })
    }

    pub fn forget(&mut self) {
        *self = Watch::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Game {
        start: Instant,
        ms: u64,
        pictures: [f64; 2],
    }

    impl Game {
        fn new() -> Game {
            Game { start: Instant::now(), ms: 0, pictures: [0.; 2] }
        }

        fn count(&self) -> Count {
            let pictures = self.pictures.map(|n| n as u64);
            Count { at: self.start + Duration::from_millis(self.ms), pictures, by_displayed: pictures[1] > pictures[0] }
        }

        fn play(&mut self, watch: &mut Watch, seconds: f64, [rendered, displayed]: [f64; 2], applied: bool) {
            for _ in 0..(seconds * 100.) as u32 {
                self.ms += 10;
                self.pictures[0] += rendered / 100.;
                self.pictures[1] += displayed / 100.;
                watch.look(self.count(), applied);
            }
        }
    }

    const ROW: Option<Item> = Some(Item::Sharpening);

    #[test]
    fn a_change_shows_the_rate_before_and_after() {
        let (mut game, mut watch) = (Game::new(), Watch::default());
        game.play(&mut watch, 4., [71., 71.], true);
        watch.changed(ROW, game.count());
        assert_eq!(watch.on(ROW, None), Some(Since::Measuring));
        assert_eq!(watch.on(Some(Item::Vrr), None), None);
        game.play(&mut watch, 0.9, [30., 30.], true);
        game.play(&mut watch, 3.3, [84., 84.], true);
        assert_eq!(watch.on(ROW, None), Some(Since::Rates(71, 84)));
        watch.forget();
        assert_eq!(watch.on(ROW, None), None);
    }

    #[test]
    fn a_change_the_picture_stops_for_is_measured_after_the_pause() {
        let (mut game, mut watch) = (Game::new(), Watch::default());
        game.play(&mut watch, 3., [60., 60.], true);
        watch.changed(ROW, game.count());
        game.play(&mut watch, 0.5, [60., 60.], false);
        game.play(&mut watch, 4., [0., 0.], true);
        assert_eq!(watch.on(ROW, None), Some(Since::Measuring));
        game.play(&mut watch, 5., [90., 90.], true);
        assert_eq!(watch.on(ROW, None), Some(Since::Rates(60, 90)));
    }

    #[test]
    fn a_limit_reached_before_and_after_is_named() {
        let (mut game, mut watch) = (Game::new(), Watch::default());
        game.play(&mut watch, 3., [60., 60.], true);
        watch.changed(ROW, game.count());
        game.play(&mut watch, 5., [60., 60.], true);
        assert_eq!(watch.on(ROW, Some(60.)), Some(Since::Held(60)));
        assert_eq!(watch.on(ROW, Some(120.)), Some(Since::Nothing));
        assert_eq!(watch.on(ROW, None), Some(Since::Nothing));
    }

    #[test]
    fn generated_pictures_count_once_generation_runs() {
        let (mut game, mut watch) = (Game::new(), Watch::default());
        game.play(&mut watch, 3., [60., 60.], true);
        watch.changed(ROW, game.count());
        game.play(&mut watch, 5., [55., 110.], true);
        assert_eq!(watch.on(ROW, Some(60.)), Some(Since::Rates(60, 110)));
    }

    #[test]
    fn steps_taken_quickly_count_as_one_change() {
        let (mut game, mut watch) = (Game::new(), Watch::default());
        game.play(&mut watch, 3., [50., 50.], true);
        watch.changed(ROW, game.count());
        game.play(&mut watch, 0.5, [60., 60.], true);
        watch.changed(ROW, game.count());
        game.play(&mut watch, 5., [70., 70.], true);
        assert_eq!(watch.on(ROW, None), Some(Since::Rates(50, 70)));
        watch.changed(ROW, game.count());
        game.play(&mut watch, 5., [80., 80.], true);
        assert_eq!(watch.on(ROW, None), Some(Since::Rates(70, 80)));
    }

    #[test]
    fn nothing_is_said_without_a_rate_to_compare() {
        let (game, mut watch) = (Game::new(), Watch::default());
        watch.changed(ROW, game.count());
        assert_eq!(watch.on(ROW, None), None);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;

use super::super::{refresh_ns, synced_without_room};
use super::{Counted, ScreenClock};

const A_SECOND: i64 = 10_000_000;
const A_MS: f64 = 10_000.0;
const TEN_MINUTES: f64 = 600.0 * A_SECOND as f64;
const WAITING: usize = 2;

pub(in crate::host::present) struct Untold {
    hz: f64,
    clock: ScreenClock,
    images: u32,
}

impl Untold {
    pub(in crate::host::present) fn of(hz: f64) -> Untold {
        Untold { hz, clock: ScreenClock::default(), images: 1 }
    }

    pub(in crate::host::present) fn that_moved(mut self) -> Untold {
        self.clock.moves = true;
        self
    }

    pub(in crate::host::present) fn shows(&mut self, images: u32, ms: f64) {
        self.images += images;
        let refreshes = (ms * self.hz / 1e3).floor();
        let at = (refreshes * A_SECOND as f64 / self.hz) as i64 + 1;
        let refreshes = refreshes as u32;
        self.clock.sees(Some(Counted { images: self.images, shown_at: refreshes, refreshes, at }), A_SECOND);
    }

    pub(in crate::host::present) fn interval_ms(&self) -> f64 {
        self.clock.seen.and_then(refresh_ns).map_or(0.0, |ns| ns as f64 / 1e6)
    }
}

#[derive(Clone, Copy, Debug)]
enum Screen {
    Fixed(f64),
    Follows { most: f64, least: f64 },
}

#[derive(Clone, Copy, Debug)]
enum Scenes {
    Same,
    NowAndThenHeavier,
}

struct Title {
    screen: Screen,
    clock: ScreenClock,
    dice: u64,
    now: f64,
    shown: VecDeque<(u32, u32, f64)>,
    last: (u32, u32, f64),
    changes: Vec<(f64, bool)>,
    on: bool,
}

impl Title {
    fn on_a(screen: Screen) -> Title {
        Title {
            screen,
            clock: ScreenClock::default(),
            dice: 7,
            now: 0.0,
            shown: VecDeque::new(),
            last: (1, 1, 0.0),
            changes: Vec::new(),
            on: true,
        }
    }

    fn more_or_less(&mut self) -> f64 {
        self.dice = self.dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        0.94 + 0.12 * (self.dice >> 40) as f64 / (1u64 << 24) as f64
    }

    fn gives(&mut self, ready: f64) {
        let (image, refresh, at) = self.last;
        let (refresh, at) = match self.screen {
            Screen::Fixed(hz) => {
                let period = A_SECOND as f64 / hz;
                let next = ((ready / period).ceil() as u32).max(refresh + 1);
                (next, f64::from(next) * period)
            }
            Screen::Follows { most, least } => {
                let (shortest, longest) = (A_SECOND as f64 / most, A_SECOND as f64 / least);
                let again = ((ready - at) / longest).floor().max(0.0);
                (refresh + 1 + again as u32, ready.max(at + shortest))
            }
        };
        self.last = (image + 1, refresh, at);
        self.shown.push_back(self.last);
        if self.shown.len() > WAITING {
            self.now = self.now.max(self.shown[self.shown.len() - 1 - WAITING].2);
        }
        self.looks();
    }

    fn looks(&mut self) {
        while self.shown.len() > 1 && self.shown[1].2 <= self.now {
            self.shown.pop_front();
        }
        let Some(&(images, shown_at, at)) = self.shown.front().filter(|shown| shown.2 <= self.now) else { return };
        let (refreshes, at) = match self.screen {
            Screen::Fixed(hz) => {
                let period = A_SECOND as f64 / hz;
                let now = (self.now / period).floor().max(f64::from(shown_at));
                (now as u32, now * period)
            }
            Screen::Follows { .. } => (shown_at, at),
        };
        self.clock.sees(Some(Counted { images, shown_at, refreshes, at: at as i64 + 1 }), A_SECOND);
        let on = !synced_without_room(true, None, self.clock.keeps(), true);
        if on != self.on {
            self.on = on;
            self.changes.push((self.now / A_SECOND as f64, on));
        }
    }

    fn plays(mut self, (alone, with): (f64, f64), scenes: Scenes) -> Title {
        while self.now < TEN_MINUTES {
            let heavier = matches!(scenes, Scenes::NowAndThenHeavier) && (self.now / (10.0 * A_SECOND as f64)) as u64 % 2 == 1;
            let step = if self.on { with } else { alone } * A_MS * self.more_or_less() * if heavier { 1.5 } else { 1.0 };
            let (began, images) = (self.now, if self.on { 2 } else { 1 });
            for image in 1..=images {
                self.now = self.now.max(began + step * f64::from(image) / f64::from(images));
                self.gives(self.now);
            }
        }
        self
    }

    fn sees(&self, hz: f64) -> bool {
        self.clock.seen.is_some_and(|seen| (f64::from(seen.num) / f64::from(seen.den) / hz - 1.0).abs() < 0.01)
    }
}

const TITLES: [(f64, f64); 7] = [(6.0, 9.0), (11.0, 19.0), (17.0, 31.0), (19.9, 45.0), (22.0, 36.0), (30.0, 47.0), (41.0, 60.0)];

fn for_each(mut look: impl FnMut((f64, f64), Scenes)) {
    for title in TITLES {
        for scenes in [Scenes::Same, Scenes::NowAndThenHeavier] {
            look(title, scenes);
        }
    }
}

#[test]
fn on_a_screen_that_keeps_a_rate_nobody_told_it_goes_once_at_most_and_only_where_it_is_too_slow() {
    let mut gone = 0;
    for hz in [48.0, 50.0, 59.94, 60.0, 72.0, 100.0, 144.0] {
        for_each(|title, scenes| {
            let played = Title::on_a(Screen::Fixed(hz)).plays(title, scenes);
            let most = usize::from(hz < 57.0);
            assert!(played.changes.len() <= most, "{hz} Hz, {title:?} ms, {scenes:?}: {:?}", played.changes);
            assert!(played.sees(hz), "{hz} Hz, {title:?} ms, {scenes:?}: {:?}", played.clock.seen);
            gone += played.changes.len();
        });
    }
    assert!(gone > 10, "it is proven too slow for most titles: {gone}");
}

#[test]
fn on_a_screen_that_follows_the_title_it_is_back_for_good_once_taken_away() {
    for (most, least) in [(144.0, 48.0), (75.0, 40.0), (60.0, 40.0)] {
        for_each(|title, scenes| {
            let played = Title::on_a(Screen::Follows { most, least }).plays(title, scenes);
            assert!(played.changes.len() <= 2 && played.on, "{least} to {most} Hz, {title:?} ms, {scenes:?}: {:?}", played.changes);
            assert!(played.clock.seen.is_none() || played.sees(most), "{least} to {most} Hz, {title:?} ms: {:?}", played.clock.seen);
        });
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::AtomicI32;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::{DXGI_FRAME_STATISTICS, IDXGISwapChain3};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::*;
use crate::presentation::reflex::screen_sync;

const KEPT: usize = 64;
const KNOWN_FROM: usize = 12;
const LASTS: Duration = Duration::from_secs(2);
const LAST_SEEN: Duration = Duration::from_millis(300);
const OFF_AT_MOST_S: f64 = 3e-4;
const ON_THE_GRID: f64 = 0.9;
const AS_THE_SCREEN_SAYS: f64 = 0.02;
const COMPOSED: i32 = 0;
const UNKNOWN: i32 = -1;

static SEEN: Mutex<Seen> = Mutex::new(Seen::NEW);
static NOW: Mutex<Option<Refreshes>> = Mutex::new(None);
static SHOWN_HOW: AtomicI32 = AtomicI32::new(UNKNOWN);
static WHY_NOT: Mutex<&str> = Mutex::new("none was shown yet");

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::host) struct Refreshes {
    one: Instant,
    every_s: f64,
}

struct Seen {
    all: VecDeque<Instant>,
}

impl Refreshes {
    pub(in crate::host) fn every(self) -> Duration {
        Duration::from_secs_f64(self.every_s)
    }

    fn at_or_after(self, at: Instant, kept: impl FnOnce(f64) -> f64) -> Instant {
        let since = at.saturating_duration_since(self.one).as_secs_f64();
        self.one + Duration::from_secs_f64(kept(since / self.every_s).max(0.0) * self.every_s)
    }

    pub(in crate::host) fn first_from(self, at: Instant) -> Instant {
        self.at_or_after(at, f64::ceil)
    }

    pub(in crate::host) fn nearest(self, at: Instant) -> Instant {
        self.at_or_after(at, f64::round)
    }

    #[cfg(test)]
    pub(in crate::host) fn for_test(one: Instant, every: Duration) -> Refreshes {
        Refreshes { one, every_s: every.as_secs_f64() }
    }
}

impl Seen {
    const NEW: Seen = Seen { all: VecDeque::new() };

    fn sees(&mut self, at: Instant) {
        if self.all.back().is_some_and(|last| *last >= at) {
            return;
        }
        if self.all.len() == KEPT {
            self.all.pop_front();
        }
        self.all.push_back(at);
    }

    fn refreshes(&mut self, now: Instant, screen: Duration) -> Option<Refreshes> {
        while self.all.front().is_some_and(|at| now.saturating_duration_since(*at) > LASTS) {
            self.all.pop_front();
        }
        let (one, last) = (*self.all.front()?, *self.all.back()?);
        if self.all.len() < KNOWN_FROM || now.saturating_duration_since(last) > LAST_SEEN {
            return None;
        }
        let screen_s = screen.as_secs_f64();
        let mut nth = 0.0;
        let mut before = one;
        let places: Vec<(f64, f64)> = self
            .all
            .iter()
            .map(|at| {
                nth += ((*at - before).as_secs_f64() / screen_s).round();
                before = *at;
                (nth, (*at - one).as_secs_f64())
            })
            .collect();
        let many = places.len() as f64;
        let mean = |of: fn(&(f64, f64)) -> f64| places.iter().map(of).sum::<f64>() / many;
        let (n, s) = (mean(|place| place.0), mean(|place| place.1));
        let along: f64 = places.iter().map(|place| (place.0 - n) * (place.1 - s)).sum();
        let every_s = along / places.iter().map(|place| (place.0 - n).powi(2)).sum::<f64>();
        if !every_s.is_finite() || (every_s / screen_s - 1.0).abs() > AS_THE_SCREEN_SAYS {
            return None;
        }
        let from_s = s - n * every_s;
        let on_it = places.iter().filter(|(nth, at)| (at - from_s - nth * every_s).abs() <= OFF_AT_MOST_S).count();
        let one = if from_s >= 0.0 { one + Duration::from_secs_f64(from_s) } else { one - Duration::from_secs_f64(-from_s) };
        (on_it as f64 >= ON_THE_GRID * many).then_some(Refreshes { one, every_s })
    }
}

fn counted_at(counter: i64) -> Option<Instant> {
    let (mut now, mut a_second) = (0i64, 0i64);
    unsafe {
        QueryPerformanceCounter(&mut now);
        QueryPerformanceFrequency(&mut a_second);
    }
    let since = Duration::try_from_secs_f64((now - counter) as f64 / a_second as f64).ok()?;
    Instant::now().checked_sub(since)
}

fn last_of(swap_chain: &IDXGISwapChain3) -> Option<Instant> {
    let mut told = DXGI_FRAME_STATISTICS::default();
    unsafe { swap_chain.GetFrameStatistics(&mut told) }.ok()?;
    (told.SyncQPCTime > 0).then(|| counted_at(told.SyncQPCTime)).flatten()
}

pub(in crate::host) fn shown_how(mode: i32) {
    SHOWN_HOW.store(mode, Ordering::Relaxed);
}

pub(in crate::host) fn why_not() -> &'static str {
    *WHY_NOT.lock().unwrap_or_else(|e| e.into_inner())
}

fn stands_aside(leaves_otherwise: Option<&'static str>, how: i32, [elsewhere, follows]: [bool; 2]) -> Option<&'static str> {
    let others = [
        (how == COMPOSED, "the desktop composes the window"),
        (how < COMPOSED, "nothing says yet how the window is shown"),
        (elsewhere, "the screen hangs on another card"),
        (follows, "the screen follows the game"),
    ];
    leaves_otherwise.or_else(|| others.into_iter().find(|(aside, _)| *aside).map(|(_, why)| why))
}

pub(in crate::host) fn presented(swap_chain: &IDXGISwapChain3, leaves_otherwise: Option<&'static str>) {
    let screen = [screen_elsewhere(), screen_sync::follows_the_game()];
    let aside = stands_aside(leaves_otherwise, SHOWN_HOW.load(Ordering::Relaxed), screen);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let refreshes = if aside.is_none() {
        last_of(swap_chain).into_iter().for_each(|at| seen.sees(at));
        crate::host::present::screen_interval().and_then(|screen| seen.refreshes(Instant::now(), screen))
    } else {
        seen.all.clear();
        None
    };
    if refreshes.is_none() {
        *WHY_NOT.lock().unwrap_or_else(|e| e.into_inner()) = aside.unwrap_or("too few of them were seen lately, or not at an even pace");
    }
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = refreshes;
}

pub(in crate::host) fn now() -> Option<Refreshes> {
    *NOW.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Duration = Duration::from_nanos(6_944_444);

    fn seen(at_s: impl IntoIterator<Item = f64>) -> (Seen, Instant, Instant) {
        let (start, mut seen, mut last) = (Instant::now() + Duration::from_secs(1), Seen::NEW, 0.0);
        for at in at_s {
            seen.sees(start - Duration::from_secs(1) + Duration::from_secs_f64(1.0 + at));
            last = at;
        }
        (seen, start, start + Duration::from_secs_f64(last))
    }

    fn off_s(one: Instant, other: Instant) -> f64 {
        one.max(other).duration_since(one.min(other)).as_secs_f64()
    }

    #[test]
    fn the_refreshes_to_come_are_known_from_some_of_those_gone_by() {
        let every_s = 1.0 / 143.994;
        let steps = [2.0, 3.0, 5.0, 2.0, 4.0];
        let nth = |n: usize| (0..n).map(|n| steps[n % steps.len()]).sum::<f64>();
        let shaken = |n: usize| 1.5e-5 * ((n * 7 % 5) as f64 - 2.0);
        let (mut seen, start, last) = seen((0..60).map(|n| nth(n) * every_s + shaken(n)));
        let refreshes = seen.refreshes(last, SCREEN).expect("they are regular");
        assert!((refreshes.every_s - every_s).abs() < 1e-6, "{refreshes:?}");
        let whole = nth(59) as u32 + 7;
        let to_come = start + Duration::from_secs_f64(f64::from(whole) * every_s);
        for asked in [to_come - Duration::from_millis(5), to_come - Duration::from_micros(200)] {
            assert!(off_s(refreshes.first_from(asked), to_come) < 1e-4);
        }
        assert!(off_s(refreshes.nearest(to_come - Duration::from_millis(3)), to_come) < 1e-4);
        assert!(off_s(refreshes.nearest(to_come + Duration::from_millis(3)), to_come) < 1e-4);
    }

    #[test]
    fn a_screen_that_follows_the_game_or_goes_at_another_pace_is_not_foreseen() {
        let as_drawn = |n: usize| n as f64 * 0.0171 + 0.0021 * ((n * 7 % 5) as f64 - 2.0);
        let (mut follows, _, last) = seen((0..60).map(as_drawn));
        assert_eq!(follows.refreshes(last, SCREEN), None);
        let (mut slower, _, last) = seen((0..60).map(|n| f64::from(n) / 120.0));
        assert_eq!(slower.refreshes(last, SCREEN), None);
        assert!(slower.refreshes(last, Duration::from_nanos(8_333_333)).is_some());
    }

    #[test]
    fn a_screen_that_follows_the_game_is_foreseen_no_more_once_the_game_is_slower_than_it() {
        let as_fast = (0..KEPT as u32).map(|n| f64::from(n) * SCREEN.as_secs_f64());
        let from = KEPT as f64 * SCREEN.as_secs_f64();
        let as_drawn = (0..8u32).map(|n| from + f64::from(n) * 0.0171 + 0.0021 * (f64::from(n * 7 % 5) - 2.0));
        let (mut menu, _, last) = seen(as_fast.clone());
        assert!(menu.refreshes(last, SCREEN).is_some());
        let (mut game, _, last) = seen(as_fast.chain(as_drawn));
        assert_eq!(game.refreshes(last, SCREEN), None);
    }

    #[test]
    fn what_makes_it_stand_aside_is_told() {
        let [composed, overlay, straight] = [0, 1, 2];
        let none = [false; 2];
        assert_eq!([overlay, straight].map(|how| stands_aside(None, how, none)), [None; 2]);
        let why = [
            stands_aside(Some("vertical sync is on"), straight, none),
            stands_aside(None, composed, none),
            stands_aside(None, UNKNOWN, none),
            stands_aside(None, straight, [true, false]),
            stands_aside(None, straight, [false, true]),
        ];
        assert!(why.iter().all(Option::is_some) && (1..why.len()).all(|n| !why[..n].contains(&why[n])), "{why:?}");
    }

    #[test]
    fn what_was_seen_long_ago_or_too_few_times_says_nothing() {
        let grid = |many: u32| (0..many).map(|n| f64::from(n) / 72.0);
        let (mut few, _, last) = seen(grid(KNOWN_FROM as u32 - 1));
        assert_eq!(few.refreshes(last, SCREEN), None);
        let (mut enough, _, last) = seen(grid(60));
        assert!(enough.refreshes(last + Duration::from_millis(200), SCREEN).is_some());
        assert_eq!(enough.refreshes(last + Duration::from_millis(400), SCREEN), None);
        assert_eq!(enough.refreshes(last + Duration::from_secs(9), SCREEN), None);
        assert!(enough.all.is_empty());
    }

    #[test]
    fn a_refresh_missed_by_the_statistics_once_or_twice_changes_nothing() {
        let late = |n: u32| f64::from(2 * n) / 144.0 + if n % 20 == 7 { 0.0012 } else { 0.0 };
        let (mut seen, start, last) = seen((0..60).map(late));
        let refreshes = seen.refreshes(last, SCREEN).expect("nearly all are regular");
        let to_come = start + Duration::from_secs_f64(130.0 / 144.0);
        assert!(off_s(refreshes.first_from(to_come - Duration::from_millis(2)), to_come) < 3e-4);
    }
}

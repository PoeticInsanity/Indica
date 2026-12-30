// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dxgi::{DXGI_FRAME_STATISTICS, IDXGISwapChain3};

use super::vblanks::Refresh;
use crate::diag::frame_chain;
use crate::host::adapter::screen;
use crate::presentation::reflex::screen_sync;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_UNKNOWN_SCREEN";
const SEEN_SWITCH: &str = "COROQ_MIDDLE_IMAGE_SEEN_SCREEN";
const LOOKS: usize = 120;
const MOST_APART: u32 = 16;
const NEAR_ONE_IN: i64 = 100;
const ODD_ONE_IN: usize = 20;
const UNEVEN_ONE_IN: usize = 10;

fn goes_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn goes_on_one_not_known() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = goes_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "the image in the middle: Windows does not say the refresh rate of the screen each image waits for; {} ({SWITCH})",
            if on { "it goes on, unless the clock of the screen proves it too slow" } else { "it stays away" }
        );
        on
    })
}

fn goes_by_what_it_sees() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = goes_by(std::env::var(SEEN_SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "the image in the middle, on Auto, on a screen whose refresh rate Windows does not say: {} ({SEEN_SWITCH})",
            if on {
                "the title alone fills it once it gives an image at each refresh its clock counts"
            } else {
                "nothing says that the title alone fills it"
            }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counted {
    images: u32,
    shown_at: u32,
    refreshes: u32,
    at: i64,
}

#[derive(Clone, Copy)]
struct Look {
    period: i64,
    images: u32,
    held: u32,
}

#[derive(Default)]
struct ScreenClock {
    screen: Option<usize>,
    last: Option<Counted>,
    looks: VecDeque<Look>,
    told: Option<Refresh>,
    proven: Option<Refresh>,
    seen: Option<Refresh>,
    moves: bool,
}

impl ScreenClock {
    fn on(&mut self, screen: usize) {
        if self.screen != Some(screen) {
            *self = ScreenClock { screen: Some(screen), ..ScreenClock::default() };
        }
    }

    fn told(&mut self, screen: usize, refresh: Refresh) {
        *self = ScreenClock { screen: Some(screen), told: Some(refresh), ..ScreenClock::default() };
    }

    fn keeps(&self) -> Option<Refresh> {
        self.proven.or(self.told)
    }

    fn sees(&mut self, now: Option<Counted>, a_second: i64) {
        let Some(now) = now else {
            self.last = None;
            return;
        };
        let Some(before) = self.last else {
            self.last = Some(now);
            return;
        };
        let images = now.images.wrapping_sub(before.images);
        if images == 0 || now.refreshes == before.refreshes {
            return;
        }
        self.last = Some(now);
        let (apart, held) = (now.refreshes.wrapping_sub(before.refreshes), now.shown_at.wrapping_sub(before.shown_at));
        if [apart, held, images].iter().any(|count| !(1..=MOST_APART).contains(count)) || now.at <= before.at {
            return;
        }
        if self.looks.len() == LOOKS {
            self.looks.pop_front();
        }
        self.looks.push_back(Look { period: (now.at - before.at) / i64::from(apart), images, held });
        if self.looks.len() == LOOKS && !self.moves {
            self.judges(a_second);
        }
    }

    fn judges(&mut self, a_second: i64) {
        let mut looks: Vec<Look> = self.looks.iter().copied().collect();
        looks.sort_unstable_by_key(|look| look.period);
        let usual = looks[LOOKS / 2].period;
        let odd = looks.iter().filter(|look| (look.period - usual).abs() * NEAR_ONE_IN > usual).count();
        if odd * ODD_ONE_IN > LOOKS {
            (self.proven, self.seen, self.moves) = (None, None, true);
            return;
        }
        let refresh = u32::try_from(a_second).ok().zip(u32::try_from(usual).ok()).filter(|&(num, den)| num != 0 && den != 0);
        let refresh = refresh.map(|(num, den)| Refresh { num, den });
        self.seen = refresh;
        looks.sort_unstable_by(|a, b| (a.held * b.images).cmp(&(b.held * a.images)));
        let most = looks[LOOKS / 2];
        let uneven = looks.iter().filter(|look| look.held * most.images != most.held * look.images).count();
        if uneven * UNEVEN_ONE_IN >= LOOKS {
            self.proven = refresh.or(self.proven);
        }
    }
}

static CLOCK: Mutex<Option<ScreenClock>> = Mutex::new(None);
static SCREENS: AtomicU32 = AtomicU32::new(0);

pub(super) fn screens() -> u32 {
    SCREENS.load(Ordering::Relaxed)
}

fn clock() -> MutexGuard<'static, Option<ScreenClock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn screen_under(window: HWND) -> usize {
    screen::under(window).0 as usize
}

pub(super) fn known(window: HWND, refresh: Refresh) {
    let mut clock = clock();
    let clock = clock.get_or_insert_default();
    if clock.keeps() != Some(refresh) {
        clock.told(screen_under(window), refresh);
    }
}

pub(super) fn seen() -> Option<Refresh> {
    clock().as_ref()?.seen.filter(|_| goes_by_what_it_sees())
}

fn counted(chain: &IDXGISwapChain3) -> Option<Counted> {
    let mut told = DXGI_FRAME_STATISTICS::default();
    unsafe { chain.GetFrameStatistics(&mut told) }.ok()?;
    (told.PresentCount != 0 && told.SyncQPCTime > 0).then_some(Counted {
        images: told.PresentCount,
        shown_at: told.PresentRefreshCount,
        refreshes: told.SyncRefreshCount,
        at: told.SyncQPCTime,
    })
}

pub(super) fn proven(window: HWND, chain: &IDXGISwapChain3) -> Option<Refresh> {
    let mut clock = clock();
    let clock = clock.get_or_insert_default();
    let screen = screen_under(window);
    if clock.screen.is_some_and(|before| before != screen) {
        SCREENS.fetch_add(1, Ordering::Relaxed);
    }
    clock.on(screen);
    if screen_sync::follows_the_game() {
        (clock.last, clock.told, clock.proven, clock.seen) = (None, None, None, None);
        clock.looks.clear();
        return None;
    }
    let (before, moved) = (clock.proven, clock.moves);
    clock.sees(counted(chain), frame_chain::frequency());
    if let Some(refresh) = clock.proven.filter(|_| before.is_none()) {
        tracing::info!(
            hz = f64::from(refresh.num) / f64::from(refresh.den),
            "the screen, whose refresh rate Windows does not say, keeps this one whatever the pace of the images ({SWITCH})"
        );
    }
    if clock.moves && !moved {
        tracing::info!("the screen, whose refresh rate Windows does not say, does not keep one: its clock proves nothing any more ({SWITCH})");
    }
    clock.keeps()
}

#[cfg(test)]
pub(super) mod at_play;

#[cfg(test)]
mod tests {
    use super::*;

    const A_SECOND: i64 = 10_000_000;
    const FIFTY: i64 = 200_000;

    struct Played {
        clock: ScreenClock,
        now: Counted,
    }

    impl Played {
        fn new() -> Played {
            let mut clock = ScreenClock::default();
            let now = Counted { images: 3, shown_at: 7, refreshes: 7, at: 1_000 };
            clock.sees(Some(now), A_SECOND);
            Played { clock, now }
        }

        fn step(&mut self, images: u32, refreshes: u32, period: i64) -> Option<f64> {
            self.now.images += images;
            self.now.refreshes += refreshes;
            self.now.shown_at = self.now.refreshes;
            self.now.at += i64::from(refreshes) * period;
            self.clock.sees(Some(self.now), A_SECOND);
            self.clock.sees(Some(self.now), A_SECOND);
            self.hz()
        }

        fn hz(&self) -> Option<f64> {
            self.clock.keeps().map(|refresh| f64::from(refresh.num) / f64::from(refresh.den))
        }

        fn plays(&mut self, looks: usize, mut step: impl FnMut(usize) -> (u32, u32, i64)) -> Vec<Option<f64>> {
            (0..looks).map(|look| step(look)).map(|(images, refreshes, period)| self.step(images, refreshes, period)).collect()
        }
    }

    fn at_the_pace_of_the_game(look: usize) -> (u32, u32, i64) {
        (2, 2, FIFTY + (look % 9) as i64 * 3_000)
    }

    fn uneven(look: usize) -> (u32, u32, i64) {
        (2, 2 + u32::from(look % 4 == 0), FIFTY + (look % 5) as i64 * 100)
    }

    #[test]
    fn a_fixed_screen_is_proven_once_images_stay_longer_on_it_and_its_clock_does_not_move() {
        let mut played = Played::new();
        let said = played.plays(400, uneven);
        assert!(said[..LOOKS - 1].iter().all(Option::is_none), "nothing is told before it was seen long enough");
        assert!(said[LOOKS..].iter().all(|hz| hz.is_some_and(|hz| (49.0..51.0).contains(&hz))), "{:?}", played.hz());
    }

    #[test]
    fn a_screen_that_follows_the_images_never_proves_anything() {
        let mut played = Played::new();
        let one_each = |period: i64| (2, 2, period);
        assert!(played.plays(2_000, |_| one_each(FIFTY)).iter().all(Option::is_none), "held at one pace by a frame limit");
        let hitches = |look: usize| one_each(if look % 6 == 0 { 2 * FIFTY } else { FIFTY });
        assert!(played.plays(2_000, hitches).iter().all(Option::is_none), "with a longer image now and then");
        let mut played = Played::new();
        let shown_again = |look: usize| if look % 6 == 0 { (2, 4, 170_000) } else { one_each(FIFTY) };
        assert!(played.plays(2_000, shown_again).iter().all(Option::is_none), "with images the screen shows again by itself");
        let mut played = Played::new();
        assert!(played.plays(2_000, at_the_pace_of_the_game).iter().all(Option::is_none), "at the pace of the game");
        assert!(played.plays(2_000, uneven).iter().all(Option::is_none), "nor later, once it was seen to follow them");
    }

    #[test]
    fn a_limit_that_misses_its_turn_on_a_screen_that_follows_is_taken_back_for_good() {
        let mut played = Played::new();
        let missed = |look: usize| (1, 1 + u32::from(look % 6 == 0), 333_333);
        assert!(played.plays(2 * LOOKS, missed).last().unwrap().is_some_and(|hz| (29.0..31.0).contains(&hz)), "nothing tells it from a fixed screen");
        let said = played.plays(2_000, at_the_pace_of_the_game);
        let back = said.iter().position(Option::is_none).expect("taken back once the images go at their own pace");
        assert!(back < LOOKS && said[back..].iter().all(Option::is_none), "once, {back}");
        assert!(played.plays(2_000, missed).iter().all(Option::is_none), "and never proven again on this screen");
        played.clock.on(2);
        assert!(played.plays(2 * LOOKS, uneven).last().unwrap().is_some(), "another screen is judged for itself");
    }

    #[test]
    fn what_was_proven_or_told_of_a_screen_does_not_flicker() {
        let mut played = Played::new();
        played.clock.on(1);
        played.clock.sees(Some(played.now), A_SECOND);
        played.plays(LOOKS, uneven);
        assert!(played.hz().is_some());
        let after = played.plays(1_000, |_| (2, 2, FIFTY));
        assert!(after.iter().all(Option::is_some), "looks that say nothing take nothing back");
        played.clock.sees(None, A_SECOND);
        played.clock.on(1);
        assert!(played.hz().is_some(), "nor does a look Windows refuses");
        let seen = played.plays(1_000, |look| (2, 2 + u32::from(look % 4 == 0), 69_444));
        let back = seen.iter().position(Option::is_none).expect("the player gave it another rate");
        assert!(seen[back..].iter().all(Option::is_none), "it goes on from there, once");
        played.clock.on(2);
        assert_eq!(played.hz(), None, "another screen");
        played.clock.told(2, Refresh::hz(50));
        played.clock.on(2);
        assert_eq!(played.hz(), Some(50.0), "Windows said it, then stopped saying it");
        assert!(played.plays(1_000, at_the_pace_of_the_game).iter().all(|&hz| hz == Some(50.0)), "the clock takes back its own word only");
    }

    #[test]
    fn only_zero_keeps_it_away_from_a_screen_not_known() {
        assert_eq!([None, Some(""), Some("1"), Some("0"), Some(" 0 ")].map(goes_by), [true, true, true, false, false]);
    }
}

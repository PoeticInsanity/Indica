// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Pacer, clock_cap, held_by_us, lock_pacer};
use crate::diag::turns::Turns;
use crate::presentation::framegen::{automatic, dlssfg};
use crate::presentation::middle_image;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

pub fn forced() -> Option<bool> {
    static FORCED: LazyLock<Option<bool>> =
        LazyLock::new(|| forced_of(std::env::var("COROQ_FPS_CAP_DISPLAYED").ok().as_deref()));
    *FORCED
}

fn forced_of(value: Option<&str>) -> Option<bool> {
    value.map(|v| v.trim() != "0")
}

pub fn choice_offered() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        std::env::var("COROQ_FPS_CAP_CHOICE")
            .ok()
            .is_none_or(|v| v.trim() != "0")
    });
    *ON
}

static SETTING: AtomicBool = AtomicBool::new(true);

pub fn enabled() -> bool {
    enabled_with(forced(), choice_offered(), SETTING.load(Relaxed))
}

fn enabled_with(forced: Option<bool>, offered: bool, setting: bool) -> bool {
    forced.unwrap_or(!offered || setting)
}

pub fn setting() -> bool {
    SETTING.load(Relaxed)
}

pub fn set_setting(displayed: bool) {
    if SETTING.swap(displayed, Relaxed) == displayed {
        return;
    }
    tracing::info!(
        displayed,
        in_force = enabled(),
        "frame limit: the player's choice of the frames it counts"
    );
    super::reselect();
}

pub fn pictures_now() -> u32 {
    1 + added()
}

fn added() -> u32 {
    let generated = if automatic::holding() { 0 } else { dlssfg::pacing_extras() };
    added_by(generated, middle_image::shown())
}

fn added_by(generated: u32, middle: bool) -> u32 {
    if middle { 2 * generated + 1 } else { generated }
}

pub(super) fn generating() -> bool {
    !automatic::holding() && dlssfg::set_to_generate()
}

pub(super) fn adding() -> bool {
    generating() || middle_image::shown()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limit(u32);

impl Limit {
    fn fps(fps: u32) -> Limit {
        Limit(fps.saturating_mul(1000))
    }

    fn interval(self, added: u32) -> Duration {
        let pictures = 1 + u64::from(added);
        Duration::from_nanos((pictures * 1_000_000_000_000).div_ceil(u64::from(self.0.max(1))))
    }

    fn calculates(self, pictures: u32) -> bool {
        self.0 / pictures.max(1) >= LEAST_CALCULATED
    }

    pub(crate) fn a_second(self) -> f64 {
        f64::from(self.0) / 1e3
    }

    pub(crate) fn most_generated(self, ceiling: u32) -> u32 {
        (2..=ceiling).rev().find(|&generated| self.calculates(2 * (generated + 1))).unwrap_or(1)
    }

    pub(crate) fn step(self, measured: Duration) -> Duration {
        measured.max(self.interval(0))
    }

    pub(crate) fn refresh(self, hz: u32) -> u32 {
        hz.min(((self.0 + 500) / 1000).max(1))
    }
}

const UNDER_THE_SCREEN: &str = "COROQ_FG_SYNC_LIMIT";
const SCREEN_PER_MILLE: u128 = 998;
pub(super) const LEAST_CALCULATED: u32 = 28_500;
const SLOW_SCREEN: &str = "COROQ_MIDDLE_IMAGE_SLOW_SCREEN";
pub(super) const LEAST_ON_A_SLOW_SCREEN: u32 = 23_900;

fn least_by(value: Option<&str>) -> u32 {
    let slow = value.is_some_and(|v| matches!(v.trim(), "1" | "on" | "true"));
    if slow { LEAST_ON_A_SLOW_SCREEN } else { LEAST_CALCULATED }
}

fn least_with_the_middle() -> u32 {
    static LEAST: LazyLock<u32> = LazyLock::new(|| {
        let least = least_by(std::env::var(SLOW_SCREEN).ok().as_deref());
        if least != LEAST_CALCULATED {
            tracing::info!(
                "the image in the middle: with V-Sync, it goes with a screen of {} Hz or more, and the title may then calculate \
                 {:.1} images a second ({SLOW_SCREEN}=0: {} Hz or more)",
                refresh_for(2, least),
                f64::from(least) / 1e3,
                refresh_for(2, LEAST_CALCULATED)
            );
        }
        least
    });
    *LEAST
}

fn refresh_for(pictures: u32, least: u32) -> u32 {
    let millihertz = u128::from(pictures) * u128::from(least) * 1000;
    u32::try_from(millihertz.div_ceil(SCREEN_PER_MILLE * 1000)).unwrap_or(u32::MAX)
}

pub(crate) fn least_refresh(pictures: u32) -> u32 {
    refresh_for(pictures, least_with_the_middle())
}

fn holds((num, den): (u32, u32), pictures: u32, least: u32) -> bool {
    screen_limit(num, den, false).is_some_and(|limit| limit.0 / pictures.max(1) >= least)
}

pub(crate) fn screen_holds(refresh: (u32, u32), pictures: u32) -> bool {
    holds(refresh, pictures, least_with_the_middle())
}

fn too_slow_for(screen: Option<Limit>, pictures: u32, least: u32) -> bool {
    least != LEAST_CALCULATED && screen.is_some_and(|limit| limit.0 / pictures.max(1) < LEAST_CALCULATED)
}

pub(crate) fn on_a_slow_screen(pictures: u32) -> bool {
    too_slow_for(lock_pacer().screen, pictures, least_with_the_middle())
}

pub(super) fn keeps_under_the_screen() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var(UNDER_THE_SCREEN).ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "frame limit: while frames are generated and each picture waits for the screen, they are {} ({UNDER_THE_SCREEN})",
            if on {
                "held just under its refresh, so that none queues, unless the title went under 29 images a second"
            } else {
                "let queue in front of it"
            }
        );
        on
    });
    static TURNS: Turns = Turns::of(UNDER_THE_SCREEN);
    *ON && TURNS.on()
}

pub(super) fn let_through(refresh: Option<(u32, u32)>, follows: bool, most_pictures: Option<u32>) -> Option<Limit> {
    let screen = refresh.and_then(|(num, den)| screen_limit(num, den, follows));
    let asked = most_pictures.and_then(|fps| screen_limit(fps, 1, false));
    screen.into_iter().chain(asked).min_by_key(|limit| limit.0)
}

pub(super) fn screen_limit(num: u32, den: u32, follows: bool) -> Option<Limit> {
    if follows {
        return vrr_limit(num, den).map(Limit);
    }
    let millihertz = u128::from(num) * SCREEN_PER_MILLE / u128::from(den.max(1));
    u32::try_from(millihertz).ok().filter(|&m| m >= 20_000).map(Limit)
}

pub(crate) fn vrr_limit(num: u32, den: u32) -> Option<u32> {
    let (n, d) = (u128::from(num), u128::from(den));
    if d == 0 || n < 30 * d || n > 1000 * d {
        return None;
    }
    let millihertz = n * (3600 * d - n) * 1000 / (3600 * d * d);
    u32::try_from(millihertz).ok().filter(|&m| m >= 20_000)
}

pub(crate) fn displayed_cap() -> Option<Limit> {
    let c = lock_pacer();
    let screen = c.screen.filter(|_| c.synced.is_some());
    c.displayed.into_iter().chain(screen).min_by_key(|limit| limit.0)
}

pub(crate) fn cap_beside_the_middle() -> Option<Limit> {
    lock_pacer().cap_beside_the_middle()
}

pub(crate) fn limit_holds(pictures: u32) -> bool {
    lock_pacer().displayed.is_none_or(|limit| limit.calculates(pictures))
}

pub(crate) fn refresh_holds() -> bool {
    lock_pacer().held_under_the_refresh()
}

pub(crate) fn title_rate_allowed(generated: u32) -> Option<f64> {
    lock_pacer().allows(generated)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Asked {
    rate: Option<f64>,
    forced: bool,
    hold: bool,
}

fn counted(fps: f64, hold: bool) -> bool {
    matches!(fps, 30.0 | 60.0) || (fps == 40.0 && hold) || held_by_us(fps).is_some()
}

impl Pacer {
    pub(super) fn select_rate(
        &mut self,
        rate: Option<f64>,
        forced: bool,
        hold: bool,
        enabled: bool,
    ) {
        self.asked = Some(Asked { rate, forced, hold });
        let screen = self.vrr.filter(|_| !forced).map(Limit);
        let own = rate.filter(|&fps| !forced && counted(fps, hold)).map(|fps| Limit::fps(fps as u32));
        self.displayed = screen.into_iter().chain(own.filter(|_| enabled)).min_by_key(|limit| limit.0);
        self.drawn = own.filter(|_| screen.is_some() && !enabled).map_or(Duration::ZERO, |own| own.interval(0));
        if self.displayed.is_some() {
            self.refresh_generation();
        } else {
            self.change_cap(clock_cap(rate, forced, hold));
        }
    }

    pub(super) fn reselect(&mut self, enabled: bool) {
        if let Some(Asked { rate, forced, hold }) = self.asked {
            self.select_rate(rate, forced, hold, enabled);
        } else if self.vrr.is_some() {
            self.select_rate(None, false, super::hold_40(), enabled);
        }
    }

    pub(super) fn refresh_generation(&mut self) {
        if self.displayed.is_some() {
            self.series(added());
        }
        if self.screen.is_some() || self.synced.is_some() {
            let least = if middle_image::shown() { least_with_the_middle() } else { LEAST_CALCULATED };
            self.keep_under_it(if adding() { added() } else { 0 }, least);
        }
    }

    #[cfg(test)]
    pub(super) fn keep_under_the_screen(&mut self, generated: u32) {
        self.keep_under_it(generated, LEAST_CALCULATED);
    }

    pub(super) fn keep_under_it(&mut self, generated: u32, least: u32) {
        let kept = |limit: &Limit| generated > 0 && limit.0 / (generated + 1) >= least;
        let synced = self.screen.filter(kept).map(|limit| limit.interval(generated));
        if self.synced != synced {
            let before = self.paced();
            self.synced = synced;
            if self.paced() != before {
                self.rebase_ticks();
            }
        }
    }

    pub(super) fn cap_beside_the_middle(&self) -> Option<Limit> {
        self.displayed.into_iter().chain(self.screen).min_by_key(|limit| limit.0)
    }

    pub(super) fn allows(&self, generated: u32) -> Option<f64> {
        let of = |limit: Limit| limit.interval(generated);
        let shown = self.displayed.map_or_else(|| self.unsynced(), |limit| of(limit).max(self.drawn));
        let interval = shown.max(self.screen.map_or(Duration::ZERO, of));
        (!interval.is_zero()).then(|| 1.0 / interval.as_secs_f64())
    }

    pub(super) fn held_under_the_refresh(&self) -> bool {
        self.vrr.is_some() && self.displayed == self.vrr.map(Limit) && self.paced() > self.drawn
    }

    pub(super) fn series(&mut self, added: u32) {
        if let Some(limit) = self.displayed {
            self.change_cap(Some(limit.interval(added).max(self.drawn)));
        }
    }

    pub(super) fn change_cap(&mut self, cap: Option<Duration>) {
        if self.cap != cap {
            self.cap = cap;
            self.rebase_ticks();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variable_refresh_limit_sits_under_the_refresh() {
        assert_eq!(vrr_limit(144, 1), Some(138_240));
        assert_eq!(vrr_limit(60, 1), Some(59_000));
        assert_eq!(vrr_limit(240, 1), Some(224_000));
        assert_eq!(vrr_limit(60_000, 1001).map(|m| m / 1000), Some(58));
        assert_eq!(vrr_limit(144, 0), None);
        assert_eq!(vrr_limit(10, 1), None);
    }

    #[test]
    fn a_limit_in_millihertz_paces_the_pictures_it_counts() {
        assert_eq!(Limit::fps(60).interval(0), Duration::from_nanos(16_666_667));
        assert_eq!(Limit::fps(60).interval(1), Duration::from_nanos(33_333_334));
        assert_eq!(Limit(138_240).refresh(144), 138);
        assert_eq!(Limit::fps(60).refresh(144), 60);
        assert_eq!(screen_limit(144, 1, false).map(|limit| limit.refresh(144)), Some(144));
    }

    #[test]
    fn a_synced_screen_holds_two_images_a_step_from_sixty_a_second() {
        let holds = |pictures: u32| [(144, 1), (60, 1), (60_000, 1001), (50, 1), (48, 1), (0, 1), (60, 0)].map(|hz| screen_holds(hz, pictures));
        assert_eq!(holds(2), [true, true, true, false, false, false, true]);
        assert_eq!(holds(4), [true, false, false, false, false, false, false], "each of the two with one generated before it");
        assert_eq!([120, 115, 114, 240, 165].map(|hz| screen_holds((hz, 1), 4)), [true, true, false, true, true]);
        assert_eq!([144, 240].map(|hz| screen_holds((hz, 1), 8)), [false, true], "with three generated before each");
        assert_eq!([240, 343, 360].map(|hz| screen_holds((hz, 1), 12)), [false, true, true], "with five generated before each");
    }

    #[test]
    fn beside_the_image_in_the_middle_a_limit_leaves_dynamic_what_keeps_the_title_smooth() {
        let limits = [224_000, 138_240, 120_000, 60_000, 351_000].map(Limit);
        assert_eq!(limits.map(|limit| limit.most_generated(5)), [2, 1, 1, 1, 5], "3x at 224, 2x at 138, 120 and 60, 6x at 351");
        assert_eq!([0, 1, 2, 3].map(|ceiling| limits[4].most_generated(ceiling)), [1, 1, 2, 3], "never more than the card makes");
        for Limit(shown) in limits.into_iter().filter(|limit| limit.0 > 114_000) {
            let title = Limit(shown).0 / (2 * (Limit(shown).most_generated(5) + 1));
            assert!(title >= LEAST_CALCULATED, "{title} images a second, in thousandths, under a limit of {shown}");
        }
    }

    #[test]
    fn a_slower_screen_is_let_in_only_when_asked_for() {
        assert_eq!([None, Some(""), Some("0"), Some("no")].map(least_by), [LEAST_CALCULATED; 4]);
        assert_eq!(["1", " on ", "true"].map(|word| least_by(Some(word))), [LEAST_ON_A_SLOW_SCREEN; 3]);
        let slow = |hz: (u32, u32), pictures: u32| holds(hz, pictures, LEAST_ON_A_SLOW_SCREEN);
        assert_eq!([(50, 1), (48, 1), (48_000, 1001)].map(|hz| slow(hz, 2)), [true; 3]);
        assert_eq!([47, 30, 24].map(|hz| slow((hz, 1), 2)), [false; 3]);
        assert_eq!([100, 96, 95, 60].map(|hz| slow((hz, 1), 4)), [true, true, false, false], "each with one generated before it");
        let decided_there = |hz: u32, least: u32| too_slow_for(screen_limit(hz, 1, false), 2, least);
        assert_eq!([48, 50, 57, 58, 144].map(|hz| decided_there(hz, LEAST_ON_A_SLOW_SCREEN)), [true, true, true, false, false]);
        assert!(!decided_there(50, LEAST_CALCULATED) && !too_slow_for(None, 2, LEAST_ON_A_SLOW_SCREEN));
    }

    #[test]
    fn the_least_refresh_told_is_the_first_one_that_holds_them() {
        for least in [LEAST_CALCULATED, LEAST_ON_A_SLOW_SCREEN] {
            for pictures in [2, 4, 6, 8] {
                let told = refresh_for(pictures, least);
                assert!(holds((told, 1), pictures, least) && !holds((told - 1, 1), pictures, least), "{told} Hz for {pictures}");
            }
        }
        assert_eq!([2, 4, 6, 8].map(|pictures| refresh_for(pictures, LEAST_CALCULATED)), [58, 115, 172, 229]);
        assert_eq!([2, 4, 6, 8].map(|pictures| refresh_for(pictures, LEAST_ON_A_SLOW_SCREEN)), [48, 96, 144, 192]);
    }

    #[test]
    fn the_image_in_the_middle_brings_as_many_generated_pictures_as_the_titles() {
        let added = |middle: bool| [0, 1, 2, 3].map(|generated| added_by(generated, middle));
        assert_eq!((added(false), added(true)), ([0, 1, 2, 3], [1, 3, 5, 7]));
    }

    #[test]
    fn the_limit_of_a_synced_screen_sits_a_hair_under_its_refresh() {
        assert_eq!(screen_limit(144, 1, false), Some(Limit(143_712)));
        assert_eq!(screen_limit(60, 1, false), Some(Limit(59_880)));
        assert_eq!(screen_limit(60_000, 1001, false), Some(Limit(59_820)));
        assert_eq!([false, true].map(|follows| screen_limit(10, 1, follows)), [None; 2]);
        assert_eq!(screen_limit(144, 1, true), Some(Limit(138_240)));
        let twice = screen_limit(60, 1, false).map(|limit| limit.interval(1));
        assert_eq!(twice, Some(Duration::from_nanos(33_400_134)));
    }

    #[test]
    fn the_lower_of_the_screen_and_the_driver_s_own_limit_is_kept() {
        assert_eq!(let_through(None, false, None), None);
        assert_eq!(let_through(None, false, Some(138)), Some(Limit(137_724)));
        assert_eq!(let_through(Some((144, 1)), true, None), Some(Limit(138_240)));
        assert_eq!(let_through(Some((144, 1)), true, Some(120)), Some(Limit(119_760)));
        assert_eq!(let_through(Some((60, 1)), false, Some(138)), Some(Limit(59_880)));
    }
}

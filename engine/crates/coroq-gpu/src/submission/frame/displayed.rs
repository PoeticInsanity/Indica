// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Pacer, clock_cap, held_by_us, lock_pacer};
use crate::diag::turns::Turns;
use crate::presentation::framegen::{automatic, dlssfg};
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
    if automatic::holding() {
        1
    } else {
        1 + dlssfg::pacing_extras()
    }
}

pub(super) fn generating() -> bool {
    !automatic::holding() && dlssfg::set_to_generate()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limit(u32);

impl Limit {
    fn fps(fps: u32) -> Limit {
        Limit(fps.saturating_mul(1000))
    }

    fn interval(self, generated: u32, suspended: bool) -> Duration {
        let pictures = if suspended {
            1
        } else {
            1 + u64::from(generated)
        };
        Duration::from_nanos((pictures * 1_000_000_000_000).div_ceil(u64::from(self.0.max(1))))
    }

    pub(crate) fn step(self, measured: Duration) -> Duration {
        measured.max(self.interval(0, false))
    }

    pub(crate) fn refresh(self, hz: u32) -> u32 {
        hz.min(((self.0 + 500) / 1000).max(1))
    }
}

const UNDER_THE_SCREEN: &str = "COROQ_FG_SYNC_LIMIT";
const SCREEN_PER_MILLE: u128 = 998;
const LEAST_CALCULATED: u32 = 28_500;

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
        self.displayed = match (self.vrr, rate) {
            (Some(millihertz), _) if !forced => Some(Limit(millihertz)),
            (_, Some(fps)) if enabled && !forced && counted(fps, hold) => Some(Limit::fps(fps as u32)),
            _ => None,
        };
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
            self.series(dlssfg::pacing_extras(), automatic::holding());
        }
        if self.screen.is_some() || self.synced.is_some() {
            self.keep_under_the_screen(if generating() { dlssfg::pacing_extras() } else { 0 });
        }
    }

    pub(super) fn keep_under_the_screen(&mut self, generated: u32) {
        let kept = |limit: &Limit| generated > 0 && limit.0 / (generated + 1) >= LEAST_CALCULATED;
        let synced = self.screen.filter(kept).map(|limit| limit.interval(generated, false));
        if self.synced != synced {
            let before = self.paced();
            self.synced = synced;
            if self.paced() != before {
                self.rebase_ticks();
            }
        }
    }

    pub(super) fn allows(&self, generated: u32) -> Option<f64> {
        let of = |limit: Limit| limit.interval(generated, false);
        let interval = self.displayed.map_or_else(|| self.paced(), of).max(self.screen.map_or(Duration::ZERO, of));
        (!interval.is_zero()).then(|| 1.0 / interval.as_secs_f64())
    }

    fn series(&mut self, generated: u32, suspended: bool) {
        if let Some(limit) = self.displayed {
            self.change_cap(Some(limit.interval(generated, suspended)));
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
        assert_eq!(Limit::fps(60).interval(0, false), Duration::from_nanos(16_666_667));
        assert_eq!(Limit::fps(60).interval(1, false), Duration::from_nanos(33_333_334));
        assert_eq!(Limit::fps(60).interval(1, true), Duration::from_nanos(16_666_667));
        assert_eq!(Limit(138_240).refresh(144), 138);
        assert_eq!(Limit::fps(60).refresh(144), 60);
        assert_eq!(screen_limit(144, 1, false).map(|limit| limit.refresh(144)), Some(144));
    }

    #[test]
    fn the_limit_of_a_synced_screen_sits_a_hair_under_its_refresh() {
        assert_eq!(screen_limit(144, 1, false), Some(Limit(143_712)));
        assert_eq!(screen_limit(60, 1, false), Some(Limit(59_880)));
        assert_eq!(screen_limit(60_000, 1001, false), Some(Limit(59_820)));
        assert_eq!([false, true].map(|follows| screen_limit(10, 1, follows)), [None; 2]);
        assert_eq!(screen_limit(144, 1, true), Some(Limit(138_240)));
        let twice = screen_limit(60, 1, false).map(|limit| limit.interval(1, false));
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

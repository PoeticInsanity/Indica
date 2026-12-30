// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

pub const SWITCH: &str = "COROQ_COLOR_FILTER";
pub const PERCENTS: [u32; 5] = [0, 25, 50, 75, 100];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Refused,
    Interface,
}

impl Held {
    pub const fn word(self) -> &'static str {
        match self {
            Held::Refused => "refused",
            Held::Interface => "interface",
        }
    }

    const fn said(self) -> &'static str {
        match self {
            Held::Refused => "not applied: its pipeline was refused, the picture stays as the title draws it",
            Held::Interface => {
                "not applied: another maker's frame generation shows the images and the title draws its interface into the \
                 picture"
            }
        }
    }
}

static CHOSEN: AtomicU32 = AtomicU32::new(0);
static HELD: AtomicU8 = AtomicU8::new(0);

pub fn set(percent: u32) {
    CHOSEN.store(percent, Ordering::Relaxed);
}

fn of_text(value: &str) -> Option<u32> {
    value.trim().parse().ok().filter(|percent| PERCENTS.contains(percent))
}

pub fn forced() -> Option<u32> {
    static FORCED: OnceLock<Option<u32>> = OnceLock::new();
    *FORCED.get_or_init(|| {
        let value = std::env::var(SWITCH).ok().filter(|v| !v.trim().is_empty())?;
        let percent = of_text(&value);
        if percent.is_none() {
            tracing::warn!(value = %value, "color filter: {SWITCH} takes 0, 25, 50, 75 or 100; the settings' choice is used");
        }
        percent
    })
}

pub fn percent() -> u32 {
    forced().unwrap_or_else(|| CHOSEN.load(Ordering::Relaxed)).min(100)
}

pub(crate) fn strength() -> Option<f32> {
    let percent = percent();
    (percent != 0).then_some(percent as f32 / 100.0)
}

pub fn held() -> Option<Held> {
    match HELD.load(Ordering::Relaxed) {
        1 if percent() != 0 => Some(Held::Refused),
        2 if percent() != 0 => Some(Held::Interface),
        _ => None,
    }
}

pub fn shown() -> u32 {
    if held() == Some(Held::Refused) { 0 } else { percent() }
}

pub(crate) fn hold(why: Option<Held>) {
    let now = match why {
        None => 0,
        Some(Held::Refused) => 1,
        Some(Held::Interface) => 2,
    };
    if HELD.swap(now, Ordering::Relaxed) != now {
        tracing::info!(percent = percent(), "color filter: {}", why.map_or("applied again", Held::said));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_takes_the_settings_own_values_only() {
        for percent in PERCENTS {
            assert_eq!(of_text(&format!(" {percent} ")), Some(percent));
        }
        for other in ["", "on", "10", "-25", "101", "50%"] {
            assert_eq!(of_text(other), None, "{other}");
        }
    }

    #[test]
    fn nothing_holds_a_filter_that_is_off() {
        set(0);
        assert_eq!(strength(), None);
        for why in [None, Some(Held::Refused), Some(Held::Interface)] {
            hold(why);
            assert_eq!(held(), None);
            set(50);
            assert_eq!((held(), strength()), (why, Some(0.5)));
            assert_eq!(shown(), if why == Some(Held::Refused) { 0 } else { 50 });
            set(0);
        }
        hold(None);
    }
}

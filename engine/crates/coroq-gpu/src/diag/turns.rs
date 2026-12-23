// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

pub struct Turns {
    switch: &'static str,
    seconds: OnceLock<i64>,
    said: AtomicU8,
}

impl Turns {
    pub const fn of(switch: &'static str) -> Turns {
        Turns { switch, seconds: OnceLock::new(), said: AtomicU8::new(0) }
    }

    pub fn on(&self) -> bool {
        let asked = || seconds_for(self.switch, &std::env::var("COROQ_TURNS").unwrap_or_default());
        let seconds = *self.seconds.get_or_init(asked);
        if seconds == 0 {
            return true;
        }
        let on = on_at(crate::overlay::bench::flight_second(), seconds);
        let now = 1 + u8::from(on);
        if self.said.load(Relaxed) != now && self.said.swap(now, Relaxed) != now {
            tracing::info!(
                "turns: {} is {} ({seconds} s on, {seconds} s off, from the start of each measured flight: COROQ_TURNS)",
                self.switch,
                if on { "on" } else { "off" }
            );
        }
        on
    }
}

fn seconds_for(switch: &str, asked: &str) -> i64 {
    asked
        .split(',')
        .filter_map(|one| one.trim().split_once(':'))
        .find(|(of, _)| *of == switch)
        .and_then(|(_, seconds)| seconds.trim().parse::<i64>().ok())
        .map_or(0, |seconds| seconds.clamp(0, 600))
}

fn on_at(second: Option<i64>, seconds: i64) -> bool {
    second.is_none_or(|second| second / seconds % 2 == 0)
}

#[cfg(test)]
mod tests {
    use super::{on_at, seconds_for};

    #[test]
    fn a_switch_takes_turns_only_where_it_is_named() {
        let asked = "COROQ_ONE:7, COROQ_TWO:20,COROQ_THREE,COROQ_FOUR:long";
        let switches = ["COROQ_ONE", "COROQ_TWO", "COROQ_THREE", "COROQ_FOUR", "COROQ_FIVE"];
        assert_eq!(switches.map(|switch| seconds_for(switch, asked)), [7, 20, 0, 0, 0]);
        assert_eq!(seconds_for("COROQ_ONE", ""), 0);
    }

    #[test]
    fn turns_begin_with_the_flight_and_its_pictures_are_taken_with_the_switch_on() {
        assert!(on_at(None, 7) && on_at(Some(0), 7) && on_at(Some(6), 7));
        assert!(!on_at(Some(7), 7) && !on_at(Some(13), 7) && on_at(Some(14), 7));
        let pictures = [60, 171].into_iter().flat_map(|flight| [flight / 4, flight * 3 / 4]);
        assert!(pictures.into_iter().all(|second| on_at(Some(second), 7)));
    }
}

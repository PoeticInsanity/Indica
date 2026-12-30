// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub(super) const SOON: Duration = Duration::from_secs(3);

fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_STREAMLINE_STEADY").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation through Streamline: once it goes off twice in a row less than {} s after it came on, for a \
             present it cannot generate toward, it {} (COROQ_STREAMLINE_STEADY)",
            SOON.as_secs(),
            if on { "stays off as long before it comes back" } else { "comes back two presents later" }
        );
        on
    })
}

#[derive(Default)]
pub(super) struct Steady {
    on_since: Option<Instant>,
    off_until: Option<Instant>,
    short: u32,
    pub(super) times: u64,
}

impl Steady {
    pub(super) const fn new() -> Steady {
        Steady { on_since: None, off_until: None, short: 0, times: 0 }
    }

    pub(super) fn on(&mut self, now: Instant) {
        self.on_since.get_or_insert(now);
        self.off_until = None;
    }

    pub(super) fn off(&mut self) {
        self.on_since = None;
    }

    pub(super) fn missed(&mut self, now: Instant) {
        self.missed_when(now, wanted());
    }

    fn missed_when(&mut self, now: Instant, wanted: bool) {
        let Some(since) = self.on_since.take() else { return };
        self.short = if now.saturating_duration_since(since) < SOON { self.short + 1 } else { 0 };
        if self.short > 1 && wanted {
            self.off_until = Some(now + SOON);
            self.times += 1;
        }
    }

    pub(super) fn holds(&mut self, now: Instant) -> bool {
        let holds = self.off_until.is_some_and(|until| now < until);
        if !holds {
            self.off_until = None;
        }
        holds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn switches(wanted: bool) -> u32 {
        let start = Instant::now();
        let (mut steady, mut on, mut switches) = (Steady::new(), false, 0);
        for n in 0..240u32 {
            let now = start + Duration::from_millis(47) * n;
            if n % 8 == 7 {
                if on {
                    steady.missed_when(now, wanted);
                    on = false;
                    switches += 1;
                }
            } else if !on && !steady.holds(now) {
                steady.on(now);
                on = true;
                switches += 1;
            }
        }
        switches
    }

    #[test]
    fn what_misses_a_present_in_eight_does_not_switch_it_off_and_on_each_time() {
        assert_eq!(switches(false), 60);
        assert!(switches(true) <= 10, "{} switches in 11 seconds", switches(true));
    }

    #[test]
    fn a_present_missed_once_in_a_while_brings_it_back_at_once() {
        let start = Instant::now();
        let mut steady = Steady::new();
        steady.on(start);
        steady.missed_when(start + SOON, true);
        assert!(!steady.holds(start + SOON));
        steady.on(start + SOON);
        steady.off();
        steady.missed_when(start + SOON, true);
        assert!(!steady.holds(start + SOON), "a pause for a menu holds nothing back");
        steady.on(start + SOON);
        steady.missed_when(start + SOON, true);
        assert!(!steady.holds(start + SOON), "one short stay alone holds nothing back");
        assert_eq!(steady.times, 0);
    }

    #[test]
    fn what_brings_it_back_during_the_wait_ends_the_wait() {
        let start = Instant::now();
        let mut steady = Steady::new();
        for _ in 0..2 {
            steady.on(start);
            steady.missed_when(start, true);
        }
        assert!(steady.holds(start));
        steady.on(start);
        assert!(!steady.holds(start), "back with the focus, it goes off again at the next present");
    }
}

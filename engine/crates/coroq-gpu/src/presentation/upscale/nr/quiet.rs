// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::maker;
use super::pressure::on_unless_off;

const BEGINS_AFTER: Duration = Duration::from_secs(1);
const LOOKS_EVERY: Duration = Duration::from_millis(250);
const AGAIN_AFTER: Duration = Duration::from_secs(60);

pub(super) fn used() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_off(std::env::var("COROQ_DLSS_NR_AHEAD").ok().as_deref()) && maker::apart();
        tracing::info!(
            on,
            "DLSS 5 neural rendering: {} (COROQ_DLSS_NR_AHEAD: on unless 0; needs its thread)",
            if on {
                "where memory is calm its model is loaded in the loading or the menu before the world, not in it"
            } else {
                "its model is loaded at the first picture of the world"
            }
        );
        on
    })
}

#[derive(Debug, Default)]
pub(super) struct Quiet {
    since: Option<Instant>,
    looked: Option<Instant>,
    not_before: Option<Instant>,
    failed: bool,
}

impl Quiet {
    pub(super) fn ends(&mut self) {
        *self = Quiet { failed: self.failed, ..Quiet::default() };
    }

    pub(super) fn lasts(&self) -> bool {
        self.looked.is_some()
    }

    pub(super) fn looks(&mut self, now: Instant) -> bool {
        let since = *self.since.get_or_insert(now);
        let due = now.duration_since(since) >= BEGINS_AFTER
            && self.looked.is_none_or(|looked| now.duration_since(looked) >= LOOKS_EVERY);
        if due {
            self.looked = Some(now);
        }
        due
    }

    pub(super) fn gave_way(&mut self, now: Instant) {
        self.not_before = Some(now + AGAIN_AFTER);
    }

    pub(super) fn failed(&mut self) {
        self.failed = true;
    }

    pub(super) fn may_load(&self, now: Instant) -> bool {
        !self.failed && self.not_before.is_none_or(|at| now >= at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loading_or_a_menu_is_looked_at_a_few_times_a_second_once_it_lasts() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut quiet = Quiet::default();
        let looks = |quiet: &mut Quiet, from: u64, to: u64| (from..to).filter(|&ms| quiet.looks(at(ms))).count();
        assert_eq!(looks(&mut quiet, 0, 1000), 0, "a thousand presents in the first second");
        assert!(!quiet.lasts());
        assert_eq!(looks(&mut quiet, 1000, 3000), 8);
        assert!(quiet.lasts());
        quiet.ends();
        assert!(!quiet.lasts());
        for ms in (3000..9000).step_by(500) {
            assert!(!quiet.looks(at(ms)), "a present without guides now and then in play is no menu");
            quiet.ends();
        }
    }

    #[test]
    fn what_gave_way_is_not_loaded_again_before_a_minute_or_the_next_picture_of_the_world() {
        let start = Instant::now();
        let mut quiet = Quiet::default();
        assert!(quiet.may_load(start));
        quiet.gave_way(start);
        assert!(!quiet.may_load(start + AGAIN_AFTER - Duration::from_millis(1)));
        assert!(quiet.may_load(start + AGAIN_AFTER));
        quiet.ends();
        assert!(quiet.may_load(start));
        quiet.failed();
        quiet.ends();
        assert!(!quiet.may_load(start + 2 * AGAIN_AFTER), "a loading that failed ahead is the last one ahead");
    }
}

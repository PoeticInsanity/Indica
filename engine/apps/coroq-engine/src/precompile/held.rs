// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{self, Write};
use std::time::{Duration, Instant};

use coroq_base::logging::PRECOMPILE;
use coroq_hle::modules::graphics::d3d12x::offline::AtWork;

use super::quiet;

const SAID_AFTER: Duration = Duration::from_secs(20);
const TAKEN_BACK_AFTER: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
pub(super) struct Held {
    said: bool,
    other_since: Option<Instant>,
}

impl Held {
    pub(super) fn look(&mut self, at_work: Option<AtWork>) -> io::Result<()> {
        let at_work = at_work.filter(|_| !quiet::is_on());
        if !self.turns(at_work.map(|w| w.held_by_memory()), Instant::now()) {
            return Ok(());
        }
        match at_work.filter(|_| self.said) {
            Some(w) => tracing::info!(
                target: PRECOMPILE,
                "precompile: the memory holds the preparation back: {} threads may work, {} MB are free; more would work \
                 if other programs gave memory back (precompile-held 1)",
                w.allowed,
                w.free_mb
            ),
            None => tracing::info!(
                target: PRECOMPILE,
                "precompile: the memory no longer holds the preparation back (precompile-held 0)"
            ),
        }
        let mut out = io::stdout().lock();
        writeln!(out, "{}", line(self.said))?;
        out.flush()
    }

    pub(super) fn over(&mut self) -> io::Result<()> {
        self.look(None)
    }

    fn turns(&mut self, held: Option<bool>, now: Instant) -> bool {
        let is = held.unwrap_or(false);
        if is == self.said {
            self.other_since = None;
            return false;
        }
        let since = *self.other_since.get_or_insert(now);
        let after = if is { SAID_AFTER } else { TAKEN_BACK_AFTER };
        if held.is_some() && now.saturating_duration_since(since) < after {
            return false;
        }
        (self.said, self.other_since) = (is, None);
        true
    }
}

fn line(held: bool) -> &'static str {
    if held { "precompile-held 1" } else { "precompile-held 0" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(looks: &[(u64, Option<bool>)]) -> Vec<(u64, bool)> {
        let (from, mut held) = (Instant::now(), Held::default());
        looks
            .iter()
            .filter_map(|&(second, is)| held.turns(is, from + Duration::from_secs(second)).then_some((second, held.said)))
            .collect()
    }

    #[test]
    fn it_is_said_after_twenty_seconds_in_a_row_and_taken_back_after_ten() {
        let held = |from: u64, to: u64, is: bool| (from..to).map(move |s| (s, Some(is)));
        let all: Vec<_> = held(0, 15, true).chain(held(15, 16, false)).chain(held(16, 50, true)).collect();
        assert_eq!(said(&all), [(36, true)]);
        let after = held(50, 55, false).chain(held(55, 56, true)).chain(held(56, 80, false));
        let back: Vec<_> = all.iter().copied().chain(after).collect();
        assert_eq!(said(&back), [(36, true), (66, false)]);
        assert_eq!(said(&held(0, 600, false).collect::<Vec<_>>()), []);
    }

    #[test]
    fn it_is_taken_back_at_once_when_nothing_is_left_to_make_or_the_game_is_played() {
        let made = |second| (second, Some(true));
        let looks = [made(0), made(20), (21, None), (22, None), made(23), made(42), made(43)];
        assert_eq!(said(&looks), [(20, true), (21, false), (43, true)]);
        assert_eq!(said(&[(0, None), (60, None)]), []);
    }

    #[test]
    fn the_launcher_is_told_by_a_line_of_its_own() {
        assert_eq!([true, false].map(line), ["precompile-held 1", "precompile-held 0"]);
        assert!([true, false].map(line).iter().all(|l| super::super::counts(l).is_none()));
    }
}

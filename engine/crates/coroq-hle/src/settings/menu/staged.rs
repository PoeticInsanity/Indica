// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use super::super::Pick;

pub(in crate::settings) const SETTLE: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(in crate::settings) struct Staged {
    picks: Vec<(usize, Pick)>,
    last: Option<Instant>,
}

impl Staged {
    pub(in crate::settings) fn get(&self, i: usize) -> Option<Pick> {
        self.picks.iter().find(|(o, _)| *o == i).map(|&(_, pick)| pick)
    }

    pub(in crate::settings) fn put(&mut self, i: usize, to: Pick, in_force: Pick, at: Instant) {
        self.picks.retain(|(o, _)| *o != i);
        if to != in_force {
            self.picks.push((i, to));
        }
        self.last = Some(at);
    }

    pub(in crate::settings) fn waiting(&self) -> bool {
        !self.picks.is_empty()
    }

    pub(in crate::settings) fn due(&self, now: Instant) -> bool {
        self.waiting() && self.last.is_some_and(|last| now.saturating_duration_since(last) >= SETTLE)
    }

    pub(super) fn pending(&self) -> impl Iterator<Item = (usize, Pick)> + '_ {
        self.picks.iter().copied()
    }

    pub(super) fn take(&mut self) -> Vec<(usize, Pick)> {
        self.last = None;
        std::mem::take(&mut self.picks)
    }

    pub(super) fn restore(&mut self, picks: Vec<(usize, Pick)>) {
        self.picks = picks;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_waits_until_it_is_given_or_taken_back() {
        let start = Instant::now();
        let mut held = Staged::default();
        held.put(3, Some(1), Some(0), start);
        held.put(5, None, Some(2), start);
        assert_eq!(held.pending().collect::<Vec<_>>(), [(3, Some(1)), (5, None)]);
        held.put(3, Some(0), Some(0), start);
        assert_eq!(held.get(3), None);
        assert_eq!(held.get(5), Some(None));
        assert_eq!(held.take(), [(5, None)]);
        assert!(!held.waiting());
    }

    #[test]
    fn the_last_choice_starts_the_wait_again() {
        let start = Instant::now();
        let mut held = Staged::default();
        assert!(!held.due(start + SETTLE));
        held.put(0, Some(1), None, start);
        held.put(0, Some(2), None, start + SETTLE / 2);
        assert!(!held.due(start + SETTLE));
        assert!(held.due(start + SETTLE + SETTLE / 2));
    }
}

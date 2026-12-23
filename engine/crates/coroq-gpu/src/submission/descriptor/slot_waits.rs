// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{Mutex, OnceLock, Weak};

pub(crate) struct Parked {
    words: Vec<AtomicU64>,
}

impl Parked {
    pub(crate) fn new(slots: u32) -> Self {
        Parked {
            words: (0..slots.div_ceil(64)).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    fn word(&self, slot: u32) -> Option<(&AtomicU64, u64)> {
        Some((self.words.get(slot as usize / 64)?, 1 << (slot % 64)))
    }

    pub(crate) fn park(&self, slot: u32) {
        if let Some((word, bit)) = self.word(slot) {
            word.fetch_or(bit, Relaxed);
        }
    }

    pub(crate) fn unpark(&self, slot: u32) -> bool {
        self.word(slot)
            .is_some_and(|(word, bit)| word.fetch_and(!bit, Relaxed) & bit != 0)
    }

    pub(crate) fn parked(&self, slot: u32) -> bool {
        self.word(slot)
            .is_some_and(|(word, bit)| word.load(Relaxed) & bit != 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Clear {
    pub(crate) slot: u32,
    pub(crate) key: u64,
    pub(crate) shown: usize,
    pub(crate) started: u64,
    pub(crate) ended: bool,
}

pub(crate) struct LetGo {
    pub(crate) bytes: u64,
    pub(crate) lists: Weak<()>,
}

#[derive(Default)]
pub(crate) struct Pending {
    waiting: Mutex<Vec<(Clear, Weak<()>)>>,
    count: AtomicUsize,
}

pub(super) fn an_ended_view_waits_once() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_ENDED_SLOT_WAITS_ONCE").ok().is_none_or(|v| v.trim() != "0");
        if !on {
            tracing::info!(
                "descriptor slots: one that shows a view the title ended waits for the card all over again each time it is \
                 looked at (COROQ_ENDED_SLOT_WAITS_ONCE=0)"
            );
        }
        on
    })
}

impl Pending {
    pub(crate) fn decide(&self, clear: Clear, open_lists: Weak<()>) {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let same =
            |c: &Clear| c.ended && clear.ended && (c.slot, c.key, c.shown) == (clear.slot, clear.key, clear.shown);
        if waiting.iter().any(|(c, _)| same(c)) && an_ended_view_waits_once() {
            return;
        }
        waiting.retain(|(c, _)| c.slot != clear.slot);
        waiting.push((clear, open_lists));
        self.count.store(waiting.len(), Relaxed);
    }

    pub(crate) fn cancel(&self, slot: u32) -> bool {
        if self.count.load(Relaxed) == 0 {
            return false;
        }
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let before = waiting.len();
        waiting.retain(|(c, _)| c.slot != slot);
        self.count.store(waiting.len(), Relaxed);
        waiting.len() != before
    }

    pub(crate) fn due(&self, finished: u64) -> Vec<Clear> {
        self.take(|c| c.started <= finished)
    }

    pub(crate) fn due_ended(&self, finished: u64) -> Vec<Clear> {
        self.take(|c| c.ended && c.started <= finished)
    }

    fn take(&self, ready: impl Fn(&Clear) -> bool) -> Vec<Clear> {
        if self.count.load(Relaxed) == 0 {
            return Vec::new();
        }
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let (due, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut *waiting)
            .into_iter()
            .partition(|(clear, open_lists)| ready(clear) && open_lists.strong_count() == 0);
        *waiting = keep;
        self.count.store(waiting.len(), Relaxed);
        due.into_iter().map(|(clear, _)| clear).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_slots_of_ended_views_the_card_is_done_with_are_taken_off_the_title_threads() {
        let pending = Pending::default();
        let clear = |slot, started, ended| Clear { slot, key: 7, shown: 0, started, ended };
        for clear in [clear(1, 4, true), clear(2, 4, false), clear(3, 5, true)] {
            pending.decide(clear, Weak::new());
        }
        assert_eq!(pending.due_ended(4), [clear(1, 4, true)]);
        assert!(pending.due_ended(4).is_empty());
        assert_eq!(pending.due(4), [clear(2, 4, false)]);
        assert_eq!(pending.due_ended(5), [clear(3, 5, true)]);
        assert!(!pending.cancel(3));
    }

    #[test]
    fn looking_again_at_a_slot_of_an_ended_view_does_not_start_its_wait_over() {
        let pending = Pending::default();
        let clear = |started| Clear { slot: 1, key: 7, shown: 9, started, ended: true };
        let looked = |clear, finished| {
            pending.decide(clear, Weak::new());
            pending.due_ended(finished)
        };
        assert!(looked(clear(4), 0).is_empty() && looked(clear(60), 3).is_empty());
        assert_eq!(looked(clear(126), 28), [clear(4)], "the card is always behind the lists sent since");
        assert!(looked(clear(211), 78).is_empty(), "one that was taken waits anew");
        assert_eq!(looked(clear(212), 211), [clear(211)]);
    }

    #[test]
    fn a_slot_used_again_waits_for_what_it_shows_now() {
        let old = Clear { slot: 1, key: 7, shown: 9, started: 4, ended: true };
        let others = [Clear { key: 8, ..old }, Clear { shown: 10, ..old }, Clear { ended: false, ..old }];
        for new in others.map(|other| Clear { started: 60, ..other }) {
            let pending = Pending::default();
            pending.decide(old, Weak::new());
            pending.decide(new, Weak::new());
            assert!(pending.due(59).is_empty(), "{new:?} may be named by all that was sent since");
            assert_eq!(pending.due(60), [new]);
        }
    }

    #[test]
    fn a_slot_waits_for_the_lists_open_when_it_was_decided_too() {
        let pending = Pending::default();
        let open_lists = std::sync::Arc::new(());
        let clear = Clear { slot: 1, key: 7, shown: 9, started: 4, ended: true };
        pending.decide(clear, std::sync::Arc::downgrade(&open_lists));
        assert!(pending.due_ended(9).is_empty() && pending.due(9).is_empty());
        drop(open_lists);
        assert!(pending.due_ended(3).is_empty());
        assert_eq!(pending.due_ended(4), [clear]);
    }
}

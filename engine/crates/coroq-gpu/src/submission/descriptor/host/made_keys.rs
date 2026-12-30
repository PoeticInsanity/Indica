// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};

const STRIPES: usize = 64;
const MOST_STRIPES: usize = 1 << 16;

pub(super) struct MadeKeys {
    keys: Box<[AtomicU64]>,
    stripes: Box<[Mutex<()>]>,
    finished: Box<[AtomicU64]>,
    stale: u64,
}

pub(super) struct MadeGuard<'a> {
    _held: MutexGuard<'a, ()>,
    owner: &'a MadeKeys,
    stripe: usize,
    first: Option<usize>,
    more: Vec<usize>,
}

impl MadeKeys {
    pub(super) fn new(count: usize, stale: u64) -> Self {
        let stripes = stripe_count(
            count,
            asked(),
            crate::submission::draw::stand_enabled(),
        );
        Self::with_stripes(count, stale, stripes)
    }

    pub(super) fn with_stripes(count: usize, stale: u64, stripes: usize) -> Self {
        Self {
            keys: (0..count).map(|_| AtomicU64::new(0)).collect(),
            stripes: (0..stripes.max(1)).map(|_| Mutex::new(())).collect(),
            finished: (0..count).map(|_| AtomicU64::new(0)).collect(),
            stale,
        }
    }

    #[inline]
    pub(super) fn stripe_of(&self, index: usize) -> usize {
        if index < self.stripes.len() {
            index
        } else {
            index % self.stripes.len()
        }
    }

    pub(super) fn ask_for(&self, index: usize) {
        let keys = [&self.keys, &self.finished].map(|keys| keys.get(index));
        keys.into_iter().flatten().for_each(crate::submission::draw::prefetch_all);
        crate::submission::draw::prefetch_all(&self.stripes[self.stripe_of(index)]);
    }

    pub(super) fn lock(&self, index: usize) -> MadeGuard<'_> {
        let stripe = self.stripe_of(index);
        self.guard(
            stripe,
            crate::diag::lock_waits::lock(
                crate::diag::lock_waits::Lock::ViewHeap,
                &self.stripes[stripe],
            ),
        )
    }

    pub(super) fn try_lock(&self, index: usize) -> Result<MadeGuard<'_>, TryLockError<()>> {
        let stripe = self.stripe_of(index);
        match self.stripes[stripe].try_lock() {
            Ok(held) => Ok(self.guard(stripe, held)),
            Err(TryLockError::Poisoned(e)) => Ok(self.guard(stripe, e.into_inner())),
            Err(TryLockError::WouldBlock) => Err(TryLockError::WouldBlock),
        }
    }

    fn guard<'a>(&'a self, stripe: usize, held: MutexGuard<'a, ()>) -> MadeGuard<'a> {
        MadeGuard {
            _held: held,
            owner: self,
            stripe,
            first: None,
            more: Vec::new(),
        }
    }

    #[inline]
    pub(super) fn finished(&self, index: usize, key: u64) -> bool {
        on() && self.finished_now(index, key)
    }

    fn finished_now(&self, index: usize, key: u64) -> bool {
        key != 0
            && self
                .finished
                .get(index)
                .is_some_and(|k| k.load(Ordering::Acquire) == key)
    }
}

impl MadeGuard<'_> {
    fn owns(&self, index: usize) -> bool {
        self.owner.stripe_of(index) == self.stripe
    }

    pub(super) fn get(&self, index: usize) -> Option<u64> {
        debug_assert!(
            self.owns(index),
            "slot {index} read under the lock of another stripe"
        );
        self.owner
            .keys
            .get(index)
            .map(|k| k.load(Ordering::Relaxed))
    }

    pub(super) fn key(&self, index: usize) -> u64 {
        self.get(index).unwrap_or(0)
    }

    pub(super) fn set(&mut self, index: usize, key: u64) {
        debug_assert!(
            self.owns(index),
            "slot {index} written under the lock of another stripe"
        );
        let Some(at) = self.owner.keys.get(index) else {
            return;
        };
        self.owner.finished[index].store(0, Ordering::Release);
        at.store(key, Ordering::Relaxed);
        match self.first {
            None => self.first = Some(index),
            Some(first) if first == index || self.more.contains(&index) => {}
            Some(_) => self.more.push(index),
        }
    }

    pub(super) fn take(&mut self, index: usize) -> Option<u64> {
        let key = self.get(index)?;
        self.set(index, 0);
        Some(key)
    }
}

impl Drop for MadeGuard<'_> {
    fn drop(&mut self) {
        for &index in self.first.iter().chain(&self.more) {
            let key = self.owner.keys[index].load(Ordering::Relaxed);
            if key != 0 && key != self.owner.stale {
                self.owner.finished[index].store(key, Ordering::Release);
            }
        }
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_MADE_FINISHED").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "view heaps: a draw binding a slot made from its record {} (COROQ_MADE_FINISHED)",
            if on { "takes no lock" } else { "takes the heap's lock" }
        );
        on
    })
}

fn stripe_count(count: usize, asked: usize, independent: bool) -> usize {
    match (asked, independent) {
        (0 | 1, _) => 1,
        (_, true) => count.max(1),
        (n, false) => n.min(count.max(1)),
    }
}

fn stripes_for(value: Option<&str>) -> usize {
    match value.map(str::trim).and_then(|v| v.parse().ok()) {
        Some(0) => 1,
        None | Some(1) => STRIPES,
        Some(n) => MOST_STRIPES.min(n),
    }
}

fn asked() -> usize {
    static ASKED: OnceLock<usize> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let stripes = stripes_for(std::env::var("COROQ_VIEW_HEAP_STRIPES").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            stripes,
            "view heaps: builds of a slot wait for {} (COROQ_VIEW_HEAP_STRIPES: the number of stripes, {STRIPES} unless \
             set, 0 for one lock)",
            if stripes > 1 { "those of the slots of its stripe alone" } else { "those of every slot of the heap" }
        );
        stripes
    })
}

#[cfg(test)]
mod tests {
    use super::{MOST_STRIPES, MadeKeys, STRIPES, stripe_count, stripes_for};

    const MANY: usize = 4096;

    fn held_back(stripes: usize, slot: usize, others: std::ops::Range<usize>) -> usize {
        let keys = MadeKeys::with_stripes(others.end, u64::MAX, stripes);
        let _making = keys.lock(slot);
        others.filter(|&index| index != slot && keys.try_lock(index).is_err()).count()
    }

    #[test]
    fn a_slot_whose_copy_is_being_made_holds_back_those_of_its_stripe_alone() {
        assert_eq!(held_back(stripes_for(None), 5, 0..MANY), MANY / STRIPES - 1);
        assert_eq!(held_back(MANY, 5, 0..MANY), 0);
        assert_eq!(held_back(MANY, 5, 0..MANY * 4), 3, "the same stripe comes back every {MANY} slots");
    }

    #[test]
    fn a_slot_is_made_by_one_thread_at_a_time_whatever_the_number_of_stripes() {
        for stripes in [1, STRIPES, MANY] {
            let keys = MadeKeys::with_stripes(MANY * 2, u64::MAX, stripes);
            for slot in [0, 63, 64, MANY - 1, MANY, MANY + 1] {
                let making = keys.lock(slot);
                assert!(keys.try_lock(slot).is_err(), "slot {slot} of {stripes} stripes");
                drop(making);
                assert!(keys.try_lock(slot).is_ok(), "slot {slot} of {stripes} stripes");
            }
        }
    }

    #[test]
    fn the_number_of_stripes_can_be_asked_for() {
        assert_eq!(stripes_for(None), STRIPES);
        assert_eq!(stripes_for(Some("0")), 1);
        assert_eq!(stripes_for(Some("1")), STRIPES);
        assert_eq!(stripes_for(Some("on")), STRIPES);
        assert_eq!(stripes_for(Some(" 4096 ")), MANY);
        assert_eq!(stripes_for(Some("99999999")), MOST_STRIPES);
        assert_eq!(stripe_count(1 << 20, MANY, false), MANY);
        assert_eq!(stripe_count(2048, MANY, false), 2048, "never more than the heap has slots");
        assert_eq!(stripe_count(0, MANY, false), 1);
        assert_eq!(stripe_count(1 << 20, 1, true), 1);
        assert_eq!(stripe_count(1 << 20, STRIPES, true), 1 << 20);
    }
}

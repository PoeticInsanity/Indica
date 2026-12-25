// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Mutex, PoisonError};

use super::watched::Watched;

const ONE_BATCH_IN: u64 = 256;
const LET_GO_AGAIN: u64 = 32;

pub(super) struct Sample {
    page: AtomicUsize,
    len: AtomicUsize,
    of: Mutex<Option<Watched>>,
    due: AtomicBool,
    batches: AtomicU64,
    since: AtomicU64,
    let_go: AtomicU64,
    compared: AtomicU64,
}

impl Sample {
    pub(super) const fn new() -> Sample {
        Sample {
            page: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
            of: Mutex::new(None),
            due: AtomicBool::new(false),
            batches: AtomicU64::new(0),
            since: AtomicU64::new(0),
            let_go: AtomicU64::new(0),
            compared: AtomicU64::new(0),
        }
    }

    pub(super) fn compared(&self) -> u64 {
        self.compared.load(Relaxed)
    }

    pub(super) fn looks_at_this_batch(&self) -> bool {
        if self.len.load(Relaxed) != 0 {
            return true;
        }
        let due = self.batches.fetch_add(1, Relaxed).is_multiple_of(ONE_BATCH_IN);
        if due {
            self.due.store(true, Relaxed);
        }
        due
    }

    fn holds(&self, at: usize) -> bool {
        at.wrapping_sub(self.page.load(Relaxed)) < self.len.load(Acquire)
    }

    fn with(&self, at: usize, look: impl FnOnce(&Watched)) {
        if self.holds(at)
            && let Some(watched) = &*self.of.lock().unwrap_or_else(PoisonError::into_inner)
        {
            look(watched);
        }
    }

    pub(super) fn table(&self, at: usize, bytes: usize) {
        self.with(at, |watched| watched.table(at, bytes));
    }

    pub(super) fn ours(&self, at: usize, bytes: usize) {
        self.with(at, |watched| watched.ours(at, bytes));
        self.with(at + bytes.max(1) - 1, |watched| watched.ours(at, bytes));
    }

    pub(super) fn let_go(&self, title: usize, card: usize, len: usize) -> usize {
        let turn = self.let_go.fetch_add(1, Relaxed);
        if self.holds(title) {
            let mut of = self.of.lock().unwrap_or_else(PoisonError::into_inner);
            if turn.wrapping_sub(self.since.load(Relaxed)) < LET_GO_AGAIN {
                return 0;
            }
            self.len.store(0, Release);
            self.compared.fetch_add(1, Relaxed);
            return of.take().map_or(0, |watched| watched.sent_from_the_title(title, len, true));
        }
        if self.due.swap(false, Relaxed) {
            let mut of = self.of.lock().unwrap_or_else(PoisonError::into_inner);
            if of.is_none() {
                *of = Some(Watched::new(title, card, len));
                self.since.store(turn, Relaxed);
                self.page.store(title, Relaxed);
                self.len.store(len, Release);
            }
        }
        0
    }
}

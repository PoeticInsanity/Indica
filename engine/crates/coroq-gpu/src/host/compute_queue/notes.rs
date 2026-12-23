use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::submission::barriers::GlobalBarrier;
use crate::submission::barriers::stages::{self, Tracker};
use crate::submission::indirect::emulated::Batches;
use crate::submission::indirect::group::Slot;

pub(crate) struct Notes {
    active: bool,
    next: AtomicU32,
    pub(crate) stages: Tracker,
    pub(crate) group: Slot,
    pub(crate) batches: Batches,
}

impl Default for Notes {
    fn default() -> Self {
        Self {
            active: stages::on() || crate::submission::indirect::group::on(),
            next: AtomicU32::new(0),
            stages: Tracker::default(),
            group: Slot::default(),
            batches: Batches::default(),
        }
    }
}

impl Notes {
    #[inline]
    fn heard(&self) -> bool {
        self.active || self.batches.is_open()
    }

    #[inline]
    pub(super) fn work(&self, leaves: u32, ends_group: bool) {
        self.batches.after(leaves);
        self.past_batches(leaves, ends_group);
    }

    #[inline]
    fn past_batches(&self, leaves: u32, ends_group: bool) {
        if !self.active {
            return;
        }
        self.stages.mark(leaves);
        if ends_group {
            self.group.stop();
        }
    }

    #[inline]
    pub(super) fn unknown(&self) {
        self.work(stages::EVERY, true);
    }

    #[inline]
    pub(super) fn timestamp(&self) {
        self.past_batches(stages::EVERY, true);
    }

    #[inline]
    pub(super) fn barrier(&self) {
        self.batches.close();
        self.work(0, true);
    }

    #[inline]
    pub(super) fn barriers(&self, globals: &[GlobalBarrier]) {
        if globals.iter().any(GlobalBarrier::orders_indirect) {
            self.batches.close();
        }
        self.work(0, true);
    }

    #[inline]
    pub(super) fn call(&self) {
        if !self.heard() {
            return;
        }
        match self.next.swap(0, Relaxed) {
            0 => self.unknown(),
            leaves => self.work(leaves, false),
        }
    }

    #[inline]
    pub(crate) fn next_call(&self, leaves: u32) {
        if self.heard() {
            self.next.store(leaves, Relaxed);
        }
    }

    pub(super) fn begin(&self) {
        self.next.store(0, Relaxed);
        self.stages.reset();
        self.batches.forget();
    }

    pub(super) fn clear(&self) {
        self.begin();
        self.group.forget();
    }
}

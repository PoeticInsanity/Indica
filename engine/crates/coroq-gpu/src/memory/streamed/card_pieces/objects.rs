// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering::AcqRel, Ordering::Acquire, Ordering::Relaxed};

#[cfg(test)]
mod tests;

const BITS: u32 = 20;

static WITH_ONE: [AtomicU8; 1 << BITS] = [const { AtomicU8::new(0) }; 1 << BITS];

fn count(object: usize) -> &'static AtomicU8 {
    &WITH_ONE[((object as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (u64::BITS - BITS)) as usize]
}

fn change(object: usize, next: impl Fn(u8) -> u8) {
    let _ = count(object).fetch_update(AcqRel, Relaxed, |n| Some(if n == u8::MAX { n } else { next(n) }));
}

#[inline]
pub(super) fn may_have_one(object: usize) -> bool {
    count(object).load(Acquire) != 0
}

#[cfg(test)]
pub(super) fn forgets(object: usize) {
    count(object).store(0, Relaxed);
}

#[derive(Default)]
pub(super) struct Objects(HashMap<usize, u64>);

impl Objects {
    pub(super) fn piece_of(&self, object: usize) -> Option<u64> {
        self.0.get(&object).copied()
    }

    pub(super) fn has(&mut self, object: usize, piece: u64) {
        if self.0.insert(object, piece).is_none() {
            change(object, |n| n + 1);
        }
    }

    pub(super) fn loses(&mut self, object: usize, piece: u64) {
        if self.piece_of(object) == Some(piece) {
            self.0.remove(&object);
            change(object, |n| n.saturating_sub(1));
        }
    }
}

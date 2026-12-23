// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

const BYTES: u64 = 4 << 10;
const STEP: u64 = 16;

#[cfg(test)]
thread_local! {
    pub(super) static ONE_BY_ONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn on() -> bool {
    #[cfg(test)]
    if ONE_BY_ONE.get() {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_TABLE_LISTS_ROOM").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "table lists: their scratch memory is taken from the host list {} (COROQ_TABLE_LISTS_ROOM{})",
            if on { "a few at a time" } else { "one by one" },
            if on { "=0: one by one, as before" } else { "=0" }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) chunk: usize,
    pub(super) offset: u64,
    pub(super) to: usize,
}

pub(super) type Under = (u64, u64, usize);

#[derive(Default)]
pub(in crate::submission::draw) struct Room {
    under: Under,
    chunk: usize,
    offset: u64,
    to: usize,
    left: u64,
}

impl Room {
    pub(in crate::submission::draw) fn forget(&mut self) {
        *self = Room::default();
    }

    #[inline]
    pub(super) fn take(&mut self, under: Under, bytes: u64) -> Option<Place> {
        let bytes = bytes.next_multiple_of(STEP);
        if bytes > self.left || self.under != under {
            return None;
        }
        let place = Place { chunk: self.chunk, offset: self.offset, to: self.to };
        self.offset += bytes;
        self.to += bytes as usize;
        self.left -= bytes;
        Some(place)
    }

    pub(super) fn chunk(&self, under: Under) -> Option<usize> {
        (self.under == under && self.chunk != 0).then_some(self.chunk)
    }

    #[cfg(test)]
    pub(super) fn left_for_test(&self) -> u64 {
        self.left
    }

    pub(super) fn asked(bytes: u64) -> u64 {
        if on() { bytes.max(BYTES) } else { bytes }
    }

    pub(super) fn keep(&mut self, under: Under, place: Place, bytes: u64, asked: u64) {
        let taken = bytes.next_multiple_of(STEP);
        let left = asked.saturating_sub(taken);
        if left > self.left || self.under != under || self.chunk != place.chunk {
            *self = Room { under, chunk: place.chunk, offset: place.offset + taken, to: place.to + taken as usize, left };
        }
    }
}

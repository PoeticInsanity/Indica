// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::super::INDEX_BITS;

const WORDS: usize = 1 << (INDEX_BITS - u64::BITS.ilog2());

pub(in crate::textures::mips) struct Awaited(OnceLock<Box<[AtomicU64]>>);

fn place(handle: u64) -> (usize, u64) {
    let index = handle & ((1 << INDEX_BITS) - 1);
    ((index / u64::from(u64::BITS)) as usize, 1 << (index % u64::from(u64::BITS)))
}

impl Awaited {
    pub(in crate::textures::mips) const fn new() -> Self {
        Self(OnceLock::new())
    }

    pub(in crate::textures::mips) fn set(&self, handle: u64) {
        let (word, bit) = place(handle);
        self.0.get_or_init(|| (0..WORDS).map(|_| AtomicU64::new(0)).collect())[word].fetch_or(bit, Relaxed);
    }

    pub(in crate::textures::mips) fn clear(&self, handle: u64) {
        if let Some(words) = self.0.get() {
            let (word, bit) = place(handle);
            words[word].fetch_and(!bit, Relaxed);
        }
    }

    #[inline]
    pub(in crate::textures::mips) fn has(&self, handle: u64) -> bool {
        let (word, bit) = place(handle);
        self.0.get().is_some_and(|words| words[word].load(Relaxed) & bit != 0)
    }
}

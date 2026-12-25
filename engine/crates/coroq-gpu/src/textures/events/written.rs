// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::hash::BuildHasherDefault;
use std::sync::{Mutex, MutexGuard};

use crate::host::FastMap;

const SHARDS: usize = 64;
const A_SLOT: u64 = 32;

static KEYS: [Mutex<FastMap<u64, u64>>; SHARDS] =
    [const { Mutex::new(FastMap::with_hasher(BuildHasherDefault::new())) }; SHARDS];

fn beside(slot: u64) -> MutexGuard<'static, FastMap<u64, u64>> {
    KEYS[(slot / A_SLOT) as usize % SHARDS].lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn note(slot: u64, key: u64) {
    beside(slot).insert(slot, key);
}

pub(super) fn is(slot: u64, key: u64) -> bool {
    beside(slot).get(&slot) == Some(&key)
}

pub(super) fn forget(slot: u64) {
    beside(slot).remove(&slot);
}

#[cfg(test)]
#[test]
fn a_slot_holds_the_last_key_the_title_wrote_there_until_it_gives_the_slot_back() {
    const FIRST: u64 = 0xFFFF_0000_0000;
    let slot = |n: u64| FIRST + A_SLOT * n;
    (0..1_000).for_each(|n| note(slot(n), n));
    (0..500).for_each(|n| note(slot(n), 7_000 + n));
    assert!((0..1_000).all(|n| is(slot(n), if n < 500 { 7_000 + n } else { n })));
    assert!((0..500).all(|n| !is(slot(n), n)));
    forget(slot(3));
    assert!(!is(slot(3), 7_003) && is(slot(3 + SHARDS as u64), 7_003 + SHARDS as u64));
}

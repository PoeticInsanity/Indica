// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use super::{ALLOCATOR, Allocator, BLOCKS, coroq_d3d12ma_room};

pub(crate) const SIZES: usize = 4;
const SIZE_MOST: [u64; SIZES - 1] = [256 << 10, 1 << 20, 4 << 20];
const SMALL_MOST_ON_4K: u64 = 128 << 10;
pub(crate) const SIZE_POOL: [usize; SIZES] = [2, 3, 4, 0];

static TIGHT: AtomicBool = AtomicBool::new(true);

pub(super) fn set_tight(on: bool) {
    TIGHT.store(on, Relaxed);
}

fn most_for(tight: bool) -> [u64; SIZES - 1] {
    let [small, medium, large] = SIZE_MOST;
    [if tight { small } else { SMALL_MOST_ON_4K }, medium, large]
}

fn class_for(tight: bool, bytes: u64) -> usize {
    most_for(tight).iter().position(|&most| bytes <= most).unwrap_or(SIZES - 1)
}

pub(crate) fn size_class(bytes: u64) -> usize {
    class_for(TIGHT.load(Relaxed), bytes)
}

pub(crate) fn small_most() -> u64 {
    most_for(TIGHT.load(Relaxed))[0]
}

fn fits(bytes: u64, block: Option<u64>) -> bool {
    block.is_none_or(|block| bytes <= block)
}

static WAITING: [AtomicU64; SIZES] = [const { AtomicU64::new(0) }; SIZES];
static EVER: [[AtomicU64; 2]; SIZES] = [const { [const { AtomicU64::new(0) }; 2] }; SIZES];

pub(super) fn note(bytes: u64) {
    let class = size_class(bytes);
    if fits(bytes, BLOCKS.get().map(|b| b[SIZE_POOL[SIZES - 1]])) {
        WAITING[class].fetch_add(bytes, Relaxed);
    }
    EVER[class][0].fetch_add(1, Relaxed);
    EVER[class][1].fetch_add(bytes, Relaxed);
}

pub(crate) fn ask(by_size: [u64; SIZES]) {
    for (waiting, bytes) in WAITING.iter().zip(by_size) {
        waiting.fetch_add(bytes, Relaxed);
    }
}

pub(crate) fn waiting() -> bool {
    WAITING.iter().any(|w| w.load(Relaxed) != 0)
}

pub(crate) fn take() -> [u64; SIZES] {
    std::array::from_fn(|i| WAITING[i].swap(0, Relaxed))
}

pub(crate) fn ever() -> [[u64; 2]; SIZES] {
    std::array::from_fn(|i| std::array::from_fn(|k| EVER[i][k].load(Relaxed)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Free {
    NoPool,
    Busy,
    Bytes(u64),
}

pub(super) fn free_in(allocator: &Allocator, pool: usize) -> Free {
    let mut free = 0u64;
    match unsafe { coroq_d3d12ma_room(allocator.0, pool as i32, &mut free) } {
        0 => Free::NoPool,
        1 => Free::Bytes(free),
        _ => Free::Busy,
    }
}

pub(crate) fn free_by_size() -> Option<[u64; SIZES]> {
    let Some(allocator) = ALLOCATOR.get() else { return Some([0; SIZES]) };
    let mut pools = [None; SIZES];
    for (free, &pool) in pools.iter_mut().zip(&SIZE_POOL) {
        *free = match free_in(allocator, pool) {
            Free::NoPool => None,
            Free::Bytes(bytes) => Some(bytes),
            Free::Busy => return None,
        };
    }
    Some(free_of(pools))
}

fn free_of(pools: [Option<u64>; SIZES]) -> [u64; SIZES] {
    let shared = pools[SIZES - 1].unwrap_or(0);
    pools.map(|free| free.unwrap_or(shared))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_belongs_to_the_heaps_of_its_size() {
        for (tight, small) in [(true, 256 << 10), (false, 128 << 10)] {
            let at = |bytes| SIZE_POOL[class_for(tight, bytes)];
            assert_eq!([at(0), at(64 << 10), at(small)], [2; 3]);
            assert_eq!([at(small + 1), at(1 << 20)], [3; 2]);
            assert_eq!([at((1 << 20) + 1), at(4 << 20)], [4; 2]);
            assert_eq!([at((4 << 20) + 1), at(22 << 20), at(u64::MAX)], [0; 3]);
        }
    }

    #[test]
    fn a_texture_larger_than_a_heap_waits_for_no_room() {
        assert!(fits(32 << 20, Some(32 << 20)) && !fits((32 << 20) + 1, Some(32 << 20)));
        assert!(fits(u64::MAX, None), "no heaps yet");
    }

    #[test]
    fn heaps_that_are_not_split_by_size_give_every_size_their_free_room() {
        assert_eq!(free_of([Some(1), Some(2), Some(3), Some(4)]), [1, 2, 3, 4]);
        assert_eq!(free_of([Some(1), None, None, Some(4)]), [1, 4, 4, 4]);
        assert_eq!(free_of([None; SIZES]), [0; SIZES]);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::guard::{CALLERS, Callers};

const STEP: usize = 16;
const PLACES: usize = 1 << 19;
const REACH: usize = 64 << 10;
const BEFORE: usize = 3;
const FROM: usize = 2;

#[repr(C)]
struct Place {
    block: AtomicUsize,
    bytes: AtomicUsize,
    asked_by: [AtomicUsize; CALLERS],
}

#[derive(Clone, Copy)]
pub(in crate::crash) struct Past {
    pub(in crate::crash) block: usize,
    pub(in crate::crash) bytes: usize,
    pub(in crate::crash) asked_by: Callers,
}

static TABLE: AtomicPtr<Place> = AtomicPtr::new(null_mut());

pub(super) fn begin() {
    let bytes = PLACES * size_of::<Place>();
    TABLE.store(unsafe { VirtualAlloc(null(), bytes, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) }.cast(), Release);
}

fn place(block: usize) -> Option<&'static Place> {
    let table = TABLE.load(Acquire);
    (!table.is_null() && block.is_multiple_of(STEP)).then(|| unsafe { &*table.add(block / STEP % PLACES) })
}

pub(super) fn note(block: usize, bytes: usize, asked_by: &Callers) {
    let Some(place) = place(block) else { return };
    place.block.store(0, Relaxed);
    place.bytes.store(bytes, Release);
    place.asked_by.iter().zip(asked_by).for_each(|(place, &at)| place.store(at, Relaxed));
    place.block.store(block, Release);
}

pub(super) fn forget(block: usize) {
    if let Some(place) = place(block) {
        let _ = place.block.compare_exchange(block, 0, Relaxed, Relaxed);
    }
}

pub(super) fn of(block: usize) -> Option<Past> {
    let place = place(block)?;
    (block != 0 && place.block.load(Acquire) == block).then(|| Past {
        block,
        bytes: place.bytes.load(Relaxed),
        asked_by: place.asked_by.each_ref().map(|at| at.load(Relaxed)),
    })
}

pub(in crate::crash) fn beside(at: usize) -> impl Iterator<Item = Past> {
    let at = at / STEP * STEP;
    let before = (STEP..REACH).step_by(STEP).filter_map(move |far| of(at.checked_sub(far)?)).take(BEFORE);
    before.chain((0..REACH).step_by(STEP).filter_map(move |far| of(at.checked_add(far)?)).take(FROM))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blocks_beside_an_address_are_told_the_nearest_first() {
        assert!(of(0x1_0000).is_none());
        assert_eq!(beside(0x1_0000).count(), 0);
        begin();
        let blocks = [0x10_0000, 0x10_0100, 0x10_0200, 0x10_0300, 0x10_0400, 0x10_0500, 0x10_0600];
        blocks.iter().for_each(|&block| note(block, block / 0x100, &[block + 1, 2, 3, 4]));
        let seen: Vec<usize> = beside(0x10_0408).map(|past| past.block).collect();
        assert_eq!(seen, [0x10_0300, 0x10_0200, 0x10_0100, 0x10_0400, 0x10_0500]);
        let one = of(0x10_0200).unwrap();
        assert_eq!((one.bytes, one.asked_by), (0x1002, [0x10_0201, 2, 3, 4]));

        forget(0x10_0300);
        note(0x10_0200 + PLACES * STEP, 7, &[0; CALLERS]);
        assert!([0x10_0300, 0x10_0200].iter().all(|&block| of(block).is_none()));
        forget(0x10_0200);
        assert_eq!(of(0x10_0200 + PLACES * STEP).map(|past| past.bytes), Some(7));
        assert_eq!(beside(8).count(), 0);
    }
}

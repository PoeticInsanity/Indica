// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(not(test))]
use coroq_hle::memory::fed_heap::frame_pages::on_the_cards_side;
use coroq_hle::memory::fed_heap::image_heaps::in_card;

use super::title_has;
#[cfg(test)]
use tests::on_the_cards_side;

const TAKE: usize = 0x4E3_33D0;
const OFFSET: usize = 0x4DA_8E10;
static TAKEN: [(usize, [u8; 5]); 2] =
    [(0x2BD_4BF6, [0xE8, 0xD5, 0xE7, 0x25, 0x02]), (0x2BD_4C12, [0xE8, 0xB9, 0xE7, 0x25, 0x02])];
static DONE: [(usize, [u8; 5]); 2] = [(0x2BD_4DCA, [0xE8, 0x41, 0x40, 0x1D, 0x02]), (0x2BD_4DE1, [0xE8, 0x2A, 0x40, 0x1D, 0x02])];
const MOST: usize = 256;

type Take = extern "system" fn(usize, u32, usize, u32) -> usize;
type Offset = extern "system" fn(usize) -> usize;

static TAKE_AT: AtomicUsize = AtomicUsize::new(0);
static OFFSET_AT: AtomicUsize = AtomicUsize::new(0);

#[repr(align(64))]
struct Mask {
    words: [u32; MOST],
    len: usize,
    to: usize,
}

thread_local! {
    static MASKS: [UnsafeCell<Mask>; 2] = const { [const { UnsafeCell::new(Mask { words: [0; MOST], len: 0, to: 0 }) }; 2] };
}

extern "system" fn taken<const WHICH: usize>(words: usize, kind: u32, multiple: usize, heap: u32) -> usize {
    let take: Take = unsafe { std::mem::transmute(TAKE_AT.load(Ordering::Acquire)) };
    let to = take(words, kind, multiple, heap);
    if words > MOST || !on_the_cards_side(to) {
        return to;
    }
    MASKS.with(|masks| {
        let mask = unsafe { &mut *masks[WHICH].get() };
        (mask.to, mask.len) = (to, words);
        mask.words.as_ptr() as usize
    })
}

extern "system" fn done<const WHICH: usize>(address: usize) -> usize {
    let offset: Offset = unsafe { std::mem::transmute(OFFSET_AT.load(Ordering::Acquire)) };
    offset(MASKS.with(|masks| {
        let mask = unsafe { &*masks[WHICH].get() };
        if address != mask.words.as_ptr() as usize {
            return address;
        }
        let words = &mask.words[..mask.len];
        unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), mask.to as *mut u32, words.len()) };
        in_card::mask_written(words);
        mask.to
    }))
}

unsafe fn place(base: usize) -> Result<(), String> {
    let known: Vec<(usize, &[u8])> = TAKEN.iter().chain(&DONE).map(|(rva, bytes)| (*rva, &bytes[..])).collect();
    unsafe { title_has(base, &known)? };
    TAKE_AT.store(base + TAKE, Ordering::Release);
    OFFSET_AT.store(base + OFFSET, Ordering::Release);
    let hooks = [done::<0> as *const () as usize, done::<1> as *const () as usize].into_iter();
    let hooks = hooks.chain([taken::<0> as *const () as usize, taken::<1> as *const () as usize]);
    for ((rva, bytes), hook) in DONE.iter().chain(&TAKEN).zip(hooks) {
        unsafe { coroq_loader::call_site(base + rva, bytes, hook) }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(super) fn install(base: usize) {
    if let Err(e) = unsafe { place(base) } {
        tracing::warn!("the masks of instances the title makes bit by bit are made in the card's memory, which is slow: {e}");
    }
}

#[cfg(test)]
mod tests;

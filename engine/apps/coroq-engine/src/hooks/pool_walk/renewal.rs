// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const CALL: usize = 0x82_CD41;
const CALL_BYTES: [u8; 5] = [0xE8, 0x3A, 0x36, 0x39, 0x00];
const RENEW: usize = 0xBC_0380;
const RENEW_BYTES: [u8; 53] = [
    0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x41, 0x8B, 0x68, 0x04, 0x4C, 0x89, 0xC7, 0x48, 0x89, 0xCE, 0x83,
    0xFD, 0xFF, 0x74, 0x1E, 0x89, 0xE9, 0x89, 0xD3, 0xE8, 0xD0, 0x00, 0x00, 0x00, 0x39, 0xD8, 0x73, 0x11, 0x89, 0xE9,
    0xE8, 0x25, 0x01, 0x00, 0x00, 0x8B, 0x4F, 0x04, 0x89, 0xDA, 0xE8, 0x7B, 0x01, 0x00, 0x00,
];
const LOCK: usize = 0x76B_8E70;
const TAKE: usize = 0x4B40;
const LET_GO: usize = 0x4D9_DAB0;
const TAKES: usize = 0xBC_04D8;
const TAKES_BYTES: [u8; 12] = [0x48, 0x8D, 0x0D, 0x91, 0x89, 0xAF, 0x06, 0xE8, 0x5C, 0x46, 0x44, 0xFF];
const LETS_GO: usize = 0xBC_04FD;
const LETS_GO_BYTES: [u8; 18] = [
    0x48, 0x8D, 0x0D, 0x6C, 0x89, 0xAF, 0x06, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xE9, 0xA1, 0xD5, 0x1D, 0x04,
];

const IS_FREE: usize = 0xAD_52D0;
const IS_FREE_BYTES: [u8; 31] = [
    0x31, 0xC0, 0x66, 0x39, 0x0D, 0x55, 0x9D, 0x5B, 0x08, 0x77, 0x13, 0x66, 0x39, 0x0D, 0x4E, 0x9D, 0x5B, 0x08, 0x74,
    0x0A, 0x66, 0x39, 0x0D, 0x47, 0x9D, 0x5B, 0x08, 0x0F, 0x95, 0xC0, 0xC3,
];
const HEAD_TEST: usize = 0x12;
const JUMP_IF_EQUAL: u8 = 0x74;
const JUMP_IF_NOT_ABOVE: u8 = 0x76;
const ENDS: usize = 0x5BA_929B;
const ENDS_BYTES: [u8; 25] = [
    0x8B, 0x0D, 0x7B, 0x5D, 0x4E, 0x03, 0x8D, 0x51, 0xFE, 0xFF, 0xC9, 0x66, 0x89, 0x15, 0x83, 0x5D, 0x4E, 0x03, 0x66,
    0x89, 0x0D, 0x7E, 0x5D, 0x4E, 0x03,
];

struct Title {
    lock: usize,
    take: extern "system" fn(usize),
    let_go: extern "system" fn(usize),
    renew: extern "system" fn(usize, u32, usize) -> usize,
}

static TITLE: OnceLock<Title> = OnceLock::new();
static BODY: AtomicUsize = AtomicUsize::new(0);
static MET: AtomicU64 = AtomicU64::new(0);

impl Title {
    unsafe fn at(base: usize) -> Self {
        unsafe {
            Title {
                lock: base + LOCK,
                take: std::mem::transmute::<usize, extern "system" fn(usize)>(base + TAKE),
                let_go: std::mem::transmute::<usize, extern "system" fn(usize)>(base + LET_GO),
                renew: std::mem::transmute::<usize, extern "system" fn(usize, u32, usize) -> usize>(base + RENEW),
            }
        }
    }

    fn renewed(&self, body: usize, wanted: u32, blocks: usize) -> usize {
        (self.take)(self.lock);
        BODY.store(body, Ordering::Relaxed);
        let drawn = (self.renew)(body, wanted, blocks);
        BODY.store(0, Ordering::Relaxed);
        (self.let_go)(self.lock);
        drawn
    }
}

extern "system" fn renewed(body: usize, wanted: u32, blocks: usize) -> usize {
    let Some(title) = TITLE.get() else { return 0 };
    let met = BODY.load(Ordering::Relaxed) == body;
    let drawn = title.renewed(body, wanted, blocks);
    if met {
        let times = MET.fetch_add(1, Ordering::Relaxed) + 1;
        if times.is_power_of_two() {
            tracing::info!(
                times,
                "pool walk: two threads of the title renewed the blocks of the same body at once: the second waited for the \
                 first; without that the same block is taken twice and the pool's lists break"
            );
        }
    }
    drawn
}

unsafe fn in_one_hold(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(RENEW, &RENEW_BYTES), (TAKES, &TAKES_BYTES), (LETS_GO, &LETS_GO_BYTES)]) }?;
    if TITLE.set(unsafe { Title::at(base) }).is_err() {
        return Err("already placed".to_owned());
    }
    unsafe { coroq_loader::call_site(base + CALL, &CALL_BYTES, renewed as *const () as usize) }.map_err(|e| e.to_string())
}

unsafe fn refuse_past_the_head(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(IS_FREE, &IS_FREE_BYTES), (ENDS, &ENDS_BYTES)]) }?;
    unsafe { coroq_loader::patch(base + IS_FREE + HEAD_TEST, &[JUMP_IF_EQUAL], &[JUMP_IF_NOT_ABOVE]) }.map_err(|e| e.to_string())
}

pub(super) fn install(blake3_hex: &str, base: usize, one_hold: bool, bounded: bool) {
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        return;
    }
    if one_hold {
        match unsafe { in_one_hold(base) } {
            Ok(()) => tracing::info!(
                "pool walk: a body's blocks are given back and taken again in one hold of the title's lock, at title+{CALL:#x} \
                 (COROQ_VEH_LOCK=0: as before)"
            ),
            Err(e) => tracing::warn!(
                "pool walk: a body's blocks are still given back and taken again in two holds of the title's lock at \
                 title+{CALL:#x}: {e}; two threads can take the same block"
            ),
        }
    }
    if bounded {
        match unsafe { refuse_past_the_head(base) } {
            Ok(()) => tracing::info!(
                "pool walk: a neighbour past the end of the pool's table is not a free block, at title+{IS_FREE:#x} \
                 (COROQ_POOL_WALK_GUARD=0: as before)"
            ),
            Err(e) => tracing::warn!(
                "pool walk: title+{IS_FREE:#x} still takes a neighbour past the end of the pool's table for a free block: {e}"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::{self, aims_at};
    use super::*;
    use std::cell::Cell;

    thread_local! {
        static HELD: Cell<u32> = const { Cell::new(0) };
        static BETWEEN: Cell<u32> = const { Cell::new(0) };
    }

    extern "system" fn take(lock: usize) {
        assert_eq!(lock, 0x10);
        HELD.set(HELD.get() + 1);
    }

    extern "system" fn let_go(lock: usize) {
        assert_eq!(lock, 0x10);
        HELD.set(HELD.get() - 1);
    }

    extern "system" fn renew_in_two_holds(body: usize, wanted: u32, blocks: usize) -> usize {
        take(0x10);
        assert_eq!(BODY.load(Ordering::Relaxed), body);
        let_go(0x10);
        BETWEEN.set(HELD.get());
        take(0x10);
        let_go(0x10);
        body + wanted as usize + blocks
    }

    #[test]
    fn the_lock_is_held_between_the_blocks_given_back_and_those_taken() {
        let title = Title { lock: 0x10, take, let_go, renew: renew_in_two_holds };
        assert_eq!(title.renewed(0x1000, 0x20, 0x3), 0x1023);
        assert_eq!((HELD.get(), BETWEEN.get()), (0, 1));
        assert_eq!(BODY.load(Ordering::Relaxed), 0);
    }

    const TITLE_END: usize = 0x909_0000;
    const FIRST_FREE: usize = 0x908_F02E;
    const HEAD: usize = 0x908_F030;
    const SENTINEL: usize = 0x908_F032;

    #[test]
    fn a_number_past_the_table_is_not_a_free_block() {
        let base = title_image::with_pages(TITLE_END, &[0xAD_5000..0xAD_6000, 0x5BA_9000..0x5BA_A000, 0x908_F000..0x909_0000]);
        title_image::write(base + IS_FREE, &IS_FREE_BYTES);
        title_image::write(base + ENDS, &ENDS_BYTES);
        for (at, value) in [(FIRST_FREE, 0x100u16), (HEAD, 0x7F0), (SENTINEL, 0x7F1)] {
            title_image::write(base + at, &value.to_le_bytes());
        }
        let is_free: extern "system" fn(u32) -> u8 = unsafe { std::mem::transmute(base + IS_FREE) };
        let answers = || [0x50, 0x100, 0x7EF, 0x7F0, 0x7F1, 0x7F2, 0x8000, 0xFFFF].map(|number| is_free(number));
        assert_eq!(answers(), [0, 1, 1, 0, 0, 1, 1, 1]);
        unsafe { refuse_past_the_head(base) }.expect("patched");
        assert_eq!(answers(), [0, 1, 1, 0, 0, 0, 0, 0]);
        assert!(unsafe { refuse_past_the_head(base) }.is_err());
    }

    #[test]
    fn the_lock_and_the_code_are_those_of_the_title_image() {
        assert_eq!(aims_at(CALL, &CALL_BYTES, 1, 0), RENEW);
        assert_eq!([3, 8].map(|field| aims_at(TAKES, &TAKES_BYTES, field, 0)), [LOCK, TAKE]);
        assert_eq!([3, 14].map(|field| aims_at(LETS_GO, &LETS_GO_BYTES, field, 0)), [LOCK, LET_GO]);
        assert_eq!([5, 14, 23].map(|field| aims_at(IS_FREE, &IS_FREE_BYTES, field, 0)), [FIRST_FREE, HEAD, SENTINEL]);
        assert_eq!([14, 21].map(|field| aims_at(ENDS, &ENDS_BYTES, field, 0)), [HEAD, SENTINEL]);
        for (rva, bytes) in [
            (CALL, &CALL_BYTES[..]),
            (RENEW, &RENEW_BYTES),
            (TAKES, &TAKES_BYTES),
            (LETS_GO, &LETS_GO_BYTES),
            (IS_FREE, &IS_FREE_BYTES),
            (ENDS, &ENDS_BYTES),
        ] {
            title_image::assert_holds(rva, bytes);
        }
        assert_eq!(title_image::BUILD, IMAGE);
    }
}

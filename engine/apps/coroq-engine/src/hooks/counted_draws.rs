// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use coroq_hle::memory::fed_heap::image_heaps::in_card;
use coroq_loader::DetourError;

const HEAP_OF_THE_LISTS: [u8; 19] = [0xbf, 4, 0, 0, 0, 0x41, 0xb8, 5, 0, 0, 0, 0xeb, 0x06, 0x41, 0xb8, 4, 0, 0, 0];
const HEAP_OF_THE_ARGUMENTS: [u8; 6] = [0x41, 0xb8, 1, 0, 0, 0];
const THAT_OF_THE_LISTS: [u8; 6] = [0x44, 0x8d, 0x47, 0x01, 0x66, 0x90];
const THE_ARGUMENTS_TAKEN: [u8; 5] = [0xe8, 0xa9, 0xdc, 0x88, 0x01];
const HERE: usize = 0x35A_3CDE;
const BETWEEN: usize = HERE - 0x35A_3C05;
const TO_THE_CALL: usize = 0x35A_3D12 - HERE;
const TO_THE_HEAPS: usize = 0x4E3_19C0 - HERE;
const DRAWS: u32 = 1;
const LISTS: u32 = 5;
const LEFT_TO_THE_LISTS: u64 = 256 << 10;

type Take = extern "system" fn(usize, u32, u32) -> usize;

static TAKE_AT: AtomicUsize = AtomicUsize::new(0);
static CURSORS_AT: AtomicUsize = AtomicUsize::new(0);

fn room(cursors: u64) -> u64 {
    (cursors >> 32).saturating_sub(cursors & u64::from(u32::MAX))
}

extern "system" fn arguments_taken(bytes: usize, class: u32, heap: u32) -> usize {
    let take: Take = unsafe { std::mem::transmute(TAKE_AT.load(Ordering::Acquire)) };
    if heap != LISTS {
        return take(bytes, class, heap);
    }
    let room = room(unsafe { &*(CURSORS_AT.load(Ordering::Acquire) as *const AtomicU64) }.load(Ordering::Relaxed));
    let with_the_lists = room >= bytes as u64 + LEFT_TO_THE_LISTS;
    in_card::counted_draw(room, with_the_lists);
    take(bytes, class, if with_the_lists { LISTS } else { DRAWS })
}

pub unsafe fn install(at: usize, cursors: usize) -> Result<(), DetourError> {
    let lists = at - BETWEEN;
    if unsafe { (lists as *const [u8; HEAP_OF_THE_LISTS.len()]).read() } != HEAP_OF_THE_LISTS {
        return Err(DetourError::OtherCode(lists));
    }
    if unsafe { (at as *const [u8; HEAP_OF_THE_ARGUMENTS.len()]).read() } != HEAP_OF_THE_ARGUMENTS {
        return Err(DetourError::OtherCode(at));
    }
    TAKE_AT.store(at + TO_THE_HEAPS, Ordering::Release);
    CURSORS_AT.store(cursors + size_of::<u64>() * LISTS as usize, Ordering::Release);
    unsafe {
        coroq_loader::call_site(at + TO_THE_CALL, &THE_ARGUMENTS_TAKEN, arguments_taken as *const () as usize)?;
        coroq_loader::patch(at, &HEAP_OF_THE_ARGUMENTS, &THAT_OF_THE_LISTS)
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests;

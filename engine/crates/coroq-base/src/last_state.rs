// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub const BYTES: usize = 4096;
pub const TEXT_BYTES: usize = BYTES - HEADER;
const HEADER: usize = 4 + 4 + 8 + 4 + 4;
pub const MAGIC: u32 = u32::from_le_bytes(*b"KVLS");
pub const VERSION: u32 = 1;

#[repr(C, align(64))]
struct Block {
    magic: AtomicU32,
    version: AtomicU32,
    sequence: AtomicU64,
    len: AtomicU32,
    _room: u32,
    text: UnsafeCell<[u8; TEXT_BYTES]>,
}

unsafe impl Sync for Block {}

static BLOCK: Block = Block {
    magic: AtomicU32::new(MAGIC),
    version: AtomicU32::new(VERSION),
    sequence: AtomicU64::new(0),
    len: AtomicU32::new(0),
    _room: 0,
    text: UnsafeCell::new([0; TEXT_BYTES]),
};

static WRITING: AtomicBool = AtomicBool::new(false);
static OVER: AtomicBool = AtomicBool::new(false);
const TRIES: usize = 1000;

pub fn address() -> usize {
    (&raw const BLOCK) as usize
}

pub fn set(parts: &[&str]) -> bool {
    write(0, parts)
}

pub fn append(parts: &[&str]) -> bool {
    write(usize::MAX, parts)
}

pub fn ends_with(parts: &[&str]) -> bool {
    OVER.store(true, Ordering::Release);
    (0..TRIES).any(|_| append(parts) || {
        std::thread::yield_now();
        false
    })
}

fn write(from: usize, parts: &[&str]) -> bool {
    if WRITING
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return false;
    }
    if from == 0 && OVER.load(Ordering::Acquire) {
        WRITING.store(false, Ordering::Release);
        return false;
    }
    let len = BLOCK.len.load(Ordering::Relaxed) as usize;
    let mut at = if from == usize::MAX { len.min(TEXT_BYTES) } else { from };
    BLOCK.sequence.fetch_add(1, Ordering::AcqRel);
    let text = unsafe { &mut *BLOCK.text.get() };
    for part in parts {
        let bytes = part.as_bytes();
        let room = TEXT_BYTES - at;
        let mut n = bytes.len().min(room);
        while n > 0 && n < bytes.len() && (bytes[n] & 0xC0) == 0x80 {
            n -= 1;
        }
        text[at..at + n].copy_from_slice(&bytes[..n]);
        at += n;
        if n < bytes.len() {
            break;
        }
    }
    BLOCK.len.store(at as u32, Ordering::Relaxed);
    BLOCK.sequence.fetch_add(1, Ordering::AcqRel);
    WRITING.store(false, Ordering::Release);
    true
}

pub fn read(bytes: &[u8]) -> Option<(u64, String)> {
    if bytes.len() < BYTES {
        return None;
    }
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
    if word(0) != MAGIC || word(4) != VERSION {
        return None;
    }
    let sequence = u64::from_le_bytes(bytes[8..16].try_into().unwrap_or_default());
    if sequence % 2 == 1 {
        return None;
    }
    let len = (word(16) as usize).min(TEXT_BYTES);
    Some((sequence, String::from_utf8_lossy(&bytes[HEADER..HEADER + len]).into_owned()))
}

pub fn read_here(room: &mut [u8; TEXT_BYTES]) -> Option<&str> {
    let before = BLOCK.sequence.load(Ordering::Acquire);
    let len = (BLOCK.len.load(Ordering::Relaxed) as usize).min(TEXT_BYTES);
    unsafe { std::ptr::copy_nonoverlapping(BLOCK.text.get().cast::<u8>(), room.as_mut_ptr(), len) };
    let whole = before % 2 == 0 && BLOCK.sequence.load(Ordering::Acquire) == before;
    std::str::from_utf8(&room[..len]).ok().filter(|text| whole && !text.is_empty())
}

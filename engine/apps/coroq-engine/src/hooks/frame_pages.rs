// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::{GuestFunction, TransientPagePool};
use coroq_hle::memory::fed_heap::frame_pages::{self, CARD_AT, LASTING, LEN_AT, SIDES, TITLE_AT};
use coroq_hle::memory::fed_heap::lasting::in_card;

static PLACED: OnceLock<(TransientPagePool, usize)> = OnceLock::new();

static POOL_MADE: AtomicUsize = AtomicUsize::new(0);
static TABLES: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static BLOCK_OFFSET: AtomicUsize = AtomicUsize::new(0);
static BLOCK_VIEW: AtomicUsize = AtomicUsize::new(0);
static BLOCK_VIEW_BESIDE: AtomicUsize = AtomicUsize::new(0);

pub(super) unsafe fn put<T: Copy>(address: usize, value: T) {
    unsafe { (address as *mut T).write_unaligned(value) }
}

pub(super) unsafe fn get<T: Copy>(address: usize) -> T {
    unsafe { (address as *const T).read_unaligned() }
}

extern "system" fn pool_made(base: usize, count: u32, page: u32) -> u64 {
    let original: extern "system" fn(usize, u32, u32) -> u64 =
        unsafe { std::mem::transmute(POOL_MADE.load(Ordering::Acquire)) };
    let result = original(base, count, page);
    let (count, page) = (count as usize, page as usize);
    if let Some((pool, image)) = PLACED.get()
        && unsafe { get::<usize>(image + pool.pool_base) } == base
        && let Some(card) = frame_pages::hand_over(base, count * page)
    {
        unsafe { moved(pool, *image, card, count, page) };
    }
    result
}

unsafe fn moved(pool: &TransientPagePool, image: usize, card: usize, count: usize, page: usize) {
    unsafe {
        let records: usize = get(image + pool.sites.records);
        for i in 0..count {
            put(records + pool.sites.record * i + pool.page_memory_at, card + page * i);
        }
        put(image + pool.pool_base, card);
    }
}

extern "system" fn table_taken<const WHICH: usize>(context: usize, out: *mut usize, slots: u32) -> u64 {
    let original: extern "system" fn(usize, *mut usize, u32) -> u64 =
        unsafe { std::mem::transmute(TABLES[WHICH].load(Ordering::Acquire)) };
    let result = original(context, out, slots);
    let Some((pool, image)) = PLACED.get() else { return result };
    unsafe {
        let slot: u32 = get(image + pool.sites.table_slot);
        let at = frame_pages::table(out.read(), slots as usize * slot as usize);
        out.write(at);
        at as u64
    }
}

macro_rules! on_the_titles_side {
    ($($name:ident $register:literal $first:ident $second:ident $original:ident;)*) => {$(
        #[unsafe(naked)]
        extern "system" fn $name() {
            core::arch::naked_asm!(
                concat!("mov rax, ", $register),
                "sub rax, qword ptr [rip + {first} + {card}]",
                "cmp rax, qword ptr [rip + {first} + {len}]",
                "jae 2f",
                "add rax, qword ptr [rip + {first} + {title}]",
                "jmp 3f",
                "2:",
                concat!("mov rax, ", $register),
                "sub rax, qword ptr [rip + {second} + {card}]",
                "cmp rax, qword ptr [rip + {second} + {len}]",
                "jae 4f",
                "add rax, qword ptr [rip + {second} + {title}]",
                "3:",
                concat!("mov ", $register, ", rax"),
                "4:",
                "jmp qword ptr [rip + {original}]",
                first = sym $first,
                second = sym $second,
                card = const CARD_AT,
                len = const LEN_AT,
                title = const TITLE_AT,
                original = sym $original,
            )
        }
    )*};
}

on_the_titles_side! {
    block_offset "rcx" SIDES LASTING BLOCK_OFFSET;
    block_view "r8" SIDES LASTING BLOCK_VIEW;
    block_view_beside "r8" SIDES LASTING BLOCK_VIEW_BESIDE;
}

pub(super) fn install(pool: &TransientPagePool, base: usize) -> bool {
    if !frame_pages::wanted() && !in_card::wanted() {
        return false;
    }
    let s = &pool.sites;
    let detours: [(&str, &GuestFunction, usize, &AtomicUsize); 6] = [
        ("a block's offset", &s.block_offset, block_offset as *const () as usize, &BLOCK_OFFSET),
        ("a view in the block", &s.block_views[0], block_view as *const () as usize, &BLOCK_VIEW),
        ("another view in the block", &s.block_views[1], block_view_beside as *const () as usize, &BLOCK_VIEW_BESIDE),
        ("a table for graphics", &s.tables[0], table_taken::<0> as *const () as usize, &TABLES[0]),
        ("a table for compute", &s.tables[1], table_taken::<1> as *const () as usize, &TABLES[1]),
        ("the pool of pages made", &s.pool_made, pool_made as *const () as usize, &POOL_MADE),
    ];
    for (name, f, hook, original) in detours {
        if let Err(e) = unsafe { coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, hook, original) } {
            tracing::warn!(
                "hook: {name} at title+{:#x} not placed: {e}; the title's pages of constants stay in its own memory",
                f.rva
            );
            return false;
        }
        tracing::debug!("hook: {name} at title+{:#x} (pages of constants)", f.rva);
    }
    PLACED.set((*pool, base)).is_ok()
}

#[cfg(test)]
mod tests;

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::{FrameHeapLayout, GuestFunction, LastingPools};
use coroq_hle::memory::fed_heap::lasting::in_card::{self, Items};
use coroq_hle::memory::fed_heap::lasting::taken_items;

use super::frame_pages::{get, put};

static PLACED: OnceLock<(LastingPools, FrameHeapLayout, usize)> = OnceLock::new();

static FIRST_ITEMS: AtomicUsize = AtomicUsize::new(0);
static ITEM_TAKEN: AtomicUsize = AtomicUsize::new(0);

extern "system" fn first_items() -> u64 {
    let original: extern "system" fn() -> u64 = unsafe { std::mem::transmute(FIRST_ITEMS.load(Ordering::Acquire)) };
    if let Some((pools, heaps, image)) = PLACED.get() {
        unsafe {
            let data = (get(image + heaps.gpupool), get(image + heaps.gpupool_size));
            let hand_over = |at: usize, len: usize, items: &[Items], used: &[usize]| {
                taken_items::laid_out(at, len, items, used);
                in_card::hand_over(at, len, items, *image)
            };
            handed_over(pools, *image, data, hand_over, [in_card::on_card, in_card::links]);
        }
    }
    original()
}

extern "system" fn item_taken(kind: u32, index: *mut u32, at_once: u8) -> usize {
    let original: extern "system" fn(u32, *mut u32, u8) -> usize =
        unsafe { std::mem::transmute(ITEM_TAKEN.load(Ordering::Acquire)) };
    let item = original(kind, index, at_once);
    taken_items::taken(item);
    in_card::item_taken(item)
}

unsafe fn handed_over(
    pools: &LastingPools,
    image: usize,
    (data, len): (usize, usize),
    hand_over: impl FnOnce(usize, usize, &[Items], &[usize]) -> bool,
    [on_card, links]: [fn(usize) -> usize; 2],
) {
    unsafe {
        let place = |table: usize, kind: usize| image + table + size_of::<usize>() * kind;
        let there = |record: usize| record != 0 && get::<usize>(record + pools.links_at) != 0;
        let records: Vec<usize> =
            (0..pools.kinds).map(|kind| get(place(pools.records, kind))).filter(|&record| there(record)).collect();
        let items = |record: usize| Items {
            at: get(record + pools.links_at),
            size: get::<u32>(record + pools.size_at) as usize,
            count: get::<u32>(record + pools.count_at) as usize,
        };
        let items: Vec<Items> = records.iter().map(|&record| items(record)).collect();
        let used: Vec<usize> = records.iter().map(|&record| get(record + pools.used_at)).collect();
        if data == 0 || !hand_over(data, len, &items, &used) {
            return;
        }
        let move_to = |at: usize, there: fn(usize) -> usize| put(at, there(get(at)));
        for record in records {
            move_to(record + pools.items_at, on_card);
            move_to(record + pools.links_at, links);
        }
        (0..pools.kinds).for_each(|kind| move_to(place(pools.beside, kind), on_card));
    }
}

pub(super) fn install(pools: &LastingPools, heaps: &FrameHeapLayout, base: usize) {
    if !in_card::wanted() && !taken_items::wanted() {
        return;
    }
    let detours: [(&str, &GuestFunction, usize, &AtomicUsize); 2] = [
        ("an item of the lasting data taken", &pools.item_taken, item_taken as *const () as usize, &ITEM_TAKEN),
        ("the first items of the lasting data", &pools.first_items, first_items as *const () as usize, &FIRST_ITEMS),
    ];
    for (name, f, hook, original) in detours {
        if let Err(e) = unsafe { coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, hook, original) } {
            tracing::warn!("hook: {name} at title+{:#x} not placed: {e}; the title's lasting data stay in its own memory", f.rva);
            return;
        }
        tracing::debug!("hook: {name} at title+{:#x} (lasting data)", f.rva);
    }
    let _ = PLACED.set((*pools, *heaps, base));
}

#[cfg(test)]
mod tests;

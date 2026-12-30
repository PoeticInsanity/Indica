// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::Duration;

use coroq_game::hooks::{AssetPool, AssetRequests, TitleHeaps};

use super::trees::read_into;
use super::{small_constants, title_has};

mod full;
mod main_heap;
#[cfg(test)]
mod tests;

pub(super) use main_heap::larger as larger_when_farther;

const TIMES: u32 = 4;
const MORE_BYTES: u32 = 8 << 20;
const MORE_HEAP: u64 = 10 << 20;
const SAID_AT: [u32; 2] = [90, 100];
const HEAP_SAID_AT: [u32; 2] = [90, 97];
const LOOK_EVERY: Duration = Duration::from_secs(1);
const LOOKS_A_LINE: u32 = 10;

type Lookup = extern "system" fn(usize, u32, u32, u32) -> u32;

struct Placed {
    lookup: usize,
    pools: [AssetPool; 3],
}

static PLACED: OnceLock<Placed> = OnceLock::new();

pub(super) fn on(value: Option<&str>) -> bool {
    !matches!(value.map(|v| v.trim().to_ascii_lowercase()).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn logged(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn grown(asked: u32, pool: &AssetPool) -> u32 {
    let more = asked.saturating_mul(TIMES - 1).min(MORE_BYTES / pool.bytes);
    asked.saturating_add(more).min(pool.most.max(asked))
}

fn larger(placed: &Placed, table: usize, buckets: u32, hash: u32, default: u32) -> u32 {
    let lookup: Lookup = unsafe { std::mem::transmute(placed.lookup) };
    let asked = lookup(table, buckets, hash, default);
    let Some(pool) = placed.pools.iter().find(|pool| pool.hash == hash) else {
        return asked;
    };
    let room = grown(asked, pool);
    tracing::info!(
        reserve = pool.holds,
        asked,
        room,
        "asset requests: a reserve of the title made larger than its configuration asks (COROQ_ASSET_POOL_ROOM=0: \
         the title's size)"
    );
    room
}

extern "system" fn sized(table: usize, buckets: u32, hash: u32, default: u32) -> u32 {
    match PLACED.get() {
        Some(placed) => larger(placed, table, buckets, hash, default),
        None => default,
    }
}

unsafe fn place(base: usize, table: &AssetRequests, sized: Lookup) -> Result<(), String> {
    let named = table.pools.each_ref().map(|pool| {
        let [a, b, c, d] = pool.hash.to_le_bytes();
        [0x41, 0xB8, a, b, c, d]
    });
    let mut known: Vec<(usize, &[u8])> = vec![(table.lookup, &table.lookup_entry)];
    for (pool, named) in table.pools.iter().zip(&named) {
        known.extend([(pool.named_at, &named[..]), (pool.size_call.rva, &pool.size_call.bytes[..])]);
    }
    unsafe { title_has(base, &known) }?;
    let heap = table.heap.map(|(rva, size)| (base + rva, size.to_le_bytes(), (size + MORE_HEAP).to_le_bytes()));
    let rows = heap.each_ref().map(|(at, old, new)| (*at, &old[..], &new[..]));
    unsafe { coroq_loader::patch_all(&rows) }.map_err(|e| format!("the heap of the reserves keeps its size: {e}"))?;
    for pool in &table.pools {
        let at = base + pool.size_call.rva;
        if let Err(e) = unsafe { coroq_loader::call_site(at, &pool.size_call.bytes, sized as *const () as usize) } {
            tracing::warn!("asset requests: the reserve of {} keeps the title's size: {e}", pool.holds);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fill {
    used: u32,
    room: u32,
}

impl Fill {
    fn percent(self) -> u32 {
        (u64::from(self.used) * 100 / u64::from(self.room.max(1))) as u32
    }
}

fn bytes<const N: usize>(at: usize) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    read_into(at, &mut bytes).then_some(bytes)
}

fn fill(base: usize, table: &AssetRequests, pool: &AssetPool) -> Option<Fill> {
    let made = usize::from_le_bytes(bytes(base + pool.global)?);
    let number = |at: usize| bytes(made.wrapping_add(at)).map(u32::from_le_bytes);
    Some(Fill { used: number(table.in_use_at)?, room: number(table.room_at)? })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeapFill {
    used: u64,
    most: u64,
    size: u64,
}

impl HeapFill {
    fn percent(self) -> u32 {
        (self.most * 100 / self.size.max(1)) as u32
    }

    fn percent_now(self) -> u32 {
        (self.used * 100 / self.size.max(1)) as u32
    }

    fn text(self) -> String {
        format!("{}/{}/{} MB", self.used >> 20, self.most >> 20, self.size >> 20)
    }
}

fn heap_fill(base: usize, heaps: &TitleHeaps, heap: usize) -> Option<HeapFill> {
    let number = |at: usize| bytes(base + heap + at).map(u64::from_le_bytes);
    let (size, used, least_free) = (number(heaps.size_at)?, number(heaps.in_use_at)?, number(heaps.least_free_at)?);
    (size != 0).then(|| HeapFill { used, most: size.saturating_sub(least_free), size })
}

fn first_past(told: &mut usize, percent: u32, said_at: [u32; 2]) -> bool {
    let passed = said_at.iter().filter(|&&at| percent >= at).count();
    let first = passed > *told;
    *told = passed.max(*told);
    first
}

#[derive(Default)]
struct Watch {
    told: [usize; 3],
    most: [u32; 3],
    told_of_heap: usize,
}

impl Watch {
    fn worth_saying(&mut self, place: usize, fill: Fill) -> bool {
        self.most[place] = self.most[place].max(fill.used);
        first_past(&mut self.told[place], fill.percent(), SAID_AT)
    }

    fn heap_worth_saying(&mut self, heap: HeapFill) -> bool {
        first_past(&mut self.told_of_heap, heap.percent(), HEAP_SAID_AT)
    }
}

fn watch(base: usize, table: AssetRequests, refuses: bool, lines: bool) {
    let then = match refuses {
        true => "what is asked for once it is full is missing until it is asked again",
        false => "the title stops when it is full",
    };
    let mut watch = Watch::default();
    for look in 1u32.. {
        std::thread::sleep(LOOK_EVERY);
        let mut fills = Vec::new();
        let mut fullest = 0;
        for (place, pool) in table.pools.iter().enumerate() {
            let Some(fill) = fill(base, &table, pool) else { continue };
            if watch.worth_saying(place, fill) {
                tracing::warn!(
                    used = fill.used,
                    room = fill.room,
                    "asset requests: the title's reserve of {} is {} % full; {then} (said once at 90 and at 100 %)",
                    pool.holds,
                    fill.percent()
                );
            }
            fullest = fullest.max(fill.percent());
            fills.push(format!("{} {}/{}/{}", pool.holds, fill.used, watch.most[place], fill.room));
        }
        let main = heap_fill(base, &table.heaps, table.heaps.main);
        fullest = fullest.max(main.map_or(0, HeapFill::percent_now)).max(small_constants::percent_used());
        coroq_hle::settings::title_reserves_fill(fullest);
        if let Some(heap) = main.filter(|&heap| watch.heap_worth_saying(heap)) {
            tracing::warn!(
                most_mb = heap.most >> 20,
                size_mb = heap.size >> 20,
                "asset requests: the title's main heap has been {} % full; the title stops when it has no room for what \
                 it asks (said once at 90 and at 97 %)",
                heap.percent()
            );
        }
        if lines && look % LOOKS_A_LINE == 0 && !fills.is_empty() {
            let of_pools = heap_fill(base, &table.heaps, table.heaps.pools);
            let [main, of_pools] = [main, of_pools].map(|heap| heap.map_or_else(|| "not made".to_owned(), HeapFill::text));
            tracing::info!(
                reserves = %fills.join("; "),
                main_heap = %main,
                heap_of_the_pools = %of_pools,
                small_constants = %small_constants::text(),
                "asset requests: in use, the most since the start and the room of each reserve and of the title's heaps \
                 (COROQ_ASSET_POOL_LOG)"
            );
        }
    }
}

pub fn install(blake3_hex: &str, base: usize) {
    let Some(table) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.asset_requests) else {
        return;
    };
    if on(std::env::var("COROQ_ASSET_POOL_ROOM").ok().as_deref()) {
        let _ = PLACED.set(Placed { lookup: base + table.lookup, pools: table.pools });
        if let Err(why) = unsafe { place(base, &table, sized) } {
            tracing::warn!("asset requests: {why}; the reserves keep the title's sizes");
        }
    } else {
        tracing::info!("asset requests: the title's sizes (COROQ_ASSET_POOL_ROOM=0)");
    }
    main_heap::install(base, &table.heaps);
    let refuses = on(std::env::var("COROQ_ASSET_POOL_FULL").ok().as_deref()) && full::install(base, &table);
    let lines = logged(std::env::var("COROQ_ASSET_POOL_LOG").ok().as_deref());
    let spawned = std::thread::Builder::new()
        .name("coroq asset requests".into())
        .spawn(move || watch(base, table, refuses, lines));
    if let Err(e) = spawned {
        tracing::warn!("asset requests: how full the reserves are is not watched: {e}");
    }
}

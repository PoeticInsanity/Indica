// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use coroq_game::hooks::WorkerPools;

const TIMES: u32 = 2;
const LINE_EVERY: Duration = Duration::from_secs(10);

static LOOKUP: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicU32 = AtomicU32::new(0);
static HASHES: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static ASKED: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static PEAKS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

fn on(value: Option<&str>) -> bool {
    !matches!(value.map(|v| v.trim().to_ascii_lowercase()).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn logged(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn grown(asked: u32, most: u32) -> u32 {
    let wanted = asked.saturating_mul(TIMES);
    let most = most.max(asked);
    wanted.min(most)
}

extern "system" fn sized(table: usize, buckets: u32, hash: u32, default: u32) -> u32 {
    let lookup: extern "system" fn(usize, u32, u32, u32) -> u32 =
        unsafe { std::mem::transmute(LOOKUP.load(Ordering::Acquire)) };
    let asked = lookup(table, buckets, hash, default);
    let Some(place) = HASHES.iter().position(|h| h.load(Ordering::Relaxed) == hash) else {
        return asked;
    };
    let room = grown(asked, MOST.load(Ordering::Relaxed));
    ASKED[place].store(asked, Ordering::Relaxed);
    tracing::info!(
        hash = format_args!("{hash:#010x}"),
        asked,
        room,
        "worker pools: a pool of the title's worker objects made larger than its configuration asks \
         (COROQ_WORKER_POOL_ROOM=0: the title's size)"
    );
    room
}

fn read_u32(address: usize) -> u32 {
    unsafe { (address as *const u32).read_volatile() }
}

fn read_pointer(address: usize) -> usize {
    unsafe { (address as *const usize).read_volatile() }
}

fn told(base: usize, table: &WorkerPools, place: usize) -> String {
    let pool = &table.pools[place];
    let made = read_pointer(base + pool.global);
    if made < 0x1_0000 {
        return "-".to_owned();
    }
    let used = read_u32(made + table.in_use_at);
    let room = read_u32(made + table.room_at);
    let most = PEAKS[place].fetch_max(used, Ordering::Relaxed).max(used);
    format!("{used}/{most}/{room} of {} bytes", pool.bytes)
}

fn tell(base: usize, table: WorkerPools) {
    loop {
        std::thread::sleep(LINE_EVERY);
        let pools: Vec<String> = (0..table.pools.len()).map(|place| told(base, &table, place)).collect();
        let asked: Vec<u32> = ASKED.iter().map(|a| a.load(Ordering::Relaxed)).collect();
        tracing::info!(
            pools = %pools.join("; "),
            ?asked,
            "worker pools: objects in use, the most since the start and the room, and the sizes the configuration \
             asked (COROQ_WORKER_POOL_LOG)"
        );
    }
}

pub fn install(blake3_hex: &str, base: usize) {
    if !on(std::env::var("COROQ_WORKER_POOL_ROOM").ok().as_deref()) {
        tracing::info!("worker pools: the title's sizes (COROQ_WORKER_POOL_ROOM=0)");
        return;
    }
    let Some(table) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.worker_pools) else {
        return;
    };
    let same = |rva: usize, bytes: &[u8]| unsafe {
        std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) == bytes
    };
    if !same(table.lookup, &table.lookup_entry) {
        tracing::warn!(
            "worker pools: the title's pool size lookup at title+{:#x} is not the expected code; the pools keep the \
             sizes their configuration asks",
            table.lookup
        );
        return;
    }
    LOOKUP.store(base + table.lookup, Ordering::Release);
    MOST.store(table.most, Ordering::Relaxed);
    let mut placed = 0;
    for (place, pool) in table.pools.iter().enumerate() {
        let mut named = vec![0x41, 0xB8];
        named.extend_from_slice(&pool.hash.to_le_bytes());
        if !same(pool.named_at, &named) {
            tracing::warn!(
                hash = format_args!("{:#010x}", pool.hash),
                "worker pools: a pool's size call is not the expected code; it keeps the size its configuration asks"
            );
            continue;
        }
        HASHES[place].store(pool.hash, Ordering::Relaxed);
        match unsafe { coroq_loader::call_site(base + pool.size_call.rva, &pool.size_call.bytes, sized as *const () as usize) } {
            Ok(()) => placed += 1,
            Err(e) => {
                HASHES[place].store(0, Ordering::Relaxed);
                tracing::warn!(
                    hash = format_args!("{:#010x}", pool.hash),
                    "worker pools: a pool's size call at title+{:#x} not placed: {e}; it keeps the size its \
                     configuration asks",
                    pool.size_call.rva
                );
            }
        }
    }
    tracing::debug!(placed, "hook: the title's worker object pools made {TIMES} times larger");
    if placed > 0 && logged(std::env::var("COROQ_WORKER_POOL_LOG").ok().as_deref()) {
        let spawned = std::thread::Builder::new().name("coroq worker pools".into()).spawn(move || tell(base, table));
        if let Err(e) = spawned {
            tracing::warn!("worker pools: no 10 s lines: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pools_take_twice_the_size_asked_below_what_their_lists_number() {
        const MOST: u32 = 0x1_FFF0;
        assert_eq!(grown(0, MOST), 0);
        assert_eq!(grown(1, MOST), 2);
        assert_eq!(grown(20_000, MOST), 40_000);
        assert_eq!(grown(MOST / 2 + 1, MOST), MOST);
        assert_eq!(grown(MOST, MOST), MOST);
        assert_eq!(grown(MOST + 5, MOST), MOST + 5);
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(on(None));
        assert!(on(Some("1")));
        assert!(!on(Some("0")));
        assert!(!on(Some(" OFF ")));
        assert!(!logged(None));
        assert!(logged(Some("1")));
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const ENTER_BYTES: u64 = 2 << 30;
const LEAVE_BYTES: u64 = 3 << 30;
const CALLBACKS: usize = 8;

static LOW_RAM: AtomicBool = AtomicBool::new(false);
static ON_LOW_RAM: Mutex<[Option<fn()>; CALLBACKS]> = Mutex::new([None; CALLBACKS]);

pub fn low_ram() -> bool {
    LOW_RAM.load(Ordering::Acquire)
}

pub fn on_low_ram(callback: fn()) {
    register(&ON_LOW_RAM, callback);
}

fn register(table: &Mutex<[Option<fn()>; CALLBACKS]>, callback: fn()) {
    let mut table = table.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = table.iter_mut().find(|slot| slot.is_none()) {
        *slot = Some(callback);
    } else {
        debug_assert!(false, "the low RAM callback table is full");
    }
}

fn notify(table: &Mutex<[Option<fn()>; CALLBACKS]>) {
    let callbacks = *table.lock().unwrap_or_else(|e| e.into_inner());
    for callback in callbacks.into_iter().flatten() {
        callback();
    }
}

fn pressure(previous: bool, headroom: Option<(u64, u64)>) -> bool {
    let Some((commit, physical)) = headroom else { return previous };
    commit.min(physical) < if previous { LEAVE_BYTES } else { ENTER_BYTES }
}

fn step(state: &AtomicBool, headroom: Option<(u64, u64)>) -> bool {
    let was = state.load(Ordering::Acquire);
    let now = pressure(was, headroom);
    state.store(now, Ordering::Release);
    if now != was {
        tracing::info!(
            low = now,
            commit_free_mb = headroom.map_or(0, |(c, _)| c >> 20),
            ram_free_mb = headroom.map_or(0, |(_, p)| p >> 20),
            "memory: {}",
            if now {
                "free RAM or commit under 2 GB: caches that can be made again stand aside until both are past 3 GB"
            } else {
                "free RAM and commit past 3 GB again: caches that can be made again resume"
            }
        );
    }
    now
}

fn headroom() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some((m.ullAvailPageFile, m.ullAvailPhys))
}

pub(crate) fn second() {
    if step(&LOW_RAM, headroom()) {
        notify(&ON_LOW_RAM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn callbacks_run_while_ram_is_low_with_hysteresis() {
        static HITS: AtomicUsize = AtomicUsize::new(0);
        fn first() {
            HITS.fetch_add(1, Ordering::Relaxed);
        }
        fn second_cb() {
            HITS.fetch_add(10, Ordering::Relaxed);
        }
        let gib = 1 << 30;
        let state = AtomicBool::new(false);
        let table = Mutex::new([None; CALLBACKS]);
        register(&table, first);
        register(&table, second_cb);
        assert!(!step(&state, Some((2 * gib, 2 * gib))));
        assert_eq!(HITS.load(Ordering::Relaxed), 0);
        assert!(step(&state, Some((gib, 8 * gib))));
        notify(&table);
        assert_eq!(HITS.load(Ordering::Relaxed), 11);
        assert!(step(&state, Some((3 * gib - 1, 8 * gib))));
        assert!(step(&state, None));
        assert!(!step(&state, Some((3 * gib, 3 * gib))));
        assert!(!state.load(Ordering::Acquire));
    }
}

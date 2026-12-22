// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::room::{Judge, PRESSED_FLOOR_MB, Room, THRESHOLD_HYSTERESIS_MB, judge};

const ENTER_BYTES: u64 = 2 << 30;
const LEAVE_BYTES: u64 = 3 << 30;
const FLOOR_ENTER_BYTES: u64 = PRESSED_FLOOR_MB << 20;
const FLOOR_LEAVE_BYTES: u64 = FLOOR_ENTER_BYTES + (256 << 20);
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

fn lines(judge: Judge, previous: bool) -> (u64, u64) {
    let commit = if previous { LEAVE_BYTES } else { ENTER_BYTES };
    let physical = match judge {
        Judge::Physical => commit,
        Judge::Commit if previous => FLOOR_LEAVE_BYTES,
        Judge::Commit => FLOOR_ENTER_BYTES,
    };
    (commit, physical)
}

pub(crate) fn ram_lines(judge: Judge) -> (u64, u64) {
    (lines(judge, false).1, lines(judge, true).1)
}

fn pressure(judge: Judge, previous: bool, headroom: Option<(u64, u64)>) -> bool {
    let Some((commit, physical)) = headroom else { return previous };
    let (least_commit, least_physical) = lines(judge, previous);
    commit < least_commit || physical < least_physical
}

fn step(judge: Judge, state: &AtomicBool, headroom: Option<(u64, u64)>) -> bool {
    let was = state.load(Ordering::Acquire);
    let now = pressure(judge, was, headroom);
    state.store(now, Ordering::Release);
    if now != was {
        let (commit, physical) = headroom.unwrap_or_default();
        let (least_commit, least_physical) = lines(judge, true);
        tracing::info!(
            "memory short: {}, commit {} MB left, RAM {} MB free; caches that can be made again {} {} and {} MB",
            if now { "yes" } else { "no" },
            commit >> 20,
            physical >> 20,
            if now { "stand aside until" } else { "resume, past" },
            least_commit >> 20,
            least_physical >> 20,
        );
    }
    now
}

static PRESSED: AtomicBool = AtomicBool::new(false);

fn eased(judge: Judge, room: &Room) -> bool {
    !Room {
        available_mb: room.available_mb.saturating_sub(THRESHOLD_HYSTERESIS_MB / 2),
        committed_mb: room.committed_mb + THRESHOLD_HYSTERESIS_MB,
        ..*room
    }
    .pressed_by(judge)
}

fn pressed_after(judge: Judge, was: bool, room: &Room) -> bool {
    room.pressed_by(judge) || (was && !eased(judge, room))
}

fn say_pressed(room: &Room) {
    let was = PRESSED.load(Ordering::Relaxed);
    let now = pressed_after(judge(), was, room);
    if now == was {
        return;
    }
    PRESSED.store(now, Ordering::Relaxed);
    tracing::info!(
        "memory pressure: {}, commit {} MB left of {} MB and RAM {} MB free of {} MB; upload heaps {}",
        if now { "yes" } else { "no" },
        room.margin_mb,
        room.limit_mb,
        room.available_mb,
        room.total_mb,
        if now { "made only when the game needs one" } else { "made ahead of the game" },
    );
}

fn headroom() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some((m.ullAvailPageFile, m.ullAvailPhys))
}

pub(crate) fn second() {
    say_pressed(&super::room());
    if step(judge(), &LOW_RAM, headroom()) {
        crate::textures::mips::drop_some_read_buffers();
        notify(&ON_LOW_RAM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::commit::pcs::{CASES, Case};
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
        for judge in [Judge::Commit, Judge::Physical] {
            HITS.store(0, Ordering::Relaxed);
            assert!(!step(judge, &state, Some((2 * gib, 2 * gib))));
            assert_eq!(HITS.load(Ordering::Relaxed), 0);
            assert!(step(judge, &state, Some((gib, 8 * gib))));
            notify(&table);
            assert_eq!(HITS.load(Ordering::Relaxed), 11);
            assert!(step(judge, &state, Some((3 * gib - 1, 8 * gib))));
            assert!(step(judge, &state, None));
            assert!(!step(judge, &state, Some((3 * gib, 3 * gib))));
            assert!(!state.load(Ordering::Acquire));
        }
    }

    #[test]
    fn a_healthy_pc_of_16_gb_keeps_its_caches() {
        for Case { name, room, short, .. } in CASES {
            let headroom = Some((room.margin_mb << 20, room.available_mb << 20));
            assert_eq!(pressure(Judge::Commit, false, headroom), short, "{name}");
            let before = room.margin_mb.min(room.available_mb) < 2048;
            assert_eq!(pressure(Judge::Physical, false, headroom), before, "{name}, on free RAM");
        }
    }

    #[test]
    fn free_ram_under_its_floor_is_short_until_past_it_by_256_mb() {
        let at = |ram_mb: u64| Some((16_000 << 20, ram_mb << 20));
        assert!(!pressure(Judge::Commit, false, at(512)));
        assert!(pressure(Judge::Commit, false, at(511)));
        assert!(pressure(Judge::Commit, true, at(767)));
        assert!(!pressure(Judge::Commit, true, at(768)));
        assert_eq!(ram_lines(Judge::Commit), (512 << 20, 768 << 20));
        assert_eq!(ram_lines(Judge::Physical), (2 << 30, 3 << 30));
    }

    #[test]
    fn the_pressure_said_does_not_flap_at_its_line() {
        let limit_mb = 20_000;
        let at = |margin_mb: u64, available_mb: u64| Room {
            margin_mb,
            available_mb,
            total_mb: 16_068,
            committed_mb: limit_mb - margin_mb,
            limit_mb,
            job_limit_mb: 0,
        };
        let after = |was, room: Room| pressed_after(Judge::Commit, was, &room);
        assert!(!after(false, at(2_001, 900)));
        assert!(after(false, at(2_000, 900)));
        assert!(after(true, at(2_400, 900)));
        assert!(!after(true, at(2_600, 900)));
        assert!(after(false, at(8_000, 500)));
        assert!(after(true, at(8_000, 700)));
        assert!(!after(true, at(8_000, 900)));
    }
}

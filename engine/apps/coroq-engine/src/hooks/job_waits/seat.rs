// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::fast;
use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, SetThreadPriority};

use super::ROOM_FROM;
use super::door::SLOT_BYTES;
use super::policy::SLOT_POOL;

const SWITCH: &str = "COROQ_JOB_PRIORITY";
const POOL_NUMBER: usize = 0x10;
pub(super) const POOLS: u32 = 2;
const LOOK_EVERY: u32 = 256;
pub(super) const FIRST: i32 = 2;

static TURNS: Turns = Turns::of(SWITCH);

thread_local! {
    static LEFT: Cell<Option<i32>> = const { Cell::new(None) };
    static WAITS: Cell<u32> = const { Cell::new(0) };
}

fn seat_of(asked: &str, lists_noted: bool, fast: usize) -> Option<i32> {
    match asked.trim() {
        "" => (lists_noted && fast >= ROOM_FROM).then_some(FIRST),
        asked => asked.parse().ok().filter(|seat| (-1..=2).contains(seat)),
    }
}

pub(super) fn asked() -> bool {
    std::env::var(SWITCH).is_ok_and(|asked| !asked.trim().is_empty())
}

fn seat() -> Option<i32> {
    static SEAT: OnceLock<Option<i32>> = OnceLock::new();
    *SEAT.get_or_init(|| {
        let asked = std::env::var(SWITCH).unwrap_or_default();
        let lists_noted = coroq_hle::lists_noted::by_phase();
        let seat = seat_of(&asked, lists_noted, fast());
        tracing::info!(
            %asked,
            lists_noted,
            "SysDependency workers: the threads of the game's update run {} ({SWITCH}: -1 to 2; unset, {FIRST:+} while \
             other threads record the lighting, COROQ_LISTS_NOTED, where the fast cores have {ROOM_FROM} logical \
             processors or more, and otherwise, or with off, as the title's other threads: COROQ_TITLE_PRIORITY_MAX)",
            seat.map_or_else(|| "at the priority they have".to_owned(), |seat| format!("at priority {seat:+}"))
        );
        seat
    })
}

pub(super) fn pool_of(slot: usize) -> Option<u32> {
    unsafe {
        let pool = ((slot + SLOT_POOL) as *const usize).read();
        (pool != 0).then(|| ((pool + POOL_NUMBER) as *const u32).read_unaligned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) pool: u32,
    pub(super) number: u32,
}

impl Place {
    pub(super) fn of(slot: usize) -> Option<Place> {
        let pool = pool_of(slot).filter(|&pool| pool < POOLS)?;
        let slots = unsafe { (((slot + SLOT_POOL) as *const usize).read() as *const usize).read() };
        Some(Place { pool, number: (slot.wrapping_sub(slots) / SLOT_BYTES) as u32 })
    }
}

#[cold]
fn change(on: bool, seat: i32) {
    let error = unsafe { GetLastError() };
    let thread = unsafe { GetCurrentThread() };
    let now = unsafe { GetThreadPriority(thread) };
    let next = match (on, LEFT.get()) {
        (true, None) => {
            LEFT.set(Some(now));
            seat
        }
        (true, Some(_)) if now != seat => {
            LEFT.set(Some(now));
            seat
        }
        (false, left) => {
            LEFT.set(None);
            left.filter(|_| now == seat).unwrap_or(now)
        }
        _ => now,
    };
    if next != now {
        unsafe { SetThreadPriority(thread, next) };
    }
    unsafe { SetLastError(error) };
}

fn settle_on(slot: usize, seat: i32, on: impl FnOnce() -> bool) {
    let Some(pool) = pool_of(slot).filter(|&pool| pool < POOLS) else {
        return;
    };
    let waits = WAITS.get();
    WAITS.set(waits.wrapping_add(1));
    let on = on();
    if on == LEFT.get().is_some() && !(on && waits % LOOK_EVERY == 0) {
        return;
    }
    change(on, seat);
    if waits == 0 {
        static SEATED: AtomicU32 = AtomicU32::new(0);
        let workers = SEATED.fetch_add(1, Relaxed) + 1;
        let left = LEFT.get();
        tracing::info!(pool, seat, left, workers, "SysDependency workers: one more has its seat ({SWITCH})");
    }
}

pub(super) fn whole_update() -> bool {
    seat() == Some(FIRST) && TURNS.on()
}

pub(super) fn settle(slot: usize) {
    if super::opening::seats(slot) {
        return;
    }
    if let Some(seat) = seat() {
        settle_on(slot, seat, || TURNS.on());
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GetCurrentThread, GetThreadPriority, LOOK_EVERY, POOLS, Place, ROOM_FROM, SLOT_BYTES, SetThreadPriority,
        seat_of, settle_on,
    };

    fn now() -> i32 {
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    fn title_sets(priority: i32) {
        assert_ne!(unsafe { SetThreadPriority(GetCurrentThread(), priority) }, 0);
    }

    fn in_a_worker_of(pool: u32, does: impl FnOnce(usize) + Send) {
        let pool = [0, 0, u64::from(pool), 0];
        let slot = [0, pool.as_ptr() as u64, 0, 0];
        std::thread::scope(|threads| {
            threads.spawn(|| does(slot.as_ptr() as usize));
        });
    }

    #[test]
    fn a_worker_of_the_update_has_a_place_in_its_pool() {
        const WORDS: usize = SLOT_BYTES / 8;
        let mut slots = [0u64; 13 * WORDS];
        for of in 0..4 {
            let pool = [slots.as_ptr() as u64, 0, u64::from(of), 0];
            for number in [0, 1, 7, 12] {
                slots[number * WORDS + 1] = pool.as_ptr() as u64;
                let slot = &raw const slots[number * WORDS];
                let place = Place { pool: of, number: number as u32 };
                assert_eq!(Place::of(slot as usize), (of < POOLS).then_some(place));
            }
        }
        assert_eq!(Place::of([0u64; WORDS].as_ptr() as usize), None);
    }

    #[test]
    fn the_seat_is_read_from_the_switch() {
        for lists_noted in [false, true] {
            let seat = |asked| seat_of(asked, lists_noted, 12);
            assert_eq!(["off", "3", "-2", "2.0"].map(seat), [None; 4]);
            assert_eq!([" 2 ", "0", "-1", "1"].map(seat), [2, 0, -1, 1].map(Some));
        }
    }

    #[test]
    fn the_update_goes_first_by_itself_only_while_other_threads_record_the_lighting() {
        assert_eq!([false, true].map(|lists_noted| seat_of(" ", lists_noted, ROOM_FROM)), [None, Some(2)]);
    }

    #[test]
    fn the_update_keeps_its_place_by_itself_on_six_cores_that_the_game_fills() {
        assert_eq!([8, 12, 16, 32].map(|fast| seat_of("", true, fast)), [None, None, Some(2), Some(2)]);
    }

    #[test]
    fn a_worker_of_the_update_takes_the_seat_and_gives_it_back() {
        in_a_worker_of(1, |slot| {
            for before in [0, -1, 1] {
                title_sets(before);
                for on in [false, true, true, false, false, true, false] {
                    settle_on(slot, 2, || on);
                    assert_eq!(now(), if on { 2 } else { before });
                }
            }
        });
    }

    #[test]
    fn what_the_title_asks_meanwhile_is_what_the_worker_goes_back_to() {
        in_a_worker_of(0, |slot| {
            settle_on(slot, 2, || true);
            title_sets(-1);
            for _ in 0..=LOOK_EVERY {
                settle_on(slot, 2, || true);
            }
            assert_eq!(now(), 2);
            settle_on(slot, 2, || false);
            assert_eq!(now(), -1);
            settle_on(slot, 2, || true);
            title_sets(1);
            settle_on(slot, 2, || false);
            assert_eq!(now(), 1);
        });
    }

    #[test]
    fn the_other_pools_keep_their_priority() {
        for pool in [2, 3] {
            in_a_worker_of(pool, |slot| {
                settle_on(slot, 2, || true);
                assert_eq!(now(), 0);
            });
        }
        std::thread::scope(|threads| {
            threads.spawn(|| {
                settle_on([0u64; 4].as_ptr() as usize, 2, || true);
                assert_eq!(now(), 0);
            });
        });
    }
}

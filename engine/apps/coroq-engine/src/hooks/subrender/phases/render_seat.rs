// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;

use coroq_hle::diag::turns::Turns;
use windows_sys::Win32::Foundation::{GetLastError, SetLastError};

use super::CurrentThread;
use super::schedule::ThreadPriority;

const SWITCH: &str = "COROQ_RENDER_PRIORITY";
const SEATS: [i32; 2] = [2, 15];

thread_local! {
    static LEFT: Cell<Option<i32>> = const { Cell::new(None) };
}

fn seat_of(asked: &str) -> Option<i32> {
    asked.trim().parse().ok().filter(|seat| SEATS.contains(seat))
}

fn seat() -> Option<i32> {
    static SEAT: OnceLock<Option<i32>> = OnceLock::new();
    *SEAT.get_or_init(|| {
        let asked = std::env::var(SWITCH).unwrap_or_default();
        let seat = seat_of(&asked);
        if let Some(seat) = seat {
            tracing::info!(
                before = CurrentThread.get(),
                "render phases: the thread that hands the waves out runs at priority {seat:+}, no longer below those of \
                 the title's update and of the recording ({SWITCH}: 2, as they do, or 15, before them all; off by default)"
            );
        }
        seat
    })
}

fn settle_on(thread: &mut impl ThreadPriority, left: &Cell<Option<i32>>, seat: i32, on: bool) {
    let now = thread.get();
    if on {
        if now < seat && thread.set(seat) {
            left.set(Some(now));
        }
    } else if let Some(before) = left.take().filter(|_| now == seat) {
        thread.set(before);
    }
}

pub(in crate::hooks::subrender) fn settle() {
    static TURNS: Turns = Turns::of(SWITCH);
    if let Some(seat) = seat() {
        let error = unsafe { GetLastError() };
        LEFT.with(|left| settle_on(&mut CurrentThread, left, seat, TURNS.on()));
        unsafe { SetLastError(error) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_changes_unless_it_is_asked_by_one_of_its_two_names() {
        for asked in ["", " ", "0", "off", "1", "3", "-2", "2.0"] {
            assert_eq!(seat_of(asked), None, "{asked}");
        }
        assert_eq!([" 2 ", "15"].map(seat_of), SEATS.map(Some));
    }

    #[test]
    fn the_thread_goes_first_and_back_by_turns() {
        for seat in SEATS {
            std::thread::spawn(move || {
                assert!(CurrentThread.set(1));
                let seen = [true, true, false, false, true, false].map(|on| {
                    LEFT.with(|left| settle_on(&mut CurrentThread, left, seat, on));
                    CurrentThread.get()
                });
                assert_eq!(seen, [seat, seat, 1, 1, seat, 1]);
            })
            .join()
            .unwrap();
        }
    }

    #[test]
    fn what_the_title_sets_meanwhile_is_kept() {
        std::thread::spawn(|| {
            let settle = |on| LEFT.with(|left| settle_on(&mut CurrentThread, left, 2, on));
            assert!(CurrentThread.set(1));
            settle(true);
            assert!(CurrentThread.set(-1));
            settle(false);
            assert_eq!(CurrentThread.get(), -1, "set by the title since");
            settle(true);
            assert!(CurrentThread.set(0));
            settle(true);
            assert_eq!(CurrentThread.get(), 2, "it goes first again");
            settle(false);
            assert_eq!(CurrentThread.get(), 0);
            assert!(CurrentThread.set(15));
            settle(true);
            settle(false);
            assert_eq!(CurrentThread.get(), 15, "never lowered");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_priority_windows_does_not_tell_is_left_alone() {
        struct Unread;
        impl ThreadPriority for Unread {
            fn get(&mut self) -> i32 {
                super::super::schedule::UNREAD
            }
            fn set(&mut self, priority: i32) -> bool {
                unreachable!("set to {priority}")
            }
        }
        let left = Cell::new(None);
        settle_on(&mut Unread, &left, 2, true);
        settle_on(&mut Unread, &left, 2, false);
        assert_eq!(left.get(), None);
    }
}

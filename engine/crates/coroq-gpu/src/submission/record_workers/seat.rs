// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;

use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST,
    THREAD_PRIORITY_TIME_CRITICAL,
};

use crate::diag::turns::Turns;
use crate::platform::processors::{fast, usable};

const SEAT: &str = "COROQ_STREAM_PRIORITY";
const WAITED_FOR: &str = "COROQ_STREAM_DEMAND_PRIORITY";
const EIGHT_CORES: usize = 16;
const ROOM_FROM: usize = 24;

thread_local! {
    static SEATED: Cell<i32> = const { Cell::new(0) };
}

fn seat_of(asked: &str) -> i32 {
    asked.trim().parse().ok().filter(|seat| (-1..=THREAD_PRIORITY_HIGHEST).contains(seat)).unwrap_or(0)
}

fn waited_for_of(asked: &str, [fast, all]: [usize; 2]) -> Option<i32> {
    match asked.trim() {
        "0" => None,
        "2" => Some(THREAD_PRIORITY_HIGHEST),
        "15" => Some(THREAD_PRIORITY_TIME_CRITICAL),
        "" if fast >= EIGHT_CORES && all < ROOM_FROM => Some(THREAD_PRIORITY_TIME_CRITICAL),
        _ => Some(THREAD_PRIORITY_ABOVE_NORMAL),
    }
}

fn asked() -> (i32, Option<i32>) {
    static ASKED: OnceLock<(i32, Option<i32>)> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let read = |switch| std::env::var(switch).unwrap_or_default();
        let (seat, waited_for) = (seat_of(&read(SEAT)), waited_for_of(&read(WAITED_FOR), [fast(), usable()]));
        tracing::info!(
            target: "coroq_gpu::host",
            seat,
            ?waited_for,
            "deferred list recording: the priority of the stream workers ({SEAT}: -1 to 2, 0 unless asked), and of one a \
             submission waits for, until its list is done ({WAITED_FOR}: 0 as the others, 1, 2, or 15; unset, 15 where \
             the fast cores have {EIGHT_CORES} logical processors or more and all of them fewer than {ROOM_FROM}, 1 elsewhere)"
        );
        (seat, waited_for)
    })
}

pub(super) fn raises() -> bool {
    asked().1.is_some()
}

pub(super) fn waited_for() -> Option<i32> {
    static TURNS: Turns = Turns::of(WAITED_FOR);
    asked().1.map(|level| if TURNS.on() { level } else { THREAD_PRIORITY_ABOVE_NORMAL })
}

fn settle_on(seat: i32) -> Option<i32> {
    if SEATED.replace(seat) == seat {
        return None;
    }
    unsafe { SetThreadPriority(GetCurrentThread(), seat) };
    Some(seat)
}

pub(super) fn settle() -> Option<i32> {
    static TURNS: Turns = Turns::of(SEAT);
    let (seat, _) = asked();
    settle_on(if seat != 0 && TURNS.on() { seat } else { 0 })
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};

    use super::{seat_of, settle_on, waited_for_of};
    use crate::submission::record_workers::{RAISABLE, drain_ended, raise_to, register, seated};

    fn now() -> i32 {
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    fn on_a_thread(does: impl FnOnce() + Send) {
        std::thread::scope(|threads| {
            threads.spawn(does);
        });
    }

    #[test]
    fn nothing_changes_unless_a_priority_is_asked() {
        assert_eq!(["", "0", "3", "15", "high"].map(seat_of), [0; 5]);
        assert_eq!([" 2 ", "1", "-1"].map(seat_of), [2, 1, -1]);
        for all in [4, 16, 32] {
            let waited_for = |asked| waited_for_of(asked, [all, all]);
            assert_eq!(["1", "7", "on"].map(waited_for), [Some(1); 3]);
            assert_eq!(["0", "2", " 15 "].map(waited_for), [None, Some(2), Some(15)]);
        }
    }

    #[test]
    fn the_one_waited_for_goes_before_the_title_on_eight_cores_that_the_game_fills() {
        let waited_for = |processors| waited_for_of("", processors);
        assert_eq!([[16, 16], [16, 20], [20, 20]].map(waited_for), [Some(15); 3]);
        assert_eq!([[12, 12], [12, 20], [16, 24], [16, 32], [32, 32]].map(waited_for), [Some(1); 5]);
    }

    #[test]
    fn a_worker_takes_its_seat_once_and_leaves_it() {
        on_a_thread(|| {
            assert_eq!((settle_on(0), now()), (None, 0));
            assert_eq!((settle_on(2), now()), (Some(2), 2));
            assert_eq!((settle_on(2), now()), (None, 2));
            assert_eq!((settle_on(0), now()), (Some(0), 0));
        });
    }

    #[test]
    fn a_worker_a_submission_waits_for_goes_first_until_its_list_is_done() {
        const SLOT: usize = RAISABLE - 1;
        on_a_thread(|| {
            register(SLOT);
            for (seat, level) in [(0, 1), (0, 15), (2, 15), (0, 2)] {
                seated(SLOT, settle_on(seat));
                raise_to(SLOT, level);
                assert_eq!(now(), level);
                drain_ended();
                assert_eq!(now(), seat);
                drain_ended();
                assert_eq!(now(), seat);
            }
            seated(SLOT, settle_on(2));
            raise_to(SLOT, 1);
            assert_eq!(now(), 2, "a worker already above is left where it is");
        });
    }
}

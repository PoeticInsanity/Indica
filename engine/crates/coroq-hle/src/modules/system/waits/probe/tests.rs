// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};

use super::*;

#[test]
fn the_usual_budget_follows_the_processors_and_the_one_asked_for_its_turn() {
    let of = |value, processors: usize| Budget::of(value, || processors);
    let alone = || unreachable!("nothing to compare");
    let usual = [of("", 8), of("auto", 12), of("", 16), of("0", 16), of("", 24), of("auto", 32), of("50", 24)];
    assert_eq!(usual.map(|budget| budget.us(alone)), [0, 0, 0, 0, 50, 50, 50]);
    let asked = [("0", 0), ("15", 15), ("900", 200), ("long", 0)];
    assert_eq!(asked.map(|(value, _)| of(value, 24).us(|| None)), asked.map(|(_, us)| us));
    let turns = |value| [0, 1, 2, 3, 4, 5].map(|turn| of(value, 24).us(|| Some(turn)));
    assert_eq!(turns("0"), [0, 50, 0, 50, 0, 50], "the other turn is what everyone has");
    assert_eq!(turns("0/5/10/50"), [0, 5, 10, 50, 0, 5]);
    assert_eq!(turns("0/ 5 /auto"), [0, 5, 50, 0, 5, 50]);
    assert_eq!(of("0/5/10/50", 24).us(|| None), 0, "without turns the first one alone counts");
    assert_eq!([0, 1].map(|turn| of("50", 12).us(|| Some(turn))), [50, 0], "few cores have none to compare it with");
}

#[test]
fn the_title_s_waits_stay_windows_own_where_nothing_ever_asks() {
    let of = |value| Budget::of(value, || 24);
    assert!(!of("0").ever(false) && of("0").ever(true));
    assert!(!of("0/5").ever(false) && of("0/5").ever(true));
    assert!(of("").ever(false) && of("15").ever(false));
    assert!(!Budget::of("", || 16).ever(true) && !Budget::of("0/0", || 24).ever(true));
}

fn waited(us: u32, ms: u32, ready_after: u32) -> (u32, Vec<u32>) {
    let calls = RefCell::new(Vec::new());
    let status = wait(us, ms, false, |timeout| {
        calls.borrow_mut().push(timeout);
        if timeout != 0 || calls.borrow().len() as u32 > ready_after { WAIT_OBJECT_0 } else { WAIT_TIMEOUT }
    });
    (status, calls.into_inner())
}

#[test]
fn a_wait_asks_for_as_long_as_its_budget_then_sleeps_once() {
    assert_eq!(waited(0, 1000, 0), (WAIT_OBJECT_0, vec![1000]), "no budget: one call, Windows' own");
    assert_eq!(waited(200, INFINITE, 2), (WAIT_OBJECT_0, vec![0, 0, 0]), "ready while it asks");
    let (status, calls) = waited(20, INFINITE, u32::MAX);
    assert_eq!((status, calls.last()), (WAIT_OBJECT_0, Some(&INFINITE)));
    assert!(calls.len() >= 2 && calls[..calls.len() - 1].iter().all(|&timeout| timeout == 0));
}

#[test]
fn it_asks_once_a_microsecond_and_never_past_its_budget() {
    let (clock, asked) = (Cell::new(0u64), Cell::new(0u32));
    let elapsed = || {
        clock.set(clock.get() + 100);
        Duration::from_nanos(clock.get())
    };
    let check = || {
        asked.set(asked.get() + 1);
        WAIT_TIMEOUT
    };
    assert_eq!(poll(15, elapsed, check), None);
    assert!((13..=15).contains(&asked.get()) && clock.get() <= 15_100, "{} asks in {} ns", asked.get(), clock.get());
}

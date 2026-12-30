// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use super::super::{Pending, Queue, REQUESTED};
use super::*;

fn program(key: &str) -> Arc<Pending> {
    Arc::new(Pending { key: key.to_owned(), ..Pending::new(Vec::new(), None) })
}

fn taken(queue: &mut Queue, undispatched: usize) -> Option<String> {
    let p = queue.pop_background(undispatched)?;
    p.queue_state.store(super::super::MAKING, Relaxed);
    queue.ahead_now += 1;
    Some(p.key.clone())
}

fn run(pace: &mut Pace, from: Instant, halves: std::ops::Range<u32>, ms: f32) -> Vec<usize> {
    halves.map(|half| pace.sample(from + Duration::from_millis(500) * half, Some(ms))).collect()
}

#[test]
fn a_number_a_list_or_nothing_is_read_and_a_word_that_is_neither_turns_it_off() {
    assert_eq!(levels(Some("0, 1,4,all")), [0, 1, 4, FREE]);
    assert_eq!(levels(Some(" 2 ")), [2]);
    for nothing in [None, Some(""), Some("  "), Some("on"), Some("1,,4"), Some("-1")] {
        assert!(levels(nothing).is_empty(), "{nothing:?}");
    }
    let four = [0, 1, 4, FREE];
    assert_eq!([Some(0), Some(1), Some(6), Some(7), None].map(|turn| of_turn(&four, turn)), [0, 1, 4, FREE, FREE]);
    assert_eq!(of_turn(&[], Some(3)), FREE);
}

#[test]
fn the_limit_holds_while_the_card_waits_and_goes_two_seconds_at_a_time_once_it_does_not() {
    let from = Instant::now();
    let mut pace = Pace::of(1, 8);
    assert_eq!(run(&mut pace, from, 0..4, 3.0), [FREE, 1, 1, 1], "one half second of waiting is not enough");
    let flows = run(&mut pace, from, 4..20, 0.1);
    assert_eq!(flows[..4], [1, 1, 1, 2]);
    assert_eq!([flows[7], flows[11], flows[15]], [4, 8, FREE]);
    assert_eq!(run(&mut pace, from, 20..22, 0.7), [FREE; 2], "neither waiting nor flowing changes nothing");
    assert_eq!(run(&mut pace, from, 22..24, 1.0), [FREE, 1]);
    assert_eq!(pace.sample(from + Duration::from_secs(12), None), FREE, "a card nobody measures holds nothing");
}

#[test]
fn a_limit_that_does_not_help_is_let_go_and_tried_again_later() {
    let from = Instant::now();
    let mut pace = Pace::of(0, 32);
    let all = run(&mut pace, from, 0..90, 8.0);
    assert_eq!(all[0], FREE);
    assert!(all[1..41].iter().all(|&level| level == 0), "held for {NO_HELP:?}: {all:?}");
    assert!(all[41..81].iter().all(|&level| level == FREE), "then free for {RESPITE:?}: {all:?}");
    assert_eq!(all[81..84], [FREE, 0, 0]);
}

#[test]
fn only_what_no_run_dispatched_is_held_back_and_a_dispatch_takes_its_own_to_the_front() {
    let mut queue = Queue::new();
    let [slow, first, second, near, drawn] = ["slow", "first", "second", "near", "drawn"].map(program);
    assert!(queue.push_ahead_slow(&slow, 4_000) && queue.push_ahead(&first) && queue.push_ahead(&second));
    assert!(Queue::push_background(&mut queue.nearby, &near) && queue.push_behind(&drawn));
    assert_eq!(taken(&mut queue, 0), Some("near".to_owned()));
    assert_eq!(taken(&mut queue, 1), None, "one is being made already");
    assert_eq!(taken(&mut queue, 0), None);
    assert!(queue.has_work() && !queue.none_behind(), "they stay where they are");
    let behind = queue.pop_within(|| 8, || 8).map(|(p, ahead)| (p.key.clone(), ahead));
    assert_eq!(behind, Some(("slow".to_owned(), true)), "no limit in this process");
    assert_eq!(queue.push(&second, REQUESTED), Some(true));
    assert_eq!(queue.pop_requested().map(|p| p.key.clone()), Some("second".to_owned()));
    assert_eq!(taken(&mut queue, 3), Some("first".to_owned()), "the one asked for is not made twice");
    let behind = queue.pop_behind(|| 8).map(|p| p.key.clone());
    assert_eq!(behind, Some("drawn".to_owned()), "those drawn before have no limit of ours");
    drawn.queue_state.store(super::super::MAKING, Relaxed);
    assert!(!queue.none_behind(), "some are being made");
    queue.ahead_now = 0;
    assert!(queue.none_behind());
    assert!(queue.push_ahead(&program("last")) && !queue.none_behind());
}

#[test]
fn the_time_under_a_limit_is_counted_from_change_to_change() {
    let from = Instant::now();
    let at = |s| from + Duration::from_secs(s);
    let mut course = Course::begins(from, 1, 8);
    assert!(!course.goes_to(at(5), FREE));
    assert_eq!(course.held(at(5)), Duration::ZERO);
    assert!(course.goes_to(at(10), 0) && course.goes_to(at(20), 4) && !course.goes_to(at(25), 4));
    assert_eq!(course.held(at(30)), Duration::from_secs(20));
    assert!(course.goes_to(at(30), FREE));
    assert_eq!(course.held(at(99)), Duration::from_secs(20));
}

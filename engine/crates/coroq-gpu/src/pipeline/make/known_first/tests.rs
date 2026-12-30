// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::sync::Arc;

use super::super::{NOT_QUEUED, Pending, QUEUED, cards, start, wait_until_all_made};
use super::*;
use crate::pipeline::blobs;
use crate::pipeline::manifest::DRAWN_FILE;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

#[test]
fn it_is_off_unless_it_is_asked_for_and_never_waits_without_end() {
    assert_eq!([None, Some(""), Some("0"), Some("0.5"), Some("on"), Some("NaN"), Some("-3")].map(asked), [None; 7]);
    let asked = |value| asked(Some(value)).map(|a| (a.most.as_secs_f64(), a.slow_ones));
    let always = [MOST.as_secs_f64(), 2.5, 120.0, 120.0].map(|most| Some((most, 0)));
    assert_eq!([" 1 ", "2.5", "600", "inf"].map(asked), always);
    assert_eq!(["slow", " SLOW"].map(asked), [Some((MOST.as_secs_f64(), SLOW_ONES_THAT_TELL)); 2]);
}

#[test]
fn the_time_allowed_begins_once_the_others_are_made() {
    let began = Instant::now();
    let at = |s: u64| began + Duration::from_secs(s);
    let mut queued = Queued { known: 3_000, others_made_at: 500, alone_since: None };
    let most = Duration::from_secs(20);
    assert!(![(499, 0), (499, 90), (500, 100), (900, 119)].iter().any(|&(made, s)| queued.may_be_left(most, made, at(s))));
    assert!(queued.may_be_left(most, 901, at(120)));
}

fn drawn_by(program: &str) -> Arc<Pending> {
    let vertex = cards::program(program.to_owned(), "vertex", b"no console program", OnceLock::new());
    Arc::new(Pending::new(vec![Arc::new(vertex)], Some(Arc::default())))
}

fn alone(name: &str, value: &str) -> bool {
    if is_the_child() {
        crate::host::install_warp();
        return true;
    }
    in_a_process_with(module_path!(), name, true, &[(SWITCH, value)]);
    false
}

fn held_with(known: &Arc<Pending>) -> PathBuf {
    let root = std::env::temp_dir().join(format!("coroq-known-first-{}", std::process::id()));
    let folder = root.join("series-s");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join(DRAWN_FILE), &known.key).expect("those drawn here");
    blobs::use_pipeline_cache(folder);
    HOLD.store(true, Ordering::SeqCst);
    assert!(drawn::claim_for_later(known));
    root
}

fn waited_for(p: &Pending) -> bool {
    let [finished, queued] = [p.finished(), p.queue_state.load(Ordering::Relaxed) != NOT_QUEUED];
    assert_eq!(finished, queued, "{}", p.key);
    finished
}

fn the_world_is_asked_for_during_the_hold() -> bool {
    let [listed, known, unknown] = ["00000000000000a1", "00000000000000a2", "00000000000000a3"].map(drawn_by);
    let root = held_with(&known);
    assert!(![&listed, &unknown].into_iter().any(drawn::claim_for_later));
    start(&listed, QUEUED);
    LISTED_QUEUED.store(true, Ordering::SeqCst);
    wait_until_all_made();
    assert_eq!([&listed, &unknown].map(|p| waited_for(p)), [true, false]);
    assert_eq!(WAITING.load(Ordering::Relaxed), 0);
    assert_eq!(drawn::queued(), !HOLD.load(Ordering::SeqCst));
    let _ = std::fs::remove_dir_all(root);
    waited_for(&known)
}

#[test]
fn the_world_waits_for_those_drawn_before_when_it_is_asked_for_during_the_menus_hold() {
    if alone("the_world_waits_for_those_drawn_before_when_it_is_asked_for_during_the_menus_hold", "1") {
        assert!(the_world_is_asked_for_during_the_hold());
    }
}

#[test]
fn without_it_the_world_begins_before_they_are_even_queued() {
    if alone("without_it_the_world_begins_before_they_are_even_queued", "0") {
        assert!(!the_world_is_asked_for_during_the_hold());
    }
}

fn one_made_in(took: Duration) {
    let began = slow::began().earlier(took);
    slow::after(began, "a worker", "00000000000000b1", None, std::iter::empty(), true, false);
}

#[test]
fn asked_for_the_slow_ones_only_the_world_waits_once_enough_took_a_second() {
    if alone("asked_for_the_slow_ones_only_the_world_waits_once_enough_took_a_second", "slow") {
        (0..SLOW_ONES_THAT_TELL).for_each(|_| one_made_in(slow::SLOW));
        assert_eq!(slow_so_far(), SLOW_ONES_THAT_TELL);
        assert!(the_world_is_asked_for_during_the_hold());
    }
}

#[test]
fn asked_for_the_slow_ones_only_the_world_begins_as_today_when_too_few_were_slow() {
    if alone("asked_for_the_slow_ones_only_the_world_begins_as_today_when_too_few_were_slow", "slow") {
        (1..SLOW_ONES_THAT_TELL).for_each(|_| one_made_in(slow::SLOW));
        (0..100).for_each(|_| one_made_in(slow::SLOW / 2));
        assert_eq!(slow_so_far(), SLOW_ONES_THAT_TELL - 1);
        assert!(!the_world_is_asked_for_during_the_hold());
        assert!(HOLD.load(Ordering::SeqCst));
    }
}

#[test]
fn a_list_still_being_read_is_waited_for_with_nothing_queued_yet() {
    if !alone("a_list_still_being_read_is_waited_for_with_nothing_queued_yet", "1") {
        return;
    }
    let known = drawn_by("00000000000000a2");
    let root = held_with(&known);
    let list = std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(400));
        LISTED_QUEUED.store(true, Ordering::SeqCst);
    });
    assert_eq!(WAITING.load(Ordering::Relaxed), 0);
    wait_until_all_made();
    assert!(waited_for(&known) && !HOLD.load(Ordering::SeqCst));
    list.join().expect("the list");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn one_that_takes_too_long_is_left_to_the_worlds_load() {
    if !alone("one_that_takes_too_long_is_left_to_the_worlds_load", "2") {
        return;
    }
    let known = drawn_by("00000000000000a2");
    let root = held_with(&known);
    WAITING.fetch_add(1, Ordering::Relaxed);
    LISTED_QUEUED.store(true, Ordering::SeqCst);
    let others = std::thread::spawn(|| {
        while HOLD.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(100));
        FINISHED.fetch_add(1, Ordering::Relaxed);
    });
    let began = Instant::now();
    wait_until_all_made();
    assert!(began.elapsed() >= Duration::from_secs(2));
    assert!(waited_for(&known));
    assert_eq!(WAITING.load(Ordering::Relaxed), 1);
    others.join().expect("the others");
    let _ = std::fs::remove_dir_all(root);
}

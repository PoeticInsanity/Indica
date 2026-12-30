// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::Ordering::{Acquire, Relaxed};
use std::time::{Duration, Instant};

use super::{
    BeingMade, CLOSED, IN_PLAY, JOBS, Job, LEAST_DRAWS, Pending, Place, asked_in_play, first, goes, in_play, jobs, next_of,
    wait_for_those_asked, world,
};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, in_a_process_with, is_the_child};

fn job(draws: u32) -> Job {
    let pending = Arc::new(Pending::new(Vec::new(), None));
    pending.lists.draws.store(draws, Relaxed);
    Job { pending, shaders: Vec::new() }
}

#[test]
fn what_is_drawn_most_goes_first_then_what_was_asked_for_first() {
    for (draws, expected) in [
        (&[][..], None),
        (&[0, 0, 0], Some((0, 0))),
        (&[0, 16, 0], Some((1, 16))),
        (&[16, 40, 40, 17], Some((1, 40))),
    ] {
        assert_eq!(first(draws.iter().copied()), expected, "{draws:?}");
    }
}

#[test]
fn a_pipeline_not_drawn_yet_is_made_while_the_game_loads_or_has_nothing_to_wait_for() {
    for (drawn, idle, loading, short, expected) in [
        (0, true, false, false, true),
        (0, false, true, false, true),
        (0, false, false, false, false),
        (0, true, true, true, false),
        (16, true, false, true, true),
        (16, false, true, false, false),
    ] {
        assert_eq!(goes(drawn, idle, loading, || short), expected, "{drawn} {idle} {loading} {short}");
    }
}

#[test]
fn a_first_draw_asks_only_for_what_an_earlier_run_drew_and_reads_no_file_for_it() {
    for (known, expected) in [(false, vec![LEAST_DRAWS]), (true, vec![1, LEAST_DRAWS])] {
        let place = Place::default();
        place.known.store(known, Relaxed);
        let asked: Vec<u32> = (1..=2 * LEAST_DRAWS).filter(|_| place.drawn_asks()).collect();
        assert_eq!(asked, expected, "known {known}");
    }
}

#[test]
fn a_pipeline_drawn_before_it_is_known_is_asked_for_as_soon_as_it_is() {
    let place = Place::default();
    assert!(!place.known_after_a_draw(), "nothing drew it: its turn among those made ahead decides");
    assert!(place.drawn_asks(), "its first draw asks");
    let place = Place::default();
    assert!(!place.drawn_asks(), "nothing says yet that an earlier run drew it");
    assert!(place.known_after_a_draw(), "the draw that asked for nothing is made up for");
    for _ in 0..64 {
        let place = Place::default();
        let (known, drawn) = std::thread::scope(|s| {
            let drawn = s.spawn(|| place.drawn_asks());
            (place.known_after_a_draw(), drawn.join().expect("the draw"))
        });
        assert!(drawn || known, "one of the two asks, whichever comes first");
    }
}

#[test]
fn the_memory_is_measured_while_the_image_may_still_ask() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_memory_is_measured_while_the_image_may_still_ask", true);
    }
    let short = |answer: bool| {
        move || {
            assert!(JOBS.try_lock().is_ok(), "held while the memory is measured");
            answer
        }
    };
    let taken = |idle, loading, answer| next_of(idle, loading, short(answer)).map(|job| job.draws());
    assert_eq!(taken(true, true, false), None, "nothing waits");
    jobs().waiting.extend([job(0), job(16), job(0)]);
    assert_eq!(taken(false, true, false), None, "what is drawn waits for the pipelines asked for");
    assert_eq!(taken(true, false, true), Some(16), "whatever the memory");
    assert_eq!(taken(true, true, true), None, "nothing is made ahead while the memory is short");
    assert_eq!([taken(true, false, false), taken(false, true, false)], [Some(0); 2]);
    jobs().waiting.push(job(0));
    let meanwhile = || {
        jobs().waiting.push(job(20));
        false
    };
    assert!(next_of(false, true, meanwhile).is_none(), "what came meanwhile is judged too");
    assert_eq!(jobs().waiting.len(), 2);
}

const SHORT: Duration = Duration::from_millis(150);
const LONG: Duration = Duration::from_secs(60);

fn left_waiting_unfinished_and_in_the_world() -> (u32, usize, bool, bool) {
    let jobs = jobs();
    (jobs.left, jobs.waiting.len(), jobs.unfinished(), jobs.world)
}

#[test]
fn the_world_waits_for_what_is_asked_and_nothing_is_taken_after_it() {
    const NAME: &str = "the_world_waits_for_what_is_asked_and_nothing_is_taken_after_it";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    jobs().waiting.extend([job(0), job(0)]);
    let makes = std::thread::spawn(|| {
        for _ in 0..2 {
            let taken = next_of(true, true, || false).expect("one waits");
            let _being_made = BeingMade;
            std::thread::sleep(SHORT);
            assert!(!CLOSED.load(Acquire), "the world waits");
            drop(taken);
        }
    });
    let began = Instant::now();
    wait_for_those_asked(LONG, LONG, || false);
    assert!((2 * SHORT..LONG).contains(&began.elapsed()));
    makes.join().expect("both are made");
    assert_eq!(left_waiting_unfinished_and_in_the_world(), (0, 0, false, true));
    assert!(CLOSED.load(Acquire) && !jobs().take(job(0)), "one asked for later is left to the next start");
    assert_eq!(left_waiting_unfinished_and_in_the_world(), (1, 0, false, true));
}

#[test]
fn past_the_bound_the_rest_is_left_and_only_the_one_begun_is_waited_for() {
    const NAME: &str = "past_the_bound_the_rest_is_left_and_only_the_one_begun_is_waited_for";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    jobs().waiting.extend([job(0), job(0), job(0)]);
    let begun = next_of(true, true, || false).expect("one waits");
    let ends = std::thread::spawn(move || {
        let _being_made = BeingMade;
        while !CLOSED.load(Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!jobs().world, "the one begun still counts as made before the world");
        std::thread::sleep(SHORT);
        assert!(!jobs().take(begun), "one put off is not taken back");
    });
    let began = Instant::now();
    wait_for_those_asked(SHORT, LONG, || false);
    assert!((2 * SHORT..LONG).contains(&began.elapsed()));
    ends.join().expect("it ends");
    assert_eq!(left_waiting_unfinished_and_in_the_world(), (3, 0, false, true));
}

#[test]
fn one_that_never_ends_holds_the_world_no_longer_than_both_bounds() {
    const NAME: &str = "one_that_never_ends_holds_the_world_no_longer_than_both_bounds";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    jobs().waiting.push(job(0));
    let _stuck = next_of(true, true, || false).expect("one waits");
    let began = Instant::now();
    wait_for_those_asked(SHORT, SHORT, || false);
    assert!((2 * SHORT..LONG).contains(&began.elapsed()));
    assert_eq!(left_waiting_unfinished_and_in_the_world(), (0, 0, true, true));
}

#[test]
fn a_player_who_passes_over_the_wait_enters_the_world_with_what_is_made() {
    const NAME: &str = "a_player_who_passes_over_the_wait_enters_the_world_with_what_is_made";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    jobs().waiting.extend([job(0), job(0)]);
    let _begun = next_of(true, true, || false).expect("one waits");
    let began = Instant::now();
    wait_for_those_asked(LONG, LONG, || began.elapsed() > SHORT);
    assert!((SHORT..LONG).contains(&began.elapsed()));
    assert_eq!(left_waiting_unfinished_and_in_the_world(), (1, 0, true, true));
}

#[test]
fn a_draw_that_comes_first_ends_the_making_too() {
    const NAME: &str = "a_draw_that_comes_first_ends_the_making_too";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    jobs().waiting.push(job(0));
    world();
    assert_eq!(left_waiting_unfinished_and_in_the_world(), (1, 0, false, true));
    assert!(CLOSED.load(Acquire) && next_of(true, true, || false).is_none());
}

#[test]
fn they_are_made_during_the_game_only_when_asked() {
    const NAME: &str = "they_are_made_during_the_game_only_when_asked";
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[(IN_PLAY, "1")]);
    }
    assert!(in_play());
    let said = [None, Some(""), Some("0"), Some(" 1 "), Some("yes")].map(asked_in_play);
    assert_eq!(said, [false, false, false, true, false]);
}

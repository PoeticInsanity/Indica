// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use super::super::title::CLOSE;
use super::super::{a_card, played_by_a_process_of_its_own, role, the_card_traces, without_a_fault};
use super::two_lists::Shapes;
use super::*;
use structures::copied_sources::{counted_for_test, free_for_test, open_for_test};
use structures::recorded::place_of;

const HELD: &str = "COROQ_RT_COPY_SOURCES_HELD";
const COUNT: &str = "COROQ_RT_COPY_SOURCES_COUNTED";
const PINS: &str = "COROQ_RT_COMPACT_PREBUILT";

struct Case {
    role: &'static str,
    mode: u32,
    held: bool,
}

const CASES: [Case; 4] = [
    Case { role: "copy a shape whose name is built over before the copy is sent", mode: CLONE, held: true },
    Case { role: "compact a shape whose name is built over before the copy is sent", mode: COMPACT, held: true },
    Case { role: "copy a shape nothing holds", mode: CLONE, held: false },
    Case { role: "compact a shape nothing holds", mode: COMPACT, held: false },
];

fn case(role: &str) -> Option<&'static Case> {
    CASES.iter().find(|case| case.role == role)
}

pub(in super::super) fn switched(child: &mut std::process::Command, role: &str) {
    if let Some(case) = case(role) {
        child.env(HELD, if case.held { "1" } else { "0" }).env(COUNT, "1").env(PINS, "1");
    }
}

const SOURCE: usize = 0;
const COPY: usize = 1;
const OTHER: usize = 2;
const LATER: usize = 4;
const UNSENT: usize = 5;
const SHOWN: usize = 3;
const SOON: Duration = Duration::from_secs(10);

fn too_small() -> u64 {
    let at = structures::create_guest_allocation(0x100, |_| 0);
    assert_ne!(at, 0, "memory for a structure");
    at
}

fn until(what: &str, done: impl Fn() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < SOON, "not within {SOON:?}: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn list(shapes: &Shapes, n: usize, record: impl FnOnce(This)) -> This {
    let list = shapes.scene.opened(n);
    record(list);
    call(list, CLOSE, []);
    list
}

fn copied(shapes: &Shapes, n: usize, from: usize, to: usize, mode: u32) -> This {
    list(shapes, n, |list| structures::copy_structure(list as usize, shapes.at[to], shapes.at[from], mode))
}

fn traced(shapes: &Shapes, tracer: &Tracer) -> Vec<u8> {
    shapes.sent(&[list(shapes, 3, |list| shapes.placed(list, SHOWN))]);
    tracer.traced(shapes.top)
}

fn played(&Case { mode, held, .. }: &Case) {
    a_card();
    crate::submission::frame::pass_for_test(1);
    let (shapes, tracer) = (Shapes::under(too_small), Tracer::new(ACROSS));
    let source = shapes.at[SOURCE];
    shapes.sent(&[list(&shapes, 0, |list| shapes.built_as(list, SOURCE, SOURCE, 1, COMPACTABLE | TRACED_FAST))]);
    let place = place_of(source).expect("the source stands");
    until("let go by the list that built it", || !structures::compaction::pinned(source));

    let copy = copied(&shapes, 0, SOURCE, COPY, mode);
    assert!(structures::compaction::pinned(source), "the source of a copy is not compacted");
    let over = list(&shapes, 1, |list| shapes.built(list, SOURCE, 3));
    assert_ne!(place_of(source), Some(place), "too large for the place of the one before");
    if !held {
        until("free while the copy is still to run, since nothing holds it", || free_for_test(place));
    }
    let other = list(&shapes, 2, |list| shapes.built(list, OTHER, 1));
    assert_eq!(place_of(shapes.at[OTHER]) == Some(place), !held, "the place of the source while its copy is still to run");
    assert_eq!((counted_for_test(), open_for_test()), ([0; 4], 1));
    shapes.sent(&[other]);
    shapes.sent(&[copy]);
    shapes.sent(&[over]);
    let given = u64::from(!held);
    assert_eq!((counted_for_test(), open_for_test()), ([1, 1, given, given], 0));
    until("not pinned once the list of the copy has run", || !structures::compaction::pinned(source));
    if held {
        until("free once the list of the copy has run", || free_for_test(place));
    }
    shapes.sent(&[list(&shapes, 1, |list| shapes.built(list, LATER, 1))]);
    let later = place_of(shapes.at[LATER]).expect("the later shape stands");
    assert_eq!(later == place, held, "the first place that is free");

    copied(&shapes, 0, LATER, UNSENT, CLONE);
    shapes.sent(&[list(&shapes, 1, |list| shapes.built(list, LATER, 3))]);
    if held {
        assert!(!free_for_test(later), "held by a list that is still to be sent");
    }
    assert_eq!(open_for_test(), 1);
    call(shapes.scene.opened(0), CLOSE, []);
    until("free once the list of the copy is reset", || free_for_test(later));
    assert_eq!((counted_for_test(), open_for_test()), ([1, 1, given, given], 0), "a copy that is never sent");

    let now = traced(&shapes, &tracer);
    shapes.sent(&[list(&shapes, 2, |list| shapes.built_as(list, COPY, SOURCE, 1, TRACED_FAST))]);
    let whole = traced(&shapes, &tracer);
    let met = whole.as_chunks::<RAY_BYTES>().0.iter().map(End::read).filter(|end| end.hit && end.instance == COPY as u32);
    assert!(met.count() > RAYS / 32, "rays meet the copy");
    let (_, elsewhere) = unlike(&whole, &now);
    println!("{} rays end elsewhere on the copy", elsewhere.len());
    assert_eq!(elsewhere.is_empty(), held, "the copy is the shape its source was");

    shapes.sent(&[copied(&shapes, 0, OTHER, COPY, CLONE)]);
    assert_eq!((counted_for_test(), open_for_test()), ([2, 1, given, given], 0), "a source that stands");
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn a_copy_takes_the_structure_its_source_was_whatever_is_built_before_it_runs() {
    const TEST: &str = "rays::copied::a_copy_takes_the_structure_its_source_was_whatever_is_built_before_it_runs";
    if let Some((role, _)) = role() {
        return played(case(&role).expect("a case"));
    }
    if !the_card_traces() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("coroq-copied-{}", std::process::id()));
    for Case { role, held, .. } in CASES {
        let text = played_by_a_process_of_its_own(TEST, role, &folder);
        without_a_fault(&text);
        let said = format!("copies=1 ended=1 given={0} written={0} held={held}", u8::from(!held));
        assert!(text.contains(&said), "{role}: the log says {said}");
    }
    std::fs::remove_dir_all(&folder).expect("the test's own folder");
}

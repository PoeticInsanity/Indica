// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use super::super::title::{CLOSE, device};
use super::super::{a_card, played_by_a_process_of_its_own, role, the_card_traces, without_a_fault};
use super::two_lists::Shapes;
use super::*;
use crate::submission::list::host_list;
use structures::recorded::{bottoms_of, place_of, shown_at};

const EMPTIED: &str = "empty the list that builds a top level again before it is sent";
const GIVEN_UP: &str = "give up the list that builds a top level again";

const SLOT: u64 = 24;
const SPARE: usize = 5;
const TRIES: usize = 400;

fn shown(top: u64, slot: u64) {
    const STRUCTURE: u32 = 11;
    let view = [0, STRUCTURE, 0x1688, 0, top as u32, (top >> 32) as u32, 0, 0, 0, 0];
    call(device(), 18, [0, at(&view), slot]);
}

fn placed(shapes: &Shapes, n: usize, count: usize) -> This {
    let list = shapes.scene.opened(n);
    shapes.placed(list, count);
    call(list, CLOSE, []);
    list
}

fn another(shapes: &Shapes) -> This {
    let list = shapes.scene.opened(3);
    shapes.built(list, SPARE, 1);
    call(list, CLOSE, []);
    list
}

fn until(shapes: &Shapes, what: &str, done: impl Fn() -> bool) {
    for _ in 0..TRIES {
        if done() {
            return;
        }
        shapes.sent(&[another(shapes)]);
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("not yet after {TRIES} submissions: {what}");
}

fn played(given_up: bool) {
    a_card();
    crate::submission::frame::pass_for_test(1);
    let shapes = Shapes::new();
    let slot = shapes.scene.view(SLOT);
    assert!(crate::submission::descriptor::heap(shapes.scene.views).host().is_some(), "the title's view heap");
    shown(shapes.top, slot);
    let list = shapes.scene.opened(0);
    (0..4).for_each(|shape| shapes.built(list, shape, 1));
    shapes.placed(list, 4);
    call(list, CLOSE, []);
    shapes.sent(&[list]);
    until(&shapes, "the slot shows the top level", || shown_at(slot) == place_of(shapes.top));
    assert_eq!(shapes.met(), [0, 1, 2, 3]);

    let replaced = bottoms_of(shapes.top).expect("bottom levels");
    freed(shapes.at[3]);
    for _ in 0..2 {
        shapes.sent(&[placed(&shapes, 0, 3)]);
    }
    until(&shapes, "what a build that was sent replaces is let go", || !replaced());
    assert_eq!(shapes.met(), [0, 1, 2]);

    let named = bottoms_of(shapes.top).expect("bottom levels");
    freed(shapes.at[2]);
    let unsent = placed(&shapes, 1, 2);
    if given_up {
        let host = host_list(unsent).expect("a list");
        crate::host::list_fence::title_list_discarded(host);
        host.fence_number().given_up_for_test();
        shapes.sent(&[unsent, another(&shapes)]);
    }
    call(shapes.scene.opened(1), CLOSE, []);
    assert_eq!(shapes.met(), [0, 1, 2], "the card has the top level of the last build that was sent");

    let picks = shapes.scene.opened(2);
    assert!(structures::heap_structures(host_list(picks).expect("a list"), "picks from the view heap"));
    freed(shapes.top);
    assert!(named(), "a list that picks the top level from the view heap is still to be sent");
    shapes.built(picks, SPARE, 1);
    call(picks, CLOSE, []);
    shapes.sent(&[picks]);
    shown(0, slot);
    until(&shapes, "the bottom levels go once that list has run", || !named());
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn a_top_level_keeps_its_bottom_levels_when_the_list_that_builds_it_again_is_never_sent() {
    const TEST: &str = "rays::unsent_top::a_top_level_keeps_its_bottom_levels_when_the_list_that_builds_it_again_is_never_sent";
    if let Some((role, _)) = role() {
        return played(role == GIVEN_UP);
    }
    if !the_card_traces() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("coroq-unsent-top-{}", std::process::id()));
    for role in [EMPTIED, GIVEN_UP] {
        without_a_fault(&played_by_a_process_of_its_own(TEST, role, &folder));
    }
    std::fs::remove_dir_all(&folder).expect("the test's own folder");
}

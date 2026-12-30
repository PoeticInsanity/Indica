// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::hash::{DefaultHasher, Hash, Hasher};

use super::*;
use crate::host::landed_slots;
use crate::submission::descriptor::{self, dynamic_slots_counted};
use crate::submission::draw::drops;

const FED: &str = "draw with every slot, given back by their thread";
const HELPED: &str = "draw with few slots while their thread is starved";
const ALONE: &str = "draw with few slots while their thread is starved, and give none back";
const FRAMES: u64 = 40;
const FEW: u32 = 1024;
const PICTURES: &str = "pictures: ";
const LEFT_OUT: &str = "left out of its picture";

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if role == ALONE {
        child.env("COROQ_SLOTS_ON_DEMAND", "0");
    }
}

fn seen(scene: &Scene) -> u64 {
    let mut hasher = DefaultHasher::new();
    texels(scene.picture).hash(&mut hasher);
    hasher.finish()
}

fn drawn(starved: bool) {
    a_card();
    let scene = Scene::new(Has::Nothing);
    scene.filled();
    assert!(crate::host::idle());
    crate::pipeline::wait_until_all_made();
    let slots = descriptor::heap(scene.views).host().expect("a heap of views on the card");
    if starved {
        assert!(slots.dynamic(slots.free_for_test() - FEW).is_some());
        landed_slots::starve_for_test(true);
    }
    scene.recorded(1);
    let drawn = |frame: u64| {
        scene.recorded(frame + 1);
        scene.sent(frame);
        scene.presented();
        seen(&scene)
    };
    let pictures: Vec<u64> = (1..=FRAMES).map(drawn).collect();
    println!("\n{PICTURES}{pictures:016x?}");
    println!(
        "left out: {}; {:?} counted, {} slots free, {} batches owed",
        drops::since_the_last_line(),
        dynamic_slots_counted(),
        slots.free_for_test(),
        landed_slots::owed_for_test(),
    );
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn no_draw_is_left_out_while_the_thread_that_gives_slots_back_is_starved() {
    const TEST: &str = "starved::no_draw_is_left_out_while_the_thread_that_gives_slots_back_is_starved";
    if let Some((role, _)) = role() {
        return drawn(role != FED);
    }
    let folder = std::env::temp_dir().join(format!("coroq-starved-{}", std::process::id()));
    let told = [FED, HELPED, ALONE].map(|role| played_by_a_process_of_its_own(TEST, role, &folder));
    std::fs::remove_dir_all(&folder).expect("the folder without replacements");
    told.iter().for_each(|told| without_a_fault(told));
    let [fed, helped, alone] = told.each_ref().map(|told| {
        let pictures = told.lines().find_map(|line| line.strip_prefix(PICTURES)).expect("the pictures");
        (pictures, told.contains(LEFT_OUT))
    });
    assert!(!fed.1 && fed.0.split(", ").count() == FRAMES as usize);
    assert_eq!(helped, fed, "the threads that draw give the slots back themselves");
    assert!(alone.1 && alone.0 != fed.0, "without that, the slots run out and draws are left out");
}

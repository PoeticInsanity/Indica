// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::diag::turns::of_a_replay;
use crate::host::middle::kept_for_test;

const TURNS: &str = "COROQ_TURNS";

const ALL_AGAIN: &str = "draw each image again, what comes out the same as well";
const LEFT_OUT: &str = "draw each image again, without what comes out the same";
const LEVELS_ALONE: &str = "draw each image again, its levels made of what may not come out the same";
const SHARES: &str = "draw each image again, what comes out the same sharing its memory";
const IN_TURNS: &str = "draw each image again, what comes out the same left out of every other one";
const BOTH_WAYS: &str = "draw each image again, one of them half without what comes out the same";
const ONE_DRAWS: &str = "draw each image again, without the draws that come out the same";
const TWO_DRAW_ONCE: &str = "draw each image once, two programs drawing onto each texture";
const TWO_DRAW: &str = "draw each image again, one of the two programs that draw onto each texture comes out the same";
const TWO_STORE: &str = "draw each image again, one of the two programs that store into each texture comes out the same";
pub(super) const DRAWN_ALIKE: [&str; 2] = [ONE_DRAWS, TWO_DRAW];
pub(super) const BOTH_DRAW: [&str; 2] = [TWO_DRAW_ONCE, TWO_DRAW];

const HALF_AND_HALF: u64 = 5;
const ROWS_REDUCED: u64 = 8;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    child.env_remove(TURNS);
    if [ALL_AGAIN, LEFT_OUT, LEVELS_ALONE, SHARES, IN_TURNS, BOTH_WAYS, ONE_DRAWS, TWO_DRAW, TWO_STORE].contains(&role) {
        child.env(SWITCH, "price");
    }
    if [IN_TURNS, BOTH_WAYS].contains(&role) {
        child.env(TURNS, "COROQ_MIDDLE_IMAGE_ALIKE:1f");
    }
}

const LEAVES_OUT: u32 = 0;
const GOES_AGAIN: u32 = 1;

struct Reduced {
    base: Moving,
    reducing: This,
    targets: This,
    apart: [This; 2],
}

impl Reduced {
    fn new() -> Reduced {
        let base = Moving::made(STORES | TARGET);
        let targets = descriptor_heap(2, 2, false);
        for turn in 0..2 {
            drawn_view(base.turned(turn)[1], slots(targets) + turn * DRAWN_VIEW);
        }
        let from = allocator(DRAWS);
        Reduced { base, reducing: compute_pipeline(&copying_program()), targets, apart: [from, list(DRAWS, from)] }
    }

    fn begins_anew(&self, list: This, image: u64) {
        let [shown, stored] = self.base.turned(image);
        turned(list, shown, STORED, READ);
        turned(list, stored, READ, DRAWN);
        call(list, 52, [slots(self.targets) + image % 2 * DRAWN_VIEW, at(&[0.5f32, 0.25, 0.75, 1.0]), 0, 0]);
        turned(list, stored, DRAWN, STORED);
    }

    fn averaged(&self, list: This, image: u64) {
        let [_, stored] = self.base.turned(image);
        self.base.averaged(list, image, START as u64 + CONSTANTS);
        turned(list, stored, STORED, READ);
        turned(list, stored, READ, STORED);
        call(list, 25, [self.reducing as u64]);
        call(list, 35, [0, self.base.table(image)]);
        call(list, 14, [u64::from(SIDE / 8), ROWS_REDUCED / 8, 1]);
    }

    fn recorded(&self, role: &str, list: This, image: u64) {
        let in_two = role == BOTH_WAYS && image == HALF_AND_HALF;
        let begins = if in_two {
            let [from, apart] = self.apart;
            call(apart, 10, [from as u64, 0]);
            apart
        } else {
            list
        };
        match role {
            IN_TURNS => of_a_replay(image as u32),
            BOTH_WAYS => of_a_replay(if in_two { GOES_AGAIN } else { LEAVES_OUT }),
            _ => {}
        }
        self.begins_anew(begins, image);
        if in_two {
            call(begins, CLOSE, []);
            call(self.base.images.queue, 10, [1, at(&[begins])]);
            of_a_replay(LEAVES_OUT);
        }
        self.averaged(list, image);
    }
}

fn reduced(role: &str) {
    let scene = Reduced::new();
    crate::pipeline::wait_until_all_made();
    let [averaging, reducing] = [scene.base.averaging, scene.reducing]
        .map(|pipeline| crate::pipeline::program_hashes(pipeline).next().expect("a program").to_owned());
    assert_ne!(averaging, reducing);
    if [LEFT_OUT, SHARES, IN_TURNS, BOTH_WAYS, TWO_STORE].contains(&role) {
        kept_for_test(&averaging, "clouds");
    }
    if ![ONCE, ALL_AGAIN, TWO_STORE].contains(&role) {
        kept_for_test(&reducing, "levels");
    }
    SHARED_FOR_TEST.store(role == SHARES, Ordering::Relaxed);
    scene.base.begun();
    let said = |image: u64| {
        let [_, stored] = scene.base.turned(image);
        println!("image {image} ends with sums {:016x}", summed(texels(stored).into_iter()));
    };
    scene.base.images.all(|list, image| scene.recorded(role, list, image), said);
    crate::host::host().expect("a card").log_messages();
}

fn left_out(told: &str, passes: &str) -> u64 {
    told.matches(&format!("; what comes out the same in both left out of {passes}")).count() as u64
}

const ALL_THREE: &str = "1 of 1 images, 3.0 passes in each: 1.0 for the clouds and the air, 2.0 levels and clears that go with them";

#[test]
fn what_comes_out_the_same_is_left_out_with_its_clears_and_its_levels() {
    if let Some((role, _)) = role() {
        reduced(&role);
        return;
    }
    let test = "alike::what_comes_out_the_same_is_left_out_with_its_clears_and_its_levels";
    let told = told_by(test, [ONCE, ALL_AGAIN, LEFT_OUT, LEVELS_ALONE, SHARES]);
    let [once, again, without, levels_alone, shares] = told.each_ref().map(|told| ends(told));
    assert_eq!(once.len(), ONE_AT_A_TIME as usize + 1);
    assert!(once.windows(2).all(|two| two[0] != two[1]), "nothing moves: {once:?}");
    assert!(once.iter().zip(&again).all(|(once, again)| once != again), "going again changes nothing: {again:?}");
    assert_eq!(without, once);
    assert_eq!([&levels_alone, &shares], [&again; 2], "these are not known to come out the same, or not kept");
    let every = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, every, every - 2, every, every], "two textures to learn");
    assert_eq!(told.each_ref().map(|told| left_out(told, ALL_THREE)), [0, 0, IMAGES - 2, 0, 0]);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn what_comes_out_the_same_goes_again_while_it_is_not_its_turn() {
    if let Some((role, _)) = role() {
        reduced(&role);
        return;
    }
    let test = "alike::what_comes_out_the_same_goes_again_while_it_is_not_its_turn";
    let told = told_by(test, [ONCE, ALL_AGAIN, IN_TURNS, BOTH_WAYS]);
    let [once, again, in_turns, both_ways] = told.each_ref().map(|told| ends(told));
    assert_eq!((in_turns[0], both_ways), (again[0], once), "the first goes again, and none goes half and half");
    assert!(in_turns[1..].iter().zip(&again[1..]).all(|(in_turns, again)| in_turns != again), "{in_turns:?}");
    let every = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, every, every - 1, every - 3]);
    assert_eq!([&told[2], &told[3]].map(|told| left_out(told, ALL_THREE)), [IMAGES / 2 - 1, IMAGES - 3]);
    assert_eq!(left_out(&told[2], "0 of 1 images, 0.0 passes in each (COROQ_MIDDLE_IMAGE_ALIKE)"), IMAGES / 2);
    assert!(told[3].contains(" 1 as a program that runs again stores where one of the title's image only does"));
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn draws_that_come_out_the_same_are_left_out_with_their_clears() {
    if let Some((role, _)) = role() {
        drawn_onto(&role);
        return;
    }
    let told = told_by("alike::draws_that_come_out_the_same_are_left_out_with_their_clears", [ONCE, ONE_DRAWS]);
    let [once, without] = told.each_ref().map(|told| ends(told));
    assert_eq!((once.len(), &without), (ONE_AT_A_TIME as usize + 1, &once));
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES + 1]);
    let each = "1 of 1 images, 4.0 passes in each: 2.0 for the clouds and the air, 2.0 levels and clears that go with them";
    assert_eq!(told.each_ref().map(|told| left_out(told, each)), [0, IMAGES]);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn a_texture_that_another_program_fills_as_well_is_filled_again_by_both() {
    if let Some((role, _)) = role() {
        if role == TWO_STORE { reduced(&role) } else { drawn_onto(&role) }
        return;
    }
    let test = "alike::a_texture_that_another_program_fills_as_well_is_filled_again_by_both";
    let told = told_by(test, [TWO_DRAW_ONCE, TWO_DRAW, TWO_STORE]);
    let [once, again, _] = told.each_ref().map(|told| ends(told));
    assert_eq!(once.len(), ONE_AT_A_TIME as usize + 1);
    assert!(once.windows(2).all(|two| two[0] != two[1]), "nothing moves: {once:?}");
    assert_eq!(again, once);
    let every = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, every - 1, every - 2], "each texture is learnt once");
    let learnt = |told: &String| told.matches(" is filled by another program as well").count();
    assert_eq!(told.each_ref().map(learnt), [0, 2, 2]);
    let goes_without = |told: &String| [" for the clouds and the air", " clears that go with them"].iter().any(|kind| told.contains(kind));
    assert_eq!(told.each_ref().map(goes_without), [false; 3], "nothing is left out of the images drawn again");
    told.iter().for_each(|told| without_a_fault(told));
}

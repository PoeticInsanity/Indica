// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const KEEPS: &str = "COROQ_MIDDLE_IMAGE_KEEPS";

const ALL_AGAIN: &str = "draw each image again, all of it";
const LAMPS_KEPT: &str = "draw each image again, the shadows of its lamps kept";
const SUN_KEPT: &str = "draw each image again, the shadows of its sun kept";
const LAMPS_MOVE: &str = "draw each image again, the shadows of its lamps kept, something moves";
const LAMPS_KEPT_ANYWAY: &str = "draw each image again, the shadows of its lamps kept, whatever moves";
const SHAPES_KEPT: &str = "draw each image again, the shapes its rays meet kept";
const A_BODY_GOES_ON: &str = "draw each image again, the shapes its rays meet kept, a body goes on";
const SHAPES_KEPT_ANYWAY: &str = "draw each image again, the shapes its rays meet kept, whatever moves";
const SHAPES_IN_ONE_GO: &str = "draw each image again, the shapes its rays meet kept, their calls recorded in one go";
const ONCE_AS_ON_AN_ARC: &str = "draw each image once, its shapes updated as on an Arc card";
const IN_ONE_GO_AS_ON_AN_ARC: &str =
    "draw each image again, the shapes its rays meet kept, updated as on an Arc card, their calls recorded in one go";
const UPDATES: &str = "COROQ_ARC_RT_UPDATES";
const FROM_ITS_OWN_LIST: &str = "starts from a structure of its own list or of a list already sent to the card";
const A_STEP: f64 = 0.01;

const WITH_SHADOWS: [&str; 6] = [ONCE, ALL_AGAIN, LAMPS_KEPT, SUN_KEPT, LAMPS_MOVE, LAMPS_KEPT_ANYWAY];

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    child.env_remove(KEEPS);
    if [ONCE_AS_ON_AN_ARC, IN_ONE_GO_AS_ON_AN_ARC].contains(&role) {
        child.env(UPDATES, "1");
    }
    let keeps = match role {
        ALL_AGAIN => "",
        LAMPS_KEPT | LAMPS_MOVE => "lamps",
        SUN_KEPT => "sun",
        LAMPS_KEPT_ANYWAY => "lamps,moving",
        SHAPES_KEPT | A_BODY_GOES_ON | SHAPES_IN_ONE_GO | IN_ONE_GO_AS_ON_AN_ARC => "rays",
        SHAPES_KEPT_ANYWAY => "rays,moving",
        _ => return,
    };
    child.env(SWITCH, if something_moves(role) { "moved" } else { "price" }).env(KEEPS, keeps);
    if [SHAPES_IN_ONE_GO, IN_ONE_GO_AS_ON_AN_ARC].contains(&role) {
        child.env(rays::one_lot::SWITCH, "1");
    }
}

fn something_moves(role: &str) -> bool {
    [LAMPS_MOVE, LAMPS_KEPT_ANYWAY, A_BODY_GOES_ON, SHAPES_KEPT_ANYWAY].contains(&role)
}

pub(super) fn begins(role: &str) {
    if something_moves(role) {
        crate::host::middle::MOVES_FOR_TEST.set(|_, _| Vec::new()).expect("set once");
        crate::host::middle::WIDEST_STEP_FOR_TEST.set(A_STEP).expect("set once");
    }
    if [A_BODY_GOES_ON, SHAPES_KEPT_ANYWAY].contains(&role) {
        crate::host::middle::BODIES_GO_ON_FOR_TEST.set(()).expect("set once");
    }
}

fn shadowed(role: &str, height: u32) {
    let scene = Drawing::onto(role, height);
    crate::pipeline::wait_until_all_made();
    let program = crate::pipeline::program_hashes(scene.drawing).last().expect("a program").to_owned();
    crate::host::middle::kept_for_test(&program, "shadows");
    begins(role);
    scene.begun();
    let said = |image: u64| {
        let [first, second] = scene.pair.map(|texture| summed(texels(texture).into_iter()));
        println!("image {image} ends with sums {first:016x} and texels {second:016x}");
    };
    scene.images.all(|list, image| scene.recorded(list, image), said);
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn shadows_are_kept_where_nothing_moves() {
    if let Some((role, _)) = role() {
        shadowed(&role, SIDE);
        return;
    }
    let told = told_by("shorter::shadows_are_kept_where_nothing_moves", WITH_SHADOWS);
    let [once, again, kept, suns, moves, anyway] = told.each_ref().map(|told| ends(told));
    assert_eq!(once.len(), ONE_AT_A_TIME as usize + 1);
    assert_eq!([&kept, &anyway], [&once; 2]);
    assert!(once.iter().zip(&again).all(|(once, again)| once != again), "{again:?}");
    assert_eq!([&suns, &moves], [&again; 2]);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn the_shadows_of_the_sun_are_known_by_their_four_slices() {
    if let Some((role, _)) = role() {
        shadowed(&role, 4 * SIDE);
        return;
    }
    let told = told_by("shorter::the_shadows_of_the_sun_are_known_by_their_four_slices", [ONCE, SUN_KEPT, LAMPS_KEPT, ALL_AGAIN]);
    let [once, suns, lamps, again] = told.each_ref().map(|told| ends(told));
    assert_eq!([&suns, &lamps], [&once, &again]);
    assert!(once.iter().zip(&again).all(|(once, again)| once != again), "{again:?}");
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES + 1, IMAGES + 1, IMAGES + 1]);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn the_rays_meet_the_same_shapes_when_these_are_kept_and_no_body_goes_on() {
    if let Some((role, folder)) = role() {
        traced(&role, &folder);
        return;
    }
    let alike = (0..tries(Has::Rays)).any(|_| {
        let of = |[once, others @ ..]: [&Path; 4]| {
            let alike = |other, image| rays::traced_alike(once, other, image) == rays::Ends::Alike;
            (1..=ONE_AT_A_TIME).chain([IMAGES]).all(|image| others.into_iter().all(|other| alike(other, image)))
        };
        let test = "shorter::the_rays_meet_the_same_shapes_when_these_are_kept_and_no_body_goes_on";
        let (told, alike) = told_and_kept(test, [ONCE, SHAPES_KEPT, A_BODY_GOES_ON, SHAPES_KEPT_ANYWAY], of);
        assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES, IMAGES, IMAGES]);
        let said = |what: &str| told.each_ref().map(|told| told.matches(what).count() as u64);
        assert_eq!(said("; 1 images took more over, "), [0, IMAGES, IMAGES, IMAGES]);
        assert_eq!(said(" 0 lists of shapes for the rays left out"), [0, 0, IMAGES, 0], "built again only for a body that goes on");
        assert_eq!(said("; the shapes and the skins of the title's image kept in 0 of 1 images"), [0, 0, IMAGES, 0]);
        told.iter().for_each(|told| without_a_fault(told));
        alike
    });
    assert!(alike, "the rays end elsewhere");
}

fn meet_the_same_in_one_go(test: &str, roles: [&str; 2]) {
    if let Some((role, folder)) = role() {
        traced(&role, &folder);
        return;
    }
    let alike = (0..tries(Has::Rays)).any(|_| {
        let of = |[once, again]: [&Path; 2]| {
            (1..=ONE_AT_A_TIME).chain([IMAGES]).all(|image| rays::traced_alike(once, again, image) == rays::Ends::Alike)
        };
        let (told, alike) = told_and_kept(&format!("shorter::{test}"), roles, of);
        assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES]);
        let left_out = |n: u64| told[1].matches(&format!(" {n} lists of shapes for the rays left out")).count() as u64;
        let lists = [0, 1, 2, 3].map(left_out);
        if told[1].contains(FROM_ITS_OWN_LIST) {
            assert_eq!([lists[0], lists.iter().sum()], [0, IMAGES], "an update made a full build begins another list: {lists:?}");
        } else {
            assert_eq!(lists, [0, IMAGES - 1, 1, 0], "one list, and one for what is built behind a top level");
        }
        told.iter().for_each(|told| without_a_fault(told));
        alike
    });
    assert!(alike, "the rays end elsewhere");
}

#[test]
fn the_rays_meet_the_same_shapes_when_the_calls_for_them_are_recorded_in_one_go() {
    let test = "the_rays_meet_the_same_shapes_when_the_calls_for_them_are_recorded_in_one_go";
    meet_the_same_in_one_go(test, [ONCE, SHAPES_IN_ONE_GO]);
}

#[test]
fn the_rays_meet_the_same_shapes_when_these_are_updated_as_on_an_arc_card() {
    let test = "the_rays_meet_the_same_shapes_when_these_are_updated_as_on_an_arc_card";
    meet_the_same_in_one_go(test, [ONCE_AS_ON_AN_ARC, IN_ONE_GO_AS_ON_AN_ARC]);
}

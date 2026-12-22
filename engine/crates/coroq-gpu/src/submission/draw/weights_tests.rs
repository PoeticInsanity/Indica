// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use coroq_shader::emit::emulated::samples::Pixels;

use super::canvas_for_test::*;
use super::title_for_test::{in_a_process_of_its_own, is_the_child};
use crate::pipeline::host::emulated::tests::Programs;

const WEIGHTS_SLACK: f32 = 1.0 / 1024.0;
const RED: usize = 0;
const SHADE: usize = 2;

#[test]
fn a_fallback_gives_what_the_cards_weights_give() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_fallback_gives_what_the_cards_weights_give", true);
    }
    crate::host::install_warp();
    let mut canvas = Canvas::of(Pixels::Weights);
    let mut like = |what: &str, bits: &[Draw], native: &[Draw], fallback: &[Draw], shade: usize| {
        let [plain, card, ours] = [bits, native, fallback].map(|draws| canvas.drawn(draws));
        assert_eq!(card.unlike(&ours)[1], 0, "{what}: another depth");
        let float = |p: &Picture, at: usize, col: usize| f32::from_bits(p.colour[4 * at + col]);
        let apart = |p: &Picture, at: usize| (float(p, at, shade) - float(&plain, at, RED)).abs();
        let triangle = |at: usize| card.colour[4 * at + 3];
        let all = 0..card.depth.len();
        let missed: Vec<usize> = all.clone().filter(|&at| apart(&card, at) > WEIGHTS_SLACK).collect();
        let bent: HashSet<u32> = missed.iter().map(|&at| triangle(at)).collect();
        let (mut own, mut furthest) = (0.0f32, 0.0f32);
        for at in all {
            assert_eq!(triangle(at), ours.colour[4 * at + 3], "{what}: other corners at {at}");
            own = own.max(apart(&ours, at));
            if !bent.contains(&triangle(at)) {
                furthest = (0..3).map(|col| (float(&card, at, col) - float(&ours, at, col)).abs()).fold(furthest, f32::max);
            }
        }
        println!(
            "{what}: {} covered; ours at most {own:e} from the card's own interpolation, which its weights miss in {} pixels \
             of {} triangles, and at most {furthest:e} from its weights in the other triangles",
            card.covered(),
            missed.len(),
            bent.len()
        );
        assert!(card.covered() > 200 && furthest <= WEIGHTS_SLACK && own <= WEIGHTS_SLACK, "{what}: {furthest} {own}");
    };
    for (pixel, shade) in [(Pixels::Weights, SHADE), (Pixels::Sums, RED)] {
        let (own, bits) = (strip(pixel), strip(Pixels::Bits));
        let what = format!("a strip, {pixel:?}");
        like(&what, &strips(bits.native()), &strips(own.native()), &strips(own.without_weights()), shade);
    }
    for (what, mesh, columns) in SHAPES {
        let (own, bits) = (programs(mesh, Pixels::Sums), programs(mesh, Pixels::Bits));
        let draw = |pipeline| [groups(pipeline, constants(7, 3, columns), 60)];
        like(what, &draw(bits.native()), &draw(own.native()), &draw(own.without_weights()), RED);
    }
}

#[test]
fn a_pixel_program_that_needs_no_weight_keeps_its_pixels() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_pixel_program_that_needs_no_weight_keeps_its_pixels", true);
    }
    crate::host::install_warp();
    for pixel in [Pixels::Unread, Pixels::Thrown] {
        let mut canvas = Canvas::of(pixel);
        let own = strip(pixel);
        let covered = same(&mut canvas, "a strip", &strips(own.native()), &strips(own.without_weights()));
        println!("a strip, {pixel:?}: the same pixels, {covered} covered");
        for (what, mesh, columns) in SHAPES {
            let own = programs(mesh, pixel);
            let draw = |pipeline| [groups(pipeline, constants(7, 3, columns), 60)];
            let covered = same(&mut canvas, what, &draw(own.native()), &draw(own.without_weights()));
            println!("{what}, {pixel:?}: the same pixels, {covered} covered");
            assert!(covered > 200);
        }
    }
}

#[test]
fn a_card_without_weights_draws_the_same_pictures() {
    if !is_the_child() {
        return the_same_pictures_on(&["a380", "a750"], module_path!(), "a_card_without_weights_draws_the_same_pictures");
    }
    crate::host::install_warp();
    let simulated = says_its_card();
    let made = |programs: &Programs, pixel| match (simulated, pixel) {
        (true, _) => programs.chosen(),
        (false, Pixels::Weights | Pixels::Sums) => programs.without_weights(),
        (false, _) => programs.native(),
    };
    for pixel in [Pixels::Bits, Pixels::Blended, Pixels::Weights, Pixels::Unread, Pixels::Thrown, Pixels::Sums] {
        let mut canvas = Canvas::of(pixel);
        canvas.told(&format!("a strip, {pixel:?}"), &strips(made(&strip(pixel), pixel)));
        for (what, mesh, columns) in SHAPES.into_iter().filter(|_| !pixel.wants_corners()) {
            let pipeline = made(&programs(mesh, pixel), pixel);
            let draws = [7, 90].map(|many| groups(pipeline, constants(many, 3, columns), many));
            canvas.told(&format!("{what}, {pixel:?}"), &draws);
        }
    }
}

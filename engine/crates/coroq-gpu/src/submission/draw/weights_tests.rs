// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use coroq_shader::emit::emulated::samples::Pixels;

use super::canvas_for_test::*;
use super::title_for_test::is_the_child;
use crate::pipeline::host::emulated::tests::{Programs, install_the_card};

const WEIGHTS_SLACK: f32 = 1.0 / 1024.0;
const CARD_SLACK: f32 = 1.0 / 128.0;
const COLUMNS: [(usize, usize); 3] = [(0, 0), (1, 1), (2, 2)];
const SHADE: [(usize, usize); 1] = [(2, 0)];

#[test]
fn a_fallback_gives_what_the_cards_weights_give() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "a_fallback_gives_what_the_cards_weights_give");
    }
    install_the_card();
    let mut canvas = Canvas::of(Pixels::Weights);
    let mut like = |what: &str, drawn: [&[Draw]; 4], shades: &[(usize, usize)]| {
        let [plain, summed, card, ours] = drawn.map(|draws| canvas.drawn(draws));
        assert_eq!(card.unlike(&ours)[1], 0, "{what}: another depth");
        let float = |p: &Picture, at: usize, col: usize| f32::from_bits(p.colour[4 * at + col]);
        let apart = |p: &Picture, at: usize, shades: &[(usize, usize)]| {
            shades.iter().map(|&(col, of)| (float(p, at, col) - float(&plain, at, of)).abs()).fold(0.0, f32::max)
        };
        let triangle = |at: usize| card.colour[4 * at + 3];
        let all = 0..card.depth.len();
        let missed: Vec<usize> = all.clone().filter(|&at| apart(&summed, at, &COLUMNS) > WEIGHTS_SLACK).collect();
        let bent: HashSet<u32> = missed.iter().map(|&at| triangle(at)).collect();
        let (mut own, mut furthest) = (0.0f32, 0.0f32);
        for at in all {
            assert_eq!(triangle(at), ours.colour[4 * at + 3], "{what}: other corners at {at}");
            own = own.max(apart(&ours, at, shades));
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
        assert!(card.covered() > 200 && furthest <= CARD_SLACK && own <= WEIGHTS_SLACK, "{what}: {furthest} {own}");
    };
    for (pixel, shades) in [(Pixels::Weights, &SHADE[..]), (Pixels::Sums, &COLUMNS[..])] {
        let [own, bits, sums] = [pixel, Pixels::Bits, Pixels::Sums].map(strip);
        let [bits, sums, native, fallback] = [bits.native(), sums.native(), own.native(), own.emulated()].map(strips);
        like(&format!("a strip, {pixel:?}"), [&bits, &sums, &native, &fallback], shades);
        for (what, mesh, columns) in SHAPES {
            let [own, bits, sums] = [pixel, Pixels::Bits, Pixels::Sums].map(|pixel| programs(mesh, pixel));
            for fallback in [own.emulated(), own.without_weights()] {
                let drawn = [bits.native(), sums.native(), own.native(), fallback];
                let drawn = drawn.map(|pipeline| [groups(pipeline, constants(7, 3, columns), 60)]);
                like(&format!("{what}, {pixel:?}"), drawn.each_ref().map(|draws| &draws[..]), shades);
            }
        }
    }
}

#[test]
fn a_pixel_program_that_needs_no_weight_keeps_its_pixels() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "a_pixel_program_that_needs_no_weight_keeps_its_pixels");
    }
    install_the_card();
    for pixel in [Pixels::Unread, Pixels::Thrown] {
        let mut canvas = Canvas::of(pixel);
        let own = strip(pixel);
        let covered = same(&mut canvas, "a strip", &strips(own.native()), &strips(own.emulated()));
        println!("a strip, {pixel:?}: the same pixels, {covered} covered");
        for (what, mesh, columns) in SHAPES {
            let own = programs(mesh, pixel);
            let draw = |pipeline| [groups(pipeline, constants(7, 3, columns), 60)];
            for fallback in [own.emulated(), own.without_weights()] {
                let covered = same(&mut canvas, what, &draw(own.native()), &draw(fallback));
                println!("{what}, {pixel:?}: the same pixels, {covered} covered");
                assert!(covered > 200);
            }
        }
    }
}

#[test]
fn a_mesh_program_drawn_as_vertices_keeps_the_cards_weights() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "a_mesh_program_drawn_as_vertices_keeps_the_cards_weights");
    }
    install_the_card();
    for pixel in [Pixels::Bits, Pixels::Blended, Pixels::Weights, Pixels::Sums, Pixels::Thrown] {
        let mut canvas = Canvas::of(pixel);
        for (what, mesh, columns) in SHAPES {
            let own = programs(mesh, pixel);
            let draw = |pipeline| [groups(pipeline, constants(7, 3, columns), 60)];
            let covered = same(&mut canvas, what, &draw(own.native()), &draw(own.without_meshes()));
            println!("{what}, {pixel:?}, its mesh program alone: the same pixels, {covered} covered");
            assert!(covered > 200);
        }
    }
}

#[test]
fn a_card_without_weights_draws_the_same_pictures() {
    if !is_the_child() {
        return the_same_pictures_on(&["a380", "a750"], module_path!(), "a_card_without_weights_draws_the_same_pictures");
    }
    install_the_card();
    let simulated = says_its_card();
    let made = |programs: &Programs, pixel| match (simulated, pixel) {
        (true, _) => programs.chosen(),
        (false, Pixels::Weights | Pixels::Sums) => programs.without_weights(),
        (false, _) => programs.native(),
    };
    for pixel in [Pixels::Bits, Pixels::Blended, Pixels::Weights, Pixels::Unread, Pixels::Thrown, Pixels::Sums] {
        let mut canvas = Canvas::of(pixel);
        canvas.told(&format!("a strip, {pixel:?}"), &strips(made(&strip(pixel), pixel)));
        for (what, mesh, columns) in SHAPES {
            let pipeline = made(&programs(mesh, pixel), pixel);
            let draws = [7, 90].map(|many| groups(pipeline, constants(many, 3, columns), many));
            canvas.told(&format!("{what}, {pixel:?}"), &draws);
        }
    }
}

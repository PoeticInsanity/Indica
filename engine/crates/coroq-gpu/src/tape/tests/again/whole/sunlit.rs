// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::tape::tests::prepass::{BOTH_SIDES, GREATER_OR_EQUAL, made_of, pair, rasterizer};

pub(super) const BY_THE_TITLE: &str = "show each image under a sun, and the whole one half a step on";
const AGAIN: &str = "show each image under a sun and the one in the middle, its shadows drawn again";
const KEPT: &str = "show each image under a sun and the one in the middle, its shadows kept";
const KEPT_ANYWAY: &str = "show each image under a sun and the one in the middle, its shadows kept whatever moves";
const STANDS_AGAIN: &str = "show each image under a sun while only the camera moves, its shadows drawn again";
const STANDS_KEPT: &str = "show each image under a sun while only the camera moves, its shadows kept";

const SLICE: u32 = 1024;
const SLICES: u32 = 4;
const SUNS_EYE: u64 = 0x1400;
const SUNS_READ: u64 = 0x1800;
const SUNS_READ_BYTES: u64 = 0x300;
const SUNS_CARDS: u64 = 0x3000;
const R32_TYPELESS: u32 = 39;
const R32: u32 = 41;
const ALWAYS: u32 = 8;
const KEEP: u32 = 1;
const MAP: u32 = 44;
const ONE_SHOWN: [u32; 7] = [0, 0, 1 | 1 << 24, 0, 0, 0, 0];
const ONE_CAMERA_ONE_CARD: [u32; 8] = [0, 0, 2 | 1 << 24, 1 << 24, 0, 0, 1 << 16 | 282, 18];
pub(super) const OF_ONE_THING: [u32; 9] = [0, 0, 3 | 1 << 24, 2 << 24, 0, 0, 1 << 16 | 282, 18, 2 << 16 | 78];

pub(super) fn is_lit(role: &str) -> bool {
    [BY_THE_TITLE, AGAIN, KEPT, KEPT_ANYWAY, STANDS_AGAIN, STANDS_KEPT].contains(&role)
}

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    let keeps = match role {
        AGAIN | STANDS_AGAIN => "",
        KEPT | STANDS_KEPT => "sun",
        KEPT_ANYWAY => "sun,moving",
        _ => return,
    };
    child.env(SWITCH, "1").env("COROQ_MIDDLE_IMAGE_KEEPS", keeps);
}

pub(super) fn found_in_the_map(from_the_eye: u32) -> Vec<u32> {
    const GIVEN: u32 = 40;
    const TURN: u32 = 44;
    const SCALE: u32 = 56;
    const OFFSET: u32 = 60;
    const PART: u32 = 41;
    let column = |c: u32| {
        let to = MAP + c;
        let part = |n: u32| [v_mul(PART, TURN + 4 * n + c, from_the_eye + n), v_add(to, v(to), PART)].concat();
        [v_mul(to, TURN + c, from_the_eye), part(1), part(2), v_mul(to, SCALE + c, to), v_add(to, OFFSET + c, to)].concat()
    };
    let given = [(TURN, 0x00), (TURN + 4, 0x10), (TURN + 8, 0x20), (SCALE, 0x90), (OFFSET, 0xD0)];
    [
        s_load4(GIVEN, 8, 64),
        given.into_iter().flat_map(|(to, offset)| s_buffer_load4(to, GIVEN, offset)).collect(),
        (0..3).flat_map(column).collect(),
    ]
    .concat()
}

pub(super) fn told_of_it(colour: u32) -> [u32; 4] {
    [MAP, MAP + 1, MAP + 2, colour]
}

pub(super) fn shaded() -> Vec<u8> {
    let code = [
        (0..4).flat_map(|channel| interpolate(4 + channel, 0, channel)).collect(),
        v_to_integer(8, 4),
        v_to_integer(9, 5),
        s_mov(4, 0),
        s_mov(5, number(0)),
        s_load8(8, 4, 0),
        image_load(12, 8, 8),
        v_mul(13, HALF, 7),
        v_is_below(6, v(12)),
        v_where_it_is(7, 13, v(7)),
        v_mov(9, ONE),
        export(COLOUR, [7, 7, 7, 9]),
        vec![END],
    ]
    .concat();
    seen(&code, &[PIXEL_TABLE], &[view(program::SRV, 0, 2, 0)])
}

pub(super) fn map_shown(list: This, table: u64) {
    crate::submission::tablefill::filled(table, at(&ONE_SHOWN));
    call(list, 36, [2, table]);
}

pub(super) struct Sun {
    pub(super) all_stands: bool,
    map: This,
    target: u64,
    casting: This,
}

impl Sun {
    pub(super) fn new(role: &str) -> Sun {
        let map = committed(&shaped([SLICE, SLICES * SLICE, 1], 1, R32_TYPELESS, DEPTH));
        let target = slots(descriptor_heap(3, 1, false));
        call(device(), 21, [map as u64, at(&[D32, 3, 0, 0, 0, 0]), target]);
        let (vertex, pixel) = (placed_corners(Placed::FromTheSun), coloured());
        let face = [pair(KEEP, KEEP), pair(KEEP, ALWAYS)];
        let with_a_pixel_stage = crate::tape::tests::on_windows_own_software_card();
        let casting = [
            &[1, at(&vertex[..]), vertex.len() as u64][..],
            &if with_a_pixel_stage { [2, at(&pixel[..]), pixel.len() as u64] } else { [2, 0, 0] },
            &rasterizer(BOTH_SIDES),
            &[pair(11, 1), pair(1, GREATER_OR_EQUAL), pair(0, 0xffff), face[0], face[1], face[0], face[1]],
            &[pair(15, 0), 0, 0, 0, 0, pair(14, 3), pair(16, D32)],
        ];
        let casting = made_of(&casting.concat());
        crate::pipeline::wait_until_all_made();
        let program = crate::pipeline::program_hashes(casting).next().expect("a program").to_owned();
        crate::host::middle::kept_for_test(&program, "shadows");
        Sun { all_stands: [STANDS_AGAIN, STANDS_KEPT].contains(&role), map, target, casting }
    }

    pub(super) fn described(&self, memory: u64, thing: u64, slot: u64) {
        call(device(), 17, [at(&[memory + SUNS_READ, SUNS_READ_BYTES]), slot]);
        call(device(), 17, [at(&[memory + SUNS_EYE, 512]), slot + VIEW]);
        seen_card(memory + SUNS_CARDS + thing * CARD, slot + 2 * VIEW);
    }

    pub(super) fn map_described(&self, slot: u64) {
        call(device(), 18, [self.map as u64, at(&[R32, 4, 0x1688, 0, 0, 1, 0, 0, 0, 0]), slot]);
    }

    pub(super) fn begun(&self, list: This) {
        turned(list, self.map, COMMON, READ);
    }

    pub(super) fn told_of(&self, memory: u64, eye: &Eye, image: u64, cards: &[[[f32; 16]; 2]; THINGS]) {
        let (block, read) = eye.sun(image, SLICE.into());
        write(memory + SUNS_EYE, &block);
        write(memory + SUNS_READ, &read);
        write(memory + SUNS_CARDS, cards);
        written(memory + SUNS_EYE, (SUNS_CARDS - SUNS_EYE) as usize + size_of_val(cards));
    }

    pub(super) fn shaded_from(&self, list: This, models: [[u64; 2]; THINGS], table: impl Fn(u64) -> u64) {
        turned(list, self.map, READ, DEPTHS);
        cleared(list, self.target);
        call(list, 25, [self.casting as u64]);
        call(list, 20, [4]);
        call(list, 21, [1, at(&[0.0f32, 0.0, SLICE as f32, SLICE as f32, 0.0, 1.0])]);
        call(list, 22, [1, at(&[0u32, 0, SLICE, SLICE])]);
        call(list, 50, [0, 0, 0, at(&[self.target])]);
        for (n, [corners, many]) in models.into_iter().enumerate() {
            let table = table(n as u64) + 3 * VIEW;
            crate::submission::tablefill::filled(table, at(&ONE_CAMERA_ONE_CARD));
            call(list, 36, [0, table]);
            call(list, 44, [1, corners]);
            call(list, 12, [many, 1, 0, 0]);
        }
        turned(list, self.map, DEPTHS, READ);
    }
}

fn kept_in(told: &str, kept: bool) -> u64 {
    told.matches(&format!("the shadows of the title's image kept in {} of 1 images", u8::from(kept))).count() as u64
}

#[test]
fn the_shadows_an_image_in_the_middle_keeps_are_those_it_would_draw() {
    if let Some((role, folder)) = role() {
        played(&role, &folder);
        return;
    }
    let roles = [BY_THE_TITLE, AGAIN, KEPT, KEPT_ANYWAY, STANDS_AGAIN, STANDS_KEPT];
    let test = "whole::sunlit::the_shadows_an_image_in_the_middle_keeps_are_those_it_would_draw";
    let (told, seen) = told_and_kept(test, roles, |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let [title, again, kept, anyway, stands, stands_kept] = &seen;
    let middle = |of: &Shown, n: usize| of[n].get(1).cloned();
    let (mut lags, mut wrong) = (0.0f64, Vec::new());
    for n in 1..LAST as usize {
        let image = n as u64 + 1;
        let same = |one: &Shown, other: &Shown| middle(one, n) == middle(other, n) && one[n][0] == other[n][0];
        for (what, holds) in [("the shadows drawn again", same(again, kept)), ("the shadows kept", same(stands, stands_kept))] {
            if !holds {
                wrong.push(format!("image {image}: {what} end elsewhere"));
            }
        }
        let whole = middle(again, n).map(|again| apart(&again, &title[n][1]));
        let late = middle(anyway, n).zip(middle(again, n)).map(|(anyway, again)| apart(&anyway, &again));
        println!("image {image:2}: {whole:.3?} % apart from the whole one; {late:.3?} % with its shadows kept whatever moves");
        lags = lags.max(late.unwrap_or(0.0));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(lags > 0.0, "nothing casts a shadow that moves");
    let drawn = told.each_ref().map(|told| images_drawn_again(told));
    let counted = [2, 3, 5].map(|n: usize| [true, false].map(|kept| kept_in(&told[n], kept)));
    assert_eq!(counted, [[0, drawn[2]], [drawn[3], 0], [drawn[5], 0]], "{drawn:?}");
}

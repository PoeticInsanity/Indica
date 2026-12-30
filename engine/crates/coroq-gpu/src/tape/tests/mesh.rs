// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::program::code::*;
use super::program::{self, CBV, DESCRIPTOR, MESH, POSITION_ELEMENT, Parameter, Stage, TABLE, Used, WORDS};
use super::title::{SIDE, VARIED, at, call, command_signature, listed, pipeline, vertices, write};
use crate::device::object::{LIST, This};

const THREADS: u8 = 128;
const LANES: u32 = 32;
const CORNERS: usize = 4;
const TRIANGLES: u32 = 2;
const MESHLETS: usize = 2;
const DISPATCH_MESH: u32 = 10;
const NO_TRIANGLE: u32 = 1 << 31;
const NEXT_CORNERS: u32 = 1 << 10 | 2 << 20;

const DISPATCH: usize = 127;
const EXECUTE: usize = 59;
pub(super) const DIRECT: u16 = (LIST << 8 | DISPATCH) as u16;
pub(super) const INDIRECT: u16 = (LIST << 8 | EXECUTE) as u16;

pub(super) type Meshlets = [[f32; 4]; CORNERS * MESHLETS];

pub(super) fn meshlets(frame: u64) -> Meshlets {
    let bent = (frame % 7) as f32 * 0.05;
    std::array::from_fn(|n| {
        let (meshlet, right, up) = (n / CORNERS, (n % CORNERS / 2) as f32, (n % 2) as f32);
        [meshlet as f32 - 1.0 + right, 2.0 * up - 1.0, (n as f32 * 0.11 + bent) % 1.0, 0.9 - n as f32 * 0.1]
    })
}

pub(super) fn sized(constants: u64, moved: f32) {
    write(constants, &[moved * 0.25, 0.0, 0.0, 0.0]);
    write(constants + 16, &[CORNERS as u32, TRIANGLES, 0, 0]);
}

pub(super) fn mesh_program() -> Vec<u8> {
    let (moved, corners, triangles, wave, group) = (10, 28, 29, 4, 7);
    let code = [
        s_mov(16, 12),
        s_mov(17, number(0)),
        s_load4(20, 16, 0),
        s_buffer_load4(corners, 20, 16),
        raw_view(24, 8),
        v_lane(0),
        s_bits(wave, 3, 24, 4),
        s_is(wave, number(0)),
        s_skip_unless(3),
        s_shift_left(5, triangles, 12),
        s_or(M0, 5, corners),
        vec![ROOM_FOR_THEM],
        s_shift_left(6, wave, LANES.trailing_zeros()),
        v_add_integer(0, 6, 0),
        v_first_lane(group, 5),
        s_shift_right(group, group, 5),
        v_add_integer(1, group, 0),
        buffer_load4(8, 24, 1),
        v_shift_left(2, 0, 10),
        v_shift_left(3, 0, 20),
        v_add_integer(2, v(2), 0),
        v_add_integer(2, v(2), 3),
        s_mov_word(5, NEXT_CORNERS),
        v_add_integer(2, 5, 2),
        s_mov_word(5, NO_TRIANGLE),
        v_is_below(0, triangles),
        v_where_it_is(2, 2, 5),
        export(TRIANGLE, [2, 0, 0, 0]),
        v_add(8, moved, 8),
        v_add(9, moved + 1, 9),
        v_mov(12, number(0)),
        v_mov(13, ONE),
        export(POSITION, [8, 9, 12, 13]),
        export(PARAMETER, [10, 11, 12, 13]),
        vec![END],
    ]
    .concat();
    let stage = Stage {
        at: MESH,
        parameters: &[
            Parameter { kind: DESCRIPTOR, registers: 2, at: 0, slot: 1 },
            Parameter { kind: WORDS, registers: 2, at: 2, slot: 3 },
            Parameter { kind: TABLE, registers: 1, at: 4, slot: 4 },
        ],
        used: &[vertices(0, 1), Used { resource: CBV, root: TABLE, offset: 0, stride: 0, words: 4, at: 4, slot: 4 }],
        data: &[(0xc8, &[6, 1, 0, 0, 0, 0]), (0x188, &[1, 0, 0, 0]), (0x448, &[THREADS, 0, THREADS, 0, THREADS, 0, 0, 2])],
        code: &code,
    };
    program::container(&[stage], &[], &[POSITION_ELEMENT, VARIED])
}

pub(super) fn drawing_pipeline(pixel: &[u8]) -> This {
    const STAGE: u64 = 24;
    pipeline(&[], [(STAGE, &mesh_program()), (2, pixel)], false)
}

pub(super) fn one_drawn(list: This) {
    listed(list, DISPATCH, [1, 1, 1]);
}

pub(super) struct Meshes {
    drawing: This,
    asked: This,
}

impl Meshes {
    pub(super) fn new(pixel: &[u8]) -> Meshes {
        Meshes { drawing: drawing_pipeline(pixel), asked: command_signature(DISPATCH_MESH, 3) }
    }

    pub(super) fn begun(&self, list: This, moved: [f32; 2], meshlets: u64) {
        call(list, 25, [self.drawing as u64]);
        self.placed(list, moved, meshlets);
    }

    pub(super) fn placed(&self, list: This, moved: [f32; 2], meshlets: u64) {
        call(list, 44, [1, meshlets]);
        call(list, 40, [3, 2, at(&moved), 0]);
    }

    pub(super) fn as_the_card_says(&self, list: This, [groups, count]: [[u64; 2]; 2]) {
        listed(list, EXECUTE, [self.asked as u64, 1, groups[0], groups[1], count[0], count[1]]);
    }

    pub(super) fn drawn(&self, list: This, asked: [[u64; 2]; 2]) {
        let band = |from: u32, to: u32| call(list, 22, [1, at(&[0, from, SIDE, to])]);
        band(SIDE / 4 * 3, SIDE / 8 * 7);
        one_drawn(list);
        band(SIDE / 8 * 7, SIDE);
        self.as_the_card_says(list, asked);
    }
}

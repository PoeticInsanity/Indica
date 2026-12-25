// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::program::code::*;
use super::program::{self, CBV, COMPUTE, DESCRIPTOR, Element, POSITION_ELEMENT, Parameter, SRV, Stage, TABLE, UAV, Used, VERTEX, WORDS};
use super::title::*;
use crate::device::object::This;

const TABLES: u64 = 24;
const SHOWN: u64 = TABLES;
const SHAPING: u64 = TABLES + 2;
const COUNTED: u64 = TABLES + 4;

const LABEL: u64 = 0x2a0;
const ANSWERS: u64 = 0x8_0000;
const SHAPED: u64 = 0x9_0000;
const BY_THE_CARD: u64 = 0x1_0000;
const APART_LEN: u64 = 0x1_0000;

const CORNERS: u64 = 4;
const CORNER: u64 = 16;
const TWO_BY_TWO: u64 = 5;
const AT_LEAST: u64 = 7;
const STORES_IN_ORDER: u64 = 2;

const COPIED_THEN_READ: [u32; 4] = [0x200, 0x80, 0x400, 0x2];
const STORED_THEN_DRAWN: [u32; 4] = [0x80, 0x1, 0x10, 0x1];

fn shaping_program() -> Vec<u8> {
    let code = [
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load4(12, 8, 0),
        s_load4(16, 8, 32),
        s_buffer_load4(20, 12, 0),
        raw_view(24, 2),
        buffer_load4(4, 24, 0),
        v_add(4, 20, 4),
        v_mul(5, 4, 5),
        v_add(6, 5, 6),
        buffer_store4(4, 16, 0),
        vec![END],
    ]
    .concat();
    let of_the_table = |resource: u8, offset: u32, stride: u32| Used { resource, root: TABLE, offset, stride, words: 4, at: 0, slot: 0 };
    let corners = Used { resource: SRV, root: DESCRIPTOR, offset: 0, stride: 16, words: 4, at: 2, slot: 1 };
    let stage = Stage {
        at: COMPUTE,
        parameters: &[
            Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 },
            Parameter { kind: DESCRIPTOR, registers: 2, at: 2, slot: 1 },
            Parameter { kind: WORDS, registers: 2, at: 4, slot: 2 },
        ],
        used: &[of_the_table(CBV, 0, 0), of_the_table(UAV, 8, 16), corners],
        data: &[
            (0x24, &(6u32 << 1 | 1 << 7).to_le_bytes()),
            (0x28, &(CORNERS as u32).to_le_bytes()),
            (0x2c, &1u32.to_le_bytes()),
            (0x30, &1u32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[], &[])
}

fn fed_program() -> Vec<u8> {
    let code = [
        v_mov(8, number(0)),
        v_mov(9, ONE),
        export(POSITION, [4, 5, 8, 9]),
        export(PARAMETER, [6, 7, 8, 9]),
        vec![END],
    ]
    .concat();
    let stage = Stage {
        at: VERTEX,
        parameters: &[],
        used: &[],
        data: &[(0x24, &[6, 0, 0xf, 4, 0]), (0xc4, &[1, 0, 0, 0]), (0xc8, &[6, 1, 0, 0, 0, 0]), (0x188, &[1, 0, 0, 0])],
        code: &code,
    };
    program::container(&[stage], &[Element { name: "CORNER", value: 0, row: 0 }], &[POSITION_ELEMENT, VARIED])
}

fn fed_pipeline(pixel: &[u8]) -> This {
    const FLOATS: u64 = 2;
    let signature = b"the title's own words for a root signature";
    let root = made(device(), 16, &[0, at(signature), signature.len() as u64]);
    let input = [c"CORNER".as_ptr() as u64, FLOATS << 32, 0, 0];
    pipeline(&[0, root as u64, 12, at(&input), 1], [(1, &fed_program()), (2, pixel)], false)
}

fn placed_store(address: u64) -> ([u32; 14], [u32; 16]) {
    let (buffer, stored, bytes) = (1, 4, (CORNERS * CORNER) as u32);
    let resource = [buffer, 0, 0, 0, bytes, 0, 1, 1 | 1 << 16, 0, 1, 0, 1, stored, 0];
    let mut view = [0; 16];
    (view[1], view[4], view[5]) = (buffer, CORNERS as u32, CORNER as u32);
    (view[10], view[11]) = (address as u32, (address >> 32) as u32);
    (resource, view)
}

pub(super) struct Calls {
    apart: This,
    queries: This,
    kept: This,
    shaping: This,
    fed: This,
}

impl Calls {
    pub(super) fn new(scene: &Scene, pixel: &[u8]) -> Calls {
        let place = [1u32, 0, 0, 1, 1];
        let kept = made(device(), 127, &[at(&place), 0, at(&plane(SIDE, SIDE, 0)), 0, 0, 0, 1, at(&[RGBA8])]);
        let program = shaping_program();
        let shaping = [0, at(&program[..]), program.len() as u64];
        let calls = Calls {
            apart: placed(heap(APART_LEN), 0, &bytes(APART_LEN)),
            queries: made(device(), 39, &[at(&[0u32, 4, 0])]),
            kept,
            shaping: made(device(), 62, &[at(&shaping), 0, 0]),
            fed: fed_pipeline(pixel),
        };
        shown_view(kept, scene.view(SHOWN));
        shown_view(scene.history, scene.view(SHOWN + 1));
        for of_the_copied in [SHAPING, COUNTED, COUNTED + 1] {
            call(device(), 17, [at(&[address(calls.apart), 256]), scene.view(of_the_copied)]);
        }
        calls
    }

    pub(super) fn by_the_card(memory: u64) -> (usize, usize) {
        ((memory + SHAPED) as usize, (memory + SHAPED + BY_THE_CARD) as usize)
    }

    pub(super) fn described(&self, scene: &Scene, frame: u64) {
        let (resource, view) = placed_store(scene.memory + SHAPED);
        call(device(), 71, [at(&resource), at(&view), scene.view(SHAPING + 1)]);
        call(device(), 17, [at(&[scene.of_frame(frame) + MESHED, 256]), self.of_meshes(scene, frame)]);
    }

    pub(super) fn of_meshes(&self, scene: &Scene, frame: u64) -> u64 {
        scene.view(COUNTED + frame % 2)
    }

    pub(super) fn begun(&self, list: This) {
        turned(list, self.kept, COMMON, READ);
    }

    pub(super) fn waited(&self, scene: &Scene, list: This, frame: u64) {
        listed(list, 72, [scene.memory + LABEL, AT_LEAST, frame - 1, 0]);
    }

    pub(super) fn drawn(&self, scene: &Scene, list: This, frame: u64) {
        type Bounds = extern "system" fn(This, f32, f32);
        let bounds = unsafe { std::mem::transmute::<*const (), Bounds>((*list).table().add(70).read()) };
        let one_rate_for_all = [0u32; 2];
        call(list, 25, [self.fed as u64]);
        scene.table(list, 36, 2, scene.view(SHOWN), 0);
        call(list, 47, [at(&[scene.memory + INDICES, 6 | 57 << 32])]);
        call(list, 48, [0, 1, at(&[scene.memory + SHAPED, CORNERS * CORNER | CORNER << 32])]);
        call(list, 22, [1, at(&[0u32, SIDE / 16 * 5, SIDE, SIDE / 2])]);
        bounds(list, 0.0, 1.0);
        listed(list, 124, [frame % 2 * TWO_BY_TWO, at(&one_rate_for_all)]);
        call(list, 28, [self.queries as u64, 0, 0]);
        call(list, 13, [3, 1, 0, 0, 0]);
        call(list, 29, [self.queries as u64, 0, 0]);
        listed(list, 124, [0, at(&one_rate_for_all)]);
        call(list, 30, [self.queries as u64, 0, 0, 1, scene.buffer as u64, ANSWERS]);
    }

    pub(super) fn shaped(&self, scene: &Scene, list: This, frame: u64) {
        let from = scene.of_frame(frame);
        call(list, 15, [self.apart as u64, 0, scene.buffer as u64, from + MESHED - scene.memory, 64]);
        passed(list, COPIED_THEN_READ);
        call(list, 25, [self.shaping as u64]);
        scene.table(list, 35, 0, scene.view(SHAPING), 2);
        call(list, 43, [1, scene.corners(frame)]);
        call(list, 39, [2, 2, at(&[0.875f32, 0.125]), 0]);
        call(list, 14, [1, 1, 1]);
        call(list, 26, [1, at(&[STORES_IN_ORDER, 0, 0, 0])]);
        passed(list, STORED_THEN_DRAWN);
    }

    pub(super) fn ended(&self, scene: &Scene, list: This, frame: u64) {
        turned(list, scene.picture, READ, COPIED_FROM);
        turned(list, self.kept, READ, COPIED_INTO);
        listed(list, 84, [self.kept as u64, scene.picture as u64, 0]);
        let into = [self.kept as u64, 0, 0, 0, 0, 0];
        listed(list, 83, [at(&into), 40, 44, 0, at(&scene.texels()), at(&[0u32, 0, 0, 32, 16, 1]), 0]);
        turned(list, self.kept, COPIED_INTO, READ);
        turned(list, scene.picture, COPIED_FROM, READ);
        listed(list, 70, [scene.memory + LABEL, frame, 0, 0]);
    }

    pub(super) fn sent(&self, scene: &Scene, list: This) {
        queued(scene.queue, 33, [1, at(&[list]), 0, 0]);
    }

    pub(super) fn presented(&self) {
        let (origin, longest_ms, mut token) = (0, 100, 0u64);
        assert_eq!(call(device(), 80, [origin, longest_ms, 0, 0, &raw mut token as u64]) as i32, 0);
    }
}

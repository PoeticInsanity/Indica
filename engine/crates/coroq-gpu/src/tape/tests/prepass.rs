// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::mesh::mesh_program;
use super::shade::cleared;
use super::title::{COMMON, DEPTH, DEPTHS, RGBA8, SIDE, at, call, committed, descriptor_heap, device, made, shaped, slots, turned};
use crate::device::object::This;

pub(super) const R32G8X24_TYPELESS: u32 = 19;
pub(super) const D32_S8: u32 = 20;
const DEPTH_AND_STENCIL: u32 = 3;
const BAND: [u32; 2] = [SIDE / 8, SIDE / 16 * 5];

const NEARER: [f32; 8] = [0.3, 0.6, 0.2, 0.5, 0.7, 0.1, 0.4, 0.65];
const LOOKED_AT_FROM: f32 = 0.45;

pub(super) const BOTH_SIDES: u32 = 1;
pub(super) const BACK_FACES: u32 = 3;
const KEEP: u32 = 1;
pub(super) const REPLACE: u32 = 3;
const GREATER: u32 = 5;
pub(super) const NOT_EQUAL: u32 = 6;
pub(super) const GREATER_OR_EQUAL: u32 = 7;
const ALWAYS: u32 = 8;

pub(super) fn pair(low: u32, high: u32) -> u64 {
    u64::from(low) | u64::from(high) << 32
}

pub(super) fn rasterizer(left_out: u32) -> [u64; 6] {
    const SOLID: u32 = 3;
    [pair(10, SOLID), pair(left_out, 1), 0, pair(0, 1), 0, 0]
}

fn depth_and_stencil([written, nearer]: [u32; 2], [passed, looked_at]: [u32; 2]) -> [u64; 8] {
    let face = [pair(KEEP, KEEP), pair(passed, looked_at)];
    [pair(21, 1), pair(written, nearer), pair(1, 0xffff), face[0], face[1], face[0], face[1], 0]
}

pub(super) fn made_of(stream: &[u64]) -> This {
    made(device(), 86, &[at(&[stream.len() as u64 * 8, stream.as_ptr() as u64])])
}

pub(super) struct Prepass {
    texture: This,
    target: u64,
    depth_alone: This,
    looking: This,
}

impl Prepass {
    pub(super) fn new([vertex, pixel]: [&[u8]; 2]) -> Prepass {
        let texture = committed(&shaped([SIDE, SIDE, 1], 1, R32G8X24_TYPELESS, DEPTH));
        let target = slots(descriptor_heap(3, 1, false));
        call(device(), 21, [texture as u64, at(&[D32_S8, 3, 0, 0, 0, 0]), target]);
        let mesh = mesh_program();
        let mut no_stage = [2, 3, 4, 5].map(|stage| [stage, 0, 0]);
        if super::on_windows_own_software_card() {
            no_stage[0] = [2, at(pixel), pixel.len() as u64];
        }
        let depth_alone = [
            &[24, at(&mesh[..]), mesh.len() as u64][..],
            no_stage.as_flattened(),
            &rasterizer(BACK_FACES),
            &depth_and_stencil([1, GREATER_OR_EQUAL], [REPLACE, ALWAYS]),
            &[pair(17, 1), 0, 12, 0, 0, pair(14, 3), pair(15, 0), 0, 0, 0, 0, pair(16, D32_S8)],
        ];
        let looking = [
            &[1, at(vertex), vertex.len() as u64, 2, at(pixel), pixel.len() as u64][..],
            &rasterizer(BOTH_SIDES),
            &depth_and_stencil([0, GREATER], [KEEP, NOT_EQUAL]),
            &[pair(15, RGBA8), 0, 0, 0, pair(0, 1), pair(14, 3), pair(16, D32_S8)],
        ];
        Prepass { texture, target, depth_alone: made_of(&depth_alone.concat()), looking: made_of(&looking.concat()) }
    }

    pub(super) fn begun(&self, list: This) {
        turned(list, self.texture, COMMON, DEPTHS);
        cleared(list, self.target, DEPTH_AND_STENCIL, [0, SIDE]);
    }

    fn seen_from(&self, list: This, frame: u64, depth: f32) {
        call(list, 24, [frame % 3 + 1]);
        call(list, 21, [1, at(&[0.0, 0.0, SIDE as f32, SIDE as f32, depth, 1.0])]);
        call(list, 22, [1, at(&[0u32, BAND[0], SIDE, BAND[1]])]);
    }

    pub(super) fn opened(&self, list: This, frame: u64) {
        if frame % 4 == 3 {
            cleared(list, self.target, DEPTH_AND_STENCIL, BAND);
        }
        call(list, 25, [self.depth_alone as u64]);
        call(list, 47, [0]);
        call(list, 50, [0, 0, 0, at(&[self.target])]);
        self.seen_from(list, frame, NEARER[frame as usize % NEARER.len()]);
    }

    pub(super) fn looked_at(&self, list: This, frame: u64, picture: u64) {
        call(list, 25, [self.looking as u64]);
        call(list, 50, [1, at(&[picture]), 0, at(&[self.target])]);
        self.seen_from(list, frame, LOOKED_AT_FROM);
    }
}

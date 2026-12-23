// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::title::{
    COMMON, DEPTH, DEPTHS, READ, SIDE, STORED, STORES, at, call, committed, descriptor_heap, device, shaped, shown_view, slots,
    stored_view, turned,
};
use crate::device::object::This;

const R32_TYPELESS: u32 = 39;
pub(super) const D32: u32 = 40;
const R32: u32 = 41;

const LEVELS: [f32; 8] = [0.62, 0.3, 0.5, 0.2, 0.41, 0.7, 0.1, 0.35];
const BAND: [u32; 2] = [SIDE / 2, SIDE / 4 * 3];

pub(super) fn cleared(list: This, target: u64, planes: u32, [from, to]: [u32; 2]) {
    type Clear = extern "system" fn(This, u64, u32, f32, u8, u32, *const [u32; 4]);
    let clear = unsafe { std::mem::transmute::<*const (), Clear>((*list).table().add(51).read()) };
    clear(list, target, planes, 0.0, 0, 1, &[0, from, SIDE, to]);
}

pub(super) struct Shade {
    texture: This,
    pub(super) target: u64,
    pub(super) tested: This,
    pub(super) written: u64,
    pub(super) read: u64,
}

impl Shade {
    pub(super) fn new(tested: This, [picture, history]: [This; 2], [from, into, back, out]: [u64; 4]) -> Shade {
        let texture = committed(&shaped([SIDE, SIDE, 1], 1, R32_TYPELESS, DEPTH | STORES));
        shown_view(picture, from);
        call(device(), 19, [texture as u64, 0, at(&[R32, 4, 0, 0, 0, 0, 0, 0, 0, 0]), into]);
        call(device(), 18, [texture as u64, at(&[R32, 4, 0x1688, 0, 0, 1, 0, 0, 0, 0]), back]);
        stored_view(history, out);
        let shade = Shade { texture, target: slots(descriptor_heap(3, 1, false)), tested, written: from, read: back };
        shade.described();
        shade
    }

    pub(super) fn described(&self) {
        call(device(), 21, [self.texture as u64, at(&[D32, 3, 0, 0, 0, 0]), self.target]);
    }

    pub(super) fn begun(&self, list: This) {
        turned(list, self.texture, COMMON, STORED);
    }

    pub(super) fn opened(&self, list: This, frame: u64) {
        turned(list, self.texture, STORED, DEPTHS);
        if frame % 4 == 1 {
            cleared(list, self.target, 1, BAND);
        }
        call(list, 25, [self.tested as u64]);
        call(list, 21, [1, at(&[0.0, 0.0, SIDE as f32, SIDE as f32, LEVELS[frame as usize % LEVELS.len()], 1.0])]);
        call(list, 22, [1, at(&[0u32, BAND[0], SIDE, BAND[1]])]);
    }

    pub(super) fn ended(&self, list: This) {
        turned(list, self.texture, DEPTHS, STORED);
    }

    pub(super) fn shown(&self, list: This) {
        turned(list, self.texture, STORED, READ);
    }

    pub(super) fn stored(&self, list: This) {
        turned(list, self.texture, READ, STORED);
    }
}

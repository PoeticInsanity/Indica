// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::GuestFunction;

#[derive(Debug, Clone, Copy)]
pub struct TitleCards {
    pub draw_site: usize,
    pub draw: GuestFunction,
    pub find: GuestFunction,
    pub player_at: usize,
    pub size_at: usize,
    pub frame_at: usize,
}

pub(super) const SITES: TitleCards = TitleCards {
    draw_site: 0x29E_4C28,
    draw: GuestFunction {
        rva: 0x29E_3220,
        entry: &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x18, 0x01, 0x00, 0x00,
        ],
        rip_relative: &[],
    },
    find: GuestFunction {
        rva: 0x5_1B60,
        entry: &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x54, 0x24, 0x24, 0x45, 0x31, 0xC0],
        rip_relative: &[],
    },
    player_at: 8,
    size_at: 92,
    frame_at: 464,
};

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::GuestFunction;

#[derive(Debug, Clone, Copy)]
pub struct WideUiSites {
    pub view_update: GuestFunction,
    pub scale_mode_read: (usize, [u8; 10]),
    pub scale_mode_at: usize,
    pub viewport_at: usize,
    pub scissor_at: usize,
    pub viewport_flags_at: usize,
    pub canvas_layout: GuestFunction,
    pub design_site: usize,
    pub design_getter: usize,
    pub fit_at: usize,
    pub fit_cast: GuestFunction,
    pub fit_mode_at: usize,
    pub design_at: usize,
    pub own_design_at: usize,
    pub hints: WorldHints,
}

#[derive(Debug, Clone, Copy)]
pub struct WorldHints {
    pub lay_out: GuestFunction,
    pub measure_sites: [usize; 2],
    pub measure: usize,
    pub arrange_child: GuestFunction,
    pub name_at: usize,
    pub parent_at: usize,
    pub zone_at: usize,
    pub frame: u32,
    pub choices: u32,
}

pub const fn widget_name(name: &str) -> u32 {
    let name = name.as_bytes();
    let mut hash = 0u32;
    let mut at = 0;
    while at < name.len() {
        hash = hash.wrapping_add(name[at] as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
        at += 1;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

pub const NO_BORDER: u32 = 3;
pub const SHOW_ALL: u32 = 1;
pub const STRETCH: u32 = 1;
pub const USE_SCISSOR: u32 = 4;
pub const DESIGN: [f32; 2] = [3840.0, 2160.0];

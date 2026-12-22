// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod absence;
pub mod automatic;
mod clarity;
pub mod confirmed;
pub mod dlssfg;
pub(crate) mod frame_tags;
pub(crate) mod fsrfg;
pub(crate) mod fsrswap;
pub(crate) mod hudless;
pub mod offer;
pub mod segment;
pub(crate) mod streamline;
pub mod swap_maker;
pub(crate) mod trace;
pub mod unlocker;
pub mod xefg;
pub mod xefg_mfg;

pub fn title_menu_open(open: bool) {
    streamline::set_menu_fg_pause(open);
}

pub fn title_menu_pause_asked() -> bool {
    streamline::menu_fg_pause_asked()
}

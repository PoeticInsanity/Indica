// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::pace;
use crate::presentation::between::{CLOTH_WRITTEN, takes_the_next_cloth};

pub fn middle_image_takes_the_next_cloth() -> bool {
    super::asked() && takes_the_next_cloth()
}

pub fn title_writes_cloth(at: u64, whose: u64) -> u64 {
    CLOTH_WRITTEN.begins(at, whose, pace::now_without_a_wait())
}

pub fn title_wrote_cloth(begun: u64) {
    if CLOTH_WRITTEN.ends(begun) {
        super::look_again();
    }
}

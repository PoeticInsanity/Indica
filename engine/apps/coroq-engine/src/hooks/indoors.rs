// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const INDOORS: usize = 0xAB4_BE0C;
const READ: (usize, [u8; 8]) = (0x146_E399, [0xC5, 0xFA, 0x10, 0x1D, 0x6B, 0xDA, 0x6D, 0x09]);
const COMPARED: (usize, [u8; 8]) = (0x328_1F8C, [0xC5, 0xF8, 0x2E, 0x3D, 0x48, 0x4F, 0xD4, 0x02]);

static AT: OnceLock<usize> = OnceLock::new();

fn indoors() -> f32 {
    AT.get().map_or(1.0, |&at| unsafe { (at as *const f32).read_volatile() })
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const ALONE: &str = "without ray tracing, the uniform light stays alone everywhere";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("indoors: not known for this build: {ALONE}");
        return;
    }
    if let Err(why) = unsafe { title_has(base, &[(READ.0, &READ.1), (COMPARED.0, &COMPARED.1)]) } {
        tracing::warn!("indoors: {why}: {ALONE}");
        return;
    }
    if AT.set(base + INDOORS).is_ok() {
        coroq_hle::absent::set_indoors_source(indoors);
        tracing::debug!("indoors: how much the camera is in a room, at title+{INDOORS:#x}, given to the uniform light");
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_title_compares_it_with_a_half_to_know_a_room() {
        for (rva, bytes) in [(READ.0, &READ.1), (COMPARED.0, &COMPARED.1)] {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_aims(&[(INDOORS, READ.0 + 4, 0)]);
    }
}

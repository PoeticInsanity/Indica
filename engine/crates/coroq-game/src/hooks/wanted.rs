// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::weather::Pin;

#[derive(Debug, Clone, Copy)]
pub struct WantedLevel {
    pub level: usize,
    pub pins: &'static [Pin],
}

const LEVEL: usize = 0x744_6558;

pub(super) const SITES: WantedLevel = WantedLevel {
    level: LEVEL,
    pins: &[
        Pin {
            rva: 0x88_B68D,
            bytes: &[0x39, 0x1D, 0xC5, 0xAE, 0xBB, 0x06],
            disp_at: 2,
            names: LEVEL,
        },
        Pin {
            rva: 0x88_B7AE,
            bytes: &[0x89, 0x1D, 0xA4, 0xAD, 0xBB, 0x06],
            disp_at: 2,
            names: LEVEL,
        },
        Pin {
            rva: 0x88_B7E7,
            bytes: &[0xC7, 0x05, 0x67, 0xAD, 0xBB, 0x06, 0x00, 0x00, 0x00, 0x00],
            disp_at: 2,
            names: LEVEL,
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_that_writes_the_level_names_its_global() {
        for pin in SITES.pins {
            assert_eq!(pin.resolves(), Some(SITES.level), "title+{:#x}", pin.rva);
        }
        assert_eq!(SITES.level % align_of::<u32>(), 0);
    }
}

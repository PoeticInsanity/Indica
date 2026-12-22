// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::GuestFunction;
use crate::weather::Pin;

#[derive(Debug, Clone, Copy)]
pub struct PadFeel {
    pub mix: PadMix,
    pub strength: FieldRead,
}

#[derive(Debug, Clone, Copy)]
pub struct PadMix {
    pub output: GuestFunction,
    pub manager: usize,
    pub index: usize,
    pub pins: &'static [Pin],
    pub count_at: usize,
    pub groups_at: usize,
    pub group_size: usize,
    pub buffers_at: usize,
    pub output_at: usize,
    pub channels_at: usize,
}

impl PadMix {
    pub const fn most_channels(&self) -> usize {
        (self.output_at - self.buffers_at) / size_of::<usize>()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FieldRead {
    pub rva: usize,
    pub bytes: &'static [u8],
    pub at: usize,
}

const MANAGER: usize = 0xA92_4088;
const INDEX: usize = 0xAA3_6944;

pub(super) const SITES: PadFeel = PadFeel {
    mix: PadMix {
        output: GuestFunction {
            rva: 0x4E5_9960,
            entry: &[
                0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xA0, 0x00, 0x00, 0x00, 0x48, 0x8B, 0xB1, 0xB0,
                0x07, 0x00, 0x00,
            ],
            rip_relative: &[],
        },
        manager: MANAGER,
        index: INDEX,
        pins: &[
            Pin {
                rva: 0x4E5_97DC,
                bytes: &[0x48, 0x8B, 0x0D, 0xA5, 0xA8, 0xAC, 0x05],
                disp_at: 3,
                names: MANAGER,
            },
            Pin {
                rva: 0x5CB_2FFF,
                bytes: &[0x48, 0x8B, 0x3D, 0x82, 0x10, 0xC7, 0x04],
                disp_at: 3,
                names: MANAGER,
            },
            Pin {
                rva: 0x5CB_301E,
                bytes: &[0x66, 0x89, 0x05, 0x1F, 0x39, 0xD8, 0x04],
                disp_at: 3,
                names: INDEX,
            },
        ],
        count_at: 0x14,
        groups_at: 0x18,
        group_size: 0x820,
        buffers_at: 0x670,
        output_at: 0x7B0,
        channels_at: 0x7D0,
    },
    strength: FieldRead {
        rva: 0x1D7_08FE,
        bytes: &[0x8B, 0x82, 0x30, 0x02, 0x00, 0x00],
        at: 0x230,
    },
};

const fn field(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
}

const _: () = {
    let PadFeel { mix, strength } = SITES;
    assert!(field(mix.output.entry, 13) == mix.output_at);
    assert!(mix.most_channels() == 40 && mix.channels_at + 4 <= mix.group_size);
    assert!(field(strength.bytes, 2) == strength.at);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_recorded_names_the_globals_it_is_recorded_for() {
        let mix = SITES.mix;
        for pin in mix.pins {
            assert_eq!(pin.resolves(), Some(pin.names), "title+{:#x}", pin.rva);
        }
        for global in [mix.manager, mix.index] {
            assert!(mix.pins.iter().any(|pin| pin.names == global));
        }
    }
}

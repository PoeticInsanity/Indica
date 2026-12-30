// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{GuestFunction, native_actions};
use crate::weather::Pin;

#[derive(Debug, Clone, Copy)]
pub struct PadFeel {
    pub mix: PadMix,
    pub strength: FieldRead,
    pub shakes: ShakeFeel,
    pub levels: LevelFeel,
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
pub struct ShakeFeel {
    pub shake: GuestFunction,
    pub tracks: GuestFunction,
    pub curve: GuestFunction,
    pub submit: usize,
    pub controls: usize,
    pub pins: &'static [Pin],
}

#[derive(Debug, Clone, Copy)]
pub struct LevelFeel {
    pub by_class: GuestFunction,
    pub rest: Lookup,
    pub engine: Lookup,
    pub number: Lookup,
    pub engines: [u32; 5],
    pub gains: [u32; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct Lookup {
    pub rva: usize,
    pub code: &'static [u8],
}

#[derive(Debug, Clone, Copy)]
pub struct FieldRead {
    pub rva: usize,
    pub bytes: &'static [u8],
    pub at: usize,
}

const MANAGER: usize = 0xA92_4088;
const INDEX: usize = 0xAA3_6944;
const SUBMIT: usize = 0x112_D9D0;
const CONTROLS: usize = native_actions::SITES.controls;
const CURVE: usize = 0x43A_2BA0;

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
    shakes: ShakeFeel {
        shake: GuestFunction {
            rva: 0x112_D920,
            entry: &[0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF2, 0x59, 0x05, 0x64, 0xA8, 0x71, 0x05],
            rip_relative: &[8],
        },
        tracks: GuestFunction {
            rva: 0x223_4860,
            entry: &[0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF2, 0x59, 0x05, 0x24, 0x39, 0x61, 0x04],
            rip_relative: &[8],
        },
        curve: GuestFunction {
            rva: CURVE,
            entry: &[0xC5, 0xFA, 0x10, 0x05, 0x30, 0x43, 0xC2, 0x01, 0xC5, 0xE8, 0x57, 0xD2],
            rip_relative: &[4],
        },
        submit: SUBMIT,
        controls: CONTROLS,
        pins: &[
            Pin {
                rva: 0x112_D995,
                bytes: &[
                    0x44, 0x89, 0x44, 0x24, 0x28, 0x89, 0x4C, 0x24, 0x20, 0x48, 0x8D, 0x0D, 0x2B, 0x9F, 0xA4, 0x09,
                ],
                disp_at: 12,
                names: CONTROLS,
            },
            Pin {
                rva: 0x112_D9A5,
                bytes: &[0x41, 0x89, 0xC0, 0x41, 0x89, 0xD1, 0xE8, 0x20, 0x00, 0x00, 0x00],
                disp_at: 7,
                names: SUBMIT,
            },
            Pin {
                rva: 0x223_48DF,
                bytes: &[0x48, 0x8D, 0x0D, 0xEA, 0x2F, 0x94, 0x08],
                disp_at: 3,
                names: CONTROLS,
            },
            Pin {
                rva: 0x223_48E6,
                bytes: &[
                    0x41, 0x89, 0xD1, 0x89, 0x44, 0x24, 0x20, 0xC7, 0x44, 0x24, 0x28, 0x00, 0x00, 0x00, 0x00, 0xE8, 0xD6, 0x90,
                    0xEF, 0xFE,
                ],
                disp_at: 16,
                names: SUBMIT,
            },
            Pin { rva: 0x223_3D79, bytes: &[0xE8, 0x22, 0xEE, 0x16, 0x02], disp_at: 1, names: CURVE },
            Pin { rva: 0x41C_5E5B, bytes: &[0xE8, 0x40, 0xCD, 0x1D, 0x00], disp_at: 1, names: CURVE },
        ],
    },
    levels: LevelFeel {
        by_class: GuestFunction {
            rva: 0x83_CA10,
            entry: &[0xFF, 0xC9, 0x83, 0xF9, 0x04],
            rip_relative: &[],
        },
        rest: Lookup {
            rva: 0x83_CA15,
            code: &[
                0x77, 0x1B, 0xB8, 0x17, 0x00, 0x00, 0x00, 0x0F, 0xA3, 0xC8, 0x73, 0x11, 0x89, 0xC8, 0x48, 0x8D, 0x0D, 0x1A,
                0xF9, 0xDB, 0x05, 0x8B, 0x0C, 0x81, 0xE9, 0x0E, 0x00, 0x00, 0x00, 0x31, 0xC0, 0xC3,
            ],
        },
        engine: Lookup {
            rva: 0x83_CA40,
            code: &[
                0x56, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xCE, 0x31, 0xC9, 0xE8, 0xB2, 0xE6, 0x59, 0x04, 0x48, 0x89, 0xC1, 0x89,
                0xF2, 0x41, 0xB8, 0x0B, 0x01, 0x00, 0x00, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xE9, 0x8D, 0x16, 0x64, 0x04,
            ],
        },
        number: Lookup {
            rva: 0x7B_1790,
            code: &[
                0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xCF, 0xB9, 0x05, 0x00, 0x00, 0x00, 0x48, 0x89, 0xD6, 0xE8, 0x5B,
                0x99, 0x62, 0x04, 0x48, 0x89, 0xC1, 0x89, 0xFA, 0x41, 0xB8, 0x02, 0x00, 0x00, 0x00, 0xE8, 0x3B, 0xC9, 0x6C,
                0x04, 0x48, 0x85, 0xC0, 0x74, 0x09, 0xC5, 0xFA, 0x10, 0x40, 0x08, 0xC5, 0xFA, 0x11, 0x06, 0x48, 0x85, 0xC0,
                0x0F, 0x95, 0xC0, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xC3,
            ],
        },
        engines: [0xB021_20B1, 0x95E6_2057, 0x9FEE_C5BD, 0, 0x8097_C4C8],
        gains: [0xF613_181B, 0xE42A_F179],
    },
};

const fn field(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
}

const _: () = {
    let PadFeel { mix, strength, .. } = SITES;
    assert!(field(mix.output.entry, 13) == mix.output_at);
    assert!(mix.most_channels() == 40 && mix.channels_at + 4 <= mix.group_size);
    assert!(field(strength.bytes, 2) == strength.at);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_recorded_names_the_addresses_it_is_recorded_for() {
        let PadFeel { mix, shakes, .. } = SITES;
        let shaken = [shakes.controls, shakes.submit, shakes.curve.rva];
        for (pins, addresses) in [(mix.pins, &[mix.manager, mix.index][..]), (shakes.pins, &shaken[..])] {
            for pin in pins {
                assert_eq!(pin.resolves(), Some(pin.names), "title+{:#x}", pin.rva);
                assert!(addresses.contains(&pin.names), "title+{:#x}", pin.rva);
            }
            for &address in addresses {
                assert!(pins.iter().any(|pin| pin.names == address));
            }
        }
    }

    #[test]
    fn the_engines_and_the_numbers_are_looked_up_in_the_same_way() {
        const LIST: usize = 0x4DD_B100;
        const SEARCH: usize = 0x4E7_E0F0;
        let LevelFeel { by_class, rest, engine, number, .. } = SITES.levels;
        assert_eq!(rest.rva, by_class.rva + by_class.entry.len());
        for (from, at, names) in [
            (rest, 25, engine.rva),
            (engine, 10, LIST),
            (engine, 31, SEARCH),
            (number, 17, LIST),
            (number, 33, SEARCH),
        ] {
            assert!([0xE8, 0xE9].contains(&from.code[at - 1]));
            assert_eq!(from.rva + at + 4 + field(from.code, at), names, "title+{:#x}", from.rva + at);
        }
    }
}

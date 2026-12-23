// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::GuestFunction;

#[derive(Debug, Clone, Copy)]
pub struct ReflectionSites {
    pub shifts: [usize; 4],
    pub upscale: usize,
    pub gi_tier: usize,
    pub update: (usize, [u8; 7]),
    pub teardown: GuestFunction,
    pub lists: [[usize; 2]; 2],
    pub roughness: [usize; 5],
    pub remap: [usize; 6],
    pub reset: GuestFunction,
    pub tuning: TuningSites,
    pub world_light: WorldLight,
    pub hair_shadows: BytePatch,
    pub probe_latch: BytePatch,
}

#[derive(Debug, Clone, Copy)]
pub struct TuningSites {
    pub rows: [usize; 2],
    pub probe_clamp: usize,
    pub reflection: [usize; 8],
    pub illumination: [usize; 7],
    pub local_shadows: [usize; 3],
    pub blur_from: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct WorldLight {
    pub make: GuestFunction,
    pub tiers: usize,
    pub levels: usize,
    pub made: [usize; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct BytePatch {
    pub rva: usize,
    pub expected: &'static [u8],
    pub patched: &'static [u8],
}

pub(super) const SITES: ReflectionSites = ReflectionSites {
    shifts: [0x6B4_D780, 0x6B4_D880, 0x6B4_D980, 0x6B4_DA80],
    upscale: 0x6B4_DF58,
    gi_tier: 0x6B4_DEF4,
    update: (0x15E_B674, [0x0F, 0x97, 0x05, 0xDD, 0x28, 0x56, 0x05]),
    teardown: GuestFunction {
        rva: 0x358_D170,
        entry: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55],
        rip_relative: &[],
    },
    lists: [[0x876_E640, 0x876_E660], [0x876_E680, 0x876_E6A0]],
    roughness: [0x6B4_DAC0, 0x6B4_DAD0, 0x6B4_DF70, 0x6B4_DF80, 0x6B4_DF90],
    remap: [0x6B4_DAE0, 0x6B4_DAF0, 0x6B4_DB00, 0x876_E160, 0x876_E170, 0x876_E180],
    reset: GuestFunction {
        rva: 0x1EE_A9E0,
        entry: &[0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55],
        rip_relative: &[],
    },
    tuning: TuningSites {
        rows: [0x6B4_D960, 0x6B4_DA60],
        probe_clamp: 0x6B4_DC88,
        reflection: [0x6B4_DF00, 0x6B4_DF18, 0x6B4_DF1C, 0x6B4_DF28, 0x6B4_DF40, 0x6B4_DF48, 0x6B4_E010, 0x6B4_E030],
        illumination: [0x6B4_DC94, 0x6B4_DC98, 0x6B4_DD94, 0x6B4_DD9C, 0x6B4_DE28, 0x6B4_DE20, 0x6B4_DE24],
        local_shadows: [0x6B5_31DC, 0x6B5_321C, 0x6B5_3224],
        blur_from: 0x876_E1B4,
    },
    world_light: WorldLight {
        make: GuestFunction {
            rva: 0xCD_3B40,
            entry: &[0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55],
            rip_relative: &[],
        },
        tiers: 0x6B4_D760,
        levels: 0x6B4_DD78,
        made: [0x876_C7B0, 0x876_C6C0],
    },
    hair_shadows: BytePatch {
        rva: 0x3B_10A5,
        expected: &[
            0x80, 0x3D, 0x34, 0x9A, 0x9C, 0x08, 0x00, 0x74, 0x1A, 0x8A, 0x0D, 0x75, 0x8B, 0x9A, 0x08, 0x0A, 0x0D, 0x6E,
            0x8B, 0x9A, 0x08, 0x8B, 0x45, 0xF0, 0x0F, 0xB6, 0xC9, 0x83, 0xE1, 0x01, 0xC1, 0xE1, 0x1C, 0xEB, 0x05,
        ],
        patched: &[0x8B, 0x45, 0xF0, 0xB9, 0x00, 0x00, 0x00, 0x10, 0xEB, 0x1E, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    },
    probe_latch: BytePatch {
        rva: 0x1EE_805E,
        expected: &[0x41, 0x39, 0xF7, 0x44, 0x0F, 0x43, 0xFE],
        patched: &[0x41, 0x39, 0xF7, 0x41, 0x89, 0xF7, 0x90],
    },
};

#[cfg(test)]
mod tests {
    use super::SITES;

    #[test]
    fn the_hair_patch_jumps_where_the_block_joins_its_other_path() {
        let p = SITES.hair_shadows;
        assert_eq!(p.patched.len(), 15);
        assert_eq!(&p.expected[..2], &[0x80, 0x3D]);
        assert_eq!(p.expected[7], 0x74);
        assert_eq!(&p.expected[9..11], &[0x8A, 0x0D]);
        assert_eq!(p.patched[3], 0xB9);
        assert_eq!(u32::from_le_bytes(p.patched[4..8].try_into().unwrap()), 1 << 28);
        assert_eq!(p.patched[8], 0xEB);
        let joined = p.rva + 10 + usize::from(p.patched[9]);
        assert_eq!(joined, 0x3B_10CD);
        assert_eq!(p.expected[33], 0xEB);
        assert_eq!(p.rva + p.expected.len() + usize::from(p.expected[34]), joined);
    }

    #[test]
    fn the_probe_latch_keeps_its_compare_and_takes_the_row() {
        let p = SITES.probe_latch;
        assert_eq!(p.expected.len(), p.patched.len());
        assert_eq!(p.expected[..3], p.patched[..3]);
        assert_eq!(&p.expected[3..], &[0x44, 0x0F, 0x43, 0xFE]);
        assert_eq!(&p.patched[3..], &[0x41, 0x89, 0xF7, 0x90]);
    }

    #[test]
    fn the_tuning_rows_are_one_table_row_apart() {
        let t = SITES.tuning;
        assert_eq!(t.rows[1] - t.rows[0], 0x100);
        assert_eq!(SITES.world_light.tiers + 0x200, t.rows[0]);
        assert_eq!(SITES.roughness[0], t.rows[1] + 0x60);
        assert_eq!(SITES.remap[0], t.rows[1] + 0x80);
    }
}

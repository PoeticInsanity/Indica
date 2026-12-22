// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::presentation::library::{Identity, Site, version_text};

const DECLARED: u32 = 0x0001_5C60;
const DECLARED_RTX40: [u8; 6] = [0xB8, 0x90, 0x01, 0x00, 0x00, 0xC3];
const DECLARED_RTX50: [u8; 6] = [0xB8, 0xB0, 0x01, 0x00, 0x00, 0xC3];
const DECLARED_NEWER: [u8; 6] = [0xB8, 0xD0, 0x01, 0x00, 0x00, 0xC3];

const CASE_RTX40: u32 = 0x0001_81B0;
const CASE_RTX50: u32 = 0x0001_81D0;
const REFUSES: [u8; 1] = [4];
const CREATES: [u8; 1] = [6];

const CLEARS_FUNCTIONS: u32 = 0x0000_1190;
const CLEARS_ALL: [u8; 6] = [0x41, 0xB8, 0xE0, 0x48, 0x00, 0x00];
const CLEARS_THOSE_BEFORE_OURS: [u8; 6] = [0x41, 0xB8, 0x38, 0x37, 0x00, 0x00];

const ARCHITECTURE: &str = "declared architecture";
const CREATION: &str = "feature creation";
const TABLE: &str = "driver function table";

const NETWORK: u32 = 0x007F;
const PICTURES_IN_AND_OUT: u32 = 0x6000;

#[derive(Debug)]
pub(super) struct Build {
    pub(super) identity: Identity,
    pub(super) rtx40: [Site; 2],
    pub(super) as_rtx40: [Site; 2],
    pub(super) trial: [Site; 2],
    pub(super) table: Site,
    pub(super) module_maker: u32,
    pub(super) modules: [(u32, u32); 15],
    pub(super) needed: u32,
}

static BUILD_310_9_16: Build = Build {
    identity: Identity {
        version: [310, 9, 16, 0],
        file_size: 266_424_944,
        sha256: "2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f",
        timestamp: 0x6AB6_187C,
        size_of_image: 0x0FE2_F000,
        text: (0x1000, 0x000D_63EC),
    },
    rtx40: [
        Site { role: ARCHITECTURE, rva: DECLARED, original: &DECLARED_RTX50, patched: &DECLARED_RTX40 },
        Site { role: CREATION, rva: CASE_RTX40, original: &REFUSES, patched: &CREATES },
    ],
    as_rtx40: [
        Site { role: ARCHITECTURE, rva: DECLARED, original: &DECLARED_RTX50, patched: &DECLARED_NEWER },
        Site { role: CREATION, rva: CASE_RTX50, original: &CREATES, patched: &REFUSES },
    ],
    trial: [
        Site { role: ARCHITECTURE, rva: DECLARED, original: &DECLARED_NEWER, patched: &DECLARED_RTX40 },
        Site { role: CREATION, rva: CASE_RTX50, original: &REFUSES, patched: &CREATES },
    ],
    table: Site {
        role: TABLE,
        rva: CLEARS_FUNCTIONS,
        original: &CLEARS_ALL,
        patched: &CLEARS_THOSE_BEFORE_OURS,
    },
    module_maker: 0x004A_5FD8,
    modules: [
        (0x0011_06D0, 0x000C_D7F8),
        (0x001D_DED0, 0x0008_7FE8),
        (0x0026_5EC0, 0x0007_BA60),
        (0x002E_1920, 0x0008_F450),
        (0x0037_0D70, 0x0006_9C20),
        (0x003D_A990, 0x0008_48F0),
        (0x0045_F280, 0x0001_12C0),
        (0x0047_1140, 0x1F50),
        (0x0047_30A0, 0x2A98),
        (0x0047_5B40, 0x2E10),
        (0x0047_8960, 0x2940),
        (0x0047_B2B0, 0x26E8),
        (0x0047_D9A0, 0x1998),
        (0x0047_F340, 0xD628),
        (0x0048_C970, 0x1B18),
    ],
    needed: NETWORK | PICTURES_IN_AND_OUT,
};

pub(super) static BUILDS: [&Build; 1] = [&BUILD_310_9_16];

pub(super) fn known(file_size: u64, sha256: &str) -> Option<&'static Build> {
    BUILDS.into_iter().find(|b| b.identity.file_size == file_size && b.identity.sha256 == sha256)
}

pub(super) fn listed() -> String {
    BUILDS.iter().map(|b| version_text(b.identity.version)).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_is_known_by_its_exact_file() {
        let shipped = &BUILD_310_9_16.identity;
        assert!(known(shipped.file_size, shipped.sha256).is_some());
        assert!(known(shipped.file_size + 1, shipped.sha256).is_none());
        assert!(known(shipped.file_size, &shipped.sha256.replace('2', "3")).is_none());
        assert_eq!(listed(), "310.9.16.0");
    }

    #[test]
    fn every_site_changes_one_value_of_the_code() {
        for build in BUILDS {
            for site in build.rtx40.iter().chain(&build.as_rtx40).chain(&build.trial).chain([&build.table]) {
                assert_eq!(site.original.len(), site.patched.len());
                assert_eq!(site.span().len(), if site.role == TABLE { 2 } else { 1 }, "{site:?}");
                let (start, end) = build.identity.text;
                assert!(site.rva >= start && site.rva + site.original.len() as u32 <= end);
            }
        }
    }

    #[test]
    fn the_trial_starts_from_what_the_disguise_leaves() {
        for build in BUILDS {
            for (disguise, trial) in build.as_rtx40.iter().zip(&build.trial) {
                assert_eq!((disguise.rva, disguise.patched), (trial.rva, trial.original));
            }
            assert_eq!(build.trial[0].patched, build.rtx40[0].patched);
            assert_eq!(build.trial[1].patched, build.rtx40[1].patched);
        }
    }

    #[test]
    fn the_model_clears_its_functions_up_to_ours() {
        const FIRST: u32 = 0x004A_28A0;
        let cleared = |code: &[u8]| {
            assert_eq!(code[..2], [0x41, 0xB8]);
            FIRST + u32::from_le_bytes(code[2..].try_into().unwrap())
        };
        for build in BUILDS {
            assert!(cleared(build.table.original) >= build.module_maker + 8);
            assert_eq!(cleared(build.table.patched), build.module_maker);
        }
    }

    #[test]
    fn the_modules_are_in_order_and_apart() {
        for build in BUILDS {
            assert!(build.modules.windows(2).all(|pair| pair[0].0 + pair[0].1 <= pair[1].0));
            let (last, size) = build.modules[build.modules.len() - 1];
            assert!(last + size <= build.module_maker && build.module_maker % 8 == 0);
            assert_eq!((build.needed.count_ones(), build.needed >> build.modules.len()), (9, 0));
        }
    }
}

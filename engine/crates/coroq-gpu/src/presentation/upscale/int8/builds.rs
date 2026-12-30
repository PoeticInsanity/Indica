// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::presentation::library::{Identity, Site, version_text};

const CLEARS_FUNCTIONS: u32 = 0x0000_1190;
const CLEARS_ALL: [u8; 6] = [0x41, 0xB8, 0xE0, 0x48, 0x00, 0x00];
const CLEARS_THOSE_BEFORE_OURS: [u8; 6] = [0x41, 0xB8, 0x48, 0x37, 0x00, 0x00];
const TABLE: &str = "driver function table";

#[derive(Debug)]
pub(super) struct Build {
    pub(super) file: &'static str,
    pub(super) identity: Identity,
    pub(super) table: Site,
    pub(super) function_maker: u32,
    pub(super) launcher: u32,
}

const fn table() -> Site {
    Site { role: TABLE, rva: CLEARS_FUNCTIONS, original: &CLEARS_ALL, patched: &CLEARS_THOSE_BEFORE_OURS }
}

pub(super) static SUPER_RESOLUTION: Build = Build {
    file: "nvngx_dlss.dll",
    identity: Identity {
        version: [310, 9, 16, 0],
        file_size: 58_956_912,
        sha256: "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
        timestamp: 0x6AA9_09B4,
        size_of_image: 0x0385_5000,
        text: (0x1000, 0x0012_8BEC),
    },
    table: table(),
    function_maker: 0x0384_4E68,
    launcher: 0x0384_4E88,
};

pub(super) static RECONSTRUCTION: Build = Build {
    file: "nvngx_dlssd.dll",
    identity: Identity {
        version: [310, 9, 16, 0],
        file_size: 48_343_664,
        sha256: "b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee",
        timestamp: 0x6ABF_14BC,
        size_of_image: 0x02E3_6000,
        text: (0x1000, 0x000F_9C1C),
    },
    table: table(),
    function_maker: 0x02E2_7128,
    launcher: 0x02E2_7148,
};

impl Build {
    pub(super) fn is(&self, file_size: u64, sha256: &str) -> bool {
        self.identity.file_size == file_size && self.identity.sha256 == sha256
    }

    pub(super) fn name(&self) -> String {
        format!("{} {}", self.file, version_text(self.identity.version))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: [(&Build, u32); 2] = [(&SUPER_RESOLUTION, 0x0384_1720), (&RECONSTRUCTION, 0x02E2_39E0)];

    #[test]
    fn a_library_is_known_by_its_exact_file() {
        for (build, _) in FIRST {
            let shipped = &build.identity;
            assert!(build.is(shipped.file_size, shipped.sha256));
            assert!(!build.is(shipped.file_size + 1, shipped.sha256));
            assert!(!build.is(shipped.file_size, &shipped.sha256.replace('b', "c")));
            assert_eq!(shipped.sha256.len(), 64);
        }
        assert_eq!(RECONSTRUCTION.name(), "nvngx_dlssd.dll 310.9.16.0");
    }

    #[test]
    fn the_library_clears_its_functions_up_to_ours_and_no_further() {
        for (build, first) in FIRST {
            let cleared = |code: &[u8]| {
                assert_eq!(code[..2], [0x41, 0xB8]);
                first + u32::from_le_bytes(code[2..].try_into().unwrap())
            };
            assert!(cleared(build.table.original) >= build.launcher + 8);
            assert_eq!(cleared(build.table.patched), build.function_maker);
            assert_eq!(build.launcher - build.function_maker, 0x20);
            assert!(build.function_maker.is_multiple_of(8) && build.launcher + 8 <= build.identity.size_of_image);
            let (start, end) = build.identity.text;
            assert!(build.table.rva >= start && build.table.rva + 6 <= end);
        }
    }
}

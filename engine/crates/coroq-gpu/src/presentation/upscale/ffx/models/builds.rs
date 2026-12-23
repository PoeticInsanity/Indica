// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::presentation::library::Identity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Programs {
    Rx9000,
    Rdna3,
    Rdna2,
    Light,
}

impl Programs {
    pub(super) fn name(self) -> &'static str {
        match self {
            Programs::Rx9000 => "full, for the RX 9000",
            Programs::Rdna3 => "full, for RDNA 3",
            Programs::Rdna2 => "full, for RDNA 2",
            Programs::Light => "light",
        }
    }
}

#[derive(Debug)]
pub(super) struct Provider {
    pub(super) of: Programs,
    pub(super) object: u32,
    pub(super) table: u32,
    pub(super) fits_card: u32,
}

pub(super) const FUNCTIONS: usize = 8;
pub(super) const FITS_CARD: usize = 2;

#[derive(Debug)]
pub(super) struct Upscaler {
    pub(super) identity: Identity,
    pub(super) list: u32,
    pub(super) fsr4: [Provider; 4],
    pub(super) older: [u32; 2],
    pub(super) shared: [u32; FUNCTIONS],
    pub(super) make_program: u32,
    pub(super) drop_program: u32,
    pub(super) send_jobs: u32,
}

impl Upscaler {
    pub(super) fn functions(&self, provider: &Provider) -> [u32; FUNCTIONS] {
        let mut functions = self.shared;
        functions[FITS_CARD] = provider.fits_card;
        functions
    }
}

#[derive(Debug)]
pub(super) struct Loader {
    pub(super) identity: Identity,
    pub(super) upscaler: u32,
    pub(super) functions: u32,
}

pub(super) static UPSCALER: Upscaler = Upscaler {
    identity: Identity {
        version: [4, 1, 2, 4555],
        file_size: 57_664_272,
        sha256: "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
        timestamp: 0x6ADB_3B35,
        size_of_image: 0x036F_F000,
        text: (0x1000, 0x0011_A04B),
    },
    list: 0x036E_0678,
    fsr4: [
        Provider { of: Programs::Rx9000, object: 0x036E_0BF8, table: 0x0363_53A0, fits_card: 0xADA0 },
        Provider { of: Programs::Rdna3, object: 0x036E_0B18, table: 0x0363_5260, fits_card: 0x9960 },
        Provider { of: Programs::Rdna2, object: 0x036E_0BB8, table: 0x0363_52F0, fits_card: 0xA3C0 },
        Provider { of: Programs::Light, object: 0x036E_0A88, table: 0x0363_51C8, fits_card: 0x7CD0 },
    ],
    older: [0x036E_0AF0, 0x036E_0C68],
    shared: [0x7D40, 0x6A90, 0, 0x0001_6670, 0x0001_7190, 0x0001_7390, 0x0001_7440, 0x0001_8B00],
    make_program: 0x4640,
    drop_program: 0x5250,
    send_jobs: 0x6490,
};

pub(super) static LOADER: Loader = Loader {
    identity: Identity {
        version: [2, 3, 0, 4555],
        file_size: 39_184,
        sha256: "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
        timestamp: 0x6ADB_37FA,
        size_of_image: 0xC000,
        text: (0x1000, 0x436E),
    },
    upscaler: 0x8008,
    functions: 0x8010,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_address_of_the_upscaler_is_inside_it() {
        let Identity { text: (start, end), size_of_image, .. } = UPSCALER.identity;
        let mut code: Vec<u32> = UPSCALER.fsr4.iter().flat_map(|p| UPSCALER.functions(p)).collect();
        code.extend([UPSCALER.make_program, UPSCALER.drop_program, UPSCALER.send_jobs]);
        assert!(code.iter().all(|f| (start..end).contains(f)));
        let words = UPSCALER.fsr4.iter().flat_map(|p| [p.object, p.table]).chain(UPSCALER.older).chain([UPSCALER.list]);
        for at in words {
            assert!(at % 8 == 0 && (end..size_of_image).contains(&at), "{at:#x}");
        }
    }

    #[test]
    fn each_set_of_programs_is_there_once() {
        for (i, provider) in UPSCALER.fsr4.iter().enumerate() {
            assert_eq!(provider.of as usize, i);
            for other in &UPSCALER.fsr4[i + 1..] {
                assert!(provider.object != other.object && provider.table != other.table && provider.fits_card != other.fits_card);
            }
        }
    }

    #[test]
    fn the_files_of_the_package_are_the_ones_known() {
        use crate::presentation::library::digest;
        let Some(crate_folder) = std::env::var_os("CARGO_MANIFEST_DIR") else { return };
        let folder = std::path::Path::new(&crate_folder).join(r"..\..\..\bin\native\fsr");
        for (file, known) in [
            ("amd_fidelityfx_upscaler_dx12.dll", &UPSCALER.identity),
            ("amd_fidelityfx_loader_dx12.dll", &LOADER.identity),
        ] {
            let Ok(read) = digest(&folder.join(file)) else { return };
            assert_eq!(read, (known.file_size, known.sha256.to_owned()), "without {file}, no light FSR 4 and no guard");
        }
    }
}

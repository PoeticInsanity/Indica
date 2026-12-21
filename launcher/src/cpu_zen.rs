// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const ZEN4_FAMILY: u32 = 0x19;
const ZEN5_FAMILY: u32 = 0x1A;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Build {
    pub part: bool,
    pub instructions: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cpu {
    pub zen5: Build,
    pub zen4: Build,
}

impl Cpu {
    pub(crate) fn read() -> Cpu {
        #[cfg(target_arch = "x86_64")]
        {
            use std::arch::x86_64::__cpuid;
            let leaf0 = __cpuid(0);
            let mut vendor = [0u8; 12];
            vendor[..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
            vendor[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
            vendor[8..].copy_from_slice(&leaf0.ecx.to_le_bytes());
            let eax = if leaf0.eax >= 1 { __cpuid(1).eax } else { 0 };
            Cpu::from_cpuid(&vendor, eax, znver4_instructions(), znver5_instructions())
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            Cpu::default()
        }
    }

    pub(crate) fn from_cpuid(vendor: &[u8; 12], eax: u32, znver4: bool, znver5: bool) -> Cpu {
        let amd = vendor == b"AuthenticAMD";
        Cpu {
            zen5: Build { part: amd && family(eax) == ZEN5_FAMILY, instructions: znver5 },
            zen4: Build { part: amd && family(eax) == ZEN4_FAMILY && zen4_model(model(eax)), instructions: znver4 },
        }
    }
}

fn family(eax: u32) -> u32 {
    let base = (eax >> 8) & 0xF;
    if base == 0xF { base + ((eax >> 20) & 0xFF) } else { base }
}

fn model(eax: u32) -> u32 {
    let base = (eax >> 4) & 0xF;
    if (eax >> 8) & 0xF == 0xF { base | ((eax >> 16) & 0xF) << 4 } else { base }
}

fn zen4_model(model: u32) -> bool {
    matches!(model, 0x10..=0x1F | 0x60..=0xAF)
}

#[cfg(target_arch = "x86_64")]
fn znver4_instructions() -> bool {
    use std::is_x86_feature_detected as has;
    has!("avx2")
        && has!("fma")
        && has!("bmi2")
        && has!("adx")
        && has!("aes")
        && has!("pclmulqdq")
        && has!("vpclmulqdq")
        && has!("vaes")
        && has!("gfni")
        && has!("sha")
        && has!("rdrand")
        && has!("rdseed")
        && has!("sse4a")
        && has!("xsavec")
        && has!("xsaveopt")
        && has!("xsaves")
        && has!("avx512f")
        && has!("avx512cd")
        && has!("avx512bw")
        && has!("avx512dq")
        && has!("avx512vl")
        && has!("avx512ifma")
        && has!("avx512vbmi")
        && has!("avx512vbmi2")
        && has!("avx512vnni")
        && has!("avx512bitalg")
        && has!("avx512vpopcntdq")
        && has!("avx512bf16")
}

#[cfg(target_arch = "x86_64")]
fn znver5_instructions() -> bool {
    use std::is_x86_feature_detected as has;
    znver4_instructions() && has!("avxvnni") && has!("avx512vp2intersect")
}

#[cfg(test)]
mod tests {
    use super::{Build, Cpu, family, model};

    const AMD: &[u8; 12] = b"AuthenticAMD";

    #[test]
    fn the_family_adds_the_extended_one() {
        assert_eq!(family(0x00B4_0F00), 0x1A);
        assert_eq!(family(0x00A6_0F12), 0x19);
        assert_eq!(family(0x0009_06A3), 0x6);
    }

    #[test]
    fn the_model_adds_the_extended_one() {
        assert_eq!(model(0x00B4_0F40), 0x44);
        assert_eq!(model(0x00A6_0F12), 0x61);
        assert_eq!(model(0x00A7_0F52), 0x75);
        assert_eq!(model(0x00AA_0F01), 0xA0);
        assert_eq!(model(0x0080_0F11), 0x01);
    }

    #[test]
    fn zen4_is_family_19h_in_its_model_ranges() {
        let zen4 = |eax| Cpu::from_cpuid(AMD, eax, true, false).zen4.part;
        for eax in [0x00A6_0F12, 0x00A7_0F52, 0x00A7_0F80, 0x00A1_0F11, 0x00A1_0F81, 0x00AA_0F01] {
            assert!(zen4(eax), "{eax:#010x}");
        }
        for eax in [0x00A2_0F10, 0x00A5_0F00, 0x00A4_0F41, 0x00A0_0F11, 0x00B4_0F40, 0x0080_0F82] {
            assert!(!zen4(eax), "{eax:#010x}");
        }
        assert!(!Cpu::from_cpuid(b"GenuineIntel", 0x00A6_0F12, true, false).zen4.part);
    }

    #[test]
    fn each_build_keeps_its_own_part_and_instructions() {
        assert_eq!(
            Cpu::from_cpuid(AMD, 0x00B4_0F40, true, true),
            Cpu { zen5: Build { part: true, instructions: true }, zen4: Build { part: false, instructions: true } }
        );
        assert_eq!(
            Cpu::from_cpuid(AMD, 0x00A6_0F12, true, false),
            Cpu { zen5: Build { part: false, instructions: false }, zen4: Build { part: true, instructions: true } }
        );
        assert_eq!(Cpu::from_cpuid(b"GenuineIntel", 0x000B_0671, false, false), Cpu::default());
    }
}

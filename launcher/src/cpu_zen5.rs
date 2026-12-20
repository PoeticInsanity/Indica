// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const ZEN5_FAMILY: u32 = 0x1A;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cpu {
    pub zen5: bool,
    pub instructions: bool,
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
            Cpu { zen5: &vendor == b"AuthenticAMD" && family(eax) == ZEN5_FAMILY, instructions: znver5_instructions() }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            Cpu::default()
        }
    }
}

fn family(eax: u32) -> u32 {
    let base = (eax >> 8) & 0xF;
    if base == 0xF { base + ((eax >> 20) & 0xFF) } else { base }
}

#[cfg(target_arch = "x86_64")]
fn znver5_instructions() -> bool {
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
        && has!("avxvnni")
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
        && has!("avx512vp2intersect")
}

#[cfg(test)]
mod tests {
    use super::family;

    #[test]
    fn the_family_adds_the_extended_one() {
        assert_eq!(family(0x00B4_0F00), 0x1A);
        assert_eq!(family(0x00A6_0F12), 0x19);
        assert_eq!(family(0x0009_06A3), 0x6);
    }
}

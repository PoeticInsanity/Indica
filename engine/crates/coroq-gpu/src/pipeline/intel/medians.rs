// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::HwStage;
use coroq_shader::emit::{HostShader, IntelProfile, with_intel_profile};
use coroq_shader::native::StageIo;
use windows::Win32::Graphics::Direct3D12::{D3D12_COMPARISON_FUNC_ALWAYS, D3D12_STENCIL_OP_KEEP};

use super::super::amd::pictures::{Pictures, SIDE, made, part, state};

const FAST: &str = "COROQ_FAST_FP";

const MEDIANS: [u32; 32] = [
    0x7E00_1100, 0x7E02_1101, 0x3402_0285, 0x3800_0300,
    0x2C02_0080, 0x3602_0287, 0x7D8A_0287, 0x4A02_02C3, 0x7E02_0B01, 0x0202_02FF, 0x7FC0_0000,
    0x2C04_0083, 0x3604_0487, 0x7D8A_0487, 0x4A04_04C3, 0x7E04_0B02, 0x0204_04FF, 0x7FC0_0000,
    0x2C06_0086, 0x3606_0687, 0x7D8A_0687, 0x4A06_06C3, 0x7E06_0B03, 0x0206_06FF, 0x7FC0_0000,
    0xD557_0004, 0x040E_0501, 0xF800_000F, 0x0302_0104, 0xF800_181F, 0x0404_0404, 0xBF81_0000,
];

fn medians(as_bits: bool) -> HostShader {
    let io = StageIo::Ps { inputs: Vec::new(), input_addr: 0b1111 << 8, db_shader_control: 0, patches: Vec::new() };
    let targets = part(&[("SV_Target", 0, 64, 15), ("SV_Target", 1, 64, 15)]);
    with_intel_profile(IntelProfile::of(&[(IntelProfile::MEDIAN_BITS, as_bits)]), || {
        made(HwStage::Ps, io, &MEDIANS, part(&[("SV_Position", 0, 1, 15)]), targets, false)
    })
}

fn in_exact_floats() {
    let name = concat!(module_path!(), "::a_median_picked_as_bits_is_the_consoles");
    let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"])
        .env(FAST, "0")
        .output()
        .expect("the test in a process of its own");
    let said = String::from_utf8_lossy(&output.stdout);
    let passed = output.status.success() && said.contains("1 passed");
    assert!(passed, "{}\n{said}\n{}", output.status, String::from_utf8_lossy(&output.stderr));
}

#[test]
fn a_median_picked_as_bits_is_the_consoles() {
    if std::env::var(FAST).as_deref() != Ok("0") {
        return in_exact_floats();
    }
    let _alone = crate::host::software_device_alone();
    let pictures = Pictures::new();
    let [plain, bits] = [false, true].map(medians);
    assert_ne!(plain.dxil, bits.dxil);
    let [plain, bits] = [plain, bits].map(|s| {
        pictures.drawn(&s, state(D3D12_COMPARISON_FUNC_ALWAYS, D3D12_STENCIL_OP_KEEP), 0.0)[0].clone()
    });
    assert_eq!(plain, bits);
    let mut without_a_number = 0;
    for (n, pixel) in bits.chunks_exact(4).enumerate() {
        let [got, a, b, c] = [0, 1, 2, 3].map(|k| f32::from_bits(pixel[k]));
        let picked = |at: usize| match n >> at & 7 {
            7 => None,
            i => Some(i as f32 - 3.0),
        };
        for (v, at) in [(a, 0), (b, 3), (c, 6)] {
            assert_eq!(Some(v).filter(|v| !v.is_nan()), picked(at), "pixel {n}");
        }
        let expected = if a.is_nan() || b.is_nan() || c.is_nan() {
            without_a_number += 1;
            a.min(b).min(c)
        } else {
            a.max(b).min(c).max(a.min(b))
        };
        assert!(got == expected || (got.is_nan() && expected.is_nan()), "pixel {n}: {got}, not {expected} of {a} {b} {c}");
    }
    assert_eq!((bits.len(), without_a_number), ((4 * SIDE * SIDE) as usize, 2 * (512 - 343)));
}

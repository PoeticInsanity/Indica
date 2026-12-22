// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::{self, HostShader};
use coroq_shader::native::StageIo;
use coroq_shader::{Container, FourCC, HwStage};
use windows::Win32::Graphics::Direct3D12::*;

use super::pictures::{BEFORE, CLEARED, Pictures, SIDE, WRITTEN, made, part, state};

const DITHER: [u32; 19] = [
    0xBE88_047E, 0xBEFE_0A7E, 0xBE8A_047E, 0x7E08_1100, 0x3608_0889, 0x7D2A_0880, 0x8A88_7E08, 0xBF84_0007, 0xBEFE_040A,
    0x87FE_087E, 0xF800_000F, 0x0302_0100, 0xF800_181F, 0x0202_0202, 0xBF81_0000, 0xBEFE_0408, 0xF800_1890, 0, 0xBF81_0000,
];

fn dither(leave: bool) -> HostShader {
    let io = StageIo::Ps { inputs: Vec::new(), input_addr: 0b1111 << 8, db_shader_control: 0, patches: Vec::new() };
    let targets = part(&[("SV_Target", 0, 64, 15), ("SV_Target", 1, 64, 15)]);
    made(HwStage::Ps, io, &DITHER, part(&[("SV_Position", 0, 1, 15)]), targets, leave)
}

fn calls(shader: &HostShader, name: &str) -> bool {
    let sought: Vec<u32> = name
        .bytes()
        .map(|b| u32::from(b & 31) | 32 | u32::from(b >> 5) << 6)
        .flat_map(|chunks| (0..12).map(move |n| chunks >> n & 1))
        .collect();
    let bits: Vec<u32> = shader.dxil.iter().flat_map(|&b| (0..8).map(move |n| u32::from(b) >> n & 1)).collect();
    bits.windows(sought.len()).any(|w| w == sought)
}

fn outputs(shader: &HostShader) -> String {
    let c = Container::parse(&shader.dxil).expect("a container");
    String::from_utf8_lossy(c.part(FourCC::OSG1).expect("outputs").data).into_owned()
}

#[test]
fn a_masked_pixel_leaves_what_a_discarded_one_leaves() {
    let _alone = crate::host::software_device_alone();
    let pictures = Pictures::new();
    for leave in [false, true] {
        let plain = dither(leave);
        let masked = emit::with_drops_masked(|| dither(leave));
        assert!(calls(&plain, "dx.op.discard") && !calls(&masked, "dx.op.discard"), "leave {leave}: the discards");
        assert!(!outputs(&plain).contains("SV_Coverage"));
        assert!(outputs(&masked).contains("SV_Depth") && outputs(&masked).contains("SV_Coverage"));
        for (depth, fails, cleared) in [
            (D3D12_COMPARISON_FUNC_GREATER_EQUAL, D3D12_STENCIL_OP_KEEP, 0.0),
            (D3D12_COMPARISON_FUNC_GREATER_EQUAL, D3D12_STENCIL_OP_INVERT, 0.5),
            (D3D12_COMPARISON_FUNC_LESS_EQUAL, D3D12_STENCIL_OP_INVERT, 0.5),
            (D3D12_COMPARISON_FUNC_ALWAYS, D3D12_STENCIL_OP_KEEP, 1.0),
        ] {
            let [expected, got] = [&plain, &masked].map(|s| pictures.drawn(s, state(depth, fails), cleared));
            let case = format!("leave {leave}, depth test {}, cleared to {cleared}", depth.0);
            for (n, (a, b)) in expected.iter().zip(&got).enumerate() {
                let differ = a.iter().zip(b).filter(|(a, b)| a != b).count();
                assert_eq!((a.len(), differ), (b.len(), 0), "{case}: plane {n}");
            }
            for (at, &stencil) in expected[3].iter().enumerate() {
                let dropped = at as u32 % SIDE & 9 != 0;
                assert!(!dropped || stencil == u32::from(BEFORE), "{case}: a dropped pixel at {at}");
                assert!(dropped || cleared == 0.5 || stencil == u32::from(WRITTEN), "{case}: a kept pixel at {at}");
            }
            let kept = expected[0].chunks_exact(4).filter(|c| c[0] != CLEARED.to_bits()).count();
            assert!(kept > 0 && kept <= (SIDE * SIDE / 4) as usize, "{case}: {kept} pixels drawn");
        }
    }
}

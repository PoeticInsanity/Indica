// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::dxbc::{Container, FourCC};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_ROOT_SIGNATURE_FLAG_DENY_AMPLIFICATION_SHADER_ROOT_ACCESS, D3D12_ROOT_SIGNATURE_FLAG_DENY_MESH_SHADER_ROOT_ACCESS,
    D3D12_SHADER_VISIBILITY_AMPLIFICATION, D3D12_SHADER_VISIBILITY_MESH,
};

use super::sheet::{Feature, Offer};

const NEEDS: [(u64, Feature); 10] = [
    (0x21, Feature::Doubles),
    (0x200, Feature::StencilRef),
    (0x1000, Feature::OrderedViews),
    (0x2_0000, Feature::Barycentrics),
    (0x4_0000, Feature::Native16),
    (0x40_0000, Feature::TypedAtomics),
    (0x80_0000, Feature::GroupAtomics),
    (0x1000_0000, Feature::HeapAtomics),
    (0x2000_0000, Feature::TextureOps),
    (0x4000_0000, Feature::MsaaWrites),
];

const INNER_COVERAGE: u64 = 0x400;
const SHADING_RATE: u64 = 0x8_0000;
const RAY_QUERIES: u64 = 0x10_0000;
const FEEDBACK: u64 = 0x20_0000;

const STAGE_INFO: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Program {
    pub(super) model: i32,
    pub(super) flags: u64,
    pub(super) waves: [u32; 2],
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4).map(|bytes| u32::from_le_bytes(bytes.try_into().expect("four bytes")))
}

pub(super) fn roots_name_mesh_stages(blob: &[u8]) -> bool {
    const PARAMETER: usize = 12;
    let named = |data: &[u8]| {
        let [many, first, flags] = [4, 8, 20].map(|at| word(data, at).unwrap_or(0));
        let denied = D3D12_ROOT_SIGNATURE_FLAG_DENY_AMPLIFICATION_SHADER_ROOT_ACCESS | D3D12_ROOT_SIGNATURE_FLAG_DENY_MESH_SHADER_ROOT_ACCESS;
        let seen_by = |i: usize| word(data, first as usize + PARAMETER * i + 4).map(|stage| stage as i32);
        let stages = [D3D12_SHADER_VISIBILITY_AMPLIFICATION, D3D12_SHADER_VISIBILITY_MESH].map(|stage| Some(stage.0));
        flags & denied.0 as u32 != 0 || (0..many as usize).any(|i| stages.contains(&seen_by(i)))
    };
    Container::parse(blob).is_ok_and(|container| container.part(FourCC::RTS0).is_some_and(|part| named(part.data)))
}

pub(super) fn read(code: &[u8]) -> Option<Program> {
    let container = Container::parse(code).ok()?;
    let version = word(container.part(FourCC::DXIL)?.data, 0)?;
    let flags = container.part(FourCC::SFI0).map(|part| part.data);
    let half = |at| flags.and_then(|data| word(data, at)).map_or(0, u64::from);
    let state = container.part(FourCC::PSV0).map(|part| part.data);
    let lanes = |at| state.and_then(|data| word(data, 4 + STAGE_INFO + at));
    Some(Program {
        model: (version & 0xFF) as i32,
        flags: half(0) | half(4) << 32,
        waves: [lanes(0).unwrap_or(0), lanes(4).unwrap_or(u32::MAX)],
    })
}

pub(super) fn missing(offer: &Offer, code: &[u8]) -> Option<String> {
    let program = read(code)?;
    if program.model > offer.shader_model {
        return Some(format!(
            "a program of shader model {}.{}, over the card's {}.{}",
            program.model >> 4,
            program.model & 15,
            offer.shader_model >> 4,
            offer.shader_model & 15
        ));
    }
    if let Some((_, feature)) =
        NEEDS.into_iter().find(|&(flag, feature)| program.flags & flag != 0 && !offer.features.has(feature))
    {
        return Some(format!("a program with {}", feature.name()));
    }
    let tiers = [
        (INNER_COVERAGE, offer.conservative >= 3, "inner coverage"),
        (SHADING_RATE, offer.shading_rates > 0, "a shading rate"),
        (RAY_QUERIES, offer.ray_tracing >= 11, "ray queries"),
        (FEEDBACK, offer.feedback > 0, "sampler feedback"),
    ];
    if let Some((.., what)) = tiers.into_iter().find(|&(flag, there, _)| program.flags & flag != 0 && !there) {
        return Some(format!("a program with {what}"));
    }
    let [least, most] = program.waves;
    (least > offer.waves[1] || most < offer.waves[0]).then(|| {
        format!("a program for waves of {least} to {most}, the card's are of {} to {}", offer.waves[0], offer.waves[1])
    })
}

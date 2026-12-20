// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_D3D12_OPTIONS3, D3D12_FEATURE_DATA_D3D12_OPTIONS3, D3D12_SHADER_BYTECODE, ID3D12Device,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_UNKNOWN};

const EMPTY_PS: &[u8] = include_bytes!("empty_ps.dxil");

const INTEL: u32 = 0x8086;

fn asked(value: Option<&str>, alchemist: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off") => false,
        Some("1" | "on") => true,
        _ => alchemist,
    }
}

fn alchemist_for(intel: bool, barycentrics: Option<bool>) -> bool {
    intel && barycentrics == Some(false)
}

fn barycentrics(device: &ID3D12Device) -> Option<bool> {
    let mut data = D3D12_FEATURE_DATA_D3D12_OPTIONS3::default();
    unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS3,
            (&raw mut data).cast(),
            size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS3>() as u32,
        )
    }
    .is_ok()
    .then(|| data.BarycentricsSupported.as_bool())
}

fn on(device: &ID3D12Device) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let alchemist = alchemist_for(crate::host::vendor() == INTEL, barycentrics(device));
        let on = asked(std::env::var("COROQ_DEPTH_ONLY_PS").ok().as_deref(), alchemist);
        if on {
            tracing::info!(
                alchemist,
                "pipelines: depth-only mesh pipelines take an empty pixel stage (COROQ_DEPTH_ONLY_PS: auto on Intel \
                 cards without barycentrics, 0 off, 1 on)"
            );
        }
        on
    })
}

pub(super) fn pixel(
    device: &ID3D12Device,
    stages: usize,
    depth: DXGI_FORMAT,
    ps: D3D12_SHADER_BYTECODE,
) -> D3D12_SHADER_BYTECODE {
    if stages == 1 && depth != DXGI_FORMAT_UNKNOWN && on(device) {
        D3D12_SHADER_BYTECODE { pShaderBytecode: EMPTY_PS.as_ptr().cast(), BytecodeLength: EMPTY_PS.len() }
    } else {
        ps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_empty_pixel_program_is_a_signed_container() {
        assert_eq!(&EMPTY_PS[..4], b"DXBC");
        assert!(EMPTY_PS[4..20].iter().any(|&b| b != 0));
    }

    #[test]
    fn it_is_on_by_default_only_on_intel_cards_without_barycentrics() {
        assert!(alchemist_for(true, Some(false)));
        assert!(!alchemist_for(true, Some(true)));
        assert!(!alchemist_for(true, None));
        assert!(!alchemist_for(false, Some(false)));
        assert!(asked(None, true));
        assert!(!asked(None, false));
        assert!(!asked(Some("0"), true));
        assert!(!asked(Some(" OFF "), true));
        assert!(asked(Some("1"), false));
        assert!(asked(Some("on"), false));
        assert!(asked(Some("other"), true));
        assert!(!asked(Some("other"), false));
    }
}

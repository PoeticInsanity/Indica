// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port for frame-generation picture planes (source
// stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATES,
    ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};

use super::{OVER_REST, Over, PICTURE_REST, Pictures, Uses, describe};

pub(super) fn can_copy(scene: DXGI_FORMAT, output: DXGI_FORMAT, guard: bool) -> bool {
    !guard || scene == output
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Route {
    Generated,
    Native,
    Kept,
}

pub(super) fn after_evaluation(feature: bool, success: bool, recover: bool) -> Route {
    if feature && success {
        Route::Generated
    } else if recover {
        Route::Native
    } else {
        Route::Kept
    }
}

pub(super) fn reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_FG_REUSE_SCENE").is_ok_and(|v| v.trim() == "1"))
}

pub(super) fn prepare(
    slot: Option<&Arc<Pictures>>,
    key: (u32, u32, i32),
    count: usize,
    over: &[Over<'_>],
    reuse: bool,
    mut make: impl FnMut(&D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES) -> Option<ID3D12Resource>,
) -> Option<Arc<Pictures>> {
    let (descs, over_for): (Vec<_>, Vec<_>) =
        over.iter().map(|plane| describe(&plane.0.texture)).unzip();
    let matching = slot.filter(|p| p.made_for == key && p.generated.len() == count);
    if let Some(p) = matching.filter(|p| p.over_for == over_for) {
        return Some(p.clone());
    }
    let (kept, generated, uses) = scene(
        matching.filter(|_| reuse).map(Arc::as_ref),
        key,
        count,
        &mut make,
    )?;
    let over = descs
        .into_iter()
        .zip(over)
        .map(|(mut desc, plane)| {
            desc.Alignment = 0;
            desc.Flags = D3D12_RESOURCE_FLAG_NONE;
            Some((make(&desc, OVER_REST)?, plane.1))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Arc::new(Pictures {
        kept,
        small: OnceLock::new(),
        generated,
        uses,
        over,
        made_for: key,
        over_for,
    }))
}

pub(super) fn scene_desc(key: (u32, u32, i32)) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(key.0),
        Height: key.1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT(key.2),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    }
}

fn scene(
    slot: Option<&Pictures>,
    key: (u32, u32, i32),
    count: usize,
    mut make: impl FnMut(&D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES) -> Option<ID3D12Resource>,
) -> Option<(ID3D12Resource, Vec<ID3D12Resource>, Arc<Uses>)> {
    if let Some(p) = slot {
        return Some((p.kept.clone(), p.generated.clone(), p.uses.clone()));
    }
    let desc = scene_desc(key);
    let kept = make(&desc, PICTURE_REST)?;
    let generated = (0..count)
        .map(|_| make(&desc, PICTURE_REST))
        .collect::<Option<Vec<_>>>()?;
    Some((kept, generated, Arc::default()))
}

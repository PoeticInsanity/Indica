// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::CString;
use std::sync::Mutex;

use coroq_shader::emit::emulated::GROUP_NUMBER;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_UINT;
use windows::core::PCSTR;

use super::super::{GraphicsState, depth_bias, mesh_raster};
use super::lock;
use crate::host::host;
use crate::memory::host_pools::Pool;

pub(crate) const MOST_GROUPS: u32 = 65_535;
pub(crate) const NUMBERS_SLOT: u32 = 31;
pub(crate) const NUMBERS_BYTES: u32 = MOST_GROUPS * 4;

#[derive(Clone, Copy)]
pub(crate) struct Draws {
    pub(crate) corners: u32,
    pub(crate) numbers: u64,
    pub(crate) records: &'static ID3D12Resource,
}

unsafe impl Send for Draws {}
unsafe impl Sync for Draws {}

struct Kept(&'static ID3D12Resource);

unsafe impl Send for Kept {}

fn kept(key: u32, words: impl FnOnce() -> Vec<u32>) -> Option<&'static ID3D12Resource> {
    static MADE: Mutex<Vec<(u32, Kept)>> = Mutex::new(Vec::new());
    let mut made = lock(&MADE);
    if let Some((_, buffer)) = made.iter().find(|(k, _)| *k == key) {
        return Some(buffer.0);
    }
    let what = if key == 0 { "mesh groups' numbers" } else { "mesh groups' draws, one group each" };
    let buffer = Box::leak(Box::new(host()?.static_buffer(Pool::Geometry, &words(), what)?));
    made.push((key, Kept(buffer)));
    Some(buffer)
}

fn records(corners: u32) -> Vec<u32> {
    (0..MOST_GROUPS).flat_map(|group| [corners, 1, 0, group]).collect()
}

impl Draws {
    pub(super) fn of(primitives: u32) -> Option<Draws> {
        let corners = 3 * primitives;
        let numbers = kept(0, || (0..MOST_GROUPS).collect())?;
        Some(Draws {
            corners,
            numbers: unsafe { numbers.GetGPUVirtualAddress() },
            records: kept(corners, || records(corners))?,
        })
    }
}

pub(super) fn without_mesh(g: &GraphicsState) -> GraphicsState {
    let name = CString::new(GROUP_NUMBER).expect("a name without a zero byte");
    let number = D3D12_INPUT_ELEMENT_DESC {
        SemanticName: PCSTR(name.as_ptr().cast()),
        SemanticIndex: 0,
        Format: DXGI_FORMAT_R32_UINT,
        InputSlot: NUMBERS_SLOT,
        AlignedByteOffset: 0,
        InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA,
        InstanceDataStepRate: 1,
    };
    GraphicsState {
        blend: g.blend,
        sample_mask: g.sample_mask,
        rasterizer: mesh_raster::rasterizer(g.rasterizer, mesh_raster::conservative_kept()),
        title_bias: depth_bias::TitleBias::default(),
        depth: g.depth,
        depth_bounds: g.depth_bounds,
        inputs: vec![number],
        names: vec![name],
        strip_cut: D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_DISABLED,
        topology: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        targets: g.targets,
        depth_format: g.depth_format,
        samples: g.samples,
    }
}

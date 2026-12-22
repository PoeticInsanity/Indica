// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{D3D12_COMMAND_LIST_TYPE_COMPUTE, ID3D12GraphicsCommandList7};

use super::{
    ACCESS_COMMON, ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, ACCESS_INDIRECT_ARGUMENT, ACCESS_NO_ACCESS, ACCESS_SHADER_RESOURCE,
    ACCESS_UNORDERED_ACCESS, ENTRY_LIMIT, GROUP_LIMIT, GlobalBarrier, GuestGroup, GuestTextureBarrier, KIND_TEXTURE,
    LAYOUT_COMMON, LAYOUT_COPY_DEST, LAYOUT_COPY_SOURCE, LAYOUT_DEPTH_STENCIL_READ, LAYOUT_DEPTH_STENCIL_WRITE,
    LAYOUT_GENERIC_READ, LAYOUT_RENDER_TARGET, LAYOUT_RESOLVE_DEST, LAYOUT_RESOLVE_SOURCE, LAYOUT_SHADER_RESOURCE,
    LAYOUT_SHADING_RATE_SOURCE, LAYOUT_UNORDERED_ACCESS, SYNC_ALL, SYNC_ALL_SHADING, SYNC_COMPUTE_SHADING, SYNC_COPY,
    SYNC_EXECUTE_INDIRECT, SYNC_NONE, SYNC_SPLIT, TextureBarrier, unordered_layout,
};
use crate::device::object::This;
use crate::host::compute_queue::{asynchronous, tally};

const SYNC_RAYTRACING: u32 = 0x100;
const SYNC_NON_PIXEL_SHADING: u32 = 0x2000;
const SYNC_POSTBUILD: u32 = 0x4000;
const SYNC_CLEAR_UAV: u32 = 0x8000;
const SYNC_BUILD: u32 = 0x80_0000;
const SYNC_COPY_STRUCTURE: u32 = 0x100_0000;
const ACCESS_CONSTANT_BUFFER: u32 = 0x2;
const ACCESS_STRUCTURES: u32 = 0x4000 | 0x8000;

const SYNCS: u32 = SYNC_ALL
    | SYNC_COMPUTE_SHADING
    | SYNC_RAYTRACING
    | SYNC_COPY
    | SYNC_EXECUTE_INDIRECT
    | SYNC_ALL_SHADING
    | SYNC_NON_PIXEL_SHADING
    | SYNC_POSTBUILD
    | SYNC_CLEAR_UAV
    | SYNC_BUILD
    | SYNC_COPY_STRUCTURE
    | SYNC_SPLIT;

const ACCESSES: u32 = ACCESS_CONSTANT_BUFFER
    | ACCESS_UNORDERED_ACCESS
    | ACCESS_SHADER_RESOURCE
    | ACCESS_INDIRECT_ARGUMENT
    | ACCESS_COPY_DEST
    | ACCESS_COPY_SOURCE
    | ACCESS_STRUCTURES;

pub(crate) fn graphics_only(layout: u32) -> bool {
    matches!(
        layout,
        LAYOUT_RENDER_TARGET
            | LAYOUT_DEPTH_STENCIL_WRITE
            | LAYOUT_DEPTH_STENCIL_READ
            | LAYOUT_RESOLVE_SOURCE
            | LAYOUT_RESOLVE_DEST
            | LAYOUT_SHADING_RATE_SOURCE
            | 18..=23
    )
}

pub(crate) fn moves_graphics_layout(barrier: &TextureBarrier) -> bool {
    barrier.layout.into_iter().any(graphics_only)
}

pub(crate) fn starts_in(list: &crate::host::HostList, layout: u32) -> u32 {
    if list.list.on_compute() && graphics_only(layout) { LAYOUT_COMMON } else { layout }
}

fn on_any_queue(layout: u32) -> u32 {
    match layout {
        24 => LAYOUT_COMMON,
        25 => LAYOUT_GENERIC_READ,
        26 => LAYOUT_UNORDERED_ACCESS,
        27 => LAYOUT_SHADER_RESOURCE,
        28 => LAYOUT_COPY_SOURCE,
        29 => LAYOUT_COPY_DEST,
        layout => layout,
    }
}

pub(super) fn shared_layout(layout: u32) -> u32 {
    if asynchronous() { on_any_queue(layout) } else { layout }
}

pub(super) fn shared_with_graphics(r: &GuestTextureBarrier) -> Option<GuestTextureBarrier> {
    r.layout.iter().any(|&layout| shared_layout(layout) != layout).then(|| on_any_queue_of(r))
}

fn on_any_queue_of(r: &GuestTextureBarrier) -> GuestTextureBarrier {
    let access = |side: usize| {
        let [layout, access] = [r.layout[side], r.access[side]];
        if layout == 24 && access != ACCESS_NO_ACCESS && access & ACCESS_UNORDERED_ACCESS != 0 { ACCESS_COMMON } else { access }
    };
    GuestTextureBarrier {
        sync: r.sync,
        access: [access(0), access(1)],
        layout: r.layout.map(on_any_queue),
        resource: r.resource,
        sub: r.sub,
        flags: r.flags,
        _pad: 0,
    }
}

pub(crate) fn needs_graphics(count: u32, groups: *const u8) -> bool {
    if groups.is_null() || count > GROUP_LIMIT {
        return false;
    }
    let groups = unsafe { std::slice::from_raw_parts(groups.cast::<GuestGroup>(), count as usize) };
    groups
        .iter()
        .filter(|g| g.kind == KIND_TEXTURE && !g.records.is_null() && g.count != 0 && g.count <= ENTRY_LIMIT)
        .flat_map(|g| unsafe { std::slice::from_raw_parts(g.records.cast::<GuestTextureBarrier>(), g.count as usize) })
        .any(|r| takes_graphics(r.resource as This, r.layout))
}

pub(crate) fn takes_graphics(resource: This, layout: [u32; 2]) -> bool {
    layout.into_iter().any(graphics_only) || draws_a_plane(resource, layout)
}

fn draws_a_plane(resource: This, layout: [u32; 2]) -> bool {
    unordered_layout(layout[0])
        && !unordered_layout(layout[1])
        && crate::textures::resource::depth_and_unordered(resource)
        && crate::textures::resource::host_side(resource).and_then(|(_, twin)| twin).is_some_and(|twin| twin.has_plane())
}

pub(crate) fn on_compute(list: &ID3D12GraphicsCommandList7) -> bool {
    (cfg!(test) || asynchronous()) && unsafe { list.GetType() } == D3D12_COMMAND_LIST_TYPE_COMPUTE
}

fn sync(sync: u32) -> u32 {
    let kept = sync & SYNCS;
    if kept == sync || kept & SYNC_ALL != 0 { kept } else { kept | SYNC_COMPUTE_SHADING }
}

fn access(access: u32) -> u32 {
    if access == ACCESS_NO_ACCESS { access } else { access & ACCESSES }
}

fn legal(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
    let sides = |s: [u32; 2], a: [u32; 2]| s.map(sync) == s && a.map(access) == a;
    globals.iter().all(|g| sides(g.sync, g.access))
        && textures.iter().all(|t| sides(t.sync, t.access) && !moves_graphics_layout(t))
}

pub(super) struct Legal {
    pub(super) globals: Vec<GlobalBarrier>,
    pub(super) textures: Vec<TextureBarrier>,
}

pub(super) fn cleaned(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> Option<Legal> {
    if legal(globals, textures) {
        return None;
    }
    let globals = globals
        .iter()
        .map(|g| {
            let whole = g.access.map(access);
            let access = if whole == g.access { g.access } else { [ACCESS_COMMON; 2] };
            GlobalBarrier { sync: g.sync.map(sync), access }
        })
        .collect();
    let mut moved = 0;
    let textures = textures
        .iter()
        .map(|t| {
            let mut cleaned = TextureBarrier { sync: t.sync.map(sync), access: t.access.map(access), ..*t };
            for (layout, access) in cleaned.layout.iter_mut().zip(&mut cleaned.access) {
                if graphics_only(*layout) {
                    (*layout, *access) = (LAYOUT_COMMON, if *access == ACCESS_NO_ACCESS { *access } else { ACCESS_COMMON });
                    moved += 1;
                }
            }
            cleaned
        })
        .collect();
    tally::cleaned(moved);
    Some(Legal { globals, textures })
}

#[cfg(test)]
mod tests;

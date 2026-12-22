// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4};

use super::super::{LAYOUT_UNDEFINED, SYNC_DEPTH_STENCIL, SYNC_VERTEX_SHADING, WHOLE, record_groups};
use super::*;
use crate::submission::barriers::SYNC_NONE;

const SYNC_DRAW: u32 = 0x2;
const SYNC_PIXEL_SHADING: u32 = 0x10;
const ACCESS_VERTEX_BUFFER: u32 = 0x1;
const ACCESS_RENDER_TARGET: u32 = 0x8;
const ACCESS_DEPTH_STENCIL_READ: u32 = 0x40;

fn global(sync: [u32; 2], access: [u32; 2]) -> GlobalBarrier {
    GlobalBarrier { sync, access }
}

fn texture(sync: [u32; 2], access: [u32; 2], layout: [u32; 2]) -> TextureBarrier {
    TextureBarrier { sync, access, layout, resource: std::ptr::null_mut(), sub: WHOLE, flags: 0 }
}

fn sides(t: &TextureBarrier) -> ([u32; 2], [u32; 2], [u32; 2]) {
    (t.sync, t.access, t.layout)
}

#[test]
fn a_call_a_compute_list_takes_is_left_as_it_is() {
    let globals = [
        global([SYNC_COMPUTE_SHADING, SYNC_EXECUTE_INDIRECT], [ACCESS_UNORDERED_ACCESS, ACCESS_INDIRECT_ARGUMENT]),
        global([SYNC_ALL; 2], [ACCESS_COMMON; 2]),
        global([SYNC_BUILD, SYNC_RAYTRACING], [0x8000, 0x4000]),
    ];
    let textures = [
        texture(
            [SYNC_NONE, SYNC_COMPUTE_SHADING],
            [ACCESS_NO_ACCESS, ACCESS_UNORDERED_ACCESS],
            [LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS],
        ),
        texture(
            [SYNC_COMPUTE_SHADING, SYNC_ALL_SHADING | SYNC_COPY],
            [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE | ACCESS_COPY_SOURCE],
            [LAYOUT_UNORDERED_ACCESS, LAYOUT_GENERIC_READ],
        ),
    ];
    assert!(cleaned(&globals, &textures).is_none());
}

#[test]
fn stages_and_accesses_a_compute_list_lacks_are_taken_out() {
    let globals = [
        global([SYNC_PIXEL_SHADING, SYNC_COMPUTE_SHADING], [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE]),
        global([SYNC_COMPUTE_SHADING, SYNC_VERTEX_SHADING | SYNC_COPY], [ACCESS_UNORDERED_ACCESS, ACCESS_VERTEX_BUFFER | ACCESS_COPY_SOURCE]),
        global([SYNC_DRAW | SYNC_ALL, SYNC_SPLIT | SYNC_DRAW], [ACCESS_COMMON; 2]),
    ];
    let textures = [texture(
        [SYNC_COMPUTE_SHADING, SYNC_PIXEL_SHADING | SYNC_COPY],
        [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE | ACCESS_DEPTH_STENCIL_READ],
        [LAYOUT_UNORDERED_ACCESS, LAYOUT_GENERIC_READ],
    )];
    let legal = cleaned(&globals, &textures).expect("some of it is for graphics");
    assert_eq!(legal.globals[0], global([SYNC_COMPUTE_SHADING; 2], [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE]));
    assert_eq!(legal.globals[1], global([SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING | SYNC_COPY], [ACCESS_COMMON; 2]));
    assert_eq!(legal.globals[2], global([SYNC_ALL, SYNC_SPLIT | SYNC_COMPUTE_SHADING], [ACCESS_COMMON; 2]));
    assert_eq!(
        sides(&legal.textures[0]),
        (
            [SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING | SYNC_COPY],
            [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE],
            [LAYOUT_UNORDERED_ACCESS, LAYOUT_GENERIC_READ],
        )
    );
}

#[test]
fn a_graphics_layout_left_at_the_end_becomes_common() {
    let textures = [
        texture(
            [SYNC_DEPTH_STENCIL, SYNC_COMPUTE_SHADING],
            [ACCESS_DEPTH_STENCIL_READ, ACCESS_SHADER_RESOURCE],
            [LAYOUT_DEPTH_STENCIL_READ, LAYOUT_SHADER_RESOURCE],
        ),
        texture(
            [SYNC_COMPUTE_SHADING, SYNC_NONE],
            [ACCESS_SHADER_RESOURCE, ACCESS_NO_ACCESS],
            [LAYOUT_SHADER_RESOURCE, LAYOUT_RENDER_TARGET],
        ),
    ];
    let legal = cleaned(&[], &textures).expect("two layouts of a graphics queue");
    assert_eq!(
        sides(&legal.textures[0]),
        ([SYNC_COMPUTE_SHADING; 2], [ACCESS_COMMON, ACCESS_SHADER_RESOURCE], [LAYOUT_COMMON, LAYOUT_SHADER_RESOURCE])
    );
    assert_eq!(
        sides(&legal.textures[1]),
        ([SYNC_COMPUTE_SHADING, SYNC_NONE], [ACCESS_SHADER_RESOURCE, ACCESS_NO_ACCESS], [LAYOUT_SHADER_RESOURCE, LAYOUT_COMMON])
    );
}

#[test]
fn only_layouts_of_a_graphics_queue_ask_for_a_graphics_list() {
    let graphics: Vec<u32> = (0..32).filter(|&layout| graphics_only(layout)).collect();
    assert_eq!(graphics, [2, 4, 5, 9, 10, 11, 18, 19, 20, 21, 22, 23]);
    assert!(!graphics_only(LAYOUT_UNDEFINED));
}

fn title(layout: [u32; 2], access: [u32; 2]) -> GuestTextureBarrier {
    GuestTextureBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access, layout, resource: 0, sub: WHOLE, flags: 0, _pad: 0 }
}

#[test]
fn the_compute_queues_own_layouts_become_those_both_queues_take() {
    let neutral: Vec<u32> = (24..30).map(on_any_queue).collect();
    assert_eq!(neutral, [LAYOUT_COMMON, LAYOUT_GENERIC_READ, LAYOUT_UNORDERED_ACCESS, LAYOUT_SHADER_RESOURCE, LAYOUT_COPY_SOURCE, LAYOUT_COPY_DEST]);
    assert!((0..24).chain(30..32).all(|layout| on_any_queue(layout) == layout));
    let r = on_any_queue_of(&title([24, 26], [ACCESS_UNORDERED_ACCESS; 2]));
    assert_eq!((r.layout, r.access), ([LAYOUT_COMMON, LAYOUT_UNORDERED_ACCESS], [ACCESS_COMMON, ACCESS_UNORDERED_ACCESS]));
    let read = on_any_queue_of(&title([24, 25], [ACCESS_SHADER_RESOURCE; 2]));
    assert_eq!((read.layout, read.access), ([LAYOUT_COMMON, LAYOUT_GENERIC_READ], [ACCESS_SHADER_RESOURCE; 2]));
}

#[test]
fn a_barrier_group_tells_whether_it_needs_a_graphics_list() {
    let asks = |layout: [u32; 2]| {
        let records = [title([LAYOUT_GENERIC_READ, LAYOUT_UNORDERED_ACCESS], [ACCESS_COMMON; 2]), title(layout, [ACCESS_COMMON; 2])];
        let group = GuestGroup { kind: KIND_TEXTURE, count: records.len() as u32, records: records.as_ptr().cast() };
        needs_graphics(1, (&raw const group).cast())
    };
    assert!(asks([LAYOUT_RENDER_TARGET, LAYOUT_SHADER_RESOURCE]));
    assert!(asks([LAYOUT_GENERIC_READ, 19]));
    assert!(!asks([LAYOUT_GENERIC_READ, LAYOUT_UNORDERED_ACCESS]));
    assert!(!asks([26, 27]));
    assert!(!needs_graphics(1, std::ptr::null()));
}

fn device() -> ID3D12Device {
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
        let adapter: IDXGIAdapter1 = factory.EnumWarpAdapter().expect("WARP");
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("WARP device");
        device.expect("WARP device")
    }
}

#[test]
fn a_compute_list_closes_after_barriers_written_for_graphics() {
    let _alone = crate::host::software_device_alone();
    let device = device();
    let lists = |kind| unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("allocator");
        let list: ID3D12GraphicsCommandList7 = device.CreateCommandList(0, kind, &allocator, None).expect("list");
        (allocator, list)
    };
    let (_graphics_allocator, graphics) = lists(D3D12_COMMAND_LIST_TYPE_DIRECT);
    let (_compute_allocator, compute) = lists(D3D12_COMMAND_LIST_TYPE_COMPUTE);
    assert!(!on_compute(&graphics) && on_compute(&compute));
    let wait = global([SYNC_PIXEL_SHADING | SYNC_DEPTH_STENCIL, SYNC_DRAW], [ACCESS_RENDER_TARGET, ACCESS_SHADER_RESOURCE]);
    record_groups(&compute, &[wait], &[]);
    unsafe { compute.Close() }.expect("the barrier was made legal");
    unsafe { graphics.Close() }.expect("closed");
}

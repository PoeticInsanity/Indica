// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::c_void;

use super::program::code::*;
use super::program::{
    self, CBV, COMPUTE, DESCRIPTOR, Element, PIXEL, POSITION_ELEMENT, Parameter, SRV, Stage, TABLE, TARGET_ELEMENT, UAV, Used, VERTEX,
};
use super::Has;
use super::calls::Calls;
use super::mesh::{self, Meshes};
use super::prepass::Prepass;
use super::rays::Rays;
use super::shade::{D32, Shade};
use super::stock::Stock;
use crate::device::object::This;
use crate::device::root_size;
use crate::device::title_device::{self, newer};
use crate::diag::card_time::name_guest_phase;
use crate::host::arc::overlap::in_skinning;
use crate::textures::resource::PAGEABLE_IIDS;

pub(super) const CLOSE: usize = 9;

pub(super) fn call<const N: usize>(this: This, slot: usize, args: [u64; N]) -> u64 {
    let mut all = [0; 11];
    all[..N].copy_from_slice(&args);
    let [a, b, c, d, e, f, g, h, i, j, k] = all;
    type Method = extern "system" fn(This, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u64;
    let method = unsafe { std::mem::transmute::<*const (), Method>((*this).table().add(slot).read()) };
    method(this, a, b, c, d, e, f, g, h, i, j, k)
}

pub(super) fn at<T: ?Sized>(value: &T) -> u64 {
    std::ptr::from_ref(value).cast::<u8>() as u64
}

pub(super) fn made(this: This, slot: usize, args: &[u64]) -> This {
    let mut out: This = std::ptr::null();
    let mut all = [0; 11];
    all[..args.len()].copy_from_slice(args);
    all[args.len()] = at(&PAGEABLE_IIDS[2]);
    all[args.len() + 1] = &raw mut out as u64;
    assert_eq!(call(this, slot, all) as i32, 0, "method {slot}");
    assert!(!out.is_null());
    out
}

pub(super) fn device() -> This {
    title_device::device()
}

pub(super) fn newer_device() {
    let (mut out, version) = (std::ptr::null(), title_device::CHECKED_VERSION);
    assert_eq!(title_device::create(std::ptr::null(), &version, &title_device::DEVICE_LEVEL_INTERFACES[8], &mut out), 0);
    assert!(newer() && out == device());
}

pub(super) fn queued<const N: usize>(queue: This, slot: usize, args: [u64; N]) -> u64 {
    call(queue, if newer() && slot >= 14 { slot + 2 } else { slot }, args)
}

pub(super) fn listed<const N: usize>(list: This, slot: usize, args: [u64; N]) -> u64 {
    call(list, if newer() && slot >= 59 { slot + 2 } else { slot }, args)
}

pub(super) fn released(object: This) {
    call(object, 2, []);
}

pub(super) const DRAWS: u32 = 0;
const COMPUTES: u32 = 2;

pub(super) fn queue(kind: u32) -> This {
    made(device(), if newer() { 48 } else { 8 }, &[at(&[kind, 0, 0, 0])])
}

pub(super) fn fence() -> This {
    made(device(), 36, &[0, 0])
}

pub(super) fn allocator(kind: u32) -> This {
    made(device(), 9, &[kind.into()])
}

pub(super) fn list(kind: u32, allocator: This) -> This {
    let list = if newer() {
        made(device(), 73, &[at(&[kind, 0, 0, 0]), allocator as u64, 0])
    } else {
        made(device(), 12, &[0, kind.into(), allocator as u64, 0])
    };
    call(list, CLOSE, []);
    list
}

pub(super) fn descriptor_heap(kind: u32, count: u32, visible: bool) -> This {
    made(device(), 14, &[at(&[kind, count, u32::from(visible), 0, 0, 0, 0, 0])])
}

fn view_heap_over(memory: std::ops::Range<u64>) -> This {
    let (views, visible, len) = (0u32, 1u32, memory.end - memory.start);
    let count = (len / VIEW) as u32;
    made(device(), 14, &[at(&[u64::from(views) | u64::from(count) << 32, visible.into(), memory.start, len])])
}

pub(super) fn heap(bytes: u64) -> This {
    #[repr(C)]
    struct Desc {
        size: u64,
        properties: [u32; 5],
        _pad: u32,
        alignment: u64,
        flags: u32,
    }
    made(device(), 28, &[at(&Desc { size: bytes, properties: [1, 0, 0, 1, 1], _pad: 0, alignment: 0, flags: 0 })])
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Shape {
    dimension: u32,
    alignment: u64,
    width: u64,
    height: u32,
    depth: u16,
    mips: u16,
    format: u32,
    samples: [u32; 2],
    layout: u32,
    flags: u32,
}

pub(super) const RGBA8: u32 = 28;
pub(super) const TARGET: u32 = 1;
pub(super) const DEPTH: u32 = 2;
pub(super) const STORES: u32 = 4;

pub(super) fn shaped([width, height, slices]: [u32; 3], mips: u16, format: u32, flags: u32) -> Shape {
    Shape {
        dimension: 3,
        alignment: 0,
        width: width.into(),
        height,
        depth: slices as u16,
        mips,
        format,
        samples: [1, 0],
        layout: 0,
        flags,
    }
}

impl Shape {
    pub(super) fn in_depth(self, depth: u16, mips: u16) -> Shape {
        Shape { dimension: 4, depth, mips, ..self }
    }

    pub(super) fn with(self, flags: u32) -> Shape {
        Shape { flags, ..self }
    }
}

pub(super) fn plane(width: u32, height: u32, flags: u32) -> Shape {
    shaped([width, height, 1], 1, RGBA8, flags)
}

pub(super) fn bytes(width: u64) -> Shape {
    Shape {
        dimension: 1,
        alignment: 0,
        width,
        height: 1,
        depth: 1,
        mips: 1,
        format: 0,
        samples: [1, 0],
        layout: 1,
        flags: 0,
    }
}

extern "system" fn room(size: usize, _: u64) -> *mut c_void {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    unsafe { VirtualAlloc(std::ptr::null(), size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) }
}

extern "system" fn no_more(at: *mut c_void, _: u64) {
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
    unsafe { VirtualFree(at, 0, MEM_RELEASE) };
}

pub(super) fn rooms_of_its_own() {
    crate::textures::resource::use_allocator(room, no_more);
}

pub(super) fn committed(shape: &Shape) -> This {
    made(device(), 27, &[at(&[1u32, 0, 0, 1, 1]), 0, at(shape), 0, 0])
}

pub(super) fn placed(heap: This, offset: u64, shape: &Shape) -> This {
    made(device(), 29, &[heap as u64, offset, at(shape), 0, 0])
}

pub(super) fn at_address(memory: u64, shape: &Shape) -> This {
    made(device(), 133, &[memory, at(shape), 0, 0])
}

pub(super) fn address(resource: This) -> u64 {
    call(resource, 11, [])
}

pub(super) fn slots(heap: This) -> u64 {
    call(heap, 9, [])
}

pub(super) const VERTEX_CONSTANTS: Parameter = Parameter { kind: DESCRIPTOR, registers: 2, at: 0, slot: 0 };
pub(super) const VERTICES: Parameter = Parameter { kind: DESCRIPTOR, registers: 2, at: 2, slot: 1 };
pub(super) const PIXEL_TABLE: Parameter = Parameter { kind: TABLE, registers: 1, at: 0, slot: 2 };
pub(super) const VARIED: Element = Element { name: "TEXCOORD", value: 0, row: 1 };

pub(super) fn view(resource: u8, table: u8, slot: u8, offset: u32) -> Used {
    Used { resource, root: TABLE, offset, stride: 0, words: 8, at: table, slot }
}

pub(super) fn constants(at: u8, slot: u8) -> Used {
    Used { resource: CBV, root: DESCRIPTOR, offset: 0, stride: 0, words: 4, at, slot }
}

pub(super) fn vertices(at: u8, slot: u8) -> Used {
    Used { resource: SRV, root: DESCRIPTOR, offset: 0, stride: 16, words: 4, at, slot }
}

pub(super) fn vertex_program() -> Vec<u8> {
    let code = [
        raw_view(4, 0),
        s_buffer_load4(8, 4, 0),
        raw_view(12, 2),
        buffer_load4(4, 12, 0),
        v_add(4, 8, 4),
        v_add(5, 9, 5),
        v_mov(8, number(0)),
        v_mov(9, ONE),
        export(POSITION, [4, 5, 8, 9]),
        export(PARAMETER, [6, 7, 8, 9]),
        vec![END],
    ]
    .concat();
    let stage = Stage {
        at: VERTEX,
        parameters: &[VERTEX_CONSTANTS, VERTICES],
        used: &[constants(0, 0), vertices(2, 1)],
        data: &[(0xc8, &[6, 1, 0, 0, 0, 0]), (0x188, &[1, 0, 0, 0])],
        code: &code,
    };
    program::container(&[stage], &[], &[POSITION_ELEMENT, VARIED])
}

pub(super) fn pixel_program() -> Vec<u8> {
    let code = [
        interpolate(4, 0, 0),
        interpolate(5, 0, 1),
        v_to_integer(2, 2),
        v_to_integer(3, 3),
        s_mov(4, 0),
        s_mov(5, number(0)),
        s_load8(8, 4, 0),
        s_load8(16, 4, 32),
        image_load(6, 8, 2),
        image_load(10, 16, 2),
        v_mul(6, HALF, 6),
        v_mul(7, HALF, 7),
        v_mul(8, HALF, 8),
        v_mul(4, v(4), 10),
        v_mul(5, v(5), 11),
        v_add(4, v(4), 6),
        v_add(5, v(5), 7),
        v_mov(9, ONE),
        export(COLOUR, [4, 5, 8, 9]),
        vec![END],
    ]
    .concat();
    let stage = Stage {
        at: PIXEL,
        parameters: &[PIXEL_TABLE],
        used: &[view(SRV, 0, 2, 0), view(SRV, 0, 2, 8)],
        data: &[
            (0x24, &[6, 1, 15, 0, 0, 0, 0, 0]),
            (0x124, &[1, 0, 0, 0]),
            (0x134, &(2u32 | 3 << 8).to_le_bytes()),
            (0x13c, &0xfu32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[POSITION_ELEMENT, VARIED], &[TARGET_ELEMENT])
}

pub(super) fn compute_program() -> Vec<u8> {
    let averaged = |to: u32, by: u32, sum: u32| [v_mul(to, by, to), v_add(to, v(to), sum), v_mul(to, HALF, to)].concat();
    let code = [
        s_shift_left(6, 6, 3),
        s_shift_left(7, 7, 3),
        v_add_integer(0, 6, 0),
        v_add_integer(1, 7, 1),
        v_shift_left(10, 1, 7),
        v_add_integer(10, v(0), 10),
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load8(12, 8, 0),
        s_load8(20, 8, 32),
        raw_view(28, 2),
        s_buffer_load4(32, 28, 0),
        raw_view(36, 4),
        image_load(2, 12, 0),
        buffer_load4(6, 36, 10),
        averaged(2, 32, 6),
        averaged(3, 33, 7),
        averaged(4, 34, 8),
        v_mov(5, ONE),
        image_store(2, 20, 0),
        buffer_store4(2, 36, 10),
        vec![END],
    ]
    .concat();
    let sums = Used { resource: UAV, root: DESCRIPTOR, offset: 0, stride: 16, words: 4, at: 4, slot: 2 };
    in_groups_of_eight(&code, &[view(SRV, 0, 0, 0), view(UAV, 0, 0, 8), constants(2, 1), sums])
}

pub(super) fn copying_program() -> Vec<u8> {
    let code = [
        s_shift_left(6, 6, 3),
        s_shift_left(7, 7, 3),
        v_add_integer(0, 6, 0),
        v_add_integer(1, 7, 1),
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load8(12, 8, 0),
        s_load8(20, 8, 32),
        image_load(2, 12, 0),
        image_store(2, 20, 0),
        vec![END],
    ]
    .concat();
    in_groups_of_eight(&code, &[view(SRV, 0, 0, 0), view(UAV, 0, 0, 8)])
}

pub(super) fn in_groups_of_eight(code: &[u32], used: &[Used]) -> Vec<u8> {
    let stage = Stage {
        at: COMPUTE,
        parameters: &[
            Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 },
            Parameter { kind: DESCRIPTOR, registers: 2, at: 2, slot: 1 },
            Parameter { kind: DESCRIPTOR, registers: 2, at: 4, slot: 2 },
        ],
        used,
        data: &[
            (0x24, &(6u32 << 1 | 3 << 7 | 1 << 11).to_le_bytes()),
            (0x28, &8u32.to_le_bytes()),
            (0x2c, &8u32.to_le_bytes()),
            (0x30, &1u32.to_le_bytes()),
        ],
        code,
    };
    program::container(&[stage], &[], &[])
}

pub(super) fn compute_pipeline(program: &[u8]) -> This {
    made(device(), 11, &[at(&[0, at(program), program.len() as u64])])
}

pub(super) fn drawing_pipeline(vertex: &[u8], pixel: &[u8], tested: bool) -> This {
    pipeline(&[], [(1, vertex), (2, pixel)], tested)
}

pub(super) fn pipeline(more: &[u64], stages: [(u64, &[u8]); 2], tested: bool) -> This {
    let mut stream = more.to_vec();
    for (kind, code) in stages {
        stream.extend_from_slice(&[kind, at(code), code.len() as u64]);
    }
    let pair = |low: u32, high: u32| u64::from(low) | u64::from(high) << 32;
    let (solid, both_sides, kept, greater, always) = (3, 1, 1, 5, 8);
    stream.extend_from_slice(&[pair(10, solid), pair(both_sides, 0), 0, pair(0, 1), 0, 0]);
    let stencil = [pair(kept, kept), pair(kept, always)];
    let depth = if tested { [pair(11, 1), pair(1, greater)] } else { [pair(11, 0), pair(0, always)] };
    stream.extend_from_slice(&[depth[0], depth[1], pair(0, 0xffff), stencil[0], stencil[1], stencil[0], stencil[1]]);
    stream.extend_from_slice(&[pair(15, RGBA8), 0, 0, 0, pair(0, 1)]);
    stream.push(pair(14, 3));
    if tested {
        stream.push(pair(16, D32));
    }
    made(device(), 86, &[at(&[stream.len() as u64 * 8, stream.as_ptr() as u64])])
}

pub(super) fn command_signature(kind: u32, words: u32) -> This {
    let argument = [kind, 0, 0, 0];
    made(device(), 41, &[at(&[u64::from(4 * words) | 1 << 32, at(&argument), 0]), 0])
}

struct Indirect {
    draws: This,
    computes: This,
}

impl Indirect {
    fn new() -> Indirect {
        Indirect { draws: command_signature(0, 4), computes: command_signature(2, 3) }
    }
}

pub(super) fn waited(fence: This, value: u64) {
    assert_eq!(call(fence, 9, [value, 0]) as i32, 0);
}

pub(super) const SIDE: u32 = 128;
pub(super) const COMMON: u32 = 0;
pub(super) const DRAWN: u32 = 4;
pub(super) const STORED: u32 = 8;
pub(super) const DEPTHS: u32 = 0x10;
pub(super) const READ: u32 = 0xc0;
pub(super) const COPIED_INTO: u32 = 0x400;
pub(super) const COPIED_FROM: u32 = 0x800;
pub(super) const GONE: u32 = u32::MAX;

pub(super) fn turned(list: This, resource: This, before: u32, after: u32) {
    if newer() {
        let [before, after] = [before, after].map(|state| match state {
            COMMON => [1u32, 0, 0],
            DRAWN => [0x40, 0x8, 2],
            STORED => [0x80, 0x10, 3],
            DEPTHS => [0x20, 0x20, 4],
            READ => [0x90, 0x80, 6],
            COPIED_FROM => [0x200, 0x800, 7],
            GONE => [0, 0x8000_0000, u32::MAX],
            _ => [0x200, 0x400, 8],
        });
        let pairs = [0, 1, 2].map(|part: usize| u64::from(before[part]) | u64::from(after[part]) << 32);
        let barrier: [u64; 8] = [pairs[0], pairs[1], pairs[2], resource as u64, u32::MAX.into(), 0, 0, 0];
        call(list, 146, [1, at(&[1 | 1 << 32, at(&barrier)])]);
        return;
    }
    let barrier = [0, resource as u64, u64::from(u32::MAX) | u64::from(before) << 32, u64::from(after)];
    call(list, 26, [1, at(&barrier)]);
}

pub(super) fn passed(list: This, between: [u32; 4]) {
    call(list, 146, [1, at(&[1 << 32, at(&between)])]);
}

fn ordered(list: This) {
    if newer() {
        passed(list, [0x80, 0x80, 0x10, 0x10]);
    } else {
        call(list, 26, [1, at(&[2u64, 0, 0, 0])]);
    }
}

pub(super) fn shown_view(resource: This, at_slot: u64) {
    call(device(), 18, [resource as u64, 0, at_slot]);
}

pub(super) fn stored_view(resource: This, at_slot: u64) {
    call(device(), 19, [resource as u64, 0, 0, at_slot]);
}

pub(super) fn drawn_view(resource: This, at_slot: u64) {
    call(device(), 20, [resource as u64, 0, at_slot]);
}

struct Beside {
    queue: This,
    fence: This,
}

pub(super) struct Scene {
    pub(super) queue: This,
    pub(super) fence: This,
    beside: Option<Beside>,
    pub(super) allocators: [This; 4],
    pub(super) lists: [This; 4],
    pub(super) buffer: This,
    pub(super) memory: u64,
    pub(super) picture: This,
    pub(super) history: This,
    pub(super) sources: [Cell<This>; 2],
    pub(super) views: This,
    pub(super) samplers: This,
    pub(super) targets: This,
    pub(super) drawing: This,
    pub(super) computing: This,
    shade: Option<Shade>,
    indirect: Option<Indirect>,
    stock: Option<Stock>,
    meshes: Option<Meshes>,
    prepass: Option<Prepass>,
    calls: Option<Calls>,
    pub(super) rays: Option<Rays>,
}

pub(super) type Corners = [[f32; 4]; 3];

fn corners(turn: f32) -> Corners {
    [[-1.0, -1.0, 0.0, 0.25], [3.0, -1.0, 1.0, turn], [-1.0, 3.0, turn, 1.0]]
}

fn moved(frame: u64) -> f32 {
    frame as f32 * 0.05
}

const TABLE_BYTES: u64 = 64;
const TABLE_SLOTS: u64 = 8;
const LAYOUTS: u64 = 0x100;
const GROUPS: u64 = 0x200;
const CORNERS: u64 = 0x210;
pub(super) const MESHES: u64 = 0x220;
const DRAWS_WANTED: u64 = 0x240;
const NO_MESHES: u64 = 0x260;
const LABEL: u64 = 0x280;
pub(super) const INDICES: u64 = 0x2c0;
const TEXELS: u64 = 0x1_0000;
const FRAME_BYTES: u64 = 0x1000;
const FRAMES: u64 = 0x4000;
const VIEW: u64 = 32;
const TABLES: u64 = 4;
const VIEWS: u64 = FRAMES - TABLES * TABLE_SLOTS * VIEW;
const VIEWS_END: u64 = FRAMES + 4 * FRAME_BYTES;
const VIEW_ENDED: u64 = 0x100;
const FIRST_CORNER: u64 = VIEW_ENDED + VIEW / 2;
const ASIDE: u64 = 0x400;
pub(super) const MESHED: u64 = 0x500;
const NEVER_BOUND: u64 = 0x600;
const WRITTEN_OVER: u64 = 0x700;
const GIVEN_BACK: u64 = 0x800;
const SUMS: u64 = 0x4_0000;
const SUMS_ROW: u64 = SIDE as u64 * 16;

pub(super) fn write<T: Copy>(address: u64, values: &[T]) {
    unsafe { std::ptr::copy_nonoverlapping(values.as_ptr(), address as *mut T, values.len()) };
}

impl Scene {
    pub(super) fn new(has: Has) -> Scene {
        if has != Has::Nothing {
            newer_device();
        }
        let (vertex, pixel, compute) = (vertex_program(), pixel_program(), compute_program());
        let heap = heap(1 << 20);
        let buffer = placed(heap, 0, &bytes(1 << 20));
        let beside = (has == Has::Rays && !super::parted::on_one_queue()).then(|| Beside { queue: queue(COMPUTES), fence: fence() });
        let memory = address(buffer);
        let views = if has == Has::Streams {
            view_heap_over(memory + VIEWS..memory + VIEWS_END)
        } else {
            descriptor_heap(0, (TABLES * TABLE_SLOTS) as u32, true)
        };
        let kinds = [DRAWS, if beside.is_some() { COMPUTES } else { DRAWS }];
        let kinds: [u32; 4] = std::array::from_fn(|n| kinds[n % 2]);
        let allocators = kinds.map(allocator);
        let mut scene = Scene {
            queue: queue(DRAWS),
            fence: fence(),
            beside,
            lists: std::array::from_fn(|n| list(kinds[n], allocators[n])),
            allocators,
            buffer,
            memory,
            picture: committed(&plane(SIDE, SIDE, TARGET)),
            history: committed(&plane(SIDE, SIDE, STORES)),
            sources: [const { Cell::new(std::ptr::null()) }; 2],
            views,
            samplers: descriptor_heap(1, 8, true),
            targets: descriptor_heap(2, 2, false),
            drawing: drawing_pipeline(&vertex, &pixel, false),
            computing: compute_pipeline(&compute),
            shade: None,
            indirect: newer().then(Indirect::new),
            stock: None,
            meshes: (has == Has::Streams).then(|| Meshes::new(&pixel)),
            prepass: (has == Has::Streams).then(|| Prepass::new([&vertex, &pixel])),
            calls: None,
            rays: (has == Has::Rays).then(Rays::new),
        };
        scene.describe();
        if newer() {
            let of_shade = [0, 1, 2, 3].map(|n| scene.view(2 * TABLE_SLOTS + n));
            let tested = drawing_pipeline(&vertex, &pixel, true);
            scene.shade = Some(Shade::new(tested, [scene.picture, scene.history], of_shade));
        }
        if has == Has::Streams {
            let owned = scene.memory + SUMS;
            let spare = [4, 5, 6].map(|n| scene.slot(0, n));
            scene.stock = Some(Stock::new(scene.memory, (owned as usize, (owned + SUMS_ROW * u64::from(SIDE)) as usize), spare));
            scene.calls = Some(Calls::new(&scene, &pixel));
        }
        scene
    }

    fn describe(&self) {
        for turn in 0..2 {
            shown_view(self.history, self.slot(turn, 1));
            shown_view(self.picture, self.slot(turn, 2));
            stored_view(self.history, self.slot(turn, 3));
        }
        self.described_again();
        let mut drawn = [0u32; 8];
        (drawn[2], drawn[3]) = (2 | 2 << 24, 0);
        drawn[6..].copy_from_slice(&[0, 1 << 16]);
        write(self.memory + LAYOUTS, &drawn);
        let mut computed = [0u32; 8];
        (computed[2], computed[3]) = (2 | 1 << 24, 1 << 8);
        computed[6..].copy_from_slice(&[0, 1 << 16]);
        write(self.memory + LAYOUTS + 64, &computed);
        for (n, [slots, stores], entries) in [(2, [2, 1], [1 << 16, 0]), (3, [1, 0], [0, 0])] {
            let constants = 1 << 24;
            let [first, second] = entries;
            write(self.memory + LAYOUTS + n * TABLE_BYTES, &[0u32, 0, slots, stores << 8 | constants, 0, 0, first, second]);
        }
        write(self.memory + GROUPS, &[SIDE / 8, SIDE / 8, 1]);
        write(self.memory + CORNERS, &[3u32, 1, 0, 0]);
        write(self.memory + MESHES, &[2u32, 1, 1, 0, 0, 0, 0, 0]);
        write(self.memory + NO_MESHES, &[0u32, 1, 1, 0, 0, 0, 0, 0]);
        write(self.memory + DRAWS_WANTED, &[1u32]);
        write(self.memory + INDICES, &[0u16, 1, 2]);
        let texel = |x: u32, y: u32| [(2 * x) as u8, (2 * y) as u8, (x ^ y) as u8, 255];
        let texels: Vec<[u8; 4]> = (0..SIDE * SIDE).map(|n| texel(n % SIDE, n / SIDE)).collect();
        for (row, line) in texels.chunks(SIDE as usize).enumerate() {
            write(self.memory + TEXELS + row as u64 * 512, line);
        }
    }

    fn described_again(&self) {
        let (linear, held_at_the_edge, never) = (0x15, 3, 1);
        let mut sampler = [0u32; 13];
        sampler[..7].copy_from_slice(&[linear, held_at_the_edge, held_at_the_edge, held_at_the_edge, 0, 1, never]);
        sampler[12] = 1000.0f32.to_bits();
        call(device(), 22, [at(&sampler), slots(self.samplers)]);
        drawn_view(self.picture, slots(self.targets));
        if let Some(shade) = &self.shade {
            shade.described();
        }
    }

    pub(super) fn constants(&self, frame: u64) {
        let at = self.memory + FRAMES + frame % 4 * FRAME_BYTES;
        let turn = moved(frame);
        if self.stock.is_some() {
            shown_view([self.history, self.picture][frame as usize / 8 % 2], at + VIEW_ENDED);
        }
        write(at, &[turn, -turn, 0.0, 0.0]);
        write(at + 512, &[0.875f32, 0.75, 1.0, 1.0]);
        write(self.corners(frame), &corners(turn));
        write(at + ASIDE, &[0.4 + turn, 0.5, 0.0, 0.0]);
        mesh::sized(at + MESHED, turn);
        if let Some(stock) = &self.stock {
            self.filled_but_never_bound(frame, at + NEVER_BOUND);
            stock.wrote(frame, at, FRAME_BYTES as usize);
        }
    }

    fn filled_but_never_bound(&self, frame: u64, table: u64) {
        let views = [frame / 4 % 2, 1 - frame / 4 % 2].map(|n| unsafe { (self.slot(0, 1 + n) as *const [u32; 8]).read() });
        write(table, &views);
        crate::submission::tablefill::filled(table, self.memory + LAYOUTS);
    }

    fn constants_over_a_table(&self, frame: u64) -> u64 {
        let Some(stock) = &self.stock else { return self.of_frame(frame) + ASIDE };
        let at = self.of_frame(frame) + WRITTEN_OVER;
        self.filled_but_never_bound(frame, at);
        write(at, &[0.4 + moved(frame), 0.5, 0.0, 0.0]);
        stock.wrote(frame, at, 256);
        at
    }

    fn given_back(&self, frame: u64) {
        let Some(stock) = &self.stock else { return };
        let at = self.of_frame(frame) + GIVEN_BACK;
        [0, 2].into_iter().for_each(|slot| self.filled_but_never_bound(frame, at + slot * VIEW));
        write(at + VIEW + 12, &[0.25 + moved(frame); 5]);
        write(at + 2 * VIEW + 4, &[0.5 + moved(frame); 7]);
        stock.given_back(at, 4 * VIEW as usize);
    }

    pub(super) fn of_frame(&self, frame: u64) -> u64 {
        self.memory + FRAMES + frame % 4 * FRAME_BYTES
    }

    pub(super) fn corners(&self, frame: u64) -> u64 {
        self.of_frame(frame) + FIRST_CORNER
    }

    pub(super) fn view(&self, n: u64) -> u64 {
        slots(self.views) + VIEW * n
    }

    pub(super) fn slot(&self, frame: u64, n: u64) -> u64 {
        self.view(frame % 2 * TABLE_SLOTS + n)
    }

    pub(super) fn texels(&self) -> [u64; 6] {
        [self.buffer as u64, 1, TEXELS, u64::from(RGBA8) | u64::from(SIDE) << 32, u64::from(SIDE) | 1 << 32, 512]
    }

    pub(super) fn renewed(&self, frame: u64) -> This {
        let source = &self.sources[frame as usize % 2];
        if !source.get().is_null() {
            released(source.get());
        }
        source.set(committed(&plane(SIDE, SIDE, TARGET)));
        shown_view(source.get(), self.slot(frame, 0));
        source.get()
    }

    pub(super) fn table(&self, list: This, slot: usize, root: u64, table: u64, layout: u64) {
        crate::submission::tablefill::filled(table, self.memory + LAYOUTS + layout * TABLE_BYTES);
        call(list, slot, [root, table]);
    }

    pub(super) fn opened(&self, n: usize) -> This {
        let list = self.lists[n];
        if newer() && n % 2 == 1 {
            listed(list, 137, [self.allocators[n] as u64, 0, 0]);
        } else {
            call(list, 10, [self.allocators[n] as u64, 0]);
        }
        call(list, 32, [2, at(&[self.views, self.samplers])]);
        list
    }

    pub(super) fn filled(&self) {
        let list = self.opened(0);
        turned(list, self.history, COMMON, READ);
        turned(list, self.picture, COMMON, DRAWN);
        call(list, 52, [slots(self.targets), at(&[0.0f32; 4]), 0, 0]);
        if let Some(shade) = &self.shade {
            shade.begun(list);
        }
        if let (Some(calls), Some(prepass)) = (&self.calls, &self.prepass) {
            calls.begun(list);
            prepass.begun(list);
        }
        call(list, CLOSE, []);
        call(self.queue, 10, [1, at(&[list])]);
    }

    pub(super) fn drawn(&self, frame: u64) {
        let stock = self.stock.as_ref();
        let source = match stock {
            Some(stock) => stock.texture(frame, self.slot(frame, 0)),
            None => Some(self.renewed(frame)),
        };
        let vertices = stock.and_then(|stock| stock.vertices(frame, &corners(0.3 + frame as f32 * 0.04)));
        let list = self.opened(self.turn(frame));
        if let Some(calls) = &self.calls {
            calls.waited(self, list, frame);
        }
        match source {
            Some(source) if stock.is_some() => turned(list, source, COMMON, READ),
            Some(source) => {
                turned(list, source, COMMON, COPIED_INTO);
                let into = [source as u64, 0, 0, 0, 0, 0];
                call(list, 16, [at(&into), 0, 0, 0, at(&self.texels()), 0]);
                turned(list, source, COPIED_INTO, READ);
            }
            None => {}
        }
        call(list, 25, [self.drawing as u64]);
        call(list, 20, [4]);
        call(list, 21, [1, at(&[0.0f32, 0.0, SIDE as f32, SIDE as f32, 0.0, 1.0])]);
        call(list, 22, [1, at(&[0u32, 0, SIDE, SIDE])]);
        call(list, 50, [1, at(&[slots(self.targets)]), 0, 0]);
        let mut constants = self.of_frame(frame);
        if newer() {
            call(list, 142, [u64::MAX]);
            constants = call(list, 148, [256, 256]);
            write(constants, &[moved(frame), -moved(frame), 0.0, 0.0]);
        }
        let vertices = vertices.unwrap_or(self.corners(frame));
        self.bound(list, frame, constants, vertices);
        match &self.indirect {
            Some(indirect) => {
                let (signature, from) = (indirect.draws as u64, self.buffer as u64);
                listed(list, 59, [signature, 2, from, CORNERS, from, DRAWS_WANTED])
            }
            None if frame % 2 == 1 => {
                call(list, 47, [at(&[self.memory + INDICES, 6 | 57 << 32])]);
                call(list, 13, [3, 1, 0, 0, 0])
            }
            None => call(list, 12, [3, 1, 0, 0]),
        };
        call(list, 23, [at(&[0.5f32; 4])]);
        call(list, 24, [3]);
        call(list, 52, [slots(self.targets), at(&[moved(frame), 0.5, 0.25, 1.0]), 1, at(&[0u32, 0, 16, 16])]);
        if let (Some(meshes), Some(calls)) = (&self.meshes, &self.calls) {
            calls.drawn(self, list, frame);
            if let Some(meshlets) = stock.and_then(|stock| stock.meshlets(frame)) {
                let from = self.buffer as u64;
                meshes.begun(list, [moved(frame) * 0.25, 0.0], meshlets);
                self.table(list, 36, 2, self.slot(frame, 0), 0);
                self.table(list, 36, 4, calls.of_meshes(self, frame), 3);
                meshes.drawn(list, [[from, MESHES], if frame % 2 == 0 { [0; 2] } else { [from, DRAWS_WANTED] }]);
                if let Some(prepass) = &self.prepass {
                    prepass.opened(list, frame);
                    meshes.placed(list, [0.0, moved(frame)], meshlets);
                    self.table(list, 36, 2, self.slot(frame, 0), 0);
                    self.table(list, 36, 4, calls.of_meshes(self, frame), 3);
                    for record in [NO_MESHES, MESHES] {
                        meshes.as_the_card_says(list, [[from, record], [0; 2]]);
                    }
                    prepass.looked_at(list, frame, slots(self.targets));
                    self.bound(list, frame, self.of_frame(frame) + ASIDE, vertices);
                    call(list, 12, [3, 1, 0, 0]);
                }
            }
        }
        if let Some(shade) = &self.shade {
            shade.opened(list, frame);
            call(list, 50, [1, at(&[slots(self.targets)]), 0, at(&[shade.target])]);
            self.bound(list, frame, self.constants_over_a_table(frame), vertices);
            call(list, 12, [3, 1, 0, 0]);
            shade.ended(list);
        }
        if let (Some(source), Some(_)) = (source, stock) {
            turned(list, source, READ, COMMON);
        }
        turned(list, self.picture, DRAWN, READ);
        turned(list, self.history, READ, STORED);
        call(list, CLOSE, []);
    }

    fn bound(&self, list: This, frame: u64, constants: u64, vertices: u64) {
        self.sized(false, constants);
        call(list, 42, [0, constants]);
        call(list, 44, [1, vertices]);
        self.table(list, 36, 2, self.slot(frame, 0), 0);
    }

    pub(super) fn computed(&self, frame: u64) {
        let sums = self.stock.as_ref().and_then(|stock| stock.sums(frame));
        let named = self.stock.is_some() && frame % 2 == 1;
        if named {
            name_guest_phase(Some("phase 1: sums"));
            in_skinning(true);
        }
        let list = self.opened(self.turn(frame) + 1);
        if let Some(rays) = &self.rays {
            rays.built(frame, list);
        }
        self.averaged(list, frame, sums.unwrap_or(self.memory + SUMS));
        if let Some(calls) = &self.calls {
            calls.shaped(self, list, frame);
        }
        if named {
            in_skinning(false);
            name_guest_phase(None);
        }
        turned(list, self.history, STORED, READ);
        turned(list, self.picture, READ, DRAWN);
        call(list, CLOSE, []);
    }

    fn averaged(&self, list: This, frame: u64, sums: u64) {
        self.averaged_into(list, frame, sums, self.slot(frame, 2), SIDE);
    }

    fn averaged_into(&self, list: This, frame: u64, sums: u64, table: u64, rows: u32) {
        let constants = self.of_frame(frame) + 512;
        call(list, 25, [self.computing as u64]);
        self.table(list, 35, 0, table, 1);
        self.sized(true, constants);
        call(list, 41, [1, constants]);
        call(list, 45, [2, sums]);
        match &self.indirect {
            Some(indirect) if rows == SIDE => listed(list, 59, [indirect.computes as u64, 1, self.buffer as u64, GROUPS, 0, 0]),
            _ => call(list, 14, [u64::from(SIDE / 8), u64::from(rows / 8), 1]),
        };
    }

    fn sized(&self, compute: bool, constants: u64) {
        if self.stock.is_some() {
            root_size::learned(compute, constants, 256);
        }
    }

    pub(super) fn announced(&self, frame: u64) {
        if let Some(stock) = &self.stock {
            stock.told(frame);
        }
        if frame % 3 == 0 {
            self.described_again();
        }
        if let Some(calls) = &self.calls {
            calls.described(self, frame);
        }
        self.constants(frame);
    }

    pub(super) fn recorded(&self, frame: u64) {
        self.announced(frame);
        self.drawn(frame);
        self.computed(frame);
    }

    pub(super) fn sent(&self, frame: u64) {
        let row = self.memory + SUMS + frame * 9 % u64::from(SIDE) * SUMS_ROW;
        write(row, &[0u32; 4 * SIDE as usize]);
        if let Some(stock) = &self.stock {
            stock.wrote(frame & !1, row, SUMS_ROW as usize);
            stock.sent(frame);
        }
        self.given_back(frame);
        let lists = &self.lists[self.turn(frame)..];
        match &self.beside {
            Some(beside) => {
                queued(beside.queue, 15, [self.fence as u64, 2 * frame]);
                queued(beside.queue, 10, [1, at(&lists[1..])]);
                queued(beside.queue, 14, [beside.fence as u64, frame]);
                queued(self.queue, 10, [1, at(lists)]);
                self.ended(2 * frame);
                queued(self.queue, 15, [beside.fence as u64, frame]);
                waited(beside.fence, frame);
            }
            None => {
                call(self.queue, 10, [2, at(lists)]);
                self.ended(2 * frame);
            }
        }
        self.used_again(frame);
    }

    pub(super) fn ended(&self, value: u64) {
        queued(self.queue, 14, [self.fence as u64, value]);
        waited(self.fence, value);
    }

    fn used_again(&self, frame: u64) {
        let constants = self.of_frame(frame) + 512;
        write(constants, &[0.5f32, 1.0, 0.625, 1.0]);
        if let Some(stock) = &self.stock {
            stock.wrote(frame, constants, 256);
        }
        let list = self.opened(self.turn(frame));
        turned(list, self.history, READ, STORED);
        turned(list, self.picture, DRAWN, READ);
        let sums = self.memory + SUMS;
        if let Some(shade) = &self.shade {
            shade.shown(list);
            self.averaged_into(list, frame, sums, shade.read, SIDE);
            shade.stored(list);
            ordered(list);
        }
        self.averaged(list, frame, sums);
        if let Some(shade) = &self.shade {
            ordered(list);
            self.averaged_into(list, frame, sums, shade.written, SIDE / 2);
        }
        turned(list, self.history, STORED, READ);
        if let Some(calls) = &self.calls {
            calls.ended(self, list, frame);
        }
        turned(list, self.picture, READ, DRAWN);
        listed(list, 69, [self.memory + LABEL, frame, 0, 0]);
        call(list, CLOSE, []);
        if let Some(calls) = &self.calls {
            calls.sent(self, list);
        } else {
            call(self.queue, 10, [1, at(&[list])]);
        }
        self.ended(2 * frame + 1);
    }

    pub(super) fn presented(&self) {
        self.presents(self.picture);
        if let Some(calls) = &self.calls {
            calls.presented();
        }
    }

    pub(super) fn presents(&self, picture: This) {
        let shown = [picture];
        let mut plane = [0u64; 9];
        (plane[1], plane[2]) = (1, at(&shown));
        assert_eq!(queued(self.queue, 30, [1, at(&plane), 0]) as i32, 0);
    }

    fn turn(&self, frame: u64) -> usize {
        frame as usize % 2 * 2
    }
}

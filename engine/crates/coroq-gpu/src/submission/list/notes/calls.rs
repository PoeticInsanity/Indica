// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;

use super::super::{self as list, Barrier, CopyLocation, Rect, state};
use super::tape::{all, one, read, read_long};
use super::{Notes, again, float_mode, of, playing, set_float_mode};
use crate::device::object::{E_INVALIDARG, HRESULT, S_OK, Table, This};
use crate::memory::fed_heap::frame_pages::{self, Way};
use crate::submission::descriptor::RtvRecord;
use crate::submission::draw::{IndexView, VertexView};
use crate::submission::tablefill;

fn taking<'a>(this: This) -> Option<&'a Arc<Notes>> {
    let notes = of(this)?;
    if notes.title.open.get() {
        return Some(notes);
    }
    super::done(this);
    None
}

macro_rules! noted {
    ($($(#[$works:ident])? $name:ident = $call:path, ($($arg:ident: $kind:ty),* $(,)?);)*) => {$(
        extern "system" fn $name(this: This, $($arg: $kind),*) {
            #[derive(Clone, Copy)]
            struct Args {
                $($arg: $kind),*
            }
            unsafe fn play(this: This, at: *const u8) -> usize {
                let Args { $($arg),* } = unsafe { read(at) };
                $call(this, $($arg),*);
                one::<Args>()
            }
            match taking(this) {
                Some(notes) => {
                    $(noted!(@$works notes);)?
                    notes.tape.write(play, Args { $($arg),* });
                    $(noted!(@@$works notes);)?
                }
                None => {
                    $call(this, $($arg),*);
                }
            }
        }
    )*};
    (@works $notes:ident) => { $notes.around() };
    (@@works $notes:ident) => { $notes.works() };
}

macro_rules! listed {
    ($($name:ident = $call:path, ($($arg:ident: $kind:ty),* $(,)?), $($items:ident[$count:expr]),+;)*) => {$(
        extern "system" fn $name(this: This, $($arg: $kind),*) {
            #[derive(Clone, Copy)]
            struct Args {
                $($arg: $kind),*
            }
            unsafe fn play(this: This, at: *const u8) -> usize {
                let (bytes, Args { $($arg),* }) = unsafe { read_long(at) };
                $call(this, $($arg),*);
                bytes
            }
            if let Some(notes) = taking(this) {
                if let Some(mut note) = notes.tape.long::<Args>(0 $(+ all($items, $count))+) {
                    $(let $items = note.keep($items, $count);)+
                    note.done(play, Args { $($arg),* });
                } else {
                    notes.at_once(|| {
                        $call(this, $($arg),*);
                    });
                }
                return;
            }
            $call(this, $($arg),*);
        }
    )*};
}

noted! {
    #[works] draw = state::draw, (vertices: u32, instances: u32, first: u32, first_instance: u32);
    #[works] draw_indexed = state::draw_indexed, (indices: u32, instances: u32, first: u32, base: i32, first_instance: u32);
    #[works] dispatch = state::dispatch, (x: u32, y: u32, z: u32);
    #[works] dispatch_x = list::dispatch_x, (x: u32, y: u32, z: u32, flags: u32);
    #[works] dispatch_mesh = state::dispatch_mesh, (x: u32, y: u32, z: u32);
    #[works] dispatch_mesh_x = state::dispatch_mesh_x, (x: u32, flags: u64, indirect: u64, payload: u64);
    #[works] execute_indirect = list::execute_indirect,
        (signature: This, max: u32, arguments: This, offset: u64, count: This, count_offset: u64);
    copy_buffer_region = list::copy_buffer_region, (dst: This, dst_offset: u64, src: This, src_offset: u64, len: u64);
    copy_resource = list::copy_resource, (dst: This, src: This);
    copy_resource_x = list::copy_resource_x, (dst: This, src: This, flags: u32);
    resolve = list::resolve, (dst: This, dst_sub: u32, src: This, src_sub: u32, format: u32);
    topology = state::topology, (topology: u32);
    stencil_ref = state::stencil_ref, (reference: u32);
    set_pipeline = list::set_pipeline, (pipeline: This);
    begin_query = list::begin_query, (heap: This, kind: u32, index: u32);
    end_query = list::end_query, (heap: This, kind: u32, index: u32);
    resolve_queries = list::resolve_queries,
        (heap: This, kind: u32, first: u32, count: u32, buffer: This, offset: u64);
    compute_constant = state::compute_constant, (slot: u32, value: u32, offset: u32);
    graphics_constant = state::graphics_constant, (slot: u32, value: u32, offset: u32);
    copy_memory = list::copy_memory, (dst: u64, src: u64, len: u64, flags: u32);
    depth_bounds = state::depth_bounds, (min: f32, max: f32);
    write32 = list::write32, (address: u64, value: u32, flush: u32, flags: u32);
    write64 = list::write64, (address: u64, value: u64, flush: u32, flags: u32);
    sync_cache = list::sync_cache, (flags: u32, control: u32, address: u64, size: u64);
    sync_wait = list::sync_wait, (flags: u32, control: u32, address: u64, size: u64);
    quad_mask = state::quad_mask, (mask: u64);
}

listed! {
    viewports = state::viewports, (count: u32, viewports: *const D3D12_VIEWPORT), viewports[count];
    scissors = state::scissors, (count: u32, rects: *const RECT), rects[count];
    blend_factor = state::blend_factor, (factor: *const [f32; 4]), factor[1];
    heaps = state::heaps, (count: u32, heaps: *const This), heaps[count];
    compute_constants = state::compute_constants, (slot: u32, count: u32, values: *const u32, offset: u32), values[count];
    graphics_constants = state::graphics_constants, (slot: u32, count: u32, values: *const u32, offset: u32), values[count];
    index_buffer = state::index_buffer, (view: *const IndexView), view[1];
    vertex_buffers = state::vertex_buffers, (start: u32, count: u32, views: *const VertexView), views[count];
    shading_rate = state::shading_rate, (rate: u32, combiners: *const [u32; 2]), combiners[1];
    later_barrier = list::barrier, (count: u32, barriers: *const Barrier), barriers[count];
    later_texture_region = list::copy_texture_region,
        (dst: *const CopyLocation, x: u32, y: u32, z: u32, src: *const CopyLocation, source_box: *const [u32; 6]),
        dst[1], src[1], source_box[1];
    later_clear_rtv = clear_rtv_of,
        (record: *const RtvRecord, color: *const [f32; 4], count: u32, rects: *const Rect), record[1], color[1], rects[count];
    later_clear_dsv = clear_dsv_of,
        (record: *const RtvRecord, flags: u32, depth: f32, stencil: u8, count: u32, rects: *const Rect),
        record[1], rects[count];
}

extern "system" fn barrier(this: This, count: u32, barriers: *const Barrier) -> u32 {
    later_barrier(this, count, barriers);
    0
}

extern "system" fn copy_texture_region(
    this: This,
    dst: *const CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: *const CopyLocation,
    source_box: *const [u32; 6],
) {
    if let Some(notes) = taking(this)
        && list::rows_read_now(dst, src)
    {
        return notes.at_once(|| list::copy_texture_region(this, dst, x, y, z, src, source_box));
    }
    later_texture_region(this, dst, x, y, z, src, source_box);
}

#[allow(clippy::too_many_arguments)]
extern "system" fn copy_texture_region_x(
    this: This,
    dst: *const CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: *const CopyLocation,
    source_box: *const [u32; 6],
    _flags: u32,
) {
    copy_texture_region(this, dst, x, y, z, src, source_box);
}

fn clear_rtv_of(this: This, record: *const RtvRecord, color: *const [f32; 4], count: u32, rects: *const Rect) {
    list::clear_rtv(this, record as u64, color, count, rects);
}

fn clear_dsv_of(this: This, record: *const RtvRecord, flags: u32, depth: f32, stencil: u8, count: u32, rects: *const Rect) {
    list::clear_dsv(this, record as u64, flags, depth, stencil, count, rects);
}

extern "system" fn clear_rtv(this: This, handle: u64, color: *const [f32; 4], count: u32, rects: *const Rect) {
    later_clear_rtv(this, handle as *const RtvRecord, color, count, rects);
}

extern "system" fn clear_dsv(this: This, handle: u64, flags: u32, depth: f32, stencil: u8, count: u32, rects: *const Rect) {
    let part = list::part_to_clear(handle, count);
    let (count, rects) = part.as_ref().map_or((count, rects), |part| (1, std::ptr::from_ref(part)));
    later_clear_dsv(this, handle as *const RtvRecord, flags, depth, stencil, count, rects);
}

#[derive(Clone, Copy)]
struct FilledTable {
    compute: bool,
    phase: u16,
    slot: u32,
    handle: u64,
    layout: u64,
    seen: again::Seen,
}

unsafe fn play_table(this: This, at: *const u8) -> usize {
    let table: FilledTable = unsafe { read(at) };
    again::keep(&playing().player.looks, table.handle, table.layout, table.seen, table.phase);
    tablefill::recall((table.handle, table.layout));
    if table.compute {
        state::compute_table(this, table.slot, table.handle);
    } else {
        state::graphics_table(this, table.slot, table.handle);
    }
    one::<FilledTable>()
}

fn table(notes: &Notes, compute: bool, slot: u32, handle: u64) {
    let layout = tablefill::noted(handle).unwrap_or(0);
    let seen = again::one_in_a_few(handle, layout);
    notes.tape.write(play_table, FilledTable { compute, phase: again::phase_of(seen), slot, handle, layout, seen });
}

extern "system" fn compute_table(this: This, slot: u32, handle: u64) {
    match taking(this) {
        Some(notes) => table(notes, true, slot, handle),
        None => state::compute_table(this, slot, handle),
    }
}

extern "system" fn graphics_table(this: This, slot: u32, handle: u64) {
    match taking(this) {
        Some(notes) => table(notes, false, slot, handle),
        None => state::graphics_table(this, slot, handle),
    }
}

#[derive(Clone, Copy)]
struct Block {
    compute: bool,
    phase: u16,
    slot: u32,
    address: u64,
    seen: again::Seen,
}

unsafe fn play_block(this: This, at: *const u8) -> usize {
    let block: Block = unsafe { read(at) };
    again::keep(&playing().player.looks, block.address, again::BLOCK, block.seen, block.phase);
    if block.compute {
        state::compute_view(this, block.slot, block.address);
    } else {
        state::graphics_view(this, block.slot, block.address);
    }
    one::<Block>()
}

fn block(notes: &Notes, compute: bool, slot: u32, address: u64) {
    let seen = again::one_in_a_few(address, again::BLOCK);
    notes.tape.write(play_block, Block { compute, phase: again::phase_of(seen), slot, address, seen });
}

extern "system" fn compute_view(this: This, slot: u32, address: u64) {
    match taking(this) {
        Some(notes) => block(notes, true, slot, address),
        None => state::compute_view(this, slot, address),
    }
}

extern "system" fn graphics_view(this: This, slot: u32, address: u64) {
    match taking(this) {
        Some(notes) => block(notes, false, slot, address),
        None => state::graphics_view(this, slot, address),
    }
}

#[derive(Clone, Copy)]
struct SizedView {
    compute: bool,
    slot: u32,
    address: u64,
    size: u64,
}

unsafe fn play_view(this: This, at: *const u8) -> usize {
    let view: SizedView = unsafe { read(at) };
    state::sized_view(this, view.compute, view.slot, view.address, view.size);
    one::<SizedView>()
}

macro_rules! sized_views {
    ($($name:ident $compute:literal $uav:literal;)*) => {$(
        extern "system" fn $name(this: This, slot: u32, address: u64) {
            let address = frame_pages::given(address, Way::RootView);
            match taking(this) {
                Some(notes) => {
                    let size = state::root_size($compute, $uav, slot, address);
                    notes.tape.write(play_view, SizedView { compute: $compute, slot, address, size });
                }
                None => state::$name(this, slot, address),
            }
        }
    )*};
}

sized_views! {
    compute_srv true false;
    graphics_srv false false;
    compute_uav true true;
    graphics_uav false true;
}

#[derive(Clone, Copy)]
struct Targets {
    handles: *const u64,
    count: u32,
    views: *const RtvRecord,
    seen: u32,
    depth: u64,
    depth_view: Option<RtvRecord>,
}

unsafe fn play_targets(this: This, at: *const u8) -> usize {
    let (bytes, to): (usize, Targets) = unsafe { read_long(at) };
    let (handles, views) = unsafe {
        (
            std::slice::from_raw_parts(to.handles, to.count as usize),
            std::slice::from_raw_parts(to.views, to.seen as usize),
        )
    };
    state::named_targets(this, handles, to.depth, views, to.depth_view);
    bytes
}

extern "system" fn targets(this: This, count: u32, handles: *const u64, one_range: i32, depth: *const u64) {
    let Some(notes) = taking(this) else {
        return state::targets(this, count, handles, one_range, depth);
    };
    let noted = state::each_target(count, handles, one_range, depth, |handles, depth| {
        let mut views = smallvec::SmallVec::<[RtvRecord; 8]>::new();
        let depth_view = crate::submission::draw::views_of(handles, depth, &mut views);
        let (count, seen) = (handles.len() as u32, views.len() as u32);
        let Some(mut note) = notes.tape.long::<Targets>(all(handles.as_ptr(), count) + all(views.as_ptr(), seen)) else {
            return false;
        };
        let handles = note.keep(handles.as_ptr(), count);
        let views = note.keep(views.as_ptr(), seen);
        note.done(play_targets, Targets { handles, count, views, seen, depth, depth_view });
        true
    });
    if !noted {
        notes.at_once(|| state::targets(this, count, handles, one_range, depth));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Group {
    kind: u32,
    count: u32,
    records: *const u8,
}

const TEXTURES: u32 = 1;
const BUFFERS: u32 = 2;

impl Group {
    fn bytes(&self) -> u32 {
        let each = match self.kind {
            TEXTURES => 64,
            BUFFERS => 40,
            _ => 16,
        };
        if self.records.is_null() { 0 } else { self.count.saturating_mul(each) }
    }
}

#[derive(Clone, Copy)]
struct Groups {
    count: u32,
    groups: *const Group,
}

unsafe fn play_groups(this: This, at: *const u8) -> usize {
    let (bytes, to): (usize, Groups) = unsafe { read_long(at) };
    list::barrier_groups(this, to.count, to.groups.cast());
    bytes
}

extern "system" fn barrier_groups(this: This, count: u32, groups: *const u8) {
    if let Some(notes) = taking(this) {
        if guides_made_first(count, groups) || !note_groups(notes, count, groups.cast()) {
            notes.at_once(|| list::barrier_groups(this, count, groups));
        }
        return;
    }
    list::barrier_groups(this, count, groups);
}

fn guides_made_first(count: u32, groups: *const u8) -> bool {
    let mut discarded = Vec::new();
    if crate::presentation::upscale::rr::early_armed() {
        crate::submission::barriers::undefined_entries(count, groups, &mut discarded);
    }
    !discarded.is_empty()
}

fn note_groups(notes: &Notes, count: u32, groups: *const Group) -> bool {
    const MOST: u32 = 256;
    if groups.is_null() || count > MOST {
        notes.tape.write(play_no_groups, count);
        return true;
    }
    let given = unsafe { std::slice::from_raw_parts(groups, count as usize) };
    let records: usize = given.iter().map(|group| all(group.records, group.bytes())).sum();
    let Some(mut note) = notes.tape.long::<Groups>(all(groups, count) + records) else {
        return false;
    };
    let groups = note.keep(groups, count);
    for (k, group) in given.iter().enumerate() {
        let records = note.keep(group.records, group.bytes());
        unsafe { groups.cast_mut().add(k).write(Group { records, ..*group }) };
    }
    note.done(play_groups, Groups { count, groups });
    true
}

unsafe fn play_no_groups(this: This, at: *const u8) -> usize {
    list::barrier_groups(this, unsafe { read(at) }, std::ptr::null());
    one::<u32>()
}

macro_rules! waits {
    ($($name:ident later $noted:ident = ($($arg:ident: $kind:ty),*), $wait:expr;)*) => {
        noted! { $($noted = list::$name, ($($arg: $kind),*);)* }
        $(extern "system" fn $name(this: This, $($arg: $kind),*) {
            if taking(this).is_some() {
                list::waited_at(&$wait);
            }
            $noted(this, $($arg),*);
        })*
    };
}

waits! {
    wait_value later noted_wait_value = (address: u64, comparison: u32, reference: u32, mask: u32, flags: u32),
        list::ValueWait { address, comparison, reference: u64::from(reference), mask: Some(mask) };
    wait_value64 later noted_wait_value64 = (address: u64, comparison: u32, reference: u64, flags: u32),
        list::ValueWait { address, comparison, reference, mask: None };
}

extern "system" fn allocate_upload(this: This, size: u32, alignment: u32) -> *mut u8 {
    unsafe fn play(this: This, at: *const u8) -> usize {
        let (at, size) = unsafe { read::<(u64, u64)>(at) };
        list::upload_allocated(this, at, size);
        one::<(u64, u64)>()
    }
    let Some(notes) = taking(this) else {
        return list::allocate_upload(this, size, alignment);
    };
    let at = list::upload_block(this, size, alignment);
    if !at.is_null() {
        notes.tape.write(play, (at as u64, u64::from(size)));
    }
    at
}

extern "system" fn close(this: This) -> HRESULT {
    unsafe fn play(this: This, _: *const u8) -> usize {
        list::close(this);
        again::look_again(&playing().player.looks);
        playing().player.closed.set(true);
        0
    }
    list::recorded(this).closed();
    match taking(this) {
        Some(notes) => {
            frame_pages::landed();
            notes.tape.write(play, ());
            notes.closed();
            S_OK
        }
        None => list::close(this),
    }
}

#[derive(Clone, Copy)]
struct Opened {
    pipeline: This,
    float: u32,
}

extern "system" fn reset(this: This, allocator: This, pipeline: This) -> HRESULT {
    unsafe fn play(this: This, at: *const u8) -> usize {
        let Opened { pipeline, float } = unsafe { read(at) };
        playing().player.float.set(float);
        if float_mode() != float {
            set_float_mode(float);
        }
        list::opened(this, pipeline, false);
        one::<Opened>()
    }
    if allocator.is_null() {
        return E_INVALIDARG;
    }
    let Some(notes) = of(this) else {
        return list::reset(this, allocator, pipeline);
    };
    notes.finish();
    if !super::noted_here() {
        notes.leave();
        return list::reset(this, allocator, pipeline);
    }
    list::emptied(this);
    if let Some(host) = list::host_list(this) {
        crate::host::list_fence::title_list_opened(host, false);
    }
    notes.begin();
    notes.around();
    notes.tape.write(play, Opened { pipeline, float: float_mode() });
    S_OK
}

extern "system" fn reset_x(this: This, allocator: This, pipeline: This, _flags: u32) -> HRESULT {
    reset(this, allocator, pipeline)
}

const NOTED: [(usize, *const ()); 49] = [
    (9, close as *const ()),
    (10, reset as *const ()),
    (12, draw as *const ()),
    (13, draw_indexed as *const ()),
    (14, dispatch as *const ()),
    (15, copy_buffer_region as *const ()),
    (16, copy_texture_region as *const ()),
    (17, copy_resource as *const ()),
    (19, resolve as *const ()),
    (20, topology as *const ()),
    (21, viewports as *const ()),
    (22, scissors as *const ()),
    (23, blend_factor as *const ()),
    (24, stencil_ref as *const ()),
    (25, set_pipeline as *const ()),
    (26, barrier as *const ()),
    (28, begin_query as *const ()),
    (29, end_query as *const ()),
    (30, resolve_queries as *const ()),
    (32, heaps as *const ()),
    (35, compute_table as *const ()),
    (36, graphics_table as *const ()),
    (37, compute_constant as *const ()),
    (38, graphics_constant as *const ()),
    (39, compute_constants as *const ()),
    (40, graphics_constants as *const ()),
    (41, compute_view as *const ()),
    (42, graphics_view as *const ()),
    (43, compute_srv as *const ()),
    (44, graphics_srv as *const ()),
    (45, compute_uav as *const ()),
    (46, graphics_uav as *const ()),
    (47, index_buffer as *const ()),
    (48, vertex_buffers as *const ()),
    (50, targets as *const ()),
    (51, clear_dsv as *const ()),
    (52, clear_rtv as *const ()),
    (59, execute_indirect as *const ()),
    (60, copy_memory as *const ()),
    (68, depth_bounds as *const ()),
    (69, write32 as *const ()),
    (70, write64 as *const ()),
    (71, wait_value as *const ()),
    (72, wait_value64 as *const ()),
    (83, copy_texture_region_x as *const ()),
    (84, copy_resource_x as *const ()),
    (124, shading_rate as *const ()),
    (127, dispatch_mesh as *const ()),
    (137, reset_x as *const ()),
];

const MORE_NOTED: [(usize, *const ()); 4] = [
    (78, dispatch_x as *const ()),
    (98, dispatch_mesh_x as *const ()),
    (129, sync_cache as *const ()),
    (130, sync_wait as *const ()),
];

const NEWER_NOTED: [(usize, *const ()); 3] = [
    (142, quad_mask as *const ()),
    (146, barrier_groups as *const ()),
    (148, allocate_upload as *const ()),
];

const LEFT_AS_THEY_ARE: [usize; 8] = [0, 2, 7, 8, 33, 34, 73, 99];

const fn is_among(slot: usize, methods: &[(usize, *const ())]) -> bool {
    let mut i = 0;
    while i < methods.len() {
        if methods[i].0 == slot {
            return true;
        }
        i += 1;
    }
    false
}

const fn are_noted_or_left(methods: &[(usize, *const ())], newer: bool) {
    let mut i = 0;
    while i < methods.len() {
        let slot = methods[i].0;
        let noted = if newer { is_among(slot, &NEWER_NOTED) } else { is_among(slot, &NOTED) || is_among(slot, &MORE_NOTED) };
        let mut left = false;
        let mut k = 0;
        while !newer && k < LEFT_AS_THEY_ARE.len() {
            left = left || LEFT_AS_THEY_ARE[k] == slot;
            k += 1;
        }
        assert!(noted != left, "a function of the command lists is neither noted nor left as it is");
        i += 1;
    }
}

const _: () = {
    are_noted_or_left(&list::METHODS, false);
    are_noted_or_left(&list::MORE_METHODS, false);
    are_noted_or_left(&list::NEWER_METHODS, true);
    assert!(NOTED.len() + MORE_NOTED.len() + LEFT_AS_THEY_ARE.len() == list::METHODS.len() + list::MORE_METHODS.len());
    assert!(NEWER_NOTED.len() == list::NEWER_METHODS.len());
};

const fn table_of(newer: bool) -> [*const (); 160] {
    let mut f = list::list_table(newer);
    let mut i = 0;
    while i < NOTED.len() + MORE_NOTED.len() {
        let (slot, method) = if i < NOTED.len() { NOTED[i] } else { MORE_NOTED[i - NOTED.len()] };
        f[if newer { list::newer_slot(slot) } else { slot }] = method;
        i += 1;
    }
    let mut i = 0;
    while newer && i < NEWER_NOTED.len() {
        f[NEWER_NOTED[i].0] = NEWER_NOTED[i].1;
        i += 1;
    }
    f
}

pub(in crate::submission::list) static LIST_FUNCTIONS: Table<160> = Table(table_of(false));
pub(in crate::submission::list) static NEWER_LIST_FUNCTIONS: Table<160> = Table(table_of(true));

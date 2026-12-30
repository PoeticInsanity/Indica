// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::{D3D12_VIEWPORT, ID3D12Resource};

macro_rules! once {
    ($($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!($($arg)*));
    }};
}

mod beer;
mod bind;
mod bins;
#[cfg(test)]
mod canvas_for_test;
pub(crate) mod census;
#[cfg(test)]
pub(crate) mod city;
mod constants;
pub(crate) mod depth_again;
pub(crate) mod depth_first;
#[cfg(feature = "diagnostics")]
mod diffuse_views;
pub(crate) mod drops;
mod emulated;
mod entries;
mod fixed_states;
mod for_a_lamp;
mod heap;
mod indirect;
pub(crate) use indirect::{Execution, draw_stride, find_signature};
mod interior;
pub(crate) use interior::{keeps_translation, takes_listed_words};
mod left_out;
mod listing;
pub(crate) mod launch_runs;
pub(crate) mod lists;
mod memo;
mod mesh_inputs;
mod middle_carried;
pub(crate) mod off_256;
mod picked;
mod pieces;
#[cfg(feature = "diagnostics")]
mod probes;
mod program_memory;
pub(crate) use program_memory::{prefetch, prefetch_all};
mod promoted;
mod proved;
mod quad;
mod rayless_light;
pub(crate) mod reach;
mod readable;
mod record;
pub(super) mod record_census;
mod record_stand;
mod rested;
mod rr_reads;
pub(super) use record_stand::enabled as stand_enabled;
mod roots;
pub(crate) mod shading_rate;
pub(crate) mod sheet;
mod stale_slots;
mod state;
mod tables;
#[cfg(test)]
pub(crate) use tables::ray_counters_for_test;
#[cfg(test)]
pub(crate) mod title_for_test;
mod unordered;
mod water;
#[cfg(test)]
mod weights_tests;
mod writer;
pub(crate) use writer::Writer;

#[cfg(feature = "diagnostics")]
pub(crate) use self::diffuse_views::{Via, ViewFacts};
pub(crate) use self::heap::{
    GateAt, HEAP_BUFFER_MICROS, HEAP_BUFFER_PASSES, HEAP_PASS_VIEWS, HEAP_PASS_WHY, HeapPassWait,
    heap_gate_line, heap_gone, heap_refresh_ahead, heap_watch_index, picks_census,
};
pub(crate) use self::tables::{LIST_MOST, ListReads, list_room, reads_wanted};
#[cfg(feature = "diagnostics")]
pub(crate) use self::heap::{HEAP_SWEEP_FOUND, HEAP_VIEWS_ELSEWHERE};
#[cfg(feature = "diagnostics")]
pub(crate) use self::listing::take_frame;
#[cfg(feature = "diagnostics")]
pub(crate) use self::quad::{quad_variant_made, quad_variant_translated};
#[cfg(feature = "diagnostics")]
pub(crate) use self::record::input_report;
pub(crate) use self::state::{blend_factor, depth_bounds, scissors, stencil_ref, views_of, viewports};

use self::entries::Seen;
use self::memo::Memo;
use self::quad::Quad;
use self::roots::Sent;
use self::tables::{Built, Persistent, Placed, SlotTable};
#[cfg(feature = "diagnostics")]
use self::unordered::Views;
#[cfg(feature = "diagnostics")]
use self::{indirect::split_report, quad::quad_report};

#[derive(Debug, Clone, Default)]
enum Root {
    #[default]
    None,
    Table(u64),
    Constants(Vec<u32>),
    View(u64, u64),
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct VertexView {
    address: u64,
    size: u32,
    stride: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct IndexView {
    address: u64,
    size: u32,
    format: u32,
}

const DEPTH_WRITE: u32 = 0x10;
const DEPTH_READ: u32 = 0x20;

thread_local! {
    static STORES: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    #[cfg(feature = "diagnostics")]
    static CELLS_READ: std::cell::Cell<(usize, usize, u64)> = const { std::cell::Cell::new((0, 0, 0)) };
    static CAST_USE: std::cell::RefCell<CastUse> = const {
        std::cell::RefCell::new(CastUse {
            written: Vec::new(),
            #[cfg(feature = "diagnostics")]
            read: Vec::new(),
            #[cfg(feature = "diagnostics")]
            both: false,
        })
    };
}

pub(crate) const BAKE_PIXEL_SHADERS: [&str; 12] = [
    "c0a7fe77b1862e10",
    "0d1575a396dfe513",
    "b7cfd8dda91ebb6b",
    "280967ad158cee0b",
    "fcee612943c008e0",
    "d126bcae5d5d8d26",
    "a467d848ace5810d",
    "8992ac65c3b6b5eb",
    "f9b6e2728e0628b0",
    "1b86ffadd1d70850",
    "8919e24c5ce2816a",
    "2a0d503ba0532798",
];

#[cfg(feature = "diagnostics")]
pub(crate) fn window_report(frames: f64) {
    split_report(frames);
    quad_report(frames);
    #[cfg(feature = "diagnostics")]
    entries::caches_line(frames);
    let views = UPLOAD_VIEWS[0].swap(0, Ordering::Relaxed);
    let bytes = UPLOAD_VIEWS[1].swap(0, Ordering::Relaxed);
    if views > 0 {
        tracing::debug!(
            "  root views inside a block their list handed out (the list's allocation method): {:.1} a frame, {:.3} MB \
             a frame of blocks shown from the list's upload memory, no copy of title memory",
            views as f64 / frames,
            bytes as f64 / 1e6 / frames,
        );
    }
}

#[derive(Default)]
pub(crate) struct State {
    bare: bool,
    pipeline: usize,
    effects: u8,
    heaps: [usize; 2],
    graphics: Vec<Root>,
    compute: Vec<Root>,
    vertex: [VertexView; 32],
    index: IndexView,
    targets: Vec<usize>,
    depth: usize,
    targets_key: u64,
    depth_state: u32,
    targets_noted: Option<((u64, u64), u32)>,
    rect_target: Option<crate::diag::arc_rect::Target>,
    topology: u32,
    topology_set: bool,
    target_handles: Vec<u64>,
    depth_handle: u64,
    targets_set: bool,
    target_views: Vec<crate::submission::descriptor::RtvRecord>,
    depth_view: Option<crate::submission::descriptor::RtvRecord>,
    viewports: Vec<D3D12_VIEWPORT>,
    viewports_set: bool,
    scissors: Vec<RECT>,
    scissors_set: bool,
    blend: Option<[f32; 4]>,
    stencil: Option<u32>,
    depth_bounds: Option<[f32; 2]>,
    shading_rate: u32,
    quad_mask: Option<u64>,
    quad_classed: Option<(usize, Quad)>,
    quad_bits: u32,
    quad_hidden: bool,
    #[cfg(feature = "diagnostics")]
    quad_unused: bool,
    #[cfg(feature = "diagnostics")]
    views: Views,
    host_pipeline: usize,
    host_roots: [usize; 2],
    sent: Sent,
    host_heaps: [usize; 2],
    heap_tables: [(u64, u64); 3],
    dynamic: Vec<crate::submission::descriptor::DynamicRun>,
    held: Vec<HeldResource>,
    held_ptrs: crate::host::FastSet<usize>,
    live: crate::submission::descriptor::stage::Live,
    seen: Seen,
    staged_memo: entries::staged_memo::StagedMemo,
    record_words: entries::by_record::RecordWords,
    kept_lists: tables::kept::KeptLists,
    own_slots: tables::OwnSlots,
    root_uav_slots: crate::host::FastMap<(usize, u64, u64), RootSlot>,
    table_slots: [Vec<SlotTable>; 2],
    persistent: Vec<Persistent>,
    lent: Option<Box<Built>>,
    room_counted: u64,
    singles: (usize, Vec<u32>),
    list_views: crate::host::FastMap<(usize, usize), u32>,
    list_room: tables::Room,
    raw_constants: entries::raw_constants::RawConstants,
    tables_gone: bool,
    upload_blocks: Vec<UploadBlock>,
    part: u64,
    scratch: Scratch,
    memo: Memo,
    input_vertex: Option<InputKey>,
    input_index: Option<InputKey>,
    input_copies: Vec<(bool, std::sync::Arc<crate::memory::shadow::Shadow>, u64, u64)>,
    posed: fixed_states::Posed,
    promoted: promoted::Promoted,
    raw_chains: crate::presentation::upscale::raw_shadows::Chains,
    hits: rested::Hits,
    marks: depth_first::Marks,
    depth_map: depth_again::Due,
    lists_here: lists::Here,
    launch_runs: launch_runs::Launches,
}

type InputKey = ((u64, u64), u64, u64, u32);

struct HeldResource(#[allow(dead_code)] crate::submission::descriptor::host::KeptResource);
unsafe impl Send for HeldResource {}

type Lease<'a> = Option<&'a std::sync::Arc<crate::memory::direct_slab::DirectLease>>;

impl State {
    fn hold(&mut self, resource: crate::submission::descriptor::host::KeptResource) {
        let new = self.held_ptrs.insert(resource.key());
        if new || !crate::submission::descriptor::host::hold_once() {
            self.held.push(HeldResource(resource));
        }
    }

    fn hold_buffer(&mut self, buffer: &ID3D12Resource, lease: Lease) {
        use windows::core::Interface;
        let key = lease.map_or_else(|| buffer.as_raw() as usize, |l| std::sync::Arc::as_ptr(l) as usize);
        if self.held_ptrs.insert(key) {
            self.held.push(HeldResource(crate::submission::descriptor::host::KeptResource::new(buffer.clone(), lease.cloned())));
        }
    }

    fn raw_at_list(
        &mut self,
        host: &crate::submission::descriptor::host::HostHeap,
        slot: u32,
        buffer: &ID3D12Resource,
        lease: Lease,
        offset: u64,
        len: u64,
    ) -> Option<()> {
        if !crate::submission::descriptor::host::hold_once() {
            return host.raw_at_with(slot, buffer, lease, offset, len);
        }
        self.hold_buffer(buffer, lease);
        host.raw_at_held(slot, buffer, offset, len)
    }

    fn raw_by_register(
        &mut self,
        host: &crate::submission::descriptor::host::HostHeap,
        slot: u32,
        buffer: &ID3D12Resource,
        lease: Lease,
        offset: u64,
        len: u64,
    ) -> Option<()> {
        if !crate::submission::descriptor::host::hold_once() {
            return host.raw_at_with(slot, buffer, lease, offset, len);
        }
        self.hold_buffer(buffer, lease);
        host.raw_by_register(slot, buffer, offset, len)
    }

    fn raw_uav_by_register(
        &mut self,
        host: &crate::submission::descriptor::host::HostHeap,
        slot: u32,
        buffer: &ID3D12Resource,
        lease: Lease,
        offset: u64,
        len: u64,
    ) {
        if !crate::submission::descriptor::host::hold_once() {
            return host.raw_uav_at_with(slot, buffer, lease, offset, len);
        }
        self.hold_buffer(buffer, lease);
        host.raw_uav_by_register(slot, buffer, offset, len);
    }
}

#[derive(Default)]
struct Scratch {
    values: Vec<u32>,
    first: (u64, Vec<u32>),
    made: Vec<(u8, u32)>,
    addresses: Vec<u64>,
    constants: Vec<u32>,
    words: tables::StageWords,
    starts: Vec<Placed>,
    selected: Vec<u32>,
    fills: Vec<(usize, usize)>,
    direct: Vec<u64>,
    direct_rows: u32,
    records: Vec<[u64; 4]>,
    table: Vec<[u32; 8]>,
    own: Vec<tables::OfItsOwn>,
    wanted: Vec<u32>,
    reach: Vec<reach::Touch>,
    starved: bool,
}

impl Scratch {
    fn clear(&mut self) {
        use crate::host::Reuse;
        let Scratch {
            values,
            first,
            made,
            addresses,
            constants,
            words,
            starts,
            selected,
            fills,
            direct,
            direct_rows,
            records,
            table,
            own,
            wanted,
            reach,
            starved,
        } = self;
        values.reuse();
        first.1.reuse();
        made.reuse();
        addresses.reuse();
        constants.reuse();
        words.clear();
        starts.reuse();
        selected.reuse();
        fills.reuse();
        direct.reuse();
        *direct_rows = 0;
        records.reuse();
        table.reuse();
        own.reuse();
        wanted.reuse();
        reach.reuse();
        *starved = false;
    }
}

struct UploadBlock {
    start: u64,
    len: u64,
    copy: Option<(ID3D12Resource, u64, u64)>,
}

#[cfg(feature = "diagnostics")]
static UPLOAD_VIEWS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

static RAN: crate::submission::spread_counts::Spread<2> = crate::submission::spread_counts::Spread::new();
const RAN_DRAWS: usize = 0;
const RAN_DISPATCHES: usize = 1;

#[inline]
fn count_drawn() {
    RAN.add(RAN_DRAWS, 1);
}

#[inline]
fn count_dispatched() {
    RAN.add(RAN_DISPATCHES, 1);
}

pub(crate) fn drawn() -> u64 {
    RAN.get(RAN_DRAWS)
}

pub(crate) fn take_dropped() -> u64 {
    DROPPED.swap(0, Ordering::Relaxed)
}

pub(crate) fn dropped_now() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}

static DROPPED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn dispatched() -> u64 {
    RAN.get(RAN_DISPATCHES)
}

type RootSlot = (u32, Option<std::sync::Arc<crate::memory::shadow::Shadow>>);

const TRIANGLE_FAN: u32 = 6;
const RECTANGLES: u32 = 17;
const LINE_LOOP: u32 = 18;
const QUADS: u32 = 19;
const QUAD_STRIP: u32 = 20;

struct CastUse {
    written: Vec<usize>,
    #[cfg(feature = "diagnostics")]
    read: Vec<usize>,
    #[cfg(feature = "diagnostics")]
    both: bool,
}

impl CastUse {
    fn clear(&mut self) {
        self.written.clear();
        #[cfg(feature = "diagnostics")]
        {
            self.read.clear();
            self.both = false;
        }
    }

    fn read(&mut self, texture: usize) -> bool {
        let written = self.written.contains(&texture);
        #[cfg(feature = "diagnostics")]
        {
            self.read.push(texture);
            self.both |= written;
        }
        written
    }

    fn wrote(&mut self, texture: usize) {
        self.written.push(texture);
        #[cfg(feature = "diagnostics")]
        if !self.read.is_empty() && self.read.contains(&texture) {
            self.both = true;
        }
    }
}

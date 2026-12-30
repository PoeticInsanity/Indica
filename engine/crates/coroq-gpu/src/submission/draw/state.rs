// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_DEPTH_STENCIL_VIEW_DESC, D3D12_DSV_FLAG_READ_ONLY_DEPTH, D3D12_DSV_FLAG_READ_ONLY_STENCIL,
    D3D12_RESOURCE_DESC, D3D12_VIEWPORT, ID3D12GraphicsCommandList1, ID3D12Resource,
};
use windows::core::Interface;

use crate::device::object::This;
use crate::host::HostList;
use crate::memory::fed_heap::frame_pages::{self, Way};
use crate::submission::descriptor::{DynamicRun, RtvRecord};
use crate::submission::tablefill::Described;

#[cfg(feature = "diagnostics")]
use super::CELLS_READ;
use super::fixed_states::{self, TitleFixed};
#[cfg(feature = "diagnostics")]
use super::quad::{QuadN, quad_count};
use super::tables::{Persistent, ROOM_KEPT, SlotTable, bound_room};
use super::{
    DEPTH_READ, DEPTH_WRITE, IndexView, LINE_LOOP, QUAD_STRIP, QUADS, RECTANGLES, Root, State,
    TRIANGLE_FAN, VertexView,
};

impl Drop for State {
    fn drop(&mut self) {
        for &run in &self.dynamic {
            crate::submission::descriptor::release_dynamic(run);
        }
        super::tables::room_counted(self.room_counted, 0);
    }
}

pub(crate) fn views_of(handles: &[u64], depth: u64, views: &mut smallvec::SmallVec<[RtvRecord; 8]>) -> Option<RtvRecord> {
    for &h in handles {
        match crate::submission::descriptor::rtv_record(h) {
            Some(record) => views.push(record),
            None => once!(
                handle = format_args!("{h:#x}"),
                "render target: no recorded view"
            ),
        }
    }
    let depth = crate::submission::descriptor::dsv_record(depth);
    crate::presentation::upscale::rr::targets_set(views, depth.as_ref());
    depth
}

impl State {
    pub(crate) fn reset(&mut self, pipeline: This) {
        self.clear();
        self.begin_effects();
        self.pipeline = self.form_of(pipeline);
    }

    pub(crate) fn begin_effects(&mut self) {
        self.effects = crate::pipeline::screen_effects::in_force();
    }

    fn form_of(&self, pipeline: This) -> usize {
        if self.effects == 0 {
            pipeline as usize
        } else {
            crate::pipeline::with_effects(pipeline, self.effects) as usize
        }
    }

    pub(crate) fn clear(&mut self) {
        use crate::host::Reuse;
        let State {
            bare: _,
            pipeline,
            effects,
            heaps,
            graphics,
            compute,
            vertex,
            index,
            targets,
            depth,
            targets_key,
            depth_state,
            targets_noted,
            rect_target,
            topology,
            topology_set,
            target_handles,
            depth_handle,
            targets_set,
            target_views,
            depth_view,
            viewports,
            viewports_set,
            scissors,
            scissors_set,
            blend,
            stencil,
            depth_bounds,
            shading_rate,
            quad_mask,
            quad_classed,
            quad_bits,
            quad_hidden,
            #[cfg(feature = "diagnostics")]
            quad_unused,
            #[cfg(feature = "diagnostics")]
            views,
            host_pipeline,
            host_roots,
            sent: _,
            host_heaps,
            heap_tables,
            dynamic,
            held,
            held_ptrs,
            live,
            seen,
            staged_memo: _,
            record_words,
            kept_lists,
            own_slots,
            root_uav_slots,
            table_slots,
            persistent,
            lent,
            room_counted,
            singles,
            list_views,
            list_room,
            raw_constants,
            tables_gone,
            upload_blocks,
            part,
            scratch,
            memo,
            input_vertex,
            input_index,
            input_copies,
            posed,
            promoted,
            raw_chains,
            hits,
            marks,
            depth_map,
            lists_here,
            launch_runs,
        } = self;
        for &run in dynamic.iter() {
            crate::submission::descriptor::release_dynamic(run);
        }
        *pipeline = 0;
        *effects = 0;
        *heaps = [0; 2];
        graphics.reuse();
        compute.reuse();
        *vertex = [VertexView::default(); 32];
        *index = IndexView::default();
        targets.reuse();
        *depth = 0;
        *targets_key = 0;
        *depth_state = 0;
        *targets_noted = None;
        *rect_target = None;
        *topology = 0;
        *topology_set = false;
        target_handles.reuse();
        *depth_handle = 0;
        *targets_set = false;
        target_views.reuse();
        *depth_view = None;
        viewports.reuse();
        *viewports_set = false;
        scissors.reuse();
        *scissors_set = false;
        *blend = None;
        *stencil = None;
        *depth_bounds = None;
        *shading_rate = 0;
        *quad_mask = None;
        *quad_classed = None;
        *quad_bits = 0;
        *quad_hidden = false;
        #[cfg(feature = "diagnostics")]
        {
            *quad_unused = false;
        }
        #[cfg(feature = "diagnostics")]
        views.reuse();
        *host_pipeline = 0;
        *host_roots = [0; 2];
        *host_heaps = [0; 2];
        *heap_tables = [(0, 0); 3];
        dynamic.reuse();
        held.reuse();
        held_ptrs.reuse();
        live.end();
        seen.clear();
        record_words.clear();
        kept_lists.clear();
        own_slots.clear();
        root_uav_slots.reuse();
        table_slots.iter_mut().flatten().for_each(SlotTable::forget);
        persistent.iter_mut().for_each(Persistent::unmake);
        let room = bound_room(table_slots, persistent, lent, ROOM_KEPT) as u64;
        super::tables::room_counted(*room_counted, room);
        *room_counted = room;
        singles.0 = 0;
        singles.1.reuse();
        list_views.reuse();
        list_room.forget();
        raw_constants.clear();
        *tables_gone = false;
        upload_blocks.reuse();
        *part = 0;
        scratch.clear();
        memo.clear();
        *input_vertex = None;
        *input_index = None;
        input_copies.clear();
        posed.forget();
        promoted.clear();
        *raw_chains = Default::default();
        hits.clear();
        *marks = Default::default();
        *depth_map = Default::default();
        *lists_here = Default::default();
        *launch_runs = Default::default();
    }

    pub(crate) fn is_bare(&self) -> bool {
        self.bare
    }

    pub(crate) fn bared(&mut self, bare: bool) {
        self.bare = bare;
    }

    pub(crate) fn leaves_to(&mut self, bare: &mut State) {
        std::mem::swap(&mut self.dynamic, &mut bare.dynamic);
        std::mem::swap(&mut self.held, &mut bare.held);
        std::mem::swap(&mut self.live, &mut bare.live);
        bare.tables_gone = self.tables_gone;
        (self.bare, bare.bare) = (false, true);
    }

    pub(crate) fn lets_go(&mut self) {
        for run in self.dynamic.drain(..) {
            crate::submission::descriptor::release_dynamic(run);
        }
        self.held.clear();
        self.live.end();
        self.tables_gone = false;
    }

    pub(crate) fn slots_out(&mut self, runs: &mut Vec<DynamicRun>) {
        runs.append(&mut self.dynamic);
    }

    pub(crate) fn slots_of(&self, ring: u64) -> u32 {
        self.dynamic.iter().map(|run| run.slots_of(ring)).sum()
    }

    pub(crate) fn let_list_room_go(&mut self) {
        self.record_words.let_room_go();
        self.kept_lists.let_room_go();
        let room = bound_room(&mut self.table_slots, &mut self.persistent, &mut self.lent, 0) as u64;
        super::tables::room_counted(self.room_counted, room);
        self.room_counted = room;
    }

    pub(crate) fn tables_done(&mut self) {
        self.launch_runs.disturbed();
        self.memo.clear();
        self.input_vertex = None;
        self.input_index = None;
        self.input_copies.clear();
        self.live.end();
        if self.tables_gone && self.dynamic.is_empty() {
            return;
        }
        if self.tables_gone {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!("descriptor tables: a list ran again after they were given back"));
        }
        for run in self.dynamic.drain(..) {
            crate::submission::descriptor::release_dynamic(run);
        }
        self.held.clear();
        self.held_ptrs.clear();
        self.root_uav_slots.clear();
        self.table_slots.iter_mut().flatten().for_each(|s| s.built.made = false);
        self.persistent.iter_mut().for_each(Persistent::unmake);
        self.singles.1.clear();
        self.list_views.clear();
        self.list_room.forget();
        self.raw_constants.clear();
        self.own_slots.clear();
        self.promoted.clear();
        self.tables_gone = true;
    }

    pub(crate) fn set_topology(&mut self, list: &HostList, topology: u32) {
        self.topology = topology;
        self.topology_set = true;
        let host = host_topology(topology);
        if fixed_states::on() {
            self.posed.topology_to(list, host);
            return;
        }
        list.list.topology(host);
    }

    pub(crate) fn set_pipeline(&mut self, pipeline: This) {
        let formed = self.form_of(pipeline);
        if std::mem::replace(&mut self.pipeline, formed) != formed {
            self.launch_runs.disturbed();
        }
        super::program_memory::set(self.pipeline);
        #[cfg(feature = "diagnostics")]
        if std::mem::take(&mut self.quad_unused) {
            quad_count(QuadN::ResetUnused, 1);
        }
        self.quad_mask = None;
        self.quad_classed = None;
    }

    pub(crate) fn set_heaps(&mut self, heaps: &[This]) {
        let before = std::mem::take(&mut self.heaps);
        for &h in heaps {
            if !h.is_null() {
                let samplers = crate::submission::descriptor::heap(h).samplers();
                self.heaps[usize::from(samplers)] = h as usize;
            }
        }
        if before != self.heaps {
            self.launch_runs.disturbed();
        }
    }

    pub(super) fn note_hair_tables(&self, p: &crate::pipeline::host::HostPipeline) {
        if p.hair_resolve
            && let Some(&Root::Table(first)) = self.compute.first()
        {
            crate::textures::hair_tables::note(|| {
                crate::textures::hair_tables::VIEWS_AT.map(|at| {
                    self.heap_of(first + at).and_then(|_| crate::submission::descriptor::view(first + at))
                })
            });
        }
    }

    pub(super) fn note_sky(&self, list: &HostList, hash: &str) {
        if crate::diag::sky_watch::watches(hash)
            && let [Root::Table(shared), Root::Table(own), ..] = self.compute[..]
        {
            crate::diag::sky_watch::dispatched(list, hash, shared, own);
        }
    }

    pub(super) fn heap_of(&self, handle: u64) -> Option<&'static crate::submission::descriptor::Heap> {
        self.heaps
            .iter()
            .filter(|&&h| h != 0)
            .map(|&h| crate::submission::descriptor::heap(h as This))
            .find(|h| h.index(handle).is_some())
    }

    fn roots(&mut self, compute: bool) -> &mut Vec<Root> {
        if compute {
            &mut self.compute
        } else {
            &mut self.graphics
        }
    }

    pub(super) fn roots_ref(&self, compute: bool) -> &Vec<Root> {
        if compute {
            &self.compute
        } else {
            &self.graphics
        }
    }

    pub(crate) fn set_table(&mut self, compute: bool, slot: u32, handle: u64) {
        let slots = &mut self.table_slots[usize::from(compute)];
        let s = slot as usize;
        if slots.len() <= s {
            slots.resize_with(s + 1, SlotTable::default);
        }
        let at = &mut slots[s];
        if let Some(layout) = crate::submission::tablefill::noted(handle) {
            at.built.prior = at.built.made;
            (at.table, at.described, at.built.made) = (handle, Described::Transient(layout), false);
            self.promoted.transient_filled();
            self.launch_runs.disturbed();
        } else if at.table != handle || at.described == Described::None {
            (at.table, at.described, at.built.made) = (handle, crate::submission::tablefill::unfilled(handle), false);
        }
        if !matches!(self.roots_ref(compute).get(s), Some(Root::Table(now)) if *now == handle) {
            self.launch_runs.disturbed();
        }
        set(self.roots(compute), slot, Root::Table(handle));
    }

    pub(crate) fn described(&self, compute: bool, slot: u32) -> Described {
        self.table_slots[usize::from(compute)].get(slot as usize).map_or(Described::None, |table| table.described)
    }

    pub(crate) fn set_view(&mut self, compute: bool, slot: u32, address: u64, size: u64) {
        crate::memory::streamed::card_pieces::named(address, size);
        self.launch_runs.disturbed();
        set(self.roots(compute), slot, Root::View(address, size));
    }

    pub(crate) fn set_constants(&mut self, compute: bool, slot: u32, values: &[u32], offset: u32) {
        if compute {
            self.launch_runs.words_given(&self.compute, slot, values, offset);
        }
        let roots = self.roots(compute);
        let s = slot as usize;
        if !matches!(roots.get(s), Some(Root::Constants(_))) {
            set(roots, slot, Root::Constants(Vec::new()));
        }
        if let Root::Constants(c) = &mut roots[s] {
            let end = offset as usize + values.len();
            if c.len() < end {
                c.resize(end, 0);
            }
            c[offset as usize..end].copy_from_slice(values);
        }
    }

    pub(crate) fn set_vertex_buffers(&mut self, start: u32, views: &[VertexView]) {
        self.set_vertex_buffers_as(start, views, input_same());
    }

    fn set_vertex_buffers_as(&mut self, start: u32, views: &[VertexView], same: bool) {
        let mut changed = !same;
        for (i, v) in views.iter().enumerate() {
            let v = VertexView { address: frame_pages::given(v.address, Way::Buffer), ..*v };
            if let Some(slot) = self.vertex.get_mut(start as usize + i) {
                changed |= *slot != v;
                *slot = v;
            }
        }
        if changed {
            self.input_vertex = None;
        }
    }

    pub(crate) fn clear_vertex_buffers(&mut self, start: u32, count: u32) {
        self.clear_vertex_buffers_as(start, count, input_same());
    }

    fn clear_vertex_buffers_as(&mut self, start: u32, count: u32, same: bool) {
        let mut changed = !same;
        for slot in self.vertex.iter_mut().skip(start as usize).take(count as usize) {
            changed |= *slot != VertexView::default();
            *slot = VertexView::default();
        }
        if changed {
            self.input_vertex = None;
        }
    }

    pub(crate) fn set_index_buffer(&mut self, view: Option<&IndexView>) {
        self.set_index_buffer_as(view, input_same());
    }

    fn set_index_buffer_as(&mut self, view: Option<&IndexView>, same: bool) {
        let view = view.copied().unwrap_or_default();
        let view = IndexView { address: frame_pages::given(view.address, Way::Buffer), ..view };
        if !same || self.index != view {
            self.input_index = None;
        }
        self.index = view;
    }

    pub(crate) fn set_targets(&mut self, list: &HostList, handles: &[u64], depth: u64) {
        if crate::host::host().is_none() {
            return;
        }
        let mut views = smallvec::SmallVec::new();
        let depth_view = views_of(handles, depth, &mut views);
        self.take_targets(list, handles, depth, &views, depth_view);
    }

    pub(crate) fn take_targets(
        &mut self,
        list: &HostList,
        handles: &[u64],
        depth: u64,
        views: &[RtvRecord],
        depth_view: Option<RtvRecord>,
    ) {
        if crate::host::host().is_none() {
            return;
        }
        self.target_handles.clear();
        self.target_handles.extend_from_slice(handles);
        self.depth_handle = depth;
        self.targets_set = true;
        self.target_views.clear();
        self.target_views.extend_from_slice(views);
        self.depth_view = depth_view;
        if self.depth_view.is_some_and(|record| crate::textures::resource::depth_and_unordered(record.resource)) {
            crate::textures::resource::DEPTH_UNORDERED[1].fetch_add(1, Ordering::Relaxed);
        }
        self.targets_viewed(list);
    }

    fn targets_viewed(&mut self, list: &HostList) {
        if crate::host::host().is_none() {
            return;
        }
        #[cfg(feature = "diagnostics")]
        CELLS_READ.with(|c| c.set((0, 0, 0)));
        self.targets_noted = None;
        self.targets.clear();
        let mut set = crate::host::compute_queue::TargetSet::default();
        for record in &self.target_views {
            let Some(texture) = crate::textures::resource::host_resource(record.resource) else {
                let null = record
                    .desc()
                    .filter(|d| d.Format.0 != 0 && d.ViewDimension.0 != 0);
                if let Some(desc) = null {
                    set.colours.push((None, Some(desc)));
                }
                continue;
            };
            self.targets.push(record.resource as usize);
            #[cfg(feature = "diagnostics")]
            crate::diag::capture::track_dumped_target(record.resource);
            set.colours.push((Some(texture.clone()), record.desc()));
        }
        self.depth = 0;
        self.depth_state = DEPTH_WRITE;
        let dsv = self.depth_view.and_then(|record| {
            let texture = crate::textures::resource::host_resource(record.resource)?;
            self.depth = record.resource as usize;
            self.depth_state = depth_state(texture, record.depth_desc().as_ref());
            #[cfg(feature = "diagnostics")]
            crate::diag::capture::track_dumped_target(record.resource);
            Some((texture.clone(), record.depth_desc()))
        });
        self.targets_key = self.targets.iter().fold(self.depth as u64, |key, &t| key.rotate_left(17) ^ t as u64) << 2 | 2;
        list.twin_held.binds(dsv.as_ref().map_or(0, |(texture, _)| texture.as_raw() as usize));
        set.depth = dsv;
        self.rect_target = crate::diag::arc_rect::target(&set);
        let captured = list.list.targets(set);
        if let Some(target) = &mut self.rect_target {
            target.deferred = captured;
        }
    }

    fn first_target(&self) -> Option<D3D12_RESOURCE_DESC> {
        let first = self.targets.first().copied().or((self.depth != 0).then_some(self.depth))?;
        crate::textures::resource::host_resource(first as crate::device::object::This).map(|texture| unsafe { texture.GetDesc() })
    }

    pub(super) fn target_size(&self) -> Option<[u32; 2]> {
        self.first_target().map(|desc| [desc.Width as u32, desc.Height])
    }

    pub(super) fn targets_name(&self) -> std::borrow::Cow<'static, str> {
        let Some(desc) = self.first_target() else {
            return "draws, no target".into();
        };
        let depth = if self.depth != 0 { " and depth" } else { "" };
        match self.targets.len() {
            0 => format!("draws {}x{}, depth only", desc.Width, desc.Height).into(),
            1 => format!("draws {}x{}, 1 target{depth}", desc.Width, desc.Height).into(),
            n => format!("draws {}x{}, {n} targets{depth}", desc.Width, desc.Height).into(),
        }
    }

    pub(crate) fn set_viewports(&mut self, list: &HostList, viewports: &[D3D12_VIEWPORT]) {
        self.viewports.clear();
        self.viewports.extend_from_slice(viewports);
        self.viewports_set = true;
        if fixed_states::on() {
            self.posed.viewports_to(list, viewports);
            return;
        }
        crate::submission::draw::viewports(list, viewports);
    }

    pub(crate) fn set_scissors(&mut self, list: &HostList, rects: &[RECT]) {
        self.quad_hidden = false;
        self.scissors.clear();
        self.scissors.extend_from_slice(rects);
        self.scissors_set = true;
        if fixed_states::on() {
            self.posed.scissors_to(list, rects);
            return;
        }
        crate::submission::draw::scissors(list, rects);
    }

    pub(crate) fn set_blend_factor(&mut self, list: &HostList, factor: Option<&[f32; 4]>) {
        self.blend = factor.copied();
        if fixed_states::on() {
            self.posed.blend_factor_to(list, factor);
            return;
        }
        crate::submission::draw::blend_factor(list, factor);
    }

    pub(crate) fn set_stencil_ref(&mut self, list: &HostList, reference: u32) {
        self.stencil = Some(reference);
        if fixed_states::on() {
            self.posed.stencil_ref_to(list, reference);
            return;
        }
        crate::submission::draw::stencil_ref(list, reference);
    }

    pub(crate) fn set_depth_bounds(&mut self, list: &HostList, min: f32, max: f32) {
        self.depth_bounds = Some([min, max]);
        if fixed_states::on() {
            self.posed.depth_bounds_to(list, min, max);
            return;
        }
        crate::submission::draw::depth_bounds(list, min, max);
    }

    fn viewports_to_replay(&self) -> Option<&[D3D12_VIEWPORT]> {
        replay_set(self.viewports_set, &self.viewports)
    }

    fn scissors_to_replay(&self) -> Option<&[RECT]> {
        replay_set(self.scissors_set, &self.scissors)
    }

    pub(crate) fn host_compute_lost(&mut self) {
        self.host_pipeline = 0;
        self.host_roots[1] = 0;
        self.launch_runs.disturbed();
    }

    pub(crate) fn replay(&mut self, list: &HostList) {
        crate::diag::card_time::own(list, crate::diag::card_time::GUEST_LIST_OPENING);
        self.part += 1;
        for block in &mut self.upload_blocks {
            block.copy = None;
        }
        self.set_again(list);
    }

    pub(crate) fn after_foreign(&mut self, list: &HostList) {
        self.set_again(list);
    }

    pub(super) fn set_again(&mut self, list: &HostList) {
        self.launch_runs.disturbed();
        self.host_pipeline = 0;
        self.host_roots = [0; 2];
        self.host_heaps = [0; 2];
        self.input_vertex = None;
        self.input_index = None;
        if fixed_states::on() {
            self.fixed_again(list);
            return;
        }
        if self.topology_set {
            self.set_topology(list, self.topology);
        }
        if self.targets_set {
            self.targets_viewed(list);
        } else {
            list.list.targets(crate::host::compute_queue::TargetSet::default());
        }
        if let Some(viewports) = self.viewports_to_replay() {
            crate::submission::draw::viewports(list, viewports);
        }
        if self.scissors_to_replay().is_some() {
            let rects = std::mem::take(&mut self.scissors);
            self.set_scissors(list, &rects);
        }
        if let Some(factor) = self.blend {
            crate::submission::draw::blend_factor(list, Some(&factor));
        }
        if let Some(reference) = self.stencil {
            crate::submission::draw::stencil_ref(list, reference);
        }
        if let Some([min, max]) = self.depth_bounds {
            crate::submission::draw::depth_bounds(list, min, max);
        }
    }

    fn fixed_again(&mut self, list: &HostList) {
        list.fixed_state_lost();
        self.posed.forget();
        if self.targets_set {
            self.targets_viewed(list);
        } else {
            list.list.targets(crate::host::compute_queue::TargetSet::default());
        }
        let title = TitleFixed {
            topology: self.topology_set.then(|| host_topology(self.topology)),
            viewports: replay_set(self.viewports_set, &self.viewports),
            scissors: replay_set(self.scissors_set, &self.scissors),
            blend: self.blend,
            stencil: self.stencil,
            depth_bounds: self.depth_bounds,
        };
        self.posed.replay_to(list, &title);
    }
}

fn empty_raster_replay() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_EMPTY_RASTER_REPLAY").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "command lists: viewports and scissors the title set empty are {} when a list's state is replayed \
             (COROQ_EMPTY_RASTER_REPLAY=0: only non-empty ones are replayed)",
            if on { "replayed empty" } else { "left as the last pass set them" }
        );
        on
    })
}

fn replay_set<T>(set: bool, values: &[T]) -> Option<&[T]> {
    if empty_raster_replay() { set.then_some(values) } else { (!values.is_empty()).then_some(values) }
}

fn host_topology(topology: u32) -> i32 {
    let host = match topology {
        RECTANGLES => 4,
        TRIANGLE_FAN | LINE_LOOP | QUADS | QUAD_STRIP => {
            once!(
                topology,
                "topology: a console topology is drawn as a triangle list"
            );
            4
        }
        t => t,
    };
    host as i32
}

fn set(roots: &mut Vec<Root>, slot: u32, root: Root) {
    let slot = slot as usize;
    if roots.len() <= slot {
        roots.resize(slot + 1, Root::None);
    }
    roots[slot] = root;
}

fn depth_state(texture: &ID3D12Resource, desc: Option<&D3D12_DEPTH_STENCIL_VIEW_DESC>) -> u32 {
    const ONE_PLANE: [i32; 2] = [55, 40];
    let Some(desc) = desc else {
        return DEPTH_WRITE;
    };
    let format = if desc.Format.0 == 0 {
        unsafe { texture.GetDesc() }.Format.0
    } else {
        desc.Format.0
    };
    let mut needed = D3D12_DSV_FLAG_READ_ONLY_DEPTH.0;
    if !ONE_PLANE.contains(&format) {
        needed |= D3D12_DSV_FLAG_READ_ONLY_STENCIL.0;
    }
    if desc.Flags.0 & needed == needed {
        DEPTH_READ
    } else {
        DEPTH_WRITE
    }
}

pub(crate) fn viewports(list: &HostList, viewports: &[D3D12_VIEWPORT]) {
    list.list.viewports(viewports);
}

pub(crate) fn scissors(list: &HostList, rects: &[RECT]) {
    list.list.scissors(rects);
}

pub(crate) fn blend_factor(list: &HostList, factor: Option<&[f32; 4]>) {
    list.list.blend_factor(factor);
}

pub(crate) fn stencil_ref(list: &HostList, reference: u32) {
    #[cfg(feature = "diagnostics")]
    crate::diag::capture::op(std::ptr::from_ref(list) as usize, || format!("STENCIL REF {reference:#x}"));
    list.list.stencil_ref(reference);
}

pub(crate) fn depth_bounds(list: &HostList, min: f32, max: f32) {
    #[cfg(feature = "diagnostics")]
    crate::diag::capture::op(std::ptr::from_ref(list) as usize, || {
        format!("DEPTH BOUNDS {min}..{max}")
    });
    if !crate::host::host().is_some_and(|h| h.depth_bounds()) {
        return;
    }
    if list.list.on_compute() || crate::submission::record_lean::on(crate::submission::record_lean::Piece::Mesh) {
        list.list.depth_bounds(min, max);
    } else if let Ok(l1) = list.list.cast::<ID3D12GraphicsCommandList1>() {
        unsafe { l1.OMSetDepthBounds(min, max) };
    }
}

fn input_same() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_INPUT_SAME").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "draws: vertex and index buffers set again unchanged {} (COROQ_INPUT_SAME)",
            if on { "stay bound" } else { "are bound again" }
        );
        on
    })
}

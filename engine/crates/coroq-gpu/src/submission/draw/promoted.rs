// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_shader::ResourceType;

use crate::device::object::This;
use crate::host::{FastMap, HostList};
use crate::pipeline::host::Stage;
use crate::submission::tablefill::{self, N};

use super::State;
use super::roots::Arg;

mod at_once;
mod by_place;
mod from_staged;
mod roots;
mod sources;
mod stage_cache;
#[cfg(test)]
mod tests;
mod views;

#[cfg(test)]
pub(super) use at_once::GIVEN_AT_ONCE;
use by_place::ByPlace;
use stage_cache::{
    PROMOTED_STAGE_MAX_ARGS, PendingStage, PromotedStageArg, PromotedStageCache,
    PromotedStageEpoch, snapshot_promoted_slots,
};
use views::{BundleReads, BundleRecordCache, BundleViews, FedTableSrvCache, PromotedTableSlot};

fn stage_cache_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on("COROQ_PROMOTED_STAGE_CACHE");
        tracing::info!(
            on,
            "promoted bindings: a stage resolved before under the same epochs binds its arguments again \
             (COROQ_PROMOTED_STAGE_CACHE{})",
            if on { "=0: resolved at every bind" } else { "" }
        );
        on
    })
}

pub(super) fn indirect_epoch_split() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on("COROQ_PROMOTED_EPOCH_SPLIT");
        tracing::info!(
            on,
            "promoted bindings: stages and bundles of table views {} (COROQ_PROMOTED_EPOCH_SPLIT{})",
            if on { "stay bound across buffer writes" } else { "are resolved again after every buffer write" },
            if on { "=0: resolved again after every buffer write" } else { "" }
        );
        on
    })
}

fn switch_on(name: &str) -> bool {
    std::env::var(name).map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CachedCbv {
    gpu: u64,
    epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CachedSrv {
    gpu: u64,
    bias: u32,
    object_asked: Option<u64>,
}

#[derive(Default)]
pub(super) struct Promoted {
    shifts: u32,
    raw_list: u64,
    stage_cache: PromotedStageCache,
    cbv_cache_key: (u64, u64, u64),
    cbv_epoch: u64,
    cbv_gpu_cache: FastMap<(u64, u32), CachedCbv>,
    cbv_pad_gpu_cache: FastMap<(u64, u32, u32, bool), u64>,
    const_raw_srv: FastMap<(usize, u64, u32), u32>,
    srv_cache_key: (u64, u64, u64),
    srv_gpu_cache: FastMap<(u32, u32, u32), CachedSrv>,
    fed_srv_pad_cache: FastMap<(u64, u32, u32), u64>,
    srv_pad_gpu_key: (u64, u64, u64, u64),
    srv_pad_gpu_cache: FastMap<(u32, u32, u32), CachedSrv>,
    fed_pad_gpu_cache: FastMap<(u64, u32, u32), u64>,
    fed_table_srv_cache: FedTableSrvCache,
    table_srv_cache_key: (u64, u64, u64, u64, u64),
    table_srv_slot_cache: FastMap<(usize, u32, u32, u8), PromotedTableSlot>,
    placeholder_slots: FastMap<(usize, u32, u32, u8), (u32, u32)>,
    placeholder_epoch: (u64, u64),
    null_shape_slots: FastMap<(usize, u8), u32>,
    shapes: FastMap<(u32, u32), u8>,
    bundle_records: BundleRecordCache,
    bundle_reads: BundleReads,
    bundle_views: BundleViews,
    bundle_slots: (usize, std::ops::Range<u32>),
    by_place: ByPlace,
    run: crate::submission::descriptor::host::promoted::Run,
    written: super::readable::WrittenViews,
    static_epoch: StaticEpoch,
    static_number: u32,
}

type StaticEpoch = (u64, u64, u64, u64);

#[derive(Clone, Copy)]
struct Keys {
    refresh: (u64, u64),
    indirect_epoch: u64,
    stage_seq: u64,
    buffer_seq: u64,
}

#[inline]
fn reads_fixed_data(kind: Arg, reads_volatile: bool) -> bool {
    !reads_volatile || kind == Arg::Cbv
}

impl Promoted {
    pub(super) fn clear(&mut self) {
        use crate::host::Reuse;
        self.shifts = 0;
        self.raw_list = 0;
        self.stage_cache.invalidate();
        self.cbv_cache_key = Default::default();
        self.cbv_epoch = 0;
        self.cbv_gpu_cache.reuse();
        self.cbv_pad_gpu_cache.reuse();
        self.const_raw_srv.reuse();
        self.srv_cache_key = Default::default();
        self.srv_gpu_cache.reuse();
        self.fed_srv_pad_cache.reuse();
        self.srv_pad_gpu_key = Default::default();
        self.srv_pad_gpu_cache.reuse();
        self.fed_pad_gpu_cache.reuse();
        self.fed_table_srv_cache.clear();
        self.table_srv_cache_key = Default::default();
        self.table_srv_slot_cache.reuse();
        self.bundle_views.clear();
        self.placeholder_slots.reuse();
        self.placeholder_epoch = Default::default();
        self.null_shape_slots.reuse();
        if self.shapes.len() > SHAPES_MOST {
            self.shapes.clear();
        }
        self.bundle_records.clear();
        self.bundle_slots = (0, 0..0);
        self.by_place.clear();
        self.written.reuse();
        self.static_epoch = Default::default();
    }

    pub(super) fn transient_filled(&mut self) {
        self.stage_cache.transient_filled();
    }

    pub(super) fn shifts(&self) -> u32 {
        self.shifts
    }

    #[inline]
    fn data_is_fixed_since(&mut self, epoch: StaticEpoch) {
        if self.static_epoch != epoch {
            self.static_epoch = epoch;
            self.static_number = self.static_number.wrapping_add(1).max(1);
        }
    }

    fn begin_list(&mut self, list_id: u64) {
        if self.raw_list != list_id {
            self.raw_list = list_id;
            self.fed_table_srv_cache.clear();
            self.bundle_records.clear();
            self.stage_cache.invalidate();
        }
    }
}

const SHAPES_MOST: usize = 1 << 14;

#[derive(Clone, Copy)]
struct ViewCtx {
    heap: &'static crate::submission::descriptor::Heap,
    host: &'static crate::submission::descriptor::host::HostHeap,
    heap_key: usize,
    staged_here: bool,
}

fn has_promoted_views(stage: &Stage) -> bool {
    !stage.promoted_table_srvs.is_empty()
        || stage.promoted_bundle.is_some()
        || !stage.promoted_table_uavs.is_empty()
        || stage.promoted_uav_bundle.is_some()
}

pub(super) fn is_promoted_root(srv: bool, slot: u8) -> bool {
    use coroq_shader::emit::{PROMOTED_CBV_BASE, PROMOTED_SRV_BASE};
    if srv {
        (PROMOTED_SRV_BASE..PROMOTED_SRV_BASE + 16).contains(&slot)
    } else {
        (PROMOTED_CBV_BASE..PROMOTED_CBV_BASE + 64).contains(&slot)
    }
}

#[inline]
fn shift_bits(shift_idx: u8, bias: u32) -> u32 {
    if shift_idx == 0xFF { 0 } else { ((bias >> 2) & 3) << (2 * u32::from(shift_idx)) }
}

fn keep(pending: &mut Option<PendingStage>, (value, param, kind): (u64, u32, Arg), steady: bool) {
    if let Some(pending) = pending {
        pending.push(PromotedStageArg { value, param, kind }, steady);
    }
}

impl State {
    pub(super) fn bind_promoted(&mut self, list: &HostList, stage: &Stage, compute: bool) -> bool {
        self.promoted.shifts = 0;
        let views = has_promoted_views(stage);
        if !views && stage.promoted_srvs.is_empty() && stage.promoted_cbvs.is_empty() && stage.promoted_samplers.is_empty() {
            return true;
        }
        let _zone = coroq_telemetry::zone_fine!("draw: promoted bindings");
        self.promoted.begin_list(list.id());
        let refresh_key = list.refresh_key();
        let indirect_epoch = list.indirect_epoch();
        let stage_seq = crate::submission::descriptor::stage::seq();
        let buffer_seq = crate::submission::descriptor::stage::buffer_seq();
        self.promoted.data_is_fixed_since((refresh_key.0, refresh_key.1, indirect_epoch, list.texture_writes()));
        self.seen.refreshes_now(list);
        self.seen.textures_now(list);
        self.seen.objects_now();
        let keys = Keys { refresh: refresh_key, indirect_epoch, stage_seq, buffer_seq };
        let at_once = at_once::on_now();
        if !at_once {
            self.prepare_buffer_caches(keys);
        }
        let ctx = if views {
            let Some(ctx) = self.view_ctx(list) else {
                once!("draw: dropped, a stage binds promoted table views without a bound view heap");
                return false;
            };
            Some(ctx)
        } else {
            None
        };
        if at_once {
            let Some(shifts) = self.promoted_at_once(list, stage, compute, ctx, keys) else { return false };
            self.promoted.shifts = shifts;
            return self.bind_promoted_samplers(list, stage, compute);
        }
        let read_only = stage.promoted_table_uavs.is_empty() && stage.promoted_uav_bundle.is_none();
        let total_args = stage.promoted_srvs.len()
            + stage.promoted_table_srvs.len()
            + usize::from(stage.promoted_bundle.is_some())
            + stage.promoted_cbvs.len();
        let eligible = read_only && (1..=PROMOTED_STAGE_MAX_ARGS).contains(&total_args) && stage_cache_enabled();
        let stage_key = (std::ptr::from_ref(stage) as usize, self.host_pipeline, compute);
        let mut shifts = 0u32;
        let mut replayed = false;
        let mut pending: Option<PendingStage> = None;
        if eligible {
            let epoch = self.promoted.stage_cache.begin_stage(PromotedStageEpoch {
                list_id: refresh_key.0,
                refresh_epoch: refresh_key.1,
                indirect_epoch,
                stage_seq,
                texture_writes: list.texture_writes(),
                objects_emptied: self.seen.objects_emptied,
                live_serial: if ctx.is_some() { self.live.serial() } else { 0 },
                heap_key: ctx.map_or(self.heaps[0], |c| c.heap_key),
                ..Default::default()
            });
            let roots = if compute { &self.compute } else { &self.graphics };
            let table_slots = &self.table_slots[usize::from(compute)];
            let (stage_ptr, pso_raw, _) = stage_key;
            if let Some((set, way)) = self.promoted.stage_cache.lookup(stage_ptr, pso_raw, compute, roots, table_slots) {
                shifts = self.promoted.stage_cache.entry(set, way).promoted_srv_shifts;
                let mut k = 0;
                while let Some(&arg) = self.promoted.stage_cache.entry(set, way).args().get(k) {
                    self.set_read(list, compute, stage, (arg.param, arg.kind, arg.value));
                    k += 1;
                }
                replayed = true;
            } else if let Some(slots) = stage.promoted_slots()
                && let Some((tables, count)) =
                    snapshot_promoted_slots(slots, roots, table_slots, self.promoted.stage_cache.transient_fill_gen)
            {
                pending = Some(PendingStage::new(epoch, tables, count));
            }
        }
        tablefill::add(if replayed { N::StagesKept } else { N::StagesFound }, 1);
        if !replayed {
            if let Some(ctx) = ctx {
                self.places_now(list, ctx, compute, stage.promoted_slots());
            }
            let Some(resolved) = self.resolve_promoted(list, stage, compute, ctx, keys, &mut pending) else {
                return false;
            };
            shifts = resolved;
        }
        if !self.bind_promoted_samplers(list, stage, compute) {
            return false;
        }
        if let Some(pending) = &pending {
            let refreshed = list.refresh_key();
            let now = PromotedStageEpoch {
                list_id: refreshed.0,
                refresh_epoch: refreshed.1,
                indirect_epoch: list.indirect_epoch(),
                stage_seq: crate::submission::descriptor::stage::seq(),
                stage_moved: crate::submission::descriptor::stage::moved(),
                published: crate::submission::descriptor::stage::published(),
                texture_writes: list.texture_writes(),
                objects_emptied: self.seen.objects_emptied,
                live_serial: if ctx.is_some() { self.live.serial() } else { 0 },
                heap_key: ctx.map_or(self.heaps[0], |c| c.heap_key),
            };
            self.promoted.stage_cache.finish(pending, shifts, stage_key, now);
        }
        self.promoted.shifts = shifts;
        true
    }

    fn bind_promoted_samplers(&mut self, list: &HostList, stage: &Stage, compute: bool) -> bool {
        for &(table_slot, first, count, param) in &stage.promoted_samplers {
            let Some(handle) = self.promoted_sampler_table_gpu(compute, table_slot, first, count) else {
                once!("draw: dropped, a stage binds a promoted sampler table without a bound sampler heap");
                return false;
            };
            unsafe { self.sent.set(list, compute, param, Arg::Table, handle) };
        }
        true
    }

    fn resolve_promoted(
        &mut self,
        list: &HostList,
        stage: &Stage,
        compute: bool,
        ctx: Option<ViewCtx>,
        keys: Keys,
        pending: &mut Option<PendingStage>,
    ) -> Option<u32> {
        let mut shifts = 0u32;
        for &(srv_idx, table_slot, entry, max_bytes, param) in &stage.promoted_srvs {
            let mut steady = true;
            let (gpu, bias) = self.promoted_srv_gpu(list, compute, table_slot, entry, max_bytes, &mut steady)?;
            shifts |= shift_bits(srv_idx, bias);
            keep(pending, (gpu, param, Arg::Srv), steady);
            self.set_read(list, compute, stage, (param, Arg::Srv, gpu));
        }
        if let Some(ctx) = ctx {
            self.resolve_promoted_views(list, stage, compute, ctx, keys, pending, &mut shifts)?;
        }
        for (k, &(table_slot, entry, param)) in stage.promoted_cbvs.iter().enumerate() {
            let mut steady = true;
            let read_end = stage.promoted_cbv_ends.get(k).copied().unwrap_or(0);
            let Some(gpu) = self.promoted_cbv_gpu(list, compute, (table_slot, entry, read_end), &mut steady) else {
                once!("draw: dropped, a promoted constant view found no zero buffer to read");
                return None;
            };
            keep(pending, (gpu, param, Arg::Cbv), steady);
            self.set_read(list, compute, stage, (param, Arg::Cbv, gpu));
        }
        Some(shifts)
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_promoted_views(
        &mut self,
        list: &HostList,
        stage: &Stage,
        compute: bool,
        ctx: ViewCtx,
        keys: Keys,
        pending: &mut Option<PendingStage>,
        shifts: &mut u32,
    ) -> Option<()> {
        self.prepare_table_srv_cache(keys.refresh, keys.stage_seq, crate::submission::descriptor::stage::moved());
        for &(shift_idx, table_slot, entry, shape, param) in &stage.promoted_table_srvs {
            let mut steady = true;
            let Some((slot, bias)) = self.promoted_table_view_slot(
                list, ctx, compute, (table_slot, entry, shape), ResourceType::Srv, &mut steady,
            ) else {
                once!("draw: dropped, no free dynamic descriptor slot for a promoted table SRV");
                return None;
            };
            *shifts |= shift_bits(shift_idx, bias);
            let handle = ctx.host.gpu_handle(slot).ptr;
            keep(pending, (handle, param, Arg::Table), steady);
            self.set_read(list, compute, stage, (param, Arg::Table, handle));
        }
        if let Some(bundle) = &stage.promoted_bundle {
            let mut steady = true;
            let Some(first) =
                self.promoted_bundle_slot(list, ctx, compute, bundle, ResourceType::Srv, shifts, &mut steady)
            else {
                once!("draw: dropped, no free dynamic descriptor slots for a bundle of promoted table SRVs");
                return None;
            };
            let handle = ctx.host.gpu_handle(first).ptr;
            keep(pending, (handle, bundle.param, Arg::Table), steady);
            self.set_read(list, compute, stage, (bundle.param, Arg::Table, handle));
        }
        for &(shift_idx, table_slot, entry, shape, param) in &stage.promoted_table_uavs {
            let mut steady = false;
            let Some((slot, bias)) = self.promoted_table_view_slot(
                list, ctx, compute, (table_slot, entry, shape), ResourceType::Uav, &mut steady,
            ) else {
                once!("draw: dropped, no free dynamic descriptor slot for a promoted table UAV");
                return None;
            };
            *shifts |= shift_bits(shift_idx, bias);
            unsafe { self.sent.set(list, compute, param, Arg::Table, ctx.host.gpu_handle(slot).ptr) };
        }
        if let Some(bundle) = &stage.promoted_uav_bundle {
            let mut steady = false;
            let Some(first) =
                self.promoted_bundle_slot(list, ctx, compute, bundle, ResourceType::Uav, shifts, &mut steady)
            else {
                once!("draw: dropped, no free dynamic descriptor slots for a bundle of promoted table UAVs");
                return None;
            };
            unsafe { self.sent.set(list, compute, bundle.param, Arg::Table, ctx.host.gpu_handle(first).ptr) };
        }
        Some(())
    }

    #[inline]
    fn set_read(&mut self, list: &HostList, compute: bool, stage: &Stage, (param, kind, value): (u32, Arg, u64)) {
        if reads_fixed_data(kind, stage.reads_volatile) {
            self.sent.fixed_under(compute, param, self.promoted.static_number);
        }
        unsafe { self.sent.set(list, compute, param, kind, value) };
    }

    fn view_ctx(&mut self, list: &HostList) -> Option<ViewCtx> {
        let h = self.heaps[0];
        if h == 0 {
            return None;
        }
        let heap: &'static crate::submission::descriptor::Heap = crate::submission::descriptor::heap(h as This);
        let host = heap.host()?;
        let staged_here = crate::submission::descriptor::stage::region_in(&host.heap).is_some();
        let live = self.live.begin();
        self.seen.begin(list, live);
        Some(ViewCtx { heap, host, heap_key: std::ptr::from_ref(heap) as usize, staged_here })
    }

    fn prepare_buffer_caches(&mut self, Keys { refresh, indirect_epoch, buffer_seq, .. }: Keys) {
        self.prepare_srv_cache(refresh, indirect_epoch, buffer_seq);
        self.prepare_cbv_cache(refresh, indirect_epoch, buffer_seq);
    }

    fn prepare_srv_cache(&mut self, refresh: (u64, u64), indirect_epoch: u64, seq: u64) {
        let p = &mut self.promoted;
        let key = (refresh.0, refresh.1, seq);
        if p.srv_cache_key != key {
            p.srv_cache_key = key;
            p.srv_gpu_cache.clear();
            p.fed_srv_pad_cache.clear();
        }
        let pad_key = (key.0, key.1, indirect_epoch, key.2);
        if p.srv_pad_gpu_key != pad_key {
            p.srv_pad_gpu_key = pad_key;
            p.srv_pad_gpu_cache.clear();
            p.fed_pad_gpu_cache.clear();
        }
    }

    fn prepare_table_srv_cache(&mut self, refresh: (u64, u64), seq: u64, moved: u64) {
        let p = &mut self.promoted;
        let key = (refresh.0, refresh.1, seq, moved, self.live.serial());
        let missed = (crate::submission::descriptor::stage::published(), self.seen.objects_emptied);
        let changed = p.table_srv_cache_key != key;
        if changed || p.placeholder_epoch != missed {
            p.placeholder_slots.clear();
            p.placeholder_epoch = missed;
        }
        if changed {
            p.table_srv_cache_key = key;
            p.table_srv_slot_cache.clear();
            p.bundle_views.clear();
        }
    }

    fn prepare_cbv_cache(&mut self, refresh: (u64, u64), indirect_epoch: u64, seq: u64) {
        let p = &mut self.promoted;
        let key = (refresh.0, refresh.1, seq);
        let scope_changed = p.cbv_cache_key != key;
        if scope_changed || indirect_epoch != p.cbv_epoch {
            p.cbv_gpu_cache.clear();
            p.cbv_pad_gpu_cache.clear();
            p.const_raw_srv.clear();
        }
        p.cbv_cache_key = key;
        p.cbv_epoch = indirect_epoch;
    }
}

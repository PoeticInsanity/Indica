// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::submission::tablefill::Described;

use super::super::Root;
use super::super::roots::Arg;
use super::super::tables::SlotTable;

pub(super) const PROMOTED_STAGE_SETS: usize = 128;
pub(super) const PROMOTED_STAGE_WAYS: usize = 2;
pub(super) const PROMOTED_STAGE_MAX_TABLES: usize = 4;
pub(super) const PROMOTED_STAGE_MAX_ARGS: usize = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PromotedStageEpoch {
    pub(super) list_id: u64,
    pub(super) refresh_epoch: u64,
    pub(super) indirect_epoch: u64,
    pub(super) stage_seq: u64,
    pub(super) stage_moved: u64,
    pub(super) published: u64,
    pub(super) texture_writes: u64,
    pub(super) objects_emptied: u64,
    pub(super) live_serial: u64,
    pub(super) heap_key: usize,
}

impl PromotedStageEpoch {
    #[inline]
    fn same_but_indirect(&self, other: &Self) -> bool {
        self.list_id == other.list_id
            && self.refresh_epoch == other.refresh_epoch
            && self.stage_seq == other.stage_seq
            && self.stage_moved == other.stage_moved
            && self.published == other.published
            && self.texture_writes == other.texture_writes
            && self.objects_emptied == other.objects_emptied
            && self.live_serial == other.live_serial
            && self.heap_key == other.heap_key
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PromotedTableSnapshot {
    slot: u8,
    persistent: bool,
    persistent_idx: u32,
    table_addr: u64,
    version: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PromotedStageArg {
    pub(super) value: u64,
    pub(super) param: u32,
    pub(super) kind: Arg,
}

impl Default for PromotedStageArg {
    fn default() -> Self {
        Self { value: 0, param: 0, kind: Arg::Srv }
    }
}

#[derive(Clone, Copy)]
pub(super) struct PendingStage {
    epoch: PromotedStageEpoch,
    tables: [PromotedTableSnapshot; PROMOTED_STAGE_MAX_TABLES],
    table_count: u8,
    args: [PromotedStageArg; PROMOTED_STAGE_MAX_ARGS],
    total_len: u8,
    all_steady: bool,
    tracks_indirect_epoch: bool,
}

impl PendingStage {
    pub(super) fn new(
        epoch: PromotedStageEpoch,
        tables: [PromotedTableSnapshot; PROMOTED_STAGE_MAX_TABLES],
        table_count: u8,
    ) -> Self {
        Self {
            epoch,
            tables,
            table_count,
            args: [PromotedStageArg::default(); PROMOTED_STAGE_MAX_ARGS],
            total_len: 0,
            all_steady: true,
            tracks_indirect_epoch: false,
        }
    }

    #[inline]
    pub(super) fn push(&mut self, arg: PromotedStageArg, steady: bool) {
        self.all_steady &= steady;
        let Some(at) = self.args.get_mut(usize::from(self.total_len)) else {
            self.all_steady = false;
            return;
        };
        *at = arg;
        self.total_len += 1;
        self.tracks_indirect_epoch |= matches!(arg.kind, Arg::Cbv | Arg::Srv);
    }
}

#[derive(Clone, Default)]
pub(super) struct PromotedStageEntry {
    generation: u32,
    pub(super) promoted_srv_shifts: u32,
    stage_ptr: usize,
    pso_raw: usize,
    indirect_epoch: u64,
    tracks_indirect_epoch: bool,
    compute: bool,
    table_count: u8,
    total_len: u8,
    tables: [PromotedTableSnapshot; PROMOTED_STAGE_MAX_TABLES],
    args: [PromotedStageArg; PROMOTED_STAGE_MAX_ARGS],
}

impl PromotedStageEntry {
    pub(super) fn args(&self) -> &[PromotedStageArg] {
        &self.args[..usize::from(self.total_len)]
    }

    #[inline]
    fn matches_tables(&self, roots: &[Root], table_slots: &[SlotTable], transient_fill_gen: u64) -> bool {
        self.tables[..usize::from(self.table_count)]
            .iter()
            .all(|snap| snapshot_table_slot(roots, table_slots, snap.slot, transient_fill_gen) == Some(*snap))
    }
}

#[derive(Clone, Default)]
struct PromotedStageSet {
    ways: [PromotedStageEntry; PROMOTED_STAGE_WAYS],
    mru: u8,
}

#[derive(Default)]
pub(super) struct PromotedStageCache {
    pub(super) transient_fill_gen: u64,
    epoch: PromotedStageEpoch,
    generation: u32,
    sets: Option<Box<[PromotedStageSet]>>,
}

#[inline]
pub(super) fn promoted_stage_set(stage_ptr: usize) -> usize {
    const _: () = assert!(PROMOTED_STAGE_SETS.is_power_of_two());
    ((stage_ptr as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - PROMOTED_STAGE_SETS.trailing_zeros())) as usize
}

#[inline]
pub(super) fn snapshot_table_slot(
    roots: &[Root],
    table_slots: &[SlotTable],
    slot: u8,
    transient_fill_gen: u64,
) -> Option<PromotedTableSnapshot> {
    let idx = usize::from(slot);
    let &Root::Table(table_addr) = roots.get(idx)? else {
        return None;
    };
    let st = table_slots.get(idx)?;
    if st.table != table_addr {
        return None;
    }
    match st.described {
        Described::Transient(_) => Some(PromotedTableSnapshot {
            slot,
            persistent: false,
            persistent_idx: 0,
            table_addr,
            version: transient_fill_gen,
        }),
        Described::Persistent(i) => Some(PromotedTableSnapshot {
            slot,
            persistent: true,
            persistent_idx: i,
            table_addr,
            version: crate::submission::tablefill::writes(i),
        }),
        Described::None => None,
    }
}

pub(super) fn snapshot_promoted_slots(
    slots: &[u8],
    roots: &[Root],
    table_slots: &[SlotTable],
    transient_fill_gen: u64,
) -> Option<([PromotedTableSnapshot; PROMOTED_STAGE_MAX_TABLES], u8)> {
    if slots.len() > PROMOTED_STAGE_MAX_TABLES {
        return None;
    }
    let mut tables = [PromotedTableSnapshot::default(); PROMOTED_STAGE_MAX_TABLES];
    for (i, &slot) in slots.iter().enumerate() {
        tables[i] = snapshot_table_slot(roots, table_slots, slot, transient_fill_gen)?;
    }
    Some((tables, slots.len() as u8))
}

fn persistent_tables_unchanged(tables: &[PromotedTableSnapshot]) -> bool {
    tables
        .iter()
        .all(|snap| !snap.persistent || crate::submission::tablefill::writes(snap.persistent_idx) == snap.version)
}

impl PromotedStageCache {
    #[inline]
    pub(super) fn begin_stage(&mut self, mut epoch: PromotedStageEpoch) -> PromotedStageEpoch {
        epoch.stage_moved = crate::submission::descriptor::stage::moved();
        epoch.published = crate::submission::descriptor::stage::published();
        self.sync_epoch(epoch);
        epoch
    }

    #[inline]
    pub(super) fn sync_epoch(&mut self, epoch: PromotedStageEpoch) {
        let same = if super::indirect_epoch_split() { self.epoch.same_but_indirect(&epoch) } else { self.epoch == epoch };
        self.epoch = epoch;
        if !same || self.generation == 0 {
            self.bump_generation();
        }
    }

    #[inline]
    pub(super) fn invalidate(&mut self) {
        self.epoch = PromotedStageEpoch::default();
        self.bump_generation();
    }

    pub(super) fn transient_filled(&mut self) {
        self.transient_fill_gen = self.transient_fill_gen.wrapping_add(1);
        if self.transient_fill_gen == 0 {
            self.bump_generation();
        }
    }

    #[inline]
    fn bump_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.generation = 1;
            if let Some(sets) = self.sets.as_mut() {
                for set in sets.iter_mut() {
                    for way in &mut set.ways {
                        way.generation = 0;
                    }
                }
            }
        }
    }

    #[inline]
    pub(super) fn lookup(
        &mut self,
        stage_ptr: usize,
        pso_raw: usize,
        compute: bool,
        roots: &[Root],
        table_slots: &[SlotTable],
    ) -> Option<(usize, usize)> {
        let sets = self.sets.as_mut()?;
        let set_idx = promoted_stage_set(stage_ptr);
        let set = &mut sets[set_idx];
        let generation = self.generation;
        let indirect_epoch = self.epoch.indirect_epoch;
        for (way_idx, entry) in set.ways.iter().enumerate() {
            if entry.generation == generation
                && entry.stage_ptr == stage_ptr
                && entry.pso_raw == pso_raw
                && entry.compute == compute
                && (!entry.tracks_indirect_epoch || entry.indirect_epoch == indirect_epoch)
                && entry.matches_tables(roots, table_slots, self.transient_fill_gen)
            {
                set.mru = way_idx as u8;
                return Some((set_idx, way_idx));
            }
        }
        None
    }

    #[inline]
    pub(super) fn entry(&self, set_idx: usize, way_idx: usize) -> &PromotedStageEntry {
        &self.sets.as_ref().expect("a look-up hit has sets")[set_idx].ways[way_idx]
    }

    pub(super) fn finish(
        &mut self,
        pending: &PendingStage,
        promoted_srv_shifts: u32,
        (stage_ptr, pso_raw, compute): (usize, usize, bool),
        texture_writes_now: u64,
        stage_moved_now: u64,
    ) -> bool {
        let tables = &pending.tables[..usize::from(pending.table_count)];
        if !pending.all_steady
            || texture_writes_now != pending.epoch.texture_writes
            || stage_moved_now != pending.epoch.stage_moved
            || !persistent_tables_unchanged(tables)
        {
            return false;
        }
        self.sync_epoch(pending.epoch);
        let sets = self
            .sets
            .get_or_insert_with(|| vec![PromotedStageSet::default(); PROMOTED_STAGE_SETS].into_boxed_slice());
        let set = &mut sets[promoted_stage_set(stage_ptr)];
        let generation = self.generation;
        let matching = set.ways.iter().position(|entry| {
            entry.generation == generation
                && entry.stage_ptr == stage_ptr
                && entry.pso_raw == pso_raw
                && entry.compute == compute
                && entry.table_count == pending.table_count
                && entry.tables[..tables.len()] == *tables
        });
        let way_idx = matching
            .or_else(|| set.ways.iter().position(|entry| entry.generation != generation))
            .unwrap_or_else(|| usize::from(set.mru ^ 1));
        let dst = &mut set.ways[way_idx];
        dst.generation = generation;
        dst.promoted_srv_shifts = promoted_srv_shifts;
        dst.stage_ptr = stage_ptr;
        dst.pso_raw = pso_raw;
        dst.indirect_epoch = pending.epoch.indirect_epoch;
        dst.tracks_indirect_epoch = pending.tracks_indirect_epoch;
        dst.compute = compute;
        dst.table_count = pending.table_count;
        dst.total_len = pending.total_len;
        dst.tables[..tables.len()].copy_from_slice(tables);
        let total = usize::from(pending.total_len);
        dst.args[..total].copy_from_slice(&pending.args[..total]);
        set.mru = way_idx as u8;
        true
    }

    #[cfg(test)]
    pub(super) fn has_sets(&self) -> bool {
        self.sets.is_some()
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{Ordering::Acquire, fence};

use coroq_shader::ResourceType;

use crate::diag::turns::Turns;
use crate::host::{HostList, Reuse};
use crate::pipeline::host::BundlePlan;
use crate::submission::descriptor::host::promoted::{Place, RAW_BUFFER};
use crate::submission::descriptor::{read_record, stage};
use crate::submission::tablefill::{self, N};

use super::super::readable::{Readiness, still_ready};
use super::super::{Root, State};
use super::from_staged::Entry;
use super::stage_cache::{PromotedTableSnapshot, snapshot_table_slot};
use super::views::Asked;
use super::{Promoted, ViewCtx};

#[cfg(test)]
mod tests;

const SLOTS: usize = 4;
const ENTRIES: u32 = 256;
const ROOM: usize = 32;
const BUNDLE_MOST: usize = 64;
const NOTHING_THERE: u32 = u32::MAX;
const REFUSED: usize = 32;
const SWITCH: &str = "COROQ_VIEWS_BY_PLACE";

#[cfg(test)]
thread_local! {
    pub(super) static OF_THIS_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn enabled() -> bool {
    #[cfg(test)]
    if let Some(on) = OF_THIS_TEST.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let on = *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "promoted table views: what a list showed last at the same place of its table is {} ({SWITCH}{})",
            if on {
                "shown again as it was found, a bundle of the same views where it stands"
            } else {
                "looked for again"
            },
            if on { "" } else { "=1: shown again as it was found" }
        );
        on
    });
    on && TURNS.on()
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

pub(super) type Spec = (u8, u32, u8);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Scope {
    list: (u64, usize, u64),
    refresh: u64,
    changes: [u64; 3],
}

#[derive(Clone, Copy)]
pub(super) struct Shown {
    pub(super) place: Place,
    pub(super) slot: u32,
    pub(super) bias: u32,
}

#[derive(Clone, Copy)]
#[repr(align(64))]
struct Known {
    place: Place,
    steady: Readiness,
    asked: u64,
    slot: u32,
    turn: u32,
    seen: u32,
    bias: u8,
    shape: u8,
}

const _: () = assert!(size_of::<Known>() == 64);

impl Known {
    const NOTHING: Known =
        Known { place: Place::WRITTEN, steady: Readiness::Any, asked: 0, slot: 0, turn: 0, seen: 0, bias: 0, shape: 0 };

    #[inline]
    fn stands(&mut self, now: Asked, still_ready: impl FnOnce(usize) -> bool) -> bool {
        match self.steady {
            Readiness::Texture(_) if self.asked == now.textures => true,
            Readiness::Texture(texture) => {
                let ready = still_ready(texture);
                if ready {
                    self.asked = now.textures;
                }
                ready
            }
            Readiness::Object => self.asked == now.objects,
            Readiness::Read | Readiness::Any | Readiness::Held { .. } => true,
        }
    }
}

#[derive(Default)]
struct Table {
    of: Option<PromotedTableSnapshot>,
    seen: u32,
    within: u32,
    at: u64,
    known: Vec<Known>,
    records: Vec<[u32; 8]>,
}

impl Table {
    #[inline]
    fn record(&self, entry: u32) -> Option<[u32; 8]> {
        (entry < self.within).then(|| read_record::<8>(self.at + u64::from(entry) * 32))
    }
}

#[derive(Clone, Copy, Default)]
struct Made {
    key: u64,
    turn: u32,
    first: u32,
    from: u32,
    count: u32,
}

const MADE_BITS: u32 = 7;

#[derive(Default)]
struct Bundles {
    turn: u32,
    made: Vec<Made>,
    slots: Vec<u32>,
}

impl Bundles {
    fn clear(&mut self) {
        self.slots.reuse();
        self.turn = self.turn.wrapping_add(1);
        if self.turn == 0 {
            self.made.clear();
            self.turn = 1;
        }
    }

    #[inline]
    fn key(slots: &[u32]) -> u64 {
        const BY: u64 = 0x9E37_79B9_7F4A_7C15;
        let (pairs, rest) = slots.as_chunks::<2>();
        let last = rest.first().map_or(0, |&slot| u64::from(slot) | 1 << 32);
        let key = pairs.iter().fold(slots.len() as u64, |key, &[a, b]| {
            (key.rotate_left(29) ^ (u64::from(a) | u64::from(b) << 32)).wrapping_mul(BY)
        });
        let key = (key.rotate_left(29) ^ last).wrapping_mul(BY);
        key ^ key >> 32
    }

    fn at(key: u64) -> usize {
        (key.wrapping_mul(0xFF51_AFD7_ED55_8CCD) >> (64 - MADE_BITS)) as usize
    }

    #[inline]
    fn find(&self, key: u64, slots: &[u32]) -> Option<u32> {
        let made = self.made.get(Self::at(key))?;
        let same = made.turn == self.turn && made.key == key && made.count as usize == slots.len();
        (same && self.slots[made.from as usize..][..slots.len()] == *slots).then_some(made.first)
    }

    fn keep(&mut self, key: u64, slots: &[u32], first: u32) {
        if self.made.is_empty() {
            self.made.resize(1 << MADE_BITS, Made::default());
        }
        let from = self.slots.len() as u32;
        self.slots.extend_from_slice(slots);
        self.made[Self::at(key)] = Made { key, turn: self.turn, first, from, count: slots.len() as u32 };
    }
}

#[derive(Default)]
pub(super) struct ByPlace {
    scope: Option<Scope>,
    on: bool,
    turn: u32,
    numbers: u32,
    side: usize,
    prepared: u8,
    tables: [[Table; SLOTS]; 2],
    bundles: Bundles,
    refused: [(u64, u32); REFUSED],
}

impl ByPlace {
    pub(super) fn clear(&mut self) {
        self.scope = None;
        self.prepared = 0;
    }

    fn begin(&mut self, scope: Scope) {
        if self.scope == Some(scope) {
            return;
        }
        if self.scope.is_none_or(|was| was.list != scope.list) {
            self.on = enabled();
            self.bundles.clear();
        }
        self.scope = Some(scope);
        self.numbers = 0;
        self.tables.iter_mut().flatten().for_each(|table| table.of = None);
        self.turn = self.turn.wrapping_add(1);
        if self.turn == 0 {
            self.tables.iter_mut().flatten().for_each(|table| table.known.fill(Known::NOTHING));
            self.refused = Default::default();
            self.turn = 1;
        }
    }

    #[inline]
    fn prepare(&mut self, slot: u8, of: Option<PromotedTableSnapshot>, place: impl FnOnce() -> (u64, u32)) {
        self.prepared |= 1 << slot;
        let table = &mut self.tables[self.side][usize::from(slot)];
        if of.is_none() || table.of != of {
            self.numbers += 1;
            (table.of, table.seen) = (of, self.numbers);
            (table.at, table.within) = place();
        }
    }

    #[inline]
    fn table(&mut self, slot: u8) -> Option<&mut Table> {
        let prepared = usize::from(slot) < SLOTS && self.prepared & 1 << slot != 0;
        prepared.then(|| &mut self.tables[self.side][usize::from(slot)])
    }

    #[inline]
    fn shown(
        &mut self,
        (slot, entry, shape): Spec,
        now: Asked,
        still_ready: impl FnOnce(usize) -> bool,
    ) -> Option<Shown> {
        let turn = self.turn;
        let table = self.table(slot)?;
        let at = entry as usize;
        let known = table.known.get(at).filter(|known| known.turn == turn && known.shape == shape & 0x7F)?;
        if known.seen != table.seen && table.record(entry)? != table.records[at] {
            return None;
        }
        let seen = table.seen;
        let known = &mut table.known[at];
        known.seen = seen;
        known.stands(now, still_ready).then(|| Shown { place: known.place, slot: known.slot, bias: known.bias.into() })
    }

    pub(super) fn learn(
        &mut self,
        (slot, entry, shape): Spec,
        record: [u32; 8],
        Shown { place, slot: shown, bias }: Shown,
        steady: Readiness,
        now: Asked,
    ) {
        let turn = self.turn;
        let Some(table) = self.table(slot).filter(|_| entry < ENTRIES) else { return };
        let at = entry as usize;
        if at >= table.known.len() {
            let room = (at + 1).next_multiple_of(ROOM);
            table.known.resize(room, Known::NOTHING);
            table.records.resize(room, [0; 8]);
        }
        table.records[at] = record;
        table.known[at] = Known {
            place,
            steady,
            asked: if matches!(steady, Readiness::Object) { now.objects } else { now.textures },
            slot: shown,
            turn,
            seen: table.seen,
            bias: bias as u8,
            shape: shape & 0x7F,
        };
    }

    fn refuses(&self, plan: u64) -> bool {
        self.refused[plan as usize % REFUSED] == (plan, self.turn)
    }

    fn refuse(&mut self, plan: u64) {
        self.refused[plan as usize % REFUSED] = (plan, self.turn);
    }
}

impl State {
    pub(super) fn places_now(&mut self, list: &HostList, ctx: ViewCtx, compute: bool, slots: Option<&[u8]>) {
        let State { promoted, live, table_slots, compute: of_compute, graphics, .. } = self;
        let Promoted { by_place, stage_cache, .. } = promoted;
        by_place.prepared = 0;
        let Some(slots) = slots.filter(|_| ctx.staged_here) else { return };
        let (list_id, refresh) = list.refresh_key();
        by_place.begin(Scope {
            list: (list_id, ctx.heap_key, live.serial()),
            refresh,
            changes: [stage::seq(), stage::moved(), stage::published()],
        });
        if !by_place.on {
            return;
        }
        by_place.side = usize::from(compute);
        let roots = if compute { of_compute } else { graphics };
        let table_slots = &table_slots[usize::from(compute)];
        for &slot in slots.iter().filter(|&&slot| usize::from(slot) < SLOTS) {
            let of = snapshot_table_slot(roots, table_slots, slot, stage_cache.transient_fill_gen);
            by_place.prepare(slot, of, || match roots.get(usize::from(slot)) {
                Some(&Root::Table(at)) if ctx.heap.index(at).is_some() => {
                    (at, u32::try_from((ctx.heap.end() - at) / 32).unwrap_or(u32::MAX))
                }
                _ => (0, 0),
            });
        }
        fence(Acquire);
    }

    #[inline]
    pub(super) fn single_by_place(&mut self, list: &HostList, spec: Spec) -> Option<(u32, u32)> {
        let now = self.asked_now(list);
        let shown = self.promoted.by_place.shown(spec, now, |texture| still_ready(list, texture))?;
        tablefill::add(N::ByPlace, 1);
        Some((shown.slot, shown.bias))
    }

    fn found_for_place(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        spec @ (slot, entry, shape): Spec,
        now: Asked,
        steady: &mut bool,
    ) -> Option<Shown> {
        let record = self.promoted.by_place.table(slot)?.record(entry)?;
        let found = self.bundle_entry(list, ctx, &record, (shape, ResourceType::Srv), NOTHING_THERE)?;
        let Entry { place: Some(place), index, bias, steady: ready } = found else { return None };
        let shown = Shown { place, slot: index, bias };
        match ready {
            Some(ready) => self.promoted.by_place.learn(spec, record, shown, ready, now),
            None => *steady = false,
        }
        Some(shown)
    }

    pub(super) fn bundle_by_place(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        bundle: &BundlePlan,
        steady_out: &mut bool,
    ) -> Option<u32> {
        if self.promoted.by_place.prepared == 0 || self.promoted.by_place.refuses(bundle.id) {
            return None;
        }
        let shown = self.bundle_of_places(list, ctx, bundle, steady_out);
        if shown.is_none() {
            self.promoted.by_place.refuse(bundle.id);
        }
        shown
    }

    fn bundle_of_places(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        bundle: &BundlePlan,
        steady_out: &mut bool,
    ) -> Option<u32> {
        let null = stage::null_source(false)?;
        let count = usize::from(bundle.count);
        let mut slots = [NOTHING_THERE; BUNDLE_MOST];
        let slots = slots.get_mut(..count)?;
        let now = self.asked_now(list);
        let (mut steady, mut looked) = (true, 0);
        self.promoted.run.begin(count, Place::copy(null, 0, 0));
        for &(at, _, slot, entry, shape) in &bundle.entries {
            let at = usize::from(at);
            if at >= count || shape & 0x3F == RAW_BUFFER {
                return None;
            }
            let spec = (slot, entry, shape);
            let shown = match self.promoted.by_place.shown(spec, now, |texture| still_ready(list, texture)) {
                Some(shown) => shown,
                None => {
                    looked += 1;
                    self.found_for_place(list, ctx, spec, now, &mut steady)?
                }
            };
            slots[at] = shown.slot;
            self.promoted.run.set(at, Some(shown.place));
        }
        let entries = bundle.entries.len() as u64;
        tablefill::add(N::ByPlace, entries - looked);
        *steady_out &= steady;
        let key = Bundles::key(slots);
        if let Some(first) = self.promoted.by_place.bundles.find(key, slots) {
            tablefill::add(N::BundlesAlike, 1);
            return Some(first);
        }
        let first = self.bundle_run(ctx, bundle.count.into())?;
        ctx.host.copy_run(first, &mut self.promoted.run);
        self.promoted.by_place.bundles.keep(key, slots, first);
        tablefill::add(N::Bundles, 1);
        tablefill::add(N::BundleStaged, entries);
        Some(first)
    }
}

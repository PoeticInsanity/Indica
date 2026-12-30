// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::super::by_place::OF_THIS_TEST;
use super::super::stage_cache::{PendingStage, PromotedStageArg, PromotedStageEpoch, snapshot_promoted_slots};
use super::*;
use crate::device::object::This;
use crate::diag::card_time::costs::errors;
use crate::host::HostList;
use crate::pipeline::host::BundlePlan;
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::by_register;
use crate::submission::descriptor::host::promoted::view_shape;
use crate::submission::draw::readable::STREAMED_ASKED_AGAIN;
use crate::submission::draw::roots::Arg;
use crate::submission::draw::title_for_test::*;
use crate::submission::draw::{CAST_USE, CastUse, STORES, tables};
use crate::submission::tablefill::{N, counted_for_test, filled};

const COUNTED: [N; 7] =
    [N::BundleStaged, N::BundleRaw, N::BundleMade, N::Singles, N::SingleStaged, N::ByPlace, N::BundlesAlike];

#[derive(Clone, Copy, PartialEq, Eq)]
struct Way {
    from_staged: bool,
    asks_again: bool,
    in_a_room: bool,
    noted: bool,
    by_place: bool,
}

const OLD: Way = Way { from_staged: false, asks_again: true, in_a_room: false, noted: true, by_place: false };
const STAGED: Way = Way { from_staged: true, ..OLD };
const NEW: Way = Way { asks_again: false, ..STAGED };
const READY: Way = Way { asks_again: false, ..OLD };
const ROOM: Way = Way { in_a_room: true, ..NEW };
const UNNOTED: Way = Way { noted: false, ..NEW };
const ALL: Way = Way { in_a_room: true, ..UNNOTED };
const PLACED: Way = Way { by_place: true, ..NEW };
const PLACED_UNNOTED: Way = Way { by_place: true, ..UNNOTED };
const PLACED_ALL: Way = Way { by_place: true, ..ALL };

struct Side {
    state: State,
    list: HostList,
    way: Way,
    given: Vec<(usize, ledger::Written)>,
    replayed: bool,
}

type SlotShown = (ledger::Written, u32, u64);

#[derive(Debug, PartialEq)]
struct Shown {
    slots: Vec<Option<SlotShown>>,
    shifts: u32,
    steady: bool,
}

fn through_a_register((written, ..): SlotShown) -> SlotShown {
    (written, 0, 0)
}

impl Shown {
    fn through_registers(self) -> Self {
        Shown { slots: self.slots.into_iter().map(|slot| slot.map(through_a_register)).collect(), ..self }
    }
}

impl Side {
    fn new(title: &Title, way: Way) -> Self {
        let mut state = if way.in_a_room { rooms::opened() } else { State::default() };
        state.set_heaps(&[title.heap as This]);
        Side { state, list: a_list(), way, given: Vec::new(), replayed: false }
    }

    fn of(title: &Title, way: Way) -> Self {
        let mut side = Side::new(title, way);
        (0..2).for_each(|table| side.state.set_table(false, table, title.at(0)));
        side
    }

    fn begin(&mut self) -> ViewCtx {
        stage::TWIN_TEST_OFF.set(!self.way.from_staged);
        STREAMED_ASKED_AGAIN.set(self.way.asks_again);
        by_register::NOTED.set(self.way.noted);
        OF_THIS_TEST.set(Some(self.way.by_place));
        CAST_USE.with_borrow_mut(CastUse::clear);
        let Side { state, list, .. } = self;
        state.promoted.begin_list(list.id());
        state.seen.refreshes_now(list);
        state.seen.textures_now(list);
        state.seen.objects_now();
        let ctx = state.view_ctx(list).expect("a view heap");
        assert!(ctx.staged_here);
        state.prepare_table_srv_cache(list.refresh_key(), stage::seq(), stage::moved());
        state.places_now(list, ctx, false, Some(&[0, 1]));
        ctx
    }

    fn epoch(&self, ctx: ViewCtx) -> PromotedStageEpoch {
        let (list_id, refresh_epoch) = self.list.refresh_key();
        PromotedStageEpoch {
            list_id,
            refresh_epoch,
            indirect_epoch: self.list.indirect_epoch(),
            stage_seq: stage::seq(),
            stage_moved: stage::moved(),
            published: stage::published(),
            texture_writes: self.list.texture_writes(),
            objects_emptied: self.state.seen.objects_emptied,
            live_serial: self.state.live.serial(),
            heap_key: ctx.heap_key,
        }
    }

    fn bind_stage(&mut self, plan: &BundlePlan) -> (ViewCtx, u32, u32, bool) {
        let ctx = self.begin();
        let epoch = self.epoch(ctx);
        let State { promoted, graphics, table_slots, .. } = &mut self.state;
        let epoch = promoted.stage_cache.begin_stage(epoch);
        let key = (plan.id as usize, 1, false);
        let kept = promoted.stage_cache.lookup(key.0, key.1, key.2, graphics, &table_slots[0]);
        self.replayed = kept.is_some();
        if let Some((set, way)) = kept {
            let entry = promoted.stage_cache.entry(set, way);
            return (ctx, entry.args()[0].value as u32, entry.promoted_srv_shifts, true);
        }
        let tables = snapshot_promoted_slots(&[0, 1], graphics, &table_slots[0], promoted.stage_cache.transient_fill_gen);
        let (ctx, first, shifts, steady) = self.bind_bundle(plan, ResourceType::Srv);
        if let Some((tables, count)) = tables {
            let mut pending = PendingStage::new(epoch, tables, count);
            pending.push(PromotedStageArg { value: first.into(), param: plan.param, kind: Arg::Table }, steady);
            let now = self.epoch(ctx);
            self.state.promoted.stage_cache.finish(&pending, shifts, key, now);
        }
        (ctx, first, shifts, steady)
    }

    fn bind_bundle(&mut self, plan: &BundlePlan, kind: ResourceType) -> (ViewCtx, u32, u32, bool) {
        let ctx = self.begin();
        let (mut shifts, mut steady) = (0, true);
        let first = self
            .state
            .promoted_bundle_slot(&self.list, ctx, false, plan.into(), kind, &mut shifts, &mut steady)
            .expect("a run of slots");
        (ctx, first, shifts, steady)
    }

    fn bind_alone(&mut self, spec: (u8, u32, u8), kind: ResourceType) -> (ViewCtx, u32, u32, bool) {
        let ctx = self.begin();
        let mut steady = true;
        let (slot, bias) =
            self.state.promoted_table_view_slot(&self.list, ctx, false, spec, kind, &mut steady).expect("a slot");
        (ctx, slot, bias, steady)
    }

    fn shown(&mut self, ctx: ViewCtx, slot: u32) -> SlotShown {
        assert!(self.state.names_its_own_for_test(ctx.host, slot), "a list names slot {slot}, which another list was given");
        let (at, shift, address) = ctx.host.slot_for_test(slot);
        let written = ledger::written(at).expect("a view written");
        self.given.push((at, written));
        (written, shift, address)
    }

    fn bundle(&mut self, plan: &BundlePlan, kind: ResourceType, own: &[bool]) -> Shown {
        let in_a_stage = kind == ResourceType::Srv && !self.way.asks_again;
        let (ctx, first, shifts, steady) = if in_a_stage { self.bind_stage(plan) } else { self.bind_bundle(plan, kind) };
        if !self.way.noted {
            UNNOTED_ONCE.with_borrow_mut(|slots| slots.extend(first..first + u32::from(plan.count)));
        }
        let slots = (0..u32::from(plan.count))
            .map(|k| {
                let shown = self.shown(ctx, first + k);
                (!own[k as usize]).then_some(shown)
            })
            .collect();
        Shown { slots, shifts, steady }
    }

    fn alone(&mut self, spec: (u8, u32, u8), kind: ResourceType, own: bool) -> Shown {
        let (ctx, slot, shifts, steady) = self.bind_alone(spec, kind);
        let shown = self.shown(ctx, slot);
        Shown { slots: vec![(!own).then_some(shown)], shifts, steady }
    }

    fn entry(&mut self, handle: u64, kind: ResourceType, read: bool) -> Option<(ViewCtx, tables::Entry)> {
        let ctx = self.begin();
        let entry =
            self.state.list_entry(&self.list, Some(0), ctx.host, ctx.heap_key, ctx.staged_here, handle, kind, read, None)?;
        Some((ctx, entry))
    }

    fn table_entry(&mut self, handle: u64, kind: ResourceType, read: bool) -> Option<(SlotShown, u32, Option<u32>)> {
        let (ctx, entry) = self.entry(handle, kind, read)?;
        let there = UNNOTED_ONCE.with_borrow(|slots| slots.contains(&entry.word));
        NUMBERED_THERE.set(NUMBERED_THERE.get() + u64::from(there));
        Some((self.shown(ctx, entry.word), entry.own as u32, (!entry.owed).then_some(entry.lasts as u32)))
    }

    fn all_given_stands(&self) -> bool {
        self.given.iter().all(|&(at, was)| ledger::written(at) == Some(was) && was.stands())
    }

    fn end(&mut self) {
        if self.way.in_a_room {
            let list = std::mem::replace(&mut self.list, a_list());
            return rooms::sent(std::mem::take(&mut self.state), list, std::mem::take(&mut self.given));
        }
        self.state.tables_done();
        self.state.clear();
        self.given.clear();
    }
}

fn a_list() -> HostList {
    crate::host::made().expect("a device").new_list().expect("a list")
}

fn make_copies(title: &Title) {
    let mut side = Side::new(title, OLD);
    loop {
        let before = stage::seq();
        for slot in 0..title.slots {
            side.entry(title.at(slot), shown_as(title.view(slot).as_ref()), false);
        }
        if stage::seq() == before {
            break;
        }
    }
    side.end();
    stage::changed(0, u64::MAX);
}

const SRV: ResourceType = ResourceType::Srv;
const KINDS: [ResourceType; 4] = [SRV, ResourceType::Uav, SRV, SRV];

type Views = Vec<(u8, u32, u8)>;

fn plan_of(dice: &mut Dice, views: &Views) -> Rc<BundlePlan> {
    let (from, count) = (4 * dice.below(4), dice.of(&[4, 9, 14]));
    let raw = dice.one_in(4);
    let shown = (0..count).filter(|_| !views.is_empty()).map(|k| (k as u8, views[(from + k) as usize % views.len()]));
    let shown = shown.filter(|(_, (.., shape))| raw || shape & 0x3F != RAW_BUFFER);
    let mut raws = 0..;
    let entries = shown.map(|(at, (table, entry, shape))| {
        let shift = if shape & 0x3F == RAW_BUFFER { raws.next().unwrap_or(0xFF) } else { 0xFF };
        (at, shift, table, entry, shape)
    });
    Rc::new(BundlePlan::new(0, count as u8, entries.collect()))
}

#[derive(Clone, Copy)]
struct Ways {
    sides: [Way; 2],
    fitting: bool,
}

thread_local! {
    static UNNOTED_ONCE: RefCell<HashSet<u32>> = RefCell::default();
    static NUMBERED_THERE: Cell<u64> = const { Cell::new(0) };
}

struct Pair {
    ways: Ways,
    sides: [Side; 2],
    tables: [u32; 2],
    plans: Vec<Rc<BundlePlan>>,
    counted: [[u64; COUNTED.len()]; 2],
    seen: Seen,
}

#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    carried: u64,
    streamed: u64,
    replayed: u64,
}

static NAMES_NOTHING: [u32; 8] = [0; 8];

impl Pair {
    fn new(title: &Title, dice: &mut Dice, ways: Ways) -> Self {
        let mut pair = Pair {
            ways,
            sides: ways.sides.map(|way| Side::new(title, way)),
            tables: [0; 2],
            plans: Vec::new(),
            counted: Default::default(),
            seen: Default::default(),
        };
        pair.set_tables(title, dice);
        pair.plans = KINDS.map(|kind| title.plan(dice, pair.tables, kind)).into();
        pair
    }

    fn set_tables(&mut self, title: &Title, dice: &mut Dice) {
        self.tables = [0; 2].map(|_: u32| dice.below(TABLES));
        self.fill(title);
    }

    fn fill(&mut self, title: &Title) {
        for side in &mut self.sides {
            for (k, &first) in self.tables.iter().enumerate() {
                filled(title.at(first), NAMES_NOTHING.as_ptr() as u64);
                side.state.set_table(false, k as u32, title.at(first));
            }
        }
    }

    fn both<T>(&mut self, dice: &mut Dice, mut ask: impl FnMut(&mut Side) -> T) -> [T; 2] {
        let first = dice.below(2) as usize;
        let mut one = |k: usize| {
            let before = COUNTED.map(counted_for_test);
            let shown = ask(&mut self.sides[k]);
            for ((sum, n), was) in self.counted[k].iter_mut().zip(COUNTED).zip(before) {
                *sum += counted_for_test(n) - was;
            }
            shown
        };
        let (a, b) = (one(first), one(1 - first));
        if first == 0 { [a, b] } else { [b, a] }
    }

    fn shows_all(&self, title: &Title, plan: &BundlePlan, kind: ResourceType) -> bool {
        plan.entries.iter().all(|&(_, _, table, entry, shape)| {
            let asks = Asks::of(shape, kind);
            let shown = title.view(self.tables[usize::from(table)] + entry).map_or(0, |view| view_shape(&view));
            !matches!(fit(asks.base, shown, asks.uav(), asks.raw), Fit::Other(_))
        })
    }

    fn bind_bundle(&mut self, title: &Title, dice: &mut Dice, what: &str) {
        let k = dice.below(KINDS.len() as u32) as usize;
        if self.ways.fitting {
            while !self.shows_all(title, &self.plans[k], KINDS[k]) {
                self.plans[k] = title.plan(dice, self.tables, KINDS[k]);
            }
        }
        let (kind, plan) = (KINDS[k], self.plans[k].clone());
        self.compare_bundle(title, dice, kind, &plan, what);
    }

    fn compare_bundle(&mut self, title: &Title, dice: &mut Dice, kind: ResourceType, plan: &BundlePlan, what: &str) {
        let mut own = vec![false; usize::from(plan.count)];
        for &(at, _, table, entry, shape) in &plan.entries {
            let slot = self.tables[usize::from(table)] + entry;
            own[usize::from(at)] = title.makes_its_own(slot, shape);
            self.seen.carried += u64::from(title.carries_a_slot(slot));
        }
        let [old, mut new] = self.both(dice, |side| side.bundle(plan, kind, &own)).map(|shown| self.compared(shown));
        let streams = plan.entries.iter().any(|e| is_streamed(title.view(self.tables[usize::from(e.2)] + e.3).as_ref()));
        new.steady &= old.steady || !streams || !self.asks_differ();
        self.seen.replayed += u64::from(streams && self.sides[1].replayed);
        if old == new {
            for &(at, _, table, entry, shape) in plan.entries.iter().filter(|_| kind == ResourceType::Srv) {
                let slot = self.tables[usize::from(table)] + entry;
                let fits = title.view(slot).is_some_and(|view| view_shape(&view) == shape & 0x3F);
                if let Some(now) = title.streamed_now(slot).filter(|_| fits) {
                    let now = if self.unnoted() { through_a_register(now) } else { now };
                    let shown = new.slots[usize::from(at)];
                    assert_eq!(shown, Some(now), "{what}: place {at} shows a texture that was replaced");
                    self.seen.streamed += 1;
                }
            }
            return;
        }
        for (k, (a, b)) in old.slots.iter().zip(&new.slots).enumerate().filter(|(_, (a, b))| a != b) {
            let entry = plan.entries.iter().find(|e| usize::from(e.0) == k);
            let view = entry.map(|e| title.view(self.tables[usize::from(e.2)] + e.3));
            eprintln!("place {k} {entry:?} of {view:?}:\n  {a:x?}\n  {b:x?}");
        }
        panic!("{what}: a bundle differs: shifts {:#x} {:#x}, steady {} {}", old.shifts, new.shifts, old.steady, new.steady);
    }

    fn bind_alone(&mut self, title: &Title, dice: &mut Dice, what: &str) {
        let kind = dice.of(&KINDS);
        let spec = self.a_view(title, dice, kind);
        self.compare_alone(title, dice, kind, spec, what);
    }

    fn a_view(&self, title: &Title, dice: &mut Dice, kind: ResourceType) -> (u8, u32, u8) {
        let table = dice.below(2) as u8;
        let first = self.tables[usize::from(table)];
        let entry = title.entry_for(dice, first, kind);
        (table, entry, title.asked_shape(dice, first + entry, kind))
    }

    fn compare_alone(
        &mut self,
        title: &Title,
        dice: &mut Dice,
        kind: ResourceType,
        (table, entry, shape): (u8, u32, u8),
        what: &str,
    ) {
        let first = self.tables[usize::from(table)];
        let own = title.makes_its_own(first + entry, shape);
        let [old, mut new] =
            self.both(dice, |side| side.alone((table, entry, shape), kind, own)).map(|shown| self.compared(shown));
        new.steady &= old.steady || !is_streamed(title.view(first + entry).as_ref()) || !self.asks_differ();
        assert_eq!(old, new, "{what}: a view alone differs: {:?} asked as {shape:#x}", title.view(first + entry));
    }

    fn build_entry(&mut self, title: &Title, dice: &mut Dice, what: &str) {
        let slot = dice.below(title.slots);
        let view = title.view(slot);
        if matches!(view, Some(View::Constant(..))) {
            return;
        }
        let kind = shown_as(view.as_ref());
        let (read, stores) = (!dice.one_in(4), !dice.one_in(4));
        STORES.set(stores);
        let [old, new] = self.both(dice, |side| side.table_entry(title.at(slot), kind, read));
        STORES.set(true);
        let said = format!("{what}: a table entry differs: {view:?} read {read} stores {stores} {old:?} {new:?}");
        match (old, new) {
            (Some((a, own_a, ready_a)), Some((b, own_b, ready_b))) => {
                assert!((a, own_a) == (b, own_b), "{said}");
                if read && is_streamed(view.as_ref()) && self.asks_differ() {
                    let counted_at_each_bind = cfg!(feature = "diagnostics") && ready_b.is_none();
                    let once = ready_b == Some(tables::Lasts::Counts as u32) || counted_at_each_bind;
                    assert!(ready_a.is_none() && once, "{said}");
                } else {
                    let left_for_a_stage = !read && (ready_a.is_none() || ready_b.is_none());
                    assert!(ready_a == ready_b || left_for_a_stage, "{said}");
                }
            }
            (a, b) => assert!(a.is_none() && b.is_none(), "{said}"),
        }
    }

    fn compare(&self, what: &str) {
        let [old, new] = [0, 1].map(|k| self.sides[k].list.asked_for_test());
        if self.ways.fitting || !self.asks_differ() {
            assert_eq!(old, new, "{what}: the two ways asked their lists for other work");
        } else {
            let textures = new.textures.keys().all(|at| old.textures.contains_key(at));
            let copies =
                new.refreshed.is_subset(&old.refreshed) && new.held.is_subset(&old.held) && new.open.is_subset(&old.open);
            assert!(textures && copies && new.written == old.written, "{what}: {new:?} asks for more than {old:?}");
        }
        for side in &self.sides {
            let from_staged = side.way.from_staged;
            assert!(side.all_given_stands(), "{what}: a view a live list names is gone, from staged {from_staged}");
        }
    }

    fn unnoted(&self) -> bool {
        self.ways.sides.iter().any(|way| !way.noted)
    }

    fn compared(&self, shown: Shown) -> Shown {
        if self.unnoted() { shown.through_registers() } else { shown }
    }

    fn asks_differ(&self) -> bool {
        self.ways.sides[0].asks_again != self.ways.sides[1].asks_again
    }

    fn end(&mut self, title: &Title, dice: &mut Dice, what: &str) {
        self.compare(what);
        self.sides.iter_mut().for_each(Side::end);
        let (counted, seen) = (self.counted, self.seen);
        *self = Pair { counted, seen, ..Pair::new(title, dice, self.ways) };
    }
}

fn sort_of(view: &View) -> &'static str {
    let a_buffer = |object: usize| crate::textures::resource::buffer_bytes(object as This).is_some();
    let handle = |desc: &[u32; 16]| crate::textures::mips::is_handle(u64::from(desc[10]) | u64::from(desc[11]) << 32);
    match view {
        View::Shader(0, _) | View::Unordered(0, ..) => "nothing",
        View::Shader(object, _) if a_buffer(*object) => "a buffer object",
        View::Shader(..) => "a texture object",
        View::Unordered(object, ..) if a_buffer(*object) => "a buffer object written to",
        View::Unordered(..) => "a texture object written to",
        View::Placed(_, resource, _) if resource[0] == 1 => "a placed buffer",
        View::Placed(_, _, desc) if handle(desc) => "a streamed texture",
        View::Placed(..) => "a placed texture",
        View::Constant(..) => "constants",
        View::Sampler(..) | View::ConsoleSampler(..) => "a sampler",
    }
}

fn ways_by_sort(title: &Title, objects: &mut Objects) -> BTreeMap<&'static str, [u64; 4]> {
    let mut ways = BTreeMap::<_, [u64; 4]>::new();
    for _ in 0..24 {
        title.replace_object(objects);
        (0..title.slots).for_each(|slot| title.describe(objects, title.at(slot)));
        make_copies(title);
        title.describe_placed_again();
        let mut side = Side::new(title, NEW);
        side.state.set_table(false, 0, title.at(0));
        for slot in 0..title.slots {
            let Some(view) = title.view(slot) else { continue };
            let plan = BundlePlan::new(0, 1, vec![(0, 0xFF, 0, slot, view_shape(&view))]);
            let before = COUNTED.map(counted_for_test);
            side.bind_bundle(&plan, shown_as(Some(&view)));
            let sums = ways.entry(sort_of(&view)).or_default();
            sums[0] += 1;
            (0..3).for_each(|k| sums[k + 1] += counted_for_test(COUNTED[k]) - before[k]);
        }
        side.end();
    }
    ways
}

fn any_step(title: &Title, objects: &mut Objects, pairs: &mut [Pair], dice: &mut Dice, what: &str) {
    let pair = &mut pairs[dice.below(pairs.len() as u32) as usize];
    match dice.below(100) {
        0..=54 => pair.bind_bundle(title, dice, what),
        55..=66 => pair.bind_alone(title, dice, what),
        67..=74 => pair.build_entry(title, dice, what),
        75..=77 => {
            title.describe_some(objects);
            make_copies(title);
            title.describe_placed_again();
            pairs.iter_mut().for_each(|pair| pair.fill(title));
        }
        78 => {
            title.replace_object(objects);
            make_copies(title);
        }
        98 => title.stream_some(objects),
        79..=81 => title.tell_a_change(objects),
        82..=84 => {
            pair.set_tables(title, dice);
            if dice.one_in(2) {
                pair.plans = KINDS.map(|kind| title.plan(dice, pair.tables, kind)).into();
            }
        }
        85..=87 => pair.sides.iter().for_each(|side| side.list.defer(|| {})),
        88 => pair.sides.iter().for_each(|side| side.list.bump_indirect_epoch()),
        89..=91 => {
            let (object, desc) = dice.of(&objects.all);
            if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER {
                let state = dice.of(&[0x4, 0x400, 0x800]);
                pair.sides.iter().for_each(|side| crate::submission::list::uses(&side.list, object as This, state));
            }
        }
        92..=94 => {
            let k = dice.below(KINDS.len() as u32) as usize;
            pair.plans[k] = title.plan(dice, pair.tables, KINDS[k]);
        }
        95..=97 => {
            crate::submission::frame::begun_for_test(if dice.one_in(6) { 40 } else { 1 });
            if !dice.one_in(3) {
                title.describe_placed_again();
                pairs.iter_mut().for_each(|pair| pair.fill(title));
            }
            stage::sweep();
        }
        _ => pair.end(title, dice, what),
    }
}

fn programs_of_the_same_views(title: &Title, objects: &mut Objects, pairs: &mut [Pair], dice: &mut Dice, what: &str) {
    const VIEWS: usize = 24;
    let at = dice.below(pairs.len() as u32) as usize;
    if dice.one_in(3) {
        pairs[at].end(title, dice, what);
    }
    let shown = title.copied_as_they_are(pairs[at].tables);
    let views: Views = (0..VIEWS)
        .map(|_| if shown.is_empty() || dice.one_in(60) { pairs[at].a_view(title, dice, SRV) } else { dice.of(&shown) })
        .collect();
    for _ in 0..16 {
        let pair = &mut pairs[at];
        match dice.below(48) {
            0 | 1 => {
                title.show_some_elsewhere(dice);
                pairs.iter_mut().for_each(|pair| pair.fill(title));
            }
            2 => title.stream_some(objects),
            3 => pair.set_tables(title, dice),
            4 => pair.sides.iter().for_each(|side| side.list.defer(|| {})),
            5 => pair.sides.iter().for_each(|side| side.list.bump_indirect_epoch()),
            6..=8 => {
                let (object, desc) = dice.of(&objects.all);
                if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER {
                    let state = dice.of(&[0x4, 0x400, 0x800]);
                    pair.sides.iter().for_each(|side| crate::submission::list::uses(&side.list, object as This, state));
                }
            }
            9..=20 => pair.fill(title),
            21..=30 => {
                let spec = dice.of(&views);
                pair.compare_alone(title, dice, SRV, spec, what);
            }
            _ => {}
        }
        let (plan, pair) = (plan_of(dice, &views), &mut pairs[at]);
        if !pair.ways.fitting || pair.shows_all(title, &plan, SRV) {
            pair.compare_bundle(title, dice, SRV, &plan, what);
        }
    }
}

#[test]
fn a_bundle_from_staged_views_shows_what_its_list_would_have_made() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_bundle_from_staged_views_shows_what_its_list_would_have_made",
            true,
        );
    }
    on_warp();
    let (title, mut objects) = Title::new(0x1234_5678_9ABC_DEF1, 96, 24);
    make_copies(&title);
    let mut dice = Dice(0x0F1E_2D3C_4B5A_6978);
    let ways =
        [([OLD, STAGED], false), ([OLD, NEW], true), ([STAGED, NEW], true), ([OLD, NEW], false), ([OLD, READY], true)];
    let mut pairs = ways.map(|(sides, fitting)| Pair::new(&title, &mut dice, Ways { sides, fitting }));
    for step in 0..30_000 {
        any_step(&title, &mut objects, &mut pairs, &mut dice, &format!("step {step}"));
    }
    pairs.iter().for_each(|pair| pair.compare("the end"));
    let counted = [0, 1].map(|k| pairs[1].counted[k]);
    let seen = pairs.each_ref().map(|pair| pair.seen);
    println!(
        "entries copied from staged views, raw over them, made by the list, views alone, alone at their staged slot: the \
         old way {:?}, from staged views {:?}; {} host objects ended; entries whose record carries a slot, entries of \
         streamed textures compared with what a bind finds now, stages that show one bound again as kept: {seen:?}",
        counted[0],
        counted[1],
        ledger::ended()
    );
    let [old, [_, _, _, _, alone_staged, ..]] = counted;
    assert_eq!((old[0], old[1], old[4]), (0, 0, 0));
    assert!(alone_staged > 0 && ledger::ended() > 0);
    assert!(seen.iter().all(|seen| seen.carried > 0 && seen.streamed > 0) && seen[1].replayed > 0);
    pairs.iter_mut().for_each(|pair| pair.sides.iter_mut().for_each(Side::end));
    let ways = ways_by_sort(&title, &mut objects);
    println!("views asked, copied from staged views, raw over them, made by the list: {ways:?}");
    assert_eq!(ways.len(), 9);
    for (sort, [asked, copied, raw, made]) in ways {
        match sort {
            "constants" => assert_eq!(made, asked),
            "a placed buffer" => assert!(copied > 0 && raw > 0),
            _ => assert_eq!(copied + raw, asked, "{sort}"),
        }
    }
}

const LONG_CONSTANTS: &str = "COROQ_LONG_CONSTANTS";
const SHORT: [u32; 5] = [256, 4000, 16 << 10, 48 << 10, 64 << 10];
const LONG: [u32; 4] = [32_304, (16 << 10) + 16, 20_000, (64 << 10) - 16];

fn shows_constants(lengths: &[u32]) -> Title {
    let (title, _) = Title::new(0x3C6E_F372_FE94_F82B, 96, 8);
    let from = title.memory + (1 << 20);
    for (slot, &bytes) in (0..).zip(lengths) {
        let constants = [from as u32, (from >> 32) as u32, bytes, 0];
        crate::submission::descriptor::create_cbv(NOTHING, &constants, title.at(slot));
    }
    title
}

fn reads_one_buffer(device: &ID3D12Device) -> ID3D12RootSignature {
    let range = D3D12_DESCRIPTOR_RANGE1 {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
        NumDescriptors: 1,
        BaseShaderRegister: 8,
        RegisterSpace: 4,
        ..Default::default()
    };
    let parameter = D3D12_ROOT_PARAMETER1 {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER1_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 { NumDescriptorRanges: 1, pDescriptorRanges: &range },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let signature = D3D12_ROOT_SIGNATURE_DESC1 { NumParameters: 1, pParameters: &parameter, ..Default::default() };
    let signature = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 { Desc_1_1: signature },
    };
    let mut blob = None;
    unsafe {
        D3D12SerializeVersionedRootSignature(&signature, &mut blob, None).expect("a root signature");
        let blob = blob.expect("a root signature");
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes).expect("a root signature")
    }
}

#[test]
fn the_debug_layer_finds_no_constants_where_a_program_reads_a_buffer() {
    const NAME: &str = "the_debug_layer_finds_no_constants_where_a_program_reads_a_buffer";
    const LAYER: (&str, &str) = ("COROQ_D3D12_DEBUG", "1");
    if !is_the_child() {
        in_a_process_with(module_path!(), NAME, true, &[LAYER]);
        return in_a_process_with(module_path!(), NAME, true, &[LAYER, (LONG_CONSTANTS, "0")]);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a device");
    let Ok(layer) = host.device.cast::<ID3D12InfoQueue>() else { return println!("no debug layer on this PC") };
    let title = shows_constants(&LONG);
    let mut side = Side::of(&title, NEW);
    let left_as_constants = std::env::var_os(LONG_CONSTANTS).is_some();
    let signature = reads_one_buffer(&host.device);
    for (slot, bytes) in (0..).zip(LONG) {
        let (ctx, slot, ..) = side.bind_alone((0, slot, RAW_BUFFER), SRV);
        let said = unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind).expect("an allocator");
            let list = host.device.CreateCommandList(0, kind, &allocator, None);
            let list: ID3D12GraphicsCommandList = list.expect("a list");
            list.SetDescriptorHeaps(&[Some(ctx.host.heap.clone())]);
            list.SetComputeRootSignature(&signature);
            layer.ClearStoredMessages();
            list.SetComputeRootDescriptorTable(0, ctx.host.gpu_handle(slot));
            errors(&layer)
        };
        println!("{bytes} bytes: {said:?}");
        assert_eq!(said.len(), usize::from(left_as_constants), "{bytes} bytes");
    }
    side.end();
}

#[test]
fn constants_of_any_length_that_a_program_reads_as_a_buffer_are_shown_as_one() {
    if !is_the_child() {
        let name = "constants_of_any_length_that_a_program_reads_as_a_buffer_are_shown_as_one";
        in_a_process_of_its_own(module_path!(), name, true);
        return in_a_process_with(module_path!(), name, true, &[(LONG_CONSTANTS, "0")]);
    }
    on_warp();
    let left_as_constants = std::env::var_os(LONG_CONSTANTS).is_some();
    let lengths = [&SHORT[..], &LONG].concat();
    let title = shows_constants(&lengths);
    let count = lengths.len() as u8;
    let plan = BundlePlan::new(0, count, (0..count).map(|k| (k, k, 0, u32::from(k), RAW_BUFFER)).collect());
    let counted = || counted_for_test(N::LongConstants);
    for way in [OLD, STAGED, NEW, PLACED, ROOM] {
        let mut side = Side::of(&title, way);
        let together = side.bundle(&plan, SRV, &vec![false; lengths.len()]).slots;
        for ((slot, &bytes), shown) in (0..).zip(&lengths).zip(together) {
            let is_long = LONG.contains(&bytes);
            let before = counted();
            let alone = side.alone((0, slot, RAW_BUFFER), SRV, false);
            for shown in [shown, alone.slots[0]] {
                match shown.expect("a slot") {
                    (ledger::Written::Constant(_, length), ..) => {
                        assert!(is_long && left_as_constants, "{bytes} bytes: a program finds constants of {length}");
                    }
                    (ledger::Written::Read(_, Some(view)), ..) => {
                        assert_eq!((view[1], 4 * view[6]), (D3D12_SRV_DIMENSION_BUFFER.0 as u32, bytes));
                        assert!(!(is_long && left_as_constants));
                    }
                    other => panic!("{bytes} bytes: {other:?}"),
                }
            }
            assert_eq!(alone.shifts, 0);
            let (gpu, bias) = side.state.promoted_srv_gpu(&side.list, false, 0, slot, 1808, &mut true).expect("bytes");
            let zeros = crate::memory::shadow::zeros().expect("zeros");
            assert_eq!((gpu == zeros, bias), (is_long && left_as_constants, 0), "{bytes} bytes read from a root view");
            assert_eq!(counted() - before, if is_long && !left_as_constants { 2 } else { 0 });
        }
        side.end();
    }
}

#[test]
fn slots_only_registers_reach_show_the_same_and_leave_the_numbered_ones_right() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "slots_only_registers_reach_show_the_same_and_leave_the_numbered_ones_right",
            true,
        );
    }
    on_warp();
    let (title, mut objects) = Title::new(0x5BE0_CD19_137E_2179, 96, 24);
    make_copies(&title);
    let mut dice = Dice(0x1F83_D9AB_FB41_BD6B);
    let ways = [([NEW, UNNOTED], true), ([OLD, UNNOTED], false), ([NEW, UNNOTED], false), ([OLD, UNNOTED], true)];
    let mut pairs = ways.map(|(sides, fitting)| Pair::new(&title, &mut dice, Ways { sides, fitting }));
    for step in 0..40_000 {
        any_step(&title, &mut objects, &mut pairs, &mut dice, &format!("step {step}"));
    }
    pairs.iter().for_each(|pair| pair.compare("the end"));
    let slots = UNNOTED_ONCE.with_borrow(HashSet::len);
    println!(
        "{slots} slots held a bundle nothing noted; {} table entries were then shown in one of them by its number, with \
         the shift and the address the old way writes",
        NUMBERED_THERE.get()
    );
    assert!(NUMBERED_THERE.get() > 20);
}

#[test]
fn a_list_recorded_where_the_one_before_was_shows_what_it_would_have_in_a_room_of_its_own() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_list_recorded_where_the_one_before_was_shows_what_it_would_have_in_a_room_of_its_own",
            true,
        );
    }
    on_warp();
    let (title, mut objects) = Title::new(0x3C6E_F372_FE94_F82B, 96, 24);
    make_copies(&title);
    let mut dice = Dice(0xA54F_F53A_5F1D_36F1);
    let ways = [([NEW, ROOM], true), ([NEW, ROOM], false), ([OLD, ROOM], true), ([STAGED, ROOM], true)];
    let mut pairs = ways.map(|(sides, fitting)| Pair::new(&title, &mut dice, Ways { sides, fitting }));
    for step in 0..40_000 {
        any_step(&title, &mut objects, &mut pairs, &mut dice, &format!("step {step}"));
    }
    pairs.iter().for_each(|pair| pair.compare("the end"));
    println!(
        "{} lists landed after they were recorded where others were; {} host objects ended; stages bound again as kept: {:?}",
        rooms::landed(),
        ledger::ended(),
        pairs.each_ref().map(|pair| pair.seen.replayed)
    );
    assert!(rooms::landed() > 300 && ledger::ended() > 0);
}

#[test]
fn a_view_shown_again_by_its_place_is_what_the_list_would_have_found() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_view_shown_again_by_its_place_is_what_the_list_would_have_found",
            true,
        );
    }
    on_warp();
    let (title, mut objects) = Title::new(0x6A09_E667_F3BC_C909, 96, 24);
    make_copies(&title);
    let mut dice = Dice(0xBB67_AE85_84CA_A73B);
    let ways = [
        ([NEW, PLACED], true),
        ([OLD, PLACED], true),
        ([NEW, PLACED], false),
        ([UNNOTED, PLACED_UNNOTED], false),
        ([ROOM, PLACED_ALL], true),
        ([STAGED, PLACED], false),
    ];
    let mut pairs = ways.map(|(sides, fitting)| Pair::new(&title, &mut dice, Ways { sides, fitting }));
    for step in 0..30_000 {
        let what = format!("step {step}");
        any_step(&title, &mut objects, &mut pairs, &mut dice, &what);
        if dice.one_in(2) {
            programs_of_the_same_views(&title, &mut objects, &mut pairs, &mut dice, &what);
        }
    }
    pairs.iter().for_each(|pair| pair.compare("the end"));
    let [_, _, _, _, _, by_place, alike] = pairs.iter().fold([0; COUNTED.len()], |mut sums, pair| {
        sums.iter_mut().zip(pair.counted[1]).for_each(|(sum, counted)| *sum += counted);
        sums
    });
    println!(
        "{by_place} views shown again as the list had found them at their place, {alike} bundles bound where one of the \
         same views stood; {} host objects ended",
        ledger::ended()
    );
    assert!(by_place > 100_000 && alike > 10_000 && ledger::ended() > 0);
}

#[test]
fn a_texture_that_only_shared_views_show_counts_as_used_in_every_list() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_texture_that_only_shared_views_show_counts_as_used_in_every_list",
            true,
        );
    }
    on_warp();
    let (title, objects) = Title::new(0x1234_5678_9ABC_DEF1, 96, 24);
    make_copies(&title);
    let textures: Vec<(u32, This)> = (0..title.slots)
        .filter_map(|slot| match title.view(slot) {
            Some(View::Shader(resource, _)) => Some((slot, resource as This)),
            _ => None,
        })
        .filter(|&(_, object)| {
            objects.all.iter().any(|(at, desc)| *at == object as usize && desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER)
        })
        .collect();
    assert!(textures.len() > 8);
    let used = |object| crate::textures::resource::last_used_for_test(object).expect("a texture made");
    for way in [OLD, STAGED, NEW, PLACED] {
        for shown_in in ["a table", "a bundle", "alone"] {
            for list in 0..2 {
                crate::submission::frame::begun_for_test(40);
                let now = crate::host::moment() >> 32;
                let mut side = Side::new(&title, way);
                side.state.set_table(false, 0, title.at(0));
                for &(slot, object) in &textures {
                    let shape = view_shape(&title.view(slot).expect("a view"));
                    match shown_in {
                        "a table" => drop(side.table_entry(title.at(slot), ResourceType::Srv, true)),
                        "a bundle" => drop(side.bundle(
                            &BundlePlan::new(0, 1, vec![(0, 0xFF, 0, slot, shape)]),
                            ResourceType::Srv,
                            &[false],
                        )),
                        _ => drop(side.alone((0, slot, shape), ResourceType::Srv, false)),
                    }
                    assert_eq!(used(object) >> 32, now, "slot {slot} in {shown_in}, list {list}");
                }
                side.end();
            }
        }
    }
}

fn bind_until(over: &AtomicBool, title: &Title, still: &RwLock<()>, seed: u64) -> [u64; 2] {
    let mut dice = Dice(seed);
    let mut bound = [0; 2];
    while !over.load(Relaxed) {
        let mut side = Side::new(title, dice.of(&[OLD, STAGED, NEW, ALL, PLACED, PLACED_ALL, PLACED_ALL]));
        let (mut tables, mut plans, mut views) = ([0; 2], Vec::new(), Views::new());
        for _ in 0..40 + dice.below(80) {
            let _still = still.read().unwrap();
            if plans.is_empty() || dice.one_in(12) {
                tables = [0; 2].map(|_: u32| dice.below(TABLES));
                for (k, &first) in tables.iter().enumerate() {
                    side.state.set_table(false, k as u32, title.at(first));
                }
                plans = KINDS.map(|kind| title.plan(&mut dice, tables, kind)).into();
                views = title.copied_as_they_are(tables);
                views.truncate(24);
            }
            if dice.one_in(2) {
                let plan = plan_of(&mut dice, &views);
                side.bundle(&plan, SRV, &vec![true; usize::from(plan.count)]);
            }
            let k = dice.below(KINDS.len() as u32) as usize;
            if dice.one_in(4) {
                let entry = title.entry_for(&mut dice, tables[0], KINDS[k]);
                let shape = title.asked_shape(&mut dice, tables[0] + entry, KINDS[k]);
                side.alone((0, entry, shape), KINDS[k], true);
            } else {
                side.bundle(&plans[k], KINDS[k], &vec![true; usize::from(plans[k].count)]);
            }
            bound[1] += 1;
        }
        assert!(side.all_given_stands(), "a view a live list names is gone");
        side.end();
        bound[0] += 1;
    }
    bound
}

#[test]
fn a_live_list_names_no_view_that_is_gone_whatever_the_other_threads_do() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_live_list_names_no_view_that_is_gone_whatever_the_other_threads_do",
            true,
        );
    }
    on_warp();
    let (title, mut objects) = Title::new(0x0BAD_CAFE_1357_2469, 96, 24);
    make_copies(&title);
    let (still, over) = (RwLock::new(()), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let binders: Vec<_> = [1u64, 11, 21, 31, 43]
            .map(|seed| {
                scope.spawn({
                    let (still, over) = (&still, &over);
                    move || bind_until(over, &title, still, seed)
                })
            })
            .into();
        for _ in 0..4_000 {
            match objects.dice.below(12) {
                0..=2 => {
                    let _alone = still.write().unwrap();
                    title.describe_some(&mut objects);
                }
                3 => {
                    let _alone = still.write().unwrap();
                    title.replace_object(&mut objects);
                }
                4 | 5 => title.tell_a_change(&mut objects),
                6 => title.stream_some(&mut objects),
                7 => stage::changed(0, u64::MAX),
                _ => {
                    crate::submission::frame::begun_for_test(if objects.dice.one_in(3) { 40 } else { 1 });
                    stage::sweep();
                }
            }
            std::thread::sleep(Duration::from_micros(100));
        }
        over.store(true, Relaxed);
        let bound: Vec<_> = binders.into_iter().map(|binder| binder.join().expect("a binder")).collect();
        println!("lists and binds of each thread {bound:?}; {} host objects ended", ledger::ended());
        assert!(bound.iter().all(|[lists, _]| *lists > 0));
    });
    assert!(ledger::ended() > 0);
}

fn middle(mut times: Vec<f64>) -> f64 {
    times.sort_unstable_by(f64::total_cmp);
    times[times.len() / 2]
}

#[test]
#[ignore = "a measure, on the card's own driver"]
fn what_a_bundle_costs_each_way() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_a_bundle_costs_each_way", false);
    }
    const BUNDLES: usize = 21;
    const DISTINCT: usize = 104;
    const ENTRIES: u8 = 25;
    const WAYS: [Way; 5] = [OLD, STAGED, NEW, UNNOTED, PLACED_UNNOTED];
    let host = crate::host::host().expect("a device");
    let (title, objects) = Title::new(0x5EED_0000_1111_2222, 4096, 400);
    make_copies(&title);
    let mut dice = Dice(objects.dice.0);
    let mut sides = WAYS.map(|way| Side::new(&title, way));
    let mut times = [const { Vec::new() }; WAYS.len()];
    for round in 0..800 {
        let mut views: Vec<(u32, u8)> = Vec::new();
        while views.len() < DISTINCT {
            let slot = title.entry_for(&mut dice, 0, ResourceType::Srv);
            let shape = title.view(slot).map_or(0, |view| view_shape(&view));
            if shape != 0 && shape != RAW_BUFFER && shape & UAV_SHAPE == 0 {
                views.push((slot, shape));
            }
        }
        let plans: Vec<BundlePlan> = (0..BUNDLES)
            .map(|_| {
                let entries = (0..ENTRIES).map(|at| {
                    let (slot, shape) = dice.of(&views);
                    (at, 0xFF, 0, slot, shape)
                });
                BundlePlan::new(0, ENTRIES, entries.collect())
            })
            .collect();
        for way in (0..WAYS.len()).map(|k| (round + k) % WAYS.len()) {
            let side = &mut sides[way];
            side.list = host.new_list().expect("a list");
            side.state.set_heaps(&[title.heap as This]);
            side.state.set_table(false, 0, title.at(0));
            side.begin();
            let started = Instant::now();
            for plan in &plans {
                side.bind_bundle(plan, ResourceType::Srv);
            }
            times[way].push(started.elapsed().as_nanos() as f64 / BUNDLES as f64);
            side.end();
        }
        crate::submission::frame::begun_for_test(1);
    }
    let [old, staged, new, unnoted, placed] = times.map(|times| middle(times[200..].to_vec()));
    println!(
        "a bundle of {ENTRIES} views, {BUNDLES} to a list that names {DISTINCT}: {old:.0} ns made by the list, {staged:.0} ns \
         from the staged views, {new:.0} ns with the streamed textures asked for once by the list, {unnoted:.0} ns with \
         nothing noted of the slots, {placed:.0} ns with the views the list showed last at each place"
    );
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DIMENSION_BUFFER;

use super::*;
use crate::device::object::This;
use crate::host::HostList;
use crate::pipeline::host::BundlePlan;
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::promoted::view_shape;
use crate::submission::draw::title_for_test::*;
use crate::submission::draw::{CAST_USE, CastUse, STORES, tables};
use crate::submission::tablefill::{N, counted_for_test};

mod ledger;

fn on_warp() {
    crate::host::install_warp();
    ledger::keep();
}

const COUNTED: [N; 5] = [N::BundleStaged, N::BundleRaw, N::BundleMade, N::Singles, N::SingleStaged];

struct Side {
    state: State,
    list: HostList,
    from_staged: bool,
    given: Vec<(usize, ledger::Written)>,
}

type SlotShown = (ledger::Written, u32, u64);

#[derive(Debug, PartialEq)]
struct Shown {
    slots: Vec<Option<SlotShown>>,
    shifts: u32,
    steady: bool,
}

impl Side {
    fn new(title: &Title, from_staged: bool) -> Self {
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        let mut state = State::default();
        state.set_heaps(&[title.heap as This]);
        Side { state, list, from_staged, given: Vec::new() }
    }

    fn begin(&mut self) -> ViewCtx {
        stage::TWIN_TEST_OFF.set(!self.from_staged);
        CAST_USE.with_borrow_mut(CastUse::clear);
        let Side { state, list, .. } = self;
        state.promoted.begin_list(list.id());
        state.seen.refreshes_now(list);
        state.seen.textures_now(list);
        state.seen.objects_now();
        let ctx = state.view_ctx(list).expect("a view heap");
        assert!(ctx.staged_here);
        state.prepare_table_srv_cache(list.refresh_key(), stage::seq(), stage::moved());
        ctx
    }

    fn bind_bundle(&mut self, plan: &BundlePlan, kind: ResourceType) -> (ViewCtx, u32, u32, bool) {
        let ctx = self.begin();
        let (mut shifts, mut steady) = (0, true);
        let first = self
            .state
            .promoted_bundle_slot(&self.list, ctx, false, plan, kind, &mut shifts, &mut steady)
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
        let (at, shift, address) = ctx.host.slot_for_test(slot);
        let written = ledger::written(at).expect("a view written");
        self.given.push((at, written));
        (written, shift, address)
    }

    fn bundle(&mut self, plan: &BundlePlan, kind: ResourceType, own: &[bool]) -> Shown {
        let (ctx, first, shifts, steady) = self.bind_bundle(plan, kind);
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
        Some((self.shown(ctx, entry.word), entry.own as u32, (!entry.owed).then_some(entry.lasts as u32)))
    }

    fn all_given_stands(&self) -> bool {
        self.given.iter().all(|&(at, was)| ledger::written(at) == Some(was) && was.stands())
    }

    fn end(&mut self) {
        self.state.tables_done();
        self.state.clear();
        self.given.clear();
    }
}

fn make_copies(title: &Title) {
    let mut side = Side::new(title, false);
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

const KINDS: [ResourceType; 4] = [ResourceType::Srv, ResourceType::Uav, ResourceType::Srv, ResourceType::Srv];

struct Pair {
    sides: [Side; 2],
    tables: [u32; 2],
    plans: Vec<Rc<BundlePlan>>,
    counted: [[u64; COUNTED.len()]; 2],
    carried: usize,
}

impl Pair {
    fn new(title: &Title, dice: &mut Dice) -> Self {
        let mut pair = Pair {
            sides: [false, true].map(|way| Side::new(title, way)),
            tables: [0; 2],
            plans: Vec::new(),
            counted: Default::default(),
            carried: 0,
        };
        pair.set_tables(title, dice);
        pair.plans = KINDS.map(|kind| title.plan(dice, pair.tables, kind)).into();
        pair
    }

    fn set_tables(&mut self, title: &Title, dice: &mut Dice) {
        self.tables = [0; 2].map(|_: u32| dice.below(TABLES));
        for side in &mut self.sides {
            for (k, &first) in self.tables.iter().enumerate() {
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

    fn bind_bundle(&mut self, title: &Title, dice: &mut Dice, what: &str) {
        let k = dice.below(KINDS.len() as u32) as usize;
        let (kind, plan) = (KINDS[k], self.plans[k].clone());
        let mut own = vec![false; usize::from(plan.count)];
        for &(at, _, table, entry, shape) in &plan.entries {
            let slot = self.tables[usize::from(table)] + entry;
            own[usize::from(at)] = title.makes_its_own(slot, shape);
            self.carried += usize::from(title.carries_a_slot(slot));
        }
        let [old, new] = self.both(dice, |side| side.bundle(&plan, kind, &own));
        if old == new {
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
        let table = dice.below(2) as u8;
        let first = self.tables[usize::from(table)];
        let entry = title.entry_for(dice, first, kind);
        let shape = title.asked_shape(dice, first + entry, kind);
        let own = title.makes_its_own(first + entry, shape);
        let [old, new] = self.both(dice, |side| side.alone((table, entry, shape), kind, own));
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
                assert!(ready_a == ready_b || !read && ready_a.is_none(), "{said}");
            }
            (a, b) => assert!(a.is_none() && b.is_none(), "{said}"),
        }
    }

    fn compare(&self, what: &str) {
        let [old, new] = [0, 1].map(|k| self.sides[k].list.asked_for_test());
        assert_eq!(old, new, "{what}: the two ways asked their lists for other work");
        for side in &self.sides {
            assert!(side.all_given_stands(), "{what}: a view a live list names is gone, from staged {}", side.from_staged);
        }
    }

    fn end(&mut self, title: &Title, dice: &mut Dice, what: &str) {
        self.compare(what);
        self.sides.iter_mut().for_each(Side::end);
        let (counted, carried) = (self.counted, self.carried);
        *self = Pair { counted, carried, ..Pair::new(title, dice) };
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
        (0..title.slots).for_each(|slot| title.describe(objects, title.at(slot)));
        make_copies(title);
        title.describe_placed_again();
        let mut side = Side::new(title, true);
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

#[test]
fn a_bundle_from_staged_views_shows_what_its_list_would_have_made() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_bundle_from_staged_views_shows_what_its_list_would_have_made", true);
    }
    on_warp();
    let (title, mut objects) = Title::new(0x1234_5678_9ABC_DEF1, 96, 24);
    make_copies(&title);
    let mut dice = Dice(0x0F1E_2D3C_4B5A_6978);
    let mut pairs: Vec<Pair> = (0..3).map(|_| Pair::new(&title, &mut dice)).collect();
    for step in 0..30_000 {
        let what = format!("step {step}");
        let pair = &mut pairs[dice.below(3) as usize];
        match dice.below(100) {
            0..=54 => pair.bind_bundle(&title, &mut dice, &what),
            55..=66 => pair.bind_alone(&title, &mut dice, &what),
            67..=74 => pair.build_entry(&title, &mut dice, &what),
            75..=77 => {
                title.describe_some(&mut objects);
                make_copies(&title);
                title.describe_placed_again();
            }
            78 => {
                title.replace_object(&mut objects);
                make_copies(&title);
            }
            98 => {
                title.stream_some(&mut objects);
                make_copies(&title);
            }
            79..=81 => title.tell_a_change(&mut objects),
            82..=84 => {
                pair.set_tables(&title, &mut dice);
                if dice.one_in(2) {
                    pair.plans = KINDS.map(|kind| title.plan(&mut dice, pair.tables, kind)).into();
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
                pair.plans[k] = title.plan(&mut dice, pair.tables, KINDS[k]);
            }
            95..=97 => {
                crate::submission::frame::begun_for_test(if dice.one_in(6) { 40 } else { 1 });
                if !dice.one_in(3) {
                    title.describe_placed_again();
                }
                stage::sweep();
            }
            _ => pair.end(&title, &mut dice, &what),
        }
    }
    pairs.iter().for_each(|pair| pair.compare("the end"));
    let counted = [0, 1].map(|way| {
        std::array::from_fn::<u64, { COUNTED.len() }, _>(|n| pairs.iter().map(|pair| pair.counted[way][n]).sum())
    });
    let carried: usize = pairs.iter().map(|pair| pair.carried).sum();
    println!(
        "entries copied from staged views, raw over them, made by the list, views alone, alone at their staged slot: the \
         old way {:?}, from staged views {:?}; {carried} entries whose record carries a slot; {} host objects ended",
        counted[0],
        counted[1],
        ledger::ended()
    );
    let [old, [.., alone_staged]] = counted;
    assert_eq!((old[0], old[1], old[4]), (0, 0, 0));
    assert!(carried > 0 && alone_staged > 0 && ledger::ended() > 0);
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

fn bind_until(over: &AtomicBool, title: &Title, still: &RwLock<()>, seed: u64) -> [u64; 2] {
    let mut dice = Dice(seed);
    let mut bound = [0; 2];
    while !over.load(Relaxed) {
        let mut side = Side::new(title, seed % 8 != 1);
        let (mut tables, mut plans) = ([0; 2], Vec::new());
        for _ in 0..40 + dice.below(80) {
            let _still = still.read().unwrap();
            if plans.is_empty() || dice.one_in(12) {
                tables = [0; 2].map(|_: u32| dice.below(TABLES));
                for (k, &first) in tables.iter().enumerate() {
                    side.state.set_table(false, k as u32, title.at(first));
                }
                plans = KINDS.map(|kind| title.plan(&mut dice, tables, kind)).into();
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
        return in_a_process_of_its_own(module_path!(), "a_live_list_names_no_view_that_is_gone_whatever_the_other_threads_do", true);
    }
    on_warp();
    let (title, mut objects) = Title::new(0x0BAD_CAFE_1357_2469, 96, 24);
    make_copies(&title);
    let (still, over) = (RwLock::new(()), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let binders: Vec<_> = [1u64, 11, 21, 31, 43]
            .map(|seed| scope.spawn({ let (still, over) = (&still, &over); move || bind_until(over, &title, still, seed) }))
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
    let host = crate::host::host().expect("a device");
    let (title, objects) = Title::new(0x5EED_0000_1111_2222, 4096, 400);
    make_copies(&title);
    let mut dice = Dice(objects.dice.0);
    let mut sides = [false, true].map(|way| Side::new(&title, way));
    let mut times = [const { Vec::new() }; 2];
    for round in 0..600 {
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
        for way in [round % 2, 1 - round % 2] {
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
    let [old, new] = times.map(|times| middle(times[100..].to_vec()));
    println!(
        "a bundle of {ENTRIES} views, {BUNDLES} to a list that names {DISTINCT}: {old:.0} ns made by the list, {new:.0} ns \
         from the staged views, {:.2} times less",
        old / new
    );
}

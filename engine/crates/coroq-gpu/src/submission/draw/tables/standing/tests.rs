// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DIMENSION_BUFFER;

use super::super::super::entries::at_once::ONE_AFTER_THE_OTHER;
use super::super::super::entries::staged_memo::StagedScope;
use super::super::super::readable::STREAMED_ASKED_AGAIN;
use super::super::super::title_for_test::*;
use super::super::*;
use super::*;
use crate::host::AskedOfList;
use crate::submission::descriptor::{self as title, stage};
use crate::submission::tablefill::{CBV, SRV, UAV, counted_for_test, filled, persistent_tables};

mod shifted;

const ROOTS: u8 = 6;
const KEPT: u32 = 3;

struct Layout {
    at: u64,
    entries: Vec<(u32, ResourceType)>,
}

impl Layout {
    fn of(title: &Title, dice: &mut Dice, first: u32) -> Self {
        let count = 16 + dice.below(40);
        Self::of_some(title, dice, first, count)
    }

    fn of_some(title: &Title, dice: &mut Dice, first: u32, count: u32) -> Self {
        Self::with(title, first, count, (0..count).filter(|_| !dice.one_in(8)))
    }

    fn with(title: &Title, first: u32, count: u32, described: impl Iterator<Item = u32>) -> Self {
        Self::and_beyond(title, first, count, described, [0..0, 0..0, 0..0])
    }

    fn and_beyond(title: &Title, first: u32, count: u32, described: impl Iterator<Item = u32>, beyond: [Range<u32>; 3]) -> Self {
        let mut classes = [const { Vec::new() }; 3];
        for k in described {
            let class = match title.view(first + k) {
                Some(View::Constant(..)) => CBV,
                view if shown_as(view.as_ref()) == ResourceType::Uav => UAV,
                _ => SRV,
            };
            classes[class as usize].push(k);
        }
        classes.iter_mut().zip(beyond).for_each(|(class, beyond)| class.extend(beyond));
        let [reads, writes, constants] = classes.each_ref().map(|class| class.len() as u32);
        let mut words = vec![0, 0, count | reads << 24, writes << 8 | constants << 24, 0, 0];
        words.extend(classes.iter().flatten().map(|k| k << 16));
        let kinds = [ResourceType::Srv, ResourceType::Uav, ResourceType::Cbv];
        let entries = classes.iter().zip(kinds).flat_map(|(class, kind)| class.iter().map(move |&k| (k, kind))).collect();
        Layout { at: Box::leak(words.into_boxed_slice()).as_ptr() as u64, entries }
    }
}

fn keep_some_tables(title: &Title, dice: &mut Dice) -> Vec<(u32, Layout)> {
    let tables: Vec<_> = (0..KEPT).map(|k| 2 * k + 1).map(|first| (first, Layout::of(title, dice, first))).collect();
    let objects: Vec<usize> =
        tables.iter().map(|(first, layout)| Box::leak(Box::new([layout.at, title.at(*first)])).as_ptr() as usize).collect();
    let made = Box::leak(Box::new(1u8));
    persistent_tables(objects.leak().as_ptr() as usize, KEPT as usize, std::ptr::from_ref(made) as usize, 0, 8);
    tables
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bound {
    first: u32,
    layout: Option<usize>,
}

struct Named {
    named: Vec<Option<ResourceType>>,
    bits: Vec<u64>,
    picks: Vec<u32>,
}

impl Named {
    fn some(dice: &mut Dice, entries: &[(u32, ResourceType)]) -> Self {
        let reach = entries.iter().map(|&(k, _)| k + 1).max().unwrap_or(0) as usize;
        let mut some = Named { named: vec![None; reach], bits: vec![0; reach.div_ceil(64)], picks: Vec::new() };
        for &(k, kind) in entries {
            if dice.one_in(3) {
                some.named[k as usize] = Some(kind);
                some.bits[k as usize / 64] |= 1 << (k % 64);
            } else if dice.one_in(8) {
                some.picks.push(k);
            }
        }
        some.picks.sort_unstable();
        some
    }

    fn every(entries: &[(u32, ResourceType)]) -> Self {
        let reach = entries.iter().map(|&(k, _)| k + 1).max().unwrap_or(0) as usize;
        let mut every = Named { named: vec![None; reach], bits: vec![0; reach.div_ceil(64)], picks: Vec::new() };
        for &(k, kind) in entries {
            every.named[k as usize] = Some(kind);
            every.bits[k as usize / 64] |= 1 << (k % 64);
        }
        every
    }

    fn reads(&self) -> Reads<'_> {
        Reads { bits: &self.bits, picks: &self.picks, whole: true }
    }
}

type Shown = (Option<(ledger::Written, u32, u64)>, u32);

struct Side {
    state: State,
    list: HostList,
    asks_again: bool,
    in_a_room: bool,
    worked: u64,
    in_place: u64,
    given: Vec<(usize, ledger::Written)>,
    reads_the_fed_heap: bool,
    drawn_from: usize,
}

impl Side {
    fn new(title: &Title, asks_again: bool) -> Self {
        let mut state = State::default();
        state.set_heaps(&[title.heap as This]);
        Side {
            state,
            list: a_list(),
            asks_again,
            in_a_room: false,
            worked: 0,
            in_place: 0,
            given: Vec::new(),
            reads_the_fed_heap: false,
            drawn_from: 0,
        }
    }

    fn moves_to_a_room(&mut self, title: &Title) {
        self.in_a_room = true;
        self.again(title);
    }

    fn set_table(&mut self, title: &Title, root: u8, table: u64, layout: Option<u64>) {
        if let Some(layout) = layout {
            filled(table, layout);
        }
        self.state.set_table(false, root.into(), table);
        let kept = matches!(self.state.table_slots[0][usize::from(root)].described, Described::Persistent(_));
        assert!(kept == layout.is_none() && title::heap(title.heap as This).index(table).is_some());
    }

    fn bind(&mut self, title: &Title, root: u8, reads: Reads<'_>) -> At {
        STREAMED_ASKED_AGAIN.set(self.asks_again);
        let before = [N::WorkedEntries, N::Quick].map(counted_for_test);
        let Side { state, list, .. } = self;
        let heap = title::heap(title.heap as This);
        let host = heap.host().expect("a view heap");
        let heap_key = std::ptr::from_ref(heap) as usize;
        let region = stage::region_in(&host.heap);
        assert!(region.is_some());
        let live = state.live.begin();
        state.seen.begin(list, live);
        let moved = stage::moved();
        state.seen.refreshes_now(list);
        state.seen.textures_now(list);
        state.seen.objects_now();
        let now = Counts {
            moved,
            buffers: state.seen.buffers_emptied,
            textures: state.seen.textures_emptied,
            objects: state.seen.objects_emptied,
        };
        state.staged_memo.sync_in(StagedScope::now(heap_key, list.id(), state.live.serial()), region);
        state.staged_memo.observe_move(now.moved);
        let SlotTable { table, described, .. } = state.table_slots[0][usize::from(root)];
        let at = match described {
            Described::Persistent(k) => At::Persistent(k),
            _ => At::Slot(root),
        };
        let ground = state.ground(list, heap_key, described);
        let quiet = state.built_at(false, at).is_none_or(|built| built.fills.quiet(list));
        if !quiet || state.bind_in_place(false, at, ground, now, reads).is_none() {
            let lent = state.lent.take().unwrap_or_default();
            let mut built = std::mem::replace(state.built_mut(false, at), lent);
            let source = (table, heap.index(table).expect("a table of the heap"), described);
            state.scratch.starved = false;
            let stood = state.stand::<true>(list, host, heap, heap_key, true, source, now, reads, Some(true), &mut built);
            if std::mem::take(&mut state.scratch.starved) {
                built.ask_again();
            }
            state.lent = Some(std::mem::replace(state.built_mut(false, at), built));
            stood.expect("a list of the table");
        }
        self.worked += counted_for_test(N::WorkedEntries) - before[0];
        self.in_place += counted_for_test(N::Quick) - before[1];
        at
    }

    fn word(&self, at: At, k: u32) -> u32 {
        self.state.built_ref(false, at).words[k as usize]
    }

    fn shown(&mut self, title: &Title, word: u32) -> Shown {
        const PLACE: u32 = coroq_shader::emit::CONSTANTS_IN_HEAP | coroq_shader::emit::BYTES_IN_HEAP;
        if word & PLACE != 0 {
            return (None, word);
        }
        let host = title::heap(title.heap as This).host().expect("a view heap");
        assert!(self.state.names_its_own_for_test(host, word), "a list names slot {word}, which another list was given");
        let (at, shift, address) = host.slot_for_test(word);
        let written = ledger::written(at).expect("a view written");
        self.given.push((at, written));
        (Some((written, shift, address)), 0)
    }

    fn asked(&self) -> AskedOfList {
        let mut asked = self.list.asked_for_test();
        let fed = crate::memory::fed_heap::copy_and_range().map(|(copy, _)| Arc::as_ptr(copy) as usize);
        let held = fed.is_some_and(|fed| asked.held.remove(&fed));
        assert!(held || !self.reads_the_fed_heap, "a list reads the fed heap and does not hold it");
        asked
    }

    fn end(&mut self) {
        self.reads_the_fed_heap = false;
        if self.in_a_room {
            let list = std::mem::replace(&mut self.list, a_list());
            return rooms::sent(std::mem::take(&mut self.state), list, std::mem::take(&mut self.given));
        }
        self.state.tables_done();
        self.state.clear();
        self.given.clear();
    }

    fn opened_again(&mut self, title: &Title) {
        self.end();
        self.again(title);
    }

    fn again(&mut self, title: &Title) {
        self.list = a_list();
        if self.in_a_room {
            self.state = rooms::opened();
        }
        self.state.set_heaps(&[title.heap as This]);
    }
}

fn a_list() -> HostList {
    crate::host::made().expect("a device").new_list().expect("a list")
}

struct Pair {
    sides: [Side; 2],
    bound: [Bound; ROOTS as usize],
    streamed: u64,
}

struct Tables {
    title: Title,
    layouts: Vec<Layout>,
    kept: Vec<(u32, Layout)>,
}

impl Tables {
    fn table_for(&self, dice: &mut Dice) -> Bound {
        if dice.one_in(3) {
            return Bound { first: self.kept[dice.below(KEPT) as usize].0, layout: None };
        }
        Bound { first: 2 * dice.below(TABLES / 2), layout: Some(dice.below(self.layouts.len() as u32) as usize) }
    }

    fn entries(&self, bound: Bound) -> &[(u32, ResourceType)] {
        match bound.layout {
            Some(k) => &self.layouts[k].entries,
            None => &self.kept.iter().find(|(first, _)| *first == bound.first).expect("a kept table").1.entries,
        }
    }

    fn pair(&self, dice: &mut Dice) -> Pair {
        let bound = [0; ROOTS as usize].map(|_| self.table_for(dice));
        let mut pair = Pair { sides: [true, false].map(|again| Side::new(&self.title, again)), bound, streamed: 0 };
        self.fill(&mut pair, true);
        pair
    }

    fn fill(&self, pair: &mut Pair, all: bool) {
        for (root, bound) in (0..ROOTS).zip(pair.bound).filter(|(_, bound)| all || bound.layout.is_some()) {
            for side in &mut pair.sides {
                side.set_table(&self.title, root, self.title.at(bound.first), bound.layout.map(|k| self.layouts[k].at));
            }
        }
    }

    fn kept_ones_written(&self) {
        self.kept.iter().for_each(|&(first, _)| tablefill::written(self.title.at(first), 1));
    }

    fn bind(&self, pair: &mut Pair, dice: &mut Dice, what: &str) {
        let title = &self.title;
        let root = dice.below(ROOTS.into()) as u8;
        let bound = pair.bound[usize::from(root)];
        let entries = self.entries(bound);
        let named = Named::some(dice, entries);
        let first = dice.below(2) as usize;
        for k in [first, 1 - first] {
            pair.sides[k].bind(title, root, named.reads());
        }
        for &(k, kind) in entries {
            let handle = title.at(bound.first + k);
            let view = title::view(handle);
            let words = pair.sides.each_ref().map(|side| {
                let slot = &side.state.table_slots[0][usize::from(root)];
                side.word(if let Described::Persistent(i) = slot.described { At::Persistent(i) } else { At::Slot(root) }, k)
            });
            if matches!(view, Some(View::Constant(..))) {
                continue;
            }
            let [asked, stays] = [0, 1].map(|n| pair.sides[n].shown(title, words[n]));
            assert_eq!(asked, stays, "{what}: entry {k} ({kind:?}) of the table at {} differs: {view:?}", bound.first);
            if let Some(now) = title.streamed_now(bound.first + k) {
                let first = bound.first;
                assert_eq!(
                    stays.0,
                    Some(now),
                    "{what}: entry {k} of the table at {first} shows a texture that was replaced"
                );
                pair.streamed += 1;
            }
        }
    }

    fn compare(pair: &Pair, what: &str) {
        let [asked, stays] = pair.sides.each_ref().map(Side::asked);
        assert_eq!(asked, stays, "{what}: the two ways asked their lists for other work");
        for side in &pair.sides {
            let stands = side.given.iter().all(|&(at, was)| ledger::written(at) == Some(was) && was.stands());
            assert!(stands, "{what}: a view a live list names is gone");
        }
    }

    fn end(&self, pair: &mut Pair, dice: &mut Dice, what: &str) {
        Self::compare(pair, what);
        pair.sides.iter_mut().for_each(Side::end);
        let counted = pair.sides.each_ref().map(|side| (side.worked, side.in_place));
        let streamed = pair.streamed;
        *pair = self.pair(dice);
        pair.streamed = streamed;
        for (side, counted) in pair.sides.iter_mut().zip(counted) {
            (side.worked, side.in_place) = counted;
        }
    }

    fn settle(&self) {
        let mut side = Side::new(&self.title, true);
        loop {
            let before = stage::seq();
            for (first, layout) in (0..TABLES).step_by(2).flat_map(|first| self.layouts.iter().map(move |l| (first, l.at))) {
                side.set_table(&self.title, 0, self.title.at(first), Some(layout));
                side.bind(&self.title, 0, Reads { bits: &[], picks: &[], whole: true });
            }
            if stage::seq() == before {
                break;
            }
        }
        side.end();
        stage::changed(0, u64::MAX);
    }
}

#[test]
fn a_table_list_that_asks_for_a_streamed_texture_once_shows_it_as_it_is_now() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_table_list_that_asks_for_a_streamed_texture_once_shows_it_as_it_is_now",
            true,
        );
    }
    on_warp();
    let (title, mut objects) = Title::new(0x57A2_D146_0B5E_55ED, 96, 24);
    let mut dice = Dice(0x3C6E_F372_FE94_F82B);
    let kept = keep_some_tables(&title, &mut dice);
    let layouts = (0..8).map(|k| Layout::of(&title, &mut dice, 2 * (k % 4))).collect();
    let tables = Tables { title, layouts, kept };
    tables.settle();
    let mut pairs = [0; 3].map(|_| tables.pair(&mut dice));
    let (mut exchanged, mut described) = (0, 0);
    for step in 0..30_000 {
        let what = format!("step {step}");
        let k = dice.below(3) as usize;
        match dice.below(100) {
            0..=69 => tables.bind(&mut pairs[k], &mut dice, &what),
            70..=74 => {
                let root = dice.below(ROOTS.into()) as usize;
                let same = pairs[k].bound[root].layout.is_some() && dice.one_in(2);
                if !same {
                    pairs[k].bound[root] = tables.table_for(&mut dice);
                }
                tables.fill(&mut pairs[k], true);
            }
            75..=82 => {
                let (published, moved) = (stage::published(), stage::moved());
                title.stream_some(&mut objects);
                assert_ne!(stage::published(), published, "{what}: a texture was replaced and no list was told");
                exchanged += u64::from(stage::moved() != moved);
            }
            83 => {
                title.describe_some(&mut objects);
                tables.settle();
                title.describe_placed_again();
                pairs.iter_mut().for_each(|pair| tables.fill(pair, false));
                described += 1;
            }
            84..=88 => pairs[k].sides.iter().for_each(|side| side.list.defer(|| {})),
            89..=92 => {
                let (object, desc) = dice.of(&objects.all);
                if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER {
                    let state = dice.of(&[0x4, 0x400, 0x800]);
                    pairs[k].sides.iter().for_each(|side| crate::submission::list::uses(&side.list, object as This, state));
                }
            }
            93..=95 => {
                crate::submission::frame::begun_for_test(if dice.one_in(6) { 40 } else { 1 });
                stage::sweep();
            }
            96 | 97 => title.tell_a_change(&mut objects),
            _ => tables.end(&mut pairs[k], &mut dice, &what),
        }
    }
    pairs.iter().for_each(|pair| Tables::compare(pair, "the end"));
    let sum = |of: fn(&Side) -> u64| [0, 1].map(|k| pairs.iter().map(|pair| of(&pair.sides[k])).sum::<u64>());
    let (worked, in_place) = (sum(|side| side.worked), sum(|side| side.in_place));
    let streamed: u64 = pairs.iter().map(|pair| pair.streamed).sum();
    println!(
        "entries of standing lists asked for again {worked:?}, binds read in place {in_place:?} (asked at every bind, once \
         by each list); {streamed} entries of streamed textures compared with what a bind finds now, {exchanged} textures \
         replaced under a list's words, {described} descriptions, {} host objects ended",
        ledger::ended()
    );
    assert!(streamed > 0 && exchanged > 0 && ledger::ended() > 0);
    assert!(worked[1] < worked[0] && in_place[1] > in_place[0]);
    pairs.iter_mut().for_each(|pair| pair.sides.iter_mut().for_each(Side::end));
}

#[test]
fn the_first_draw_of_a_texture_is_told_by_a_list_that_asks_for_it_once() {
    const NAME: &str = "the_first_draw_of_a_texture_is_told_by_a_list_that_asks_for_it_once";
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[("COROQ_MIP_TIMING", "1")]);
    }
    on_warp();
    let (title, objects) = Title::new(0x5851_F42D_4C95_7F2D, 96, 24);
    let layout = Layout::with(&title, 0, 60, 0..60);
    let named = Named::every(&layout.entries);
    for (way, one_after_the_other) in [("at once", false), ("one after the other", true)] {
        ONE_AFTER_THE_OTHER.set(one_after_the_other);
        let mut side = Side::new(&title, false);
        let (at_once, mut told) = (counted_for_test(N::OnceFirst), 0);
        for change in 1..=100 {
            title.all_wait_for_a_draw(&objects, change + 100 * u64::from(one_after_the_other), change % 2 == 1);
            side.opened_again(&title);
            side.set_table(&title, 0, title.at(0), Some(layout.at));
            let waiting = || layout.entries.iter().filter_map(|&(k, _)| title.waits_for_a_draw(k)).filter(|waits| *waits).count();
            let before = waiting();
            assert_ne!(before, 0, "{way}: no streamed texture in the table");
            side.bind(&title, 0, named.reads());
            assert_eq!(waiting(), 0, "{way}: of {before} textures drawn for the first time, some were not told");
            told += before;
        }
        let at_once = counted_for_test(N::OnceFirst) - at_once;
        println!("{way}: {told} first draws told, {at_once} views named at once for the first time by their list");
        assert_eq!(at_once == 0, one_after_the_other);
        side.end();
    }
}

#[test]
fn a_texture_that_only_a_standing_list_shows_counts_as_used_in_every_list() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_texture_that_only_a_standing_list_shows_counts_as_used_in_every_list",
            true,
        );
    }
    on_warp();
    let (title, objects) = Title::new(0x2468_ACE1_3579_BDF1, 96, 24);
    let mut dice = Dice(0x1B87_3593_CC9E_2D51);
    let kept = keep_some_tables(&title, &mut dice);
    let layouts = (0..2).map(|k| Layout::of(&title, &mut dice, 2 * k)).collect();
    let tables = Tables { title, layouts, kept };
    tables.settle();
    let title = &tables.title;
    let is_texture = |object: usize| {
        objects.all.iter().any(|(at, desc)| *at == object && desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER)
    };
    let used = |object| crate::textures::resource::last_used_for_test(object).expect("a texture made");
    let (mut checked, mut in_place) = ([0; 2], 0);
    for bound in [Bound { first: 0, layout: Some(0) }, Bound { first: tables.kept[0].0, layout: None }] {
        let entries = tables.entries(bound);
        let every = Named::every(entries);
        let ones: Vec<Named> = entries.iter().map(|&one| Named::every(&[one])).collect();
        let shown: Vec<(u32, This)> = entries
            .iter()
            .filter_map(|&(k, _)| match title.view(bound.first + k) {
                Some(View::Shader(object, _) | View::Unordered(object, ..)) => Some((k, object as This)),
                _ => None,
            })
            .filter(|&(_, object)| is_texture(object as usize))
            .collect();
        for one_state in [false, true] {
            let mut side = Side::new(title, false);
            for list in 0..4 {
                crate::submission::frame::begun_for_test(40);
                let now = crate::host::moment() >> 32;
                side.set_table(title, 0, title.at(bound.first), bound.layout.map(|k| tables.layouts[k].at));
                if list % 2 == 0 {
                    side.bind(title, 0, every.reads());
                }
                for named in ones.iter().chain(&ones) {
                    side.bind(title, 0, named.reads());
                }
                for &(k, object) in &shown {
                    let kept = usize::from(bound.layout.is_none());
                    assert_eq!(used(object) >> 32, now, "entry {k}, list {list}, one state {one_state}, kept {kept}");
                    checked[kept] += 1;
                }
                in_place += std::mem::take(&mut side.in_place);
                if one_state {
                    side.opened_again(title);
                } else {
                    side.end();
                    side = Side::new(title, false);
                }
            }
            side.end();
        }
    }
    assert!(checked.iter().all(|&n| n > 16) && in_place > 0, "{checked:?}, {in_place} in place");
}

#[test]
#[ignore = "a measure, on the card's own driver"]
fn what_a_bind_of_a_standing_list_costs_each_way() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_a_bind_of_a_standing_list_costs_each_way", false);
    }
    const BINDS: usize = 200;
    let (title, _objects) = Title::new(0x0F0F_1234_ABCD_9876, 1024, 200);
    let mut dice = Dice(0x1357_9BDF_0246_8ACE);
    let layouts = vec![Layout::of(&title, &mut dice, 0)];
    let entries: Vec<_> = layouts[0].entries.iter().copied().filter(|&(k, _)| is_streamed(title.view(k).as_ref())).collect();
    let tables = Tables { title, layouts, kept: Vec::new() };
    tables.settle();
    let named: Vec<Named> = (0..BINDS).map(|_| Named::some(&mut dice, &entries)).collect();
    let asked = named.iter().map(|n| n.named.iter().flatten().count() + n.picks.len()).sum::<usize>() as f64 / BINDS as f64;
    let mut times = [const { Vec::new() }; 2];
    for round in 0..400 {
        for way in [round % 2, 1 - round % 2] {
            let mut side = Side::new(&title, way == 0);
            side.set_table(&title, 0, title.at(0), Some(tables.layouts[0].at));
            side.bind(&title, 0, Reads { bits: &[], picks: &[], whole: true });
            let started = Instant::now();
            for named in &named {
                side.bind(&title, 0, named.reads());
            }
            times[way].push(started.elapsed().as_nanos() as f64 / BINDS as f64);
            side.end();
        }
        crate::submission::frame::begun_for_test(1);
    }
    let [again, once] = times.map(|mut times| {
        times.sort_unstable_by(f64::total_cmp);
        times[times.len() / 2]
    });
    println!(
        "a bind of a standing list whose stage reads {asked:.1} streamed textures: {again:.0} ns when they are asked for at \
         every bind, {once:.0} ns when once by each list"
    );
}

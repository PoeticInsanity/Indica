// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use coroq_shader::emit::{
    PROMOTED_CBV_BASE, PROMOTED_SRV_BASE, SLOT_SHIFTS, SLOT_TABLES, SLOT_VIEW_ADDRESSES, USER_PROMOTED_SRV_SHIFTS,
    USER_VIEW_BIAS, UserData,
};
use coroq_shader::{HwStage, RootType, UsedResource};

use super::super::super::super::super::title_for_test::Differences;
use super::super::super::super::super::title_for_test::calls::{self, Call, Follow};
use super::*;
use crate::host::InScratch;
use crate::pipeline::Shader;
use crate::pipeline::host::GraphicsState;

const WORDS: u8 = ROOTS + 1;
const VIEWS: [u8; 3] = [ROOTS + 2, ROOTS + 3, ROOTS + 4];
const NOBODY_FILLED: Bound = Bound { first: 2 * TABLES + 1, layout: None };

struct Program {
    this: usize,
    compute: bool,
}

type Known = Option<Vec<(u8, u32)>>;

fn listed(slot: u8, entry: u32, kind: ResourceType, number: usize) -> UsedResource {
    UsedResource {
        kind,
        root: RootType::Table,
        table_offset_dwords: entry * 8,
        lower_bound: number as u32,
        stride: 0,
        dwords: 8,
        user_data: 0,
        slot,
    }
}

fn stage(kind: HwStage, tables: &Tables, dice: &mut Dice, known: bool) -> (HostShader, Vec<UsedResource>, Known) {
    let mut host = HostShader { stage: kind, dxil: b"a program of the test".to_vec(), ..shader(!dice.one_in(3)) };
    let mut words: Vec<(u8, RootType, u32)> = (0..dice.below(5)).map(|k| (WORDS, RootType::Constants, k)).collect();
    let (mut used, mut alone, mut together, mut register) = (Vec::new(), Vec::new(), Vec::new(), 0);
    let mut through_lists = Vec::new();
    for root in 0..ROOTS {
        if !dice.one_in(3) {
            continue;
        }
        let bound = tables.table_for(dice);
        let before = used.len();
        let promoted_alone = known && dice.one_in(3);
        for &(k, kind) in tables.entries(bound) {
            let promoted = host.promoted_cbvs.len() + host.promoted_srvs.len() + alone.len() + together.len();
            match (dice.below(12), kind) {
                (0..=4, _) if !promoted_alone => {
                    used.push(listed(root, k, kind, used.len()));
                    through_lists.push((root, k));
                }
                (5 | 6, ResourceType::Cbv) if host.promoted_cbvs.len() < 3 => {
                    host.promoted_cbvs.push((PROMOTED_CBV_BASE + host.promoted_cbvs.len() as u8, root, k));
                }
                (5, ResourceType::Srv) if host.promoted_srvs.len() < 2 => {
                    host.promoted_srvs.push((PROMOTED_SRV_BASE + host.promoted_srvs.len() as u8, root, k, 256));
                }
                (6, ResourceType::Srv) if alone.len() < 2 => {
                    alone.push((40 + alone.len() as u8, root, k, tables.title.asked_shape(dice, bound.first + k, kind)));
                }
                (7..=9, ResourceType::Srv) if together.len() < 10 => {
                    together.push((register, root, k, tables.title.asked_shape(dice, bound.first + k, kind)));
                    register += 1 + dice.below(2) as u8;
                }
                _ => {}
            }
            if known && host.promoted_cbvs.len() + host.promoted_srvs.len() + alone.len() + together.len() > promoted {
                used.push(listed(root, k, kind, used.len()));
            }
        }
        if used.len() > before {
            words.push((root, RootType::Table, 0));
        }
    }
    let [constants, read, written] = VIEWS;
    if !used.is_empty() {
        host.root_srvs.extend([SLOT_TABLES, SLOT_SHIFTS, SLOT_VIEW_ADDRESSES]);
    }
    if dice.one_in(2) {
        host.root_cbvs.push(constants);
    }
    if dice.one_in(2) {
        host.root_srvs.push(read);
        words.push((read, RootType::Other(USER_VIEW_BIAS), 0));
    }
    if kind != HwStage::Vs && dice.one_in(4) {
        host.root_uavs.push(written);
    }
    host.root_cbvs.extend(host.promoted_cbvs.iter().map(|p| p.0));
    host.root_srvs.extend(host.promoted_srvs.iter().map(|p| p.0));
    host.promoted_bundle = together.len() as u8;
    host.promoted_table_srvs = alone.into_iter().chain(together).collect();
    if host.has_promotions() {
        words.push((0, RootType::Other(USER_PROMOTED_SRV_SHIFTS), 0));
    }
    host.user_data = (0..).zip(words).map(|(index, (slot, root, dword))| UserData { index, slot, root, dword }).collect();
    let through_lists = (known && !dice.one_in(6)).then_some(through_lists);
    (host, used, through_lists)
}

impl Program {
    fn some(number: &mut u64, tables: &Tables, dice: &mut Dice, known: bool) -> Self {
        let compute = dice.one_in(3);
        let stages: &[(&'static str, HwStage)] =
            if compute { &[("compute", HwStage::Cs)] } else { &[("vertex", HwStage::Vs), ("pixel", HwStage::Ps)] };
        loop {
            let shaders = stages.iter().map(|&(name, kind)| {
                let (host, used, read) = stage(kind, tables, dice, known);
                let stores = !host.root_uavs.is_empty();
                *number += 0x0001_0001_0001;
                let shader = Shader::of_host_for_test(name, *number, host, used, stores);
                if let Some(read) = read { shader.that_reads_for_test(read) } else { shader }
            });
            let state = (!compute).then(|| Arc::new(GraphicsState::default()));
            if let Some(this) = Shader::pipeline_for_test(shaders.collect(), state) {
                return Program { this: this as usize, compute };
            }
        }
    }
}

struct Args {
    tables: [Bound; ROOTS as usize],
    views: [(u64, u64); 3],
    words: [u32; 8],
}

impl Args {
    fn some(tables: &Tables, dice: &mut Dice) -> Self {
        Args {
            tables: [(); ROOTS as usize].map(|()| tables.table_for(dice)),
            views: [0, 1, 2].map(|k| Self::view(tables, dice, k)),
            words: [(); 8].map(|()| dice.below(4)),
        }
    }

    fn view(tables: &Tables, dice: &mut Dice, k: usize) -> (u64, u64) {
        let within = if k == 0 { 0 } else { 4 * dice.below(6) };
        (tables.title.memory + u64::from(256 * dice.below(400) + within), 256 * u64::from(1 + dice.below(8)))
    }

    fn give_table(&self, side: &mut Side, tables: &Tables, compute: bool, root: u8) {
        let bound = self.tables[usize::from(root)];
        let at = tables.title.at(bound.first);
        if let Some(k) = bound.layout {
            filled(at, tables.layouts[k].at);
        }
        side.state.set_table(compute, root.into(), at);
    }

    fn give(&self, side: &mut Side, tables: &Tables, compute: bool) {
        (0..ROOTS).for_each(|root| self.give_table(side, tables, compute, root));
        for (slot, (address, size)) in VIEWS.into_iter().zip(self.views) {
            side.state.set_view(compute, slot.into(), address, size);
        }
        side.state.set_constants(compute, WORDS.into(), &self.words, 0);
    }

    fn change(&mut self, sides: &mut [Side; 2], tables: &Tables, compute: bool, dice: &mut Dice) {
        match dice.below(8) {
            0..=4 => {
                let root = dice.below(ROOTS.into()) as u8;
                self.tables[usize::from(root)] = match dice.below(24) {
                    0 => NOBODY_FILLED,
                    1..=5 => self.tables[usize::from(root)],
                    _ => tables.table_for(dice),
                };
                sides.iter_mut().for_each(|side| self.give_table(side, tables, compute, root));
            }
            5 => {
                let k = dice.below(3) as usize;
                self.views[k] = Self::view(tables, dice, k);
                let (address, size) = self.views[k];
                sides.iter_mut().for_each(|side| side.state.set_view(compute, VIEWS[k].into(), address, size));
            }
            _ => {
                let at = dice.below(8) as usize;
                self.words[at..].iter_mut().for_each(|word| *word = dice.below(4));
                sides.iter_mut().for_each(|side| side.state.set_constants(compute, WORDS.into(), &self.words[at..], at as u32));
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Told {
    Word(u32),
    At(&'static str, u64),
    Copied(&'static str, Vec<InScratch>),
    CopiedByTheCard(&'static str, Copy),
    View(Shown),
    Ready(Shown, Option<bool>),
    ItsOwn,
    Lists(Seen),
}

type Copy = [u64; 3];

impl Told {
    fn kind(&self) -> String {
        match self {
            Told::Word(_) => "a word".to_owned(),
            Told::At(kind, _) => format!("{kind} where they lie"),
            Told::Copied(kind, _) => format!("{kind} copied for the list"),
            Told::CopiedByTheCard(kind, _) => format!("{kind} copied by the card"),
            Told::View(_) => "a view".to_owned(),
            Told::Ready(_, ready) => format!("a view whose texture is left as it is read: {ready:?}"),
            Told::ItsOwn => "a view of its own".to_owned(),
            Told::Lists(_) => "the lists of the tables".to_owned(),
        }
    }

    fn compared(&self, now: Option<&Told>, differences: &mut Differences, of: &Compared, at: impl Fn() -> String) {
        match (self, now) {
            (was, Some(is)) if was == is => {}
            (Told::Ready(was, _), Some(Told::Ready(is, Some(true)))) if was == is => {}
            (Told::CopiedByTheCard(was, copy), Some(Told::Copied(is, words)))
                if was == is && !of.drawn.asked_alike && of.drawn.are_the_same_bytes(*copy, words) => {}
            (Told::Lists(was), Some(Told::Lists(is))) => {
                for key in was.keys().chain(is.keys().filter(|key| !was.contains_key(key))) {
                    let (was, is) = (was.get(key), is.get(key));
                    if was != is && !of.shows_a_newer_texture(*key, was, is) {
                        differences.note("an entry of a table's list".to_owned(), || format!("{}, entry {key:?}: {was:?}, now {is:?}: {}", at(), of.entry(*key)));
                    }
                }
            }
            (was, is) => {
                let what = format!("{}, now {}", was.kind(), is.map_or("nothing".to_owned(), Told::kind));
                differences.note(what, || format!("{}: {was:?}, now {is:?}", at()));
            }
        }
    }
}

struct Compared<'a> {
    drawn: &'a Drawn,
    tables: &'a Tables,
    compute: bool,
}

impl Compared<'_> {
    fn shows_a_newer_texture(&self, (slot, entry): (u8, u32), was: Option<&(Shown, u32)>, is: Option<&(Shown, u32)>) -> bool {
        let texture = |seen: Option<&(Shown, u32)>| match seen?.0.0? {
            (ledger::Written::Read(object, view), ..) if object != 0 => Some((object, view)),
            _ => None,
        };
        let (Some((was, before)), Some((is, now))) = (texture(was), texture(is)) else { return false };
        let first = self.drawn.args[usize::from(self.compute)].tables[usize::from(slot)].first;
        before == now && self.tables.title.shows_a_newer(first + entry, was, is)
    }

    fn entry(&self, (slot, entry): (u8, u32)) -> String {
        let bound = self.drawn.args[usize::from(self.compute)].tables[usize::from(slot)];
        let lists = self.drawn.sides.each_ref().map(|side| side.list_told(self.compute, slot));
        format!("{bound:?}: {:?}; {lists:#?}", self.tables.title.view(bound.first + entry))
    }
}

fn through_a_register((written, word): Shown) -> Shown {
    (written.map(|(written, ..)| (written, 0, 0)), word)
}

impl Side {
    fn is_ready(&self, shown: &Shown) -> Option<bool> {
        const READ: u32 = 0xC0;
        let Some((ledger::Written::Read(object, _), ..)) = shown.0 else { return None };
        let last = if object == 0 { None } else { self.list.last_use_for_test(ledger::object(object)) };
        last.map(|last| last & READ != 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn told(
        &mut self,
        tables: &Tables,
        args: &Args,
        program: &Program,
        drawn: &calls::Shown,
        copies: &BTreeMap<u64, Copy>,
        given: &mut Vec<Read>,
        asked_alike: bool,
    ) -> BTreeMap<(u32, u32), Told> {
        const WORDS_READ: usize = 64;
        let title = &tables.title;
        let host = title::heap(title.heap as This).host().expect("a view heap");
        let (first, next) = (host.gpu_handle(0).ptr, host.gpu_handle(1).ptr);
        let slot_at = |param: u32| {
            let &(kind, handle) = drawn.views.get(&param).expect("an argument of the program");
            assert_eq!((kind, (handle - first) % (next - first)), ("table", 0));
            ((handle - first) / (next - first)) as u32
        };
        let pipeline = crate::pipeline::host_pipeline(program.this as This).expect("a host pipeline");
        let mut told = BTreeMap::new();
        for stage in &pipeline.stages {
            let mut offsets = Vec::new();
            if let Some((param, _)) = stage.user_data {
                for u in &stage.translated().host.user_data {
                    let word = drawn.words[&(param, u.index)];
                    match u.root {
                        RootType::Table => offsets.push((u.slot, word)),
                        _ => assert!(told.insert((param, u.index), Told::Word(word)).is_none()),
                    }
                }
            }
            if let Some(&(_, param)) = stage.root_srvs.iter().find(|&&(slot, _)| slot == SLOT_TABLES) {
                let lists = (drawn.views[&param].1, offsets);
                let plans = (program.compute, &stage.plan.tables[..], stage.translated().lists_read());
                let seen = self.read(tables, &args.tables, plans, lists, given);
                told.insert((param, 0), Told::Lists(seen));
            }
            let singles = stage.promoted_table_srvs.iter().map(|&(_, table, entry, shape, param)| (param, 1, vec![(0, table, entry, shape)]));
            let bundle = stage.promoted_bundle.iter().map(|plan| {
                (plan.param, plan.count, plan.entries.iter().map(|&(at, _, table, entry, shape)| (at, table, entry, shape)).collect())
            });
            for (param, count, entries) in singles.chain(bundle) {
                for k in 0..count {
                    let entry = entries.iter().find(|entry| entry.0 == k);
                    let its_own = entry.is_some_and(|&(_, table, entry, shape)| {
                        title.makes_its_own(args.tables[usize::from(table)].first + entry, shape)
                    });
                    let shown = through_a_register(self.shown(title, slot_at(param) + u32::from(k)));
                    let ready = if asked_alike { None } else { self.is_ready(&shown) };
                    told.insert((param, k.into()), if its_own { Told::ItsOwn } else { Told::Ready(shown, ready) });
                }
            }
        }
        for (&param, &(kind, value)) in &drawn.views {
            if !told.contains_key(&(param, 0)) {
                let at = match kind {
                    "table" => Told::View(through_a_register(self.shown(title, slot_at(param)))),
                    _ => match (copies.get(&value), self.list.scratch_for_test(value, WORDS_READ)) {
                        (Some(&copy), _) => Told::CopiedByTheCard(kind, copy),
                        (None, Some(words)) => Told::Copied(kind, words),
                        (None, None) => Told::At(kind, value),
                    },
                };
                told.insert((param, 0), at);
            }
        }
        told
    }
}

#[derive(Debug, Default)]
struct Counted {
    drawn: u64,
    dropped: u64,
    arguments: u64,
    entries: u64,
    their_own: u64,
    copied: [u64; 2],
    recorded: [u64; 2],
}

struct Drawn {
    ways: [Way; 2],
    asked_alike: bool,
    sides: [Side; 2],
    follow: [Follow; 2],
    copies: [BTreeMap<u64, Copy>; 2],
    given: [Vec<Read>; 2],
    args: [Args; 2],
}

fn is_a_draw(shown: &calls::Shown) -> bool {
    matches!(shown.ran, Some(Call::Ran("draw" | "dispatch", _)))
}

fn is_an_argument(call: &Call) -> bool {
    !matches!(call, Call::Heaps(_) | Call::Order(_) | Call::Ran(..) | Call::Closed)
}

fn copy_of(call: &Call) -> Option<(u64, Copy)> {
    let Call::Ran("copy", said) = call else { return None };
    let [to, at, from, first, bytes] = std::array::from_fn(|k| said[k]);
    let to = to as *mut std::ffi::c_void;
    let to = unsafe { ID3D12Resource::from_raw_borrowed(&to) }.expect("a buffer");
    Some((unsafe { to.GetGPUVirtualAddress() } + at, [from, first, bytes]))
}

fn its_list(side: &Side) -> usize {
    side.list.list.lists_for_test()[0].expect("a list")
}

impl Drawn {
    fn new(tables: &Tables, dice: &mut Dice, ways: [Way; 2], known: bool) -> Self {
        let mut sides = [(); 2].map(|()| Side::new(&tables.title, false));
        sides[0].state.sent.one_by_one_for_test();
        sides[1].moves_to_a_room(&tables.title);
        let args = [(); 2].map(|()| Args::some(tables, dice));
        let asked_alike = !known || !ways[0].whole;
        let mut drawn =
            Drawn { ways, asked_alike, sides, follow: Default::default(), copies: Default::default(), given: Default::default(), args };
        drawn.give(tables);
        drawn
    }

    fn give(&mut self, tables: &Tables) {
        for side in &mut self.sides {
            for (compute, args) in [false, true].into_iter().zip(&self.args) {
                args.give(side, tables, compute);
            }
        }
    }

    fn draw(
        &mut self,
        program: &Program,
        tables: &Tables,
        dice: &mut Dice,
        what: &str,
        counted: &mut Counted,
        differences: &mut Differences,
    ) -> [Vec<Call>; 2] {
        let mut between = self.sides.iter().flat_map(|side| calls::taken_of(its_list(side)));
        assert!(!between.any(|call| is_an_argument(&call)), "{what}: arguments recorded between two draws");
        let first = dice.below(2) as usize;
        let (mut told, mut orders) = ([const { None }; 2], [const { Vec::new() }; 2]);
        for way in [first, 1 - first] {
            self.ways[way].goes();
            let side = &mut self.sides[way];
            side.drawn_from = side.list.write_mark().0;
            side.state.set_pipeline(program.this as This);
            if program.compute {
                side.state.dispatch(&side.list, 1, 2, 3, false);
            } else {
                side.state.draw(&side.list, 3, 1, 0, 0);
            }
            let made = calls::taken_of(its_list(side));
            counted.recorded[way] += made.iter().filter(|call| is_an_argument(call)).count() as u64;
            self.copies[way].extend(made.iter().filter_map(copy_of));
            let ran = self.follow[way].shown(&made).pop().filter(is_a_draw);
            told[way] = ran.map(|drawn| {
                let args = &self.args[usize::from(program.compute)];
                let told = side.told(tables, args, program, &drawn, &self.copies[way], &mut self.given[way], self.asked_alike);
                ((drawn.ran, drawn.heaps, drawn.pipeline, drawn.root), told)
            });
            orders[way].extend(made.into_iter().filter(|call| matches!(call, Call::Order(_))));
        }
        let [Some(before), Some(now)] = &told else {
            assert!(told.iter().all(Option::is_none), "{what}: only one way drew");
            counted.dropped += 1;
            return orders;
        };
        assert_eq!(before.0, now.0, "{what}: another draw, heap, pipeline or root signature");
        let of = Compared { drawn: self, tables, compute: program.compute };
        for (at, was) in &before.1 {
            was.compared(now.1.get(at), differences, &of, || format!("{what}, asked alike {}, argument {at:?}", self.asked_alike));
            match was {
                Told::Lists(seen) => counted.entries += seen.len() as u64,
                Told::ItsOwn => counted.their_own += 1,
                _ => counted.arguments += 1,
            }
            counted.copied[0] += u64::from(matches!(was, Told::Copied(..)));
            counted.copied[1] += u64::from(matches!(was, Told::CopiedByTheCard(..)));
        }
        assert_eq!(before.1.len(), now.1.len(), "{what}: more arguments");
        counted.drawn += 1;
        orders
    }

    fn are_the_same_bytes(&self, [from, first, bytes]: Copy, words: &[InScratch]) -> bool {
        let Some(&InScratch::Of(at)) = words.first() else { return false };
        let (copied, past) = words.split_at(words.len().min(bytes as usize / 4));
        let as_they_lie = (0..).zip(copied).all(|(k, word)| *word == InScratch::Of(at + 4 * k))
            && past.iter().all(|word| *word == InScratch::Is(0));
        let copy = crate::memory::shadow::find(at as u64, bytes)
            .is_some_and(|shadow| shadow.buffer.as_raw() as u64 == from && shadow.offset(at as u64) == first);
        let [before, now] = self.sides.each_ref().map(|side| side.list.defers_gpu_write(at, bytes as usize));
        as_they_lie && copy && before && !now
    }

    fn change(&mut self, tables: &Tables, dice: &mut Dice) {
        for _ in 0..dice.below(4) {
            let compute = dice.one_in(3);
            self.args[usize::from(compute)].change(&mut self.sides, tables, compute, dice);
        }
    }

    fn compare(&self, what: &str) {
        let [before, now] = self.sides.each_ref().map(Side::asked);
        if self.asked_alike {
            assert_eq!(before, now, "{what}: the two ways asked their lists for other work");
        } else {
            let less = now.textures.keys().all(|copy| before.textures.contains_key(copy))
                && now.refreshed.is_subset(&before.refreshed)
                && now.held.is_subset(&before.held)
                && now.open.is_subset(&before.open);
            assert!(less, "{what}: lists of what is read asked for more: {now:?}, whole lists asked for {before:?}");
        }
        self.stands(what);
    }

    fn stands(&self, what: &str) {
        for side in &self.sides {
            let stands = side.given.iter().all(|&(at, was)| ledger::written(at) == Some(was) && was.stands());
            assert!(stands, "{what}: a view a live list names is gone");
        }
        assert!(self.given.iter().flatten().all(Read::stands), "{what}: the words of a list changed after its draw");
    }

    fn again(&mut self, tables: &Tables, dice: &mut Dice) {
        self.given.iter_mut().for_each(Vec::clear);
        self.copies = Default::default();
        self.follow = Default::default();
        self.sides.iter_mut().for_each(|side| side.opened_again(&tables.title));
        self.args = [(); 2].map(|()| Args::some(tables, dice));
        self.give(tables);
    }
}

fn some_programs(known: bool) -> (Tables, Objects, Vec<Program>, Dice) {
    unsafe { std::env::set_var("COROQ_DEFERRED_RECORD", "0") };
    stage::LEFT_OUT_ONE_IN.store(5, std::sync::atomic::Ordering::Relaxed);
    on_warp();
    calls::keep();
    calls::make_any_pipeline();
    let (title, mut objects) = Title::fed(0x5BE0_CD19_137E_2179, 96, 24);
    half_floats(&title, &mut objects);
    let mut dice = Dice(0x510E_527F_ADE6_82D1);
    let kept = keep_some_tables(&title, &mut dice);
    let layouts = (0..8).map(|k| Layout::of(&title, &mut dice, 2 * (k % 4))).collect();
    let tables = Tables { title, layouts, kept };
    tables.settle();
    let mut number = 0x5000_0000_0000_0000;
    let programs = (0..32).map(|_| Program::some(&mut number, &tables, &mut dice, known)).collect();
    (tables, objects, programs, dice)
}

#[test]
fn a_draw_is_given_the_same_with_every_switch_off() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_draw_is_given_the_same_with_every_switch_off", true);
    }
    draws_are_given_the_same([[BEFORE, NOW]; 3], false);
}

#[test]
fn a_draw_is_given_the_same_by_lists_of_what_its_program_reads_there() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_draw_is_given_the_same_by_lists_of_what_its_program_reads_there",
            true,
        );
    }
    let [as_before, read_alone] = [Way { whole: true, ..NOW }, Way { made_whole: true, ..NOW }];
    draws_are_given_the_same([[as_before, NOW], [read_alone, NOW], [read_alone, NOW]], true);
    let [none, made, added] = [N::Unlisted, N::ByNeed, N::AddedByNeed].map(counted_for_test);
    println!("{none} tables without a list, {made} lists made of what is read, {added} entries added to them later");
    assert_eq!(none > 2_000 && made > 5_000 && added > 5_000, lists_as_read());
}

fn draws_are_given_the_same(ways: [[Way; 2]; 3], known: bool) {
    let (tables, mut objects, programs, mut dice) = some_programs(known);
    let title = &tables.title;
    let mut all = ways.map(|ways| Drawn::new(&tables, &mut dice, ways, known));
    let (mut counted, mut differences) = (Counted::default(), Differences::default());
    for step in 0..30_000 {
        let what = format!("step {step}");
        let k = dice.below(3) as usize;
        match dice.below(100) {
            0..=79 => {
                let program = &programs[dice.below(32) as usize];
                let [before, now] = all[k].draw(program, &tables, &mut dice, &what, &mut counted, &mut differences);
                if before != now && all[k].asked_alike {
                    differences.note("other barriers".to_owned(), || format!("{what}: {before:?}, now {now:?}"));
                }
                all[k].change(&tables, &mut dice);
            }
            80..=84 if !known => title.stream_some(&mut objects),
            80..=84 => {
                if title.stream_some_then_show_it(&mut objects) {
                    tables.kept_ones_written();
                    all.iter_mut().for_each(|drawn| drawn.give(&tables));
                }
            }
            85 | 86 => {
                title.describe_some(&mut objects);
                half_floats(&title, &mut objects);
                tables.settle();
                title.describe_placed_again();
                tables.kept_ones_written();
                all.iter_mut().for_each(|drawn| drawn.give(&tables));
            }
            87..=90 => all[k].sides.iter().for_each(|side| side.list.defer(|| {})),
            91..=93 => {
                let (object, desc) = dice.of(&objects.all);
                if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER {
                    let state = dice.of(&[0x4, 0x400, 0x800]);
                    all[k].sides.iter().for_each(|side| crate::submission::list::uses(&side.list, object as This, state));
                }
            }
            94 | 95 => {
                crate::submission::frame::begun_for_test(if dice.one_in(6) { 40 } else { 1 });
                stage::sweep();
            }
            96 | 97 => title.tell_a_change(&mut objects),
            _ => {
                all[k].compare(&what);
                all[k].again(&tables, &mut dice);
            }
        }
    }
    all.iter().for_each(|drawn| drawn.compare("the end"));
    println!("{counted:?}; {} host objects ended, {} lists landed", ledger::ended(), rooms::landed());
    differences.told("before, now");
    assert!(differences.none());
    let Counted { drawn, dropped, arguments, entries, recorded, .. } = counted;
    assert!(drawn > 10_000 && dropped > 100 && arguments > 5 * drawn && entries > 5 * drawn);
    assert!(recorded[1] <= recorded[0] && rooms::landed() > 100);
    all.iter_mut().for_each(|drawn| drawn.sides.iter_mut().for_each(Side::end));
}

#[test]
fn draws_of_several_threads_are_given_the_same_with_every_switch_off() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "draws_of_several_threads_are_given_the_same_with_every_switch_off",
            true,
        );
    }
    let (tables, mut objects, programs, _) = some_programs(false);
    let one = |thread: u64| {
        let mut dice = Dice(0x6A09_E667_F3BC_C909 ^ (thread + 1) * 0x0101_0101_0101_0101);
        let mut drawn = Drawn::new(&tables, &mut dice, [BEFORE, NOW], false);
        let (mut counted, mut differences) = (Counted::default(), Differences::default());
        for step in 0..6_000 {
            let what = format!("thread {thread}, step {step}");
            match dice.below(100) {
                0..=91 => {
                    let program = &programs[dice.below(32) as usize];
                    drawn.draw(program, &tables, &mut dice, &what, &mut counted, &mut differences);
                    drawn.change(&tables, &mut dice);
                }
                92..=95 => drawn.sides.iter().for_each(|side| side.list.defer(|| {})),
                _ => {
                    drawn.stands(&what);
                    drawn.again(&tables, &mut dice);
                }
            }
        }
        drawn.stands("the end");
        drawn.sides.iter_mut().for_each(Side::end);
        (counted, differences)
    };
    let counted: Vec<(Counted, Differences)> = std::thread::scope(|threads| {
        let place = || std::thread::Builder::new().stack_size(64 << 20);
        let drawing: Vec<_> =
            (0..6).map(|k| place().spawn_scoped(threads, { let one = &one; move || one(k) }).expect("a thread")).collect();
        while !drawing.iter().all(|thread| thread.is_finished()) {
            crate::submission::frame::begun_for_test(if objects.dice.one_in(6) { 40 } else { 1 });
            stage::sweep();
            tables.title.tell_a_change(&mut objects);
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        drawing.into_iter().map(|thread| thread.join().expect("the draws of a thread")).collect()
    });
    counted.iter().for_each(|(counted, _)| println!("{counted:?}"));
    println!("{} host objects ended", ledger::ended());
    (0..).zip(&counted).for_each(|(k, (_, differences))| differences.told(&format!("thread {k}, before, now")));
    assert!(counted.iter().all(|(_, differences)| differences.none()));
    assert!(counted.iter().all(|(of, _)| of.drawn > 2_000 && of.arguments > 5 * of.drawn && of.entries > 5 * of.drawn));
}

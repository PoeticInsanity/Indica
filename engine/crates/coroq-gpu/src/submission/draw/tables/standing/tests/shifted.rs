// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use coroq_shader::emit::{BYTES_IN_HEAP, CONSTANTS_IN_HEAP, HostShader, SHIFT_PACK_SHIFT, TABLE_SLOT_MASK};
use coroq_shader::resource::RootIndexedView;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R16G16B16A16_FLOAT;
use windows::core::Interface;

use super::super::super::super::entries::at_once::{ASKED_APART, ONE_AFTER_THE_OTHER};
use super::super::super::super::memo::COUNTED_BY_EACH_DRAW;
use super::super::super::super::promoted::GIVEN_AT_ONCE;
use super::super::super::list_reads::{MADE_WHOLE, WHOLE};
use super::super::super::one_pass::IN_ONE_PASS;
use super::super::super::packed_shifts::READ_AT_A_BIND;
use super::super::super::room::ONE_BY_ONE;
use super::super::super::straight::STEP_BY_STEP;
use super::*;
use crate::submission::descriptor::host::by_register;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    read_at_a_bind: bool,
    one_by_one: bool,
    one_after_the_other: bool,
    asked_apart: bool,
    step_by_step: bool,
    in_a_room: bool,
    counted_by_each: bool,
    noted: bool,
    whole: bool,
    made_whole: bool,
    one_pass: bool,
    at_once: bool,
    by_turns: bool,
}

const NOW: Way = Way {
    read_at_a_bind: false,
    one_by_one: false,
    one_after_the_other: false,
    asked_apart: false,
    step_by_step: false,
    in_a_room: false,
    counted_by_each: false,
    noted: false,
    whole: false,
    made_whole: false,
    one_pass: false,
    at_once: false,
    by_turns: false,
};
const PASS: Way = Way { one_pass: true, ..NOW };
const BEFORE: Way = Way {
    read_at_a_bind: true,
    one_by_one: true,
    one_after_the_other: true,
    asked_apart: true,
    step_by_step: true,
    in_a_room: false,
    counted_by_each: true,
    noted: true,
    whole: true,
    made_whole: false,
    one_pass: false,
    at_once: false,
    by_turns: false,
};

mod bound;
mod counters;

impl Way {
    fn goes(self) {
        STREAMED_ASKED_AGAIN.set(false);
        READ_AT_A_BIND.set(self.read_at_a_bind);
        ONE_BY_ONE.set(self.one_by_one);
        ONE_AFTER_THE_OTHER.set(self.one_after_the_other);
        ASKED_APART.set(self.asked_apart);
        STEP_BY_STEP.set(self.step_by_step);
        COUNTED_BY_EACH_DRAW.set(self.counted_by_each);
        by_register::NOTED.set(self.noted);
        WHOLE.set(self.whole);
        MADE_WHOLE.set(self.made_whole);
        IN_ONE_PASS.set(self.one_pass);
        GIVEN_AT_ONCE.set(self.at_once);
    }
}

struct Stage {
    host: HostShader,
    tables: Vec<TablePlan>,
    read: Option<(ListReads, Vec<TablePlan>)>,
    counters: Option<Counters>,
}

fn shader(packed_shifts: bool) -> HostShader {
    HostShader {
        stage: coroq_shader::HwStage::Ps,
        dxil: Vec::new(),
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        direct_cbvs: Vec::new(),
        promoted_cbvs: Vec::new(),
        promoted_srvs: Vec::new(),
        promoted_table_srvs: Vec::new(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: Vec::new(),
        raw_uav_shift_base: 0,
        packed_shifts,
    }
}

fn read_table(slot: u8, named: Named) -> TablePlan {
    TablePlan {
        slot,
        used: Vec::new(),
        named: named.named,
        named_bits: named.bits,
        indexed: Vec::new(),
        halves: named.picks,
        half_dwords: Vec::new(),
        slot_bits: Vec::new(),
        every_slot: false,
        #[cfg(feature = "diagnostics")]
        constant_reads: Vec::new(),
        direct: Vec::new(),
    }
}

impl Stage {
    fn some(dice: &mut Dice, tables: &Tables, bound: &[Bound]) -> Self {
        let mut roots: Vec<u8> = (0..ROOTS).filter(|_| dice.one_in(3)).collect();
        if roots.is_empty() {
            roots.push(dice.below(ROOTS.into()) as u8);
        }
        let read = |root: u8, dice: &mut Dice| {
            let mut named = Named::some(dice, tables.entries(bound[usize::from(root)]));
            if dice.one_in(8) {
                let past = named.named.len() + dice.below(30) as usize;
                named.named.resize(past + 1, None);
                named.named[past] = Some(ResourceType::Srv);
                named.bits.resize((past + 1).div_ceil(64), 0);
                named.bits[past / 64] |= 1 << (past % 64);
            }
            let mut plan = read_table(root, named);
            if dice.one_in(3) {
                let picks = std::mem::take(&mut plan.halves);
                plan.indexed = picks.iter().map(|&k| picked(root, k)).collect();
            } else if dice.one_in(2) {
                plan.half_dwords = plan.halves.iter().map(|k| k * 8).collect();
            }
            if dice.one_in(4) {
                plan.slot_bits = plan.named_bits.iter().map(|bits| bits & dice.roll()).collect();
            }
            plan.every_slot = dice.one_in(16);
            plan
        };
        let tables = roots.into_iter().map(|root| read(root, dice)).collect();
        Stage::of(shader(!dice.one_in(5)), tables)
    }

    fn of(host: HostShader, tables: Vec<TablePlan>) -> Self {
        Stage { host, tables, read: None, counters: None }
    }

    fn that_reads(mut self, mut read: impl FnMut(u8, u32) -> bool) -> Self {
        let mut entries = Vec::new();
        let mut alone = Vec::new();
        for plan in &mut self.tables {
            (plan.halves, plan.indexed, plan.half_dwords) = (Vec::new(), Vec::new(), Vec::new());
            let of = |k: usize| plan.named[k].filter(|_| read(plan.slot, k as u32));
            let named: Vec<Option<ResourceType>> = (0..plan.named.len()).map(of).collect();
            let mut bits = vec![0; plan.named_bits.len()];
            for k in (0..named.len()).filter(|&k| named[k].is_some()) {
                bits[k / 64] |= 1 << (k % 64);
                entries.push((plan.slot, k as u32));
            }
            let slot_bits = plan.slot_bits.clone();
            alone.push(TablePlan { slot_bits, every_slot: plan.every_slot, ..read_table(plan.slot, Named { named, bits, picks: Vec::new() }) });
        }
        self.read = Some((ListReads::of(entries), alone));
        self
    }

    fn that_reads_some(self, dice: &mut Dice) -> Self {
        if dice.one_in(6) {
            return self;
        }
        let of_table = [(); ROOTS as usize].map(|()| dice.below(4));
        self.that_reads(|slot, _| match of_table[usize::from(slot)] {
            0 => false,
            1 => true,
            _ => dice.one_in(3),
        })
    }

    fn reads(&self) -> Option<&ListReads> {
        self.read.as_ref().map(|(reads, _)| reads)
    }
}

fn picked(root: u8, entry: u32) -> RootIndexedView {
    RootIndexedView { table_slot: root, constant_slot: ROOTS + 1, constant_dword: 0, byte_offset: entry * 32, shift: 0 }
}

type Seen = BTreeMap<(u8, u32), (Shown, u32)>;

struct Read {
    chunk: ID3D12Resource,
    dword: u32,
    words: Vec<(u32, u32)>,
}

impl Read {
    fn now(chunk: &ID3D12Resource, dword: u32, count: usize) -> Vec<u32> {
        let mut memory = std::ptr::null_mut();
        unsafe {
            chunk.Map(0, None, Some(&mut memory)).expect("a chunk in reach");
            let words = std::slice::from_raw_parts(memory.cast::<u32>().add(dword as usize), count).to_vec();
            chunk.Unmap(0, None);
            words
        }
    }

    fn stands(&self) -> bool {
        let words = Self::now(&self.chunk, self.dword, self.words.last().map_or(0, |&(k, _)| k as usize + 1));
        self.words.iter().all(|&(k, word)| words[k as usize] == word)
    }
}

impl Side {
    fn lists(&mut self, stage: &Stage, way: Way) -> (u64, Vec<(u8, u32)>) {
        way.goes();
        let (tables, reads) = match &stage.read {
            Some((_, alone)) if way.whole => (alone, None),
            read => (&stage.tables, read.as_ref().map(|(reads, _)| reads)),
        };
        let program = Program {
            host: &stage.host,
            tables,
            reads,
            way: super::super::super::Way { as_read: true, one_pass: way.one_pass },
            counters: stage.counters,
            direct_rows: false,
            #[cfg(feature = "diagnostics")]
            translated: None,
        };
        self.drawn_from = self.list.write_mark().0;
        let mut made = Vec::new();
        let handle = self.state.program_lists(&self.list, program, false, &mut made).expect("the lists of a program");
        (handle.ptr, made)
    }

    fn owes_what_it_holds(&self, compute: bool, slot: u8) {
        let SlotTable { described, .. } = self.state.table_slots[usize::from(compute)][usize::from(slot)];
        let at = if let Described::Persistent(i) = described { At::Persistent(i) } else { At::Slot(slot) };
        let Some(Built { made, partial, held, owing, owed, .. }) = self.state.built_at(compute, at) else { return };
        if *made && *partial {
            let owes: u32 = owing.iter().map(|bits| bits.count_ones()).sum();
            assert_eq!(owes, *owed, "a list of what is read miscounts what it owes");
            let holds = owing.iter().zip(held).all(|(owing, held)| owing & !held == 0);
            assert!(holds, "a list of what is read owes an entry it does not hold: {}", self.list_told(compute, slot));
        }
    }

    fn constants(&mut self, title: &Title, word: u32) -> Shown {
        let shown = self.shown(title, word);
        let Some((ledger::Written::Read(object @ 1.., Some(view)), ..)) = shown.0 else { return shown };
        let object = ledger::object(object) as *mut std::ffi::c_void;
        let buffer = unsafe { ID3D12Resource::from_raw_borrowed(&object) }.expect("a buffer");
        let at = unsafe { buffer.GetGPUVirtualAddress() } + 4 * (u64::from(view[4]) | u64::from(view[5]) << 32);
        let Some((from, fresh)) = self.list.filled_for_test(at, self.drawn_from) else { return shown };
        assert!(fresh, "a list reads the constants at {from:#x} as they were before the title wrote them");
        (Some((ledger::Written::Constant(from as u64, 4 * view[6]), 0, 0)), 0)
    }

    fn list_told(&self, compute: bool, slot: u8) -> String {
        let SlotTable { described, .. } = self.state.table_slots[usize::from(compute)][usize::from(slot)];
        let at = if let Described::Persistent(i) = described { At::Persistent(i) } else { At::Slot(slot) };
        let Some(Built { made, partial, held, filled, shifts, bytes, words, entries, counts, .. }) = self.state.built_at(compute, at)
        else {
            return format!("{described:?}, no list of its own");
        };
        let words: Vec<String> = words.iter().map(|word| format!("{word:x}")).collect();
        let entries: Vec<String> = entries.iter().map(|entry| format!("{entry:x}")).collect();
        let Counts { moved, buffers, textures, objects } = counts;
        format!(
            "{described:?}, made {made}, partial {partial}, held {held:x?}, filled {filled}, {shifts:?}, bytes {bytes:?}, counts {moved} \
             {buffers} {textures} {objects} (moved {}), words {words:?}, entries {entries:?}",
            stage::moved()
        )
    }

    fn seen(&mut self, tables: &Tables, bound: &[Bound], stage: &Stage, lists: (u64, Vec<(u8, u32)>), given: &mut Vec<Read>) -> Seen {
        self.read(tables, bound, (false, &stage.tables, stage.reads()), lists, given)
    }

    fn read(
        &mut self,
        tables: &Tables,
        bound: &[Bound],
        (compute, plans, reads): (bool, &[TablePlan], Option<&ListReads>),
        (handle, made): (u64, Vec<(u8, u32)>),
        given: &mut Vec<Read>,
    ) -> Seen {
        let title = &tables.title;
        let host = title::heap(title.heap as This).host().expect("a view heap");
        let mut views = self.state.list_views.iter();
        let chunk = views.find(|&(_, &view)| host.gpu_handle(view).ptr == handle).expect("the view of a chunk").0.1;
        let chunk = chunk as *mut std::ffi::c_void;
        let chunk = unsafe { ID3D12Resource::from_raw_borrowed(&chunk) }.expect("a chunk").clone();
        let mut seen = Seen::new();
        assert!(made.is_sorted_by_key(|(slot, _)| slot), "the tables of a program are told out of order: {made:?}");
        for (slot, bit) in made {
            let read = reads.map(|reads| reads.of_table(slot));
            let last = read.map(|bits| bits.last().map_or(0, |last| bits.len() as u32 * 64 - last.leading_zeros()));
            if last == Some(0) {
                continue;
            }
            self.owes_what_it_holds(compute, slot);
            assert_eq!(bit % 32, 0, "a table's list that does not begin at a word");
            let dword = bit / 32;
            let plan = plans.iter().find(|plan| plan.slot == slot).expect("a table of the program");
            let described = self.state.table_slots[usize::from(compute)][usize::from(slot)].described;
            let at = if let Described::Persistent(i) = described { At::Persistent(i) } else { At::Slot(slot) };
            let picked = plan.halves.iter().copied().chain(plan.indexed.iter().map(|index| index.byte_offset / 32));
            let every = picked.map(|k| k + 1).fold(plan.named.len() as u32, u32::max).max(self.state.built_at(compute, at).map_or(0, |built| built.count));
            let words = Read::now(&chunk, dword, last.unwrap_or(every) as usize);
            let words: Vec<(u32, u32)> =
                (0..).zip(words).filter(|&(k, _)| read.is_none_or(|bits| bits[k as usize / 64] & 1 << (k % 64) != 0)).collect();
            self.reads_the_fed_heap |= words.iter().any(|&(_, word)| word & (BYTES_IN_HEAP | CONSTANTS_IN_HEAP) != 0);
            let first = bound[usize::from(slot)].first;
            for &(k, word) in &words {
                let (slot_word, packed) = match word & BYTES_IN_HEAP {
                    0 => (word & TABLE_SLOT_MASK, word >> SHIFT_PACK_SHIFT),
                    _ => (word, 0),
                };
                let copied = first + k < title.slots
                    && word & BYTES_IN_HEAP == 0
                    && matches!(title.view(first + k), Some(View::Constant(..)));
                let shown = if copied { self.constants(title, slot_word) } else { self.shown(title, slot_word) };
                seen.insert((slot, k), (shown, packed));
            }
            given.push(Read { chunk: chunk.clone(), dword, words });
        }
        seen
    }
}

fn pair(tables: &Tables, dice: &mut Dice, ways: [Way; 2]) -> Pair {
    let mut pair = tables.pair(dice);
    for (side, way) in pair.sides.iter_mut().zip(ways) {
        side.asks_again = false;
        if way.in_a_room {
            side.moves_to_a_room(&tables.title);
        }
    }
    tables.fill(&mut pair, true);
    pair
}

fn read_and_written(title: &Title, objects: &mut Objects) {
    let dice = &mut objects.dice;
    let writable = |desc: &D3D12_RESOURCE_DESC| {
        desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER && desc.Flags == D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
    };
    let all: Vec<_> = objects.all.iter().copied().filter(|(_, desc)| writable(desc)).collect();
    for slot in (0..title.slots).filter(|_| dice.one_in(2)).collect::<Vec<_>>() {
        let (object, desc) = dice.of(&all);
        if dice.one_in(2) {
            title::create_uav(NOTHING, object as This, std::ptr::null(), &words(&texture_uav()), title.at(slot));
        } else {
            title::create_srv(NOTHING, object as This, &words(&texture_srv(dice, &desc)), title.at(slot));
        }
    }
}

fn half_floats(title: &Title, objects: &mut Objects) {
    let dice = &mut objects.dice;
    for slot in (0..title.slots).filter(|_| dice.one_in(12)).collect::<Vec<_>>() {
        let (object, desc) = dice.of(&objects.all);
        if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
            let mut view = buffer_srv(dice, BUFFER_BYTES);
            view.Format = DXGI_FORMAT_R16G16B16A16_FLOAT;
            view.Anonymous.Buffer = D3D12_BUFFER_SRV { FirstElement: dice.below(64).into(), NumElements: 64, ..Default::default() };
            title::create_srv(NOTHING, object as This, &words(&view), title.at(slot));
        }
    }
}

#[test]
fn a_list_written_with_its_shifts_reads_as_one_whose_shifts_are_read_at_every_bind() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_list_written_with_its_shifts_reads_as_one_whose_shifts_are_read_at_every_bind",
            true,
        );
    }
    let [copied, _] = programs_read_the_same([Way { read_at_a_bind: true, ..NOW }, NOW]);
    assert!(copied[1] < copied[0]);
}

#[test]
fn lists_put_in_a_room_of_the_draws_read_as_those_put_one_by_one() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "lists_put_in_a_room_of_the_draws_read_as_those_put_one_by_one",
            true,
        );
    }
    let [_, asked] = programs_read_the_same([Way { one_by_one: true, ..NOW }, NOW]);
    assert!(asked[1] * 4 < asked[0]);
}

#[test]
fn lists_whose_entries_are_named_at_once_read_as_those_named_one_after_the_other() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "lists_whose_entries_are_named_at_once_read_as_those_named_one_after_the_other",
            true,
        );
    }
    programs_read_the_same([Way { one_after_the_other: true, step_by_step: true, ..NOW }, Way { step_by_step: true, ..NOW }]);
    let [constants, places, named, first] =
        [N::OnceConstants, N::OncePlaces, N::OnceNamed, N::OnceFirst].map(counted_for_test);
    println!(
        "named at once: {constants} constants and {places} raw views in the fed heap, {named} shared views the list \
         had named, {first} it had not"
    );
    assert!([constants, places, named, first].iter().all(|&n| n > 2_000));
}

#[test]
fn lists_made_in_one_pass_read_as_those_looked_for_among_the_ones_made_before() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "lists_made_in_one_pass_read_as_those_looked_for_among_the_ones_made_before",
            true,
        );
    }
    programs_read_the_same([Way { step_by_step: true, ..NOW }, NOW]);
    let [straight, built, entries] = [N::Straight, N::BuiltTransient, N::Entries].map(counted_for_test);
    println!("{straight} lists made in one pass, of {built} made; {entries} entries in all");
    assert!(straight > 2_000);
}

#[test]
fn a_list_takes_up_no_slot_of_the_one_its_state_served_before() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_list_takes_up_no_slot_of_the_one_its_state_served_before",
            true,
        );
    }
    stage::LEFT_OUT_ONE_IN.store(2, std::sync::atomic::Ordering::Relaxed);
    on_warp();
    let (title, _objects) = Title::fed(0x5BE0_CD19_137E_2179, 96, 24);
    let layouts = vec![Layout::with(&title, 0, 40, 0..40)];
    let tables = Tables { title, layouts, kept: Vec::new() };
    tables.settle();
    let title = &tables.title;
    let layout = &tables.layouts[0];
    let stage = Stage::of(shader(true), vec![read_table(0, Named::every(&layout.entries))]);
    let mut side = Side::new(title, false);
    let firsts = [title.slots - 8, 0, 48, 0];
    let (mut own, mut straight, mut past) = (0, 0, 0);
    let mut shown: BTreeMap<u32, Seen> = BTreeMap::new();
    for list in 0..8 {
        for &first in &firsts[1 - list % 2..] {
            let before = counted_for_test(N::Straight);
            side.set_table(title, 0, title.at(first), Some(layout.at));
            let lists = side.lists(&stage, NOW);
            let seen = side.seen(&tables, &[Bound { first, layout: Some(0) }], &stage, lists, &mut Vec::new());
            let was = shown.entry(first).or_insert_with(|| seen.clone());
            assert_eq!(*was, seen, "list {list}: the table at {first} is not read as it was by the first list");
            let made_straight = counted_for_test(N::Straight) != before;
            (straight, past) = (straight + u64::from(made_straight), past + u64::from(!made_straight));
            assert_eq!(made_straight, first + 40 <= title.slots, "list {list}: the table at {first}");
            own += side.state.built_ref(false, At::Slot(0)).own.len();
        }
        let stands = side.given.iter().all(|&(at, was)| ledger::written(at) == Some(was) && was.stands());
        assert!(stands, "list {list}: a slot the list names was written again");
        side.opened_again(title);
    }
    println!("{own} slots of the lists' own in {straight} lists made in one pass, {past} tables that run past the heap");
    assert!(own as u64 > straight && past == 4);
}

#[test]
fn a_slot_a_list_made_for_itself_is_named_again_in_one_pass_until_a_view_moves() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_slot_a_list_made_for_itself_is_named_again_in_one_pass_until_a_view_moves",
            true,
        );
    }
    stage::LEFT_OUT_ONE_IN.store(2, std::sync::atomic::Ordering::Relaxed);
    on_warp();
    let (title, _objects) = Title::fed(0x5BE0_CD19_137E_2179, 96, 24);
    let layouts = vec![Layout::with(&title, 0, 40, 0..40)];
    let tables = Tables { title, layouts, kept: Vec::new() };
    tables.settle();
    let title = &tables.title;
    let layout = &tables.layouts[0];
    let stage = Stage::of(shader(true), vec![read_table(0, Named::every(&layout.entries))]).that_reads(|_, _| true);
    let null = title::heap(title.heap as This).host().expect("a view heap").title_null();
    let mut side = Side::new(title, false);
    side.set_table(title, 0, title.at(0), Some(layout.at));
    let mut slots_of_its_own = || {
        let lists = side.lists(&stage, PASS);
        let mut given = Vec::new();
        side.seen(&tables, &[Bound { first: 0, layout: Some(0) }], &stage, lists, &mut given);
        let words = given.remove(0).words.into_iter().filter(|(_, word)| word & (BYTES_IN_HEAP | CONSTANTS_IN_HEAP) == 0);
        let slots = words.map(|(k, word)| (k, word & TABLE_SLOT_MASK));
        slots.filter(|&(_, slot)| slot != null && stage::numbered(slot).is_none()).collect::<BTreeMap<_, _>>()
    };
    let named_again = |was: &BTreeMap<u32, u32>, now: &BTreeMap<u32, u32>| was.iter().filter(|(k, slot)| now.get(k) == Some(slot)).count();
    let mut was = slots_of_its_own();
    assert!(was.len() > 8);
    for _ in 0..8 {
        let now = slots_of_its_own();
        assert!(named_again(&was, &now) > was.len() / 2, "{was:?}, now {now:?}");
        let moved = stage::moved();
        stage::changed(0, u64::MAX);
        assert_ne!(stage::moved(), moved);
        was = slots_of_its_own();
        assert_eq!((was.len(), named_again(&now, &was)), (now.len(), 0), "{now:?}, now {was:?}");
    }
    side.end();
}

#[test]
fn the_lists_of_a_stage_are_put_together_wherever_they_lie() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "the_lists_of_a_stage_are_put_together_wherever_they_lie",
            true,
        );
    }
    lists_are_put_together(false);
}

#[test]
fn lists_put_together_are_added_to_where_they_lie_now() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "lists_put_together_are_added_to_where_they_lie_now", true);
    }
    lists_are_put_together(true);
}

fn lists_are_put_together(by_need: bool) {
    on_warp();
    let (title, _objects) = Title::fed(0x1F83_D9AB_FB41_BD6B, 1024, 24);
    let bound = [Bound { first: 0, layout: Some(0) }, Bound { first: 512, layout: Some(1) }];
    let wide = |k: usize, count: u32| Layout::with(&title, bound[k].first, count, (0..24).chain([count - 1]));
    let layouts = vec![wide(0, 700), wide(1, 500)];
    let tables = Tables { title, layouts, kept: Vec::new() };
    let title = &tables.title;
    let reads = |slots: &[u8]| {
        let read = |slot: u8| read_table(slot, Named::every(&tables.layouts[usize::from(slot)].entries));
        Stage::of(shader(true), slots.iter().map(|&slot| read(slot)).collect())
    };
    let mut side = Side::new(title, false);
    let started = Instant::now();
    let mut tried: BTreeMap<(u64, u64, bool), u32> = BTreeMap::new();
    while tried.keys().all(|&tried| tried != (4, 0, true)) && started.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(1));
        side.opened_again(title);
        for (slot, table) in (0..).zip(bound) {
            side.set_table(title, slot, title.at(table.first), Some(tables.layouts[usize::from(slot)].at));
        }
        let mut given = Vec::new();
        let mut read = |side: &mut Side, slots: &[u8]| {
            let stage = reads(slots);
            let stage = if by_need { stage.that_reads(|_, k| k % 3 == 0) } else { stage };
            let lists = side.lists(&stage, NOW);
            side.seen(&tables, &bound, &stage, lists, &mut given)
        };
        let mut apart = read(&mut side, &[0]);
        side.list.scratch(256 << 10).expect("the start of a second chunk");
        apart.extend(read(&mut side, &[1]));
        side.list.scratch((4 << 20) - (6 << 10)).expect("nearly all of a third chunk");
        let before = [N::Copied, N::BuiltTransient].map(counted_for_test);
        let together = read(&mut side, &[0, 1]);
        let [copied, built] = [N::Copied, N::BuiltTransient].map(counted_for_test);
        assert!(given.iter().all(Read::stands), "the words of a list changed after its bind");
        if by_need {
            let mut read = |way: Way| {
                let stage = reads(&[0, 1]).that_reads(|_, k| k % 3 != 1);
                let lists = side.lists(&stage, way);
                side.seen(&tables, &bound, &stage, lists, &mut given)
            };
            let added = counted_for_test(N::AddedByNeed);
            let [more, whole] = [NOW, Way { whole: true, ..NOW }].map(&mut read);
            assert_eq!(more, whole, "the lists do not hold what was added to them");
            assert!(together.iter().all(|(at, shown)| more.get(at) == Some(shown)) && more.len() > together.len());
            assert!(counted_for_test(N::AddedByNeed) > added, "nothing was added to the lists put together");
            let left = side.state.list_room.left_for_test();
            let (_, made) = side.lists(&reads(&[0, 1]).that_reads(|_, _| false), NOW);
            let now = side.state.list_room.left_for_test();
            assert_eq!((made, now), (vec![(0, 0), (1, 0)], left), "a program that reads nothing there is given a list");
            assert!(given.iter().all(Read::stands), "the words of a list changed after its bind");
        }
        *tried.entry((copied - before[0], built - before[1], together == apart)).or_default() += 1;
    }
    println!("(copies, lists made again meanwhile, read the same) and how often: {tried:?}");
    assert!(tried.contains_key(&(4, 0, true)), "the lists were never as far apart as they can be");
    side.end();
}

#[test]
fn lists_made_where_those_of_another_list_were_read_as_in_a_room_of_their_own() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "lists_made_where_those_of_another_list_were_read_as_in_a_room_of_their_own",
            true,
        );
    }
    programs_read_the_same([NOW, Way { in_a_room: true, ..NOW }]);
    println!("{} lists landed after they were recorded where others were", rooms::landed());
    assert!(rooms::landed() > 300);
}

#[test]
fn lists_of_what_a_program_reads_there_read_as_lists_of_the_whole_table() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "lists_of_what_a_program_reads_there_read_as_lists_of_the_whole_table",
            true,
        );
    }
    programs_that_read([Way { whole: true, ..NOW }, Way { in_a_room: true, ..NOW }], true);
    let [none, made, added] = [N::Unlisted, N::ByNeed, N::AddedByNeed].map(counted_for_test);
    println!("{none} tables without a list, {made} lists made of what is read, {added} entries added to them later");
    assert!(none > 2_000 && made > 5_000 && added > 5_000 && rooms::landed() > 300);
    #[cfg(feature = "diagnostics")]
    assert_eq!([N::OnceCompared, N::OnceDifferent].map(counted_for_test).map(|n| n > 0), [true, false]);
}

#[test]
fn lists_made_in_one_pass_over_what_a_program_reads_read_as_lists_of_the_whole_tables() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "lists_made_in_one_pass_over_what_a_program_reads_read_as_lists_of_the_whole_tables",
            true,
        );
    }
    programs_that_read([Way { whole: true, ..NOW }, Way { in_a_room: true, ..PASS }], true);
    let [passes, read, apart, unread, refused] =
        [N::Passes, N::PassRead, N::PassApart, N::PassUnread, N::PassRefused].map(counted_for_test);
    println!(
        "{passes} programs' lists made in one pass, {read} records read, {apart} of them by the steps of the others, \
         {unread} that no program reads there, {refused} programs left to the other way"
    );
    assert!(passes > 5_000 && read > 5_000 && apart > 1_000 && unread > 5_000 && refused > 1_000 && rooms::landed() > 300);
}

#[test]
fn a_texture_a_program_reads_and_writes_there_is_asked_for_in_the_order_of_the_whole_tables() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_texture_a_program_reads_and_writes_there_is_asked_for_in_the_order_of_the_whole_tables",
            true,
        );
    }
    on_warp();
    let (title, mut objects) = Title::fed(0x428A_2F98_D728_AE22, 64, 64);
    read_and_written(&title, &mut objects);
    let mut dice = Dice(0x7137_4491_23EF_65CD);
    let layouts = vec![Layout::with(&title, 0, 48, 0..48), Layout::with(&title, 8, 48, 0..48)];
    let tables = Tables { title, layouts, kept: Vec::new() };
    tables.settle();
    let title = &tables.title;
    let object_shown = |slot: u32| match title.view(slot) {
        Some(View::Shader(object, Some(_))) => Some((object, false)),
        Some(View::Unordered(object, ..)) => Some((object, true)),
        _ => None,
    };
    let mut sides = [(); 3].map(|()| Side::new(title, false));
    let mut both = 0;
    for step in 0..2_000 {
        for side in &mut sides {
            side.opened_again(title);
            for (root, layout) in (0..).zip(&tables.layouts) {
                side.set_table(title, root, title.at(8 * u32::from(root)), Some(layout.at));
            }
        }
        let read = [dice.roll() & dice.roll(), dice.roll() & dice.roll() & dice.roll()];
        let named = (0..).zip(&tables.layouts).map(|(root, layout)| read_table(root, Named::every(&layout.entries))).collect();
        let stage = Stage::of(shader(true), named).that_reads(|root, k| read[usize::from(root)] & 1 << k != 0);
        for (side, way) in sides.iter_mut().zip([Way { made_whole: true, ..NOW }, NOW, PASS]) {
            side.lists(&stage, way);
        }
        let [whole, as_read, in_one_pass] = sides.each_ref().map(|side| side.list.asked_for_test().textures);
        assert_eq!(whole, as_read, "step {step}, reads {read:#x?}");
        assert_eq!(whole, in_one_pass, "step {step}, reads {read:#x?}, in one pass");
        let shown: Vec<(usize, bool)> =
            (0..96).filter(|k| read[k / 48] & 1 << (k % 48) != 0).filter_map(|k| object_shown((k % 48 + 8 * (k / 48)) as u32)).collect();
        both += shown.iter().filter(|&&(object, written)| written && shown.contains(&(object, false))).count();
    }
    println!("{both} textures read and written by a program");
    assert!(both > 1_000);
    sides.iter_mut().for_each(Side::end);
}

fn programs_read_the_same(ways: [Way; 2]) -> [[u64; 2]; 2] {
    programs_that_read(ways, false)
}

fn programs_that_read(ways: [Way; 2], known: bool) -> [[u64; 2]; 2] {
    on_warp();
    let (title, mut objects) = Title::fed(0x9B05_688C_2B3E_6C1F, 96, 24);
    half_floats(&title, &mut objects);
    let mut dice = Dice(0x1F83_D9AB_FB41_BD6B);
    let kept = keep_some_tables(&title, &mut dice);
    let layouts = (0..8).map(|k| Layout::of(&title, &mut dice, 2 * (k % 4))).collect();
    let tables = Tables { title, layouts, kept };
    tables.settle();
    let mut pairs = [0; 3].map(|_| pair(&tables, &mut dice, ways));
    let mut given = [const { [const { Vec::new() }; 2] }; 3];
    let (mut binds, mut entries, mut shifted, mut written) = (0, 0, 0, 0);
    let (mut copied, mut asked) = ([0; 2], [0; 2]);
    for step in 0..30_000 {
        let what = format!("step {step}");
        let k = dice.below(3) as usize;
        match dice.below(100) {
            0..=69 => {
                let stage = Stage::some(&mut dice, &tables, &pairs[k].bound);
                let stage = if known { stage.that_reads_some(&mut dice) } else { stage };
                let first = dice.below(2) as usize;
                let mut seen = [const { Seen::new() }; 2];
                for way in [first, 1 - first] {
                    let side = &mut pairs[k].sides[way];
                    let before = [N::ShiftedApart, N::RoomAsked, N::Shifted].map(counted_for_test);
                    let lists = side.lists(&stage, ways[way]);
                    copied[way] += counted_for_test(N::ShiftedApart) - before[0];
                    asked[way] += counted_for_test(N::RoomAsked) - before[1];
                    written += counted_for_test(N::Shifted) - before[2];
                    seen[way] = side.seen(&tables, &pairs[k].bound, &stage, lists, &mut given[k][way]);
                }
                let [before, now] = &seen;
                assert_eq!(before.len(), now.len(), "{what}: the program is given other tables");
                for (at, (shown, packed)) in before {
                    let differ = || {
                        let lists = pairs[k].sides.each_ref().map(|side| side.list_told(false, at.0));
                        let bound = pairs[k].bound[usize::from(at.0)];
                        let plan = stage.tables.iter().find(|plan| plan.slot == at.0).expect("the table");
                        let slots = (plan.every_slot, &plan.slot_bits);
                        format!("{what}: entry {} of table {} ({bound:?}, slots {slots:?}, {:?}): {lists:#?}", at.1, at.0, stage.reads())
                    };
                    assert_eq!((shown, packed), (&now[at].0, &now[at].1), "{}", differ());
                    let shift = shown.0.map_or(0, |(_, shift, _)| shift);
                    let wanted = if stage.host.packed_shifts && shift < 16 { shift >> 2 } else { 0 };
                    assert_eq!(*packed, wanted, "{what}: entry {} of table {} is given another shift", at.1, at.0);
                    shifted += u64::from(*packed != 0);
                }
                binds += 1;
                entries += before.len();
            }
            70..=74 => {
                let root = dice.below(ROOTS.into()) as usize;
                let same = pairs[k].bound[root].layout.is_some() && dice.one_in(2);
                if !same {
                    pairs[k].bound[root] = tables.table_for(&mut dice);
                }
                tables.fill(&mut pairs[k], true);
            }
            75..=80 if !known => title.stream_some(&mut objects),
            75..=80 => {
                if title.stream_some_then_show_it(&mut objects) {
                    tables.kept_ones_written();
                    pairs.iter_mut().for_each(|pair| tables.fill(pair, false));
                }
            }
            81..=83 => {
                title.describe_some(&mut objects);
                half_floats(&title, &mut objects);
                tables.settle();
                title.describe_placed_again();
                tables.kept_ones_written();
                pairs.iter_mut().for_each(|pair| tables.fill(pair, false));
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
            _ => {
                Tables::compare(&pairs[k], &what);
                assert!(given[k].iter().flatten().all(Read::stands), "{what}: the words of a list changed after its bind");
                given[k].iter_mut().for_each(Vec::clear);
                pairs[k].sides.iter_mut().for_each(Side::end);
                pairs[k] = pair(&tables, &mut dice, ways);
            }
        }
    }
    pairs.iter().for_each(|pair| Tables::compare(pair, "the end"));
    assert!(given.iter().flatten().flatten().all(Read::stands), "the words of a list changed after its bind");
    println!(
        "{binds} binds of a program's lists, {entries} entries compared as the program reads them, {shifted} of them shifted; \
         {written} lists written with their shifts; {ways:?}: lists copied at a bind for a shift {copied:?}, scratch memory \
         asked of the host list {asked:?} times; {} host objects ended",
        ledger::ended()
    );
    assert!(shifted > 1_000 && written > 100 && ledger::ended() > 0);
    pairs.iter_mut().for_each(|pair| pair.sides.iter_mut().for_each(Side::end));
    [copied, asked]
}

#[test]
#[ignore = "a measure, on the card's own driver"]
fn what_the_memory_of_a_list_costs_each_way() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_the_memory_of_a_list_costs_each_way", false);
    }
    const LISTS: usize = 256;
    let (title, _objects) = Title::new(0x428A_2F98_D728_AE22, 64, 16);
    let heap = title::heap(title.heap as This);
    let host = heap.host().expect("a view heap");
    let heap_key = std::ptr::from_ref(heap) as usize;
    let mut dice = Dice(0x7137_4491_23EF_65CD);
    let words: Vec<Vec<u32>> = (0..LISTS).map(|_| (0..2 + dice.below(30)).collect()).collect();
    let mut times = [const { Vec::new() }; 2];
    for round in 0..2_000 {
        for way in [round % 2, 1 - round % 2] {
            ONE_BY_ONE.set(way == 0);
            let mut side = Side::new(&title, false);
            let started = Instant::now();
            for words in &words {
                std::hint::black_box(side.state.put(&side.list, heap_key, host, words)).expect("a place");
            }
            times[way].push(started.elapsed().as_nanos() as f64 / LISTS as f64);
            side.end();
        }
        crate::submission::frame::begun_for_test(1);
    }
    let [one_by_one, in_a_room] = times.map(|mut times| {
        times.sort_unstable_by(f64::total_cmp);
        times[times.len() / 2]
    });
    println!("a list of 16 entries put in upload memory: {one_by_one:.0} ns asked of the host list, {in_a_room:.0} ns in a room");
}

#[test]
#[ignore = "a measure, on the card's own driver"]
fn what_a_bind_of_a_programs_lists_costs_each_way() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_a_bind_of_a_programs_lists_costs_each_way", false);
    }
    const WAYS: [Way; 3] = [Way { read_at_a_bind: true, one_by_one: true, ..NOW }, Way { one_by_one: true, ..NOW }, NOW];
    const STAGES: usize = 128;
    const TABLES_EACH: usize = 3;
    let (title, _objects) = Title::new(0x510E_527F_ADE6_82D1, 1024, 200);
    let mut dice = Dice(0x5BE0_CD19_137E_2179);
    let firsts: Vec<u32> = (0..STAGES as u32 * TABLES_EACH as u32).map(|_| dice.below(900)).collect();
    let layouts: Vec<Layout> = firsts.iter().map(|&first| Layout::of(&title, &mut dice, first)).collect();
    let stages: Vec<Stage> = (0..STAGES)
        .map(|n| {
            let tables = (0..TABLES_EACH).map(|k| read_table(k as u8, Named::some(&mut dice, &layouts[n * TABLES_EACH + k].entries)));
            Stage::of(shader(true), tables.collect())
        })
        .collect();
    let shifted = |n: usize, side: &mut Side| {
        (0..TABLES_EACH as u8).filter(|&k| side.state.built_ref(false, At::Slot(k)).shifts != Shifts::None).count() * usize::from(n < STAGES)
    };
    let mut times = [const { [const { Vec::new() }; WAYS.len()] }; 2];
    let mut with_shifts = 0;
    for round in 0..600 {
        for way in (0..WAYS.len()).map(|k| (k + round) % WAYS.len()) {
            let mut side = Side::new(&title, false);
            let (mut build, mut again) = (0, 0);
            for (n, stage) in stages.iter().enumerate() {
                for k in 0..TABLES_EACH {
                    let at = n * TABLES_EACH + k;
                    side.set_table(&title, k as u8, title.at(firsts[at]), Some(layouts[at].at));
                }
                let started = Instant::now();
                std::hint::black_box(side.lists(stage, WAYS[way]));
                let built = Instant::now();
                std::hint::black_box(side.lists(stage, WAYS[way]));
                std::hint::black_box(side.lists(stage, WAYS[way]));
                again += built.elapsed().as_nanos() as u64 / 2;
                build += (built - started).as_nanos() as u64;
                if round == 0 && way == 1 {
                    with_shifts += shifted(n, &mut side);
                }
            }
            times[0][way].push(build as f64 / STAGES as f64);
            times[1][way].push(again as f64 / STAGES as f64);
            side.end();
        }
        crate::submission::frame::begun_for_test(1);
    }
    let [build, again] = times.map(|ways| {
        ways.map(|mut times| {
            times.sort_unstable_by(f64::total_cmp);
            times[times.len() / 2]
        })
    });
    println!(
        "a stage that reads {TABLES_EACH} tables, {with_shifts} of {} with a shifted view: built and bound in {build:.0?} ns, \
         bound again in {again:.0?} ns; as before, with the shifts written once, with a room of the draws besides",
        STAGES * TABLES_EACH,
    );
}

#[test]
#[ignore = "a measure, on the card's own driver"]
fn what_the_lists_of_a_town_cost_each_way() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_the_lists_of_a_town_cost_each_way", false);
    }
    const WAYS: [(&str, Way, usize); 11] = [
        ("before", BEFORE, 0),
        ("all", NOW, 0),
        ("all but one pass", Way { step_by_step: true, ..NOW }, 1),
        ("all but asked at once", Way { asked_apart: true, ..NOW }, 1),
        ("all but one pass and asked at once", Way { asked_apart: true, step_by_step: true, ..NOW }, 1),
        ("shifts written once", Way { read_at_a_bind: false, ..BEFORE }, 0),
        ("a room", Way { one_by_one: false, ..BEFORE }, 0),
        ("named at once", Way { one_after_the_other: false, ..BEFORE }, 0),
        ("all but shifts written once", Way { read_at_a_bind: true, ..NOW }, 1),
        ("all but a room", Way { one_by_one: true, ..NOW }, 1),
        ("all but named at once", Way { one_after_the_other: true, ..NOW }, 1),
    ];
    const LISTS: usize = 24;
    const STAGES: usize = 48;
    const TABLES_EACH: usize = 2;
    const TABLES_OF_A_LIST: usize = 72;
    let (title, mut objects) = Title::fed(0x243F_6A88_85A3_08D3, 16_384, 2_400);
    title.describe_as_a_town(&mut objects, LISTS as u32, 216);
    let mut dice = Dice(0x1319_8A2E_0370_7344);
    let layouts: Vec<(u32, Layout, Named)> = (0..LISTS * TABLES_OF_A_LIST)
        .map(|n| {
            let each = title.slots / LISTS as u32;
            let first = (n / TABLES_OF_A_LIST) as u32 * each + dice.below(each - 32);
            let count = 6 + dice.below(12);
            let layout = Layout::of_some(&title, &mut dice, first, count);
            let named = Named::some(&mut dice, &layout.entries);
            (first, layout, named)
        })
        .collect();
    let stage = |dice: &mut Dice, list: usize, last: &mut Vec<usize>| {
        let picked: Vec<usize> = (0..TABLES_EACH)
            .map(|_| match last.len() {
                n if n > 8 && dice.one_in(3) => last[n - 1 - dice.below(8) as usize],
                _ => list * TABLES_OF_A_LIST + dice.below(TABLES_OF_A_LIST as u32) as usize,
            })
            .collect();
        last.extend(&picked);
        let tables = picked.iter().enumerate().map(|(k, &at)| {
            let Named { named, bits, picks } = &layouts[at].2;
            read_table(k as u8, Named { named: named.clone(), bits: bits.clone(), picks: picks.clone() })
        });
        (Stage::of(shader(true), tables.collect()), picked)
    };
    let lists: Vec<Vec<(Stage, Vec<usize>)>> = (0..LISTS)
        .map(|list| {
            let mut last = Vec::new();
            (0..STAGES).map(|_| stage(&mut dice, list, &mut last)).collect()
        })
        .collect();
    let mut sides = WAYS.map(|_| (0..LISTS).map(|_| Side::new(&title, false)).collect::<Vec<Side>>());
    let mut times = [const { Vec::new() }; WAYS.len()];
    for round in 0..320 {
        for k in (0..WAYS.len()).map(|k| (k + round) % WAYS.len()) {
            let way = WAYS[k].1;
            let mut spent = 0;
            for (side, stages) in sides[k].iter_mut().zip(&lists) {
                side.again(&title);
                for (stage, picked) in stages {
                    for (root, &at) in (0..).zip(picked) {
                        side.set_table(&title, root, title.at(layouts[at].0), Some(layouts[at].1.at));
                    }
                    let started = Instant::now();
                    std::hint::black_box(side.lists(stage, way));
                    std::hint::black_box(side.lists(stage, way));
                    spent += started.elapsed().as_nanos() as u64;
                }
                side.end();
            }
            times[k].push(spent as f64 / (LISTS * STAGES) as f64);
        }
        crate::submission::frame::begun_for_test(1);
    }
    println!("two binds of a stage that reads {TABLES_EACH} tables, among {LISTS} lists of {STAGES} stages:");
    let against = [times[0].clone(), times[1].clone()];
    for ((name, _, other), mut times) in WAYS.iter().zip(times) {
        let mut gained: Vec<f64> = against[*other].iter().zip(&times).map(|(other, now)| other - now).collect();
        [&mut gained, &mut times].into_iter().for_each(|of| of.sort_unstable_by(f64::total_cmp));
        let [low, half, high] = [1, 2, 3].map(|k| gained[gained.len() * k / 4]);
        println!(
            "  {name}: {:.0} ns, the quickest {:.0}; against {} in the same round: {half:.0} ns less ({low:.0} to {high:.0})",
            times[times.len() / 2],
            times[0],
            WAYS[*other].0
        );
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::OnceLock;

use coroq_shader::emit::HostShader;
use windows::Win32::Graphics::Direct3D12::D3D12_GPU_DESCRIPTOR_HANDLE;

use crate::device::object::This;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::pipeline::host::TablePlan;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::descriptor::{Heap, read_record, stage};
use crate::submission::tablefill::{self, CLASS_SHIFT, Described, INDEX, N};

use super::super::entries::{at_once::AtOnce, by_record};
use super::super::{Root, State};
use super::direct::in_place;
use super::list_reads::ListReads;
use super::straight::OfItsOwn;
use super::{Own, Program, entries_in, entry_kind, packed_shifts};

const SWITCH: &str = "COROQ_LISTS_ONE_PASS";
static TURNS: Turns = Turns::of(SWITCH);

#[cfg(test)]
thread_local! {
    pub(in crate::submission::draw) static IN_ONE_PASS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    pub(in crate::submission::draw) static MADE_IN_ONE_PASS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(crate) fn lists_in_one_pass() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).map_or(cfg!(test), |value| value.trim() == "1")
            && packed_shifts::kept()
            && by_record::on()
            && super::super::stand_enabled();
        tracing::info!(
            on,
            "table lists: the lists of a program are {} ({SWITCH}{})",
            if on {
                "made at each bind in one pass over the records it reads, in one block"
            } else {
                "made table by table and kept for the next bind"
            },
            if on { "" } else { "=1: in one pass over the records it reads" }
        );
        on
    })
}

#[inline]
pub(in crate::submission::draw) fn on_now() -> bool {
    lists_in_one_pass() && TURNS.on()
}

const TABLES_MOST: usize = 12;

#[derive(Debug)]
pub(in crate::submission::draw) struct TableRead {
    slot: u8,
    every_slot: bool,
    base: i32,
    bits: Range<u16>,
    alone: Range<u16>,
    direct: Range<u16>,
}

#[derive(Debug)]
pub(super) struct Recipe {
    tables: Box<[TableRead]>,
    bits: Box<[u64]>,
    direct: Box<[(u32, u32, usize)]>,
    words: u32,
    before: u32,
}

#[derive(Clone, Copy)]
pub(in crate::submission::draw) struct OnePass<'a> {
    pub(in crate::submission::draw) tables: &'a [TableRead],
    pub(in crate::submission::draw) bits: &'a [u64],
    pub(in crate::submission::draw) direct: &'a [(u32, u32, usize)],
    pub(in crate::submission::draw) words: u32,
    pub(in crate::submission::draw) before: u32,
    pub(in crate::submission::draw) constants: u16,
    pub(in crate::submission::draw) packed: bool,
    pub(in crate::submission::draw) direct_rows: bool,
}

impl<'a> OnePass<'a> {
    pub(in crate::submission::draw) fn of(
        host: &HostShader,
        direct_rows: bool,
        reads: &'a ListReads,
        plans: &[TablePlan],
    ) -> Option<Self> {
        let recipe = reads.recipe(plans)?;
        Some(OnePass {
            tables: &recipe.tables,
            bits: &recipe.bits,
            direct: &recipe.direct,
            words: recipe.words,
            before: recipe.before,
            constants: u16::try_from(host.direct_cbvs.len()).ok()?,
            packed: host.packed_shifts,
            direct_rows,
        })
    }
}

#[derive(Default)]
struct Block {
    taken: Vec<bool>,
}

impl Block {
    fn place(&mut self, entries: &[u32]) -> i32 {
        let Some(&first) = entries.first() else { return 0 };
        let free = |at: usize| entries.iter().all(|k| !self.taken.get(at + (k - first) as usize).is_some_and(|&taken| taken));
        let at = (0..).find(|&at| free(at)).expect("a place past the others");
        for k in entries {
            let word = at + (k - first) as usize;
            if self.taken.len() <= word {
                self.taken.resize(word + 1, false);
            }
            self.taken[word] = true;
        }
        at as i32 - first as i32
    }
}

fn named(bits: &[u64]) -> Vec<u32> {
    (0..bits.len() as u32 * 64).filter(|k| holds(bits, *k)).collect()
}

#[inline]
fn holds(bits: &[u64], k: u32) -> bool {
    bits.get(k as usize / 64).is_some_and(|word| word & 1 << (k % 64) != 0)
}

fn kept<T: Copy>(all: &mut Vec<T>, more: &[T]) -> Option<Range<u16>> {
    let from = u16::try_from(all.len()).ok()?;
    all.extend_from_slice(more);
    Some(from..u16::try_from(all.len()).ok()?)
}

fn within<'a, T>(all: &'a [T], range: &Range<u16>) -> &'a [T] {
    &all[usize::from(range.start)..usize::from(range.end)]
}

impl Recipe {
    pub(super) fn of(plans: &[TablePlan], reads: &ListReads) -> Option<Recipe> {
        let whole = |plan: &TablePlan| plan.half_dwords.is_empty() && plan.indexed.is_empty();
        if plans.len() > TABLES_MOST || !plans.iter().all(whole) {
            return None;
        }
        let mut block = Block::default();
        let (mut tables, mut bits, mut direct) = (Vec::new(), Vec::new(), Vec::new());
        for plan in plans {
            let read = reads.of_table(plan.slot);
            tables.push(TableRead {
                slot: plan.slot,
                every_slot: plan.every_slot,
                base: block.place(&named(read)),
                bits: kept(&mut bits, read)?,
                alone: kept(&mut bits, &plan.slot_bits)?,
                direct: kept(&mut direct, &plan.direct)?,
            });
        }
        Some(Recipe {
            before: tables.iter().map(|table| table.base.min(0).unsigned_abs()).max().unwrap_or(0),
            tables: tables.into_boxed_slice(),
            bits: bits.into_boxed_slice(),
            direct: direct.into_boxed_slice(),
            words: block.taken.len() as u32,
        })
    }
}

pub(super) enum Passed {
    Made(D3D12_GPU_DESCRIPTOR_HANDLE),
    Dropped,
    Refused,
}

#[derive(Clone, Copy)]
enum Table {
    Unset,
    Elsewhere,
    At { table: u64, first: u32, layout: u64, runs: [u32; 3], count: u32 },
}

struct Ground<'a> {
    host: &'a HostHeap,
    heap_key: usize,
    packed: bool,
    shifted: bool,
}

#[derive(Default)]
struct Counted {
    read: u64,
    unread: u64,
    apart: u64,
}

impl State {
    pub(super) fn in_one_pass<'p>(
        &mut self,
        list: &HostList,
        program: &impl Fn() -> Program<'p>,
        pass: OnePass<'_>,
        compute: bool,
        made: &mut Vec<(u8, u32)>,
    ) -> Passed {
        let heap = match self.heaps[0] {
            0 => return Passed::Refused,
            heap => crate::submission::descriptor::heap(heap as This),
        };
        let Some((host, region)) = heap.host().and_then(|host| Some((host, stage::region_in(&host.heap)?))) else {
            return Passed::Refused;
        };
        let Some(tables) = self.tables_to_read(heap, pass.tables, compute) else {
            return Passed::Refused;
        };
        let live = self.live.begin();
        self.seen.begin(list, live);
        self.seen.objects_now();
        self.staged_memo.lies_in(region);
        let Some(once) = self.at_once(host).filter(AtOnce::has_heap) else {
            return Passed::Refused;
        };
        let ground = Ground {
            host,
            heap_key: std::ptr::from_ref(heap) as usize,
            packed: pass.packed,
            shifted: pass.direct_rows && in_place(),
        };
        self.scratch.fills.clear();
        let mut words = std::mem::take(&mut self.scratch.words);
        words.open(pass.words as usize, host.title_null());
        let lists = self.lists_read_there(list, program, pass, (&tables, compute), &ground, once, &mut words.words, made);
        self.scratch.words = words;
        lists.map_or(Passed::Dropped, Passed::Made)
    }

    fn tables_to_read(&self, heap: &Heap, reads: &[TableRead], compute: bool) -> Option<[Table; TABLES_MOST]> {
        let mut tables = [Table::Unset; TABLES_MOST];
        let (roots, slots) = (self.roots_ref(compute), &self.table_slots[usize::from(compute)]);
        for (read, to) in reads.iter().zip(&mut tables) {
            let slot = usize::from(read.slot);
            let Some(&Root::Table(table)) = roots.get(slot) else { continue };
            let Some(first) = heap.index(table) else {
                *to = Table::Elsewhere;
                continue;
            };
            let described = slots.get(slot).filter(|s| s.table == table).map_or(Described::None, |s| s.described);
            let layout = tablefill::layout_of(described)?;
            let count = tablefill::size_of(layout);
            if count > entries_in(heap, table) {
                return None;
            }
            *to = Table::At { table, first, layout, runs: tablefill::runs_of(described, layout), count };
        }
        Some(tables)
    }

    #[allow(clippy::too_many_arguments)]
    fn lists_read_there<'p>(
        &mut self,
        list: &HostList,
        program: &impl Fn() -> Program<'p>,
        pass: OnePass<'_>,
        (tables, compute): (&[Table; TABLES_MOST], bool),
        ground: &Ground<'_>,
        mut once: AtOnce,
        words: &mut [u32],
        made: &mut Vec<(u8, u32)>,
    ) -> Option<D3D12_GPU_DESCRIPTOR_HANDLE> {
        let (host, heap_key) = (ground.host, ground.heap_key);
        let (chunk, offset, to) = self.room_for(list, (pass.words, pass.before), ground)?;
        self.scratch.starts.clear();
        let mut counted = Counted::default();
        for (n, (read, table)) in pass.tables.iter().zip(tables).enumerate() {
            let (table, first, layout, runs, count) = match *table {
                Table::Unset => continue,
                Table::Elsewhere => {
                    for used in &program().tables[n].used {
                        if !self.past_host(used, compute) {
                            self.table_entry(list, used, compute);
                        }
                    }
                    continue;
                }
                Table::At { table, first, layout, runs, count } => (table, first, layout, runs, count),
            };
            let bits = within(pass.bits, &read.bits);
            if bits.is_empty() {
                tablefill::add(N::Unlisted, 1);
                made.push((read.slot, 0));
                continue;
            }
            let alone = within(pass.bits, &read.alone);
            let direct = within(pass.direct, &read.direct);
            let mut named = layout + 24;
            for (class, named_there) in (0..).zip(runs) {
                for _ in 0..named_there {
                    let k = tablefill::entry_at(named);
                    named += 4;
                    if !holds(bits, k) || k >= count {
                        counted.unread += 1;
                        continue;
                    }
                    counted.read += 1;
                    let entry = k | class << CLASS_SHIFT;
                    let handle = table + u64::from(k) * 32;
                    let record = read_record::<8>(handle);
                    let kind = entry_kind(entry);
                    let (found, bytes) = match self.entry_at_once(list, &mut once, &record, kind, || true) {
                        Some(found) => {
                            #[cfg(feature = "diagnostics")]
                            self.check_at_once(list, (Some(first + k), handle), host, heap_key, kind, true, Some(&record), &found);
                            found
                        }
                        None => {
                            counted.apart += 1;
                            self.entry_kept_apart(list, host, heap_key, (table, first), entry, &record)?
                        }
                    };
                    for &(_, end, register) in direct.iter().filter(|direct| direct.0 == k) {
                        self.direct_constant(list, host, (Some(found.word), end), register, ground.shifted);
                    }
                    let mut word = found.word;
                    if bytes {
                        if read.every_slot || holds(alone, k) {
                            word = self.view_entry(list, host, heap_key, handle, kind)?;
                            word |= if ground.packed { packed_shifts::packed(host, word) } else { 0 };
                        }
                    } else if ground.packed && !found.texture && found.own != Own::Place {
                        word |= packed_shifts::packed(host, word);
                    }
                    words[(read.base + k as i32) as usize] = word;
                }
            }
            #[cfg(feature = "diagnostics")]
            {
                let program = program();
                self.constant_reads_told(&program, &program.tables[n], table, |k| {
                    words.get(usize::try_from(read.base + k as i32).ok()?).copied().filter(|_| holds(bits, k as u32))
                });
            }
            made.push((read.slot, ((offset as i64 + 4 * i64::from(read.base)) * 8) as u32));
        }
        once.settle(list);
        unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), to, words.len()) };
        #[cfg(test)]
        MADE_IN_ONE_PASS.set(MADE_IN_ONE_PASS.get() + 1);
        if tablefill::counting() {
            tablefill::add(N::Passes, 1);
            tablefill::add(N::PassRead, counted.read);
            tablefill::add(N::PassUnread, counted.unread);
            tablefill::add(N::PassApart, counted.apart);
            tablefill::add(N::PassFilled, self.scratch.fills.len() as u64);
            tablefill::add(N::PassWords, words.len() as u64);
        }
        self.list_views.get(&(heap_key, chunk)).map(|&view| host.gpu_handle(view))
    }

    fn room_for(&mut self, list: &HostList, (words, before): (u32, u32), ground: &Ground<'_>) -> Option<(usize, u64, *mut u32)> {
        let (words, before) = (words as usize, u64::from(before));
        if words == 0
            && let Some(chunk) = self.list_room.chunk((self.part, list.id(), ground.heap_key))
            && self.list_views.contains_key(&(ground.heap_key, chunk))
        {
            return Some((chunk, 0, std::ptr::NonNull::dangling().as_ptr()));
        }
        let place = self.place(list, ground.heap_key, ground.host, words.max(1))?;
        if words == 0 {
            unsafe { place.2.write(ground.host.title_null()) };
        }
        if place.1 >= 4 * before {
            return Some(place);
        }
        let (chunk, offset, to) = self.place(list, ground.heap_key, ground.host, words + before as usize)?;
        Some((chunk, offset + 4 * before, unsafe { to.add(before as usize) }))
    }

    fn entry_kept_apart(
        &mut self,
        list: &HostList,
        host: &HostHeap,
        heap_key: usize,
        (table, first): (u64, u32),
        entry: u32,
        record: &[u32; 8],
    ) -> Option<(super::Entry, bool)> {
        let under = (self.part, list.id(), self.live.serial(), heap_key, stage::moved());
        self.scratch.own.clear();
        if let Some((own, word)) = self.own_slots.find(under, record) {
            self.scratch.own.push(OfItsOwn::of(entry & INDEX, own, word, *record));
        }
        let found = self.entry_apart(list, host, heap_key, (table, first), entry, record, true)?;
        if matches!(found.0.own, Own::View | Own::Refused) {
            self.own_slots.keep(under, record, (found.0.own, found.0.word));
        }
        Some(found)
    }
}

type Under = (u64, u64, u64, usize, u64);

const LINES: usize = 64;

#[derive(Default)]
pub(in crate::submission::draw) struct OwnSlots {
    under: Under,
    full: u64,
    lines: Vec<([u32; 8], Own, u32)>,
}

impl OwnSlots {
    pub(in crate::submission::draw) fn clear(&mut self) {
        (self.under, self.full) = Default::default();
    }

    fn line(record: &[u32; 8]) -> usize {
        let pair = |k: usize| u64::from(record[k]) | u64::from(record[k + 1]) << 32;
        let mixed = (pair(1) ^ pair(3).rotate_left(23) ^ pair(5).rotate_left(41)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        (mixed >> 58) as usize
    }

    fn find(&mut self, under: Under, record: &[u32; 8]) -> Option<(Own, u32)> {
        if self.under != under {
            (self.under, self.full) = (under, 0);
            return None;
        }
        let line = Self::line(record);
        if self.full & 1 << line == 0 {
            return None;
        }
        let (of, own, word) = &self.lines[line];
        (of == record).then_some((*own, *word))
    }

    fn keep(&mut self, under: Under, record: &[u32; 8], (own, word): (Own, u32)) {
        if self.under != under {
            (self.under, self.full) = (under, 0);
        }
        if self.lines.is_empty() {
            self.lines.resize(LINES, ([0; 8], Own::None, 0));
        }
        let line = Self::line(record);
        self.lines[line] = (*record, own, word);
        self.full |= 1 << line;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_is_named_again_for_the_same_record_until_the_list_or_what_it_names_changes() {
        let record = |k: u32| [k, k.wrapping_mul(0x9E37_79B9), 7, k ^ 0x55, 0, k << 3, 1, 2];
        let named = |own: Option<(Own, u32)>| own.map(|(own, word)| (own as u32, word));
        let one: Under = (1, 10, 100, 0x1000, 5);
        let mut slots = OwnSlots::default();
        for k in 0..4096 {
            assert_eq!(named(slots.find(one, &record(k))), None);
            slots.keep(one, &record(k), (Own::View, 7 * k));
            assert_eq!(named(slots.find(one, &record(k))), Some((Own::View as u32, 7 * k)));
        }
        assert!((0..4096).filter(|&k| slots.find(one, &record(k)).is_some()).count() > LINES / 2);
        slots.keep(one, &record(1), (Own::Refused, 3));
        let others = [(2, 10, 100, 0x1000, 5), (1, 11, 100, 0x1000, 5), (1, 10, 101, 0x1000, 5), (1, 10, 100, 0x2000, 5), (1, 10, 100, 0x1000, 6)];
        for other in others {
            assert_eq!(named(slots.find(one, &record(1))), Some((Own::Refused as u32, 3)));
            assert_eq!(named(slots.find(other, &record(1))), None);
            assert_eq!(named(slots.find(one, &record(1))), None);
            slots.keep(one, &record(1), (Own::Refused, 3));
        }
        slots.clear();
        assert_eq!(named(slots.find(one, &record(1))), None);
    }

    #[test]
    fn what_the_tables_of_a_program_read_lies_apart_in_one_block() {
        let mut dice = 0x243F_6A88_85A3_08D3u64;
        let mut roll = |below: u64| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            (dice >> 20) % below
        };
        for _ in 0..2_000 {
            let mut block = Block::default();
            let mut taken = std::collections::BTreeSet::new();
            let mut last = 0;
            for _ in 0..1 + roll(TABLES_MOST as u64) {
                let some = 1 + roll(6);
                let entries: Vec<u32> = (0..roll(200) as u32).filter(|_| roll(some) == 0).collect();
                let base = block.place(&entries);
                for k in &entries {
                    let word = i64::from(base) + i64::from(*k);
                    assert!(word >= 0 && taken.insert(word), "two entries at one word");
                    last = last.max(word + 1);
                }
            }
            assert_eq!(block.taken.len() as i64, last);
            assert!(taken.first().is_none_or(|&first| first == 0));
        }
    }
}

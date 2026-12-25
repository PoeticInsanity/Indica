// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::host::HostList;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::tablefill::{self, Described, INDEX, N};

use super::super::State;
use super::super::census;
use super::super::entries::{at_once::AtOnce, bytes_word, by_record};
use super::packed_shifts::{self, Shifts};
use super::{Built, Counts, Entry, Ground, OWED, Own, Pending, Reads, TEXTURE, entry_kind, walked};

#[cfg(test)]
thread_local! {
    pub(super) static STEP_BY_STEP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn on() -> bool {
    #[cfg(test)]
    if STEP_BY_STEP.get() {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_TABLE_LISTS_STRAIGHT").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "table lists: the list of a table filled for one draw is {} (COROQ_TABLE_LISTS_STRAIGHT{})",
            if on { "made in one pass over its records" } else { "looked for among those made before, then made" },
            if on { "=0: looked for among those made before" } else { "=0" }
        );
        on
    })
}

#[derive(Clone, Copy)]
pub(in crate::submission::draw) struct OfItsOwn {
    k: u32,
    own: Own,
    word: u32,
    record: [u32; 8],
}

impl OfItsOwn {
    pub(super) fn new(k: u32, entry: &Entry, record: [u32; 8]) -> Self {
        Self::of(k, entry.own, entry.word, record)
    }

    pub(super) fn of(k: u32, own: Own, word: u32, record: [u32; 8]) -> Self {
        OfItsOwn { k, own, word, record }
    }
}

const RECORDS_FOR_NOTHING: usize = 16;

impl State {
    pub(super) fn goes_straight(&self, host: &HostHeap, staged_here: bool, in_heap: u32, described: Described) -> Option<(u64, AtOnce)> {
        let Described::Transient(layout) = described else { return None };
        let straight = on() && staged_here && layout != 0 && by_record::on() && super::super::stand_enabled();
        if !straight || tablefill::size_of(layout) > in_heap {
            return None;
        }
        Some((layout, self.at_once(host).filter(AtOnce::has_heap)?))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn straight(
        &mut self,
        list: &HostList,
        host: &HostHeap,
        ground: Ground,
        (table, first, layout): (u64, u32, u64),
        mut once: AtOnce,
        now: Counts,
        reads: Reads<'_>,
        packs: Option<bool>,
        built: &mut Built,
    ) -> Option<()> {
        let described = Described::Transient(layout);
        let again = std::mem::take(&mut built.prior)
            && built.stood_on(ground)
            && built.layout == layout
            && built.counts.moved == now.moved;
        built.made = false;
        built.fills.clear();
        self.scratch.fills.clear();
        built.entries.clear();
        built.bytes.clear();
        let count = tablefill::entries_with(described, &mut built.entries, false)?;
        self.scratch.own.clear();
        if !built.own.is_empty() {
            std::mem::swap(&mut self.scratch.own, &mut built.own);
            if !again || count != built.count {
                self.scratch.own.clear();
            }
        }
        let mut records = std::mem::take(&mut self.scratch.table);
        records.clear();
        let whole = count as usize <= 2 * built.entries.len() + RECORDS_FOR_NOTHING;
        if whole {
            crate::submission::descriptor::read_table(table, count as usize, &mut records);
        } else {
            for e in &built.entries {
                crate::submission::descriptor::read_table(table + u64::from(e & INDEX) * 32, 1, &mut records);
            }
        }
        built.words.clear();
        built.words.resize(count.max(1) as usize, host.title_null());
        let (mut owed, mut buffers) = (false, false);
        for i in 0..built.entries.len() {
            let e = built.entries[i];
            let k = e & INDEX;
            let record = &records[if whole { k as usize } else { i }];
            let kind = entry_kind(e);
            let found = self.entry_at_once(list, &mut once, record, kind, || reads.has(k));
            let (entry, place) = match found {
                Some(found) => {
                    #[cfg(feature = "diagnostics")]
                    self.check_at_once(
                        list, (Some(first + k), table + u64::from(k) * 32), host, ground.heap, kind, reads.has(k),
                        Some(record), &found,
                    );
                    found
                }
                None => {
                    let Some(found) = self.entry_apart(list, host, ground.heap, (table, first), e, record, reads.has(k)) else {
                        self.scratch.table = records;
                        return None;
                    };
                    if matches!(found.0.own, Own::View | Own::Refused) {
                        built.own.push(OfItsOwn::new(k, &found.0, *record));
                    }
                    found
                }
            };
            if place {
                built.bytes.push(k);
            }
            built.words[k as usize] = entry.word;
            let e = walked(e, &entry);
            built.entries[i] = e;
            owed |= e & OWED != 0;
            buffers |= e & TEXTURE == 0 && matches!(entry.own, Own::None | Own::View | Own::Refused);
        }
        if census::on() {
            census::built_straight(list.id(), (layout, count), (&built.entries, built.bytes.len()), |i, e| {
                &records[if whole { (e & INDEX) as usize } else { i }]
            });
        }
        self.scratch.table = records;
        once.settle(list);
        built.at.clear();
        built.found.clear();
        built.records.clear();
        built.owed = if owed {
            Pending::<true>::begin(&mut built.owing, &mut built.shaped, built.words.len()).finish(&built.entries)
        } else {
            built.owing.clear();
            0
        };
        let (chunk, offset, to) = self.place(list, ground.heap, host, built.words.len())?;
        built.shifts = if buffers { packed_shifts::of(host, &built.entries, &built.words, packs) } else { Shifts::None };
        unsafe { packed_shifts::write(host, &built.words, to, built.shifts) };
        (built.chunk, built.offset) = (chunk, offset);
        (built.part, built.list, built.live, built.heap, built.writes) =
            (ground.part, ground.list, ground.live, ground.heap, ground.writes);
        (built.counts, built.count, built.layout, built.made) = (now, count, layout, true);
        built.fills.made(list, &mut self.scratch.fills);
        if tablefill::counting() {
            tablefill::add(N::BuiltTransient, 1);
            tablefill::add(N::Straight, 1);
            tablefill::add(N::Entries, built.entries.len() as u64);
            tablefill::add(N::Bytes, built.bytes.len() as u64);
        }
        Some(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn entry_apart(
        &mut self,
        list: &HostList,
        host: &HostHeap,
        heap_key: usize,
        (table, first): (u64, u32),
        entry: u32,
        record: &[u32; 8],
        read: bool,
    ) -> Option<(Entry, bool)> {
        let k = entry & INDEX;
        let (title, handle, kind) = (Some(first + k), table + u64::from(k) * 32, entry_kind(entry));
        let kept = self.scratch.own.iter().find(|own| own.k == k && own.record == *record).map(|own| (own.own, own.word));
        if kept.is_none() {
            return self.entry_by_record(list, title, host, heap_key, handle, kind, read, Some(record));
        }
        if let Some(word) = bytes_word(list, host, handle) {
            return Some((Entry::lasting(word, Own::Place), true));
        }
        let entry = self.list_entry(list, title, host, heap_key, true, handle, kind, read, kept)?;
        Some((entry, false))
    }
}

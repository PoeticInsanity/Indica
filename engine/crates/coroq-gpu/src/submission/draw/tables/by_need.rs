// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::HostList;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::descriptor::read_record;
use crate::submission::tablefill::{self, Described, N};

use super::super::State;
use super::super::entries::{at_once::AtOnce, by_record};
use super::packed_shifts::{self, Shifts};
use super::straight::OfItsOwn;
use super::{Built, Counts, Ground, LASTS_SHIFT, Lasts, OWED, Own, Reads, TEXTURE, entry_kind, walked};

const FOUND_BY_WALKING: usize = 32;
const HELD: u32 = 1 << 31;

impl Built {
    #[inline]
    pub(super) fn lacks(&self, reads: Reads<'_>) -> bool {
        self.partial && (reads.whole || reads.bits.iter().zip(&self.held).any(|(read, held)| read & !held != 0))
    }
}

impl State {
    pub(super) fn goes_by_need(&self, host: &HostHeap, staged_here: bool, in_heap: u32, described: Described) -> Option<AtOnce> {
        #[cfg(test)]
        if super::list_reads::MADE_WHOLE.get() {
            return None;
        }
        if !staged_here || !by_record::on() || !super::super::stand_enabled() {
            return None;
        }
        let layout = tablefill::layout_of(described)?;
        if tablefill::size_of(layout) > in_heap {
            return None;
        }
        self.at_once(host).filter(AtOnce::has_heap)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn by_need(
        &mut self,
        list: &HostList,
        host: &HostHeap,
        ground: Ground,
        (table, first, described): (u64, u32, Described),
        once: AtOnce,
        now: Counts,
        reads: Reads<'_>,
        packs: Option<bool>,
        built: &mut Built,
    ) -> Option<()> {
        let layout = match described {
            Described::Transient(layout) => layout,
            _ => 0,
        };
        let again = std::mem::take(&mut built.prior)
            && built.stood_on(ground)
            && built.layout == layout
            && built.counts.moved == now.moved;
        built.made = false;
        built.fills.clear();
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
        for e in &mut built.entries {
            *e |= (Lasts::List as u32) << LASTS_SHIFT;
        }
        let slots = count.max(1) as usize;
        built.words.clear();
        built.words.resize(slots, host.title_null());
        built.at.clear();
        if built.entries.len() > FOUND_BY_WALKING {
            built.at.resize(slots, 0);
            for (i, e) in built.entries.iter().enumerate() {
                built.at[(e & tablefill::INDEX) as usize] = i as u16 + 1;
            }
        }
        for bits in [&mut built.held, &mut built.owing] {
            bits.clear();
            bits.resize(slots.div_ceil(64), 0);
        }
        built.found.clear();
        built.records.clear();
        (built.owed, built.filled, built.partial, built.shifts) = (0, 0, true, Shifts::None);
        self.add_entries(list, host, ground.heap, (table, first), once, reads, packs, None, built)?;
        let (chunk, offset, to) = self.place(list, ground.heap, host, slots)?;
        unsafe { packed_shifts::write(host, &built.words, to, built.shifts) };
        (built.chunk, built.offset, built.to) = (chunk, offset, to as usize);
        (built.part, built.list, built.live, built.heap, built.writes) =
            (ground.part, ground.list, ground.live, ground.heap, ground.writes);
        (built.counts, built.count, built.layout, built.made) = (now, count, layout, true);
        if tablefill::counting() {
            let kind = if matches!(described, Described::Persistent(_)) { N::BuiltPersistent } else { N::BuiltTransient };
            tablefill::add(kind, 1);
            tablefill::add(N::ByNeed, 1);
        }
        Some(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_entries(
        &mut self,
        list: &HostList,
        host: &HostHeap,
        heap_key: usize,
        (table, first): (u64, u32),
        mut once: AtOnce,
        reads: Reads<'_>,
        packs: Option<bool>,
        to: Option<*mut u32>,
        built: &mut Built,
    ) -> Option<()> {
        self.scratch.fills.clear();
        let mut wanted = std::mem::take(&mut self.scratch.wanted);
        wanted.clear();
        for at in 0..reads.bits.len().min(built.held.len()) {
            let held = built.held[at];
            let mut left = reads.bits[at] & (!held | built.owing[at]);
            built.held[at] |= left;
            while left != 0 {
                let bit = left.trailing_zeros();
                left &= left - 1;
                if let Some(i) = built.at(at as u32 * 64 + bit) {
                    wanted.push(i as u32 | if held & 1 << bit != 0 { HELD } else { 0 });
                }
            }
        }
        if to.is_none() {
            wanted.sort_unstable();
        }
        let mut added = 0;
        for &i in &wanted {
            if i & HELD != 0 {
                let handle = |k: u32| table + u64::from(k) * 32;
                built.ask((i & !HELD) as usize, |k, word, kind| self.read_entry(list, Some(first + k), word, handle(k), kind));
                continue;
            }
            let i = i as usize;
            let e = built.entries[i];
            let k = e & tablefill::INDEX;
            let record = read_record::<8>(table + u64::from(k) * 32);
            let kind = entry_kind(e);
            let (entry, place) = match self.entry_at_once(list, &mut once, &record, kind, || true) {
                Some(found) => {
                    #[cfg(feature = "diagnostics")]
                    self.check_at_once(
                        list, (Some(first + k), table + u64::from(k) * 32), host, heap_key, kind, true, Some(&record), &found,
                    );
                    found
                }
                None => {
                    let found = self.entry_apart(list, host, heap_key, (table, first), e, &record, true)?;
                    if matches!(found.0.own, Own::View | Own::Refused) {
                        built.own.push(OfItsOwn::new(k, &found.0, record));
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
            if e & OWED != 0 {
                built.owing[k as usize / 64] |= 1 << (k % 64);
                built.owed += 1;
            }
            let apart = packs.is_some() && e & TEXTURE == 0 && entry.own != Own::Place;
            let shift = if apart { packed_shifts::packed(host, entry.word) } else { 0 };
            if shift != 0 && built.shifts == Shifts::None {
                built.shifts = if packs == Some(true) { Shifts::Packed } else { Shifts::Apart };
                tablefill::add(N::Shifted, 1);
            }
            if let Some(to) = to {
                let shift = if built.shifts == Shifts::Packed { shift } else { 0 };
                unsafe { to.add(k as usize).write(entry.word | shift) };
            }
            added += 1;
        }
        self.scratch.wanted = wanted;
        once.settle(list);
        built.fills.added(list, &self.scratch.fills);
        built.filled += 1;
        tablefill::add(N::Entries, added);
        tablefill::add(N::AddedByNeed, if to.is_some() { added } else { 0 });
        Some(())
    }
}

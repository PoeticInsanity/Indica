// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use coroq_shader::ResourceType;
use coroq_shader::emit::{BYTES_IN_HEAP, CONSTANTS_IN_HEAP};

use crate::diag::refresh_asks::{Ask, Who};
use crate::host::HostList;
use crate::memory::shadow::Shadow;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::descriptor::stage::{self, Live};
use crate::submission::descriptor::{Record, constants_in, is_view};
use crate::submission::tablefill::{self, N};

use super::super::State;
use super::super::readable::{naming_asks_nothing, readable};
use super::super::tables::{Entry, Lasts, Own};
use super::Seen;

#[cfg(test)]
thread_local! {
    pub(in crate::submission::draw) static ONE_AFTER_THE_OTHER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::submission::draw) static ASKED_APART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn asks() -> bool {
    #[cfg(test)]
    if ASKED_APART.get() {
        return false;
    }
    true
}

pub(super) fn on() -> bool {
    #[cfg(test)]
    if ONE_AFTER_THE_OTHER.get() {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_ENTRIES_AT_ONCE").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            on,
            "table lists: an entry whose record tells its word, and for which the list has nothing to make ready, {} \
             (COROQ_ENTRIES_AT_ONCE)",
            if on { "is named from its record alone, without a memo" } else {
                "goes through the same steps as the others, and no list is made in one pass over its records"
            }
        );
        on
    })
}

struct Fed {
    copy: &'static Arc<Shadow>,
    from: u64,
    to: u64,
    base: u64,
}

impl Fed {
    fn of(host: &HostHeap) -> Option<Self> {
        let (copy, (start, end)) = crate::memory::fed_heap::copy_and_range()?;
        let (base, shown) = host.heap_view_range()?;
        copy.fed().then_some(Fed { copy, from: start.max(base), to: end.min(shown), base })
    }

    #[inline]
    fn units(&self, address: u64, len: u32) -> Option<u32> {
        let at = address.wrapping_sub(self.base);
        (address >= self.from && address.saturating_add(u64::from(len)) <= self.to && at.is_multiple_of(16))
            .then_some((at / 16) as u32)
    }
}

pub(in crate::submission::draw) struct AtOnce {
    region: (u32, u32),
    fed: Option<Fed>,
    read: Option<(u64, u32, Who)>,
    constants: u64,
    places: u64,
    named: u64,
    first: u64,
    followed: bool,
}

impl AtOnce {
    pub(in crate::submission::draw) fn has_heap(&self) -> bool {
        self.fed.is_some()
    }

    #[inline]
    fn place(&mut self, address: u64, len: u32, who: Who) -> Option<u32> {
        let units = self.fed.as_ref()?.units(address, len)?;
        self.read.get_or_insert((address, len, who));
        Some(units)
    }

    pub(in crate::submission::draw) fn settle(self, list: &HostList) {
        if let Some((Fed { copy, .. }, (at, len, who))) = self.fed.as_ref().zip(self.read) {
            copy.refresh(list, at, u64::from(len), Ask::sized(who, u64::from(len)));
        }
        if self.constants != 0 {
            crate::host::CONSTANTS_IN_PLACE.add(0, self.constants);
        }
        if tablefill::counting() {
            tablefill::add(N::OnceConstants, self.constants);
            tablefill::add(N::OncePlaces, self.places);
            tablefill::add(N::OnceNamed, self.named);
            tablefill::add(N::OnceFirst, self.first);
        }
    }
}

impl Seen {
    #[inline]
    fn named_at_once(
        &mut self,
        list: &HostList,
        once: &mut AtOnce,
        r: &Record,
        kind: ResourceType,
        live: &Live,
        read: impl FnOnce() -> bool,
    ) -> Option<Entry> {
        let (base, slots) = once.region;
        let sight = stage::sight(r)?;
        let (index, texture) = (sight.index(), sight.texture());
        let n = stage::numbered_in(base, slots, index)?;
        if self.always.test(n) {
            once.named += 1;
            return Some(Entry::staged(index, Some(Lasts::List), texture));
        }
        let named = self.named.test(n);
        if naming_asks_nothing(sight.names()) {
            if named {
                once.named += 1;
            } else {
                once.first += 1;
                sight.note_used();
                if once.followed && let Some(taken) = stage::shown(r, live) {
                    crate::textures::events::timing_picked(taken.view());
                }
                self.named.set(n);
            }
            self.always.set(n);
            return Some(Entry::staged(index, Some(Lasts::List), texture));
        }
        if !named && !asks() {
            return None;
        }
        let mut ready = if named { self.ready(list, n, kind, texture) } else { None };
        if ready.is_none() && read() {
            if !asks() {
                return None;
            }
            ready = self.asked_at_once(list, r, kind, live, (n, index, texture))?;
        } else if !named {
            sight.note_used();
            self.named.set(n);
        }
        if named {
            once.named += 1;
        } else {
            once.first += 1;
        }
        Some(Entry::staged(index, ready, texture))
    }

    fn asked_at_once(
        &mut self,
        list: &HostList,
        r: &Record,
        kind: ResourceType,
        live: &Live,
        (n, index, texture): (usize, u32, bool),
    ) -> Option<Option<Lasts>> {
        let taken = stage::shown(r, live).filter(|taken| taken.index() == index)?;
        self.named.set(n);
        let steady = readable(list, kind, taken.view(), Some(&taken));
        #[cfg(feature = "diagnostics")]
        let steady = steady.filter(|_| taken.why() == 0);
        if let Some(steady) = steady {
            self.record_readiness(list, n, steady);
        }
        Some(self.ready(list, n, kind, texture))
    }
}

impl State {
    pub(in crate::submission::draw) fn at_once(&self, host: &HostHeap) -> Option<AtOnce> {
        if !on() {
            return None;
        }
        Some(AtOnce {
            region: self.staged_memo.region()?,
            fed: Fed::of(host),
            read: None,
            constants: 0,
            places: 0,
            named: 0,
            first: 0,
            followed: crate::textures::mips::timing::tracking(),
        })
    }

    #[inline]
    pub(in crate::submission::draw) fn entry_at_once(
        &mut self,
        list: &HostList,
        once: &mut AtOnce,
        words: &[u32; 8],
        kind: ResourceType,
        read: impl FnOnce() -> bool,
    ) -> Option<(Entry, bool)> {
        if !is_view(words) {
            return None;
        }
        if let Some((address, size)) = constants_in(words) {
            if address == 0 || size == 0 {
                return None;
            }
            let units = once.place(address, size, Who::TableCbv)?;
            once.constants += 1;
            return Some((Entry::lasting(CONSTANTS_IN_HEAP | units, Own::Place), false));
        }
        let r = Record::of(words);
        if let Some((at, len)) = stage::carried_bytes(&r) {
            let units = once.place(at, len, Who::TableSrv)?;
            once.places += 1;
            return Some((Entry::lasting(BYTES_IN_HEAP | units, Own::Place), true));
        }
        self.seen.named_at_once(list, once, &r, kind, &self.live, read).map(|entry| (entry, false))
    }

    #[cfg(feature = "diagnostics")]
    #[allow(clippy::too_many_arguments)]
    pub(in crate::submission::draw) fn check_at_once(
        &mut self,
        list: &HostList,
        (title, handle): (Option<u32>, u64),
        host: &HostHeap,
        heap_key: usize,
        kind: ResourceType,
        read: bool,
        record: Option<&[u32; 8]>,
        (at_once, place): &(Entry, bool),
    ) {
        static SAID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        tablefill::add(N::OnceCompared, 1);
        let found = self.entry_by_record(list, title, host, heap_key, handle, kind, read, record);
        let told = |entry: &Entry, place: bool| (entry.word, entry.own as u32, entry.texture, place);
        let found = found.map(|(entry, place)| told(&entry, place));
        if found != Some(told(at_once, *place)) {
            tablefill::add(N::OnceDifferent, 1);
            if SAID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 16 {
                tracing::warn!(
                    handle = format_args!("{handle:#x}"),
                    named = ?told(at_once, *place),
                    ?found,
                    ?kind,
                    "table lists check: an entry named from its record alone is not the one its steps find (the first \
                     16 are said)"
                );
            }
        }
    }
}

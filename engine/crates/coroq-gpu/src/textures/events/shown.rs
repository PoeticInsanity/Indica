// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, btree_map, hash_map};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU16, Ordering};

use crate::host::FastMap;

const BITS: u32 = 15;
const TOLD_EVERY: usize = 1 << 13;

pub(super) struct Filter([AtomicU16; 1 << BITS]);

pub(super) struct Claim<'a> {
    filter: &'a Filter,
    handle: u64,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.filter.change(self.handle, one_less);
    }
}

const fn one_more(count: u16) -> u16 {
    count.saturating_add(1)
}

const fn one_less(count: u16) -> u16 {
    match count {
        0 | u16::MAX => u16::MAX,
        n => n - 1,
    }
}

const fn bucket(handle: u64) -> usize {
    (handle.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (u64::BITS - BITS)) as usize
}

impl Filter {
    pub(super) const fn new() -> Self {
        Self([const { AtomicU16::new(0) }; 1 << BITS])
    }

    #[inline]
    pub(super) fn may_have(&self, handle: u64) -> bool {
        !enabled() || self.0[bucket(handle)].load(Ordering::Acquire) != 0
    }

    pub(super) fn claim(&self, handle: u64) -> Claim<'_> {
        self.change(handle, one_more);
        Claim { filter: self, handle }
    }

    fn change(&self, handle: u64, next: fn(u16) -> u16) {
        let _ = self.0[bucket(handle)].fetch_update(Ordering::AcqRel, Ordering::Relaxed, |n| Some(next(n)));
    }
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_SHOWN_FILTER").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "texture registry: a view slot that showed none of its textures is let go {} (COROQ_SHOWN_FILTER)",
            if on { "without its lock" } else { "under its lock" }
        );
        on
    })
}

enum Table<V> {
    Ordered(BTreeMap<u64, V>),
    Hashed(FastMap<u64, V>),
}

impl<V> Table<V> {
    fn insert(&mut self, handle: u64, value: V, new: impl FnOnce()) -> Option<V> {
        match self {
            Table::Ordered(map) => match map.entry(handle) {
                btree_map::Entry::Occupied(mut at) => return Some(at.insert(value)),
                btree_map::Entry::Vacant(at) => {
                    new();
                    at.insert(value);
                }
            },
            Table::Hashed(map) => match map.entry(handle) {
                hash_map::Entry::Occupied(mut at) => return Some(at.insert(value)),
                hash_map::Entry::Vacant(at) => {
                    new();
                    at.insert(value);
                }
            },
        }
        None
    }

    fn remove(&mut self, handle: &u64) -> Option<V> {
        match self {
            Table::Ordered(map) => map.remove(handle),
            Table::Hashed(map) => map.remove(handle),
        }
    }
}

pub(super) struct Counted<V> {
    table: Table<V>,
    filter: Option<&'static Filter>,
    told_from: usize,
}

impl<V> Default for Counted<V> {
    fn default() -> Self {
        Self { table: Table::Ordered(BTreeMap::new()), filter: None, told_from: usize::MAX }
    }
}

impl<V> Counted<V> {
    pub(super) fn new(filter: &'static Filter, by_place: bool, room: usize) -> Self {
        let table = if by_place {
            Table::Hashed(FastMap::with_capacity_and_hasher(room, Default::default()))
        } else {
            Table::Ordered(BTreeMap::new())
        };
        Self { table, filter: Some(filter), told_from: if by_place && room != 0 { TOLD_EVERY } else { usize::MAX } }
    }

    pub(super) fn get(&self, handle: &u64) -> Option<&V> {
        match &self.table {
            Table::Ordered(map) => map.get(handle),
            Table::Hashed(map) => map.get(handle),
        }
    }

    pub(super) fn contains_key(&self, handle: &u64) -> bool {
        self.get(handle).is_some()
    }

    pub(super) fn len(&self) -> usize {
        match &self.table {
            Table::Ordered(map) => map.len(),
            Table::Hashed(map) => map.len(),
        }
    }

    #[cfg(test)]
    pub(super) fn all(&self) -> Vec<(u64, &V)> {
        let mut all: Vec<(u64, &V)> = match &self.table {
            Table::Ordered(map) => map.iter().map(|(handle, value)| (*handle, value)).collect(),
            Table::Hashed(map) => map.iter().map(|(handle, value)| (*handle, value)).collect(),
        };
        all.sort_unstable_by_key(|(handle, _)| *handle);
        all
    }

    pub(super) fn insert(&mut self, handle: u64, value: V) -> Option<V> {
        let filter = self.filter;
        let old = self.table.insert(handle, value, || {
            if let Some(filter) = filter {
                filter.change(handle, one_more);
            }
        });
        if old.is_none() && self.len() >= self.told_from {
            self.tell();
        }
        old
    }

    #[cold]
    fn tell(&mut self) {
        self.told_from += TOLD_EVERY;
        tracing::info!(
            slots = self.len(),
            room = if let Table::Hashed(map) = &self.table { map.capacity() } else { 0 },
            "texture registry: the view slots that show its textures are more than ever, said once every {TOLD_EVERY}; \
             past its room the table moves under the registry's lock"
        );
    }

    pub(super) fn remove(&mut self, handle: &u64) -> Option<V> {
        let old = self.table.remove(handle);
        if let (Some(_), Some(filter)) = (&old, self.filter) {
            filter.change(*handle, one_less);
        }
        old
    }

    pub(super) fn hand_over(&mut self, handle: u64, to: &mut Self) {
        let Some(value) = self.table.remove(&handle) else { return };
        let old = to.table.insert(handle, value, || {});
        if let (Some(_), Some(filter)) = (&old, self.filter) {
            filter.change(handle, one_less);
        }
    }
}

#[derive(Default)]
pub(super) enum Slots {
    #[default]
    Empty,
    One(u64),
    Many(Vec<u64>),
}

impl Slots {
    pub(super) fn all(&self) -> &[u64] {
        match self {
            Slots::Empty => &[],
            Slots::One(slot) => std::slice::from_ref(slot),
            Slots::Many(slots) => slots,
        }
    }

    pub(super) fn push(&mut self, slot: u64) {
        match self {
            Slots::Empty => *self = Slots::One(slot),
            Slots::One(first) => *self = Slots::Many(vec![*first, slot]),
            Slots::Many(slots) => slots.push(slot),
        }
    }

    pub(super) fn remove(&mut self, slot: u64) {
        match self {
            Slots::Many(slots) => slots.retain(|one| *one != slot),
            Slots::One(only) if *only == slot => *self = Slots::Empty,
            _ => {}
        }
    }
}

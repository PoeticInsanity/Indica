// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU16, Ordering};

const BITS: u32 = 15;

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

pub(super) struct Counted<V> {
    map: BTreeMap<u64, V>,
    filter: Option<&'static Filter>,
}

impl<V> Default for Counted<V> {
    fn default() -> Self {
        Self { map: BTreeMap::new(), filter: None }
    }
}

impl<V> std::ops::Deref for Counted<V> {
    type Target = BTreeMap<u64, V>;
    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl<V> Counted<V> {
    pub(super) fn new(filter: &'static Filter) -> Self {
        Self { map: BTreeMap::new(), filter: Some(filter) }
    }

    pub(super) fn insert(&mut self, handle: u64, value: V) -> Option<V> {
        if let Some(filter) = self.filter {
            filter.change(handle, one_more);
        }
        let old = self.map.insert(handle, value);
        if let (Some(_), Some(filter)) = (&old, self.filter) {
            filter.change(handle, one_less);
        }
        old
    }

    pub(super) fn remove(&mut self, handle: &u64) -> Option<V> {
        let old = self.map.remove(handle);
        if let (Some(_), Some(filter)) = (&old, self.filter) {
            filter.change(*handle, one_less);
        }
        old
    }

    pub(super) fn hand_over<W>(&mut self, handle: u64, to: &mut Counted<W>, made: impl FnOnce(V) -> W) {
        let Some(value) = self.map.remove(&handle) else { return };
        match to.map.entry(handle) {
            Entry::Vacant(at) => {
                at.insert(made(value));
            }
            Entry::Occupied(mut at) => {
                at.insert(made(value));
                if let Some(filter) = self.filter {
                    filter.change(handle, one_less);
                }
            }
        }
    }
}

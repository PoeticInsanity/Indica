// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
#[cfg(feature = "diagnostics")]
use std::sync::atomic::{AtomicU64, Ordering};

use super::super::tables::Lasts;
use super::Seen;

pub(in crate::submission::draw) const STAGED_MEMO_LEN: usize = 512;
const STAGED_MEMO_SETS: usize = STAGED_MEMO_LEN / 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(in crate::submission::draw) struct StagedMemoEntry {
    pub(in crate::submission::draw) key: u64,
    pub(in crate::submission::draw) slot: u32,
    epoch: u16,
    pub(in crate::submission::draw) shape: u8,
    flags: u8,
}

const _: () = assert!(size_of::<StagedMemoEntry>() == 16);

impl StagedMemoEntry {
    pub(in crate::submission::draw) fn texture(self) -> bool {
        self.flags & 1 != 0
    }

    #[allow(dead_code)]
    pub(in crate::submission::draw) fn bias(self) -> u32 {
        u32::from(self.flags >> 1)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::submission::draw) struct StagedScope {
    pub(in crate::submission::draw) heap_key: usize,
    pub(in crate::submission::draw) list_id: u64,
    pub(in crate::submission::draw) live_serial: u64,
    pub(in crate::submission::draw) moved: u64,
    pub(in crate::submission::draw) seq: u64,
    pub(in crate::submission::draw) published: u64,
}

impl StagedScope {
    pub(in crate::submission::draw) fn now(heap_key: usize, list_id: u64, live_serial: u64) -> Self {
        use crate::submission::descriptor::stage;
        StagedScope {
            heap_key,
            list_id,
            live_serial,
            moved: stage::moved(),
            seq: stage::seq(),
            published: stage::published(),
        }
    }
}

pub(in crate::submission::draw) struct StagedMemo {
    pub(in crate::submission::draw) entries: Box<[[StagedMemoEntry; 2]; STAGED_MEMO_SETS]>,
    mru: [std::cell::Cell<u64>; STAGED_MEMO_SETS / 64],
    pub(in crate::submission::draw) epoch: u16,
    pub(in crate::submission::draw) scope: StagedScope,
    pub(in crate::submission::draw) enabled: bool,
    region: Option<(u32, u32)>,
}

#[cfg(feature = "diagnostics")]
pub(in crate::submission::draw) static STAGED_MEMO_COUNTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(in crate::submission::draw) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_STAGED_MEMO").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "descriptor tables: a list keeps the staged slots its records were found at and names them again without \
             the shared table while nothing moved (COROQ_STAGED_MEMO=0: off)"
        );
        on
    })
}

impl Default for StagedMemo {
    fn default() -> Self {
        Self {
            entries: Box::new([[StagedMemoEntry::default(); 2]; STAGED_MEMO_SETS]),
            mru: [const { std::cell::Cell::new(0) }; STAGED_MEMO_SETS / 64],
            epoch: 1,
            scope: StagedScope::default(),
            enabled: enabled(),
            region: None,
        }
    }
}

impl StagedMemo {
    #[inline(always)]
    fn mru_way(&self, index: usize) -> usize {
        ((self.mru[index >> 6].get() >> (index & 63)) & 1) as usize
    }

    #[inline(always)]
    fn set_mru(&self, index: usize, way: usize) {
        let word = &self.mru[index >> 6];
        let bit = 1u64 << (index & 63);
        if usize::from(word.get() & bit != 0) != way {
            word.set(word.get() ^ bit);
        }
    }

    #[inline]
    pub(in crate::submission::draw) fn sync(&mut self, scope: StagedScope) {
        if self.scope != scope {
            self.scope = scope;
            self.epoch = self.epoch.wrapping_add(1);
            if self.epoch == 0 {
                self.entries.fill([StagedMemoEntry::default(); 2]);
                self.epoch = 1;
            }
        }
    }

    #[inline]
    pub(in crate::submission::draw) fn sync_in(&mut self, scope: StagedScope, region: Option<(u32, u32)>) {
        self.region = region;
        self.sync(scope);
    }

    #[inline]
    pub(in crate::submission::draw) fn lies_in(&mut self, region: (u32, u32)) {
        self.region = Some(region);
    }

    #[inline]
    pub(in crate::submission::draw) fn region(&self) -> Option<(u32, u32)> {
        self.region
    }

    #[inline]
    pub(in crate::submission::draw) fn observe_move(&mut self, moved: u64) {
        if moved != self.scope.moved {
            self.sync(StagedScope { moved, ..self.scope });
        }
    }

    #[inline]
    pub(in crate::submission::draw) fn key(r: &crate::submission::descriptor::Record) -> u64 {
        (u64::from(r.generation) << 32) | u64::from(r.i)
    }

    #[inline]
    pub(in crate::submission::draw) fn index(key: u64) -> usize {
        (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - STAGED_MEMO_SETS.ilog2())) as usize
    }

    #[inline]
    pub(in crate::submission::draw) fn insert(&mut self, key: u64, slot: u32, texture: bool, shape: u8, shift: u8) {
        if !self.enabled || key == 0 || shift >= 16 {
            return;
        }
        let index = Self::index(key);
        let lru = self.mru_way(index) ^ 1;
        let epoch = self.epoch;
        let ways = &mut self.entries[index];
        let way = if ways[0].key == key && ways[0].epoch == epoch {
            0
        } else if ways[1].key == key && ways[1].epoch == epoch {
            1
        } else if ways[0].epoch != epoch {
            0
        } else if ways[1].epoch != epoch {
            1
        } else {
            lru
        };
        ways[way] = StagedMemoEntry { key, slot, epoch, shape, flags: (shift << 1) | u8::from(texture) };
        self.set_mru(index, way);
    }

    #[inline]
    pub(in crate::submission::draw) fn read_again(
        &self,
        key: u64,
        region: (u32, u32),
        word: u32,
        seen: &mut Seen,
        ready: impl FnOnce(&mut Seen, usize, bool) -> Option<Lasts>,
    ) -> Option<(bool, Lasts)> {
        let (entry, lasts) = self.repeat(key, region, seen, true, None, ready)?;
        (entry.slot == word).then_some((entry.texture(), lasts?))
    }

    #[inline]
    pub(in crate::submission::draw) fn repeat(
        &self,
        key: u64,
        (base, slots): (u32, u32),
        seen: &mut Seen,
        read: bool,
        shape: Option<u8>,
        ready: impl FnOnce(&mut Seen, usize, bool) -> Option<Lasts>,
    ) -> Option<(StagedMemoEntry, Option<Lasts>)> {
        if !self.enabled {
            return None;
        }
        let index = Self::index(key);
        let ways = &self.entries[index];
        let way = usize::from(ways[0].key != key || ways[0].epoch != self.epoch);
        let e = ways[way];
        let result = if key != 0
            && e.epoch == self.epoch
            && e.key == key
            && shape.is_none_or(|expected| e.shape == expected)
            && let Some(n) = crate::submission::descriptor::stage::numbered_in(base, slots, e.slot)
            && seen.named.test(n)
        {
            let lasts = ready(seen, n, e.texture());
            self.set_mru(index, way);
            (lasts.is_some() || !read).then_some((e, lasts))
        } else {
            None
        };
        #[cfg(feature = "diagnostics")]
        STAGED_MEMO_COUNTS[usize::from(result.is_none())].fetch_add(1, Ordering::Relaxed);
        result
    }
}

#[cfg(test)]
mod tests;

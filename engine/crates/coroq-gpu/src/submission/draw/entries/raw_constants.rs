// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
#[cfg(feature = "diagnostics")]
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use super::super::HeldResource;

pub(in crate::submission::draw) type Key = (usize, usize, u64, u64, u32);

#[derive(Default)]
pub(in crate::submission::draw) struct RawConstants {
    slots: crate::host::FastMap<Key, u32>,
    scope: ((u64, u64), u64),
    held: HeldBuffers,
}

pub(in crate::submission::draw) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_TABLE_RAW_CACHE").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "descriptor tables: a list makes one raw view per place of constants in an engine buffer and names it \
             again (COROQ_TABLE_RAW_CACHE=0: one view per entry)"
        );
        on
    })
}

#[cfg(feature = "diagnostics")]
pub(in crate::submission::draw) static HITS: AtomicU64 = AtomicU64::new(0);

impl RawConstants {
    pub(in crate::submission::draw) fn scope(&mut self, refresh: (u64, u64), seq: u64) {
        if self.scope != (refresh, seq) {
            self.scope = (refresh, seq);
            self.slots.clear();
        }
    }

    pub(in crate::submission::draw) fn get(&self, key: &Key) -> Option<u32> {
        let slot = self.slots.get(key).copied();
        #[cfg(feature = "diagnostics")]
        if slot.is_some() {
            HITS.fetch_add(1, Ordering::Relaxed);
        }
        slot
    }

    pub(in crate::submission::draw) fn insert(&mut self, key: Key, slot: u32) {
        self.slots.insert(key, slot);
    }

    pub(in crate::submission::draw) fn hold(
        &mut self,
        buffer: &ID3D12Resource,
        lease: Option<&std::sync::Arc<crate::memory::direct_slab::DirectLease>>,
        held: &mut Vec<HeldResource>,
    ) {
        let key = lease.map_or_else(|| buffer.as_raw() as usize, |l| std::sync::Arc::as_ptr(l) as usize);
        self.held.hold(key, || {
            held.push(HeldResource(crate::submission::descriptor::host::KeptResource::new(buffer.clone(), lease.cloned())))
        });
    }

    pub(in crate::submission::draw) fn clear(&mut self) {
        self.slots.clear();
        self.scope = ((0, 0), 0);
        self.held = HeldBuffers::default();
    }

    #[cfg(test)]
    pub(in crate::submission::draw) fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

#[derive(Default)]
struct HeldBuffers {
    ids: [usize; 4],
    next: usize,
}

impl HeldBuffers {
    fn hold(&mut self, id: usize, retain: impl FnOnce()) {
        if !self.ids.contains(&id) {
            retain();
            self.ids[self.next] = id;
            self.next = (self.next + 1) & 3;
        }
    }
}

#[cfg(test)]
mod tests;

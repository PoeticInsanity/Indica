// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_UNORDERED_ACCESS, ID3D12Resource};

use super::{HostList, create_rt_buffer};

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_TRANSIENT_POOL").ok().as_deref());
        tracing::info!(
            on,
            most_mb = SPARES_MOST_BYTES >> 20,
            tight_most_mb = SPARES_TIGHT_BYTES >> 20,
            "host ray tracing: the buffers of a build call's own passes are {} (COROQ_RT_TRANSIENT_POOL)",
            if on {
                "kept for later calls once their list is reset, by kind and size, within 64 MB (16 MB on a card of less \
                 than 10 GB); spares not asked for in a second are let go, and none are kept while the card's memory is \
                 under pressure or near its target"
            } else {
                "made anew every call"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

const SPARES_MOST: usize = 32;
const SPARES_MOST_BYTES: u64 = 64 << 20;
const SPARES_TIGHT_BYTES: u64 = 16 << 20;
const POOLED_MOST: u64 = 32 << 20;

const READ: usize = 0;
const SCRATCH: usize = 1;

struct Spare {
    resource: ID3D12Resource,
    cap: u64,
}
unsafe impl Send for Spare {}

struct Spares {
    kept: Vec<Spare>,
    bytes: u64,
    asked: bool,
}

static SPARES: [Mutex<Spares>; 2] = [
    Mutex::new(Spares { kept: Vec::new(), bytes: 0, asked: false }),
    Mutex::new(Spares { kept: Vec::new(), bytes: 0, asked: false }),
];

fn spares(kind: usize) -> std::sync::MutexGuard<'static, Spares> {
    SPARES[kind].lock().unwrap_or_else(|e| e.into_inner())
}

static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
const REUSED: usize = 0;
const MADE: usize = 1;
const LET_GO: usize = 2;

static LIVE_BYTES: AtomicU64 = AtomicU64::new(0);

pub(super) fn live_bytes() -> u64 {
    LIVE_BYTES.load(Ordering::Relaxed)
}

#[cfg(feature = "diagnostics")]
pub(super) fn taken() -> [u64; 3] {
    COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed))
}

fn limit_for(tight: bool, pressed: bool, figures: Option<crate::memory::card_budget::Figures>) -> u64 {
    let near_target = figures.is_some_and(|f| f.budget != 0 && f.used.saturating_add(f.reserve()) >= f.target());
    if pressed || near_target {
        0
    } else if tight {
        SPARES_TIGHT_BYTES
    } else {
        SPARES_MOST_BYTES
    }
}

fn limit() -> u64 {
    let limit = limit_for(
        super::slab_size::tight_card(),
        crate::memory::card_budget::pressure::level() != 0,
        crate::memory::card_budget::figures(),
    );
    if limit == 0 {
        drain();
    }
    limit
}

fn drain() {
    for kind in [READ, SCRATCH] {
        let gone = {
            let mut s = spares(kind);
            if s.kept.is_empty() {
                continue;
            }
            s.bytes = 0;
            std::mem::take(&mut s.kept)
        };
        let_go(gone);
    }
}

fn let_go(gone: Vec<Spare>) {
    COUNTS[LET_GO].fetch_add(gone.len() as u64, Ordering::Relaxed);
    LIVE_BYTES.fetch_sub(gone.iter().map(|s| s.cap).sum(), Ordering::Relaxed);
    crate::host::retire(gone.into_iter().map(|s| s.resource).collect::<Vec<_>>());
}

struct Pooled {
    resource: Option<ID3D12Resource>,
    cap: u64,
    kind: usize,
    poolable: bool,
}
unsafe impl Send for Pooled {}

impl Drop for Pooled {
    fn drop(&mut self) {
        let Some(resource) = self.resource.take() else { return };
        let limit = if self.poolable { limit() } else { 0 };
        let excess = if limit == 0 {
            Some(resource)
        } else {
            let mut s = spares(self.kind);
            if fits(s.kept.len(), s.bytes, self.cap, limit) {
                s.bytes += self.cap;
                s.kept.push(Spare { resource, cap: self.cap });
                None
            } else {
                Some(resource)
            }
        };
        if excess.is_some() {
            LIVE_BYTES.fetch_sub(self.cap, Ordering::Relaxed);
        }
        drop(excess);
    }
}

fn fits(kept: usize, bytes: u64, cap: u64, limit: u64) -> bool {
    cap <= POOLED_MOST.min(limit) && kept < SPARES_MOST && bytes.saturating_add(cap) <= limit
}

fn pick(kept: &[Spare], need: u64) -> Option<usize> {
    let most = need.saturating_mul(4).max(256 << 10);
    kept.iter()
        .enumerate()
        .filter(|(_, s)| s.cap >= need && s.cap <= most)
        .min_by_key(|(_, s)| s.cap)
        .map(|(i, _)| i)
}

fn cap_for(need: u64) -> u64 {
    if need <= POOLED_MOST { need.next_power_of_two().max(64 << 10) } else { need }
}

pub(super) fn take(l: &HostList, size: u64, read: bool, what: &'static str) -> Option<ID3D12Resource> {
    if !on() {
        return create_rt_buffer(size, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, what);
    }
    let need = size.max(256).next_multiple_of(256);
    let kind = if read { READ } else { SCRATCH };
    let limit = limit();
    let poolable = need <= POOLED_MOST.min(limit);
    let reused = poolable
        .then(|| {
            let mut s = spares(kind);
            s.asked = true;
            pick(&s.kept, need).map(|i| {
                let spare = s.kept.swap_remove(i);
                s.bytes -= spare.cap;
                spare
            })
        })
        .flatten();
    let (resource, cap) = match reused {
        Some(spare) => {
            COUNTS[REUSED].fetch_add(1, Ordering::Relaxed);
            (spare.resource, spare.cap)
        }
        None => {
            let cap = if poolable { cap_for(need) } else { need };
            let resource = create_rt_buffer(cap, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, what)?;
            COUNTS[MADE].fetch_add(1, Ordering::Relaxed);
            LIVE_BYTES.fetch_add(cap, Ordering::Relaxed);
            (resource, cap)
        }
    };
    l.hold(Box::new(Pooled { resource: Some(resource.clone()), cap, kind, poolable }));
    Some(resource)
}

pub(super) fn sweep() {
    if !on() {
        return;
    }
    if limit() == 0 {
        return;
    }
    for kind in [READ, SCRATCH] {
        let gone = {
            let Ok(mut s) = SPARES[kind].try_lock() else { continue };
            if std::mem::replace(&mut s.asked, false) || s.kept.is_empty() {
                continue;
            }
            s.bytes = 0;
            std::mem::take(&mut s.kept)
        };
        let_go(gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::card_budget::Figures;

    #[test]
    fn the_pool_keeps_small_buffers_within_its_bounds() {
        assert_eq!(cap_for(256), 64 << 10);
        assert_eq!(cap_for(100 << 10), 128 << 10);
        assert_eq!(cap_for(POOLED_MOST + 256), POOLED_MOST + 256);
        assert!(fits(0, 0, 64 << 10, SPARES_MOST_BYTES));
        assert!(!fits(SPARES_MOST, 0, 64 << 10, SPARES_MOST_BYTES));
        assert!(!fits(0, SPARES_MOST_BYTES - 1024, 64 << 10, SPARES_MOST_BYTES));
        assert!(!fits(0, 0, POOLED_MOST + 256, SPARES_MOST_BYTES));
        assert!(fits(0, 0, SPARES_TIGHT_BYTES, SPARES_TIGHT_BYTES));
        assert!(!fits(0, 0, SPARES_TIGHT_BYTES + 256, SPARES_TIGHT_BYTES));
        assert!(!fits(0, 0, 64 << 10, 0));
        assert!(wanted(None) && !wanted(Some("off")));
    }

    #[test]
    fn pressure_or_the_reserve_reaching_the_target_keeps_no_spares() {
        assert_eq!(limit_for(true, false, None), SPARES_TIGHT_BYTES);
        assert_eq!(limit_for(false, false, None), SPARES_MOST_BYTES);
        assert_eq!(limit_for(false, true, None), 0);
        let mut f = Figures { budget: 0, system: 0, used: 1, shared: 0 };
        assert_eq!(limit_for(true, false, Some(f)), SPARES_TIGHT_BYTES);
        f.budget = 8 << 30;
        f.used = f.target() - f.reserve() - 1;
        assert_eq!(limit_for(true, false, Some(f)), SPARES_TIGHT_BYTES);
        f.used += 1;
        assert_eq!(limit_for(true, false, Some(f)), 0);
        f.used = f.budget;
        assert_eq!(limit_for(false, false, Some(f)), 0);
    }
}

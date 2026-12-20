// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::ID3D12PipelineState;

pub(crate) const SLOW_LOAD_US: u64 = 20_000;
const RECHECK_US: u64 = 100_000;
const RECHECK_MOST: u64 = 16_384;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DriverWork {
    pub(crate) loads: u64,
    pub(crate) load_us: u64,
    pub(crate) slow: u64,
    pub(crate) slow_us: u64,
    pub(crate) compiled: u64,
    pub(crate) compiled_us: u64,
    pub(crate) same: u64,
    pub(crate) differs: u64,
}

impl DriverWork {
    pub(crate) fn since(&self, before: &DriverWork) -> DriverWork {
        DriverWork {
            loads: self.loads.saturating_sub(before.loads),
            load_us: self.load_us.saturating_sub(before.load_us),
            slow: self.slow.saturating_sub(before.slow),
            slow_us: self.slow_us.saturating_sub(before.slow_us),
            compiled: self.compiled.saturating_sub(before.compiled),
            compiled_us: self.compiled_us.saturating_sub(before.compiled_us),
            same: self.same.saturating_sub(before.same),
            differs: self.differs.saturating_sub(before.differs),
        }
    }
}

static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static LONGEST_US: AtomicU64 = AtomicU64::new(0);
static RECHECKED: AtomicU64 = AtomicU64::new(0);

const LOADS: usize = 0;
const LOAD_US: usize = 1;
const SLOW: usize = 2;
const SLOW_US: usize = 3;
const COMPILED: usize = 4;
const COMPILED_US: usize = 5;
const SAME: usize = 6;
const DIFFERS: usize = 7;

pub(crate) fn driver_work() -> DriverWork {
    let at = |i: usize| COUNTS[i].load(Relaxed);
    DriverWork {
        loads: at(LOADS),
        load_us: at(LOAD_US),
        slow: at(SLOW),
        slow_us: at(SLOW_US),
        compiled: at(COMPILED),
        compiled_us: at(COMPILED_US),
        same: at(SAME),
        differs: at(DIFFERS),
    }
}

pub(crate) fn take_longest_us() -> u64 {
    LONGEST_US.swap(0, Relaxed)
}

fn us(took: Duration) -> u64 {
    u64::try_from(took.as_micros()).unwrap_or(u64::MAX)
}

pub(super) fn slow(us: u64) -> bool {
    us >= SLOW_LOAD_US
}

pub(super) fn loaded(took: Duration, pso: &ID3D12PipelineState, stored: &[u8]) {
    let us = us(took);
    COUNTS[LOADS].fetch_add(1, Relaxed);
    COUNTS[LOAD_US].fetch_add(us, Relaxed);
    LONGEST_US.fetch_max(us, Relaxed);
    if !slow(us) {
        return;
    }
    COUNTS[SLOW].fetch_add(1, Relaxed);
    COUNTS[SLOW_US].fetch_add(us, Relaxed);
    if us >= RECHECK_US && recheck_on() && RECHECKED.fetch_add(1, Relaxed) < RECHECK_MOST {
        recheck(pso, stored, us);
    }
}

pub(super) fn compiled(took: Duration) {
    let us = us(took);
    COUNTS[COMPILED].fetch_add(1, Relaxed);
    COUNTS[COMPILED_US].fetch_add(us, Relaxed);
    LONGEST_US.fetch_max(us, Relaxed);
}

pub(super) fn fresh_for_driver() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PREP_DRIVER_FRESH").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!(
                target: coroq_base::logging::PRECOMPILE,
                "precompile: every pipeline compiled again without its blob, so that the driver compiles it and keeps \
                 it in its own cache, and its blob replaced by the driver's new one (COROQ_PREP_DRIVER_FRESH=1)"
            );
        }
        on
    })
}

fn recheck_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_BLOB_RECHECK_SLOW").map_or(true, |v| v.trim() != "0"))
}

fn recheck(pso: &ID3D12PipelineState, stored: &[u8], us: u64) {
    let Ok(fresh) = (unsafe { pso.GetCachedBlob() }) else {
        return;
    };
    let fresh = unsafe {
        let len = fresh.GetBufferSize();
        if len == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(fresh.GetBufferPointer().cast::<u8>(), len)
        }
    };
    if same(fresh, stored) {
        COUNTS[SAME].fetch_add(1, Relaxed);
        return;
    }
    if COUNTS[DIFFERS].fetch_add(1, Relaxed) == 0 {
        tracing::info!(
            ms = us / 1000,
            stored_bytes = stored.len(),
            now_bytes = fresh.len(),
            "pipeline blobs: a pipeline the driver took long to create from its blob gives another blob now: the \
             stored one does not spare the driver its compile; the driver work line counts them \
             (COROQ_BLOB_RECHECK_SLOW, =0 off)"
        );
    }
}

fn same(fresh: &[u8], stored: &[u8]) -> bool {
    fresh == stored
}

#[cfg(test)]
mod tests {
    use super::{DriverWork, same, slow};

    #[test]
    fn a_load_of_twenty_ms_or_more_is_the_drivers_compile() {
        assert!(!slow(19_999));
        assert!(slow(20_000));
        assert!(slow(1_065_000));
    }

    #[test]
    fn the_minute_takes_the_difference_and_never_goes_below_zero() {
        let before = DriverWork { loads: 10, load_us: 500, slow: 2, slow_us: 300, compiled: 1, compiled_us: 40, same: 1, differs: 0 };
        let now = DriverWork { loads: 25, load_us: 900, slow: 2, slow_us: 300, compiled: 1, compiled_us: 40, same: 3, differs: 1 };
        let d = now.since(&before);
        assert_eq!((d.loads, d.load_us, d.slow, d.compiled, d.same, d.differs), (15, 400, 0, 0, 2, 1));
        assert_eq!(before.since(&now).loads, 0);
    }

    #[test]
    fn blobs_compare_by_their_bytes() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"abcd"));
    }
}

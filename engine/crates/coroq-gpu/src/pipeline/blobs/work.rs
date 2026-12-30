// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12PipelineState;

pub(crate) const SLOW_LOAD_US: u64 = 20_000;
const RECHECK_MOST: u64 = 16_384;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DriverWork {
    pub(crate) loads: u64,
    pub(crate) load_us: u64,
    pub(crate) slow: u64,
    pub(crate) slow_us: u64,
    pub(crate) again: u64,
    pub(crate) again_us: u64,
    pub(crate) again_most_us: u64,
    pub(crate) compiled: u64,
    pub(crate) compiled_us: u64,
    pub(crate) same: u64,
    pub(crate) differs: u64,
}

impl DriverWork {
    pub(crate) const AGAIN_US: u64 = 100_000;

    pub(crate) fn since(&self, before: &DriverWork) -> DriverWork {
        DriverWork {
            loads: self.loads.saturating_sub(before.loads),
            load_us: self.load_us.saturating_sub(before.load_us),
            slow: self.slow.saturating_sub(before.slow),
            slow_us: self.slow_us.saturating_sub(before.slow_us),
            again: self.again.saturating_sub(before.again),
            again_us: self.again_us.saturating_sub(before.again_us),
            again_most_us: self.again_most_us,
            compiled: self.compiled.saturating_sub(before.compiled),
            compiled_us: self.compiled_us.saturating_sub(before.compiled_us),
            same: self.same.saturating_sub(before.same),
            differs: self.differs.saturating_sub(before.differs),
        }
    }
}

static COUNTS: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];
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
const AGAIN: usize = 8;
const AGAIN_TIME: usize = 9;
const AGAIN_MOST: usize = 10;

thread_local! {
    static CALL: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

pub(super) fn call<T>(driver: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let made = driver();
    CALL.set(began.elapsed());
    made
}

pub(crate) fn driver_work() -> DriverWork {
    let at = |i: usize| COUNTS[i].load(Relaxed);
    DriverWork {
        loads: at(LOADS),
        load_us: at(LOAD_US),
        slow: at(SLOW),
        slow_us: at(SLOW_US),
        again: at(AGAIN),
        again_us: at(AGAIN_TIME),
        again_most_us: at(AGAIN_MOST),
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

pub(super) fn loaded(pso: &ID3D12PipelineState, stored: &[u8]) {
    let us = us(CALL.get());
    COUNTS[LOADS].fetch_add(1, Relaxed);
    COUNTS[LOAD_US].fetch_add(us, Relaxed);
    LONGEST_US.fetch_max(us, Relaxed);
    if !slow(us) {
        return;
    }
    COUNTS[SLOW].fetch_add(1, Relaxed);
    COUNTS[SLOW_US].fetch_add(us, Relaxed);
    if us < DriverWork::AGAIN_US {
        return;
    }
    COUNTS[AGAIN].fetch_add(1, Relaxed);
    COUNTS[AGAIN_TIME].fetch_add(us, Relaxed);
    COUNTS[AGAIN_MOST].fetch_max(us, Relaxed);
    if recheck_on() && RECHECKED.fetch_add(1, Relaxed) < RECHECK_MOST {
        recheck(pso, stored, us);
    }
}

pub(super) fn compiled() {
    let us = us(CALL.get());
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
    use super::{CALL, DriverWork, call, same, slow};
    use std::time::Duration;

    #[test]
    fn a_load_of_twenty_ms_or_more_is_the_drivers_compile() {
        assert!(!slow(19_999));
        assert!(slow(20_000));
        assert!(slow(1_065_000));
    }

    #[test]
    fn the_minute_takes_the_difference_and_never_goes_below_zero() {
        let before = DriverWork {
            loads: 10,
            load_us: 500,
            slow: 2,
            slow_us: 300,
            again: 1,
            again_us: 200,
            again_most_us: 200,
            compiled: 1,
            compiled_us: 40,
            same: 1,
            differs: 0,
        };
        let now = DriverWork { loads: 25, load_us: 900, again: 4, again_us: 1_100, again_most_us: 700, same: 3, differs: 1, ..before };
        let d = now.since(&before);
        assert_eq!((d.loads, d.load_us, d.slow, d.compiled, d.same, d.differs), (15, 400, 0, 0, 2, 1));
        assert_eq!((d.again, d.again_us, d.again_most_us), (3, 900, 700));
        assert_eq!(before.since(&now).loads, 0);
    }

    #[test]
    fn only_the_drivers_own_call_is_timed() {
        let wait = Duration::from_millis(30);
        std::thread::sleep(wait);
        assert_eq!(call(|| 7), 7);
        assert!(CALL.get() < wait);
        call(|| std::thread::sleep(wait));
        assert!(CALL.get() >= wait);
    }

    #[test]
    fn blobs_compare_by_their_bytes() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"abcd"));
    }
}

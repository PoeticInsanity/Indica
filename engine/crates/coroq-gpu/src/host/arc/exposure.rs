// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::host::HostList;
use crate::host::vendor_profile::{self, Lever};
use crate::submission::barriers::{
    ACCESS_COMMON, ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_ALL, SYNC_COMPUTE_SHADING,
};

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const CLEARS: &str = "d511f57ab09c0a90";

pub(crate) const SUMS: &str = "214cae4f6e1ef745";

pub(crate) const METERS: &str = "e622b718b6d9b057";

pub(crate) const FLUSH: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_ALL, SYNC_COMPUTE_SHADING],
    access: [ACCESS_COMMON, ACCESS_COMMON],
};

pub(crate) const WAIT: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_COMPUTE_SHADING, SYNC_COMPUTE_SHADING],
    access: [ACCESS_UNORDERED_ACCESS, ACCESS_UNORDERED_ACCESS],
};

static RECORDED: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_ON: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn waited_for(hash: &str) -> bool {
    [SUMS, METERS].iter().any(|program| hash.eq_ignore_ascii_case(program))
}

fn waits_for(hash: &str, flush: bool) -> &'static [GlobalBarrier] {
    if hash.eq_ignore_ascii_case(SUMS) {
        if flush { &[FLUSH, WAIT] } else { &[WAIT] }
    } else if hash.eq_ignore_ascii_case(METERS) && flush {
        &[FLUSH]
    } else {
        &[]
    }
}

fn flushes(asked: bool, vendor: u32, device: u32) -> bool {
    asked || !(vendor == vendor_profile::INTEL && device & 0xff00 == 0x5600)
}

fn flush() -> bool {
    static FLUSH: OnceLock<bool> = OnceLock::new();
    *FLUSH.get_or_init(|| {
        let asked = vendor_profile::asked(std::env::var(Lever::ArcExposureWait.switch()).ok().as_deref()).is_some();
        let (vendor, device) = crate::host::profile_card();
        flushes(asked, vendor, device)
    })
}

fn wanted(value: Option<&str>, vendor: u32) -> bool {
    vendor_profile::state(Lever::ArcExposureWait, value, vendor) == Some(true)
}

fn on() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_ON.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let value = std::env::var(Lever::ArcExposureWait.switch()).ok();
        let vendor = vendor_profile::vendor();
        let on = wanted(value.as_deref(), vendor);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            vendor = format_args!("{vendor:#06x}"),
            flush = on && flush(),
            "Arc exposure wait: barriers ahead of the title's exposure sums and meter, the full flush but on \
             Alchemist (COROQ_ARC_EXPOSURE_WAIT: auto on Intel cards, 0 off, 1 on with the flush)"
        );
        on
    })
}

pub(crate) fn before_dispatch(list: &HostList, hash: &str) {
    if !on() {
        return;
    }
    let waits = waits_for(hash, flush());
    for &barrier in waits {
        #[cfg(feature = "diagnostics")]
        list.note_op(|| {
            format!(
                "wait (ours, before an exposure dispatch): global {}",
                barrier.text()
            )
        });
        list.list7.global_barrier(barrier);
    }
    if !waits.is_empty() && RECORDED.fetch_add(waits.len() as u64, Relaxed) == 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            program = hash,
            barriers = waits.len(),
            "Arc exposure wait: the first barriers recorded ahead of an exposure dispatch"
        );
    }
}

#[test]
fn alchemist_keeps_the_wait_without_the_flush() {
    assert!(flushes(false, vendor_profile::INTEL, 0xe20b), "Battlemage");
    assert!(!flushes(false, vendor_profile::INTEL, 0x56a0), "Alchemist");
    assert!(flushes(true, vendor_profile::INTEL, 0x56a0), "set on Alchemist");
    assert_eq!(waits_for(SUMS, false), &[WAIT]);
    assert!(waits_for(METERS, false).is_empty());
    assert_eq!(waits_for(SUMS, true), &[FLUSH, WAIT]);
}

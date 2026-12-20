// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use coroq_base::logging::PRECOMPILE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counters {
    working_set: usize,
    private: usize,
}

fn sample() -> Option<Counters> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb) };
    (ok != 0).then_some(Counters { working_set: c.WorkingSetSize, private: c.PrivateUsage })
}

fn empty_working_set() -> bool {
    use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe { K32EmptyWorkingSet(GetCurrentProcess()) != 0 }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_PRECOMPILE_TRIM").is_none_or(|v| v != "0");
        tracing::info!(
            target: PRECOMPILE,
            on,
            "precompile: with the threads held back by the physical memory and most of the working set shared or \
             file-backed, that working set is trimmed once (COROQ_PRECOMPILE_TRIM=0: never)"
        );
        on
    })
}

fn trim_worth(c: Counters) -> bool {
    c.private != 0 && c.private <= c.working_set / 4 && c.working_set.saturating_sub(c.private) >= 2 << 30
}

fn describe(c: Option<Counters>) -> String {
    c.map_or_else(
        || "unavailable".to_owned(),
        |c| format!("working set {} MiB, private {} MiB", c.working_set >> 20, c.private >> 20),
    )
}

fn recover(
    attempted: &AtomicBool,
    mut sample: impl FnMut() -> Option<Counters>,
    trim: impl FnOnce() -> bool,
) -> bool {
    if attempted.load(Ordering::Relaxed) {
        return false;
    }
    let Some(before) = sample() else { return false };
    if !trim_worth(before) || attempted.swap(true, Ordering::Relaxed) {
        return false;
    }
    let trimmed = trim();
    let after = sample();
    tracing::info!(
        target: PRECOMPILE,
        "precompile: the working set trim {} (before: {}, after: {})",
        if trimmed { "succeeded" } else { "failed" },
        describe(Some(before)),
        describe(after),
    );
    trimmed
}

pub(super) fn try_trim() -> bool {
    static ATTEMPTED: AtomicBool = AtomicBool::new(false);
    if ATTEMPTED.load(Ordering::Relaxed) || !on() {
        return false;
    }
    recover(&ATTEMPTED, sample, empty_working_set)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters(resident_mib: usize, private_mib: usize) -> Option<Counters> {
        Some(Counters { working_set: resident_mib << 20, private: private_mib << 20 })
    }

    #[test]
    fn reads_the_process_counters() {
        let c = sample().unwrap();
        assert!(c.working_set > 0 && c.private > 0);
    }

    #[test]
    fn skips_missing_samples_and_private_pressure() {
        let attempted = AtomicBool::new(false);
        for mut c in [None, counters(4096, 0), counters(512, 1024), counters(2559, 512), counters(4096, 1025)] {
            assert!(!recover(&attempted, || c.take(), || unreachable!()));
        }
        assert!(recover(&attempted, || counters(2560, 512), || true));
    }

    #[test]
    fn a_large_shared_working_set_is_trimmed_only_once_even_on_failure() {
        for success in [false, true] {
            let attempted = AtomicBool::new(false);
            let mut samples = [counters(15514, 723), counters(1024, 723)].into_iter();
            assert_eq!(recover(&attempted, || samples.next().unwrap(), || success), success);
            assert_eq!(samples.len(), 0);
            assert!(!recover(&attempted, || unreachable!(), || unreachable!()));
        }
    }
}

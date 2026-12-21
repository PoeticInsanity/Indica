// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;

const SITES: usize = 64;
pub(super) const REPORTS_PER_SITE: u32 = 8;
pub(super) const SWITCH: &str = "COROQ_FIRST_CHANCE_LIMIT";

pub(super) struct Site {
    at: AtomicUsize,
    seen: AtomicU32,
}

impl Site {
    pub(super) const fn new() -> Self {
        Self { at: AtomicUsize::new(0), seen: AtomicU32::new(0) }
    }
}

static TABLE: [Site; SITES] = [const { Site::new() }; SITES];
static LIMITED: AtomicBool = AtomicBool::new(true);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Report,
    Quiet,
    Repeated(u32),
}

pub(super) fn read_switch() {
    LIMITED.store(limited(std::env::var(SWITCH).ok().as_deref()), Ordering::Relaxed);
}

fn limited(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn verdict(code: i32, at: usize) -> Verdict {
    if !LIMITED.load(Ordering::Relaxed) {
        return Verdict::Report;
    }
    verdict_in(&TABLE, code, at)
}

fn verdict_in(sites: &[Site], code: i32, at: usize) -> Verdict {
    if code != EXCEPTION_ACCESS_VIOLATION || at == 0 {
        return Verdict::Report;
    }
    for site in sites {
        let owner = match site.at.compare_exchange(0, at, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => at,
            Err(current) => current,
        };
        if owner != at {
            continue;
        }
        let n = site.seen.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        return if n <= REPORTS_PER_SITE {
            Verdict::Report
        } else if n.is_power_of_two() {
            Verdict::Repeated(n)
        } else {
            Verdict::Quiet
        };
    }
    Verdict::Report
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::{EXCEPTION_BREAKPOINT, EXCEPTION_ILLEGAL_INSTRUCTION, EXCEPTION_INT_DIVIDE_BY_ZERO};

    const AV: i32 = EXCEPTION_ACCESS_VIOLATION;

    #[test]
    fn only_access_violations_are_limited() {
        let sites = [const { Site::new() }; 4];
        for _ in 0..=REPORTS_PER_SITE * 4 {
            verdict_in(&sites, AV, 0x1000);
        }
        assert_ne!(verdict_in(&sites, AV, 0x1000), Verdict::Report);
        for code in [EXCEPTION_BREAKPOINT, EXCEPTION_ILLEGAL_INSTRUCTION, EXCEPTION_INT_DIVIDE_BY_ZERO] {
            for _ in 0..100 {
                assert_eq!(verdict_in(&sites, code, 0x1000), Verdict::Report, "{code:#x}");
            }
        }
    }

    #[test]
    fn a_repeating_site_is_reported_a_few_times_then_summarized() {
        let sites = [const { Site::new() }; 4];
        for _ in 0..REPORTS_PER_SITE {
            assert_eq!(verdict_in(&sites, AV, 0x1000), Verdict::Report);
        }
        let mut summaries = Vec::new();
        for _ in REPORTS_PER_SITE..1024 {
            match verdict_in(&sites, AV, 0x1000) {
                Verdict::Quiet => {}
                Verdict::Repeated(n) => summaries.push(n),
                Verdict::Report => panic!("reported again past the limit"),
            }
        }
        assert_eq!(summaries, [16, 32, 64, 128, 256, 512, 1024]);
        assert_eq!(verdict_in(&sites, AV, 0x2000), Verdict::Report);
    }

    #[test]
    fn a_full_table_and_a_null_address_still_report() {
        let sites = [const { Site::new() }; 2];
        for at in [0x10, 0x20] {
            for _ in 0..=REPORTS_PER_SITE {
                verdict_in(&sites, AV, at);
            }
        }
        for _ in 0..100 {
            assert_eq!(verdict_in(&sites, AV, 0x30), Verdict::Report);
            assert_eq!(verdict_in(&sites, AV, 0), Verdict::Report);
        }
    }

    #[test]
    fn the_switch_reads_zero_as_every_report() {
        assert!(limited(None));
        assert!(limited(Some("1")));
        assert!(!limited(Some("0")));
        assert!(!limited(Some(" 0 ")));
    }
}

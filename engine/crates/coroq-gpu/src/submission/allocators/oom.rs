// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

static RELIEF_UNTIL: AtomicU64 = AtomicU64::new(0);

const RELIEF_MS: u64 = 3_000;

const WAITS_MS: [u64; 5] = [10, 50, 200, 500, 1_000];

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_OOM_RETRY").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "command lists: a list or an allocator the host refuses for lack of memory is {} (COROQ_OOM_RETRY=0: the \
             first refusal stands)",
            if on {
                "tried again up to five times over about two seconds, after the kept allocators are let go and idle host \
                 copies of title memory go sooner"
            } else {
                "not tried again"
            }
        );
        on
    })
}

pub(crate) fn relieving() -> bool {
    relieving_at(RELIEF_UNTIL.load(Relaxed), crate::host::now_ms())
}

fn relieving_at(until: u64, now: u64) -> bool {
    until != 0 && now < until
}

fn relieve() {
    RELIEF_UNTIL.store(crate::host::now_ms() + RELIEF_MS, Relaxed);
    let allocators = super::relieve();
    static TOLD: AtomicU32 = AtomicU32::new(0);
    if TOLD.fetch_add(1, Relaxed) < 32 {
        tracing::warn!(
            free_allocators = allocators,
            "out of host memory: kept command allocators let go, idle host copies go sooner; trying again"
        );
    }
}

fn out_of_memory() -> windows::core::HRESULT {
    windows::Win32::Foundation::E_OUTOFMEMORY
}

pub(crate) fn again_on_oom<T>(make: impl FnMut() -> windows::core::Result<T>) -> windows::core::Result<T> {
    if !on() {
        let mut make = make;
        return make();
    }
    again_on_oom_with(make, relieve, |ms| std::thread::sleep(std::time::Duration::from_millis(ms)))
}

fn again_on_oom_with<T>(
    mut make: impl FnMut() -> windows::core::Result<T>,
    mut relieve: impl FnMut(),
    mut wait: impl FnMut(u64),
) -> windows::core::Result<T> {
    let mut result = make();
    for ms in WAITS_MS {
        match &result {
            Err(e) if e.code() == out_of_memory() => {
                relieve();
                wait(ms);
                result = make();
            }
            _ => break,
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(code: u32) -> windows::core::Error {
        windows::core::Error::from(windows::core::HRESULT(code as i32))
    }

    #[test]
    fn relief_lasts_until_its_moment_and_is_off_when_never_asked_for() {
        assert!(!relieving_at(0, 0));
        assert!(!relieving_at(0, 5_000));
        assert!(relieving_at(8_000, 5_000));
        assert!(relieving_at(8_000, 7_999));
        assert!(!relieving_at(8_000, 8_000));
        assert!(!relieving_at(8_000, 9_000));
    }

    #[test]
    fn only_out_of_memory_is_tried_again() {
        for code in [0x8007_0057_u32, 0x887A_0005, 0x887A_0006] {
            let (mut tries, mut relieved) = (0, 0);
            let r: windows::core::Result<()> = again_on_oom_with(
                || {
                    tries += 1;
                    Err(refused(code))
                },
                || relieved += 1,
                |_| {},
            );
            assert_eq!(r.unwrap_err().code().0 as u32, code);
            assert_eq!((tries, relieved), (1, 0), "{code:#x}");
        }
    }

    #[test]
    fn a_make_that_succeeds_is_called_once_with_no_relief_and_no_wait() {
        let (mut tries, mut relieved, mut waited) = (0, 0, 0);
        let r = again_on_oom_with(
            || {
                tries += 1;
                Ok(7)
            },
            || relieved += 1,
            |ms| waited += ms,
        );
        assert_eq!(r.unwrap(), 7);
        assert_eq!((tries, relieved, waited), (1, 0, 0));
    }

    #[test]
    fn out_of_memory_is_relieved_and_tried_again_until_made() {
        let (mut tries, mut relieved, mut waited) = (0, 0, Vec::new());
        let r = again_on_oom_with(
            || {
                tries += 1;
                if tries < 3 { Err(refused(0x8007_000E)) } else { Ok(7) }
            },
            || relieved += 1,
            |ms| waited.push(ms),
        );
        assert_eq!(r.unwrap(), 7);
        assert_eq!((tries, relieved), (3, 2));
        assert_eq!(waited, [10, 50]);
    }

    #[test]
    fn out_of_memory_is_tried_again_five_times_at_most() {
        let (mut tries, mut relieved, mut waited) = (0, 0, 0);
        let r: windows::core::Result<()> = again_on_oom_with(
            || {
                tries += 1;
                Err(refused(0x8007_000E))
            },
            || relieved += 1,
            |ms| waited += ms,
        );
        assert_eq!(r.unwrap_err().code(), out_of_memory());
        assert_eq!((tries, relieved, waited), (6, 5, 1_760));
    }

    #[test]
    fn a_later_other_refusal_ends_the_tries() {
        let mut tries = 0;
        let r: windows::core::Result<()> = again_on_oom_with(
            || {
                tries += 1;
                Err(refused(if tries == 1 { 0x8007_000E } else { 0x887A_0005 }))
            },
            || {},
            |_| {},
        );
        assert_eq!(r.unwrap_err().code().0 as u32, 0x887A_0005);
        assert_eq!(tries, 2);
    }
}

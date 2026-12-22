// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12PipelineState;
use windows::core::Interface;

const STRIPES: usize = 64;
const SLOTS: usize = 1 << 16;

static LOCKS: [Mutex<()>; STRIPES] = [const { Mutex::new(()) }; STRIPES];
static BOUND: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];

fn parse(value: Option<&str>) -> bool {
    value
        .map(str::trim)
        .is_none_or(|v| !["", "0", "off", "false", "no"].iter().any(|off| v.eq_ignore_ascii_case(off)))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse(std::env::var("COROQ_PSO_FIRST_BIND_LOCK").ok().as_deref());
        tracing::info!(
            on,
            "pipelines: {} (COROQ_PSO_FIRST_BIND_LOCK)",
            if on {
                "a pipeline's first bind runs on one thread at a time, its later binds take no lock"
            } else {
                "a pipeline's first bind may run on several threads at once"
            }
        );
        on
    })
}

fn mixed(key: usize) -> u64 {
    (key as u64 >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn stripe(mixed: u64) -> usize {
    (mixed >> 58) as usize & (STRIPES - 1)
}

fn slot(mixed: u64) -> usize {
    (mixed >> 48) as usize & (SLOTS - 1)
}

#[inline]
pub(in crate::host::compute_queue) fn run<R>(pso: &ID3D12PipelineState, bind: impl FnOnce() -> R) -> R {
    if !on() {
        return bind();
    }
    run_keyed(pso.as_raw() as usize, bind)
}

#[inline]
fn run_keyed<R>(key: usize, bind: impl FnOnce() -> R) -> R {
    let mixed = mixed(key);
    if BOUND[slot(mixed)].load(Ordering::Acquire) == key {
        return bind();
    }
    first(key, mixed, bind)
}

#[cold]
#[inline(never)]
fn first<R>(key: usize, mixed: u64, bind: impl FnOnce() -> R) -> R {
    let _held = LOCKS[stripe(mixed)].lock().unwrap_or_else(|e| e.into_inner());
    let result = bind();
    BOUND[slot(mixed)].store(key, Ordering::Release);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::SeqCst;

    #[test]
    fn the_lock_is_on_unless_turned_off() {
        for value in [None, Some("1"), Some("on"), Some(" yes "), Some("TRUE")] {
            assert!(parse(value), "{value:?}");
        }
        for value in [Some(""), Some("0"), Some(" off\r"), Some("FALSE"), Some("No")] {
            assert!(!parse(value), "{value:?}");
        }
    }

    #[test]
    fn stripes_and_slots_spread_aligned_addresses() {
        let keys = (0..256usize).map(|i| 0x1_2340_0000 + i * 0x100);
        let stripes: std::collections::HashSet<usize> = keys.clone().map(|k| stripe(mixed(k))).collect();
        let slots: std::collections::HashSet<usize> = keys.map(|k| slot(mixed(k))).collect();
        assert!(stripes.len() > STRIPES / 2, "{} stripes used", stripes.len());
        assert!(slots.len() > 250, "{} slots used", slots.len());
    }

    #[test]
    fn first_binds_of_one_pipeline_never_overlap_and_later_binds_skip_the_lock() {
        let inside = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        let key = 0x7ff0_1234_5670;
        let bind = || {
            if BOUND[slot(mixed(key))].load(SeqCst) == key {
                return;
            }
            let now = inside.fetch_add(1, SeqCst) + 1;
            most.fetch_max(now, SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(2));
            inside.fetch_sub(1, SeqCst);
        };
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    start.wait();
                    run_keyed(key, bind);
                });
            }
        });
        assert_eq!(most.load(SeqCst), 1, "first binds overlapped");
        let _held = LOCKS[stripe(mixed(key))].lock().unwrap();
        assert_eq!(run_keyed(key, || 7), 7);
    }
}

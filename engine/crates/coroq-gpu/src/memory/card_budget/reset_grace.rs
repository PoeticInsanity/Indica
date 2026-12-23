// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) const GRACE: Duration = Duration::from_secs(20);

static CHANGES: AtomicU64 = AtomicU64::new(0);
static AT: Mutex<Option<(Instant, u64, u64)>> = Mutex::new(None);
static PLACED: AtomicU64 = AtomicU64::new(0);
static REFUSED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static SAID: AtomicBool = AtomicBool::new(true);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PLACE_AT_RESET").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "card memory: for {} s after an upscaler change in play, copies of title memory are placed on the card by \
             the use at the change and what the new render targets add to it, up to the target, while the title makes \
             them again (COROQ_PLACE_AT_RESET: on unless 0)",
            GRACE.as_secs()
        );
        on
    })
}

pub(crate) fn changed(used: u64, target: u64) {
    if !on() {
        return;
    }
    let n = CHANGES.fetch_add(1, Relaxed) + 1;
    PLACED.store(0, Relaxed);
    for r in &REFUSED {
        r.store(0, Relaxed);
    }
    *AT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((Instant::now(), used, n));
    SAID.store(false, Relaxed);
    tracing::info!(
        "card memory: upscaler change {n} at a use of {} MB of a target of {} MB: for {} s copies of title memory are \
         placed on the card by that use, up to the target (COROQ_PLACE_AT_RESET)",
        used >> 20,
        target >> 20,
        GRACE.as_secs()
    );
}

pub(crate) fn used_at_change() -> Option<u64> {
    let at = *AT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (when, used, n) = at?;
    if when.elapsed() < GRACE {
        return Some(used);
    }
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            "card memory: the {} s after upscaler change {n} are over: copies of title memory placed on the card by the \
             use at the change {} MB, refused {} ({} MB, those went to the PC's memory)",
            GRACE.as_secs(),
            PLACED.load(Relaxed) >> 20,
            REFUSED[0].load(Relaxed),
            REFUSED[1].load(Relaxed) >> 20
        );
    }
    None
}

pub(crate) fn fits(used_now: u64, at_change: u64, placed: u64, bytes: u64, target: u64) -> bool {
    used_now.min(at_change).saturating_add(placed).saturating_add(bytes) <= target
}

pub(crate) fn place(used_now: u64, at_change: u64, bytes: u64, target: u64) -> bool {
    let may = super::rules::claim(&PLACED, bytes, |placed| fits(used_now, at_change, placed, bytes, target));
    if !may {
        REFUSED[0].fetch_add(1, Relaxed);
        REFUSED[1].fetch_add(bytes, Relaxed);
    }
    may
}

#[test]
fn copies_after_a_change_are_placed_by_the_use_at_the_change() {
    const MB: u64 = 1 << 20;
    assert!(fits(11_508 * MB, 8_769 * MB, 0, 400 * MB, 9_289 * MB));
    assert!(!fits(11_508 * MB, 8_769 * MB, 400 * MB, 200 * MB, 9_289 * MB));
    assert!(fits(8_000 * MB, 8_769 * MB, 0, 1_200 * MB, 9_289 * MB));
    assert!(!fits(8_000 * MB, 8_769 * MB, 0, 1_400 * MB, 9_289 * MB));
}

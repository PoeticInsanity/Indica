// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};

const WORLD_DRAWS: f64 = 1000.0;
const SETTLE_SECONDS: u64 = 5;

const LOADING: u8 = 0;
const WORLD: u8 = 1;
const SETTLED: u8 = 2;

static STATE: AtomicU8 = AtomicU8::new(LOADING);
static TARGETS: AtomicU64 = AtomicU64::new(0);
static SEEN: AtomicU64 = AtomicU64::new(0);
static QUIET: AtomicU64 = AtomicU64::new(0);

pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("COROQ_WORLD_TARGETS_ROOM").is_ok_and(|v| matches!(v.trim(), "0" | "off" | "false"));
        tracing::info!(
            on,
            "card memory: room for the first world frame's targets {} (COROQ_WORLD_TARGETS_ROOM, on by default: \
             ordinary textures leave 15 % of the budget, at most 3 GiB, while the world loads, then 4 %, at most \
             768 MiB, until the targets settle; =0: no room kept)",
            if on { "kept" } else { "not kept" }
        );
        on
    })
}

pub(crate) fn target_made() {
    TARGETS.fetch_add(1, Relaxed);
}

pub(crate) fn second(draws_per_frame: f64) {
    if !on() {
        return;
    }
    let made = TARGETS.load(Relaxed);
    let quiet = made == SEEN.swap(made, Relaxed);
    let state = STATE.load(Relaxed);
    let (next, quiet_seconds) = step(state, draws_per_frame >= WORLD_DRAWS, quiet, QUIET.load(Relaxed));
    QUIET.store(quiet_seconds, Relaxed);
    if next != state {
        STATE.store(next, Relaxed);
        tracing::info!(
            "card memory: room for the world's targets: {}",
            if next == WORLD { "the world draws; a smaller part stays kept" } else { "the targets settled; nothing kept" }
        );
    }
}

fn step(state: u8, world: bool, quiet: bool, quiet_seconds: u64) -> (u8, u64) {
    match state {
        LOADING if world => (WORLD, 0),
        WORLD if world && quiet => {
            let seconds = quiet_seconds + 1;
            (if seconds >= SETTLE_SECONDS { SETTLED } else { WORLD }, seconds)
        }
        WORLD => (WORLD, 0),
        other => (other, quiet_seconds),
    }
}

fn kept_for(state: u8, budget: u64) -> u64 {
    match state {
        LOADING => (budget / 100 * 15).min(3 << 30),
        WORLD => (budget / 100 * 4).min(768 << 20),
        _ => 0,
    }
}

pub(crate) fn holds_back(bytes: u64) -> bool {
    if !on() {
        return false;
    }
    let state = STATE.load(Relaxed);
    if state == SETTLED {
        return false;
    }
    super::figures().is_some_and(|f| {
        f.budget != 0 && f.used.saturating_add(bytes) > f.budget.saturating_sub(kept_for(state, f.budget))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_world_starts_at_a_thousand_draws_and_settles_after_quiet_seconds() {
        assert_eq!(step(LOADING, false, true, 0), (LOADING, 0));
        assert_eq!(step(LOADING, true, false, 0), (WORLD, 0));
        let mut at = (WORLD, 0);
        for _ in 0..SETTLE_SECONDS - 1 {
            at = step(at.0, true, true, at.1);
            assert_eq!(at.0, WORLD);
        }
        assert_eq!(step(at.0, true, false, at.1), (WORLD, 0), "a new target restarts the count");
        assert_eq!(step(at.0, true, true, at.1).0, SETTLED);
        assert_eq!(step(SETTLED, false, false, 3), (SETTLED, 3), "settled is kept for the run");
    }

    #[test]
    fn the_kept_room_scales_with_the_budget() {
        let small = 7 << 30;
        assert_eq!(kept_for(LOADING, small), small / 100 * 15);
        assert_eq!(kept_for(WORLD, small), small / 100 * 4);
        assert_eq!(kept_for(LOADING, 24 << 30), 3 << 30);
        assert_eq!(kept_for(WORLD, 24 << 30), 768 << 20);
        assert_eq!(kept_for(SETTLED, small), 0);
    }
}

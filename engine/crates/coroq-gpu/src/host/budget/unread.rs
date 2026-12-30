// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::diag::turns::Turns;

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_CLAMP_BUDGET_READ_ONLY";
const LINE_EVERY: u64 = 5;

static SPARED: AtomicU64 = AtomicU64::new(0);
static ZEROED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(std::env::var(SWITCH).ok().as_deref().map(str::trim), Some("1" | "on" | "true"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "indirect dispatches in parts: the counters of a list are {} ({SWITCH}: off by default, 1 on)",
            if on { "zeroed only for a launch that reads them" } else { "zeroed at its first launch, read or not" }
        );
        on
    })
}

pub(super) fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && TURNS.on()
}

pub(super) fn spared() {
    SPARED.fetch_add(1, Relaxed);
}

pub(super) fn zeroed(after_unread: bool) {
    ZEROED[usize::from(after_unread)].fetch_add(1, Relaxed);
}

pub(in crate::host) fn second(frames: f64) {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !asked() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    let frames = FRAMES.swap(0, Relaxed);
    let spared = SPARED.swap(0, Relaxed);
    let [first, later] = ZEROED.each_ref().map(|count| count.swap(0, Relaxed));
    if spared + first + later > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            "counters of the launches in parts, {frames} images: {spared} lists began without zeroing them, {later} of \
             them zeroed them later for a launch that reads them, {first} zeroed them first ({SWITCH})"
        );
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod timing;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use timing::Timing;

const NOTHING: u64 = u64::MAX;

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("COROQ_SHADER_BADGE").is_ok_and(|v| v.trim() == "0"))
}

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

struct State {
    timing: Timing,
    shown_at: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { timing: Timing::new(), shown_at: None });
static IDLE: AtomicBool = AtomicBool::new(true);
static COUNT: AtomicU64 = AtomicU64::new(NOTHING);

pub(super) fn count() -> Option<u64> {
    Some(COUNT.load(Ordering::Acquire)).filter(|&count| count != NOTHING)
}

pub(super) fn frame() {
    let on = ON.load(Ordering::Relaxed) && enabled();
    let pending = if on { crate::pipeline::waited_for() } else { 0 };
    if pending == 0 && IDLE.load(Ordering::Acquire) {
        return;
    }
    let now = Instant::now();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !on {
        state.timing = Timing::new();
    }
    let count = if on { state.timing.step(now, pending) } else { None };
    COUNT.store(count.unwrap_or(NOTHING), Ordering::Release);
    IDLE.store(state.timing.idle(), Ordering::Release);
    match (count, state.shown_at) {
        (Some(_), None) => {
            state.shown_at = Some(now);
            tracing::info!("shader badge: shown ({pending} shaders to make)");
        }
        (None, Some(at)) => {
            state.shown_at = None;
            let why = if on { "all made" } else { "off" };
            tracing::info!("shader badge: gone after {:.1} s ({why})", now.saturating_duration_since(at).as_secs_f32());
        }
        _ => {}
    }
}

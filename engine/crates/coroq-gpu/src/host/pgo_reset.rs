// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub(crate) const SWITCH: &str = "COROQ_PGO_RESET_AFTER_COMPILE";

static ON_PGO_RESET: OnceLock<fn() -> bool> = OnceLock::new();

pub fn on_pgo_reset(reset: fn() -> bool) {
    let _ = ON_PGO_RESET.set(reset);
}

pub fn pgo_reset_after_compile() -> bool {
    static ARMED: OnceLock<bool> = OnceLock::new();
    *ARMED.get_or_init(|| std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1"))
}

struct Gate {
    steady: AtomicU32,
    done: AtomicBool,
}

impl Gate {
    const fn new() -> Gate {
        Gate { steady: AtomicU32::new(0), done: AtomicBool::new(false) }
    }

    fn should_trigger(&self, draws: f64, dropped: f64, making: u64) -> bool {
        if self.done.load(Ordering::Relaxed) {
            return false;
        }
        if draws >= 500.0 && dropped < 1.0 && making <= 4 {
            let reports = self.steady.fetch_add(1, Ordering::Relaxed) + 1;
            reports >= 2 && !self.done.swap(true, Ordering::SeqCst)
        } else {
            self.steady.store(0, Ordering::Relaxed);
            false
        }
    }
}

static GATE: Gate = Gate::new();

#[cold]
#[inline(never)]
fn reset(draws: f64, dropped: f64, making: u64) {
    let (draws, dropped) = (draws as u64, dropped as u64);
    match ON_PGO_RESET.get().map(|reset| reset()) {
        Some(true) => tracing::info!(
            draws,
            dropped,
            making,
            "profile: start-up and shader compilation are over and the game is steady: the instrumented build's \
             counters are reset ({SWITCH})"
        ),
        Some(false) => {
            tracing::info!(draws, dropped, making, "profile: {SWITCH}=1 does nothing: this build is not instrumented")
        }
        None => tracing::warn!("profile: {SWITCH}=1 is set but no counter reset is registered"),
    }
}

pub(super) fn after_report(draws: f64, dropped: f64, making: u64) {
    if pgo_reset_after_compile() && GATE.should_trigger(draws, dropped, making) {
        reset(draws, dropped, making);
    }
}

#[cfg(test)]
mod tests {
    use super::Gate;

    #[test]
    fn triggers_once_after_two_steady_reports_and_starts_over_on_a_compile_burst() {
        let gate = Gate::new();
        assert!(!gate.should_trigger(600.0, 0.0, 0));
        assert!(!gate.should_trigger(600.0, 0.0, 10));
        assert!(!gate.should_trigger(600.0, 0.0, 2));
        assert!(gate.should_trigger(600.0, 0.0, 0));
        assert!(!gate.should_trigger(600.0, 0.0, 0));
    }
}

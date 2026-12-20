// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use super::Reason;

const STOCK_AFTER_FALLBACKS: u32 = 4;
const STRIPPED_AFTER_RECONSTRUCTIONS: u32 = 16;
const WINDOW: u64 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Runs {
    denoising: bool,
    fallbacks: u32,
    reconstructions: u32,
}

impl Runs {
    const fn new() -> Self {
        Self { denoising: true, fallbacks: 0, reconstructions: 0 }
    }

    fn evaluated(&mut self, reconstructed: bool) -> bool {
        if reconstructed {
            self.fallbacks = 0;
            self.reconstructions = self.reconstructions.saturating_add(1);
            if !self.denoising && self.reconstructions >= STRIPPED_AFTER_RECONSTRUCTIONS {
                self.denoising = true;
            }
        } else {
            self.reconstructions = 0;
            self.fallbacks = self.fallbacks.saturating_add(1);
            if self.denoising && self.fallbacks > STOCK_AFTER_FALLBACKS {
                self.denoising = false;
            }
        }
        self.denoising
    }
}

static RUNS: Mutex<Runs> = Mutex::new(Runs::new());
static DENOISING: AtomicBool = AtomicBool::new(true);
static LAST: AtomicU64 = AtomicU64::new(0);

pub(crate) fn wanted<T>(guides: &Result<T, Reason>) -> bool {
    let passing = match guides {
        Ok(_) => true,
        Err(reason) => matches!(
            reason,
            Reason::Waiting | Reason::NoCamera | Reason::GuidesMissing | Reason::GuidesFailed | Reason::CardMemory
        ),
    };
    passing && !super::ended_for_the_run()
}

pub(crate) fn evaluated(wanted: bool, reconstructed: Option<bool>) {
    match reconstructed {
        Some(by_rr) => crate::presentation::upscale::raw_shadows::took(wanted && by_rr),
        None => crate::presentation::upscale::raw_shadows::stopped(),
    }
    if !wanted {
        forget();
        return;
    }
    let Some(reconstructed) = reconstructed else { return };
    LAST.store(crate::submission::frame::current().max(1), Relaxed);
    let mut runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    let was = runs.denoising;
    let now = runs.evaluated(reconstructed);
    DENOISING.store(now, Relaxed);
    if was != now {
        if now {
            tracing::info!(
                frames = runs.reconstructions,
                "DLSS Ray Reconstruction: denoising again, the title's reflection denoisers stripped"
            );
        } else {
            tracing::info!(
                frames = runs.fallbacks,
                "DLSS Ray Reconstruction: Super Resolution answers frame after frame, the title's reflection denoisers \
                 restored"
            );
        }
    }
}

pub(crate) fn forget() {
    LAST.store(0, Relaxed);
    *RUNS.lock().unwrap_or_else(|e| e.into_inner()) = Runs::new();
    DENOISING.store(true, Relaxed);
}

pub(crate) fn denoising() -> bool {
    let last = LAST.load(Relaxed);
    last != 0 && crate::submission::frame::current().saturating_sub(last) <= WINDOW && DENOISING.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::{Runs, STOCK_AFTER_FALLBACKS, STRIPPED_AFTER_RECONSTRUCTIONS};

    #[test]
    fn the_title_denoisers_come_back_only_after_super_resolution_answers_for_a_while() {
        let mut runs = Runs::new();
        for _ in 0..STOCK_AFTER_FALLBACKS {
            assert!(runs.evaluated(false));
        }
        assert!(!runs.evaluated(false), "the fifth answer of Super Resolution in a row restores them");
        for _ in 1..STRIPPED_AFTER_RECONSTRUCTIONS {
            assert!(!runs.evaluated(true));
        }
        assert!(runs.evaluated(true), "sixteen reconstructions in a row strip them again");

        let mut flicker = Runs::new();
        for _ in 0..40 {
            for _ in 0..STOCK_AFTER_FALLBACKS {
                assert!(flicker.evaluated(false));
            }
            assert!(flicker.evaluated(true), "one reconstruction starts the count again");
        }
    }
}

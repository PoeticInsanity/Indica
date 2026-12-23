// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};

static EARLY: AtomicBool = AtomicBool::new(false);

pub fn phase_wait_ready() {
    super::PHASES_HOOKED.store(true, Ordering::Relaxed);
    super::world_load::hooked();
    if std::env::var_os("COROQ_START_MENU_INPUT").is_none_or(|v| v != "0") {
        EARLY.store(true, Ordering::Release);
    }
}

fn hold(active: bool, guarded: bool, listed: bool, covered: bool) -> bool {
    active && (!guarded || !listed || covered)
}

pub(super) fn blocked(covered: bool) -> bool {
    hold(
        super::HOLD.load(Ordering::Relaxed),
        EARLY.load(Ordering::Acquire),
        super::LISTED_QUEUED.load(Ordering::Acquire) && super::LISTING.get().is_some(),
        covered,
    )
}

pub(in crate::pipeline) fn hold_over() -> bool {
    super::LISTED_QUEUED.load(Ordering::Acquire) && !super::HOLD.load(Ordering::Relaxed)
}

pub fn hold_menu_devices() -> bool {
    blocked(crate::presentation::splash::is_holding())
}

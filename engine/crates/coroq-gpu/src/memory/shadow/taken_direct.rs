// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::diag::turns::Turns;

static TURNS: Turns = Turns::of("COROQ_TAKEN_DIRECT");
static RINGS: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::host::gpu_upload::taken_direct();
        tracing::info!(
            on,
            "taken buffers: the members of the rings the title rewrites {} (COROQ_TAKEN_DIRECT=1 where the processor \
             reaches the card's memory; COROQ_TURNS=COROQ_TAKEN_DIRECT:4f compares both)",
            if on {
                "are card memory a write lock's close writes in place"
            } else {
                "go up at a write lock's close by upload memory and the copy queue"
            }
        );
        on
    })
}

pub(super) fn this_turn() -> bool {
    on() && TURNS.on()
}

fn rings() -> MutexGuard<'static, BTreeSet<usize>> {
    RINGS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn ring_made(start: usize) {
    rings().insert(start);
}

pub(super) fn let_go(start: usize) {
    rings().remove(&start);
}

pub(super) fn rewritten(start: usize) -> bool {
    on() && rings().contains(&start)
}

pub(super) fn members() -> Vec<usize> {
    rings().iter().copied().collect()
}

#[cfg(test)]
mod tests;

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_ALIAS_UNWRITTEN").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "alias pool: a buffer whose program is left out {} (COROQ_ALIAS_UNWRITTEN)",
            if on {
                "has memory of its own, so what reads it finds zeros and not the bytes of another member"
            } else {
                "shares memory as the others do"
            }
        );
        on
    })
}

struct Known {
    placement: u64,
    starts: BTreeSet<usize>,
}

impl Known {
    const fn new() -> Known {
        Known { placement: 0, starts: BTreeSet::new() }
    }

    fn add(&mut self, start: usize, placement: u64) -> bool {
        if self.placement != placement {
            self.placement = placement;
            self.starts.clear();
        }
        self.starts.insert(start)
    }

    fn has(&self, start: usize, placement: u64) -> bool {
        self.placement == placement && self.starts.contains(&start)
    }
}

static KNOWN: Mutex<Known> = Mutex::new(Known::new());
static FOUND: AtomicU64 = AtomicU64::new(0);

fn known() -> std::sync::MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn has(start: usize) -> bool {
    FOUND.load(Relaxed) != 0 && known().has(start, crate::memory::regions::pool_placements())
}

pub(crate) fn keep_apart(start: u64, bytes: u64) -> bool {
    if !on() || crate::memory::regions::pool_range_of(start as usize).is_none() {
        return false;
    }
    if !known().add(start as usize, crate::memory::regions::pool_placements()) {
        return false;
    }
    let found = FOUND.fetch_add(1, Relaxed) + 1;
    let made_before = crate::memory::shadow::let_go_owned(start);
    if found <= 32 {
        tracing::info!(
            made_before,
            "alias pool: the buffer at {start:#x}+{bytes:#x}, which a program left out would write, or which the image in the middle reads \
             as the title's image left it, gets memory of its own (COROQ_ALIAS_UNWRITTEN; the first 32 are said)"
        );
    }
    true
}

#[cfg(test)]
#[test]
fn a_buffer_known_once_stays_apart_until_the_pool_is_laid_out_again() {
    let mut known = Known::new();
    assert!(!known.has(0x1000, 1));
    assert!(known.add(0x1000, 1) && known.add(0x9000, 1));
    assert!(!known.add(0x1000, 1));
    assert!(known.has(0x1000, 1) && known.has(0x9000, 1) && !known.has(0x2000, 1));
    assert!(!known.has(0x1000, 2));
    assert!(known.add(0x2000, 2));
    assert!(known.has(0x2000, 2) && !known.has(0x1000, 2) && !known.has(0x9000, 2));
}

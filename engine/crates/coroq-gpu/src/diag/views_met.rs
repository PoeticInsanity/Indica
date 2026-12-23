// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static MET: AtomicU64 = AtomicU64::new(0);

pub(crate) fn add(views: usize) {
    MET.fetch_add(views as u64, Relaxed);
}

pub fn total() -> u64 {
    MET.load(Relaxed)
}

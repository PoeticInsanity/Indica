// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::{Acquire, Release};

static PUBLISHED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn published() -> u64 {
    PUBLISHED.load(Acquire)
}

pub(crate) fn note_published() {
    PUBLISHED.fetch_add(1, Release);
}

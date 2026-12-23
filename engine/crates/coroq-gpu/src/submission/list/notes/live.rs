// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::Acquire, Ordering::Release};
use std::sync::{Arc, Mutex, MutexGuard};

use super::Notes;

static LIVE: Mutex<Vec<Arc<Notes>>> = Mutex::new(Vec::new());
static COUNT: AtomicUsize = AtomicUsize::new(0);

fn live() -> MutexGuard<'static, Vec<Arc<Notes>>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn begin(notes: &Arc<Notes>) {
    let mut live = live();
    live.push(Arc::clone(notes));
    COUNT.store(live.len(), Release);
}

pub(super) fn end(notes: &Notes) {
    let mut live = live();
    let ended = live.iter().position(|of| std::ptr::eq(&raw const **of, notes)).map(|at| live.remove(at));
    COUNT.store(live.len(), Release);
    drop(live);
    drop(ended);
}

pub(super) fn any() -> bool {
    COUNT.load(Acquire) != 0
}

pub(super) fn owing() -> Vec<(Arc<Notes>, u64)> {
    if !any() {
        return Vec::new();
    }
    live().iter().filter(|notes| notes.owes()).map(|notes| (Arc::clone(notes), notes.tape.written())).collect()
}

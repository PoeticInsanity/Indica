// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::Acquire, Ordering::Release};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use super::Notes;

type Lists = Arc<Vec<Arc<Notes>>>;

static LIVE: LazyLock<Mutex<Lists>> = LazyLock::new(Mutex::default);
static COUNT: AtomicUsize = AtomicUsize::new(0);

fn live() -> MutexGuard<'static, Lists> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn begin(notes: &Arc<Notes>) {
    let mut live = live();
    let lists = Arc::make_mut(&mut live);
    lists.push(Arc::clone(notes));
    COUNT.store(lists.len(), Release);
}

pub(super) fn end(notes: &Notes) {
    let mut live = live();
    let lists = Arc::make_mut(&mut live);
    let ended = lists.iter().position(|of| std::ptr::eq(&raw const **of, notes)).map(|at| lists.remove(at));
    COUNT.store(lists.len(), Release);
    drop(live);
    drop(ended);
}

pub(super) fn now() -> Lists {
    Arc::clone(&live())
}

pub(super) fn any() -> bool {
    COUNT.load(Acquire) != 0
}

pub(super) fn owing() -> Vec<(Arc<Notes>, u64)> {
    if !any() {
        return Vec::new();
    }
    now().iter().filter(|notes| notes.owes()).map(|notes| (Arc::clone(notes), notes.tape.written())).collect()
}

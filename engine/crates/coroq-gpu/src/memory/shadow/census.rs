// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError};
use std::time::{Duration, Instant};

use crate::diag::lock_waits::{self, Lock, Site};

#[derive(Clone, Copy)]
pub(super) enum Path {
    Piece,
    Kept,
    Fast,
    Read,
    Create,
}

#[derive(Clone, Copy)]
pub(super) enum Cause {
    Register,
    Remove,
    Reclass,
    Store,
    Release,
}

#[repr(align(64))]
struct Counts([AtomicU64; 7]);

impl Counts {
    const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; 7])
    }

    fn take(&self) -> [u64; 7] {
        self.0.each_ref().map(|n| n.swap(0, Relaxed))
    }

    fn read<'a, T>(&self, lock: &'a RwLock<T>, lookup: bool, site: Site) -> RwLockReadGuard<'a, T> {
        match lock.try_read() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(err)) => err.into_inner(),
            Err(TryLockError::WouldBlock) => {
                let (start, ahead) = (Instant::now(), lock_waits::ahead(Lock::Copies));
                let guard = lock.read().unwrap_or_else(PoisonError::into_inner);
                self.0[5 + usize::from(lookup)]
                    .fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
                lock_waits::waited_behind(Lock::Copies, start, ahead, site);
                guard
            }
        }
    }
}

static READERS: [Counts; 128] = [const { Counts::new() }; 128];
static WRITERS: Counts = Counts::new();

thread_local! {
    static LANE: &'static Counts = {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        &READERS[NEXT.fetch_add(1, Relaxed) % READERS.len()]
    };
}

#[inline]
pub(super) fn request(path: Path) {
    LANE.with(|lane| lane.0[path as usize].fetch_add(1, Relaxed));
}

pub(super) fn opened(cause: Cause) {
    WRITERS.0[cause as usize].fetch_add(1, Relaxed);
}

pub(super) fn read<T>(lock: &RwLock<T>, lookup: bool, site: Site) -> RwLockReadGuard<'_, T> {
    LANE.with(|lane| lane.read(lock, lookup, site))
}

pub(super) fn write<T>(lock: &RwLock<T>, site: Site) -> RwLockWriteGuard<'_, T> {
    match lock.try_write() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(err)) => err.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let (start, ahead) = (Instant::now(), lock_waits::ahead(Lock::Copies));
            let guard = lock.write().unwrap_or_else(PoisonError::into_inner);
            lock_waits::waited_behind(Lock::Copies, start, ahead, site);
            guard
        }
    }
}

fn totals(readers: &[Counts]) -> [u64; 7] {
    let mut total = [0; 7];
    for reader in readers {
        for (sum, n) in total.iter_mut().zip(reader.take()) {
            *sum += n;
        }
    }
    total
}

pub(super) fn report() {
    static LAST: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    let frame = crate::submission::frame::current();
    let (since, before) = *last.get_or_insert((now, 0));
    if now.duration_since(since) < Duration::from_secs(5) || frame <= before {
        return;
    }
    *last = Some((now, frame));
    let frames = frame - before;
    let per = |n: u64| n as f64 / frames as f64;
    let [pieces, kept, fast, read, create, other_ns, lookup_ns] = totals(&READERS);
    let [register, remove, reclass, store, release, _, _] = WRITERS.take();
    drop(last);
    tracing::info!(
        target: "coroq_gpu::memory::shadow::answers",
        frames,
        requests = per(pieces + kept + fast + read + create),
        pieces = per(pieces), kept = per(kept), fast = per(fast), read = per(read), create = per(create),
        openings = per(register + remove + reclass + store + release),
        register = per(register), remove = per(remove), reclass = per(reclass),
        store = per(store), release = per(release),
        read_wait_ns = per(other_ns + lookup_ns), lookup_wait_ns = per(lookup_ns),
        "copy table per frame"
    );
}

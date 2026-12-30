// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{Binding, pool};

const WAITER: u32 = 0x8000_0000;
const UNFINISHED_AT: usize = 0x48;
const EVERY: Duration = Duration::from_millis(1);
const OVERDUE: Duration = Duration::from_secs(2);

static JOINING: AtomicU64 = AtomicU64::new(0);
static WATCHED: AtomicU64 = AtomicU64::new(0);
static GRAPH: AtomicUsize = AtomicUsize::new(0);
static REWOKEN: AtomicU64 = AtomicU64::new(0);
static REWOKEN_WORKERS: AtomicU64 = AtomicU64::new(0);
static OVERDUE_JOINS: AtomicU64 = AtomicU64::new(0);
static WATCHER: OnceLock<std::thread::Thread> = OnceLock::new();

pub(super) fn asked(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0" | "off" | "false"))
}

const fn unfinished_of(word: u32) -> u32 {
    word & !WAITER
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Watch {
    join: u64,
    since: Instant,
    counted: bool,
    told: bool,
}

impl Watch {
    const fn new(now: Instant) -> Self {
        Self { join: 0, since: now, counted: false, told: false }
    }

    fn of(self, join: u64, now: Instant) -> Self {
        if join == self.join { self } else { Self { join, ..Self::new(now) } }
    }

    fn overdue(&self, now: Instant) -> bool {
        !self.told && now.saturating_duration_since(self.since) >= OVERDUE
    }
}

fn unfinished(graph: usize) -> u32 {
    unfinished_of(unsafe { AtomicU32::from_ptr((graph + UNFINISHED_AT) as *mut u32) }.load(Ordering::Acquire))
}

fn look(binding: &'static Binding, graph: usize) -> pool::Sample {
    pool::review(
        binding.mode,
        binding.spill,
        || unfinished(graph) > 0,
        |index, busy, beyond| unsafe { pool::snapshot(binding.pools, index, busy, beyond) },
        || unsafe { pool::linked(binding.pools) },
        |index, target| unsafe { (binding.signal)(binding.pools + index * pool::STRIDE, target) },
    )
}

fn run(binding: &'static Binding) {
    let mut watch = Watch::new(Instant::now());
    loop {
        let join = JOINING.load(Ordering::Acquire);
        if join == 0 {
            std::thread::park();
            continue;
        }
        watch = watch.of(join, Instant::now());
        std::thread::sleep(EVERY);
        if JOINING.load(Ordering::Acquire) != join {
            continue;
        }
        let graph = GRAPH.load(Ordering::Acquire);
        let found = look(binding, graph);
        if found.stranded && !watch.counted {
            watch.counted = true;
            REWOKEN.fetch_add(1, Ordering::Relaxed);
        }
        REWOKEN_WORKERS.fetch_add(u64::from(found.additional), Ordering::Relaxed);
        let now = Instant::now();
        if watch.overdue(now) && JOINING.load(Ordering::Acquire) == join {
            watch.told = true;
            let overdue = OVERDUE_JOINS.fetch_add(1, Ordering::Relaxed) + 1;
            coroq_hle::modules::graphics::d3d12x::every_stack(&stands(overdue, unfinished(graph)));
            tracing::warn!(
                waited_ms = now.saturating_duration_since(watch.since).as_millis() as u64,
                unfinished = unfinished(graph),
                stranded = found.stranded,
                queued = found.queued,
                watched = WATCHED.load(Ordering::Relaxed),
                rewoken = REWOKEN.load(Ordering::Relaxed),
                rewoken_workers = REWOKEN_WORKERS.load(Ordering::Relaxed),
                overdue,
                "task graph: the frame has waited in its join past two seconds (COROQ_JOIN_WATCH)"
            );
        }
    }
}

fn stands(nth: u64, unfinished: u32) -> String {
    format!("task graph: join {nth} to pass two seconds, {unfinished} tasks unfinished")
}

pub(super) fn start(binding: &'static Binding) {
    let started = std::thread::Builder::new().name("coroq join watch".into()).spawn(move || run(binding));
    match started {
        Ok(handle) => {
            let _ = WATCHER.set(handle.thread().clone());
            tracing::info!(
                "task graph: a watcher looks at the worker pools every millisecond while the frame waits in its join \
                 and wakes workers for tasks left ready (COROQ_JOIN_WATCH=0: the look at the join's start alone)"
            );
        }
        Err(error) => tracing::warn!("task graph: the join's watcher could not start ({error})"),
    }
}

pub(super) fn begin(graph: usize) -> bool {
    let Some(watcher) = WATCHER.get() else {
        return false;
    };
    GRAPH.store(graph, Ordering::Release);
    JOINING.store(WATCHED.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Release);
    watcher.unpark();
    true
}

pub(super) fn end() {
    JOINING.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_join_counts_its_tasks_without_its_mark() {
        assert_eq!(unfinished_of(WAITER | 3), 3);
        assert_eq!(unfinished_of(WAITER), 0);
        assert_eq!(unfinished_of(5), 5);
        assert_eq!(unfinished_of(0), 0);
    }

    #[test]
    fn a_join_waiting_long_is_told_once() {
        let start = Instant::now();
        let watch = Watch::new(start).of(1, start);
        assert!(!watch.overdue(start + Duration::from_millis(1_999)));
        assert!(watch.overdue(start + OVERDUE));
        let told = Watch { told: true, ..watch };
        assert!(!told.overdue(start + OVERDUE * 3));
        assert_eq!(told.of(1, start + OVERDUE), told);
        let next = told.of(2, start + OVERDUE);
        assert_eq!(next.join, 2);
        assert!(!next.told);
        assert!(!next.counted);
    }

    #[test]
    fn the_watch_is_on_unless_turned_off() {
        assert!(asked(None));
        assert!(asked(Some("1")));
        assert!(!asked(Some("0")));
        assert!(!asked(Some(" off ")));
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    AsyncBlock, Attempt, HRESULT, Open, S_OK, SUBMIT, UPDATE_LIMIT, Update, failure, saved, shelf, xasync,
};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Condvar, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

type Work = Box<dyn FnOnce() + Send>;
const QUEUED_MOST: usize = 64;
static WRITER: OnceLock<Option<SyncSender<Work>>> = OnceLock::new();
static WORKER: AtomicU32 = AtomicU32::new(0);
static SENT: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicU64 = AtomicU64::new(0);
static GATE: Mutex<()> = Mutex::new(());
static WRITTEN: Condvar = Condvar::new();

const E_FAIL: HRESULT = 0x8000_4005_u32 as i32;
pub(in crate::modules::storage::xgamesave) const EXIT_GRACE: Duration = Duration::from_secs(5);

pub(super) fn enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = xasync::Deferred::saves_enabled();
        tracing::info!(
            on,
            "game save: updates written off the title's thread, every exit waits for them (COROQ_SAVE_BACKGROUND)"
        );
        if on {
            coroq_loader::set_before_detach(at_detach);
        }
        on
    });
    *ON
}

fn at_detach() {
    drain_on_exit("the title images' detach");
}

pub(super) fn start() -> Option<SyncSender<Work>> {
    let (send, receive) = mpsc::sync_channel::<Work>(QUEUED_MOST);
    std::thread::Builder::new()
        .name("coroq-save".into())
        .spawn(move || {
            WORKER.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
            for work in receive {
                let _ = std::panic::catch_unwind(AssertUnwindSafe(work));
            }
        })
        .ok()?;
    Some(send)
}

pub(in crate::modules::storage::xgamesave) fn ready() -> bool {
    enabled() && WRITER.get_or_init(start).is_some()
}

pub(in crate::modules::storage::xgamesave) fn aside(work: Work) -> bool {
    WRITER.get().and_then(Option::as_ref).is_some_and(|writer| writer.try_send(work).is_ok())
}

fn on_worker() -> bool {
    let worker = WORKER.load(Ordering::Acquire);
    worker != 0 && worker == unsafe { GetCurrentThreadId() }
}

struct Written;

impl Drop for Written {
    fn drop(&mut self) {
        DONE.fetch_add(1, Ordering::AcqRel);
        let _gate = GATE.lock().unwrap_or_else(|e| e.into_inner());
        WRITTEN.notify_all();
    }
}

pub(in crate::modules::storage::xgamesave) fn pending() -> bool {
    SENT.load(Ordering::Acquire) != DONE.load(Ordering::Acquire)
}

pub(in crate::modules::storage::xgamesave) fn drain() {
    if on_worker() {
        return;
    }
    let target = SENT.load(Ordering::Acquire);
    let mut gate = GATE.lock().unwrap_or_else(|e| e.into_inner());
    while DONE.load(Ordering::Acquire) < target {
        gate = WRITTEN.wait(gate).unwrap_or_else(|e| e.into_inner());
    }
}

pub(in crate::modules::storage::xgamesave) fn drain_for(limit: Duration) -> u64 {
    if on_worker() {
        return 0;
    }
    let start = Instant::now();
    let target = SENT.load(Ordering::Acquire);
    loop {
        let left = target.saturating_sub(DONE.load(Ordering::Acquire));
        let remaining = limit.saturating_sub(start.elapsed());
        if left == 0 || remaining.is_zero() {
            return left;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(2)));
    }
}

pub(in crate::modules::storage::xgamesave) fn drain_on_exit(at: &'static str) {
    if !pending() {
        return;
    }
    let started = Instant::now();
    let left = drain_for(EXIT_GRACE);
    let waited_ms = started.elapsed().as_millis() as u64;
    if left == 0 {
        tracing::info!(at, waited_ms, "game save: the pending updates are written");
    } else {
        tracing::warn!(
            at,
            left,
            waited_ms,
            "game save: updates still pending after {} s at the exit; they may be lost",
            EXIT_GRACE.as_secs()
        );
    }
}

pub(super) fn fits(update: &Update) -> bool {
    update
        .changes
        .iter()
        .try_fold(UPDATE_LIMIT, |left, (_, data)| {
            left.checked_sub(data.as_ref().map_or(0, Vec::len))
        })
        .is_some()
}

pub(super) fn enqueue(update: &Update, block: *mut AsyncBlock) -> Option<HRESULT> {
    if !fits(update) {
        return None;
    }
    let writer = WRITER.get_or_init(start).as_ref()?;
    Some(schedule(writer, update, block))
}

pub(super) fn schedule(
    writer: &SyncSender<Work>,
    update: &Update,
    block: *mut AsyncBlock,
) -> HRESULT {
    let status = match xasync::Deferred::begin(block, (&raw const SUBMIT).cast()) {
        Ok(status) => status,
        Err(hr) => return hr,
    };
    let mut attempt = Attempt::begin(update.watch.as_ref());
    let snapshot = Update {
        watch: None,
        name: update.name.clone(),
        dir: update.dir.clone(),
        display: update.display.clone(),
        changes: update.changes.clone(),
        _open: Open::on(&update.dir),
    };
    let started = failure::start();
    let turn = shelf::turn();
    shelf::sent(update);
    SENT.fetch_add(1, Ordering::AcqRel);
    let job = Box::new(move || {
        let _written = Written;
        let snapshot = snapshot;
        if status.cancelled() {
            shelf::written(&snapshot.dir, &snapshot.name, false);
            return;
        }
        let hr = std::panic::catch_unwind(AssertUnwindSafe(|| match snapshot.submit(&mut attempt) {
            Ok(()) => {
                saved(&snapshot.name, &mut attempt);
                S_OK
            }
            Err(error) => error.report(started),
        }))
        .unwrap_or(E_FAIL);
        if hr < 0 {
            shelf::written(&snapshot.dir, &snapshot.name, false);
        }
        attempt.submitted();
        attempt.finish(hr, S_OK);
        status.finish(hr);
        if hr >= 0 {
            shelf::written(&snapshot.dir, &snapshot.name, true);
        }
    });
    let refused = writer.send(job);
    drop(turn);
    if let Err(undelivered) = refused {
        (undelivered.0)();
    }
    S_OK
}

#[cfg(test)]
pub(in crate::modules::storage::xgamesave) static ALONE: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod exit_wait_tests {
    use super::*;

    #[test]
    fn an_update_sent_after_a_wait_is_waited_for_by_the_next_one() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let long = Duration::from_secs(60);
        assert_eq!(drain_for(long), 0);
        for _ in 0..2 {
            SENT.fetch_add(1, Ordering::AcqRel);
            let (write, told) = mpsc::channel::<()>();
            let writer = std::thread::spawn(move || {
                let _written = Written;
                let _ = told.recv();
                std::thread::sleep(Duration::from_millis(20));
            });
            assert_eq!(drain_for(Duration::ZERO), 1);
            write.send(()).unwrap();
            assert_eq!(drain_for(long), 0);
            writer.join().unwrap();
        }
        assert_eq!(drain_for(Duration::ZERO), 0);
    }
}

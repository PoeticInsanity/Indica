// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[test]
fn submission_only_releases_queued_bytes_while_producer_prepares() {
    let state = Mutex::new(PendingUploads::new());
    let drained = Condvar::new();
    let slow = reserve(&state, &drained, 192 << 20, MOST, || unreachable!());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut fast = reserve(&state, &drained, 64 << 20, MOST, || unreachable!());
            let mut s = state.lock().unwrap();
            fast.commit(&mut s);
            assert_eq!(s.outstanding(), MOST);
            assert!(s.busy(1, MOST));
            assert_eq!(s.drain_uploads().1, 64 << 20);
            assert_eq!(s.drain_uploads().1, 0);
            assert_eq!(s.outstanding(), 192 << 20);
            assert!(!s.busy(64 << 20, MOST));
            assert!(s.busy((64 << 20) + 1, MOST));
            assert!(s.busy(u64::MAX, MOST));
        });
    });
    drop(slow);
    assert_eq!(state.lock().unwrap().outstanding(), 0);
}

#[test]
fn cancellation_wakes_blocked_producer_on_oom_stale_piece_and_unwind() {
    for reason in ["oom", "stale", "panic"] {
        let state = Mutex::new(PendingUploads::new());
        let drained = Condvar::new();
        let (waiting, ready) = mpsc::channel();
        let (done, woke) = mpsc::channel();
        std::thread::scope(|scope| {
            let guard = reserve(&state, &drained, MOST, MOST, || unreachable!());
            scope.spawn(|| {
                let _next = reserve(&state, &drained, 1, MOST, || waiting.send(()).unwrap());
                done.send(()).unwrap();
            });
            ready.recv_timeout(Duration::from_secs(2)).unwrap();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _guard = guard;
                if reason == "oom" {
                    return;
                }
                let g = _guard.pending.lock().unwrap();
                assert!(g.copies.is_empty());
                if reason == "panic" {
                    panic!("cancel during preparation");
                }
                drop(g);
            }));
            assert_eq!(result.is_err(), reason == "panic");
            woke.recv_timeout(Duration::from_millis(750)).unwrap();
        });
        let g = state.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(g.outstanding(), 0);
    }
}

#[test]
fn lone_oversize_and_soft_timeout_keep_later_batch_charged() {
    let state = Mutex::new(PendingUploads::new());
    let drained = Condvar::new();
    let slow = reserve(&state, &drained, MOST + 1, MOST, || unreachable!());
    assert_eq!(state.lock().unwrap().drain_uploads().1, 0);
    let start = Instant::now();
    let mut later = reserve(&state, &drained, 1, MOST, || {});
    assert!(start.elapsed() >= Duration::from_secs(1));
    later.commit(&mut state.lock().unwrap());
    drop(slow);
    let mut s = state.lock().unwrap();
    assert_eq!(s.outstanding(), 1);
    assert!(s.busy(MOST, MOST));
    assert_eq!(s.drain_uploads().1, 1);
    assert_eq!(s.outstanding(), 0);
}

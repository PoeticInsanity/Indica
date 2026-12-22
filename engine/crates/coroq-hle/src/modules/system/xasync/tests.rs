// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::sync::Barrier;

fn wait_until_terminated(handle: *const Queue) {
    let queue = queue_from_handle(handle).unwrap();
    let limit = Instant::now() + Duration::from_secs(60);
    while !queue.is_terminated() {
        assert!(Instant::now() < limit, "the queue was never terminated");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn manual_queue() -> *const Queue {
    let mut q = std::ptr::null();
    assert_eq!(XTaskQueueCreate(0, 0, &mut q), S_OK);
    assert!(!q.is_null());
    q
}

#[test]
fn finish_after_work_cancel_before_worker_finishes_does_not_uaf_or_corrupt_reused_block() {
    let q = manual_queue();
    let mut block = Box::new(AsyncBlock {
        queue: q,
        context: std::ptr::null_mut(),
        callback: None,
        internal: [0; 4],
    });
    let identity = 0x1111usize as *const c_void;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();

    assert_eq!(
        finish_after_work(&mut *block, identity, move || {
            let _ = rx.recv();
            let _ = done_tx.send(());
            Ok(vec![1, 2, 3, 4])
        }),
        S_OK
    );
    assert_eq!(XAsyncGetStatus(&mut *block, false), E_PENDING);

    XAsyncCancel(&mut *block);
    assert_eq!(XAsyncGetStatus(&mut *block, false), E_ABORT);

    let (tx2, rx2) = std::sync::mpsc::channel::<()>();
    let identity2 = 0x2222usize as *const c_void;
    assert_eq!(
        finish_after_work(&mut *block, identity2, move || {
            let _ = rx2.recv();
            Ok(vec![9, 8])
        }),
        S_OK
    );

    tx.send(()).unwrap();
    done_rx.recv().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(XAsyncGetStatus(&mut *block, false), E_PENDING);

    tx2.send(()).unwrap();
    assert_eq!(XAsyncGetStatus(&mut *block, true), S_OK);
    let mut out = [0u8; 2];
    let mut used = 0usize;
    assert_eq!(XAsyncGetResult(&mut *block, identity2, out.len(), out.as_mut_ptr().cast(), &mut used), S_OK);
    assert_eq!(used, 2);
    assert_eq!(out, [9, 8]);
    XTaskQueueCloseHandle(q);
}

#[test]
fn get_result_claims_call_exclusively_under_concurrent_callers() {
    let q = manual_queue();
    let identity = 0x3333usize as *const c_void;
    for _ in 0..32 {
        let mut block = Box::new(AsyncBlock {
            queue: q,
            context: std::ptr::null_mut(),
            callback: None,
            internal: [0; 4],
        });
        assert_eq!(finished_with(&mut *block, identity, Ok(vec![0xDE, 0xAD, 0xBE, 0xEF])), S_OK);
        assert_eq!(XAsyncGetStatus(&mut *block, true), S_OK);

        let mut tiny = [0u8; 2];
        assert_eq!(
            XAsyncGetResult(&mut *block, identity, tiny.len(), tiny.as_mut_ptr().cast(), std::ptr::null_mut()),
            E_NOT_SUFFICIENT_BUFFER
        );

        let block_addr = (&mut *block as *mut AsyncBlock) as usize;
        let id_addr = identity as usize;
        let barrier = Arc::new(Barrier::new(2));
        let b1 = barrier.clone();
        let t1 = std::thread::spawn(move || {
            let mut buf = [0u8; 4];
            b1.wait();
            let hr = XAsyncGetResult(
                block_addr as *mut AsyncBlock,
                id_addr as *const c_void,
                buf.len(),
                buf.as_mut_ptr().cast(),
                std::ptr::null_mut(),
            );
            (hr, buf)
        });
        let mut buf2 = [0u8; 4];
        barrier.wait();
        let hr2 = XAsyncGetResult(&mut *block, identity, buf2.len(), buf2.as_mut_ptr().cast(), std::ptr::null_mut());
        let (hr1, buf1) = t1.join().unwrap();

        assert!(
            (hr1 == S_OK && buf1 == [0xDE, 0xAD, 0xBE, 0xEF] && hr2 == E_ILLEGAL_METHOD_CALL)
                || (hr2 == S_OK && buf2 == [0xDE, 0xAD, 0xBE, 0xEF] && hr1 == E_ILLEGAL_METHOD_CALL),
            "unexpected results: hr1={hr1:#x} hr2={hr2:#x}"
        );
    }
    XTaskQueueCloseHandle(q);
}

#[test]
fn delayed_callback_on_terminated_queue_runs_canceled_and_is_not_enqueued() {
    extern "system" fn cb(ctx: *mut c_void, canceled: bool) {
        let flag = unsafe { &*ctx.cast::<AtomicUsize>() };
        flag.store(if canceled { 2 } else { 1 }, Ordering::Release);
    }

    let q = manual_queue();
    let state = Box::new(AtomicUsize::new(0));
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(
            q,
            WORK_PORT,
            25,
            (&*state as *const AtomicUsize).cast_mut().cast(),
            Some(cb),
        ),
        S_OK
    );
    assert_eq!(XTaskQueueTerminate(q, true, std::ptr::null_mut(), None), S_OK);

    assert_eq!(
        state.load(Ordering::Acquire),
        2,
        "delayed callback must complete with canceled=true before wait=true returns"
    );
    assert!(!XTaskQueueDispatch(q, WORK_PORT, 0), "terminated queue must not enqueue delayed task");
    XTaskQueueCloseHandle(q);
}

#[test]
fn terminate_wait_true_cancels_long_delayed_callback_before_termination_callback() {
    struct Ctx {
        events: Mutex<Vec<&'static str>>,
    }
    extern "system" fn delayed_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        lock_unpoisoned(&ctx.events).push(if canceled { "delayed_canceled" } else { "delayed_ran" });
    }
    extern "system" fn term_cb(ctx: *mut c_void) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        lock_unpoisoned(&ctx.events).push("terminated");
    }

    let q = manual_queue();
    let ctx = Box::new(Ctx {
        events: Mutex::new(Vec::new()),
    });
    let raw_ctx = (&*ctx as *const Ctx).cast_mut().cast();

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 180_000, raw_ctx, Some(delayed_cb)),
        S_OK
    );
    let accounting = Arc::clone(&queue_from_handle(q).unwrap().accounting);
    let limit = Instant::now() + Duration::from_secs(60);
    while lock_unpoisoned(&accounting.term).delayed == 0 {
        assert!(Instant::now() < limit, "the delayed task never started to wait");
        std::thread::sleep(Duration::from_millis(1));
    }
    let started = Instant::now();
    assert_eq!(XTaskQueueTerminate(q, true, raw_ctx, Some(term_cb)), S_OK);
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "termination should wake delayed submissions promptly, took {:?}",
        started.elapsed()
    );
    assert_eq!(*lock_unpoisoned(&ctx.events), vec!["delayed_canceled", "terminated"]);
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 0, raw_ctx, Some(delayed_cb)),
        E_ABORT
    );
    XTaskQueueCloseHandle(q);
}

#[test]
fn terminate_wait_true_blocks_until_in_flight_manual_and_immediate_callbacks_finish() {
    struct InFlightCtx {
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        events: Mutex<Vec<&'static str>>,
    }
    extern "system" fn work_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<InFlightCtx>() };
        assert!(!canceled, "in-flight callback started before termination");
        if let Some(tx) = lock_unpoisoned(&ctx.entered_tx).take() {
            let _ = tx.send(());
        }
        if let Some(rx) = lock_unpoisoned(&ctx.release_rx).take() {
            let _ = rx.recv();
        }
        lock_unpoisoned(&ctx.events).push("in_flight_done");
    }
    extern "system" fn term_cb(ctx: *mut c_void) {
        let ctx = unsafe { &*ctx.cast::<InFlightCtx>() };
        lock_unpoisoned(&ctx.events).push("terminated");
    }

    for mode in [0u32, 3u32] {
        let mut q = std::ptr::null();
        assert_eq!(XTaskQueueCreate(mode, 0, &mut q), S_OK);

        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let ctx = Arc::new(InFlightCtx {
            entered_tx: Mutex::new(Some(entered_tx)),
            release_rx: Mutex::new(Some(release_rx)),
            events: Mutex::new(Vec::new()),
        });
        let ctx_ptr = Arc::as_ptr(&ctx) as usize;
        let q_addr = q as usize;

        let runner = if mode == 0 {
            assert_eq!(
                XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 0, ctx_ptr as *mut c_void, Some(work_cb)),
                S_OK
            );
            std::thread::spawn(move || {
                assert!(XTaskQueueDispatch(q_addr as *const Queue, WORK_PORT, INFINITE));
            })
        } else {
            std::thread::spawn(move || {
                assert_eq!(
                    XTaskQueueSubmitDelayedCallback(
                        q_addr as *const Queue,
                        WORK_PORT,
                        0,
                        ctx_ptr as *mut c_void,
                        Some(work_cb),
                    ),
                    S_OK
                );
            })
        };

        entered_rx.recv_timeout(Duration::from_secs(60)).unwrap();

        let (term_done_tx, term_done_rx) = std::sync::mpsc::channel();
        let terminator = std::thread::spawn(move || {
            let hr = XTaskQueueTerminate(
                q_addr as *const Queue,
                true,
                ctx_ptr as *mut c_void,
                Some(term_cb),
            );
            let _ = term_done_tx.send(hr);
        });
        wait_until_terminated(q);

        assert!(
            term_done_rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "wait=true must block while mode={mode} callback is in flight"
        );
        assert!(
            lock_unpoisoned(&ctx.events).is_empty(),
            "termination callback must not run while mode={mode} callback is in flight"
        );

        release_tx.send(()).unwrap();
        assert_eq!(term_done_rx.recv_timeout(Duration::from_secs(60)).unwrap(), S_OK);
        terminator.join().unwrap();
        runner.join().unwrap();

        assert_eq!(*lock_unpoisoned(&ctx.events), vec!["in_flight_done", "terminated"]);
        XTaskQueueCloseHandle(q);
    }
}

#[test]
fn terminate_wait_true_tracks_thread_pool_and_serialized_ports() {
    struct PortCtx {
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        events: Mutex<Vec<&'static str>>,
    }
    extern "system" fn blocking_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<PortCtx>() };
        assert!(!canceled, "first callback started before termination");
        if let Some(tx) = lock_unpoisoned(&ctx.entered_tx).take() {
            let _ = tx.send(());
        }
        if let Some(rx) = lock_unpoisoned(&ctx.release_rx).take() {
            let _ = rx.recv();
        }
        lock_unpoisoned(&ctx.events).push("in_flight_done");
    }
    extern "system" fn queued_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<PortCtx>() };
        lock_unpoisoned(&ctx.events).push(if canceled { "queued_canceled" } else { "queued_ran" });
    }
    extern "system" fn term_cb(ctx: *mut c_void) {
        let ctx = unsafe { &*ctx.cast::<PortCtx>() };
        lock_unpoisoned(&ctx.events).push("terminated");
    }

    for mode in [1u32, 2u32] {
        let mut q = std::ptr::null();
        assert_eq!(XTaskQueueCreate(mode, mode, &mut q), S_OK);

        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let ctx = Arc::new(PortCtx {
            entered_tx: Mutex::new(Some(entered_tx)),
            release_rx: Mutex::new(Some(release_rx)),
            events: Mutex::new(Vec::new()),
        });
        let ctx_ptr = Arc::as_ptr(&ctx) as usize;
        let q_addr = q as usize;

        assert_eq!(
            XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 0, ctx_ptr as *mut c_void, Some(blocking_cb)),
            S_OK
        );
        entered_rx.recv_timeout(Duration::from_secs(60)).unwrap();

        if mode == 2 {
            assert_eq!(
                XTaskQueueSubmitDelayedCallback(
                    q,
                    WORK_PORT,
                    0,
                    ctx_ptr as *mut c_void,
                    Some(queued_cb),
                ),
                S_OK
            );
        } else {
            assert_eq!(
                XTaskQueueSubmitDelayedCallback(
                    q,
                    COMPLETION_PORT,
                    5_000,
                    ctx_ptr as *mut c_void,
                    Some(queued_cb),
                ),
                S_OK
            );
        }

        let (term_done_tx, term_done_rx) = std::sync::mpsc::channel();
        let terminator = std::thread::spawn(move || {
            let hr = XTaskQueueTerminate(
                q_addr as *const Queue,
                true,
                ctx_ptr as *mut c_void,
                Some(term_cb),
            );
            let _ = term_done_tx.send(hr);
        });
        wait_until_terminated(q);

        assert!(
            term_done_rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "wait=true must wait for mode={mode} in-flight callback"
        );

        release_tx.send(()).unwrap();
        assert_eq!(term_done_rx.recv_timeout(Duration::from_secs(60)).unwrap(), S_OK);
        terminator.join().unwrap();

        let events = lock_unpoisoned(&ctx.events).clone();
        assert_eq!(events.len(), 3, "unexpected events for mode={mode}: {events:?}");
        assert!(events.contains(&"queued_canceled"), "missing queued_canceled: {events:?}");
        assert!(events.contains(&"in_flight_done"), "missing in_flight_done: {events:?}");
        assert_eq!(events.last(), Some(&"terminated"), "terminated must run last: {events:?}");
        XTaskQueueCloseHandle(q);
    }
}

#[test]
fn terminate_wait_false_returns_promptly_and_runs_callback_asynchronously() {
    struct AsyncOnlyCtx {
        caller_tid: std::thread::ThreadId,
        allow_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        done_tx: Mutex<Option<std::sync::mpsc::Sender<std::thread::ThreadId>>>,
    }
    extern "system" fn async_only_term_cb(ctx: *mut c_void) {
        let ctx = unsafe { &*ctx.cast::<AsyncOnlyCtx>() };
        if let Some(rx) = lock_unpoisoned(&ctx.allow_rx).take() {
            let _ = rx.recv();
        }
        if let Some(tx) = lock_unpoisoned(&ctx.done_tx).take() {
            let _ = tx.send(std::thread::current().id());
        }
    }

    let q = manual_queue();
    let (allow_tx, allow_rx) = std::sync::mpsc::channel();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let ctx = Box::new(AsyncOnlyCtx {
        caller_tid: std::thread::current().id(),
        allow_rx: Mutex::new(Some(allow_rx)),
        done_tx: Mutex::new(Some(done_tx)),
    });
    let raw_ctx = (&*ctx as *const AsyncOnlyCtx).cast_mut().cast();

    assert_eq!(XTaskQueueTerminate(q, false, raw_ctx, Some(async_only_term_cb)), S_OK);
    allow_tx.send(()).unwrap();
    let cb_tid = done_rx.recv_timeout(Duration::from_secs(60)).unwrap();
    assert_ne!(cb_tid, ctx.caller_tid, "wait=false callback must run asynchronously");
    XTaskQueueCloseHandle(q);

    struct DeferredCtx {
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        term_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        events: Mutex<Vec<&'static str>>,
    }
    extern "system" fn in_flight_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<DeferredCtx>() };
        assert!(!canceled);
        if let Some(tx) = lock_unpoisoned(&ctx.entered_tx).take() {
            let _ = tx.send(());
        }
        if let Some(rx) = lock_unpoisoned(&ctx.release_rx).take() {
            let _ = rx.recv();
        }
        lock_unpoisoned(&ctx.events).push("in_flight_done");
    }
    extern "system" fn deferred_term_cb(ctx: *mut c_void) {
        let ctx = unsafe { &*ctx.cast::<DeferredCtx>() };
        lock_unpoisoned(&ctx.events).push("terminated");
        if let Some(tx) = lock_unpoisoned(&ctx.term_tx).take() {
            let _ = tx.send(());
        }
    }

    let mut q2 = std::ptr::null();
    assert_eq!(XTaskQueueCreate(1, 1, &mut q2), S_OK);
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (term_tx, term_rx) = std::sync::mpsc::channel();
    let ctx2 = Box::new(DeferredCtx {
        entered_tx: Mutex::new(Some(entered_tx)),
        release_rx: Mutex::new(Some(release_rx)),
        term_tx: Mutex::new(Some(term_tx)),
        events: Mutex::new(Vec::new()),
    });
    let raw_ctx2 = (&*ctx2 as *const DeferredCtx).cast_mut().cast();

    assert_eq!(XTaskQueueSubmitDelayedCallback(q2, WORK_PORT, 0, raw_ctx2, Some(in_flight_cb)), S_OK);
    entered_rx.recv_timeout(Duration::from_secs(60)).unwrap();

    assert_eq!(XTaskQueueTerminate(q2, false, raw_ctx2, Some(deferred_term_cb)), S_OK);
    assert!(
        term_rx.recv_timeout(Duration::from_millis(50)).is_err(),
        "termination callback must wait for in-flight work even with wait=false"
    );

    release_tx.send(()).unwrap();
    term_rx.recv_timeout(Duration::from_secs(60)).unwrap();
    assert_eq!(*lock_unpoisoned(&ctx2.events), vec!["in_flight_done", "terminated"]);
    XTaskQueueCloseHandle(q2);
}

#[test]
fn a_port_is_given_only_for_a_queue_a_known_port_and_a_place_to_write_it() {
    let queue = manual_queue();
    let untouched = std::ptr::dangling::<c_void>();
    let mut port = untouched;
    assert_eq!(XTaskQueueGetPort(std::ptr::null(), WORK_PORT, &mut port), E_INVALIDARG);
    assert_eq!(XTaskQueueGetPort(queue, COMPLETION_PORT + 1, &mut port), E_INVALIDARG);
    assert_eq!(XTaskQueueGetPort(queue, u32::MAX, &mut port), E_INVALIDARG);
    assert_eq!(XTaskQueueGetPort(queue, WORK_PORT, std::ptr::null_mut()), E_INVALIDARG);
    assert_eq!(port, untouched);
    assert_eq!(XTaskQueueGetPort(queue, WORK_PORT, &mut port), S_OK);
    assert_ne!(port, untouched);
    XTaskQueueCloseHandle(queue);
}

#[test]
fn terminate_composite_queue_only_cancels_terminating_queues_tasks() {
    struct Record {
        events: Mutex<Vec<(&'static str, bool)>>,
    }
    extern "system" fn base_cb(ctx: *mut c_void, canceled: bool) {
        let rec = unsafe { &*ctx.cast::<Record>() };
        lock_unpoisoned(&rec.events).push(("base", canceled));
    }
    extern "system" fn comp_cb(ctx: *mut c_void, canceled: bool) {
        let rec = unsafe { &*ctx.cast::<Record>() };
        lock_unpoisoned(&rec.events).push(("comp", canceled));
    }

    let base = manual_queue();
    let mut work_port = std::ptr::null();
    let mut comp_port = std::ptr::null();
    assert_eq!(XTaskQueueGetPort(base, WORK_PORT, &mut work_port), S_OK);
    assert_eq!(XTaskQueueGetPort(base, COMPLETION_PORT, &mut comp_port), S_OK);
    let mut composite = std::ptr::null();
    assert_eq!(XTaskQueueCreateComposite(work_port, comp_port, &mut composite), S_OK);

    let rec = Box::new(Record {
        events: Mutex::new(Vec::new()),
    });
    let raw_rec = (&*rec as *const Record).cast_mut().cast();

    assert_eq!(XTaskQueueSubmitDelayedCallback(base, WORK_PORT, 0, raw_rec, Some(base_cb)), S_OK);
    assert_eq!(XTaskQueueSubmitDelayedCallback(composite, WORK_PORT, 0, raw_rec, Some(comp_cb)), S_OK);
    assert_eq!(XTaskQueueSubmitDelayedCallback(base, WORK_PORT, 0, raw_rec, Some(base_cb)), S_OK);
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(composite, COMPLETION_PORT, 0, raw_rec, Some(comp_cb)),
        S_OK
    );

    assert_eq!(XTaskQueueTerminate(composite, true, std::ptr::null_mut(), None), S_OK);
    assert_eq!(
        *lock_unpoisoned(&rec.events),
        vec![("comp", true), ("comp", true)],
        "only composite queue tasks should be canceled on terminate"
    );
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(composite, WORK_PORT, 0, raw_rec, Some(comp_cb)),
        E_ABORT
    );
    assert!(!XTaskQueueDispatch(composite, WORK_PORT, 0));

    assert!(XTaskQueueDispatch(base, WORK_PORT, 0));
    assert!(XTaskQueueDispatch(base, WORK_PORT, 0));
    assert!(!XTaskQueueDispatch(base, WORK_PORT, 0));
    assert_eq!(
        *lock_unpoisoned(&rec.events),
        vec![("comp", true), ("comp", true), ("base", false), ("base", false)]
    );

    XTaskQueueCloseHandle(composite);
    XTaskQueueCloseHandle(base);

    struct SerCtx {
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        done_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        events: Mutex<Vec<(&'static str, bool)>>,
    }
    extern "system" fn ser_blocker(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<SerCtx>() };
        if let Some(tx) = lock_unpoisoned(&ctx.entered_tx).take() {
            let _ = tx.send(());
        }
        if let Some(rx) = lock_unpoisoned(&ctx.release_rx).take() {
            let _ = rx.recv();
        }
        lock_unpoisoned(&ctx.events).push(("base_first", canceled));
    }
    extern "system" fn ser_comp(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<SerCtx>() };
        lock_unpoisoned(&ctx.events).push(("comp_queued", canceled));
    }
    extern "system" fn ser_base_second(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<SerCtx>() };
        lock_unpoisoned(&ctx.events).push(("base_second", canceled));
        if let Some(tx) = lock_unpoisoned(&ctx.done_tx).take() {
            let _ = tx.send(());
        }
    }

    let mut ser_base = std::ptr::null();
    assert_eq!(XTaskQueueCreate(2, 2, &mut ser_base), S_OK);
    let mut ser_w = std::ptr::null();
    let mut ser_c = std::ptr::null();
    assert_eq!(XTaskQueueGetPort(ser_base, WORK_PORT, &mut ser_w), S_OK);
    assert_eq!(XTaskQueueGetPort(ser_base, COMPLETION_PORT, &mut ser_c), S_OK);
    let mut ser_comp_q = std::ptr::null();
    assert_eq!(XTaskQueueCreateComposite(ser_w, ser_c, &mut ser_comp_q), S_OK);

    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let ser_ctx = Box::new(SerCtx {
        entered_tx: Mutex::new(Some(entered_tx)),
        release_rx: Mutex::new(Some(release_rx)),
        done_tx: Mutex::new(Some(done_tx)),
        events: Mutex::new(Vec::new()),
    });
    let raw_ser = (&*ser_ctx as *const SerCtx).cast_mut().cast();

    assert_eq!(XTaskQueueSubmitDelayedCallback(ser_base, WORK_PORT, 0, raw_ser, Some(ser_blocker)), S_OK);
    entered_rx.recv_timeout(Duration::from_secs(60)).unwrap();

    assert_eq!(XTaskQueueSubmitDelayedCallback(ser_comp_q, WORK_PORT, 0, raw_ser, Some(ser_comp)), S_OK);
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(ser_base, WORK_PORT, 0, raw_ser, Some(ser_base_second)),
        S_OK
    );

    assert_eq!(XTaskQueueTerminate(ser_comp_q, true, std::ptr::null_mut(), None), S_OK);
    assert_eq!(*lock_unpoisoned(&ser_ctx.events), vec![("comp_queued", true)]);

    release_tx.send(()).unwrap();
    done_rx.recv_timeout(Duration::from_secs(60)).unwrap();
    assert_eq!(
        *lock_unpoisoned(&ser_ctx.events),
        vec![("comp_queued", true), ("base_first", false), ("base_second", false)]
    );

    XTaskQueueCloseHandle(ser_comp_q);
    XTaskQueueCloseHandle(ser_base);
}

#[test]
fn closing_last_handle_with_queued_work_does_not_leak_queue() {
    extern "system" fn noop_cb(_ctx: *mut c_void, _canceled: bool) {}

    let q = Queue::new([Port::new(XTaskQueueDispatchMode::Manual), Port::new(XTaskQueueDispatchMode::Manual)]);
    let weak_q = Arc::downgrade(&q);
    let weak_port = Arc::downgrade(&q.ports[WORK_PORT as usize]);
    let weak_acc = Arc::downgrade(&q.accounting);
    let handle = Arc::into_raw(q);

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(handle, WORK_PORT, 0, std::ptr::null_mut(), Some(noop_cb)),
        S_OK
    );
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(handle, WORK_PORT, 0, std::ptr::null_mut(), Some(noop_cb)),
        S_OK
    );
    XTaskQueueCloseHandle(handle);

    assert!(
        weak_q.upgrade().is_none(),
        "closing the last handle with queued manual tasks must not leak Queue"
    );
    assert!(
        weak_port.upgrade().is_none(),
        "closing the last handle with queued manual tasks must not leak Port"
    );
    assert!(
        weak_acc.upgrade().is_none(),
        "closing the last handle with queued manual tasks must not leak QueueAccounting"
    );

    struct SerCloseCtx {
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        second_done_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    }
    extern "system" fn ser_block(ctx: *mut c_void, _canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<SerCloseCtx>() };
        if let Some(tx) = lock_unpoisoned(&ctx.entered_tx).take() {
            let _ = tx.send(());
        }
        if let Some(rx) = lock_unpoisoned(&ctx.release_rx).take() {
            let _ = rx.recv();
        }
    }
    extern "system" fn ser_second(ctx: *mut c_void, _canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<SerCloseCtx>() };
        if let Some(tx) = lock_unpoisoned(&ctx.second_done_tx).take() {
            let _ = tx.send(());
        }
    }

    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (second_done_tx, second_done_rx) = std::sync::mpsc::channel();
    let ser_ctx = Box::new(SerCloseCtx {
        entered_tx: Mutex::new(Some(entered_tx)),
        release_rx: Mutex::new(Some(release_rx)),
        second_done_tx: Mutex::new(Some(second_done_tx)),
    });
    let raw_ser = (&*ser_ctx as *const SerCloseCtx).cast_mut().cast();

    let ser_q = Queue::new([Port::new(XTaskQueueDispatchMode::Serialized), Port::new(XTaskQueueDispatchMode::Manual)]);
    let weak_ser_q = Arc::downgrade(&ser_q);
    let weak_ser_acc = Arc::downgrade(&ser_q.accounting);
    let ser_handle = Arc::into_raw(ser_q);

    assert_eq!(XTaskQueueSubmitDelayedCallback(ser_handle, WORK_PORT, 0, raw_ser, Some(ser_block)), S_OK);
    entered_rx.recv_timeout(Duration::from_secs(60)).unwrap();
    assert_eq!(XTaskQueueSubmitDelayedCallback(ser_handle, WORK_PORT, 0, raw_ser, Some(ser_second)), S_OK);

    XTaskQueueCloseHandle(ser_handle);
    assert!(
        weak_ser_q.upgrade().is_none(),
        "closing the last handle with queued serialized tasks must free Queue immediately"
    );

    release_tx.send(()).unwrap();
    second_done_rx.recv_timeout(Duration::from_secs(60)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while weak_ser_acc.upgrade().is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        weak_ser_acc.upgrade().is_none(),
        "QueueAccounting must drop once the serialized worker finishes queued tasks"
    );
}

#[test]
fn terminate_wait_false_then_close_still_runs_callback_and_frees_state() {
    struct CloseAfterTermCtx {
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        term_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    }
    extern "system" fn in_flight(ctx: *mut c_void, _canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<CloseAfterTermCtx>() };
        if let Some(tx) = lock_unpoisoned(&ctx.entered_tx).take() {
            let _ = tx.send(());
        }
        if let Some(rx) = lock_unpoisoned(&ctx.release_rx).take() {
            let _ = rx.recv();
        }
    }
    extern "system" fn term_cb(ctx: *mut c_void) {
        let ctx = unsafe { &*ctx.cast::<CloseAfterTermCtx>() };
        if let Some(tx) = lock_unpoisoned(&ctx.term_tx).take() {
            let _ = tx.send(());
        }
    }

    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (term_tx, term_rx) = std::sync::mpsc::channel();
    let ctx = Box::new(CloseAfterTermCtx {
        entered_tx: Mutex::new(Some(entered_tx)),
        release_rx: Mutex::new(Some(release_rx)),
        term_tx: Mutex::new(Some(term_tx)),
    });
    let raw_ctx = (&*ctx as *const CloseAfterTermCtx).cast_mut().cast();

    let q = Queue::new([Port::new(XTaskQueueDispatchMode::ThreadPool), Port::new(XTaskQueueDispatchMode::ThreadPool)]);
    let weak_q = Arc::downgrade(&q);
    let weak_acc = Arc::downgrade(&q.accounting);
    let handle = Arc::into_raw(q);

    assert_eq!(XTaskQueueSubmitDelayedCallback(handle, WORK_PORT, 0, raw_ctx, Some(in_flight)), S_OK);
    entered_rx.recv_timeout(Duration::from_secs(60)).unwrap();

    assert_eq!(XTaskQueueTerminate(handle, false, raw_ctx, Some(term_cb)), S_OK);
    XTaskQueueCloseHandle(handle);
    assert!(
        weak_q.upgrade().is_none(),
        "Queue must drop immediately when closed after wait=false terminate"
    );

    release_tx.send(()).unwrap();
    term_rx.recv_timeout(Duration::from_secs(60)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while weak_acc.upgrade().is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        weak_acc.upgrade().is_none(),
        "QueueAccounting must drop once the async termination callback finishes"
    );
}

#[test]
fn get_status_wait_never_returns_e_pending_during_cleanup_window_and_allows_reuse() {
    struct CleanupGate {
        in_cleanup_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        saw_status_in_cleanup: AtomicUsize,
    }
    extern "system" fn gated_provider(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        if op == OP_CLEANUP {
            let gate = unsafe { &*data.context.cast::<CleanupGate>() };
            let st = XAsyncGetStatus(data.block, false);
            gate.saw_status_in_cleanup.store(st as u32 as usize, Ordering::Release);
            XAsyncComplete(data.block, E_INVALIDARG, 0);
            if let Some(tx) = lock_unpoisoned(&gate.in_cleanup_tx).take() {
                let _ = tx.send(());
            }
            if let Some(rx) = lock_unpoisoned(&gate.release_rx).take() {
                let _ = rx.recv();
            }
        }
        S_OK
    }
    extern "system" fn noop_provider(_op: u32, _data: *const ProviderData) -> HRESULT {
        S_OK
    }

    let q = manual_queue();
    for terminal in [S_OK, E_ABORT] {
        let mut block = Box::new(AsyncBlock {
            queue: q,
            context: std::ptr::null_mut(),
            callback: None,
            internal: [0; 4],
        });
        let (in_cleanup_tx, in_cleanup_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let gate = Box::new(CleanupGate {
            in_cleanup_tx: Mutex::new(Some(in_cleanup_tx)),
            release_rx: Mutex::new(Some(release_rx)),
            saw_status_in_cleanup: AtomicUsize::new(0),
        });
        let raw_gate = (&*gate as *const CleanupGate).cast_mut().cast();

        assert_eq!(
            XAsyncBegin(&mut *block, raw_gate, std::ptr::null(), std::ptr::null(), Some(gated_provider)),
            S_OK
        );

        let block_addr = (&mut *block as *mut AsyncBlock) as usize;
        let completer = std::thread::spawn(move || {
            XAsyncComplete(block_addr as *mut AsyncBlock, terminal, 0);
        });
        in_cleanup_rx.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(
            gate.saw_status_in_cleanup.load(Ordering::Acquire) as u32 as i32,
            E_PENDING,
            "status must stay E_PENDING while OP_CLEANUP runs"
        );
        assert_eq!(XAsyncGetStatus(&mut *block, false), E_PENDING);

        let (waiter_tx, waiter_rx) = std::sync::mpsc::channel();
        let waiter = std::thread::spawn(move || {
            let hr = XAsyncGetStatus(block_addr as *mut AsyncBlock, true);
            let _ = waiter_tx.send(hr);
        });
        assert!(
            waiter_rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "XAsyncGetStatus(wait=true) must block during OP_CLEANUP instead of returning E_PENDING"
        );

        release_tx.send(()).unwrap();
        let got = waiter_rx.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(got, terminal, "wait=true must observe exact terminal status");
        waiter.join().unwrap();
        completer.join().unwrap();

        assert_eq!(
            XAsyncBegin(&mut *block, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), Some(noop_provider)),
            S_OK
        );
        XAsyncComplete(&mut *block, S_OK, 0);
        assert_eq!(XAsyncGetStatus(&mut *block, true), S_OK);
    }
    XTaskQueueCloseHandle(q);
}

#[test]
fn get_status_wait_concurrent_stress_never_returns_e_pending() {
    extern "system" fn noop_provider(_op: u32, _data: *const ProviderData) -> HRESULT {
        S_OK
    }

    let q = manual_queue();
    for round in 0..128usize {
        let terminal = if round % 2 == 0 { S_OK } else { E_ABORT };
        let mut block = Box::new(AsyncBlock {
            queue: q,
            context: std::ptr::null_mut(),
            callback: None,
            internal: [0; 4],
        });
        assert_eq!(
            XAsyncBegin(&mut *block, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), Some(noop_provider)),
            S_OK
        );

        let block_addr = (&mut *block as *mut AsyncBlock) as usize;
        let barrier = Arc::new(Barrier::new(2));
        let b1 = Arc::clone(&barrier);
        let completer = std::thread::spawn(move || {
            b1.wait();
            XAsyncComplete(block_addr as *mut AsyncBlock, terminal, 0);
        });
        barrier.wait();
        let hr = XAsyncGetStatus(&mut *block, true);
        completer.join().unwrap();
        assert_eq!(hr, terminal, "round {round}: wait=true must never return E_PENDING");
    }
    XTaskQueueCloseHandle(q);
}

#[test]
fn work_queued_by_a_canceled_call_is_not_run_for_the_next_call_on_its_block() {
    use std::sync::atomic::AtomicU32;
    static FIRST_WORK: AtomicU32 = AtomicU32::new(0);
    static SECOND_WORK: AtomicU32 = AtomicU32::new(0);
    extern "system" fn first(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        match op {
            OP_BEGIN => XAsyncSchedule(data.block, 0),
            OP_DO_WORK => {
                FIRST_WORK.fetch_add(1, Ordering::SeqCst);
                S_OK
            }
            _ => S_OK,
        }
    }
    extern "system" fn second(op: u32, _: *const ProviderData) -> HRESULT {
        if op == OP_DO_WORK {
            SECOND_WORK.fetch_add(1, Ordering::SeqCst);
        }
        S_OK
    }

    for terminate in [false, true] {
        FIRST_WORK.store(0, Ordering::SeqCst);
        SECOND_WORK.store(0, Ordering::SeqCst);
        let q = manual_queue();
        let block = Box::into_raw(Box::new(AsyncBlock {
            queue: q,
            context: std::ptr::null_mut(),
            callback: None,
            internal: [0; 4],
        }));
        assert_eq!(
            XAsyncBegin(
                block,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                Some(first)
            ),
            S_OK
        );
        XAsyncCancel(block);
        assert_eq!(XAsyncGetStatus(block, false), E_ABORT);

        assert_eq!(
            XAsyncBegin(
                block,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                Some(second)
            ),
            S_OK
        );
        if terminate {
            assert_eq!(
                XTaskQueueTerminate(q, true, std::ptr::null_mut(), None),
                S_OK
            );
        } else {
            assert!(
                XTaskQueueDispatch(q, WORK_PORT, 0),
                "the stale work is dispatched"
            );
        }
        assert_eq!(
            FIRST_WORK.load(Ordering::SeqCst),
            0,
            "terminate={terminate}"
        );
        assert_eq!(
            SECOND_WORK.load(Ordering::SeqCst),
            0,
            "terminate={terminate}"
        );
        assert_eq!(
            XAsyncGetStatus(block, false),
            E_PENDING,
            "terminate={terminate}"
        );

        XAsyncComplete(block, S_OK, 0);
        assert_eq!(XAsyncGetStatus(block, false), S_OK);
        XTaskQueueCloseHandle(q);
        drop(unsafe { Box::from_raw(block) });
    }
}

#[test]
fn scheduled_work_runs_once_for_its_own_call_and_a_refused_schedule_is_not_run() {
    use std::sync::atomic::AtomicU32;
    static WORK_RUNS: AtomicU32 = AtomicU32::new(0);
    extern "system" fn provider(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        match op {
            OP_BEGIN => XAsyncSchedule(data.block, 0),
            OP_DO_WORK => {
                WORK_RUNS.fetch_add(1, Ordering::SeqCst);
                XAsyncComplete(data.block, S_OK, 0);
                S_OK
            }
            _ => S_OK,
        }
    }
    let q = manual_queue();
    let mut block = AsyncBlock {
        queue: q,
        context: std::ptr::null_mut(),
        callback: None,
        internal: [0; 4],
    };
    assert_eq!(
        XAsyncBegin(
            &mut block,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            Some(provider)
        ),
        S_OK
    );
    assert_eq!(XAsyncGetStatus(&mut block, false), E_PENDING);
    assert!(XTaskQueueDispatch(q, WORK_PORT, 0));
    assert_eq!(WORK_RUNS.load(Ordering::SeqCst), 1);
    assert_eq!(XAsyncGetStatus(&mut block, false), S_OK);

    assert_eq!(
        XTaskQueueTerminate(q, true, std::ptr::null_mut(), None),
        S_OK
    );
    assert_eq!(
        XAsyncBegin(
            &mut block,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            Some(provider)
        ),
        S_OK
    );
    assert_eq!(XAsyncGetStatus(&mut block, false), E_ABORT);
    assert_eq!(WORK_RUNS.load(Ordering::SeqCst), 1);
    XTaskQueueCloseHandle(q);
}

#[test]
fn scheduled_work_discarded_with_its_queue_does_not_leak_its_call() {
    extern "system" fn provider(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        match op {
            OP_BEGIN => XAsyncSchedule(data.block, 0),
            _ => S_OK,
        }
    }
    let q = manual_queue();
    let block = Box::into_raw(Box::new(AsyncBlock {
        queue: q,
        context: std::ptr::null_mut(),
        callback: None,
        internal: [0; 4],
    }));
    assert_eq!(
        XAsyncBegin(block, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), Some(provider)),
        S_OK
    );
    let weak = Arc::downgrade(&live_call(block).expect("the call is on the block"));
    XAsyncCancel(block);
    assert_eq!(XAsyncGetStatus(block, false), E_ABORT);
    assert!(weak.upgrade().is_some(), "the queued work still holds the call");
    XTaskQueueCloseHandle(q);
    assert!(weak.upgrade().is_none(), "the discarded work leaked its call");
    drop(unsafe { Box::from_raw(block) });
}

#[test]
fn complete_call_uses_captured_callback_after_block_callback_is_cleared() {
    extern "system" fn noop_provider(_op: u32, _data: *const ProviderData) -> HRESULT {
        S_OK
    }
    extern "system" fn on_complete(block: *mut AsyncBlock) {
        let hits = unsafe { &*(*block).context.cast::<AtomicUsize>() };
        hits.fetch_add(1, Ordering::SeqCst);
    }

    let hits = AtomicUsize::new(0);
    let q = manual_queue();
    let mut block = Box::new(AsyncBlock {
        queue: q,
        context: (&raw const hits).cast_mut().cast(),
        callback: Some(on_complete),
        internal: [0; 4],
    });
    assert_eq!(
        XAsyncBegin(&mut *block, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), Some(noop_provider)),
        S_OK
    );
    XAsyncComplete(&mut *block, S_OK, 0);
    assert_eq!(XAsyncGetStatus(&mut *block, true), S_OK);

    block.callback = None;
    assert!(XTaskQueueDispatch(q, COMPLETION_PORT, 0));
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    XTaskQueueCloseHandle(q);
}

#[test]
fn complete_call_retains_queue_reference_across_status_publish() {
    extern "system" fn close_queue_on_cleanup(op: u32, data: *const ProviderData) -> HRESULT {
        if op == OP_CLEANUP {
            let block = unsafe { (*data).block };
            let q = unsafe { (*block).queue };
            XTaskQueueCloseHandle(q);
            unsafe { (*block).callback = None };
        }
        S_OK
    }
    extern "system" fn on_complete(block: *mut AsyncBlock) {
        let hits = unsafe { &*(*block).context.cast::<AtomicUsize>() };
        hits.fetch_add(1, Ordering::SeqCst);
    }

    let mut q: *const Queue = std::ptr::null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut q), S_OK);

    let hits = AtomicUsize::new(0);
    let mut block = Box::new(AsyncBlock {
        queue: q,
        context: (&raw const hits).cast_mut().cast(),
        callback: Some(on_complete),
        internal: [0; 4],
    });
    assert_eq!(
        XAsyncBegin(
            &mut *block,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            Some(close_queue_on_cleanup),
        ),
        S_OK
    );
    XAsyncComplete(&mut *block, S_OK, 0);
    assert_eq!(XAsyncGetStatus(&mut *block, false), S_OK);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[test]
fn a_call_keeps_the_queue_it_began_on_after_the_title_closes_its_handle() {
    if !holds_call_state() {
        return;
    }
    extern "system" fn noop_provider(_op: u32, _data: *const ProviderData) -> HRESULT {
        S_OK
    }
    extern "system" fn on_complete(block: *mut AsyncBlock) {
        let hits = unsafe { &*(*block).context.cast::<AtomicUsize>() };
        hits.fetch_add(1, Ordering::SeqCst);
    }

    let mut q: *const Queue = std::ptr::null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut q), S_OK);
    let weak = Arc::downgrade(&queue_from_handle(q).unwrap());
    let hits = AtomicUsize::new(0);
    let mut block = Box::new(AsyncBlock {
        queue: q,
        context: (&raw const hits).cast_mut().cast(),
        callback: Some(on_complete),
        internal: [0; 4],
    });
    assert_eq!(
        XAsyncBegin(&mut *block, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), Some(noop_provider)),
        S_OK
    );
    XTaskQueueCloseHandle(q);
    assert!(weak.upgrade().is_some(), "the pending call holds the queue it began on");

    XAsyncComplete(&mut *block, S_OK, 0);
    assert_eq!(XAsyncGetStatus(&mut *block, false), S_OK);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(weak.upgrade().is_none(), "the completed call gave its queue reference back");
}

#[test]
fn zeroed_block_at_left_behind_result_address_begins_new_call() {
    use std::sync::atomic::AtomicI32;

    struct CleanupProbe {
        cleaned: AtomicUsize,
        identity: usize,
        reentrant_begin: AtomicI32,
        reentrant_schedule: AtomicI32,
        reentrant_status: AtomicI32,
        reentrant_size_hr: AtomicI32,
        reentrant_size_val: AtomicUsize,
        reentrant_result_zero_hr: AtomicI32,
        reentrant_result_zero_used: AtomicUsize,
        reentrant_result_nonzero_hr: AtomicI32,
        reentrant_result_nonzero_used: AtomicUsize,
    }

    extern "system" fn left_provider(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        match op {
            OP_BEGIN => XAsyncComplete(data.block, S_OK, 1),
            OP_CLEANUP => {
                let probe = unsafe { &*data.context.cast::<CleanupProbe>() };
                probe.cleaned.fetch_add(1, Ordering::SeqCst);
                let id = probe.identity as *const c_void;
                probe.reentrant_begin.store(
                    XAsyncBegin(data.block, std::ptr::null_mut(), id, std::ptr::null(), Some(idle_provider)),
                    Ordering::SeqCst,
                );
                probe.reentrant_schedule.store(XAsyncSchedule(data.block, 0), Ordering::SeqCst);
                probe.reentrant_status.store(XAsyncGetStatus(data.block, false), Ordering::SeqCst);

                let mut size_val = 77usize;
                probe.reentrant_size_hr.store(
                    XAsyncGetResultSize(data.block, &raw mut size_val),
                    Ordering::SeqCst,
                );
                probe.reentrant_size_val.store(size_val, Ordering::SeqCst);

                let mut used_zero = 99usize;
                probe.reentrant_result_zero_hr.store(
                    XAsyncGetResult(data.block, id, 0, std::ptr::null_mut(), &raw mut used_zero),
                    Ordering::SeqCst,
                );
                probe.reentrant_result_zero_used.store(used_zero, Ordering::SeqCst);

                let mut out = 0u8;
                let mut used_one = 99usize;
                probe.reentrant_result_nonzero_hr.store(
                    XAsyncGetResult(data.block, id, 1, (&raw mut out).cast(), &raw mut used_one),
                    Ordering::SeqCst,
                );
                probe.reentrant_result_nonzero_used.store(used_one, Ordering::SeqCst);

                XAsyncComplete(data.block, E_ABORT, 0);
            }
            _ => {}
        }
        S_OK
    }
    extern "system" fn idle_provider(_op: u32, _data: *const ProviderData) -> HRESULT {
        S_OK
    }

    let q = manual_queue();
    let fresh = || AsyncBlock {
        queue: q,
        context: std::ptr::null_mut(),
        callback: None,
        internal: [0; 4],
    };
    let identity = 0x1eusize;
    let probe = CleanupProbe {
        cleaned: AtomicUsize::new(0),
        identity,
        reentrant_begin: AtomicI32::new(0),
        reentrant_schedule: AtomicI32::new(0),
        reentrant_status: AtomicI32::new(0),
        reentrant_size_hr: AtomicI32::new(0),
        reentrant_size_val: AtomicUsize::new(0),
        reentrant_result_zero_hr: AtomicI32::new(0),
        reentrant_result_zero_used: AtomicUsize::new(0),
        reentrant_result_nonzero_hr: AtomicI32::new(0),
        reentrant_result_nonzero_used: AtomicUsize::new(0),
    };
    let probe_ptr = (&raw const probe).cast_mut().cast::<c_void>();
    let identity_ptr = identity as *const c_void;

    struct CallsCleanup(*mut AsyncBlock);
    impl Drop for CallsCleanup {
        fn drop(&mut self) {
            lock_unpoisoned(&LIVE_CALLS).remove(&(self.0 as usize));
        }
    }

    let mut block = Box::new(fresh());
    let _cleanup1 = CallsCleanup(std::ptr::addr_of_mut!(*block));
    assert_eq!(
        XAsyncBegin(&mut *block, probe_ptr, identity_ptr, std::ptr::null(), Some(left_provider)),
        S_OK
    );
    assert_eq!(XAsyncGetStatus(&mut *block, false), S_OK);
    assert_eq!(
        XAsyncBegin(&mut *block, probe_ptr, identity_ptr, std::ptr::null(), Some(left_provider)),
        E_INVALIDARG
    );
    assert_eq!(probe.cleaned.load(Ordering::SeqCst), 0);

    block.internal[2] = 0;
    block.internal[0] = 1;
    assert_eq!(
        XAsyncBegin(&mut *block, probe_ptr, identity_ptr, std::ptr::null(), Some(left_provider)),
        E_INVALIDARG
    );
    assert_eq!(probe.cleaned.load(Ordering::SeqCst), 0);

    *block = fresh();
    assert_eq!(finished_with(&mut *block, identity_ptr, Ok(vec![9])), S_OK);
    assert_eq!(probe.cleaned.load(Ordering::SeqCst), 1, "left-behind call must receive OP_CLEANUP");
    assert_eq!(probe.reentrant_begin.load(Ordering::SeqCst), E_INVALIDARG);
    assert_eq!(probe.reentrant_schedule.load(Ordering::SeqCst), E_INVALIDARG);
    assert_eq!(probe.reentrant_status.load(Ordering::SeqCst), E_ILLEGAL_METHOD_CALL);
    assert_eq!(probe.reentrant_size_hr.load(Ordering::SeqCst), E_ILLEGAL_METHOD_CALL);
    assert_eq!(probe.reentrant_size_val.load(Ordering::SeqCst), 77);
    assert_eq!(probe.reentrant_result_zero_hr.load(Ordering::SeqCst), E_ILLEGAL_METHOD_CALL);
    assert_eq!(probe.reentrant_result_zero_used.load(Ordering::SeqCst), 99);
    assert_eq!(probe.reentrant_result_nonzero_hr.load(Ordering::SeqCst), E_ILLEGAL_METHOD_CALL);
    assert_eq!(probe.reentrant_result_nonzero_used.load(Ordering::SeqCst), 99);

    let mut out = 0u8;
    let mut used = 0usize;
    assert_eq!(
        XAsyncGetResult(&mut *block, identity_ptr, 1, (&raw mut out).cast(), &raw mut used),
        S_OK
    );
    assert_eq!((used, out), (1, 9));
    assert!(live_call(&mut *block).is_none());

    let mut block2 = Box::new(fresh());
    let _cleanup2 = CallsCleanup(std::ptr::addr_of_mut!(*block2));
    assert_eq!(
        XAsyncBegin(&mut *block2, std::ptr::null_mut(), identity_ptr, std::ptr::null(), Some(idle_provider)),
        S_OK
    );
    *block2 = fresh();
    assert_eq!(
        XAsyncBegin(&mut *block2, probe_ptr, identity_ptr, std::ptr::null(), Some(left_provider)),
        E_INVALIDARG
    );
    assert_eq!(probe.cleaned.load(Ordering::SeqCst), 1);
    XAsyncComplete(&mut *block2, E_ABORT, 0);
    assert!(live_call(&mut *block2).is_none());
    XTaskQueueCloseHandle(q);
}

#[test]
fn retiring_cleanup_window_rejects_concurrent_queries_and_preserves_incoming_call() {
    struct RetireGate {
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<bool>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        cleaned: AtomicUsize,
    }

    struct WorkerGuard {
        block: *mut AsyncBlock,
        release_tx: Option<std::sync::mpsc::Sender<()>>,
        handle: Option<std::thread::JoinHandle<HRESULT>>,
    }
    impl Drop for WorkerGuard {
        fn drop(&mut self) {
            self.release_tx.take();
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
            lock_unpoisoned(&LIVE_CALLS).remove(&(self.block as usize));
        }
    }

    extern "system" fn gated_left_provider(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        match op {
            OP_BEGIN => XAsyncComplete(data.block, S_OK, 1),
            OP_CLEANUP => {
                let gate = unsafe { &*data.context.cast::<RetireGate>() };
                gate.cleaned.fetch_add(1, Ordering::SeqCst);
                if let Some(tx) = lock_unpoisoned(&gate.entered_tx).take() {
                    let _ = tx.send(true);
                }
                if let Some(rx) = lock_unpoisoned(&gate.release_rx).take() {
                    let _ = rx.recv_timeout(Duration::from_secs(60));
                }
                XAsyncComplete(data.block, E_ABORT, 0);
            }
            _ => {}
        }
        S_OK
    }
    extern "system" fn noop_provider(_op: u32, _data: *const ProviderData) -> HRESULT {
        S_OK
    }

    let q = manual_queue();
    let mut block = Box::new(AsyncBlock {
        queue: q,
        context: std::ptr::null_mut(),
        callback: None,
        internal: [0; 4],
    });
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let gate = Arc::new(RetireGate {
        entered_tx: Mutex::new(Some(entered_tx)),
        release_rx: Mutex::new(Some(release_rx)),
        cleaned: AtomicUsize::new(0),
    });
    let gate_ptr = Arc::as_ptr(&gate).cast_mut().cast::<c_void>();
    let identity = 0x2e as *const c_void;

    assert_eq!(
        XAsyncBegin(&mut *block, gate_ptr, identity, std::ptr::null(), Some(gated_left_provider)),
        S_OK
    );
    assert_eq!(XAsyncGetStatus(&mut *block, false), S_OK);

    block.internal = [0; 4];
    let block_addr = std::ptr::addr_of_mut!(*block) as usize;
    let id_addr = identity as usize;
    let gate_for_t1 = Arc::clone(&gate);

    let t1 = std::thread::spawn(move || {
        let hr = finished_with(
            block_addr as *mut AsyncBlock,
            id_addr as *const c_void,
            Ok(vec![42]),
        );
        if let Some(tx) = lock_unpoisoned(&gate_for_t1.entered_tx).take() {
            let _ = tx.send(false);
        }
        hr
    });
    let mut worker = WorkerGuard {
        block: block_addr as *mut AsyncBlock,
        release_tx: Some(release_tx),
        handle: Some(t1),
    };

    assert!(
        entered_rx.recv_timeout(Duration::from_secs(60)).unwrap(),
        "incoming XAsyncBegin must enter OP_CLEANUP on the left-behind call"
    );

    let block_ptr = block_addr as *mut AsyncBlock;
    assert_eq!(
        XAsyncBegin(block_ptr, std::ptr::null_mut(), identity, std::ptr::null(), Some(noop_provider)),
        E_INVALIDARG
    );
    assert_eq!(XAsyncSchedule(block_ptr, 0), E_INVALIDARG);

    assert_eq!(XAsyncGetStatus(block_ptr, false), E_ILLEGAL_METHOD_CALL);
    assert_eq!(XAsyncGetStatus(block_ptr, true), E_ILLEGAL_METHOD_CALL);

    let mut size_out = 77usize;
    assert_eq!(XAsyncGetResultSize(block_ptr, &raw mut size_out), E_ILLEGAL_METHOD_CALL);
    assert_eq!(size_out, 77);

    let mut used_zero = 99usize;
    assert_eq!(
        XAsyncGetResult(block_ptr, identity, 0, std::ptr::null_mut(), &raw mut used_zero),
        E_ILLEGAL_METHOD_CALL
    );
    assert_eq!(used_zero, 99);

    let mut probe_out = 0x55u8;
    let mut used_one = 99usize;
    assert_eq!(
        XAsyncGetResult(
            block_ptr,
            identity,
            1,
            (&raw mut probe_out).cast(),
            &raw mut used_one,
        ),
        E_ILLEGAL_METHOD_CALL
    );
    assert_eq!((used_one, probe_out), (99, 0x55));

    let _ = worker.release_tx.take().unwrap().send(());
    assert_eq!(worker.handle.take().unwrap().join().unwrap(), S_OK);
    assert_eq!(gate.cleaned.load(Ordering::SeqCst), 1);

    assert_eq!(XAsyncGetStatus(&mut *block, false), S_OK);
    let mut final_size = 0usize;
    assert_eq!(XAsyncGetResultSize(&mut *block, &raw mut final_size), S_OK);
    assert_eq!(final_size, 1);

    let mut out = 0u8;
    let mut used = 0usize;
    assert_eq!(
        XAsyncGetResult(&mut *block, identity, 1, (&raw mut out).cast(), &raw mut used),
        S_OK
    );
    assert_eq!((used, out), (1, 42));
    assert!(live_call(&mut *block).is_none());
    XTaskQueueCloseHandle(q);
}

struct QueueGuard(*const Queue);
impl Drop for QueueGuard {
    fn drop(&mut self) {
        XTaskQueueTerminate(self.0, true, std::ptr::null_mut(), None);
        XTaskQueueCloseHandle(self.0);
    }
}

struct TimerShutdownGuard<T>(Arc<DelayTimer<T>>);
impl<T> Drop for TimerShutdownGuard<T> {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

struct TestTask(Box<dyn FnOnce() + Send>);

fn dispatch_test_task(task: TestTask) {
    (task.0)();
}

fn noop_on_wait(_: &TestTask) {}

#[test]
fn delayed_callbacks_reuse_single_timer_worker_thread() {
    const COUNT: usize = 100;

    let timer = Arc::new(DelayTimer::<TestTask>::new(
        dispatch_test_task,
        noop_on_wait,
    ));
    let _shutdown = TimerShutdownGuard(Arc::clone(&timer));

    let timer_state = Arc::new((
        Mutex::new((0usize, std::collections::HashSet::<std::thread::ThreadId>::new())),
        Condvar::new(),
    ));
    let now = Instant::now();
    for i in 0..COUNT {
        let st = Arc::clone(&timer_state);
        let deadline = now + Duration::from_millis(1 + (i as u64 % 5));
        assert!(
            timer
                .schedule_arc(
                    deadline,
                    TestTask(Box::new(move || {
                        let mut guard = lock_unpoisoned(&st.0);
                        guard.0 += 1;
                        guard.1.insert(std::thread::current().id());
                        if guard.0 == COUNT {
                            st.1.notify_all();
                        }
                    })),
                )
                .is_ok()
        );
    }
    let guard = lock_unpoisoned(&timer_state.0);
    let (guard, _) = timer_state
        .1
        .wait_timeout_while(guard, Duration::from_secs(30), |s| s.0 < COUNT)
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(guard.0, COUNT, "all 100 timer dispatches must complete");
    assert_eq!(guard.1.len(), 1, "DelayTimer must reuse one OS worker thread");
    drop(guard);
    assert_eq!(timer.worker_spawns(), 1);

    struct BurstCtx {
        state: Mutex<(usize, usize, std::collections::HashSet<std::thread::ThreadId>)>,
        done: Condvar,
    }

    extern "system" fn cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<BurstCtx>() };
        let mut state = lock_unpoisoned(&ctx.state);
        state.0 += 1;
        if canceled {
            state.1 += 1;
        }
        state.2.insert(std::thread::current().id());
        if state.0 == COUNT {
            ctx.done.notify_all();
        }
    }

    let ctx = Box::new(BurstCtx {
        state: Mutex::new((0, 0, std::collections::HashSet::new())),
        done: Condvar::new(),
    });
    let mut q = std::ptr::null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut q), S_OK);
    let _guard = QueueGuard(q);

    let raw_ctx = (&*ctx as *const BurstCtx).cast_mut().cast();
    for i in 0..COUNT {
        let delay_ms = 1 + (i as u32 % 5);
        assert_eq!(
            XTaskQueueSubmitDelayedCallback(q, WORK_PORT, delay_ms, raw_ctx, Some(cb)),
            S_OK
        );
    }

    let guard = lock_unpoisoned(&ctx.state);
    let (guard, _) = ctx
        .done
        .wait_timeout_while(guard, Duration::from_secs(30), |s| s.0 < COUNT)
        .unwrap_or_else(|e| e.into_inner());
    let completed = guard.0;
    let canceled = guard.1;
    let callback_tids = guard.2.clone();
    drop(guard);

    let timer_tid = DELAY_TIMER
        .worker_thread_id()
        .expect("delay timer worker must be running");
    assert_eq!(completed, COUNT, "all 100 delayed callbacks must complete");
    assert_eq!(canceled, 0, "no delayed callbacks should be canceled");
    assert!(
        !callback_tids.contains(&timer_tid),
        "delayed Immediate callbacks must run on pool workers, not the timer thread"
    );
}

#[test]
fn delayed_callback_can_reentrantly_schedule_another_delayed_callback() {
    struct ReentrantCtx {
        q: *const Queue,
        other_q: *const Queue,
        other_term_hr: Mutex<Option<HRESULT>>,
        events: Mutex<Vec<(&'static str, bool, std::thread::ThreadId)>>,
        done: Condvar,
    }

    extern "system" fn outer_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<ReentrantCtx>() };
        let tid = std::thread::current().id();
        {
            let mut events = lock_unpoisoned(&ctx.events);
            events.push(("outer", canceled, tid));
        }
        let raw = (ctx as *const ReentrantCtx).cast_mut().cast();
        assert_eq!(
            XTaskQueueSubmitDelayedCallback(ctx.q, WORK_PORT, 1, raw, Some(inner_delayed_cb)),
            S_OK
        );
        assert_eq!(
            XTaskQueueSubmitDelayedCallback(ctx.q, WORK_PORT, 0, raw, Some(inner_immediate_cb)),
            S_OK
        );
        let hr = XTaskQueueTerminate(ctx.other_q, true, std::ptr::null_mut(), None);
        *lock_unpoisoned(&ctx.other_term_hr) = Some(hr);
    }

    extern "system" fn inner_immediate_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<ReentrantCtx>() };
        let mut events = lock_unpoisoned(&ctx.events);
        events.push(("inner_immediate", canceled, std::thread::current().id()));
        if events.len() == 4 {
            ctx.done.notify_all();
        }
    }

    extern "system" fn inner_delayed_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<ReentrantCtx>() };
        let mut events = lock_unpoisoned(&ctx.events);
        events.push(("inner_delayed", canceled, std::thread::current().id()));
        if events.len() == 4 {
            ctx.done.notify_all();
        }
    }

    extern "system" fn other_delayed_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<ReentrantCtx>() };
        let mut events = lock_unpoisoned(&ctx.events);
        events.push(("other_canceled", canceled, std::thread::current().id()));
        if events.len() == 4 {
            ctx.done.notify_all();
        }
    }

    let mut q = std::ptr::null();
    let mut other_q = std::ptr::null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut q), S_OK);
    assert_eq!(XTaskQueueCreate(3, 3, &mut other_q), S_OK);
    let ctx = Box::new(ReentrantCtx {
        q,
        other_q,
        other_term_hr: Mutex::new(None),
        events: Mutex::new(Vec::new()),
        done: Condvar::new(),
    });
    let _q_guard = QueueGuard(q);
    let _other_guard = QueueGuard(other_q);

    let raw = (&*ctx as *const ReentrantCtx).cast_mut().cast();
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(other_q, WORK_PORT, 180_000, raw, Some(other_delayed_cb)),
        S_OK
    );
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 1, raw, Some(outer_cb)),
        S_OK
    );

    let guard = lock_unpoisoned(&ctx.events);
    let (guard, _) = ctx
        .done
        .wait_timeout_while(guard, Duration::from_secs(30), |e| e.len() < 4)
        .unwrap_or_else(|e| e.into_inner());
    let events = guard.clone();
    drop(guard);

    assert_eq!(*lock_unpoisoned(&ctx.other_term_hr), Some(S_OK));
    assert_eq!(events.len(), 4, "unexpected events: {events:?}");
    assert!(events.iter().any(|(name, c, _)| *name == "outer" && !c));
    assert!(events.iter().any(|(name, c, _)| *name == "inner_immediate" && !c));
    assert!(events.iter().any(|(name, c, _)| *name == "inner_delayed" && !c));
    assert!(events.iter().any(|(name, c, _)| *name == "other_canceled" && *c));
    let outer_tid = events.iter().find(|e| e.0 == "outer").unwrap().2;
    let immediate_tid = events.iter().find(|e| e.0 == "inner_immediate").unwrap().2;
    let delayed_tid = events.iter().find(|e| e.0 == "inner_delayed").unwrap().2;
    let other_canceled_tid = events.iter().find(|e| e.0 == "other_canceled").unwrap().2;
    let timer_tid = DELAY_TIMER
        .worker_thread_id()
        .expect("delay timer worker must be running");
    assert_eq!(outer_tid, immediate_tid);
    assert_ne!(outer_tid, timer_tid);
    assert_ne!(delayed_tid, timer_tid);
    assert_ne!(other_canceled_tid, timer_tid);
}

#[test]
fn delay_timer_orders_by_deadline_and_breaks_ties_fifo() {
    let timer = Arc::new(DelayTimer::<TestTask>::new(
        dispatch_test_task,
        noop_on_wait,
    ));
    let _shutdown = TimerShutdownGuard(Arc::clone(&timer));

    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();

    assert!(
        timer
            .schedule_arc(
                Instant::now() + Duration::from_millis(1),
                TestTask(Box::new(move || {
                    let _ = entered_tx.send(());
                    let _ = release_rx.recv_timeout(Duration::from_secs(30));
                })),
            )
            .is_ok()
    );
    entered_rx.recv_timeout(Duration::from_secs(30)).unwrap();

    let state = Arc::new((Mutex::new(Vec::<&'static str>::new()), Condvar::new()));
    let base = Instant::now() + Duration::from_millis(20);
    let t1 = base + Duration::from_millis(10);
    let t2 = base + Duration::from_millis(20);
    let t3 = base + Duration::from_millis(30);

    let inputs = [
        (t3, "t3-a"),
        (t1, "t1-a"),
        (t2, "t2-a"),
        (t1, "t1-b"),
        (t3, "t3-b"),
        (t2, "t2-b"),
        (t1, "t1-c"),
    ];
    for (deadline, label) in inputs {
        let st = Arc::clone(&state);
        assert!(
            timer
                .schedule_arc(
                    deadline,
                    TestTask(Box::new(move || {
                        let mut log = lock_unpoisoned(&st.0);
                        log.push(label);
                        if log.len() == 7 {
                            st.1.notify_all();
                        }
                    })),
                )
                .is_ok()
        );
    }

    release_tx.send(()).unwrap();
    let guard = lock_unpoisoned(&state.0);
    let (guard, _) = state
        .1
        .wait_timeout_while(guard, Duration::from_secs(30), |log| log.len() < 7)
        .unwrap_or_else(|e| e.into_inner());
    assert_eq!(
        *guard,
        vec!["t1-a", "t1-b", "t1-c", "t2-a", "t2-b", "t3-a", "t3-b"]
    );
}

#[test]
fn earlier_deadline_preempts_far_future_timer_wait() {
    struct Ctx {
        long_fired: AtomicBool,
        long_canceled: AtomicBool,
        short_tx: Mutex<Option<std::sync::mpsc::Sender<bool>>>,
    }

    extern "system" fn long_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        ctx.long_canceled.store(canceled, Ordering::Release);
        ctx.long_fired.store(true, Ordering::Release);
    }

    extern "system" fn short_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        if let Some(tx) = lock_unpoisoned(&ctx.short_tx).take() {
            let _ = tx.send(canceled);
        }
    }

    let (short_tx, short_rx) = std::sync::mpsc::channel();
    let ctx = Box::new(Ctx {
        long_fired: AtomicBool::new(false),
        long_canceled: AtomicBool::new(false),
        short_tx: Mutex::new(Some(short_tx)),
    });
    let raw = (&*ctx as *const Ctx).cast_mut().cast();

    let mut q_long = std::ptr::null();
    let mut q_short = std::ptr::null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut q_long), S_OK);
    assert_eq!(XTaskQueueCreate(3, 3, &mut q_short), S_OK);
    let _guard_long = QueueGuard(q_long);
    let _guard_short = QueueGuard(q_short);

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q_long, WORK_PORT, 180_000, raw, Some(long_cb)),
        S_OK
    );
    let accounting = Arc::clone(&queue_from_handle(q_long).unwrap().accounting);
    let limit = Instant::now() + Duration::from_secs(60);
    while lock_unpoisoned(&accounting.term).delayed == 0 {
        assert!(Instant::now() < limit, "the far-future timer never started waiting");
        std::thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q_short, WORK_PORT, 5, raw, Some(short_cb)),
        S_OK
    );
    let short_canceled = short_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(!short_canceled, "short timer must fire uncanceled before the 180s timer");
    assert!(
        !ctx.long_fired.load(Ordering::Acquire),
        "180s timer must still be pending when 5ms timer fires"
    );

    assert_eq!(XTaskQueueTerminate(q_long, true, std::ptr::null_mut(), None), S_OK);
    assert!(ctx.long_fired.load(Ordering::Acquire));
    assert!(ctx.long_canceled.load(Ordering::Acquire));
}

#[test]
fn delay_timer_handles_zero_past_and_overflowing_deadlines() {
    struct ZeroCtx {
        caller_tid: std::thread::ThreadId,
        ran_tid: Mutex<Option<std::thread::ThreadId>>,
        canceled: AtomicBool,
    }
    extern "system" fn zero_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<ZeroCtx>() };
        ctx.canceled.store(canceled, Ordering::Release);
        *lock_unpoisoned(&ctx.ran_tid) = Some(std::thread::current().id());
    }

    let mut q = std::ptr::null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut q), S_OK);
    let ctx = Box::new(ZeroCtx {
        caller_tid: std::thread::current().id(),
        ran_tid: Mutex::new(None),
        canceled: AtomicBool::new(true),
    });
    let raw = (&*ctx as *const ZeroCtx).cast_mut().cast();
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 0, raw, Some(zero_cb)),
        S_OK
    );
    assert_eq!(*lock_unpoisoned(&ctx.ran_tid), Some(ctx.caller_tid));
    assert!(!ctx.canceled.load(Ordering::Acquire));
    XTaskQueueTerminate(q, true, std::ptr::null_mut(), None);
    XTaskQueueCloseHandle(q);

    let timer = Arc::new(DelayTimer::<TestTask>::new(
        dispatch_test_task,
        noop_on_wait,
    ));
    let _shutdown = TimerShutdownGuard(Arc::clone(&timer));
    let (tx, rx) = std::sync::mpsc::channel();
    let past = Instant::now()
        .checked_sub(Duration::from_secs(60))
        .unwrap_or_else(Instant::now);
    assert!(
        timer
            .schedule_arc(
                past,
                TestTask(Box::new(move || {
                    let _ = tx.send(());
                })),
            )
            .is_ok()
    );
    rx.recv_timeout(Duration::from_secs(10)).unwrap();

    let now = Instant::now();
    assert_eq!(
        deadline_after(now, Duration::from_millis(5)),
        now + Duration::from_millis(5)
    );
    let clamped = deadline_after(now, Duration::MAX);
    assert!(clamped >= now);
}

#[test]
fn delay_timer_survives_panicking_callback_and_runs_subsequent_work() {
    let timer = Arc::new(DelayTimer::<TestTask>::new(
        dispatch_test_task,
        noop_on_wait,
    ));
    let _shutdown = TimerShutdownGuard(Arc::clone(&timer));

    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let now = Instant::now();

    assert!(
        timer
            .schedule_arc(
                now,
                TestTask(Box::new(move || {
                    let _ = entered_tx.send(std::thread::current().id());
                    let _ = release_rx.recv_timeout(Duration::from_secs(30));
                })),
            )
            .is_ok()
    );
    let tid0 = entered_rx.recv_timeout(Duration::from_secs(30)).unwrap();

    let (tx1, rx1) = std::sync::mpsc::channel();
    let (tx2, rx2) = std::sync::mpsc::channel();
    let base = Instant::now();
    assert!(
        timer
            .schedule_arc(
                base,
                TestTask(Box::new(move || {
                    let _ = tx1.send(std::thread::current().id());
                    panic!("intentional timer callback panic");
                })),
            )
            .is_ok()
    );
    assert!(
        timer
            .schedule_arc(
                base + Duration::from_millis(1),
                TestTask(Box::new(move || {
                    let _ = tx2.send(std::thread::current().id());
                })),
            )
            .is_ok()
    );
    release_tx.send(()).unwrap();

    let tid1 = rx1.recv_timeout(Duration::from_secs(30)).unwrap();
    let tid2 = rx2.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(tid1, tid0);
    assert_ne!(tid2, tid1, "WorkerExit must respawn a replacement timer thread");

    let (tx3, rx3) = std::sync::mpsc::channel();
    assert!(
        timer
            .schedule_arc(
                Instant::now(),
                TestTask(Box::new(move || {
                    let _ = tx3.send(std::thread::current().id());
                })),
            )
            .is_ok()
    );
    let tid3 = rx3.recv_timeout(Duration::from_secs(30)).unwrap();

    assert_eq!(
        tid3, tid2,
        "the replacement timer worker must stay active for subsequent work"
    );
    assert_eq!(timer.worker_spawns(), 2);
}

#[test]
fn terminate_composite_queue_only_cancels_its_own_delayed_tasks() {
    struct Ctx {
        base_ran: AtomicBool,
        base_canceled: AtomicBool,
        comp_ran: AtomicBool,
        comp_canceled: AtomicBool,
    }
    extern "system" fn base_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        ctx.base_canceled.store(canceled, Ordering::Release);
        ctx.base_ran.store(true, Ordering::Release);
    }
    extern "system" fn comp_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        ctx.comp_canceled.store(canceled, Ordering::Release);
        ctx.comp_ran.store(true, Ordering::Release);
    }

    let base = manual_queue();
    let _base_guard = QueueGuard(base);
    let mut work_port = std::ptr::null();
    let mut comp_port = std::ptr::null();
    assert_eq!(XTaskQueueGetPort(base, WORK_PORT, &mut work_port), S_OK);
    assert_eq!(XTaskQueueGetPort(base, COMPLETION_PORT, &mut comp_port), S_OK);
    let mut composite = std::ptr::null();
    assert_eq!(XTaskQueueCreateComposite(work_port, comp_port, &mut composite), S_OK);
    let _comp_guard = QueueGuard(composite);

    let ctx = Box::new(Ctx {
        base_ran: AtomicBool::new(false),
        base_canceled: AtomicBool::new(false),
        comp_ran: AtomicBool::new(false),
        comp_canceled: AtomicBool::new(false),
    });
    let raw = (&*ctx as *const Ctx).cast_mut().cast();

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(base, WORK_PORT, 10, raw, Some(base_cb)),
        S_OK
    );
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(composite, WORK_PORT, 180_000, raw, Some(comp_cb)),
        S_OK
    );

    let comp_acc = Arc::clone(&queue_from_handle(composite).unwrap().accounting);
    let limit = Instant::now() + Duration::from_secs(60);
    while lock_unpoisoned(&comp_acc.term).delayed == 0 {
        assert!(Instant::now() < limit, "composite delayed task never started waiting");
        std::thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(XTaskQueueTerminate(composite, true, std::ptr::null_mut(), None), S_OK);
    assert!(ctx.comp_ran.load(Ordering::Acquire));
    assert!(ctx.comp_canceled.load(Ordering::Acquire));
    assert!(!ctx.base_canceled.load(Ordering::Acquire));

    assert!(
        XTaskQueueDispatch(base, WORK_PORT, 30_000),
        "base queue delayed task must still deliver uncanceled"
    );
    assert!(ctx.base_ran.load(Ordering::Acquire));
    assert!(!ctx.base_canceled.load(Ordering::Acquire));
}

#[test]
fn blocking_immediate_delayed_callback_does_not_block_other_delayed_callbacks() {
    struct Ctx {
        a_entered_tx: Mutex<Option<std::sync::mpsc::Sender<std::thread::ThreadId>>>,
        b_ran_rx: Mutex<Option<std::sync::mpsc::Receiver<std::thread::ThreadId>>>,
        b_ran_tx: Mutex<Option<std::sync::mpsc::Sender<std::thread::ThreadId>>>,
        a_done_tx: Mutex<Option<std::sync::mpsc::Sender<(bool, Option<std::thread::ThreadId>)>>>,
        b_canceled: AtomicBool,
    }

    extern "system" fn cb_a(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        if let Some(tx) = lock_unpoisoned(&ctx.a_entered_tx).take() {
            let _ = tx.send(std::thread::current().id());
        }
        let rx = lock_unpoisoned(&ctx.b_ran_rx).take();
        let b_tid = rx.and_then(|rx| rx.recv_timeout(Duration::from_secs(5)).ok());
        if let Some(tx) = lock_unpoisoned(&ctx.a_done_tx).take() {
            let _ = tx.send((canceled, b_tid));
        }
    }

    extern "system" fn cb_b(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        ctx.b_canceled.store(canceled, Ordering::Release);
        if let Some(tx) = lock_unpoisoned(&ctx.b_ran_tx).take() {
            let _ = tx.send(std::thread::current().id());
        }
    }

    let (a_entered_tx, a_entered_rx) = std::sync::mpsc::channel();
    let (b_ran_tx, b_ran_rx) = std::sync::mpsc::channel();
    let (a_done_tx, a_done_rx) = std::sync::mpsc::channel();
    let ctx = Box::new(Ctx {
        a_entered_tx: Mutex::new(Some(a_entered_tx)),
        b_ran_rx: Mutex::new(Some(b_ran_rx)),
        b_ran_tx: Mutex::new(Some(b_ran_tx)),
        a_done_tx: Mutex::new(Some(a_done_tx)),
        b_canceled: AtomicBool::new(true),
    });

    let mut q = std::ptr::null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut q), S_OK);
    let _guard = QueueGuard(q);

    let raw = (&*ctx as *const Ctx).cast_mut().cast();
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 1, raw, Some(cb_a)),
        S_OK
    );
    let a_tid = a_entered_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("callback A never started");

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 1, raw, Some(cb_b)),
        S_OK
    );
    let (a_canceled, b_tid) = a_done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("callback A never finished");

    assert!(!a_canceled, "callback A must not be canceled");
    let b_tid = b_tid.expect(
        "delayed callback A on an Immediate port deadlocked waiting for delayed callback B",
    );
    let timer_tid = DELAY_TIMER
        .worker_thread_id()
        .expect("delay timer worker must be running");
    assert!(!ctx.b_canceled.load(Ordering::Acquire));
    assert_ne!(a_tid, b_tid);
    assert_ne!(a_tid, timer_tid);
    assert_ne!(b_tid, timer_tid);
}

#[test]
fn blocking_monitor_on_delayed_delivery_does_not_block_other_delayed_callbacks() {
    struct Ctx {
        mon_entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        other_ran_rx: Mutex<Option<std::sync::mpsc::Receiver<std::thread::ThreadId>>>,
        other_ran_tx: Mutex<Option<std::sync::mpsc::Sender<std::thread::ThreadId>>>,
        mon_done_tx:
            Mutex<Option<std::sync::mpsc::Sender<(std::thread::ThreadId, Option<std::thread::ThreadId>)>>>,
        mon_task_ran: AtomicBool,
        mon_task_canceled: AtomicBool,
        other_canceled: AtomicBool,
    }

    extern "system" fn monitor_cb(ctx: *mut c_void, _queue: *const Queue, _port: u32) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        if let Some(tx) = lock_unpoisoned(&ctx.mon_entered_tx).take() {
            let _ = tx.send(());
        }
        let rx = lock_unpoisoned(&ctx.other_ran_rx).take();
        let other_tid = rx.and_then(|rx| rx.recv_timeout(Duration::from_secs(5)).ok());
        if let Some(tx) = lock_unpoisoned(&ctx.mon_done_tx).take() {
            let _ = tx.send((std::thread::current().id(), other_tid));
        }
    }

    extern "system" fn mon_task_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        ctx.mon_task_canceled.store(canceled, Ordering::Release);
        ctx.mon_task_ran.store(true, Ordering::Release);
    }

    extern "system" fn other_cb(ctx: *mut c_void, canceled: bool) {
        let ctx = unsafe { &*ctx.cast::<Ctx>() };
        ctx.other_canceled.store(canceled, Ordering::Release);
        if let Some(tx) = lock_unpoisoned(&ctx.other_ran_tx).take() {
            let _ = tx.send(std::thread::current().id());
        }
    }

    let (mon_entered_tx, mon_entered_rx) = std::sync::mpsc::channel();
    let (other_ran_tx, other_ran_rx) = std::sync::mpsc::channel();
    let (mon_done_tx, mon_done_rx) = std::sync::mpsc::channel();
    let ctx = Box::new(Ctx {
        mon_entered_tx: Mutex::new(Some(mon_entered_tx)),
        other_ran_rx: Mutex::new(Some(other_ran_rx)),
        other_ran_tx: Mutex::new(Some(other_ran_tx)),
        mon_done_tx: Mutex::new(Some(mon_done_tx)),
        mon_task_ran: AtomicBool::new(false),
        mon_task_canceled: AtomicBool::new(true),
        other_canceled: AtomicBool::new(true),
    });

    let mut q_mon = std::ptr::null();
    let mut q_other = std::ptr::null();
    assert_eq!(XTaskQueueCreate(0, 0, &mut q_mon), S_OK);
    assert_eq!(XTaskQueueCreate(3, 3, &mut q_other), S_OK);
    let _guard_mon = QueueGuard(q_mon);
    let _guard_other = QueueGuard(q_other);

    let raw = (&*ctx as *const Ctx).cast_mut().cast();
    let mut mon_token = 0u64;
    assert_eq!(
        XTaskQueueRegisterMonitor(q_mon, raw, Some(monitor_cb), &mut mon_token),
        S_OK
    );

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q_mon, WORK_PORT, 1, raw, Some(mon_task_cb)),
        S_OK
    );
    mon_entered_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("monitor callback never started");

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(q_other, WORK_PORT, 1, raw, Some(other_cb)),
        S_OK
    );
    let (mon_tid, other_tid) = mon_done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("monitor callback never finished");

    let other_tid = other_tid
        .expect("blocking monitor on delayed delivery blocked another delayed callback");
    assert!(!ctx.other_canceled.load(Ordering::Acquire));

    XTaskQueueUnregisterMonitor(q_mon, mon_token);
    assert!(
        XTaskQueueDispatch(q_mon, WORK_PORT, 5_000),
        "manual queue delayed task must still dispatch uncanceled"
    );
    assert!(ctx.mon_task_ran.load(Ordering::Acquire));
    assert!(!ctx.mon_task_canceled.load(Ordering::Acquire));

    let timer_tid = DELAY_TIMER
        .worker_thread_id()
        .expect("delay timer worker must be running");
    assert_ne!(mon_tid, other_tid);
    assert_ne!(mon_tid, timer_tid);
    assert_ne!(other_tid, timer_tid);
}

#[derive(Default)]
struct Counts {
    ran: AtomicUsize,
    terminated: AtomicUsize,
    callback_failed: AtomicBool,
}

fn callback_check(counts: &Counts, condition: bool) {
    if !condition {
        counts.callback_failed.store(true, Ordering::SeqCst);
    }
}

extern "system" fn terminated(context: *mut c_void) {
    let counts = unsafe { &*context.cast::<Counts>() };
    counts.terminated.fetch_add(1, Ordering::SeqCst);
}

fn counts_context(counts: &Counts) -> *mut c_void {
    (counts as *const Counts).cast_mut().cast()
}

fn spin_until(flag: &AtomicBool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !flag.load(Ordering::SeqCst) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::yield_now();
    }
    true
}

fn wait_for_held_waiter(handle: *const Queue) -> bool {
    let Some(queue) = queue_from_handle(handle) else {
        return false;
    };
    let term = lock_unpoisoned(&queue.accounting.term);
    let (term, _) = queue
        .accounting
        .term_cv
        .wait_timeout_while(term, Duration::from_secs(5), |term| term.held_by_waiters == 0)
        .unwrap_or_else(|e| e.into_inner());
    term.held_by_waiters > 0
}

fn eventually(queue: *const Queue, counts: &Counts, n: usize, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while counts.terminated.load(Ordering::SeqCst) < n {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::yield_now();
    }
    assert_eq!(
        XTaskQueueTerminate(queue, true, std::ptr::null_mut(), None),
        S_OK,
        "{what}: external termination drain",
    );
    assert!(!counts.callback_failed.load(Ordering::SeqCst), "{what}: callback reported a failure");
    assert_eq!(counts.terminated.load(Ordering::SeqCst), n, "{what}: once each");
}

fn dispatch_on_a_thread(queue: *const Queue) -> std::sync::mpsc::Receiver<bool> {
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let at = queue as usize;
    std::thread::spawn(move || {
        let _ = done_tx.send(XTaskQueueDispatch(at as *const Queue, WORK_PORT, 0));
    });
    done_rx
}

#[test]
fn terminate_reentrant_cancel_and_notification() {
    struct State {
        queue: usize,
        events: std::sync::mpsc::Sender<&'static str>,
    }
    extern "system" fn done(ctx: *mut c_void) {
        let state = unsafe { &*ctx.cast::<State>() };
        let _ = state.events.send("done");
    }
    extern "system" fn reenter(ctx: *mut c_void) {
        let state = unsafe { &*ctx.cast::<State>() };
        XTaskQueueTerminate(state.queue as *const Queue, true, ctx, Some(done));
        let _ = state.events.send("returned");
    }
    extern "system" fn first(ctx: *mut c_void, canceled: bool) {
        if canceled {
            reenter(ctx);
        }
    }
    extern "system" fn sibling(ctx: *mut c_void, canceled: bool) {
        let state = unsafe { &*ctx.cast::<State>() };
        if canceled {
            let _ = state.events.send("sibling");
        }
    }

    for wait in [true, false] {
        for cancel in [true, false] {
            let queue = manual_queue() as usize;
            let (events, rx) = std::sync::mpsc::channel();
            let state = Box::into_raw(Box::new(State { queue, events })) as usize;
            let worker = std::thread::spawn(move || {
                let q = queue as *const Queue;
                let ctx = state as *mut c_void;
                if cancel {
                    for cb in [first as XTaskQueueCallback, sibling] {
                        assert_eq!(XTaskQueueSubmitDelayedCallback(q, WORK_PORT, 0, ctx, Some(cb)), S_OK);
                    }
                }
                assert_eq!(XTaskQueueTerminate(q, wait, ctx, (!cancel).then_some(reenter)), S_OK);
                XTaskQueueTerminate(q, true, std::ptr::null_mut(), None);
                unsafe { drop(Box::from_raw(state as *mut State)) };
                XTaskQueueCloseHandle(q);
            });
            let mut events = Vec::new();
            loop {
                match rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(event) => events.push(event),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => panic!("deadlock: wait={wait}, cancel={cancel}, events={events:?}"),
                }
            }
            worker.join().unwrap();
            if cancel {
                assert_eq!(events, ["returned", "sibling", "done"]);
            } else {
                assert_eq!(events, ["returned", "done"]);
            }
        }
    }
}

#[test]
fn terminate_with_wait_from_a_task_of_the_queue_returns() {
    static QUEUE: AtomicUsize = AtomicUsize::new(0);
    extern "system" fn terminates(context: *mut c_void, _canceled: bool) {
        let queue = QUEUE.load(Ordering::SeqCst) as *const Queue;
        let result = XTaskQueueTerminate(queue, true, context, Some(terminated));
        let counts = unsafe { &*context.cast::<Counts>() };
        callback_check(counts, result == S_OK);
        callback_check(counts, counts.terminated.load(Ordering::SeqCst) == 0);
        counts.ran.fetch_add(1, Ordering::SeqCst);
    }
    let counts = Box::leak(Box::new(Counts::default()));
    let queue = manual_queue();
    QUEUE.store(queue as usize, Ordering::SeqCst);
    assert_eq!(
        XTaskQueueSubmitDelayedCallback(queue, WORK_PORT, 0, counts_context(counts), Some(terminates)),
        S_OK
    );
    let dispatched = dispatch_on_a_thread(queue).recv_timeout(Duration::from_secs(5)).expect("the task waited for itself");
    assert!(dispatched);
    assert_eq!(counts.ran.load(Ordering::SeqCst), 1);
    eventually(queue, counts, 1, "reported once the task returned");
    XTaskQueueCloseHandle(queue);
}

#[test]
fn terminate_with_wait_from_a_task_still_waits_for_another_running_task() {
    static QUEUE: AtomicUsize = AtomicUsize::new(0);
    static STARTED: AtomicBool = AtomicBool::new(false);
    static RELEASE: AtomicBool = AtomicBool::new(false);
    static HELD_DONE: AtomicBool = AtomicBool::new(false);
    extern "system" fn held(_context: *mut c_void, _canceled: bool) {
        STARTED.store(true, Ordering::SeqCst);
        HELD_DONE.store(spin_until(&RELEASE), Ordering::SeqCst);
    }
    extern "system" fn terminates(context: *mut c_void, _canceled: bool) {
        let queue = QUEUE.load(Ordering::SeqCst) as *const Queue;
        let result = XTaskQueueTerminate(queue, true, context, Some(terminated));
        let held_done = HELD_DONE.load(Ordering::SeqCst);
        let counts = unsafe { &*context.cast::<Counts>() };
        callback_check(counts, result == S_OK);
        callback_check(counts, held_done);
        callback_check(counts, counts.terminated.load(Ordering::SeqCst) == 0);
        counts.ran.fetch_add(1, Ordering::SeqCst);
    }
    let counts = Box::leak(Box::new(Counts::default()));
    let queue = manual_queue();
    QUEUE.store(queue as usize, Ordering::SeqCst);

    assert_eq!(XTaskQueueSubmitDelayedCallback(queue, WORK_PORT, 0, std::ptr::null_mut(), Some(held)), S_OK);
    let holder = dispatch_on_a_thread(queue);
    assert!(spin_until(&STARTED), "held task never started");

    assert_eq!(
        XTaskQueueSubmitDelayedCallback(queue, WORK_PORT, 0, counts_context(counts), Some(terminates)),
        S_OK
    );
    let done = dispatch_on_a_thread(queue);
    assert!(wait_for_held_waiter(queue), "the task never entered its wait");

    RELEASE.store(true, Ordering::SeqCst);
    assert!(holder.recv_timeout(Duration::from_secs(5)).unwrap());
    let dispatched = done.recv_timeout(Duration::from_secs(5)).expect("terminate never returned");
    assert!(dispatched);
    assert_eq!(counts.ran.load(Ordering::SeqCst), 1);
    eventually(queue, counts, 1, "reported once both returned");
    XTaskQueueCloseHandle(queue);
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const PENDING_MOST: u64 = 64 << 20;

const PENDING_BATCHES: usize = 256;

static PENDING_BYTES: AtomicU64 = AtomicU64::new(0);

static RELEASED_INLINE: AtomicU64 = AtomicU64::new(0);

static STOPPED: AtomicBool = AtomicBool::new(false);

type Batch = (Box<dyn std::any::Any + Send>, u64);

pub(in crate::host) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_RELEASE_APART").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            grace_frames = crate::host::scratch::surplus::GRACE,
            waiting_most_mb = PENDING_MOST >> 20,
            waiting_batches = PENDING_BATCHES,
            "list buffers past their pools' caps: {} (COROQ_RELEASE_APART=0: let go where the lists are reset, as before)",
            if on {
                "parked for the next list and let go once unused for the grace or under card pressure, with the lists' \
                 upload buffers, on a thread of their own"
            } else {
                "let go where the lists are reset"
            }
        );
        on
    })
}

fn asked(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"))
}

pub(in crate::host) fn stop() {
    STOPPED.store(true, Ordering::Release);
}

pub(in crate::host) fn waiting() -> (u64, u64) {
    (PENDING_BYTES.load(Ordering::Relaxed), RELEASED_INLINE.load(Ordering::Relaxed))
}

pub(in crate::host) struct ReleaseQueue {
    batches: std::sync::mpsc::SyncSender<Batch>,
    pending: &'static AtomicU64,
    most: u64,
    stopped: &'static AtomicBool,
}

impl ReleaseQueue {
    fn start(most: u64, batches: usize, pending: &'static AtomicU64, stopped: &'static AtomicBool) -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Batch>(batches);
        std::thread::Builder::new()
            .name("coroq-release".into())
            .spawn(move || {
                while let Ok((gone, bytes)) = rx.recv() {
                    if stopped.load(Ordering::Acquire) {
                        std::mem::forget(gone);
                    } else {
                        drop(gone);
                    }
                    pending.fetch_sub(bytes, Ordering::Release);
                }
            })
            .inspect_err(|e| {
                tracing::warn!(
                    target: "coroq_gpu::host",
                    error = %e,
                    "list buffers: no release thread, they are let go where they are returned"
                )
            })
            .ok()?;
        Some(Self { batches: tx, pending, most, stopped })
    }

    pub(in crate::host) fn offer<T: Send + 'static>(&self, gone: T, bytes: u64) -> Option<T> {
        if self.stopped.load(Ordering::Acquire) {
            std::mem::forget(gone);
            return None;
        }
        let most = self.most;
        let room = |pending: u64| pending.checked_add(bytes).filter(|&sum| pending == 0 || sum <= most);
        if self.pending.fetch_update(Ordering::AcqRel, Ordering::Acquire, room).is_err() {
            return Some(gone);
        }
        use std::sync::mpsc::TrySendError::{Disconnected, Full};
        match self.batches.try_send((Box::new(gone), bytes)) {
            Ok(()) => None,
            Err(Full((gone, _)) | Disconnected((gone, _))) => {
                self.pending.fetch_sub(bytes, Ordering::Release);
                gone.downcast::<T>().ok().map(|gone| *gone)
            }
        }
    }
}

thread_local! {
    static FALLBACK: std::cell::RefCell<Option<Vec<Box<dyn std::any::Any + Send>>>> =
        const { std::cell::RefCell::new(None) };
}

pub(in crate::host) struct ReleaseScope {
    outer: bool,
    _local: std::marker::PhantomData<*const ()>,
}

impl ReleaseScope {
    pub(in crate::host) fn enter() -> Self {
        let outer = FALLBACK
            .try_with(|slot| {
                let mut slot = slot.borrow_mut();
                if slot.is_some() {
                    return false;
                }
                *slot = Some(Vec::new());
                true
            })
            .unwrap_or(false);
        Self { outer, _local: std::marker::PhantomData }
    }
}

impl Drop for ReleaseScope {
    fn drop(&mut self) {
        if !self.outer {
            return;
        }
        let Ok(batches) = FALLBACK.try_with(std::cell::RefCell::take) else {
            return;
        };
        if STOPPED.load(Ordering::Acquire) {
            std::mem::forget(batches);
        } else {
            drop(batches);
        }
    }
}

pub(in crate::host) fn release_later<T: Send + 'static>(gone: Vec<T>, bytes: u64) {
    if gone.is_empty() {
        return;
    }
    if !on() {
        drop(gone);
        return;
    }
    release_batches(queue(), [(gone, bytes)]);
}

fn queue() -> Option<&'static ReleaseQueue> {
    static QUEUE: OnceLock<Option<ReleaseQueue>> = OnceLock::new();
    QUEUE
        .get_or_init(|| ReleaseQueue::start(PENDING_MOST, PENDING_BATCHES, &PENDING_BYTES, &STOPPED))
        .as_ref()
}

fn release_batches<T: Send + 'static>(queue: Option<&ReleaseQueue>, batches: impl IntoIterator<Item = (T, u64)>) {
    for (gone, bytes) in batches {
        let back = match queue {
            Some(queue) => match queue.offer(gone, bytes) {
                None => continue,
                Some(back) => back,
            },
            None => gone,
        };
        if STOPPED.load(Ordering::Acquire) {
            std::mem::forget(back);
            continue;
        }
        RELEASED_INLINE.fetch_add(1, Ordering::Relaxed);
        let mut back = Some(back);
        let _ = FALLBACK.try_with(|slot| {
            if let Some(batches) = slot.borrow_mut().as_mut()
                && let Some(back) = back.take()
            {
                batches.push(Box::new(back));
            }
        });
        drop(back);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, mpsc};

    fn leaked<T>(value: T) -> &'static T {
        Box::leak(Box::new(value))
    }

    fn held_queue(depth: usize, pending: u64, most: u64) -> (ReleaseQueue, mpsc::Receiver<Batch>, &'static AtomicU64) {
        let (batches, receiver) = mpsc::sync_channel(depth);
        let pending = leaked(AtomicU64::new(pending));
        (ReleaseQueue { batches, pending, most, stopped: leaked(AtomicBool::new(false)) }, receiver, pending)
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        for value in [None, Some("1"), Some(""), Some("on")] {
            assert!(asked(value));
        }
        for value in [Some("0"), Some(" off "), Some("FALSE"), Some("no")] {
            assert!(!asked(value));
        }
    }

    #[test]
    fn the_release_thread_lets_go_off_the_caller() {
        struct Probe(mpsc::Sender<(std::thread::ThreadId, Option<String>)>);
        impl Drop for Probe {
            fn drop(&mut self) {
                let thread = std::thread::current();
                let _ = self.0.send((thread.id(), thread.name().map(str::to_owned)));
            }
        }
        let (pending, stopped) = (leaked(AtomicU64::new(0)), leaked(AtomicBool::new(false)));
        let queue = ReleaseQueue::start(100, 4, pending, stopped).unwrap();
        let (tx, rx) = mpsc::channel();
        release_batches(Some(&queue), [(vec![Probe(tx.clone()), Probe(tx)], 2)]);
        for _ in 0..2 {
            let (id, name) = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            assert_ne!(id, std::thread::current().id());
            assert_eq!(name.as_deref(), Some("coroq-release"));
        }
    }

    #[test]
    fn the_backlog_is_bounded_in_bytes_and_batches_and_never_blocks_its_caller() {
        use std::thread::ThreadId;
        struct Slow(mpsc::Sender<()>, mpsc::Receiver<()>, mpsc::Sender<ThreadId>);
        impl Drop for Slow {
            fn drop(&mut self) {
                let _ = self.0.send(());
                let _ = self.1.recv();
                let _ = self.2.send(std::thread::current().id());
            }
        }
        struct Quick(mpsc::Sender<ThreadId>);
        impl Drop for Quick {
            fn drop(&mut self) {
                let _ = self.0.send(std::thread::current().id());
            }
        }
        let wait = std::time::Duration::from_secs(5);
        let here = std::thread::current().id();
        let (pending, stopped) = (leaked(AtomicU64::new(0)), leaked(AtomicBool::new(false)));
        let queue = ReleaseQueue::start(100, 1, pending, stopped).unwrap();
        let (started, starts) = mpsc::channel();
        let (gate, held) = mpsc::channel();
        let (tx, released) = mpsc::channel();
        assert!(queue.offer(vec![Slow(started, held, tx.clone())], 60).is_none());
        starts.recv_timeout(wait).unwrap();
        assert_eq!(pending.load(Ordering::Acquire), 60);
        let back = queue.offer(vec![Quick(tx.clone())], 60).expect("past the byte bound");
        assert_eq!(pending.load(Ordering::Acquire), 60);
        drop(back);
        assert_eq!(released.recv_timeout(wait).unwrap(), here);
        assert!(queue.offer(vec![Quick(tx.clone())], 40).is_none());
        assert_eq!(pending.load(Ordering::Acquire), 100);
        let back = queue.offer(vec![Quick(tx.clone())], 0).expect("past the batch bound");
        assert_eq!((back.len(), pending.load(Ordering::Acquire)), (1, 100));
        drop(back);
        assert_eq!(released.recv_timeout(wait).unwrap(), here);
        gate.send(()).unwrap();
        assert_ne!(released.recv_timeout(wait).unwrap(), here);
        assert_ne!(released.recv_timeout(wait).unwrap(), here);
        let deadline = std::time::Instant::now() + wait;
        while pending.load(Ordering::Acquire) != 0 {
            assert!(std::time::Instant::now() < deadline, "the backlog's count never came back");
            std::thread::yield_now();
        }
        assert!(queue.offer(vec![Quick(tx)], 100).is_none());
        assert_ne!(released.recv_timeout(wait).unwrap(), here);
    }

    #[test]
    fn one_oversized_batch_may_wait_only_on_an_empty_queue() {
        let (queue, receiver, pending) = held_queue(4, 0, PENDING_MOST);
        let large = 128 << 20;
        assert!(queue.offer(1, large).is_none());
        assert_eq!(queue.offer(2, large), Some(2));
        assert_eq!(queue.offer(3, 1), Some(3));
        assert_eq!(pending.load(Ordering::Acquire), large);
        assert_eq!(receiver.try_recv().unwrap().1, large);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn each_batch_that_fits_is_queued_even_after_a_refusal() {
        let (queue, receiver, pending) = held_queue(4, 0, PENDING_MOST);
        release_batches(Some(&queue), [(1, 48 << 20), (2, 32 << 20), (3, 16 << 20)]);
        assert_eq!(pending.load(Ordering::Acquire), PENDING_MOST);
        let queued: Vec<_> = receiver.try_iter().map(|(item, size)| (*item.downcast::<i32>().unwrap(), size)).collect();
        assert_eq!(queued, [(1, 48 << 20), (3, 16 << 20)]);
    }

    #[test]
    fn a_disconnected_queue_hands_the_batch_back_and_refunds_its_bytes() {
        let (queue, receiver, pending) = held_queue(1, 12, 100);
        drop(receiver);
        assert_eq!(queue.offer(vec![42], 32), Some(vec![42]));
        assert_eq!(pending.load(Ordering::Acquire), 12);
    }

    #[test]
    fn a_refused_batch_waits_for_the_outer_scope_and_may_enter_one_again() {
        struct Probe(Arc<Mutex<()>>, Arc<AtomicBool>);
        impl Drop for Probe {
            fn drop(&mut self) {
                assert!(self.0.try_lock().is_ok());
                let _nested = ReleaseScope::enter();
                self.1.store(true, Ordering::Release);
            }
        }
        let lock = Arc::new(Mutex::new(()));
        let done = Arc::new(AtomicBool::new(false));
        {
            let _outer = ReleaseScope::enter();
            let _held = lock.lock().unwrap();
            {
                let _inner = ReleaseScope::enter();
                let (queue, _receiver, _) = held_queue(1, 1, 1);
                release_batches(Some(&queue), [(Probe(lock.clone(), done.clone()), 1)]);
            }
            assert!(!done.load(Ordering::Acquire));
        }
        assert!(done.load(Ordering::Acquire));
    }

    #[test]
    fn a_stopped_queue_lets_nothing_go_and_holds_nobody_up() {
        let (pending, stopped) = (leaked(AtomicU64::new(0)), leaked(AtomicBool::new(false)));
        let queue = ReleaseQueue::start(100, 4, pending, stopped).unwrap();
        stopped.store(true, Ordering::Release);
        let object = Arc::new(());
        assert!(queue.offer(vec![object.clone()], 10).is_none());
        assert_eq!(Arc::strong_count(&object), 2);
        assert_eq!(pending.load(Ordering::Acquire), 0);
    }
}

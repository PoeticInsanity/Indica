// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Condvar, Mutex};

use super::{WIDE_CALLS, WideBatch, lend, workers};
use crate::diag::stall::{Doing, doing};

struct Helped {
    id: u64,
    out: Arc<(Mutex<usize>, Condvar)>,
}

impl Drop for Helped {
    fn drop(&mut self) {
        let not_begun = {
            let mut queue = workers().jobs.lock().unwrap_or_else(|e| e.into_inner());
            let ours = queue.iter().position(|batch| batch.id == self.id);
            ours.map_or(0, |at| queue.remove(at).jobs.len())
        };
        let mut out = self.out.0.lock().unwrap_or_else(|e| e.into_inner());
        *out -= not_begun;
        let _noted = (*out > 0).then(|| doing(Doing::WideWait, *out as u64));
        while *out > 0 {
            out = self.out.1.wait(out).unwrap_or_else(|e| e.into_inner());
        }
    }
}

pub(crate) fn wide_helped(helpers: usize, work: &(dyn Fn(bool) + Sync)) {
    if helpers == 0 {
        return work(false);
    }
    let panicked: Mutex<Option<Box<dyn Any + Send>>> = Mutex::new(None);
    let out = Arc::new((Mutex::new(helpers), Condvar::new()));
    let help = |_| {
        let (out, panicked) = (out.clone(), &panicked);
        let job = Box::new(move || {
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| work(true))) {
                panicked.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(panic);
            }
            let mut left = out.0.lock().unwrap_or_else(|e| e.into_inner());
            *left -= 1;
            if *left == 0 {
                out.1.notify_all();
            }
        });
        unsafe { lend(job) }
    };
    let jobs = (0..helpers).map(help).collect();
    let id = WIDE_CALLS.fetch_add(1, Relaxed);
    let helped = Helped { id, out: out.clone() };
    let workers = workers();
    workers.jobs.lock().unwrap_or_else(|e| e.into_inner()).push(WideBatch { id, help: true, jobs });
    (0..helpers).for_each(|_| workers.more.notify_one());
    work(false);
    drop(helped);
    if let Some(panic) = panicked.into_inner().unwrap_or_else(|e| e.into_inner()) {
        resume_unwind(panic);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    const THREADS: &str = "COROQ_WIDE_THREADS";

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let began = Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::yield_now();
        }
    }

    #[test]
    fn helpers_that_are_busy_elsewhere_are_not_waited_for_and_never_come_late() {
        if !is_the_child() {
            let name = "helpers_that_are_busy_elsewhere_are_not_waited_for_and_never_come_late";
            return in_a_process_with(module_path!(), name, false, &[(THREADS, "2")]);
        }
        let (busy, free) = (AtomicUsize::new(0), AtomicBool::new(false));
        let elsewhere = |_| {
            busy.fetch_add(1, SeqCst);
            until("told to go", || free.load(SeqCst));
        };
        let runs = AtomicUsize::new(0);
        std::thread::scope(|threads| {
            threads.spawn(|| wide_helped(2, &elsewhere));
            until("both helpers taken", || busy.load(SeqCst) == 3);
            wide_helped(2, &|_| {
                runs.fetch_add(1, SeqCst);
            });
            assert_eq!(runs.load(SeqCst), 1, "the caller alone does the work");
            free.store(true, SeqCst);
        });
        wide_helped(2, &|_| std::thread::sleep(Duration::from_millis(20)));
        assert_eq!(runs.load(SeqCst), 1, "a helper came after the end");
    }

    #[test]
    fn what_the_helpers_took_is_done_when_the_caller_goes_on() {
        if !is_the_child() {
            let name = "what_the_helpers_took_is_done_when_the_caller_goes_on";
            return in_a_process_with(module_path!(), name, false, &[(THREADS, "3")]);
        }
        const PIECES: usize = 2_000;
        let mut helped = 0;
        for turn in 0..50 {
            let done: Vec<AtomicUsize> = (0..PIECES).map(|_| AtomicUsize::new(0)).collect();
            let (next, by_others) = (AtomicUsize::new(0), AtomicUsize::new(0));
            wide_helped(turn % 4, &|helps| {
                while let Some(piece) = done.get(next.fetch_add(1, SeqCst)) {
                    (0..200).for_each(|_| std::hint::spin_loop());
                    piece.fetch_add(1, SeqCst);
                    by_others.fetch_add(usize::from(helps), SeqCst);
                }
            });
            assert!(done.iter().all(|piece| piece.load(SeqCst) == 1), "turn {turn}");
            helped += by_others.load(SeqCst);
        }
        assert!(helped > 0, "no helper ever came");
    }

    #[test]
    fn a_helper_that_panics_makes_the_caller_panic_once_all_are_back() {
        if !is_the_child() {
            let name = "a_helper_that_panics_makes_the_caller_panic_once_all_are_back";
            return in_a_process_with(module_path!(), name, false, &[(THREADS, "2")]);
        }
        let (begun, over) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let told = catch_unwind(AssertUnwindSafe(|| {
            wide_helped(2, &|helps| {
                begun.fetch_add(1, SeqCst);
                until("all three at work", || begun.load(SeqCst) == 3);
                if helps {
                    std::thread::sleep(Duration::from_millis(20));
                    over.fetch_add(1, SeqCst);
                    panic!("a helper's own");
                }
            })
        }));
        let told = told.expect_err("the panic of a helper is lost");
        assert_eq!(told.downcast_ref::<&str>(), Some(&"a helper's own"));
        assert_eq!(over.load(SeqCst), 2);
    }
}

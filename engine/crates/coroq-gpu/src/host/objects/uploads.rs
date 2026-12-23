// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::any::Any;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};

use super::super::now_ms;
use super::super::retirement::RetirementQueue;
use super::super::submit::{FINISHED, STARTED};
use super::waits;

struct Read(#[allow(dead_code)] Box<dyn Any + Send>, u64);

static READ: Mutex<RetirementQueue<Read>> = Mutex::new(RetirementQueue::new());

fn first() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = super::apart_asked(std::env::var("COROQ_UPLOADS_BACK_FIRST").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "upload memory: what only the layer's own copies read goes back {} (COROQ_UPLOADS_BACK_FIRST=0: with \
             everything else let go)",
            if on {
                "as soon as their submission has ended, ahead of the objects that are slow to let go and without waiting \
                 for the lists the title still records"
            } else {
                "with everything else let go"
            }
        );
        on
    })
}

pub(crate) fn retire_read<T: Send + 'static>(object: T) {
    if !first() || super::super::fence_state::lost() {
        super::retire(object);
        return;
    }
    let started = STARTED.load(Ordering::Acquire);
    if super::may_go(started, FINISHED.load(Ordering::Acquire)) {
        drop(object);
        return;
    }
    READ.lock().unwrap_or_else(|e| e.into_inner()).push(started, Read(Box::new(object), now_ms()));
}

pub(super) fn back(finished: u64) {
    back_from(&READ, finished);
}

fn back_from(waiting: &Mutex<RetirementQueue<Read>>, finished: u64) {
    let mut done = Vec::new();
    {
        let mut waiting = waiting.lock().unwrap_or_else(|e| e.into_inner());
        if waiting.is_empty() {
            return;
        }
        waiting.select_ready(finished, &mut done);
    }
    if done.is_empty() {
        return;
    }
    let since: Vec<u64> = done.iter().map(|(_, object)| object.1).collect();
    drop(done);
    waits::note(waits::At::Uploads, now_ms(), since.into_iter());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct Piece(char, Arc<Mutex<String>>, Arc<Mutex<RetirementQueue<Read>>>);

    impl Drop for Piece {
        fn drop(&mut self) {
            assert!(self.2.try_lock().is_ok(), "given back under the lock of the queue");
            self.1.lock().unwrap().push(self.0);
        }
    }

    #[test]
    fn upload_memory_goes_back_as_soon_as_its_submission_ends() {
        let (went, waiting) = (Arc::new(Mutex::new(String::new())), Arc::new(Mutex::new(RetirementQueue::new())));
        for (at, name) in [(12, 'c'), (10, 'a'), (11, 'b'), (10, 'z')] {
            let piece = Piece(name, went.clone(), waiting.clone());
            waiting.lock().unwrap().push(at, Read(Box::new(piece), now_ms()));
        }
        let back = |finished| {
            back_from(&waiting, finished);
            went.lock().unwrap().clone()
        };
        assert_eq!([back(9), back(10), back(11)], ["", "az", "azb"]);
        assert_eq!(waiting.lock().unwrap().len(), 1);
        assert_eq!([back(u64::MAX), back(u64::MAX)], ["azbc", "azbc"]);
    }
}

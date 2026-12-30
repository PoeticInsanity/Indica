// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::host::{By, HostHeap, RemakeBatch};
use super::written_ahead::{self, Tally};
use super::{heaps_kept, mirror_in, shader_slot};
use crate::diag::turns::Turns;

const SLOTS_A_HELPER: usize = 256;
const MOST_HELPERS: usize = 3;
const SLOTS_A_PART: usize = 64;
const TOGETHER: usize = 16;

static TURNS: Turns = Turns::of("COROQ_SLOTS_SHARED");
static BY_HELPERS: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(crate) static HELPED_FOR_TEST: AtomicU64 = AtomicU64::new(0);

fn slots_a_helper(value: Option<&str>) -> Option<usize> {
    match value.map(str::trim) {
        None | Some("" | "0" | "off" | "false") => None,
        Some(slots) => Some(slots.parse().ok().filter(|&slots| slots > 1).unwrap_or(SLOTS_A_HELPER)),
    }
}

fn shared() -> Option<usize> {
    static EACH: OnceLock<Option<usize>> = OnceLock::new();
    *EACH.get_or_init(|| {
        let each = slots_a_helper(std::env::var("COROQ_SLOTS_SHARED").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on = each.is_some(),
            slots_a_helper = each.unwrap_or(0),
            "texture events: the texture slots the title wrote are made by the submitting thread {} (COROQ_SLOTS_SHARED: off by \
             default, 1 on, or the number of slots that calls one more thread)",
            if each.is_some() {
                "and by threads that help it when there are many, several slots at each look in the registry"
            } else {
                "alone, one after the other"
            }
        );
        each
    })
}

pub(crate) fn mirror_batch(handles: &[u64]) {
    let each = shared().filter(|_| TURNS.on());
    let began = Instant::now();
    match each {
        Some(each) => by_several(handles, (handles.len() / each).min(MOST_HELPERS)),
        None => one_after_the_other(handles),
    }
    let took = began.elapsed();
    written_ahead::sent(handles.len(), took);
    sent(each.is_some(), handles.len(), took);
}

fn one_after_the_other(handles: &[u64]) {
    let mut batch = RemakeBatch::new(handles.len());
    for &handle in handles {
        mirror_in(handle, By::Drain, Some(&mut batch));
    }
}

fn by_several(handles: &[u64], helpers: usize) {
    let (next, others) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    crate::memory::shadow::wide_helped(helpers, &|helps| {
        let (mut batch, mut left, mut made) = (RemakeBatch::new(handles.len()), Vec::new(), 0);
        while let Some(rest) = handles.get(next.fetch_add(SLOTS_A_PART, Relaxed)..).filter(|rest| !rest.is_empty()) {
            let part = &rest[..rest.len().min(SLOTS_A_PART)];
            part.chunks(TOGETHER).for_each(|some| together(some, &mut batch, &mut left));
            made += part.len();
        }
        if helps {
            BY_HELPERS.fetch_add(made as u64, Relaxed);
            #[cfg(test)]
            HELPED_FOR_TEST.fetch_add(made as u64, Relaxed);
        }
        others.lock().unwrap_or_else(|e| e.into_inner()).append(&mut left);
    });
    let others = others.into_inner().unwrap_or_else(|e| e.into_inner());
    if !others.is_empty() {
        one_after_the_other(&others);
    }
}

fn together(handles: &[u64], batch: &mut RemakeBatch, others: &mut Vec<u64>) {
    let _kept = heaps_kept();
    let mut slots = Vec::with_capacity(TOGETHER);
    for &handle in handles {
        let Some((heap, index)) = shader_slot(handle) else { continue };
        match heap.host.get() {
            Some(host) => slots.push((host, index, handle)),
            None => others.push(handle),
        }
    }
    HostHeap::mirror_together(&slots, batch, others);
}

fn sent(by_several: bool, slots: usize, took: Duration) {
    if shared().is_none() {
        return;
    }
    static PASSES: [[Tally; 2]; 2] = [const { [const { Tally::new() }; 2] }; 2];
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    PASSES[usize::from(by_several)][usize::from(slots >= SLOTS_A_HELPER)].add(slots, took);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        *said = Some(Instant::now());
    }
    let [[few, many], [few_shared, many_shared]] = PASSES.each_ref().map(|passes| passes.each_ref().map(Tally::said));
    tracing::info!(
        target: "coroq_gpu::host",
        "texture events: the submissions' passes over the texture slots the title wrote, since the last line: shared, of \
         {SLOTS_A_HELPER} slots or more {many_shared}; of fewer {few_shared}; not shared, of {SLOTS_A_HELPER} or more \
         {many}; of fewer {few}; {} slots made by the threads that help (COROQ_SLOTS_SHARED)",
        BY_HELPERS.swap(0, Relaxed)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_shared_only_when_it_is_asked() {
        let read = [Some("0"), Some(" off "), None, Some(""), Some("1"), Some("on"), Some("64")].map(slots_a_helper);
        let usual = Some(SLOTS_A_HELPER);
        assert_eq!(read, [None, None, None, None, usual, usual, Some(64)]);
    }
}

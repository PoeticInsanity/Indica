// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::thread::Thread;
use std::time::{Duration, Instant};

use super::{host, shader_slot};
use crate::diag::turns::Turns;
use crate::textures::events::{written_left, written_part};

const WORTH_A_WAKE: usize = 8;
const SLOTS_A_PART: usize = 32;
const MANY: usize = 128;

static TURNS: Turns = Turns::of("COROQ_WRITTEN_SLOTS_AHEAD");
static AWAKE: AtomicBool = AtomicBool::new(false);

fn switch_on(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1" | "on" | "true"))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_WRITTEN_SLOTS_AHEAD").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "texture events: the texture slots the title writes are made {} (COROQ_WRITTEN_SLOTS_AHEAD: off by default, 1 on)",
            if on {
                "by a thread of their own while the title writes more of them; the next submission makes what is left"
            } else {
                "by the submitting thread, in the next submission"
            }
        );
        on
    })
}

#[cfg(test)]
pub(crate) static WORTH_FOR_TEST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(WORTH_A_WAKE);
#[cfg(test)]
pub(crate) static SEEN_FOR_TEST: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(crate) fn rests_for_test() -> bool {
    !AWAKE.load(SeqCst) && written_left() < worth_a_wake()
}

fn worth_a_wake() -> usize {
    #[cfg(test)]
    return WORTH_FOR_TEST.load(Relaxed);
    #[cfg(not(test))]
    WORTH_A_WAKE
}

fn now() -> bool {
    worth_a_wake() != usize::MAX && on() && TURNS.on()
}

pub(crate) fn written(left: usize) {
    if left < worth_a_wake() || AWAKE.load(SeqCst) || !now() || AWAKE.swap(true, SeqCst) {
        return;
    }
    if let Some(thread) = thread() {
        thread.unpark();
    }
}

fn thread() -> Option<&'static Thread> {
    static THREAD: OnceLock<Option<Thread>> = OnceLock::new();
    THREAD
        .get_or_init(|| match std::thread::Builder::new().name("coroq-written".to_owned()).spawn(run) {
            Ok(started) => Some(started.thread().clone()),
            Err(error) => {
                tracing::warn!(
                    target: "coroq_gpu::host",
                    %error,
                    "texture events: no thread of their own for the slots the title writes; the submissions make them all \
                     (COROQ_WRITTEN_SLOTS_AHEAD)"
                );
                None
            }
        })
        .as_ref()
}

fn run() {
    crate::host::unbound_frame_thread();
    loop {
        while now() && one_part() {}
        AWAKE.store(false, SeqCst);
        if !now() || written_left() < worth_a_wake() {
            std::thread::park();
        }
    }
}

fn one_part() -> bool {
    let submissions = crate::host::started();
    let part = written_part(SLOTS_A_PART);
    if part.is_empty() {
        return false;
    }
    let began = Instant::now();
    let seen = made(&part, || crate::host::started() != submissions);
    AHEAD.add(seen, began.elapsed());
    #[cfg(test)]
    SEEN_FOR_TEST.fetch_add(seen as u64, Relaxed);
    true
}

fn made(slots: &[u64], over: impl Fn() -> bool) -> usize {
    let mut batch = host::RemakeBatch::new(slots.len());
    for (seen, &slot) in slots.iter().enumerate() {
        if over() {
            return seen;
        }
        if let Some((heap, index)) = shader_slot(slot)
            && let Some(host) = heap.host.get()
        {
            host.mirror_in(index, slot, host::By::Ahead, Some(&mut batch));
        }
    }
    slots.len()
}

static LEFT: AtomicU64 = AtomicU64::new(0);

pub(super) fn left_to_the_submission() {
    LEFT.fetch_add(1, Relaxed);
}

pub(super) struct Tally([AtomicU64; 4]);

static AHEAD: Tally = Tally::new();
static WITH: [Tally; 2] = [const { Tally::new() }; 2];
static WITHOUT: [Tally; 2] = [const { Tally::new() }; 2];

impl Tally {
    pub(super) const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; 4])
    }

    pub(super) fn add(&self, slots: usize, took: Duration) {
        let took = took.as_nanos() as u64;
        self.0[0].fetch_add(1, Relaxed);
        self.0[1].fetch_add(slots as u64, Relaxed);
        self.0[2].fetch_add(took, Relaxed);
        self.0[3].fetch_max(took, Relaxed);
    }

    pub(super) fn said(&self) -> String {
        let [passes, slots, ns, longest] = self.0.each_ref().map(|n| n.swap(0, Relaxed));
        let each = ns as f64 / 1e3 / slots.max(1) as f64;
        format!(
            "{passes} passes, {slots} slots in {:.1} ms, {each:.2} us each, the longest {:.2} ms",
            ns as f64 / 1e6,
            longest as f64 / 1e6
        )
    }
}

pub(crate) fn sent(slots: usize, took: Duration) {
    if !on() {
        return;
    }
    (if TURNS.on() { &WITH } else { &WITHOUT })[usize::from(slots >= MANY)].add(slots, took);
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        *said = Some(Instant::now());
    }
    let ([few, many], [few_without, many_without]) =
        (WITH.each_ref().map(Tally::said), WITHOUT.each_ref().map(Tally::said));
    tracing::info!(
        target: "coroq_gpu::host",
        "texture events: the submissions' passes over the texture slots the title wrote, since the last line: made ahead, of \
         {MANY} slots or more {many}; of fewer {few}; not made ahead, of {MANY} or more {many_without}; of fewer \
         {few_without}; the thread that makes them ahead {}, {} of them left to the submission \
         (COROQ_WRITTEN_SLOTS_AHEAD)",
        AHEAD.said(),
        LEFT.swap(0, Relaxed)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_yes_puts_it_on() {
        let read = [None, Some("0"), Some(""), Some("1"), Some(" on ")].map(switch_on);
        assert_eq!(read, [false, false, false, true, true]);
    }
}

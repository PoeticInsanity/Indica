// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod first;

use std::collections::VecDeque;
use std::os::windows::io::IntoRawHandle;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use super::counts::{N, add};
use super::{ASKED, Notes, ends};
use crate::diag::frame_chain;
use crate::diag::turns::Turns;
use crate::platform::processors;

pub(super) use first::{goes_first, here};

const SPINS: u32 = 1000;
const MOST: usize = 16;

enum Work {
    List(Arc<Notes>),
    Ends,
}

struct Ready {
    lists: VecDeque<Arc<Notes>>,
    ends: bool,
    asleep: usize,
}

static READY: Mutex<Ready> = Mutex::new(Ready { lists: VecDeque::new(), ends: false, asleep: 0 });
static WAKE: Condvar = Condvar::new();
static LEFT: AtomicUsize = AtomicUsize::new(0);

fn number(name: &str) -> Option<usize> {
    std::env::var(name).ok()?.trim().parse().ok()
}

fn by_processors(usable: usize, many: bool) -> usize {
    let most = match (many, usable) {
        (true, _) => 6,
        (false, 16..) => 5,
        (false, _) => 2,
    };
    (usable / 3).clamp(1, most)
}

pub(super) fn count_for(many: bool) -> usize {
    number("COROQ_LIST_TRANSLATORS").map_or_else(|| by_processors(processors::usable(), many), |n| n.clamp(1, MOST))
}

pub(super) fn each() -> u32 {
    static EACH: OnceLock<u32> = OnceLock::new();
    *EACH.get_or_init(|| number("COROQ_LIST_NOTES_EACH").map_or(16, |n| n.clamp(1, 1 << 20) as u32))
}

pub(super) fn few() -> u32 {
    static FEW: OnceLock<u32> = OnceLock::new();
    *FEW.get_or_init(|| number("COROQ_LIST_NOTES_FEW").map_or(4, |n| n.min(1 << 20) as u32))
}

fn ready() -> MutexGuard<'static, Ready> {
    READY.lock().unwrap_or_else(|e| e.into_inner())
}

impl Ready {
    fn next(&mut self) -> Option<Work> {
        let next = match self.lists.pop_front() {
            Some(list) => Some(Work::List(list)),
            None => std::mem::take(&mut self.ends).then_some(Work::Ends),
        };
        self.counted();
        next
    }

    fn counted(&self) {
        LEFT.store(self.lists.len() + usize::from(self.ends), Relaxed);
    }
}

fn add_work(add: impl FnOnce(&mut Ready)) {
    let mut ready = ready();
    add(&mut ready);
    ready.counted();
    let wake = ready.asleep > 0;
    drop(ready);
    if wake {
        WAKE.notify_one();
    }
}

pub(super) fn there_are() -> bool {
    static STARTED: OnceLock<usize> = OnceLock::new();
    *STARTED.get_or_init(start) != 0
}

pub(super) fn ask(notes: Arc<Notes>) {
    frame_chain::wakes(notes.asked_key());
    add_work(|ready| ready.lists.push_back(notes));
}

pub(super) fn look_at_the_ends() {
    add_work(|ready| ready.ends = true);
}

fn start() -> usize {
    let started = |&index: &usize| match std::thread::Builder::new().name(format!("coroq-lists-{index}")).spawn(move || translate(index)) {
        Ok(thread) => {
            first::known(index, thread.into_raw_handle() as usize);
            true
        }
        Err(error) => {
            tracing::warn!(%error, index, "command lists: a thread that carries out the title's calls could not be started; without one, none is noted");
            false
        }
    };
    first::on();
    (0..count_for(super::asked().many())).filter(started).count()
}

fn apart_of(asked: &str, other: usize) -> usize {
    match asked.trim() {
        "" | "other" => other,
        mask => mask.strip_prefix("0x").and_then(|digits| usize::from_str_radix(digits, 16).ok()).unwrap_or(0),
    }
}

fn asked_place() -> (String, usize) {
    let asked = std::env::var("COROQ_LIST_TRANSLATORS_ON").unwrap_or_default();
    let apart = apart_of(&asked, processors::offload() as usize);
    (asked, apart)
}

pub(super) fn place() -> u64 {
    asked_place().1 as u64
}

fn apart() -> usize {
    static TURNS: Turns = Turns::of("COROQ_LIST_TRANSLATORS_ON");
    static APART: OnceLock<usize> = OnceLock::new();
    let apart = *APART.get_or_init(|| {
        let (asked, apart) = asked_place();
        tracing::info!(
            %asked,
            processors = format_args!("{apart:#x}"),
            "command lists: the threads that carry out the title's calls run {} (COROQ_LIST_TRANSLATORS_ON: other, the \
             processors of the other L3 domain where there are two, the default; frame, where the other frame threads do; \
             0x..., these processors)",
            if apart == 0 { "where the other frame threads do" } else { "on processors of their own" }
        );
        apart
    });
    if apart != 0 && TURNS.on() { apart } else { 0 }
}

fn move_to(mask: usize) -> usize {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};
    unsafe { SetThreadAffinityMask(GetCurrentThread(), mask) }
}

extern "system" fn translate(index: usize) {
    crate::host::frame_thread();
    first::begin(index);
    let mut left = 0;
    loop {
        let idle = frame_chain::mark();
        let notes = match asked() {
            Work::List(notes) => notes,
            Work::Ends => {
                if ends::look() {
                    look_at_the_ends();
                }
                continue;
            }
        };
        frame_chain::waited(idle, notes.asked_key());
        if notes.take(ASKED) {
            let apart = apart();
            if (apart != 0) != (left != 0) {
                if left == 0 {
                    left = move_to(apart);
                } else {
                    move_to(std::mem::take(&mut left));
                }
            }
            first::as_before();
            let from = Instant::now();
            notes.carry_out();
            add(N::CarriedNs, from.elapsed().as_nanos() as u64);
            first::as_before();
        }
    }
}

fn asked() -> Work {
    for _ in 0..SPINS {
        if LEFT.load(Relaxed) != 0
            && let Some(work) = ready().next()
        {
            return work;
        }
        std::hint::spin_loop();
    }
    let mut ready = ready();
    loop {
        if let Some(work) = ready.next() {
            return work;
        }
        ready.asleep += 1;
        ready = WAKE.wait(ready).unwrap_or_else(|e| e.into_inner());
        ready.asleep -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{apart_of, by_processors};

    #[test]
    fn there_are_two_threads_and_five_from_sixteen_processors() {
        assert_eq!([2, 4, 8, 12, 16, 24, 32].map(|usable| by_processors(usable, false)), [1, 1, 2, 2, 5, 5, 5]);
        assert_eq!([2, 4, 8, 12, 16, 24, 32].map(|usable| by_processors(usable, true)), [1, 1, 2, 4, 5, 6, 6]);
    }

    #[test]
    fn the_processors_of_the_threads_are_read_from_the_switch() {
        assert_eq!(["frame", "0", "0xzz"].map(|asked| apart_of(asked, 0xFF00)), [0; 3]);
        assert_eq!(["", "other"].map(|asked| apart_of(asked, 0xFF00)), [0xFF00; 2]);
        assert_eq!([apart_of("other", 0), apart_of(" 0xf0 ", 0xFF00)], [0, 0xF0]);
    }
}

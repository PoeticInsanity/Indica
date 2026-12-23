// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_long;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{MI_OPTION_PURGE_DELAY, PURGE_DELAY_MS, TUNED, mi_collect, on, purged};

unsafe extern "C" {
    fn mi_option_set(option: i32, value: c_long);
    fn mi_thread_init();
}

const LEFT_TO_THE_OTHERS_MS: c_long = 60_000;
const EVERY_MS: u64 = 1_000;

static GIVEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn given_back() -> [u64; 2] {
    GIVEN.each_ref().map(|n| n.load(Relaxed))
}

fn wanted(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(crate) fn start() {
    let apart = wanted(std::env::var("COROQ_HEAP_PURGE_APART").ok().as_deref());
    if !on() {
        return;
    }
    tracing::info!(
        on = apart,
        "engine heap: the memory it no longer uses goes back to Windows {} (COROQ_HEAP_PURGE_APART=0: on whichever \
         thread frees or asks for memory at that time, as before)",
        if apart { "on a thread of its own" } else { "on whichever thread frees or asks for memory at that time" }
    );
    if !apart {
        return;
    }
    let every = Duration::from_millis(if TUNED.load(Relaxed) { PURGE_DELAY_MS as u64 } else { EVERY_MS });
    let started = std::thread::Builder::new().name("coroq-heap".to_owned()).spawn(move || {
        take_over();
        loop {
            give_back();
            std::thread::sleep(every);
        }
    });
    if let Err(error) = started {
        tracing::warn!(%error, "engine heap: no thread of its own to give memory back; any thread does it");
    }
}

fn take_over() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        mi_thread_init();
        mi_option_set(MI_OPTION_PURGE_DELAY, LEFT_TO_THE_OTHERS_MS);
    }
}

fn give_back() {
    let (before, began) = (purged(), Instant::now());
    unsafe { mi_collect(true) };
    let us = began.elapsed().as_micros() as u64;
    let bytes = purged().saturating_sub(before);
    if bytes > 0 {
        GIVEN[0].fetch_add(bytes, Relaxed);
        GIVEN[1].fetch_max(us, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use libmimalloc_sys::{mi_free, mi_malloc};

    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    const BLOCK: usize = 8 << 20;
    const BLOCKS: usize = 32;
    const MOST_OF_IT: u64 = 200 << 20;

    fn use_and_free() {
        let blocks: Vec<_> = (0..BLOCKS)
            .map(|_| {
                let at = unsafe { mi_malloc(BLOCK) };
                assert!(!at.is_null());
                unsafe { at.cast::<u8>().write_bytes(1, BLOCK) };
                at
            })
            .collect();
        blocks.into_iter().for_each(|at| unsafe { mi_free(at) });
    }

    fn given_while_at_work() -> u64 {
        let before = purged();
        std::thread::sleep(Duration::from_millis(EVERY_MS + 200));
        for _ in 0..64 {
            unsafe { mi_free(mi_malloc(1 << 20)) };
        }
        purged() - before
    }

    #[test]
    fn a_thread_at_work_gives_no_memory_back_once_another_one_does() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "a_thread_at_work_gives_no_memory_back_once_another_one_does", false);
        }
        let apart = || {
            std::thread::spawn(|| {
                take_over();
                give_back();
            })
            .join()
            .unwrap();
            given_back()
        };
        use_and_free();
        assert!(given_while_at_work() >= MOST_OF_IT, "the library alone gives it back on the thread at work");
        let [before, _] = apart();
        use_and_free();
        assert_eq!(given_while_at_work(), 0);
        assert_eq!(given_back()[0], before);
        let [bytes, longest_us] = apart();
        assert!(bytes - before >= MOST_OF_IT && longest_us > 0, "{bytes} bytes in {longest_us} us, {before} before");
    }

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert_eq!([None, Some(""), Some("1"), Some(" 0 ")].map(wanted), [true, true, true, false]);
    }
}

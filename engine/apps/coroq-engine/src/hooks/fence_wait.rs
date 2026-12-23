// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod task_graph;

pub(crate) use task_graph::title_code_patched;

use coroq_hle::device::fence::title_wait;
use coroq_hle::diag::frame_chain;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy)]
#[repr(C)]
struct Comparison {
    context: usize,
    compare: usize,
}

impl Comparison {
    fn is_default(&self, expected: usize) -> bool {
        expected != 0 && self.context == 0 && self.compare == expected
    }
}

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static COMPARE: AtomicUsize = AtomicUsize::new(0);

type GuestWait = unsafe extern "system" fn(*const c_void, u64, *const Comparison, u8) -> usize;

unsafe extern "system" fn wait(
    fence: *const c_void,
    target: u64,
    desc: *const Comparison,
    mode: u8,
) -> usize {
    let original: GuestWait = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    unsafe {
        dispatch(
            fence,
            target,
            desc,
            mode,
            COMPARE.load(Ordering::Acquire),
            original,
        )
    }
}

unsafe fn dispatch(
    fence: *const c_void,
    target: u64,
    desc: *const Comparison,
    mode: u8,
    expected: usize,
    original: GuestWait,
) -> usize {
    let poll = || unsafe { original(fence, target, desc, mode) };
    if title_wait::enabled()
        && !desc.is_null()
        && unsafe { desc.read_unaligned() }.is_default(expected)
    {
        unsafe { title_wait::wait_then_poll(fence, target, poll) }
    } else {
        followed(fence, poll)
    }
}

fn followed<R>(fence: *const c_void, poll: impl FnOnce() -> R) -> R {
    let from = frame_chain::mark();
    let answer = poll();
    frame_chain::waited(from, fence as u64);
    answer
}

pub(crate) fn install(hash: &str, base: usize) {
    task_graph::install(hash, base);
    if !title_wait::enabled() && !frame_chain::on() {
        return;
    }
    let Some((entry, compare)) =
        coroq_game::hooks::find_build_hooks(hash).and_then(|h| h.fence_wait)
    else {
        return;
    };
    COMPARE.store(base + compare, Ordering::Release);
    if let Err(e) = unsafe {
        coroq_loader::detour(
            base + entry.rva,
            entry.entry,
            entry.rip_relative,
            wait as *const () as usize,
            &ORIGINAL,
        )
    } {
        tracing::warn!("fence: guest wait hook not installed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        static ASKED: Cell<(usize, u64, usize, u8, u32)> = const { Cell::new((0, 0, 0, 0, 0)) };
    }

    unsafe extern "system" fn title(
        fence: *const c_void,
        target: u64,
        desc: *const Comparison,
        mode: u8,
    ) -> usize {
        let times = ASKED.get().4;
        ASKED.set((fence as usize, target, desc as usize, mode, times + 1));
        41
    }

    #[test]
    fn a_followed_wait_is_the_titles_own_once_with_its_own_words() {
        let fence = 0u64;
        let desc = Comparison {
            context: 0,
            compare: 9,
        };
        let (at, words) = (&raw const fence, &raw const desc);
        assert_eq!(unsafe { dispatch(at.cast(), 7, words, 1, 9, title) }, 41);
        assert_eq!(ASKED.get(), (at as usize, 7, words as usize, 1, 1));
        assert_eq!(
            unsafe { dispatch(at.cast(), 8, std::ptr::null(), 0, 9, title) },
            41
        );
        assert_eq!(ASKED.get(), (at as usize, 8, 0, 0, 2));
    }
}

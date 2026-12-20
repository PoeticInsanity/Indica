// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

static IMAGE: AtomicUsize = AtomicUsize::new(0);

const POOL_BREAK: (usize, [u8; 5]) = (0x31f50, [0xcc, 0x48, 0x89, 0xe9, 0xe8]);
const POOL_STATE_READ: (usize, [u8; 11]) = (0x31ee0, [0x48, 0x8d, 0x05, 0x59, 0xc4, 0x77, 0x07, 0x4e, 0x8b, 0x34, 0xe0]);
const POOL_GOES_ON: usize = 0x31ef4;
const POOL_STATES: usize = 0x77a_e340;
const POOL_WAIT: Duration = Duration::from_secs(10);

pub(crate) fn register(base: usize, hash: &blake3::Hash) {
    let image = crate::report::assertions::selected(base, hash, None);
    IMAGE.store(image, Ordering::Release);
}

pub(crate) fn forget(base: usize) {
    let _ = IMAGE.compare_exchange(base, 0, Ordering::AcqRel, Ordering::Acquire);
}

#[derive(Debug, PartialEq, Eq)]
enum PoolBreak {
    Other,
    NeverSetUp,
    GoesOn { state: u64, at: u64 },
}

pub(super) fn resume(address: usize, r12: u64, r14: &mut u64, rip: &mut u64) -> bool {
    let base = IMAGE.load(Ordering::Acquire);
    let started = Instant::now();
    match pool_goes_on(base, address, r12, *r14, read_memory, POOL_WAIT) {
        PoolBreak::Other => false,
        PoolBreak::NeverSetUp => {
            tracing::warn!(pool = r12, "the title asked a frame pool that was never set up, and it still is not: its stop stands");
            false
        }
        PoolBreak::GoesOn { state, at } => {
            static TOLD: AtomicU32 = AtomicU32::new(0);
            if TOLD.fetch_add(1, Ordering::Relaxed) < 8 {
                tracing::warn!(
                    pool = r12,
                    waited_ms = started.elapsed().as_millis() as u64,
                    "the title asked a frame pool before its set-up had written it: waited for the set-up, and the allocation goes on"
                );
            }
            (*r14, *rip) = (state, at);
            true
        }
    }
}

fn read_memory(at: u64, buf: &mut [u8]) -> bool {
    let mut copied = 0;
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), at as usize as *const _, buf.as_mut_ptr().cast(), buf.len(), &mut copied)
    };
    ok != 0 && copied == buf.len()
}

fn pool_goes_on(base: usize, at: usize, r12: u64, r14: u64, read: impl Fn(u64, &mut [u8]) -> bool, most: Duration) -> PoolBreak {
    if r14 != 0 || r12 >= 6 || base == 0 || at.checked_sub(base) != Some(POOL_BREAK.0) {
        return PoolBreak::Other;
    }
    let (mut here, mut code) = ([0u8; 5], [0u8; 11]);
    if !read(at as u64, &mut here)
        || here != POOL_BREAK.1
        || !read((base + POOL_STATE_READ.0) as u64, &mut code)
        || code != POOL_STATE_READ.1
    {
        return PoolBreak::Other;
    }
    let word = (base + POOL_STATES + r12 as usize * 8) as u64;
    let state = || {
        let mut bytes = [0u8; 8];
        read(word, &mut bytes).then(|| u64::from_le_bytes(bytes))
    };
    match pool_written(state, most) {
        Some(state) => PoolBreak::GoesOn { state, at: (base + POOL_GOES_ON) as u64 },
        None => PoolBreak::NeverSetUp,
    }
}

fn pool_written(state: impl Fn() -> Option<u64>, most: Duration) -> Option<u64> {
    let started = Instant::now();
    loop {
        match state()? {
            0 if started.elapsed() < most => std::thread::sleep(Duration::from_millis(1)),
            0 => return None,
            now => return Some(now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pool_asked_before_its_set_up_waits_for_the_word_and_no_longer_than_told() {
        use std::sync::atomic::AtomicU64;
        assert_eq!(pool_written(|| Some(0x4000_0000_0000_0000), Duration::ZERO), Some(0x4000_0000_0000_0000));
        let word = std::sync::Arc::new(AtomicU64::new(0));
        let writer = {
            let word = word.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                word.store(0x0010_0000_0000_0000, Ordering::Release);
            })
        };
        assert_eq!(pool_written(|| Some(word.load(Ordering::Acquire)), Duration::from_secs(5)), Some(0x0010_0000_0000_0000));
        writer.join().unwrap();
        let started = Instant::now();
        assert_eq!(pool_written(|| Some(0), Duration::from_millis(30)), None);
        assert!(started.elapsed() >= Duration::from_millis(30));
        assert_eq!(pool_written(|| None, Duration::from_secs(5)), None);
    }

    fn pool_image(base: usize, word: u64) -> impl Fn(u64, &mut [u8]) -> bool {
        move |at, buf: &mut [u8]| {
            let at = at as usize;
            let from: &[u8] = if at == base + POOL_BREAK.0 {
                &POOL_BREAK.1
            } else if at == base + POOL_STATE_READ.0 {
                &POOL_STATE_READ.1
            } else if at == base + POOL_STATES + 8 {
                &word.to_le_bytes()
            } else {
                return false;
            };
            buf.copy_from_slice(&from[..buf.len()]);
            true
        }
    }

    #[test]
    fn the_pool_break_goes_on_only_for_a_pool_never_set_up_in_that_image() {
        let base = 0x7ff8_0000_0000usize;
        let at = base + POOL_BREAK.0;
        let size = 0x0040_0000_0000_0000u64;
        let short = Duration::from_millis(5);
        assert_eq!(pool_goes_on(base, at, 1, 0, pool_image(base, size), short), PoolBreak::GoesOn {
            state: size,
            at: (base + POOL_GOES_ON) as u64
        });
        assert_eq!(pool_goes_on(base, at, 1, 0, pool_image(base, 0), short), PoolBreak::NeverSetUp);
        assert_eq!(pool_goes_on(base, at, 1, size, pool_image(base, size), short), PoolBreak::Other);
        assert_eq!(pool_goes_on(base, at, 6, 0, pool_image(base, size), short), PoolBreak::Other);
        assert_eq!(pool_goes_on(base, at + 0x10_0000, 1, 0, pool_image(base, size), short), PoolBreak::Other);
        assert_eq!(pool_goes_on(0, at, 1, 0, pool_image(base, size), short), PoolBreak::Other);
        assert_eq!(pool_goes_on(base, at, 1, 0, |_, _: &mut [u8]| false, short), PoolBreak::Other);
        assert_eq!(pool_goes_on(base, at, 2, 0, pool_image(base, size), short), PoolBreak::NeverSetUp);
    }

    #[test]
    fn the_pool_break_and_the_place_it_goes_on_from_are_one_function() {
        assert_eq!(POOL_STATE_READ.0 + POOL_STATE_READ.1.len() + 9, POOL_GOES_ON);
        assert!(POOL_GOES_ON < POOL_BREAK.0 && POOL_BREAK.0 - POOL_GOES_ON < 0x80);
        assert_eq!(POOL_BREAK.1[0], 0xcc);
    }
}

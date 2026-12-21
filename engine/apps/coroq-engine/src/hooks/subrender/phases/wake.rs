// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};

use super::schedule::CallSite;

pub(super) const WAVE_WAIT: CallSite = CallSite {
    name: "the wave's first completion wait",
    rva: 0x043C_3D58,
    bytes: [0xE8, 0x73, 0x47, 0xDB, 0xFB],
};
pub(super) const WAIT: usize = 0x0017_84D0;
pub(super) const WAVE_WORKERS: usize = 0x09C3_D7DC;

pub(super) struct Code {
    name: &'static str,
    rva: usize,
    bytes: &'static [u8],
}

pub(super) const SENTINEL_LOOP: [Code; 5] = [
    Code {
        name: "the sentinel loop's entry",
        rva: 0x043C_3B24,
        bytes: &[
            0x83, 0x3D, 0xB1, 0x9C, 0x87, 0x05, 0x00, 0x48, 0xBF, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
            0x0F, 0x84, 0x00, 0x02, 0x00, 0x00, 0x45, 0x31, 0xF6, 0x48, 0x89, 0xD9,
        ],
    },
    Code {
        name: "the sentinel push",
        rva: 0x043C_3B46,
        bytes: &[
            0x8B, 0x05, 0x04, 0x83, 0x87, 0x05, 0x3D, 0x80, 0x00, 0x00, 0x00, 0x0F, 0x84, 0xAE, 0x00, 0x00, 0x00,
            0x8B, 0x05, 0xEB, 0x82, 0x87, 0x05, 0xFF, 0xC0, 0x89, 0x05, 0xE3, 0x82, 0x87, 0x05, 0x3D, 0x80, 0x00,
            0x00, 0x00, 0x0F, 0x84, 0x86, 0x00, 0x00, 0x00, 0x8B, 0x05, 0xD2, 0x82, 0x87, 0x05, 0x48, 0x8D, 0x0D,
            0xB3, 0x7E, 0x87, 0x05, 0x48, 0x98, 0x48, 0xC7, 0x04, 0xC1, 0x00, 0x00, 0x00, 0x00, 0x48, 0x89, 0xD9,
            0x8B, 0x05, 0xB8, 0x82, 0x87, 0x05, 0xFF, 0x05, 0xBA, 0x82, 0x87, 0x05, 0xE8, 0x95, 0x7A, 0xAD, 0x00,
        ],
    },
    Code {
        name: "the sentinel loop's end",
        rva: 0x043C_3BE1,
        bytes: &[
            0x41, 0xFF, 0xC6, 0x44, 0x3B, 0x35, 0xF1, 0x9B, 0x87, 0x05, 0x0F, 0x82, 0x4D, 0xFF, 0xFF, 0xFF, 0xE9,
            0x45, 0x01, 0x00, 0x00,
        ],
    },
    Code {
        name: "the wave's completion waits",
        rva: 0x043C_3D3B,
        bytes: &[
            0x48, 0x89, 0xEF, 0x45, 0x89, 0xE4, 0x4C, 0x8D, 0x35, 0x40, 0x81, 0x87, 0x05, 0x4C, 0x89, 0xF1, 0x49,
            0x8D, 0x6E, 0xD8, 0xE8, 0xBC, 0x91, 0x1E, 0x01, 0x49, 0x8B, 0x4E, 0xF0,
        ],
    },
    Code {
        name: "the wait wrapper",
        rva: WAIT,
        bytes: &[0xBA, 0xFF, 0xFF, 0xFF, 0xFF, 0x48, 0xFF, 0x25, 0x44, 0xB6, 0x61, 0x06],
    },
];

pub(super) unsafe fn verify(base: usize) -> Result<(), String> {
    if WAVE_WAIT.target() != WAIT {
        return Err(format!("{} at title+{:#x} does not call title+{WAIT:#x}", WAVE_WAIT.name, WAVE_WAIT.rva));
    }
    for code in &SENTINEL_LOOP {
        let found = unsafe { std::slice::from_raw_parts((base + code.rva) as *const u8, code.bytes.len()) };
        if found != code.bytes {
            return Err(format!("{} at title+{:#x} is not the one this build was checked with", code.name, code.rva));
        }
    }
    Ok(())
}

pub(super) fn may_defer(pending: usize, workers: usize, count: usize, read: usize, write: usize, ring: usize, held: usize) -> bool {
    pending != 0
        && pending <= held
        && pending == workers
        && read < ring
        && write < ring
        && count.saturating_add(workers) <= ring
        && (read + count) % ring == write
}

pub(super) fn hold(pending: &AtomicUsize, deferred: &AtomicUsize) -> usize {
    let n = pending.swap(0, Ordering::AcqRel);
    deferred.store(n, Ordering::Release);
    n
}

pub(super) fn take(len: &AtomicUsize, events: &[AtomicUsize], mut wake: impl FnMut(usize)) -> usize {
    let n = len.swap(0, Ordering::AcqRel).min(events.len());
    for slot in &events[..n] {
        let event = slot.load(Ordering::Relaxed);
        if event != 0 {
            wake(event);
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    const RING: usize = 128;
    const HELD: usize = 16;

    #[test]
    fn held_wakes_are_made_once_after_the_last_sentinel() {
        let (pending, deferred) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let events: [AtomicUsize; HELD] = [const { AtomicUsize::new(0) }; HELD];
        for (slot, event) in events.iter().zip([0x10, 0x20, 0, 0x40, 0x50, 0x60]) {
            slot.store(event, Ordering::Relaxed);
        }
        pending.store(6, Ordering::Relaxed);
        let mut woken = Vec::new();
        assert_eq!(hold(&pending, &deferred), 6);
        assert_eq!(pending.load(Ordering::Relaxed), 0);
        assert_eq!(take(&pending, &events, |event| woken.push(event)), 0);
        assert!(woken.is_empty());
        assert_eq!(take(&deferred, &events, |event| woken.push(event)), 6);
        assert_eq!(woken, [0x10, 0x20, 0x40, 0x50, 0x60]);
        assert_eq!(take(&deferred, &events, |event| woken.push(event)), 0);
        assert_eq!(woken.len(), 5);
        deferred.store(99, Ordering::Relaxed);
        assert_eq!(take(&deferred, &events, |_| {}), HELD);
    }

    #[test]
    fn a_wave_is_held_only_on_a_queue_with_room_for_every_sentinel() {
        let defer = |pending, workers, count, read, write| may_defer(pending, workers, count, read, write, RING, HELD);
        assert!(defer(8, 8, 40, 10, 50));
        assert!(defer(8, 8, 30, 120, 22));
        assert!(defer(8, 8, 120, 0, 120));
        assert!(!defer(8, 8, 121, 0, 121));
        assert!(defer(6, 6, 122, 100, 94));
        assert!(!defer(6, 6, 123, 100, 95));
        assert!(!defer(1, 1, 128, 5, 5));
        assert!(!defer(8, 8, 40, 10, 51));
        assert!(!defer(8, 8, 40, 128, 40));
        assert!(!defer(8, 8, 40, 10, 178));
        assert!(!defer(8, 8, u32::MAX as usize, 10, 9));
        assert!(!defer(8, 8, usize::MAX, 10, 9));
        assert!(!defer(5, 8, 40, 10, 50));
        assert!(!defer(8, 5, 40, 10, 50));
        assert!(!defer(17, 17, 40, 10, 50));
        assert!(!defer(0, 0, 40, 10, 50));
        assert!(!defer(0, 8, 40, 10, 50));
        assert!(!defer(8, 0, 40, 10, 50));
    }

    #[test]
    fn a_wave_without_wakes_holds_nothing() {
        let (pending, deferred) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let events: [AtomicUsize; HELD] = [const { AtomicUsize::new(0x77) }; HELD];
        assert_eq!(hold(&pending, &deferred), 0);
        assert_eq!(deferred.load(Ordering::Relaxed), 0);
        assert_eq!(take(&deferred, &events, |_| panic!("no thread to wake")), 0);
    }

    #[test]
    fn the_checks_pin_the_sentinel_loop_and_its_queue_words() {
        let hash = super::super::split::RETAIL.0;
        let q = coroq_game::hooks::find_build_hooks(hash).and_then(|h| h.subrender).expect("the retail build's hooks").phases;
        let [entry, push, end, waits, wrapper] = &SENTINEL_LOOP;
        let rel32 = |code: &Code, at: usize, tail: usize| {
            let rel = i32::from_le_bytes(code.bytes[at..at + 4].try_into().unwrap());
            (code.rva + at + 4 + tail).wrapping_add_signed(rel as isize)
        };
        assert_eq!(WAVE_WAIT.target(), WAIT);
        assert_eq!(rel32(entry, 2, 1), WAVE_WORKERS);
        assert_eq!(rel32(entry, 19, 0), waits.rva);
        assert_eq!(entry.rva + entry.bytes.len(), q.wave_lock.rva);
        assert_eq!(push.rva, q.wave_lock.rva + 5);
        assert_eq!(rel32(push, 2, 0), q.ring_count);
        assert_eq!(push.bytes[6..11], [0x3D, 0x80, 0x00, 0x00, 0x00]);
        assert_eq!(u32::from_le_bytes(push.bytes[7..11].try_into().unwrap()) as usize, q.ring_len);
        assert_eq!(rel32(push, 19, 0), q.ring_write);
        assert_eq!(rel32(push, 51, 0), q.ring);
        assert_eq!(rel32(push, 76, 0), q.ring_count);
        assert_eq!(push.rva + 80, q.unlock.rva);
        assert_eq!(push.bytes[80..85], q.unlock.bytes);
        assert_eq!(rel32(push, 81, 0), q.queue_unlock);
        assert_eq!(rel32(end, 6, 0), WAVE_WORKERS);
        assert_eq!(rel32(end, 12, 0), q.wave_lock.rva - 3);
        assert_eq!(rel32(end, 17, 0), waits.rva);
        assert_eq!(waits.rva + waits.bytes.len(), WAVE_WAIT.rva);
        assert_eq!(wrapper.bytes[..5], [0xBA, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(rel32(wrapper, 8, 0), 0x0679_3B20);
    }
}

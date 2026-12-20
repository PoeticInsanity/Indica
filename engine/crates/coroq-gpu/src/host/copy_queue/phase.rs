// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandList;
use windows::core::Interface;

use super::{CopyClass, Host, batch, recorded};

pub(super) const EARLY_BYTES: u64 = 256 << 10;

const HEAP: u8 = 1;
const OBJECTS: u8 = 2;
const PIECES: u8 = 4;

pub(super) fn group(class: CopyClass) -> u8 {
    match class {
        CopyClass::Heap => HEAP,
        CopyClass::Object | CopyClass::Taken => OBJECTS,
        CopyClass::Pieces => PIECES,
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Phase {
    open: bool,
    groups: u8,
    bytes: u64,
}

impl Phase {
    pub(super) const fn new() -> Phase {
        Phase { open: false, groups: 0, bytes: 0 }
    }

    pub(super) fn needs_boundary(&self, groups: u8) -> bool {
        self.open && self.groups & groups != 0
    }

    pub(super) fn noted(&mut self, groups: u8, bytes: u64) {
        self.open = true;
        self.groups |= groups;
        self.bytes = self.bytes.saturating_add(bytes);
    }

    pub(super) fn pending_bytes(&self) -> u64 {
        self.bytes
    }

    pub(super) fn early_publish(&self) -> bool {
        self.open && self.pending_bytes() >= EARLY_BYTES
    }

    pub(super) fn take(&mut self) -> bool {
        std::mem::take(self).open
    }
}

pub(super) static PHASE: Mutex<Phase> = Mutex::new(Phase::new());

pub(super) fn phase() -> std::sync::MutexGuard<'static, Phase> {
    PHASE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
pub(super) const JOINED: usize = 0;
pub(super) const EARLY: usize = 1;
pub(super) const BOUNDARY: usize = 2;

struct Open {
    number: u64,
    lease: crate::submission::allocators::Lease,
    list: batch::List,
    counts: batch::Counts,
    recording: Duration,
    sends: u64,
    held: Vec<recorded::Copies>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

pub(super) fn record(host: &Host, number: u64, send: recorded::Copies) {
    let began = Instant::now();
    OPEN.with_borrow_mut(|open| {
        let o = open.get_or_insert_with(|| {
            let Some((lease, list)) = host.open_copy_list() else {
                crate::host::fail(format_args!("no list for the copy queue"));
            };
            Open {
                number,
                lease,
                list,
                counts: batch::Counts::default(),
                recording: Duration::ZERO,
                sends: 0,
                held: Vec::new(),
            }
        });
        o.number = o.number.max(number);
        let counts = crate::diag::submit_zones::time_engine_call(|| unsafe { send.record(&o.list) });
        o.counts.add(counts);
        o.sends += 1;
        o.held.push(send);
        o.recording += began.elapsed();
    });
}

pub(super) fn flush(host: &Host) {
    let Some(o) = OPEN.with_borrow_mut(Option::take) else { return };
    let began = Instant::now();
    let closed = crate::diag::submit_zones::time_engine_call(|| {
        unsafe { o.list.raw.Close() }.and_then(|()| o.list.raw.cast::<ID3D12CommandList>())
    });
    let closed = closed
        .unwrap_or_else(|e| crate::host::fail_hr(e.code(), format_args!("copies could not be sent on the copy queue ({e})")));
    let recording = o.recording + began.elapsed();
    o.list.recorded(o.counts, recording);
    crate::host::issue::put(
        host,
        crate::host::issue::Call::One { on: host.copy_queue.clone(), list: closed, gate: "a send to the copy queue" },
    );
    super::pool_copy_list(o.number, o.lease, o.list);
    super::COPY_QUEUE_COUNTERS[super::LIST_COUNTER].fetch_add(1, Ordering::Relaxed);
    super::SENDS[3].fetch_add(1, Ordering::Relaxed);
    super::SENDS[6].fetch_add(recording.as_micros() as u64, Ordering::Relaxed);
    COUNTS[JOINED].fetch_add(o.sends, Ordering::Relaxed);
    drop(o.held);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(classes: &[(CopyClass, u64)]) -> (u8, u64) {
        classes.iter().fold((0, 0), |(g, b), &(class, len)| (g | group(class), b + len))
    }

    #[test]
    fn a_phase_opens_once_and_bounds_a_drains_second_send() {
        let mut phase = Phase::new();
        assert!(!phase.take(), "an empty phase sends nothing");
        let (heap, heap_bytes) = bytes(&[(CopyClass::Heap, 12), (CopyClass::Heap, 4)]);
        assert!(!phase.needs_boundary(heap));
        phase.noted(heap, heap_bytes);
        for class in [CopyClass::Pieces, CopyClass::Object] {
            assert!(!phase.needs_boundary(group(class)));
            phase.noted(group(class), 5);
        }
        assert!(phase.needs_boundary(group(CopyClass::Taken)), "objects and taken buffers are one drain");
        assert!(phase.needs_boundary(heap));
        assert_eq!(phase.pending_bytes(), 16 + 10);
        assert!(phase.take());
        assert!(!phase.take(), "a phase already flushed");
        assert!(!phase.needs_boundary(heap));
        phase.noted(heap, 9);
        assert_eq!(phase.pending_bytes(), 9);
        assert!(phase.take());
    }

    #[test]
    fn the_early_phase_waits_for_small_uploads_and_publishes_large_ones() {
        for (len, early) in [(EARLY_BYTES - 1, false), (EARLY_BYTES, true)] {
            let mut phase = Phase::new();
            let mut sends = 0;
            phase.noted(group(CopyClass::Pieces), len);
            assert_eq!(phase.early_publish(), early);
            if phase.early_publish() {
                assert!(phase.take());
                sends += 1;
            }
            phase.noted(group(CopyClass::Heap), 8);
            assert_eq!(phase.pending_bytes(), if early { 8 } else { len + 8 });
            assert!(phase.take());
            sends += 1;
            assert_eq!(sends, if early { 2 } else { 1 });
            assert_eq!(phase.pending_bytes(), 0);
        }
    }
}

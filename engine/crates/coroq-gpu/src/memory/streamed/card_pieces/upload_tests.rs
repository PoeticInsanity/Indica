// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[test]
fn submission_only_releases_queued_bytes_while_producer_prepares() {
    let state = Mutex::new(PendingUploads::new());
    let drained = Condvar::new();
    let slow = reserve(&state, &drained, 192 << 20, MOST, || unreachable!());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut fast = reserve(&state, &drained, 64 << 20, MOST, || unreachable!());
            let mut s = state.lock().unwrap();
            fast.commit(&mut s);
            assert_eq!(s.outstanding(), MOST);
            assert!(s.busy(1, MOST));
            assert_eq!(s.drain_uploads().1, 64 << 20);
            assert_eq!(s.drain_uploads().1, 0);
            assert_eq!(s.outstanding(), 192 << 20);
            assert!(!s.busy(64 << 20, MOST));
            assert!(s.busy((64 << 20) + 1, MOST));
            assert!(s.busy(u64::MAX, MOST));
        });
    });
    drop(slow);
    assert_eq!(state.lock().unwrap().outstanding(), 0);
}

#[test]
fn cancellation_wakes_blocked_producer_on_oom_stale_piece_and_unwind() {
    for reason in ["oom", "stale", "panic"] {
        let state = Mutex::new(PendingUploads::new());
        let drained = Condvar::new();
        let (waiting, ready) = mpsc::channel();
        let (done, woke) = mpsc::channel();
        std::thread::scope(|scope| {
            let guard = reserve(&state, &drained, MOST, MOST, || unreachable!());
            scope.spawn(|| {
                let _next = reserve(&state, &drained, 1, MOST, || waiting.send(()).unwrap());
                done.send(()).unwrap();
            });
            ready.recv_timeout(Duration::from_secs(2)).unwrap();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _guard = guard;
                if reason == "oom" {
                    return;
                }
                let g = _guard.pending.lock().unwrap();
                assert!(g.copies.is_empty());
                if reason == "panic" {
                    panic!("cancel during preparation");
                }
                drop(g);
            }));
            assert_eq!(result.is_err(), reason == "panic");
            woke.recv_timeout(Duration::from_millis(750)).unwrap();
        });
        let g = state.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(g.outstanding(), 0);
    }
}

#[test]
fn lone_oversize_and_soft_timeout_keep_later_batch_charged() {
    let state = Mutex::new(PendingUploads::new());
    let drained = Condvar::new();
    let slow = reserve(&state, &drained, MOST + 1, MOST, || unreachable!());
    assert_eq!(state.lock().unwrap().drain_uploads().1, 0);
    let start = Instant::now();
    let mut later = reserve(&state, &drained, 1, MOST, || {});
    assert!(start.elapsed() >= Duration::from_secs(1));
    later.commit(&mut state.lock().unwrap());
    drop(slow);
    let mut s = state.lock().unwrap();
    assert_eq!(s.outstanding(), 1);
    assert!(s.busy(MOST, MOST));
    assert_eq!(s.drain_uploads().1, 1);
    assert_eq!(s.outstanding(), 0);
}

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i ^ (i >> 8) ^ 0x5a) as u8).collect()
}

fn copied(from: *const u8, into: &mut [u8]) -> bool {
    into.copy_from_slice(unsafe { std::slice::from_raw_parts(from, into.len()) });
    true
}

#[test]
fn a_system_copy_in_the_arena_is_copied_where_it_is_without_asking_the_kernel() {
    let system = pattern(5000);
    let mut into = vec![0xcc; system.len()];
    let read = read_system_by(
        system.as_ptr(),
        &mut into,
        true,
        |from, to, len| {
            assert_eq!((from, len), (system.as_ptr(), system.len()));
            unsafe { std::ptr::copy_nonoverlapping(from, to, len) };
            true
        },
        |_, _| panic!("the kernel was asked for a copy read in place"),
    );
    assert_eq!(read, (true, SystemRead::InPlace));
    assert_eq!(into, system);
}

#[test]
fn a_fault_in_place_is_read_again_whole_through_the_kernel() {
    let system = pattern(5000);
    let mut into = vec![0xcc; system.len()];
    let half = |_: *const u8, to: *mut u8, len: usize| {
        unsafe { std::ptr::write_bytes(to, 0xee, len / 2) };
        false
    };
    assert_eq!(read_system_by(system.as_ptr(), &mut into, true, half, copied), (true, SystemRead::Faulted));
    assert_eq!(into, system);
}

#[test]
fn a_copy_that_cannot_be_read_goes_up_as_zeros() {
    let system = pattern(5000);
    let part = |_: *const u8, into: &mut [u8]| {
        into[..1000].fill(0xee);
        false
    };
    for in_arena in [true, false] {
        let mut into = vec![0xdd; system.len()];
        let in_place = |from: *const u8, to: *mut u8, len: usize| {
            assert!(in_arena, "read in place outside the arena");
            unsafe { std::ptr::copy_nonoverlapping(from, to, len / 2) };
            false
        };
        let how = if in_arena { SystemRead::Faulted } else { SystemRead::Guarded };
        assert_eq!(read_system_by(system.as_ptr(), &mut into, in_arena, in_place, part), (false, how));
        assert!(into.iter().all(|&b| b == 0), "in the arena: {in_arena}");
    }
}

#[test]
fn outside_the_arena_only_the_kernel_reads() {
    let system = pattern(300);
    let mut into = vec![0; system.len()];
    let never = |_: *const u8, _: *mut u8, _: usize| panic!("read in place outside the arena");
    assert_eq!(read_system_by(system.as_ptr(), &mut into, false, never, copied), (true, SystemRead::Guarded));
    assert_eq!(into, system);
    into.fill(0);
    assert_eq!(read_system(system.as_ptr() as usize, &mut into), (true, SystemRead::Guarded));
    assert_eq!(into, system);
    assert!(in_place_of(None) && in_place_of(Some("1")));
    assert!(["0", " off ", "FALSE", "no"].into_iter().all(|v| !in_place_of(Some(v))));
}

#[cfg(target_arch = "x86_64")]
#[test]
fn a_page_the_allocator_took_back_reads_as_zeros_and_in_place_again_once_committed() {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_DECOMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
    };
    const PAGE: usize = 4096;
    let read = |from: *const u8, into: &mut [u8]| {
        read_system_by(from, into, true, crate::memory::safe_copy::copy_known, crate::host::read_title)
    };
    let base = unsafe { VirtualAlloc(std::ptr::null(), 3 * PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) }.cast::<u8>();
    assert!(!base.is_null());
    let middle = unsafe { base.add(PAGE) };
    let system = pattern(3 * PAGE);
    unsafe { std::ptr::copy_nonoverlapping(system.as_ptr(), base, system.len()) };

    let mut into = vec![0xcc; 3 * PAGE];
    assert_eq!(read(base, &mut into), (true, SystemRead::InPlace));
    assert_eq!(into, system);
    let mut unaligned = vec![0; PAGE + 123];
    assert_eq!(read(unsafe { base.add(1000) }, &mut unaligned), (true, SystemRead::InPlace));
    assert_eq!(unaligned, system[1000..1000 + PAGE + 123]);

    assert_ne!(unsafe { VirtualFree(middle.cast(), PAGE, MEM_DECOMMIT) }, 0);
    assert_eq!(read(base, &mut into), (false, SystemRead::Faulted));
    assert!(into.iter().all(|&b| b == 0));
    let mut first = vec![0; PAGE];
    assert_eq!(read(base, &mut first), (true, SystemRead::InPlace));
    assert_eq!(first, system[..PAGE]);

    assert!(!unsafe { VirtualAlloc(middle.cast(), PAGE, MEM_COMMIT, PAGE_READWRITE) }.is_null());
    assert_eq!(read(base, &mut into), (true, SystemRead::InPlace));
    assert_eq!(into[..PAGE], system[..PAGE]);
    assert!(into[PAGE..2 * PAGE].iter().all(|&b| b == 0));
    assert_eq!(into[2 * PAGE..], system[2 * PAGE..]);
    assert_ne!(unsafe { VirtualFree(base.cast(), 0, MEM_RELEASE) }, 0);
}

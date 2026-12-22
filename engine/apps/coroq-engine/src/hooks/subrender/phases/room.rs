// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use coroq_game::subrender::PhaseQueue;

const SWITCH: &str = "COROQ_PHASE_QUEUE_WAIT";
const LOCK: usize = 0x09C3_BE30;
const COUNT_LOAD: usize = 6;

struct FullCheck {
    name: &'static str,
    rva: usize,
    bytes: [u8; 17],
    stops: bool,
}

const FULL_CHECKS: [FullCheck; 3] = [
    FullCheck {
        name: "the push of a phase",
        rva: 0x043C_3C7C,
        bytes: [0x8B, 0x05, 0xCE, 0x81, 0x87, 0x05, 0x3D, 0x80, 0x00, 0x00, 0x00, 0x0F, 0x84, 0xA5, 0x03, 0x00, 0x00],
        stops: false,
    },
    FullCheck {
        name: "the push of a wave's end",
        rva: 0x043C_3B46,
        bytes: [0x8B, 0x05, 0x04, 0x83, 0x87, 0x05, 0x3D, 0x80, 0x00, 0x00, 0x00, 0x0F, 0x84, 0xAE, 0x00, 0x00, 0x00],
        stops: false,
    },
    FullCheck {
        name: "the push that stops a recording thread",
        rva: 0x043C_3155,
        bytes: [0x8B, 0x05, 0xF5, 0x8C, 0x87, 0x05, 0x3D, 0x80, 0x00, 0x00, 0x00, 0x0F, 0x84, 0xE3, 0x00, 0x00, 0x00],
        stops: true,
    },
];

const LONGEST: Duration = Duration::from_secs(120);
const LONGEST_TO_STOP: Duration = Duration::from_secs(5);
const TOLD_AFTER: Duration = Duration::from_secs(5);
const YIELDS: u32 = 64;

struct Queue {
    lock: usize,
    count: usize,
    places: u32,
    take: extern "system" fn(usize) -> usize,
    release: extern "system" fn(usize) -> usize,
}

static QUEUE: OnceLock<Queue> = OnceLock::new();
static WAITS: AtomicU64 = AtomicU64::new(0);

impl Queue {
    fn count(&self) -> u32 {
        unsafe { (self.count as *const u32).read_volatile() }
    }

    fn wait(&self, longest: Duration, wake: impl FnOnce(), mut tell: impl FnMut(Duration)) -> (u32, Duration) {
        let began = Instant::now();
        let mut tell_at = TOLD_AFTER;
        let mut turns = 0;
        (self.release)(self.lock);
        wake();
        loop {
            if turns < YIELDS {
                turns += 1;
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
            (self.take)(self.lock);
            let (count, waited) = (self.count(), began.elapsed());
            if count != self.places || waited >= longest {
                return (count, waited);
            }
            (self.release)(self.lock);
            if waited >= tell_at {
                tell_at *= 2;
                tell(waited);
            }
        }
    }
}

extern "system" fn count_with_room() -> u32 {
    count_or_wait(LONGEST)
}

extern "system" fn count_with_room_to_stop() -> u32 {
    count_or_wait(LONGEST_TO_STOP)
}

fn count_or_wait(longest: Duration) -> u32 {
    let queue = QUEUE.get().expect("the queue is known before its checks are replaced");
    let count = queue.count();
    if count == queue.places { wait_for_room(queue, longest) } else { count }
}

#[cold]
fn wait_for_room(queue: &Queue, longest: Duration) -> u32 {
    let places = queue.places;
    let wake = || {
        super::set_deferred_wakes();
        super::set_held_wakes();
    };
    let tell = |waited: Duration| {
        tracing::warn!(
            "render phases: the title's queue of {places} phases has been full for {} s and no recording thread takes one",
            waited.as_secs()
        );
    };
    let (count, waited) = queue.wait(longest, wake, tell);
    if count == places {
        tracing::warn!(
            "render phases: the title's queue of {places} phases stayed full for {} s; the phase is dropped as the title \
             does, and its frame may never end",
            waited.as_secs()
        );
        return count;
    }
    let waits = WAITS.fetch_add(1, Ordering::Relaxed) + 1;
    if waits.is_power_of_two() || waited >= TOLD_AFTER {
        tracing::info!(
            waits,
            us = waited.as_micros() as u64,
            "render phases: the title's queue of {places} phases was full and the next one waited for a place; the title \
             drops it there and then waits for it for ever"
        );
    }
    count
}

fn jump(to: usize) -> [u8; 14] {
    let mut code = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    code[6..].copy_from_slice(&(to as u64).to_le_bytes());
    code
}

fn place(base: usize) -> Result<(), String> {
    for check in &FULL_CHECKS {
        let found = unsafe { std::slice::from_raw_parts((base + check.rva) as *const u8, check.bytes.len()) };
        if found != check.bytes {
            return Err(format!("{} at title+{:#x} is not the code checked", check.name, check.rva));
        }
    }
    for check in &FULL_CHECKS {
        let hook = if check.stops { count_with_room_to_stop as *const () } else { count_with_room as *const () };
        unsafe { coroq_loader::call_stub(base + check.rva, &check.bytes[..COUNT_LOAD], &jump(hook as usize)) }
            .map_err(|e| format!("{} at title+{:#x} not replaced: {e}", check.name, check.rva))?;
    }
    Ok(())
}

pub(in crate::hooks::subrender) fn install(q: &PhaseQueue, base: usize) {
    const WITHOUT: &str = "a phase pushed on the title's full queue is dropped, as before";
    if super::switched_off(SWITCH) {
        tracing::info!("render phases: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    let lock_code = |rva: usize| unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(base + rva) };
    let queue = Queue {
        lock: base + LOCK,
        count: base + q.ring_count,
        places: q.ring_len as u32,
        take: lock_code(q.queue_lock),
        release: lock_code(q.queue_unlock),
    };
    if QUEUE.set(queue).is_err() {
        return;
    }
    match place(base) {
        Ok(()) => tracing::info!(
            "render phases: a phase waits for a free place in the title's queue of {} instead of being dropped ({SWITCH}, \
             on by default)",
            q.ring_len
        ),
        Err(why) => tracing::warn!("render phases: {why}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::super::title_image;
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize};

    fn phases() -> PhaseQueue {
        coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.subrender).expect("the build's hooks").phases
    }

    #[test]
    fn each_check_reads_the_count_right_after_the_queue_s_lock_is_taken() {
        let q = phases();
        for check in &FULL_CHECKS {
            let rel32 = |at: usize| i32::from_le_bytes(check.bytes[at..at + 4].try_into().unwrap());
            assert_eq!((check.rva + COUNT_LOAD).wrapping_add_signed(rel32(2) as isize), q.ring_count, "{}", check.name);
            assert_eq!(check.bytes[6], 0x3D, "{}", check.name);
            assert_eq!(rel32(7) as usize, q.ring_len, "{}", check.name);
            assert_eq!(check.bytes[11..13], [0x0F, 0x84], "{}", check.name);
            title_image::assert_holds(check.rva, &check.bytes);
            let mut lock_call = [0xE8, 0, 0, 0, 0];
            lock_call[1..].copy_from_slice(&((q.queue_lock as i64 - check.rva as i64) as i32).to_le_bytes());
            title_image::assert_holds(check.rva - lock_call.len(), &lock_call);
        }
    }

    #[test]
    fn the_lock_let_go_while_waiting_is_the_one_the_title_took() {
        let lea = |rva: usize, opcode: [u8; 3]| {
            let mut code = [0; 7];
            code[..3].copy_from_slice(&opcode);
            code[3..].copy_from_slice(&((LOCK as i64 - (rva + 7) as i64) as i32).to_le_bytes());
            title_image::assert_holds(rva, &code);
        };
        lea(0x043C_3ACE, [0x48, 0x8D, 0x1D]);
        lea(0x043C_311F, [0x48, 0x8D, 0x3D]);
        let q = phases();
        assert_eq!(LOCK, q.ring + q.ring_len * 8);
        assert!(LOCK < q.ring_write && q.ring_write < q.ring_count);
    }

    static TAKEN: AtomicUsize = AtomicUsize::new(0);

    extern "system" fn take(lock: usize) -> usize {
        let lock = unsafe { &*(lock as *const AtomicBool) };
        while lock.swap(true, Ordering::Acquire) {
            std::thread::yield_now();
        }
        TAKEN.fetch_add(1, Ordering::Relaxed)
    }

    extern "system" fn release(lock: usize) -> usize {
        assert!(unsafe { &*(lock as *const AtomicBool) }.swap(false, Ordering::Release));
        0
    }

    fn queue(lock: &AtomicBool, count: &AtomicU32) -> Queue {
        Queue { lock: lock as *const _ as usize, count: count as *const _ as usize, places: 128, take, release }
    }

    #[test]
    fn a_full_queue_is_waited_for_with_its_lock_let_go_and_its_threads_woken() {
        let (lock, count, woken) = (AtomicBool::new(true), AtomicU32::new(128), AtomicBool::new(false));
        let queue = queue(&lock, &count);
        std::thread::scope(|s| {
            s.spawn(|| {
                while !woken.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
                std::thread::sleep(Duration::from_millis(20));
                take(queue.lock);
                count.fetch_sub(1, Ordering::Relaxed);
                release(queue.lock);
            });
            let (left, waited) = queue.wait(Duration::from_secs(30), || woken.store(true, Ordering::Release), |_| {});
            assert_eq!(left, 127);
            assert!(waited >= Duration::from_millis(20), "{waited:?}");
        });
        assert!(lock.load(Ordering::Relaxed));
    }

    #[test]
    fn a_wait_no_thread_ends_stops_at_its_limit_with_the_lock_taken_again() {
        let (lock, count) = (AtomicBool::new(true), AtomicU32::new(128));
        let limit = Duration::from_millis(50);
        let (left, waited) = queue(&lock, &count).wait(limit, || {}, |_| {});
        assert_eq!(left, 128);
        assert!(waited >= limit && waited < Duration::from_secs(20), "{waited:?}");
        assert!(lock.load(Ordering::Relaxed));
    }

    #[test]
    fn the_wait_outlasts_the_longest_lease_of_the_title_s_watchdog() {
        assert!(LONGEST >= Duration::from_secs(120));
        assert!(LONGEST_TO_STOP < Duration::from_secs(30));
    }

    #[test]
    fn the_stub_jumps_to_the_hook() {
        let code = jump(0x1122_3344_5566_7788);
        assert_eq!(code[..6], [0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(code[6..], 0x1122_3344_5566_7788u64.to_le_bytes());
    }
}

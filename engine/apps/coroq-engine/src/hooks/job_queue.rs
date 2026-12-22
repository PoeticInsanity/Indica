// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::{WaitOnAddress, WakeByAddressAll};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_JOB_QUEUE_YIELD";

const PUT: usize = 0x24_25D0;
const PUT_BYTES: [u8; 60] = [
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x0F, 0xB7, 0x79, 0x16, 0x66, 0x8B, 0x41, 0x12, 0x48,
    0x89, 0xD3, 0x48, 0x89, 0xCE, 0x0F, 0xB7, 0xC8, 0x31, 0xD2, 0x8D, 0x41, 0x01, 0xF7, 0xF7, 0x89, 0xC8, 0x66, 0xF0,
    0x0F, 0xB1, 0x56, 0x12, 0x66, 0x39, 0xC1, 0x75, 0xE9, 0x85, 0xD2, 0x48, 0x8B, 0x0E, 0x0F, 0x45, 0xFA, 0xFF, 0xCF,
    0x0F, 0xB7, 0xC7,
];
const END: usize = 0x24_26B9;
const END_BYTES: [u8; 31] = [
    0x0F, 0xB7, 0x46, 0x10, 0x66, 0x39, 0xD0, 0x75, 0x01, 0xCC, 0x89, 0xF8, 0x66, 0xF0, 0x0F, 0xB1, 0x56, 0x14, 0x75,
    0xF6, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E, 0xC3,
];
const LOOP: std::ops::Range<usize> = 10..20;
const OPENED: usize = 0x14;

const SPINS: u32 = 128;
const NAP_MS: u32 = 1;
const TOLD_FROM: Duration = Duration::from_millis(5);
const STUCK_FROM: Duration = Duration::from_secs(5);

static ASLEEP: AtomicU32 = AtomicU32::new(0);
static LONG_WAITS: AtomicU64 = AtomicU64::new(0);

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn sleep_while(opened: &AtomicU16, seen: u16) {
    ASLEEP.fetch_add(1, Ordering::SeqCst);
    unsafe { WaitOnAddress(opened.as_ptr().cast(), (&raw const seen).cast(), size_of::<u16>(), NAP_MS) };
    ASLEEP.fetch_sub(1, Ordering::SeqCst);
}

fn open_in_turn(
    opened: &AtomicU16,
    place: u16,
    next: u16,
    mut stuck_from: Duration,
    mut stuck: impl FnMut(Duration),
) -> Option<Duration> {
    let mut spins = 0;
    let mut began = None;
    while let Err(seen) = opened.compare_exchange(place, next, Ordering::SeqCst, Ordering::SeqCst) {
        if spins < SPINS {
            spins += 1;
            std::hint::spin_loop();
        } else {
            let waited = began.get_or_insert_with(Instant::now).elapsed();
            if waited >= stuck_from {
                stuck_from *= 2;
                stuck(waited);
            }
            sleep_while(opened, seen);
        }
    }
    if ASLEEP.load(Ordering::SeqCst) != 0 {
        unsafe { WakeByAddressAll(opened.as_ptr().cast()) };
    }
    began.map(|began| began.elapsed())
}

unsafe extern "system" fn open_place(queue: usize, next: u32, place: u32) -> u64 {
    let opened = unsafe { AtomicU16::from_ptr((queue + OPENED) as *mut u16) };
    if let Some(waited) = open_in_turn(opened, place as u16, next as u16, STUCK_FROM, note_stuck) {
        note(waited);
    }
    u64::from(place)
}

#[cold]
fn note_stuck(waited: Duration) {
    tracing::warn!(
        "job queue: a thread of the title has waited {} s for the thread before it to open its job at title+{PUT:#x}; no job put \
         after that one is seen until it does",
        waited.as_secs()
    );
}

#[cold]
fn note(waited: Duration) {
    if waited < TOLD_FROM {
        return;
    }
    let times = LONG_WAITS.fetch_add(1, Ordering::Relaxed) + 1;
    if times.is_power_of_two() {
        tracing::info!(
            ms = waited.as_millis() as u64,
            times,
            "job queue: a thread of the title slept while the thread before it opened its job; the title spins there on \
             every core and can keep that thread from running"
        );
    }
}

fn stub(hook: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x89, 0xF1, 0x41, 0x89, 0xF8, 0xFF, 0x25, 0, 0, 0, 0];
    code.extend((hook as u64).to_le_bytes());
    code
}

unsafe fn place(end: usize) -> Result<(), coroq_loader::DetourError> {
    unsafe { coroq_loader::call_stub(end + LOOP.start, &END_BYTES[LOOP], &stub(open_place as *const () as usize)) }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "the title's threads spin for their turn in the job queue, as before";
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("job queue: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("job queue: not placed for this build; {WITHOUT}");
        return;
    }
    let holds = |rva: usize, bytes: &[u8]| unsafe {
        std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) == bytes
    };
    if !holds(PUT, &PUT_BYTES) || !holds(END, &END_BYTES) {
        tracing::warn!("job queue: the code at title+{PUT:#x} is not the one checked; {WITHOUT}");
        return;
    }
    match unsafe { place(base + END) } {
        Ok(()) => tracing::info!(
            "job queue: a thread that waits for its turn to put a job at title+{PUT:#x} sleeps instead of spinning \
             ({SWITCH}=0: as before)"
        ),
        Err(e) => tracing::warn!("job queue: title+{END:#x} not replaced: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        title_image::assert_holds(PUT, &PUT_BYTES);
        title_image::assert_holds(END, &END_BYTES);
    }

    #[test]
    fn the_code_replaced_is_the_whole_loop_that_opens_a_place() {
        assert_eq!(END_BYTES[LOOP.end - 2], 0x75);
        let back = LOOP.end as isize + isize::from(END_BYTES[LOOP.end - 1] as i8);
        assert_eq!(back as usize, LOOP.start);
        assert_eq!(END_BYTES[LOOP.start..LOOP.start + 2], [0x89, 0xF8]);
        assert_eq!(END_BYTES[LOOP.start + 2..LOOP.end - 2], [0x66, 0xF0, 0x0F, 0xB1, 0x56, OPENED as u8]);
        assert_eq!(PUT_BYTES[36..42], [0x66, 0xF0, 0x0F, 0xB1, 0x56, 0x12]);
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(requested(None));
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!requested(Some(off)), "{off}");
        }
    }

    #[test]
    fn places_taken_by_many_threads_open_one_after_the_other() {
        const THREADS: u16 = 8;
        const EACH: u16 = 2_000;
        const PLACES: u16 = 512;
        let (tickets, opened) = (AtomicU16::new(0), AtomicU16::new(0));
        let inside = AtomicU32::new(0);
        std::thread::scope(|s| {
            for _ in 0..THREADS {
                s.spawn(|| {
                    for _ in 0..EACH {
                        let ticket = tickets.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| Some((n + 1) % PLACES));
                        let place = ticket.expect("a ticket");
                        inside.fetch_add(1, Ordering::SeqCst);
                        open_in_turn(&opened, place, (place + 1) % PLACES, STUCK_FROM, |_| {});
                        inside.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(inside.load(Ordering::SeqCst), 0);
        assert_eq!(opened.load(Ordering::SeqCst), (THREADS * EACH) % PLACES);
        assert_eq!(tickets.load(Ordering::SeqCst), opened.load(Ordering::SeqCst));
    }

    #[test]
    fn a_thread_sleeps_while_the_one_before_it_is_held_and_goes_on_when_it_opens() {
        let opened = AtomicU16::new(6);
        let (tell, told) = std::sync::mpsc::channel();
        let sleeps = move |waited| {
            let _ = tell.send(waited);
        };
        std::thread::scope(|s| {
            let waiter = s.spawn(|| open_in_turn(&opened, 7, 8, Duration::from_millis(20), sleeps));
            let so_far = told.recv_timeout(Duration::from_secs(20)).expect("it sleeps");
            assert!(!waiter.is_finished());
            assert_eq!(opened.load(Ordering::SeqCst), 6);
            assert_eq!(open_in_turn(&opened, 6, 7, STUCK_FROM, |_| {}), None);
            let waited = waiter.join().expect("the waiter").expect("it slept");
            assert!(so_far >= Duration::from_millis(20) && waited >= so_far, "{so_far:?}, {waited:?}");
        });
        assert_eq!(opened.load(Ordering::SeqCst), 8);
    }

    #[test]
    fn a_wait_that_lasts_is_told_while_it_lasts_ever_more_rarely() {
        let opened = AtomicU16::new(6);
        let (tell, told) = std::sync::mpsc::channel();
        let stuck = move |waited| tell.send(waited).expect("heard");
        std::thread::scope(|s| {
            let waiter = s.spawn(|| open_in_turn(&opened, 7, 8, Duration::from_millis(20), stuck));
            let while_it_lasts: Vec<Duration> =
                (0..3).map(|_| told.recv_timeout(Duration::from_secs(20)).expect("told")).collect();
            assert!(!waiter.is_finished());
            for (waited, from) in while_it_lasts.iter().zip([20, 40, 80]) {
                assert!(*waited >= Duration::from_millis(from), "{while_it_lasts:?}");
            }
            opened.store(7, Ordering::SeqCst);
            assert!(waiter.join().expect("the waiter").expect("it slept") >= while_it_lasts[2]);
        });
        assert_eq!(opened.load(Ordering::SeqCst), 8);
    }

    #[test]
    fn the_title_s_own_code_opens_its_place_through_the_stub() {
        let mut code = vec![0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20];
        code.extend([0x48, 0x89, 0xCE, 0x44, 0x89, 0xC7]);
        let end = code.len();
        code.extend(END_BYTES);
        let at = title_image::runnable(&code);
        unsafe { place(at + end) }.expect("placed");
        let put: unsafe extern "system" fn(*mut u16, u32, u32) -> u64 = unsafe { std::mem::transmute(at) };
        let mut queue = [0u16; 16];
        queue[8] = 99;
        queue[OPENED / 2] = 41;
        assert_eq!(unsafe { put(queue.as_mut_ptr(), 42, 41) }, 41);
        assert_eq!(queue[OPENED / 2], 42);
        assert_eq!(unsafe { put(queue.as_mut_ptr(), 0, 42) }, 42);
        assert_eq!(queue[OPENED / 2], 0);
        assert_eq!((queue[8], queue[9]), (99, 0));
    }
}

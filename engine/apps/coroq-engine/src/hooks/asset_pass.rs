// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentThreadId;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_ASSET_PASS_TURNS";

const PASS: usize = 0x9D_CAC0;
const PASS_ENTRY: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
const PATIENCE: Duration = Duration::from_secs(5);
const YIELDS: u32 = 64;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static TURN: Turn = Turn::new();
static WAITS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq)]
enum Taken {
    AtOnce,
    AlreadyMine,
    After(Duration),
    GaveUp,
}

struct Turn {
    holder: AtomicU32,
    given_up: AtomicBool,
}

impl Turn {
    const fn new() -> Self {
        Turn {
            holder: AtomicU32::new(0),
            given_up: AtomicBool::new(false),
        }
    }

    fn free_for(&self, thread: u32) -> bool {
        self.holder.compare_exchange(0, thread, Ordering::Acquire, Ordering::Relaxed).is_ok()
    }

    fn take(&self, thread: u32, patience: Duration) -> Taken {
        if self.free_for(thread) {
            return Taken::AtOnce;
        }
        if self.holder.load(Ordering::Relaxed) == thread {
            return Taken::AlreadyMine;
        }
        if self.given_up.load(Ordering::Relaxed) {
            return Taken::GaveUp;
        }
        let began = Instant::now();
        let mut tries = 0u32;
        while began.elapsed() < patience {
            if tries < YIELDS {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
            tries = tries.saturating_add(1);
            if self.free_for(thread) {
                return Taken::After(began.elapsed());
            }
        }
        self.given_up.store(true, Ordering::Relaxed);
        Taken::GaveUp
    }

    fn during(&self, thread: u32, patience: Duration, pass: impl FnOnce()) -> Taken {
        let taken = self.take(thread, patience);
        pass();
        if matches!(taken, Taken::AtOnce | Taken::After(_)) {
            self.holder.store(0, Ordering::Release);
        }
        taken
    }
}

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

extern "system" fn pass() {
    let original: extern "system" fn() = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    let gave_up_before = TURN.given_up.load(Ordering::Relaxed);
    match TURN.during(unsafe { GetCurrentThreadId() }, PATIENCE, || original()) {
        Taken::AtOnce | Taken::AlreadyMine => {}
        Taken::After(waited) => {
            let times = WAITS.fetch_add(1, Ordering::Relaxed) + 1;
            if times.is_power_of_two() {
                tracing::info!(
                    ms = waited.as_millis() as u64,
                    times,
                    "asset pass: a thread of the title began its pass over the assets asked for and given back while another was in \
                     it: it waited its turn; two at once can free the same asset"
                );
            }
        }
        Taken::GaveUp if gave_up_before => {}
        Taken::GaveUp => tracing::warn!(
            "asset pass: a thread of the title waited {} s for the pass another is in; it went on as the title does, and no other \
             will wait in this run",
            PATIENCE.as_secs()
        ),
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "two threads of the title can free the same asset if their passes over the assets meet";
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("asset pass: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("asset pass: not placed for this build; {WITHOUT}");
        return;
    }
    match unsafe { coroq_loader::detour(base + PASS, &PASS_ENTRY, &[], pass as *const () as usize, &ORIGINAL) } {
        Ok(()) => tracing::info!("asset pass: one thread of the title at a time in its pass at title+{PASS:#x} ({SWITCH}=0: as before)"),
        Err(e) => tracing::warn!("asset pass: title+{PASS:#x} not placed: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn two_passes_that_meet_run_one_after_the_other() {
        const THREADS: u32 = 4;
        let (turn, inside, most, passes) = (Turn::new(), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0));
        let meet = std::sync::Barrier::new(THREADS as usize);
        std::thread::scope(|scope| {
            for thread in 1..=THREADS {
                let (turn, inside, most, passes, meet) = (&turn, &inside, &most, &passes, &meet);
                scope.spawn(move || {
                    meet.wait();
                    for _ in 0..20 {
                        let taken = turn.during(thread, LONG, || {
                            most.fetch_max(inside.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                            std::thread::sleep(Duration::from_micros(200));
                            inside.fetch_sub(1, Ordering::SeqCst);
                            passes.fetch_add(1, Ordering::SeqCst);
                        });
                        assert!(matches!(taken, Taken::AtOnce | Taken::After(_)));
                    }
                });
            }
        });
        assert_eq!((most.into_inner(), passes.into_inner()), (1, 20 * THREADS));
        assert_eq!(turn.holder.into_inner(), 0);
    }

    #[test]
    fn a_pass_begun_inside_another_by_the_same_thread_does_not_wait() {
        let turn = Turn::new();
        let outer = turn.during(7, LONG, || {
            assert_eq!(turn.during(7, LONG, || ()), Taken::AlreadyMine);
            assert_eq!(turn.holder.load(Ordering::Relaxed), 7);
        });
        assert_eq!(outer, Taken::AtOnce);
        assert_eq!(turn.holder.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_pass_that_never_ends_delays_the_others_once() {
        let turn = Turn::new();
        assert_eq!(turn.take(1, LONG), Taken::AtOnce);
        let mut ran = 0;
        assert_eq!(turn.during(2, Duration::from_millis(20), || ran += 1), Taken::GaveUp);
        let again = Instant::now();
        assert_eq!(turn.during(3, LONG, || ran += 1), Taken::GaveUp);
        assert!(again.elapsed() < Duration::from_secs(30));
        assert_eq!(ran, 2);
        assert_eq!(turn.holder.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn the_pass_is_where_the_title_image_has_it() {
        title_image::assert_holds(PASS, &PASS_ENTRY);
        let both_flags_are_taken_first = [0x31, 0xC0, 0x86, 0x05, 0xDD, 0x01, 0xDD, 0x06, 0x31, 0xD2, 0x86, 0x15, 0xD6, 0x01, 0xDD, 0x06];
        title_image::assert_holds(PASS + 0x2B, &both_flags_are_taken_first);
        assert_eq!(title_image::BUILD, IMAGE);
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(requested(None));
        assert!(requested(Some("1")));
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!requested(Some(off)), "{off}");
        }
    }
}

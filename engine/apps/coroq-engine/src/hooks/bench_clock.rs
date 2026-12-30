// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use coroq_hle::diag::turns;

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const HELD: &str = "COROQ_BENCH_CLOCK_HELD";

const STEP: usize = 0x151_20B0;
const STEP_ENTRY: [u8; 8] = [0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x58];
const CALLED: (usize, [u8; 5]) = (0x151_1FE4, [0xE8, 0xC7, 0x00, 0x00, 0x00]);
const STOPS: (usize, [u8; 21]) = (
    0x151_214A,
    [
        0x80, 0x3D, 0x99, 0x07, 0x9F, 0x06, 0x01, 0x75, 0x21, 0x2B, 0x35, 0x97, 0x07, 0x9F, 0x06, 0x89, 0x35, 0x8D, 0x07,
        0x9F, 0x06,
    ],
);
const KNOWN: [(usize, &[u8]); 3] = [(STEP, &STEP_ENTRY), (CALLED.0, &CALLED.1), (STOPS.0, &STOPS.1)];
const STOPPED: usize = 0x7F0_28EA;

static BASE: AtomicUsize = AtomicUsize::new(0);
static HOLDS: AtomicBool = AtomicBool::new(false);
static BEFORE: AtomicU8 = AtomicU8::new(0);

extern "system" fn step() {
    let base = BASE.load(Acquire);
    unsafe { hold(base, turns::zone_in_flight()) };
    let title: extern "system" fn() = unsafe { std::mem::transmute(base + STEP) };
    title();
}

unsafe fn hold(base: usize, zone: Option<usize>) {
    let stopped = (base + STOPPED) as *mut u8;
    match (zone, HOLDS.load(Relaxed)) {
        (Some(zone), false) => {
            BEFORE.store(unsafe { stopped.read_volatile() }, Relaxed);
            HOLDS.store(true, Relaxed);
            tracing::info!("bench: the title's clock is stopped for the flight of zone {zone} ({HELD}=1)");
        }
        (None, true) => {
            HOLDS.store(false, Relaxed);
            unsafe { stopped.write_volatile(BEFORE.load(Relaxed)) };
        }
        _ => {}
    }
    if zone.is_some() {
        unsafe { stopped.write_volatile(1) };
    }
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) || !asked(std::env::var(HELD).ok().as_deref()) {
        return;
    }
    BASE.store(base, Release);
    let placed = unsafe {
        title_has(base, &KNOWN).and_then(|()| {
            coroq_loader::call_site(base + CALLED.0, &CALLED.1, step as *const () as usize).map_err(|e| e.to_string())
        })
    };
    match placed {
        Ok(()) => tracing::info!("bench: the title's clock stops during each measured flight ({HELD}=1)"),
        Err(why) => tracing::warn!("bench: {why}: the title's clock is left to run ({HELD})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_clock_is_stopped_for_a_flight_and_given_back_as_it_was() {
        let base = title_image::with_pages(STOPPED + 0x1000, &[STOPPED & !0xFFF..(STOPPED & !0xFFF) + 0x1000]);
        let stopped = || unsafe { ((base + STOPPED) as *const u8).read_volatile() };
        for before in [0u8, 1] {
            title_image::write(base + STOPPED, &[before]);
            unsafe { hold(base, None) };
            assert_eq!(stopped(), before, "out of a flight nothing is written");
            unsafe { hold(base, Some(3)) };
            assert_eq!(stopped(), 1);
            title_image::write(base + STOPPED, &[0]);
            unsafe { hold(base, Some(3)) };
            assert_eq!(stopped(), 1, "whatever the title writes meanwhile");
            unsafe { hold(base, None) };
            assert_eq!(stopped(), before);
            title_image::write(base + STOPPED, &[0]);
            unsafe { hold(base, None) };
            assert_eq!(stopped(), 0, "given back once");
        }
    }

    #[test]
    fn the_title_steps_its_clock_there_and_stops_it_by_that_word() {
        for (rva, bytes) in KNOWN {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_aims(&[(STEP, CALLED.0 + 1, 0), (STOPPED, STOPS.0 + 2, 1)]);
    }

    #[test]
    fn the_clock_runs_unless_asked() {
        assert_eq!([None, Some(""), Some("0"), Some("1"), Some(" 1 ")].map(asked), [false, false, false, true, true]);
    }
}

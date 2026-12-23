// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::apart;

const SWITCH: &str = "COROQ_RECORDER_PLACE";

struct Moves {
    times: AtomicU64,
    us: AtomicU64,
    longest: AtomicU64,
}

static AWAY: Moves = Moves::new();
static BACK: Moves = Moves::new();

impl Moves {
    const fn new() -> Moves {
        Moves { times: AtomicU64::new(0), us: AtomicU64::new(0), longest: AtomicU64::new(0) }
    }

    fn note(&self, from: Instant) {
        let us = from.elapsed().as_micros() as u64;
        self.times.fetch_add(1, Relaxed);
        self.us.fetch_add(us, Relaxed);
        self.longest.fetch_max(us, Relaxed);
    }

    fn said(&self) -> String {
        let [times, us, longest] = [&self.times, &self.us, &self.longest].map(|count| count.load(Relaxed));
        format!("{times} times, {} us each, {longest} at most", us / times.max(1))
    }
}

pub(super) fn asked() -> usize {
    let asked = std::env::var(SWITCH).unwrap_or_default();
    let place = apart::asked_for(&asked);
    tracing::info!(
        %asked,
        "render phases: the recording threads run {} ({SWITCH}: other, the processors of the other L3 domain where there \
         are two; any, those of both; 0x..., these processors; off by default)",
        match place {
            0 => "where the title's other threads do".to_owned(),
            place => format!("on {place:#x}, and beside the title's other threads for the lighting"),
        }
    );
    place
}

pub(super) fn settle(place: usize, lighting: bool) {
    static TURNS: Turns = Turns::of(SWITCH);
    if place == 0 {
        return;
    }
    let away = !lighting && TURNS.on();
    let from = Instant::now();
    if apart::settle_on(if away { place } else { 0 }) {
        match (away, lighting) {
            (true, _) => AWAY.note(from),
            (_, true) => BACK.note(from),
            _ => {}
        }
    }
}

pub(super) fn log() {
    tracing::info!(
        "render phases: a recording thread left the title's processors ({SWITCH}) {}; the lighting brought it back {}",
        AWAY.said(),
        BACK.said()
    );
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, GetProcessAffinityMask, SetThreadAffinityMask,
    };

    use super::*;

    #[test]
    fn a_recording_thread_goes_apart_and_the_lighting_brings_it_back() {
        std::thread::spawn(|| {
            let (mut whole, mut pc) = (0, 0);
            assert_ne!(unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut whole, &mut pc) }, 0);
            let now = || unsafe {
                let mask = SetThreadAffinityMask(GetCurrentThread(), whole);
                SetThreadAffinityMask(GetCurrentThread(), mask);
                mask
            };
            settle(0, false);
            assert_eq!(now(), whole, "nothing asked for");
            let place = 1 << whole.trailing_zeros();
            let seen = [false, false, true, true, false, true].map(|lighting| {
                settle(place, lighting);
                now()
            });
            assert_eq!(seen, [place, place, whole, whole, place, whole]);
            assert_eq!([&AWAY, &BACK].map(|moves| moves.times.load(Relaxed)), [2, 2]);
        })
        .join()
        .unwrap();
    }
}

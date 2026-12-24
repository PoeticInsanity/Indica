// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::apart;

use crate::hooks::update_lead;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stand {
    place: usize,
    while_late: bool,
}

impl Stand {
    #[cfg(test)]
    pub(super) const BESIDE: Stand = Stand { place: 0, while_late: false };

    fn read(asked: &str) -> Stand {
        let while_late = asked.trim().eq_ignore_ascii_case("auto");
        Stand { place: apart::asked_for(if while_late { "other" } else { asked }), while_late }
    }

    pub(super) fn asked() -> Stand {
        let asked = std::env::var(SWITCH).unwrap_or_default();
        let stand = Stand::read(&asked);
        tracing::info!(
            %asked,
            "render phases: the recording threads run {} ({SWITCH}: other, the processors of the other L3 domain where \
             there are two; auto, there while the title's update is done after the render thread; any, those of both; \
             0x..., these processors; off by default)",
            match stand {
                Stand { place: 0, .. } => "where the title's other threads do".to_owned(),
                Stand { place, while_late } => format!(
                    "on {place:#x}{}, and beside the title's other threads for the lighting",
                    if while_late { " while the title's update is the last one done" } else { "" }
                ),
            }
        );
        stand
    }

    fn away(self, lighting: bool, late: bool) -> bool {
        !lighting && (late || !self.while_late)
    }

    pub(super) fn settle(self, lighting: bool) {
        static TURNS: Turns = Turns::of(SWITCH);
        if self.place == 0 {
            return;
        }
        let away = self.away(lighting, update_lead::is_late()) && TURNS.on();
        let from = Instant::now();
        if apart::settle_on(if away { self.place } else { 0 }) {
            match (away, lighting) {
                (true, _) => AWAY.note(from),
                (_, true) => BACK.note(from),
                _ => {}
            }
        }
    }

    pub(super) fn log(self) {
        if self.place == 0 {
            return;
        }
        tracing::info!(
            "render phases: a recording thread left the title's processors ({SWITCH}) {}; the lighting brought it back \
             {}; the title's update is {} ({:.2} ms before the render thread)",
            AWAY.said(),
            BACK.said(),
            if update_lead::is_late() { "late" } else { "on time" },
            f64::from(update_lead::mean_us()) / 1e3
        );
    }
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
            Stand::BESIDE.settle(false);
            assert_eq!(now(), whole, "nothing asked for");
            let place = 1 << whole.trailing_zeros();
            Stand { place, while_late: true }.settle(false);
            assert_eq!(now(), whole, "the update is not late");
            let seen = [false, false, true, true, false, true].map(|lighting| {
                Stand { place, while_late: false }.settle(lighting);
                now()
            });
            assert_eq!(seen, [place, place, whole, whole, place, whole]);
            assert_eq!([&AWAY, &BACK].map(|moves| moves.times.load(Relaxed)), [2, 2]);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_recording_thread_that_waits_for_a_late_update_stays_until_then_and_never_leaves_for_the_lighting() {
        assert_eq!([Stand::read(""), Stand::read("0")], [Stand::BESIDE; 2]);
        assert!(Stand::read(" AUTO ").while_late && !Stand::read("other").while_late);
        assert_eq!(Stand::read("auto").place, Stand::read("other").place);
        for (while_late, away) in [(false, [true, true]), (true, [false, true])] {
            let stand = Stand { place: 1, while_late };
            assert_eq!([false, true].map(|late| stand.away(false, late)), away);
            assert_eq!([false, true].map(|late| stand.away(true, late)), [false, false]);
        }
    }
}

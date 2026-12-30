// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::{apart, pairs};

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
enum Place {
    Beside,
    Apart(usize),
    TwoByTwo(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stand {
    place: Place,
    while_late: bool,
}

impl Stand {
    #[cfg(test)]
    pub(super) const BESIDE: Stand = Stand { place: Place::Beside, while_late: false };

    fn read(asked: &str, threads: usize, apart: impl Fn(&str) -> usize, pairs: impl Fn() -> usize) -> Stand {
        let of = |place: fn(usize) -> Place, mask: usize| if mask == 0 { Place::Beside } else { place(mask) };
        let two_by_two = || of(Place::TwoByTwo, pairs());
        let one_with_a_core_for_each = |mask: usize| {
            let processors = mask.count_ones() as usize;
            if (2 * threads..4 * threads).contains(&processors) { mask } else { 0 }
        };
        match asked.trim().to_ascii_lowercase().as_str() {
            "" => Stand { place: of(Place::Apart, one_with_a_core_for_each(apart("other"))), while_late: true },
            "pairs" => Stand { place: two_by_two(), while_late: false },
            "auto" => match of(Place::Apart, apart("other")) {
                Place::Beside => Stand { place: two_by_two(), while_late: true },
                place => Stand { place, while_late: true },
            },
            asked => Stand { place: of(Place::Apart, apart(asked)), while_late: false },
        }
    }

    pub(super) fn asked(threads: usize) -> Stand {
        let asked = std::env::var(SWITCH).unwrap_or_default();
        let stand = Stand::read(&asked, threads, apart::asked_for, || pairs::holding(threads));
        tracing::info!(
            %asked,
            "render phases: the recording threads run {} ({SWITCH}: other, the processors of the other L3 domain where \
             there are two; pairs, two by two on whole cores of the title's; auto, one or the other while the title's \
             update is done after the render thread; any, those of both domains; 0x..., these processors; 0, where the \
             title's other threads do; by default, as auto where there is one other domain, with a core for each \
             of them, as 0 elsewhere)",
            stand.told()
        );
        stand
    }

    fn told(self) -> String {
        let (mask, two_by_two) = match self.place {
            Place::Beside => return "where the title's other threads do".to_owned(),
            Place::Apart(mask) => (mask, ""),
            Place::TwoByTwo(mask) => (mask, "two by two "),
        };
        let late = if self.while_late { " while the title's update is the last one done" } else { "" };
        format!("{two_by_two}on {mask:#x}{late}, and beside the title's other threads for the lighting")
    }

    pub(super) fn processors(self) -> usize {
        match self.place {
            Place::Beside => 0,
            Place::Apart(mask) | Place::TwoByTwo(mask) => mask,
        }
    }

    fn away(self, lighting: bool, late: bool) -> bool {
        !lighting && (late || !self.while_late)
    }

    pub(super) fn settle(self, lighting: bool) {
        static TURNS: Turns = Turns::of(SWITCH);
        if self.place == Place::Beside {
            return;
        }
        let away = self.away(lighting, update_lead::is_late()) && TURNS.on();
        let from = Instant::now();
        if apart::settle_on(if away { self.processors() } else { 0 }) {
            match (away, lighting) {
                (true, _) => AWAY.note(from),
                (_, true) => BACK.note(from),
                _ => {}
            }
        }
    }

    pub(super) fn log(self) {
        if self.place == Place::Beside {
            return;
        }
        tracing::info!(
            "render phases: a recording thread left the title's other threads ({SWITCH}) {}; the lighting brought it \
             back {}; the title's update is {} ({:.2} ms before the render thread)",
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
            let first = 1 << whole.trailing_zeros();
            let place = Place::Apart(first);
            Stand { place, while_late: true }.settle(false);
            assert_eq!(now(), whole, "the update is not late");
            let seen = [false, false, true, true, false, true].map(|lighting| {
                Stand { place, while_late: false }.settle(lighting);
                now()
            });
            assert_eq!(seen, [first, first, whole, whole, first, whole]);
            assert_eq!([&AWAY, &BACK].map(|moves| moves.times.load(Relaxed)), [2, 2]);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_recording_thread_that_waits_for_a_late_update_stays_until_then_and_never_leaves_for_the_lighting() {
        for (while_late, away) in [(false, [true, true]), (true, [false, true])] {
            let stand = Stand { place: Place::Apart(1), while_late };
            assert_eq!([false, true].map(|late| stand.away(false, late)), away);
            assert_eq!([false, true].map(|late| stand.away(true, late)), [false, false]);
        }
    }

    #[test]
    fn the_place_is_read_from_the_switch_and_from_the_processor() {
        let read = |other: usize, pairs: usize| {
            move |asked: &str| Stand::read(asked, 8, |asked| if asked == "other" { other } else { 0 }, || pairs)
        };
        let stand = |place, while_late| Stand { place, while_late };
        let two_domains = read(0xFF_0000, 0xFF00);
        assert_eq!(["", "0", "off"].map(|asked| two_domains(asked).place), [Place::Beside; 3]);
        assert_eq!(two_domains("other"), stand(Place::Apart(0xFF_0000), false));
        assert_eq!(two_domains(" AUTO "), stand(Place::Apart(0xFF_0000), true));
        assert_eq!(two_domains("Pairs"), stand(Place::TwoByTwo(0xFF00), false));
        let one_domain = read(0, 0xFF00);
        assert_eq!(one_domain("other"), Stand::BESIDE);
        assert_eq!(one_domain("auto"), stand(Place::TwoByTwo(0xFF00), true));
        assert_eq!(["auto", "pairs"].map(|asked| read(0, 0)(asked).place), [Place::Beside; 2]);
        let told = "two by two on 0xff00 while the title's update is the last one done, and beside the title's other \
                    threads for the lighting";
        assert_eq!(one_domain("auto").told(), told);
        assert_eq!(Stand::BESIDE.told(), "where the title's other threads do");
    }

    #[test]
    fn unasked_they_go_apart_only_where_one_other_domain_has_a_core_for_each_of_them() {
        let place = |asked: &str, threads: usize, other: usize| {
            let stand = Stand::read(asked, threads, |asked| if asked == "other" { other } else { 0 }, || 0xFF00);
            assert!(stand.place == Place::Beside || stand.while_late);
            stand.place
        };
        let (eight_cores, six_cores) = (0xFFFF_0000, 0xFF_F000);
        assert_eq!(place("", 8, eight_cores), Place::Apart(eight_cores));
        assert_eq!([" 0 ", "Off"].map(|asked| place(asked, 8, eight_cores)), [Place::Beside; 2], "as before");
        assert_eq!([place("", 8, six_cores), place("", 6, six_cores)], [Place::Beside, Place::Apart(six_cores)]);
        assert_eq!(place("", 8, 0), Place::Beside, "one domain: two by two only where it is asked for");
        let two_more_domains = 0xFFFF_FFFF_0000;
        assert_eq!(place("", 8, two_more_domains), Place::Beside, "never tried");
        assert_eq!(place("auto", 8, two_more_domains), Place::Apart(two_more_domains));
        assert_eq!(place("auto", 8, 0), Place::TwoByTwo(0xFF00));
    }
}

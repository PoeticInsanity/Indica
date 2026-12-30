// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::sleep_guard;

pub(super) const WORTH_US: u64 = 3_000;
const IMAGES: u64 = 64;
const AT_PERCENT: u64 = 103;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = sleep_guard::on_by(std::env::var("COROQ_REFLEX_SLEEP_WORTH").ok().as_deref());
        tracing::info!(
            on,
            "Reflex: whether the automatic pause weighs the driver's sleep: one of {} ms or more on average stays, and \
             the frame cap keeps a shorter one only where the images reach it on average (COROQ_REFLEX_SLEEP_WORTH=0: \
             the length does not count, and one image that waits for the cap is enough)",
            WORTH_US / 1_000
        );
        on
    })
}

pub(super) struct Rate {
    mean_us: u64,
}

impl Rate {
    pub(super) const fn new() -> Self {
        Self { mean_us: 0 }
    }

    pub(super) fn reaches(&mut self, frame_us: u64, limit_us: u64) -> bool {
        if frame_us == 0 || limit_us == 0 {
            return true;
        }
        let us = frame_us.min(2 * limit_us);
        self.mean_us = if self.mean_us == 0 { us } else { (self.mean_us * (IMAGES - 1) + us) / IMAGES };
        self.mean_us * 100 <= limit_us * AT_PERCENT
    }
}

#[cfg(test)]
mod tests {
    use super::super::cpu_bound::{BUSY_FRAMES, CALM_FRAMES, Change, CpuBound, Keeps, Load};
    use super::*;

    const LIMIT_US: u64 = 16_667;
    const UNEVEN: [(u64, u64); 10] = [
        (18_700, 2_600),
        (18_700, 1_900),
        (21_900, 0),
        (18_700, 3_400),
        (18_800, 700),
        (22_800, 0),
        (17_400, 4_100),
        (18_700, 1_200),
        (20_300, 0),
        (17_000, 5_200),
    ];

    #[derive(Clone, Copy)]
    struct Image {
        frame_us: u64,
        paced_us: u64,
        slept_us: u64,
        busy: u64,
    }

    struct Played {
        changes: Vec<(usize, Change)>,
        asleep: usize,
        state: CpuBound,
    }

    fn played(images: usize, on: bool, limit_us: u64, of: impl Fn(usize, bool) -> Image) -> Played {
        let (mut rate, mut state) = (Rate::new(), CpuBound::new());
        let (mut changes, mut asleep) = (Vec::new(), 0);
        for n in 0..images {
            let sleeps = state.without.is_none();
            asleep += usize::from(sleeps);
            let Image { frame_us, paced_us, slept_us, busy } = of(n, sleeps);
            let load = Load {
                gpu_wait_us: 0,
                present_us: 400,
                paced_us,
                capped: !on || rate.reaches(frame_us, limit_us),
                useful_us: if on && sleeps { slept_us } else { 0 },
                frame_us: 0,
                limit_us,
                slept_us,
                queued: None,
                between: false,
            };
            changes.extend(state.frame(load, Some(busy), false).map(|change| (n, change)));
        }
        Played { changes, asleep, state }
    }

    fn native_city(n: usize, sleeps: bool) -> Image {
        let (frame_us, paced_us) = UNEVEN[n % UNEVEN.len()];
        Image { frame_us, paced_us, slept_us: [0, 2_900, 600, 4_100][n % 4], busy: if sleeps { 82 } else { 87 } }
    }

    fn upscaled_city(n: usize, sleeps: bool) -> Image {
        let slept_us = [8_100, 10_400, 9_300, 7_600][n % 4];
        Image { frame_us: 21_970, paced_us: 0, slept_us, busy: if !sleeps { 97 } else if n % 400 < 200 { 85 } else { 89 } }
    }

    #[test]
    fn uneven_images_under_the_cap_go_without_a_short_sleep_though_most_wait_for_the_clock() {
        let mean = UNEVEN.iter().map(|(us, _)| us).sum::<u64>() / UNEVEN.len() as u64;
        assert!((19_200..19_400).contains(&mean) && UNEVEN.iter().filter(|(_, paced)| *paced >= 500).count() == 7);
        let former = played(5_000, false, LIMIT_US, native_city);
        assert_eq!((former.changes, former.asleep), (Vec::new(), 5_000));
        let new = played(5_000, true, LIMIT_US, native_city);
        assert!(matches!(new.changes[..], [(n, Change::Begins)] if n < 2 * CALM_FRAMES as usize), "{:?}", new.changes);
        assert!(new.asleep <= 2 * CALM_FRAMES as usize, "{}", new.asleep);
    }

    #[test]
    fn a_long_sleep_stays_though_it_leaves_the_card_idle_time() {
        for limit_us in [0, LIMIT_US] {
            let former = played(5_000, false, limit_us, upscaled_city);
            assert!(former.changes.len() >= 6 && former.asleep < 4_900, "{:?}", former.changes);
            let new = played(5_000, true, limit_us, upscaled_city);
            assert_eq!((new.changes, new.asleep), (Vec::new(), 5_000));
            assert!(new.state.kept[Keeps::Worth as usize] > 1_000);
        }
    }

    #[test]
    fn a_long_sleep_that_gets_short_goes_and_a_card_at_its_limit_gets_it_back() {
        let scene = |n: usize, sleeps| match n {
            0..1_000 => upscaled_city(n, sleeps),
            1_000..2_000 => native_city(n, sleeps),
            _ => Image { slept_us: 0, busy: 99, ..upscaled_city(n, sleeps) },
        };
        let changes = played(3_000, true, LIMIT_US, scene).changes;
        let [(left, Change::Begins), (back, Change::Ends(Keeps::GpuBusy))] = changes[..] else { panic!("{changes:?}") };
        assert!((1_000..1_000 + 3 * CALM_FRAMES as usize).contains(&left), "{left}");
        assert_eq!(back, 1_999 + BUSY_FRAMES as usize);
    }

    #[test]
    fn a_cap_the_images_reach_keeps_even_a_short_sleep() {
        let held = |n: usize, _| {
            let late = n % 9 == 4;
            let (frame_us, paced_us) = if late { (19_000, 0) } else { (16_600, 3_000) };
            Image { frame_us, paced_us, slept_us: 1_000, busy: 70 }
        };
        assert_eq!(played(5_000, true, LIMIT_US, held).changes, []);
        let slower = |_, _| Image { frame_us: 33_333, paced_us: 9_000, slept_us: 1_000, busy: 45 };
        assert_eq!(played(5_000, true, 33_333, slower).changes, []);
    }

    #[test]
    fn the_sleep_is_back_once_the_images_reach_the_cap_and_leaves_again_after() {
        let scene = |n: usize, sleeps| match n {
            1_000..2_000 => Image { frame_us: 16_667, paced_us: 3_000, slept_us: 1_000, busy: 72 },
            _ => native_city(n, sleeps),
        };
        let changes = played(3_000, true, LIMIT_US, scene).changes;
        let [(_, Change::Begins), (back, Change::Ends(Keeps::Cap)), (left, Change::Begins)] = changes[..] else {
            panic!("{changes:?}")
        };
        assert!((1_000..1_200).contains(&back) && (2_000..2_100).contains(&left), "{back} {left}");
    }

    #[test]
    fn an_unknown_time_or_no_cap_counts_every_wait() {
        let mut rate = Rate::new();
        assert!(rate.reaches(0, LIMIT_US) && rate.reaches(25_000, 0));
        assert_eq!(rate.mean_us, 0);
        assert!(!rate.reaches(25_000, LIMIT_US));
        assert!((0..400).any(|_| rate.reaches(LIMIT_US, LIMIT_US)));
        let before = rate.mean_us;
        rate.reaches(5_000_000, LIMIT_US);
        assert!(rate.mean_us < before + LIMIT_US / IMAGES + 2);
    }
}

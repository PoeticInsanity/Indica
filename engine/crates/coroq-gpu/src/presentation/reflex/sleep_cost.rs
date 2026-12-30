// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::cpu_bound::Load;

pub(super) const SETTLE_FRAMES: u32 = 32;
pub(super) const WINDOW_FRAMES: u32 = 64;
pub(super) const REST_FIRST: u32 = 600;
pub(super) const REST_MOST: u32 = 4_800;
const CLEAR_WINDOWS: u32 = 4;
const IDLE_PERCENT: u64 = 10;
const LIMIT_PERCENT: u64 = 103;
const LONGEST_US: u64 = 100_000;
const SPARE_US: u64 = 500;
const BLOCKED_US: u64 = 1_000;
const SMOOTHED: u64 = 16;

fn on_by(value: Option<&str>, every_list: bool) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => every_list,
    }
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_by(std::env::var("COROQ_REFLEX_SLEEP_COST").ok().as_deref(), super::min_queue::on());
        tracing::info!(
            on,
            "Reflex: whether the low latency mode also pauses for a while where the driver's sleep leaves the card \
             without work for a tenth of the time (COROQ_REFLEX_SLEEP_COST: 1 on, 0 off; unset, on with \
             COROQ_REFLEX_MIN_QUEUE=1 alone)"
        );
        on
    })
}

fn smoothed(mean: u64, sample: u64, most: u64) -> u64 {
    (mean * (SMOOTHED - 1) + sample.min(2 * most)) / SMOOTHED
}

#[derive(Clone, Copy, Debug)]
struct Sums {
    frames: u32,
    us: u64,
    idle_us: u64,
    paced_us: u64,
    slept_us: u64,
}

impl Sums {
    const NONE: Self = Self { frames: 0, us: 0, idle_us: 0, paced_us: 0, slept_us: 0 };
}

#[derive(Debug)]
pub(super) struct SleepCost {
    settled: u32,
    sums: Sums,
    clear: u32,
    next: u32,
    left: u32,
    hold_off: u32,
    cost_us: u64,
    spare_us: u64,
    blocked_us: u64,
    pub(super) rests: u32,
}

impl SleepCost {
    pub(super) const fn new() -> Self {
        Self {
            settled: 0,
            sums: Sums::NONE,
            clear: 0,
            next: REST_FIRST,
            left: 0,
            hold_off: 0,
            cost_us: 0,
            spare_us: 0,
            blocked_us: 0,
            rests: 0,
        }
    }

    pub(super) const fn left(&self) -> u32 {
        self.left
    }

    pub(super) fn restart(&mut self) {
        self.settled = 0;
        self.sums = Sums::NONE;
        self.left = 0;
    }

    pub(super) fn asleep(&mut self, load: Load, busy: u64) -> Option<u64> {
        if load.frame_us == 0 {
            return None;
        }
        if self.hold_off > 0 {
            self.hold_off -= 1;
            return None;
        }
        self.settled = self.settled.saturating_add(1);
        if self.settled <= SETTLE_FRAMES || load.frame_us > LONGEST_US {
            return None;
        }
        self.sums.frames += 1;
        self.sums.us += load.frame_us;
        self.sums.idle_us += load.frame_us * (100 - busy.min(100)) / 100;
        self.sums.paced_us += load.paced_us;
        self.sums.slept_us += load.slept_us;
        if self.sums.frames < WINDOW_FRAMES {
            return None;
        }
        let Sums { frames, us, idle_us, paced_us, slept_us } = std::mem::replace(&mut self.sums, Sums::NONE);
        let idle_us = idle_us.saturating_sub(paced_us).min(slept_us);
        let at_the_limit = us * 100 <= load.limit_us * u64::from(frames) * LIMIT_PERCENT;
        if at_the_limit || idle_us * 100 < us * IDLE_PERCENT {
            self.clear += 1;
            if self.clear >= CLEAR_WINDOWS {
                self.next = REST_FIRST;
            }
            return None;
        }
        self.clear = 0;
        self.cost_us = idle_us / u64::from(frames);
        Some(self.cost_us)
    }

    pub(super) fn rest(&mut self) {
        self.left = self.next;
        self.next = (self.next * 2).min(REST_MOST);
        self.spare_us = 0;
        self.blocked_us = 0;
        self.rests += 1;
    }

    pub(super) fn rests(&mut self, load: Load) -> bool {
        if self.left == 0 {
            return false;
        }
        self.left -= 1;
        let enough = self.cost_us + SPARE_US;
        self.spare_us = smoothed(self.spare_us, load.paced_us, enough);
        self.blocked_us = smoothed(self.blocked_us, load.present_us, BLOCKED_US);
        if self.blocked_us >= BLOCKED_US {
            self.hold_off = self.next;
            self.left = 0;
        } else if self.spare_us >= enough {
            self.left = 0;
        }
        self.left > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Load = Load {
        gpu_wait_us: 0,
        present_us: 300,
        paced_us: 0,
        capped: true,
        useful_us: 0,
        frame_us: 16_800,
        limit_us: 0,
        slept_us: 7_000,
        queued: None,
        between: false,
    };

    fn settled() -> SleepCost {
        let mut cost = SleepCost::new();
        assert!((0..SETTLE_FRAMES).all(|_| cost.asleep(FRAME, 0).is_none()));
        cost
    }

    fn found(cost: &mut SleepCost, load: Load, busy: u64, most: u32) -> Option<(u32, u64)> {
        (1..=most).find_map(|n| cost.asleep(load, busy).map(|us| (n, us)))
    }

    fn window(load: Load, busy: u64) -> Option<u64> {
        found(&mut settled(), load, busy, WINDOW_FRAMES).map(|(_, us)| us)
    }

    fn rested(cost: &mut SleepCost, load: Load) -> u32 {
        cost.restart();
        cost.rest();
        (1..).find(|_| !cost.rests(load)).unwrap()
    }

    #[test]
    fn it_rests_only_beside_a_sleep_that_counts_every_list_unless_told() {
        for (value, every_list, on) in [
            (None, false, false),
            (None, true, true),
            (Some(""), false, false),
            (Some(""), true, true),
            (Some(" 1 "), false, true),
            (Some(" 0 "), true, false),
        ] {
            assert_eq!(on_by(value, every_list), on, "{value:?}, every list {every_list}");
        }
    }

    #[test]
    fn a_tenth_of_the_time_without_work_is_a_cost() {
        assert_eq!(window(FRAME, 86), Some(2_352));
        assert_eq!(window(FRAME, 90), Some(1_680));
        assert_eq!(window(FRAME, 91), None);
        assert_eq!(window(FRAME, 100), None);
    }

    #[test]
    fn what_the_limit_holds_is_not_the_sleep_s_doing() {
        let limited = Load { limit_us: 16_667, ..FRAME };
        assert_eq!(window(limited, 80), None);
        assert_eq!(window(Load { frame_us: 17_100, ..limited }, 80), None);
        assert_eq!(window(Load { frame_us: 18_300, ..limited }, 86), Some(2_562));
        assert_eq!(window(Load { frame_us: 18_300, paced_us: 900, ..limited }, 86), None);
    }

    #[test]
    fn a_sleep_costs_at_most_what_it_lasted() {
        assert_eq!(window(Load { slept_us: 0, ..FRAME }, 40), None);
        assert_eq!(window(Load { slept_us: 1_600, ..FRAME }, 70), None);
        assert_eq!(window(Load { slept_us: 1_700, ..FRAME }, 70), Some(1_700));
    }

    #[test]
    fn one_long_frame_or_no_figure_is_no_cost() {
        let mut cost = settled();
        for n in 0..10 * WINDOW_FRAMES {
            let (load, busy) = if n % 50 == 7 { (Load { frame_us: 400_000, ..FRAME }, 5) } else { (FRAME, 96) };
            assert_eq!(cost.asleep(load, busy), None);
        }
        assert_eq!(found(&mut SleepCost::new(), Load { frame_us: 0, ..FRAME }, 10, 1_000), None);
    }

    #[test]
    fn the_first_images_of_a_sleep_do_not_count() {
        let mut cost = SleepCost::new();
        assert_eq!(found(&mut cost, FRAME, 86, 1_000), Some((SETTLE_FRAMES + WINDOW_FRAMES, 2_352)));
        cost.restart();
        assert_eq!(found(&mut cost, FRAME, 86, 1_000), Some((SETTLE_FRAMES + WINDOW_FRAMES, 2_352)));
    }

    #[test]
    fn each_rest_is_twice_as_long_until_the_sleep_costs_nothing() {
        let mut cost = SleepCost::new();
        let next = |cost: &mut SleepCost| {
            assert!(found(cost, FRAME, 86, 1_000).is_some());
            rested(cost, FRAME)
        };
        let rests: Vec<u32> = (0..5).map(|_| next(&mut cost)).collect();
        assert_eq!(rests, [REST_FIRST, 1_200, 2_400, REST_MOST, REST_MOST]);
        assert_eq!(cost.rests, 5);
        cost.restart();
        assert_eq!(found(&mut cost, FRAME, 97, SETTLE_FRAMES + CLEAR_WINDOWS * WINDOW_FRAMES), None);
        assert_eq!(next(&mut cost), REST_FIRST);
    }

    #[test]
    fn a_limit_that_leaves_more_than_the_sleep_costs_ends_the_rest() {
        let slow = Load { frame_us: 18_300, limit_us: 16_667, ..FRAME };
        let at = |paced_us| Load { frame_us: 16_667, limit_us: 16_667, paced_us, ..FRAME };
        let begun = || {
            let mut cost = settled();
            assert_eq!(found(&mut cost, slow, 86, WINDOW_FRAMES), Some((WINDOW_FRAMES, 2_562)));
            cost
        };
        assert_eq!(rested(&mut begun(), at(1_800)), REST_FIRST);
        let mut cost = begun();
        let ended = rested(&mut cost, at(4_500));
        assert!((10..40).contains(&ended), "{ended}");
        cost.restart();
        assert_eq!(found(&mut cost, slow, 86, 1_000), Some((SETTLE_FRAMES + WINDOW_FRAMES, 2_562)));
        let mut cost = begun();
        cost.rest();
        assert!((0..500).all(|n| cost.rests(at(if n % 40 == 0 { 200_000 } else { 0 }))));
    }

    #[test]
    fn a_screen_that_holds_the_presents_ends_the_rest_and_the_next_one_waits() {
        let mut cost = SleepCost::new();
        assert!(found(&mut cost, FRAME, 70, 1_000).is_some());
        for wait in [1_200, 2_400, REST_MOST, REST_MOST] {
            let ended = rested(&mut cost, Load { present_us: 5_000, ..FRAME });
            assert!((5..20).contains(&ended), "{ended}");
            cost.restart();
            assert_eq!(found(&mut cost, FRAME, 70, 10_000).unwrap().0, wait + SETTLE_FRAMES + WINDOW_FRAMES);
        }
        cost.rest();
        assert!((0..500).all(|n| cost.rests(Load { present_us: if n % 40 == 0 { 90_000 } else { 400 }, ..FRAME })));
    }
}

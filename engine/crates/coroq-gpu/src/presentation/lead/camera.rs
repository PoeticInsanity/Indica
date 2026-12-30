// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::OnceLock;

use super::lately::Lately;
use crate::diag::turns::Turns;

pub(super) const SWITCH: &str = "COROQ_TICK_PACE_CAMERA";
const MISSES: usize = 40;
const ENOUGH: usize = 8;
const LATE_ONE_IN: usize = 20;
const FIRST_MARGIN_US: i64 = 2_500;
const MARGINS_US: [i64; 2] = [500, 8_000];
pub(super) const SOONER_US: i64 = 12_000;
const SOONER_AT_MOST_MS: i64 = 25;
const CHANGES_BY_US: i64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sum {
    images: i64,
    in_time: i64,
    ahead_us: i64,
    ticks: i64,
    sooner_us: i64,
}

impl Sum {
    pub(super) const NONE: Sum = Sum { images: 0, in_time: 0, ahead_us: 0, ticks: 0, sooner_us: 0 };

    pub(super) fn and(&mut self, other: Sum) {
        self.images += other.images;
        self.in_time += other.in_time;
        self.ahead_us += other.ahead_us;
        self.ticks += other.ticks;
        self.sooner_us += other.sooner_us;
    }

    pub(super) fn said(&self, [margin, again]: [i64; 2]) -> Option<String> {
        let ms = |us: i64, of: i64| us as f64 / 1e3 / of.max(1) as f64;
        (self.images > 0 && self.ticks > 0).then(|| {
            format!(
                "the camera of the next image was chosen {} times of {} before the card had ended the one before, {:.1} ms \
                 before on average; a game tick began {:.1} ms sooner for it, to have it {:.1} ms before, {:.1} ms of them to \
                 place the image in the middle again",
                self.in_time,
                self.images,
                ms(self.ahead_us, self.images),
                ms(self.sooner_us, self.ticks),
                ms(margin, 1),
                ms(again, 1),
            )
        })
    }
}

#[derive(Debug)]
pub(super) struct Camera {
    most: i64,
    sooner: i64,
    after: Lately,
    again: i64,
    misses: VecDeque<i64>,
    missed: i64,
    sum: Sum,
}

impl Camera {
    pub(super) const fn new() -> Self {
        Self {
            most: 0,
            sooner: 0,
            after: Lately::new(),
            again: 0,
            misses: VecDeque::new(),
            missed: FIRST_MARGIN_US,
            sum: Sum::NONE,
        }
    }

    pub(super) fn follows(&mut self, most: i64, again: i64) {
        (self.most, self.again) = (most, again);
        self.sooner = self.sooner.min(most);
    }

    pub(super) fn chosen(&mut self, after: i64) {
        self.after.add(after);
    }

    pub(super) fn margins(&self) -> [i64; 2] {
        [(self.missed + self.again).clamp(MARGINS_US[0], MARGINS_US[1]), self.again]
    }

    pub(super) fn is_followed(&self) -> bool {
        self.most > 0
    }

    pub(super) fn sooner(&self) -> i64 {
        self.sooner
    }

    pub(super) fn begins(&mut self, at: i64, starts: Option<i64>, ended: Option<i64>) -> Option<i64> {
        let latest = ended? - self.after.mean()?;
        if let Some(starts) = starts.filter(|_| self.most > 0) {
            self.sum.ticks += 1;
            self.sum.sooner_us += self.sooner;
            let [margin, _] = self.margins();
            let wanted = starts - (latest - margin);
            let wanted = if wanted > self.most + margin { 0 } else { wanted.clamp(0, self.most) };
            self.sooner = wanted.clamp(self.sooner - CHANGES_BY_US, self.sooner + CHANGES_BY_US);
        }
        Some(latest - at)
    }

    pub(super) fn was(&mut self, ahead: i64, said: i64) {
        self.sum.images += 1;
        self.sum.in_time += i64::from(ahead >= 0);
        self.sum.ahead_us += ahead;
        if ahead - said < -MARGINS_US[1] {
            return;
        }
        if self.misses.len() == MISSES {
            self.misses.pop_front();
        }
        self.misses.push_back(ahead - said);
        if self.misses.len() >= ENOUGH {
            let mut misses: Vec<i64> = self.misses.iter().copied().collect();
            misses.sort_unstable();
            self.missed = -misses[(misses.len() / LATE_ONE_IN).saturating_sub(1)];
        }
    }

    pub(super) fn takes_its_sum(&mut self) -> Sum {
        std::mem::replace(&mut self.sum, Sum::NONE)
    }
}

pub(super) fn less_soon(sooner: i64) -> i64 {
    (sooner - CHANGES_BY_US).max(0)
}

fn sooner_by(value: Option<&str>) -> i64 {
    match value.and_then(|value| value.trim().parse::<i64>().ok()) {
        Some(0) => 0,
        Some(ms @ 2..=SOONER_AT_MOST_MS) => ms * 1_000,
        _ => SOONER_US,
    }
}

pub(super) fn sooner_at_most() -> i64 {
    static ASKED: OnceLock<i64> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let most = *ASKED.get_or_init(|| {
        let most = sooner_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            "low latency: a game tick {} ({SWITCH}: the most ms it begins sooner by, {} if not said, 0 never)",
            if most > 0 {
                "begins sooner where the image in the middle goes to the next camera, to have chosen it in time"
            } else {
                "never begins sooner for the image in the middle to have the next camera"
            },
            SOONER_US / 1_000
        );
        most
    });
    if TURNS.on() { most } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATEST: i64 = 1_000_000;

    fn camera(most: i64) -> Camera {
        let mut camera = Camera::new();
        camera.chosen(10_000);
        camera.follows(most, 1_500);
        camera
    }

    fn after(camera: &mut Camera, ticks: usize, late: i64) -> i64 {
        let latest = LATEST - 10_000;
        (0..ticks).for_each(|_| _ = camera.begins(0, Some(latest + late), Some(LATEST)));
        camera.sooner()
    }

    #[test]
    fn a_tick_begins_sooner_by_what_the_camera_is_late_and_its_margin_a_little_more_each_time() {
        let mut camera = camera(8_000);
        assert_eq!(camera.margins(), [4_000, 1_500]);
        assert_eq!([after(&mut camera, 1, 1_000), after(&mut camera, 1, 1_000)], [500, 1_000]);
        assert_eq!(after(&mut camera, 20, 1_000), 5_000);
        assert_eq!(after(&mut camera, 20, 7_000), 8_000, "no more than the most");
        assert_eq!([after(&mut camera, 1, -9_000), after(&mut camera, 20, -9_000)], [7_500, 0], "in time without it");
        assert_eq!(
            [after(&mut camera, 20, 7_900), after(&mut camera, 1, 8_100)],
            [8_000, 7_500],
            "not where most would still be late"
        );
        assert_eq!(after(&mut camera, 20, 8_100), 0);
    }

    #[test]
    fn it_comes_back_a_little_each_time_where_the_mouse_tells_the_camera() {
        let mut camera = camera(8_000);
        assert_eq!(after(&mut camera, 20, 7_000), 8_000);
        let mut last = camera.sooner();
        let mut ticks = 0;
        while camera.sooner() > 0 {
            camera.follows(less_soon(camera.sooner()), 1_500);
            let now = after(&mut camera, 1, 7_000);
            assert!((1..=1_000).contains(&(last - now)), "{last} then {now}");
            (last, ticks) = (now, ticks + 1);
        }
        assert!((8..=16).contains(&ticks), "{ticks}");
        camera.follows(less_soon(0), 1_500);
        assert_eq!([camera.is_followed(), after(&mut camera, 5, 7_000) > 0], [false; 2]);
    }

    #[test]
    fn it_stops_at_once_where_none_is_shown() {
        let mut camera = camera(8_000);
        assert_eq!(after(&mut camera, 20, 1_000), 5_000);
        camera.follows(0, 1_500);
        assert_eq!([camera.sooner(), after(&mut camera, 20, 1_000)], [0, 0]);
        assert_eq!(camera.begins(960_000, None, Some(LATEST)), Some(30_000), "how long before is said all the same");
        assert_eq!([camera.begins(0, Some(0), None), Camera::new().begins(0, Some(0), Some(LATEST))], [None; 2]);
    }

    #[test]
    fn the_margin_is_what_one_image_in_twenty_misses_by_and_the_time_to_place_the_other_again() {
        let mut camera = camera(8_000);
        let mut after = |misses: &[i64]| {
            misses.iter().for_each(|&miss| camera.was(4_000 + miss, 4_000));
            camera.margins()[0]
        };
        assert_eq!(after(&[-3_000; 7]), 4_000, "too few to say");
        assert_eq!(after(&[-3_000]), 4_500);
        assert_eq!(after(&[0; 40]), 1_500);
        assert_eq!(after(&[-90_000; 9]), 1_500, "nothing would have had these in time");
        assert_eq!(after(&[-2_000]), 1_500, "one in forty");
        assert_eq!(after(&[-3_000]), 3_500);
        assert_eq!(after(&[5_000; 40]), 500);
        assert_eq!(after(&[-7_900; 2]), 8_000);
    }

    #[test]
    fn it_says_how_often_the_camera_was_in_time() {
        let mut camera = camera(8_000);
        assert_eq!(camera.takes_its_sum().said([4_000, 1_500]), None);
        (0..3).for_each(|_| _ = camera.begins(0, Some(LATEST), Some(LATEST)));
        for ahead in [2_000, 0, -500] {
            camera.was(ahead, 0);
        }
        let mut sum = Sum::NONE;
        sum.and(camera.takes_its_sum());
        let said = sum.said(camera.margins()).unwrap();
        assert!(
            said.starts_with("the camera of the next image was chosen 2 times of 3 before the card had ended"),
            "{said}"
        );
        assert!(
            said.contains("0.5 ms before on average; a game tick began 0.0 ms sooner for it, to have it 4.0 ms before"),
            "{said}"
        );
        assert!(said.ends_with("1.5 ms of them to place the image in the middle again"), "{said}");
        assert_eq!(camera.takes_its_sum(), Sum::NONE);
    }

    #[test]
    fn it_is_on_unless_told_and_the_most_is_said_in_ms() {
        assert_eq!([None, Some(""), Some("1"), Some("on")].map(sooner_by), [SOONER_US; 4]);
        assert_eq!(
            [Some("0"), Some(" 10 "), Some("2"), Some("25"), Some("26")].map(sooner_by),
            [0, 10_000, 2_000, 25_000, SOONER_US]
        );
    }
}

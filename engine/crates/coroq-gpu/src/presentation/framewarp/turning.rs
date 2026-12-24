// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::RangeInclusive;

use super::input::{Input, MouseAnchor};
use super::pose::tests::yaw_view;
use super::pose::{Conditioning, Motion, Stamp};

const FROM_US: f64 = 1_000_000.0;
const IMAGES: u32 = 60;

#[derive(Clone, Copy, Debug)]
struct Turning {
    alike: bool,
    by_mouse: bool,
    title_fps: f64,
    pictures: u32,
    degrees_a_second: f64,
    first_shown_ms: f64,
    later_each_ms: f64,
    later_from: Option<(u32, f64)>,
    taken_before_ms: f64,
    uneven: f64,
    by_counts: bool,
    starts_at: Option<u32>,
    stops_at: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    image: u32,
    own: f64,
    shown: f64,
    hand: f64,
}

impl Turning {
    fn of(alike: bool, by_mouse: bool, title_fps: f64, pictures: u32, degrees_a_second: f64, first_shown_ms: f64) -> Self {
        Self {
            alike,
            by_mouse,
            title_fps,
            pictures,
            degrees_a_second,
            first_shown_ms,
            later_each_ms: 0.0,
            later_from: None,
            taken_before_ms: 6.0,
            uneven: 0.0,
            by_counts: false,
            starts_at: None,
            stops_at: None,
        }
    }

    fn seen(&self) -> Vec<Seen> {
        let every = 1e6 / self.title_fps;
        let gain = if self.by_counts { 0.001_5 } else { 0.000_02 };
        let noise = |n: u32, of: u32| {
            let mixed = (n.wrapping_mul(2_654_435_761) ^ of.wrapping_mul(40_503)).wrapping_mul(2_246_822_519);
            (f64::from(mixed >> 16) / 65_535.0 - 0.5) * self.uneven
        };
        let recorded = |n: u32| FROM_US + (f64::from(n) + noise(n, 1)) * every;
        let took = |n: u32| recorded(n) - self.taken_before_ms * 1e3;
        let start = self.starts_at.map_or(0.0, |n| recorded(n) + 0.3 * every);
        let stop = self.stops_at.map_or(f64::MAX, |n| recorded(n) + 0.4 * every);
        let hand = |us: f64| self.degrees_a_second.to_radians() * (us.clamp(start, stop) - start) / 1e6;
        let counts = |us: f64| (hand(us) / gain).floor() as i32;
        let camera = |n: u32| if self.by_counts { f64::from(counts(took(n))) * gain } else { hand(took(n)) };
        let input = |us: f64, image: u32| {
            let last = took((image..).take_while(|&n| n == image || took(n) <= us).last().unwrap_or(image));
            let input = Input { time_us: us as u64, mouse_us: us.min(stop) as u64 - 500, stick_age_us: 1_000, gameplay: true, ..Input::default() };
            if self.by_mouse {
                let anchor = MouseAnchor { time_us: last as u64, counts: [counts(last), 0], epoch: 1, gain: [gain; 2] };
                Input { mouse: [counts(us), 0], anchor, ..input }
            } else {
                Input { stick: [if us > start && us < stop { 0.9 } else { 0.0 }, 0.0], ..input }
            }
        };
        let stamp = |n: u32| Stamp { view: yaw_view(camera(n)), input: input(recorded(n), n) };
        let mut omega = [0.0; 2];
        let mut conditioning = Conditioning::default();
        let mut seen = Vec::new();
        let mut last = 0.0f64;
        for n in 1..=IMAGES {
            let motion = Motion::new(stamp(n - 1), stamp(n), &mut omega, n == 1).alike(self.alike);
            conditioning.begin_frame(&motion);
            for nth in 1..=self.pictures {
                let part = f64::from(nth) / f64::from(self.pictures);
                let more = self.later_from.map_or(0.0, |(image, more)| if n >= image { more } else { 0.0 });
                let waited = self.first_shown_ms + more + self.later_each_ms * (f64::from(n) + part);
                let within = (f64::from(nth - 1) + noise(n, nth + 1)) / f64::from(self.pictures);
                let now = FROM_US + waited * 1e3 + (f64::from(n) + within) * every;
                let now = now.max(last + 0.2 * every / f64::from(self.pictures));
                last = now;
                let kept = nth == self.pictures;
                let turned = motion.predict(input(now, n), part, true, [2560, 1440], &mut conditioning, kept);
                let own = (camera(n - 1) + (camera(n) - camera(n - 1)) * part).to_degrees();
                seen.push(Seen { image: n, own, shown: own + turned.yaw_deg, hand: hand(now).to_degrees() });
            }
        }
        seen
    }

    fn steps(&self, from: u32) -> (f64, f64) {
        let even = self.degrees_a_second / self.title_fps / f64::from(self.pictures);
        let seen = self.seen();
        seen.windows(2).filter(|two| two[0].image >= from).fold((f64::MAX, f64::MIN), |(least, most), two| {
            let step = two[1].shown - two[0].shown;
            (least.min(step / even), most.max(step / even.max(two[1].hand - two[0].hand)))
        })
    }

    fn behind_ms(&self, of: fn(&Seen) -> f64) -> f64 {
        let seen = self.seen();
        let last = &seen[seen.len() - self.pictures as usize..];
        last.iter().map(|one| (one.hand - of(one)) / self.degrees_a_second * 1e3).sum::<f64>() / last.len() as f64
    }
}

fn everywhere(alike: bool, mut each: impl FnMut(Turning)) {
    for by_mouse in [true, false] {
        for title_fps in [30.0, 40.0, 60.0] {
            for pictures in [2, 3, 4, 6] {
                for degrees_a_second in [10.0, 60.0, 120.0] {
                    for first_shown_ms in [30.0, 60.0, 100.0, 115.0, 160.0] {
                        each(Turning::of(alike, by_mouse, title_fps, pictures, degrees_a_second, first_shown_ms));
                    }
                }
            }
        }
    }
}

fn cases(steady: Turning) -> [(&'static str, RangeInclusive<f64>, u32, Turning); 10] {
    let later = Turning { first_shown_ms: steady.first_shown_ms + 25.0, ..steady };
    [
        ("steady", 0.9..=1.2, 30, steady),
        ("from a cut", 0.45..=2.1, 1, steady),
        ("uneven", 0.45..=2.1, 20, Turning { uneven: 0.2, ..steady }),
        ("later and later", 0.45..=2.1, 20, Turning { later_each_ms: 2.5, ..steady }),
        ("late all at once", 0.45..=2.1, 20, Turning { later_from: Some((30, 60.0)), ..steady }),
        ("in time again", 0.45..=2.1, 20, Turning { later_from: Some((30, -25.0)), ..later }),
        ("by whole counts of the mouse", 0.0..=2.1, 20, Turning { by_counts: true, ..steady }),
        ("at times an image ahead", 0.0..=2.3, 20, Turning { uneven: 0.2, taken_before_ms: 950.0 / steady.title_fps, ..steady }),
        ("it starts", -0.06..=2.1, 10, Turning { starts_at: Some(20), ..steady }),
        ("it stops", -0.06..=2.1, 20, Turning { stops_at: Some(30), ..steady }),
    ]
}

#[test]
fn every_picture_shown_moves_the_decor_the_same_way() {
    let mut worst = [(f64::MAX, f64::MIN); 10];
    everywhere(true, |steady| {
        for ((case, wanted, from, turning), worst) in cases(steady).into_iter().zip(&mut worst) {
            let (least, most) = turning.steps(from);
            assert!(wanted.contains(&least) && wanted.contains(&most), "{case}: {least:.2} to {most:.2} of an even step, {turning:?}");
            *worst = (worst.0.min(least), worst.1.max(most));
        }
    });
    for ((case, ..), (least, most)) in cases(Turning::of(true, true, 30.0, 2, 10.0, 60.0)).iter().zip(worst) {
        println!("{case}: {least:.2} to {most:.2} of an even step");
    }
}

#[test]
fn the_former_turn_stood_still_then_leapt_and_went_back_when_late() {
    for by_mouse in [true, false] {
        let (least, most) = Turning::of(false, by_mouse, 30.0, 4, 120.0, 60.0).steps(30);
        assert!(least < 0.1 && most > 3.0, "{least:.2} to {most:.2}");
        let (least, most) = Turning::of(false, by_mouse, 30.0, 2, 10.0, 115.0).steps(30);
        assert!(least < -3.0 && most > 5.0, "{least:.2} to {most:.2}");
    }
}

#[test]
fn a_turned_picture_is_nearer_to_the_hand() {
    everywhere(true, |steady| {
        let (without, with) = (steady.behind_ms(|one| one.own), steady.behind_ms(|one| one.shown));
        let reach_ms = 0.55 / steady.degrees_a_second * 1e3;
        let wanted = if steady.first_shown_ms > 100.0 { 0.0 } else { reach_ms.min(without - 15.0) };
        assert!(without - with > wanted, "{without:.1} ms behind without, {with:.1} with, {steady:?}");
    });
}

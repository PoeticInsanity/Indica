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
    in_the_middle: Option<Middle>,
}

#[derive(Clone, Copy, Debug)]
struct Middle {
    each: u32,
    later_ms: f64,
    knows_the_next: bool,
    left_out_every: u32,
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
            in_the_middle: None,
        }
    }

    fn with_one_in_the_middle(each: u32, by_mouse: bool, title_fps: f64, degrees_a_second: f64, first_shown_ms: f64, later_ms: f64) -> Self {
        let in_the_middle = Some(Middle { each, later_ms, knows_the_next: true, left_out_every: IMAGES + 1 });
        Self { in_the_middle, ..Self::of(true, by_mouse, title_fps, 2 * each, degrees_a_second, first_shown_ms) }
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
                let anchor = MouseAnchor { time_us: last as u64, counts: [counts(last), 0], epoch: 1, gain: [gain; 2], ..MouseAnchor::default() };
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
        let mut turned_at = |n: u32, nth: u32, later_ms: f64| {
            let part = f64::from(nth) / f64::from(self.pictures);
            let more = self.later_from.map_or(0.0, |(image, more)| if n >= image { more } else { 0.0 });
            let waited = self.first_shown_ms + more + later_ms + self.later_each_ms * (f64::from(n) + part);
            let within = (f64::from(nth - 1) + noise(n, nth + 1)) / f64::from(self.pictures);
            let now = FROM_US + waited * 1e3 + (f64::from(n) + within) * every;
            last = now.max(last + 0.2 * every / f64::from(self.pictures));
            last
        };
        if let Some(Middle { each, later_ms, knows_the_next, left_out_every }) = self.in_the_middle {
            let taken = |n: u32| Stamp { view: yaw_view(camera(n)), input: input(took(n), n) };
            let (mut shown, mut last_own) = (None, camera(0));
            for n in 1..=IMAGES {
                let steps = Motion::new(taken(n - 1), taken(n), &mut omega, n == 1);
                let (from, to, part) = if knows_the_next { (n, n + 1, 0.5) } else { (n - 1, n, 1.5) };
                let own = camera(from) + (camera(to) - camera(from)) * part;
                let middle = Stamp { view: yaw_view(own), input: taken(from).input.on_the_way(taken(to).input, part) };
                let title = (steps.from_the_middle(shown.take()).alike(true), camera(n), 0.0);
                let half = (steps.to_the_middle(middle), own, later_ms);
                for (nth, (motion, own, later_ms)) in (0..).zip([title, half]).take(if n % left_out_every == 0 { 1 } else { 2 }) {
                    conditioning.begin_frame(&motion);
                    for of_these in 1..=each {
                        let part = f64::from(of_these) / f64::from(each);
                        let now = turned_at(n, nth * each + of_these, later_ms);
                        let turned = motion.predict(input(now, n), part, true, [2560, 1440], &mut conditioning, of_these == each);
                        let own = (last_own + (own - last_own) * part).to_degrees();
                        seen.push(Seen { image: n, own, shown: own + turned.yaw_deg, hand: hand(now).to_degrees() });
                    }
                    last_own = own;
                    shown = (nth == 1).then_some(middle);
                }
            }
            return seen;
        }
        for n in 1..=IMAGES {
            let motion = Motion::new(stamp(n - 1), stamp(n), &mut omega, n == 1).alike(self.alike);
            conditioning.begin_frame(&motion);
            for nth in 1..=self.pictures {
                let part = f64::from(nth) / f64::from(self.pictures);
                let now = turned_at(n, nth, 0.0);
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

type Case = (&'static str, RangeInclusive<f64>, u32, Turning);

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

fn cases(steady: Turning) -> [Case; 10] {
    let later = Turning { first_shown_ms: steady.first_shown_ms + 25.0, ..steady };
    let (back, in_time_again) = if steady.in_the_middle.is_some() { (-0.08, 0.25) } else { (-0.06, 0.45) };
    [
        ("steady", 0.9..=1.2, 30, steady),
        ("from a cut", 0.45..=2.1, 1, steady),
        ("uneven", 0.45..=2.1, 20, Turning { uneven: 0.2, ..steady }),
        ("later and later", 0.45..=2.1, 20, Turning { later_each_ms: 2.5, ..steady }),
        ("late all at once", 0.45..=2.1, 20, Turning { later_from: Some((30, 60.0)), ..steady }),
        ("in time again", in_time_again..=2.1, 20, Turning { later_from: Some((30, -25.0)), ..later }),
        ("by whole counts of the mouse", 0.0..=2.1, 20, Turning { by_counts: true, ..steady }),
        ("at times an image ahead", 0.0..=2.3, 20, Turning { uneven: 0.2, taken_before_ms: 950.0 / steady.title_fps, ..steady }),
        ("it starts", back..=2.1, 10, Turning { starts_at: Some(20), ..steady }),
        ("it stops", back..=2.1, 20, Turning { stops_at: Some(30), ..steady }),
    ]
}

fn goes_on_the_same_way(shown: &str, everywhere: impl FnOnce(&mut dyn FnMut(Turning)), of: impl Fn(Turning) -> Vec<Case>) {
    let mut worst: Vec<(&str, RangeInclusive<f64>, [(f64, Turning); 2])> = Vec::new();
    everywhere(&mut |steady| {
        for (n, (case, wanted, from, turning)) in of(steady).into_iter().enumerate() {
            let (least, most) = turning.steps(from);
            if n == worst.len() {
                worst.push((case, wanted, [(least, turning), (most, turning)]));
            }
            let [slowest, fastest] = &mut worst[n].2;
            if least < slowest.0 {
                *slowest = (least, turning);
            }
            if most > fastest.0 {
                *fastest = (most, turning);
            }
        }
    });
    for (case, _, [(least, _), (most, _)]) in &worst {
        println!("{shown}, {case}: {least:.2} to {most:.2} of an even step");
    }
    worst.retain(|(_, wanted, ends)| !ends.iter().all(|(step, _)| wanted.contains(step)));
    assert!(worst.is_empty(), "{worst:#?}");
}

#[test]
fn every_picture_shown_moves_the_decor_the_same_way() {
    goes_on_the_same_way("generated", |each| everywhere(true, each), |steady| cases(steady).to_vec());
}

fn everywhere_with_one_in_the_middle(mut each: impl FnMut(Turning)) {
    for by_mouse in [true, false] {
        for title_fps in [22.0, 30.0, 40.0, 60.0] {
            for degrees_a_second in [10.0, 25.0, 60.0, 120.0] {
                for first_shown_ms in [8.0, 13.0, 30.0, 60.0] {
                    for later_ms in [-14.0, -8.0, -4.0, 0.0, 4.0] {
                        if later_ms > -450.0 / title_fps {
                            each(Turning::with_one_in_the_middle(1, by_mouse, title_fps, degrees_a_second, first_shown_ms, later_ms));
                        }
                    }
                }
            }
        }
    }
}

fn everywhere_with_generated_ones_too(mut each: impl FnMut(Turning)) {
    for of_these in [2, 3, 4] {
        for by_mouse in [true, false] {
            for title_fps in [30.0, 40.0, 60.0] {
                for degrees_a_second in [10.0, 60.0, 120.0] {
                    for first_shown_ms in [30.0, 60.0, 100.0] {
                        each(Turning::with_one_in_the_middle(of_these, by_mouse, title_fps, degrees_a_second, first_shown_ms, 0.0));
                    }
                }
            }
        }
    }
}

fn with_the_next_not_known(steady: Turning) -> Case {
    let middle = steady.in_the_middle.expect("one in the middle");
    ("as it went", 0.9..=1.2, 30, Turning { in_the_middle: Some(Middle { knows_the_next: false, ..middle }), ..steady })
}

#[test]
fn the_picture_in_the_middle_goes_on_the_same_way_between_two_of_the_title_s() {
    goes_on_the_same_way("in the middle", |each| everywhere_with_one_in_the_middle(each), |steady| {
        let at_times = Middle { left_out_every: 5, ..steady.in_the_middle.expect("one in the middle") };
        let at_times = ("left out one time in five", 0.45..=2.2, 20, Turning { in_the_middle: Some(at_times), ..steady });
        cases(steady).into_iter().chain([with_the_next_not_known(steady), at_times]).collect()
    });
}

#[test]
fn generated_pictures_between_the_title_s_and_the_one_in_the_middle_go_on_the_same_way() {
    goes_on_the_same_way("generated and in the middle", |each| everywhere_with_generated_ones_too(each), |steady| {
        cases(steady).into_iter().chain([with_the_next_not_known(steady)]).collect()
    });
}

#[test]
fn both_pictures_are_nearer_to_the_hand_and_as_near_to_it() {
    everywhere_with_one_in_the_middle(|steady| {
        let seen = steady.seen();
        let behind = |of: fn(&Seen) -> f64, nth: usize| {
            let one = &seen[seen.len() - 2 + nth];
            (one.hand - of(one)) / steady.degrees_a_second * 1e3
        };
        let [title, middle] = [0, 1].map(|nth| (behind(|one| one.own, nth), behind(|one| one.shown, nth)));
        let reach_ms = 0.55 * (steady.title_fps / 30.0).clamp(0.9, 1.0) / steady.degrees_a_second * 1e3;
        for (without, with) in [title, middle] {
            assert!(without - with > reach_ms.min(without - 15.0), "{without:.1} ms behind without, {with:.1} with, {steady:?}");
        }
        let [gained, gained_in_the_middle] = [title, middle].map(|(without, with)| without - with);
        assert!((gained - gained_in_the_middle).abs() < 1.5, "{gained:.1} and {gained_in_the_middle:.1} ms, {steady:?}");
    });
}

#[test]
fn a_title_s_picture_shown_alone_goes_on_the_same_way() {
    goes_on_the_same_way("alone", |each| everywhere(true, each), |steady| cases(Turning { pictures: 1, ..steady }).to_vec());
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

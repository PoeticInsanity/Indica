// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::time::Duration;

use super::*;
use crate::host::frame_time::Pace;
use crate::presentation::lead::Law;
use crate::presentation::lead::camera::SOONER_US;
use crate::presentation::lead::update::Updates;

const LATE: usize = 3;
const HOLE_MS: f64 = 0.55;
const LET_GO_AFTER_MS: f64 = 2.5;
const NEXT_AFTER_MS: f64 = 5.1;
const LISTS: [(f64, f64); 4] = [(2.0, 0.1), (4.0, 0.15), (8.0, 0.6), (9.6, 0.15)];
const LOOKS_AGAIN_MS: f64 = 2.0;
const PLACED_AGAIN_MS: f64 = 2.0;
const MOST_MS: f64 = SOONER_US as f64 / 1e3;
const GENERATED_AFTER_MS: f64 = 0.4;

#[derive(Clone, Copy)]
struct Load {
    update: f64,
    card: f64,
    again: fn(usize) -> f64,
    lost: fn(usize) -> bool,
    heavier: fn(usize) -> f64,
    long: Option<(usize, f64)>,
    rough: f64,
    swing: f64,
    lists: [(f64, f64); 4],
    camera: Option<f64>,
    generated: f64,
    leaving_is_told: bool,
    by_hand: bool,
}

const LOAD: Load = Load {
    update: 13.0,
    card: 14.3,
    again: |_| 11.1,
    lost: |_| false,
    heavier: |_| 1.0,
    long: None,
    rough: 1.0,
    swing: 0.1,
    lists: LISTS,
    camera: None,
    generated: 0.0,
    leaving_is_told: false,
    by_hand: false,
};

const AT_2560: Load = Load {
    update: 11.5,
    card: 25.0,
    again: |_| 17.2,
    rough: 0.9,
    swing: 0.045,
    lists: [(3.3, 0.05), (6.0, 0.1), (14.0, 0.7), (15.5, 0.15)],
    camera: Some(1.1),
    ..LOAD
};

const UPSCALED: Load = Load {
    update: 11.0,
    card: 13.0,
    again: |_| 9.0,
    lists: [(3.3, 0.05), (6.0, 0.1), (8.6, 0.7), (10.0, 0.15)],
    ..AT_2560
};

struct Noise(u64);

impl Noise {
    fn one(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn around(&mut self, sigma: f64) -> f64 {
        sigma * ((0..12).map(|_| self.one()).sum::<f64>() - 6.0)
    }

    fn hitch(&mut self, one_in: f64, ms: f64) -> f64 {
        if self.one() * one_in < 1.0 { -ms * self.one().max(1e-9).ln() } else { 0.0 }
    }
}

enum By {
    Today(Box<Law>, Vec<Pace>, f64),
    Card(Box<Card>, Option<Box<Updates>>),
}

fn today() -> By {
    By::Today(Box::new(Law::led_for_test()), Vec::new(), 0.0)
}

fn card() -> By {
    By::Card(Box::new(Card::new()), None)
}

fn whole_wait() -> By {
    By::Card(Box::new(Card::new()), Some(Box::new(Updates::new())))
}

fn following(most_ms: f64) -> By {
    let mut card = Card::new();
    card.follows_the_camera(us(most_ms), us(PLACED_AGAIN_MS));
    By::Card(Box::new(card), None)
}

fn us(ms: f64) -> i64 {
    (ms * 1e3).round() as i64
}

#[derive(Debug, PartialEq)]
struct Course {
    delay_ms: f64,
    step_ms: f64,
    hole_ms: f64,
    wait_ms: f64,
    longest_ms: f64,
    in_time: f64,
    stood_ms: f64,
}

fn course(load: Load, by: By, images: Range<usize>) -> Course {
    courses(load, by, &[images]).remove(0)
}

fn courses(load: Load, mut by: By, parts: &[Range<usize>]) -> Vec<Course> {
    let mut noise = Noise(20_251_225);
    let mut told = VecDeque::new();
    let (mut free, mut render, mut let_go, mut began, mut ended) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, vec![0.0f64; 3]);
    let mut alone_since = None;
    let (mut law, mut paces, mut last_tick) = (Law::led_for_test(), Vec::new(), 0.0);
    let (mut last_part, mut last_again, mut waits_to_the_end) = (0.0f64, f64::MIN, false);
    let mut seen: Vec<[f64; 7]> = Vec::new();
    let last = parts.iter().map(|part| part.end).max().unwrap();
    if let By::Card(card, _) = &mut by {
        card.begins(us(began));
    }
    for image in 0..last {
        let heavier = (load.heavier)(image);
        let long = load.long.filter(|&(at, _)| at == image).map_or(0.0, |(_, ms)| ms);
        let update = (load.update * heavier + noise.around(load.rough) + noise.hitch(12.0, 4.0 * load.rough)).max(3.0);
        let swing = (1.0 + noise.around(load.swing * load.rough)).max(0.5);
        let taken = (began + update).max(render);
        let before = ended[ended.len() - 1];
        let chosen = load.camera.map(|before_the_end| began + update - before_the_end);
        let leaves = if waits_to_the_end { before } else { last_part };
        let ahead = chosen.map_or(0.0, |chosen| leaves - chosen);
        let late = |chosen: f64| (chosen + PLACED_AGAIN_MS - before).max(0.0);
        let stood = chosen.filter(|_| image >= LATE && ahead >= 0.0).map_or(0.0, late);
        let start = free + stood;
        let (mut sent, mut end, mut spare, mut idle) = (let_go + stood, start, f64::MAX, 0.0);
        if load.generated > 0.0 {
            sent += GENERATED_AFTER_MS;
            (spare, idle) = (end - sent, (sent - end).max(0.0));
            end = end.max(sent) + load.generated;
        }
        let work = load.card * heavier + noise.around(0.3 * load.rough) + long;
        for (at, share) in load.lists {
            sent = sent.max(taken + at * swing);
            spare = spare.min(end - sent);
            idle += (sent - end).max(0.0);
            last_part = end.max(sent);
            end = last_part + share * work;
        }
        let presented = sent + 0.1;
        if load.generated > 0.0 {
            spare = spare.min(end - presented);
            idle += (presented - end).max(0.0);
            end = end.max(presented) + load.generated;
        }
        let (asked, lost) = ((load.again)(image), (load.lost)(image));
        let again = if lost { 0.0 } else { asked };
        let first_list = taken + load.lists[0].0 * swing;
        alone_since = if asked > 0.0 { None } else { alone_since.or(Some(first_list)) };
        if again > 0.0 {
            last_again = end;
        }
        let title = Pace { work: us(end - start - idle), idle: us(idle), spare: us(spare) };
        let step = Pace { work: us(end - before - idle), idle: us(idle), spare: us(spare) };
        told.push_back((presented, end, Drawn::of([us(began), us(end)], title, step)));
        (free, let_go) = if again > 0.0 {
            (end.max(presented) + HOLE_MS + again + noise.around(0.3 * load.rough), end + LET_GO_AFTER_MS)
        } else {
            (end, presented)
        };
        render = sent + NEXT_AFTER_MS;
        ended.push(end);
        let soonest = taken.max(ended[image + 1]);
        let next = match &mut by {
            By::Today(law, paces, since) => {
                paces.push(step.led_by(title));
                let known = (image + 1).checked_sub(LATE).map(|at| paces[at]);
                let wait = law.wait(known, Some(Duration::from_secs_f64((soonest - *since) / 1e3))).as_secs_f64() * 1e3;
                *since = soonest + wait;
                *since
            }
            By::Card(card, updates) => {
                chosen.into_iter().for_each(|chosen| card.chose(us(chosen)));
                let stands = us(taken - began - update);
                card.taken(us(taken), stands);
                let least = updates.as_deref_mut().map_or(0.0, |updates| {
                    updates.handed_over(stands);
                    if alone_since.is_some_and(|since| load.leaving_is_told && since <= soonest) {
                        updates.one_image_a_step();
                    }
                    let asked = updates.asks(soonest < last_again + 1_000.0);
                    let always = load.by_hand && alone_since.is_some();
                    if always || updates.stands() { asked as f64 / 1e3 } else { 0.0 }
                });
                let mut now = soonest;
                paces.push(step.led_by(title));
                let by_hand = load.by_hand && alone_since.is_some();
                let own = if by_hand {
                    let known = (image + 1).checked_sub(LATE).map(|at| paces[at]);
                    law.wait(known, Some(Duration::from_secs_f64((soonest - last_tick) / 1e3))).as_secs_f64() * 1e3
                } else {
                    law = Law::led_for_test();
                    0.0
                };
                loop {
                    while told.len() > 1 && (told[1].0 <= now && told[0].1 <= told[1].0 || told.len() > 2 && told[2].0 <= now) {
                        card.drawn(told.pop_front().unwrap().2);
                    }
                    let told = alone_since.filter(|&since| load.leaving_is_told && since <= now);
                    card.is_alone_since(told.map(us));
                    let least = if told.is_some() { 0.0 } else { least };
                    let by_the_card = card.starts().filter(|_| !by_hand).map_or(0.0, |at| at as f64 / 1e3 - now);
                    let left = by_the_card.max(soonest + least.max(own) - now);
                    if left < 0.2 {
                        break;
                    }
                    now += if left > 2.0 * LOOKS_AGAIN_MS { LOOKS_AGAIN_MS } else { left };
                }
                if let Some(updates) = updates {
                    updates.held(us(now - soonest));
                }
                waits_to_the_end = card.has_the_next_camera_in_time();
                card.begins(us(now));
                now
            }
        };
        last_tick = next;
        seen.push([end - began, end, idle, next - soonest, next - began, ahead, stood]);
        began = next;
    }
    parts.iter().map(|part| told_of(&seen[part.clone()])).collect()
}

#[derive(Debug)]
struct Left {
    longest: f64,
    step_ms: f64,
    later_ms: f64,
}

fn after_it_left(load: Load, by: By, at: usize) -> Left {
    let steps = (at..at + 12).map(|image| image..image + 2);
    let parts: Vec<Range<usize>> = steps.chain([at + 20..at + 80, at + 2..at + 14]).collect();
    let told = courses(load, by, &parts);
    let ([steps @ .., calm, first], step) = (&told[..], |of: &Course| of.step_ms) else { unreachable!() };
    let longest = steps.iter().map(step).fold(0.0, f64::max) / calm.step_ms;
    Left { longest, step_ms: calm.step_ms, later_ms: first.delay_ms - calm.delay_ms }
}

fn told_of(seen: &[[f64; 7]]) -> Course {
    let mean = |of: usize| seen.iter().map(|one| one[of]).sum::<f64>() / seen.len() as f64;
    Course {
        delay_ms: mean(0),
        step_ms: (seen[seen.len() - 1][1] - seen[0][1]) / (seen.len() - 1).max(1) as f64,
        hole_ms: mean(2),
        wait_ms: mean(3),
        longest_ms: seen.iter().map(|one| one[4]).fold(0.0, f64::max),
        in_time: seen.iter().filter(|one| one[5] >= 0.0).count() as f64 / seen.len() as f64,
        stood_ms: mean(6),
    }
}

#[test]
fn the_next_camera_is_there_for_95_images_in_100_and_none_is_lost_for_it() {
    let longer = Load { again: |_| 20.5, ..AT_2560 };
    for (load, most_ms, in_time, later_ms) in [
        (UPSCALED, MOST_MS, 0.95, 6.0),
        (AT_2560, MOST_MS, 0.95, 10.1),
        (AT_2560, 8.0, 0.9, 8.1),
        (longer, MOST_MS, 0.95, 12.1),
    ] {
        let [before, now] = [card(), following(most_ms)].map(|by| course(load, by, 400..2_000));
        assert!(before.in_time < 0.6 && now.in_time >= in_time, "{most_ms}: {before:?} {now:?}");
        assert!(now.step_ms < before.step_ms + 0.1 && now.stood_ms < 0.25, "{most_ms}: {before:?} {now:?}");
        assert!(now.delay_ms < before.delay_ms + later_ms, "{most_ms}: {before:?} {now:?}");
    }
    let short = course(longer, following(10.0), 400..2_000);
    assert!(short.in_time < 0.9, "an image in the middle this long wants more than 10 ms: {short:?}");
}

#[test]
fn the_next_camera_is_there_too_with_pictures_generated_from_both_images_of_a_step() {
    for (load, generated, in_time) in [(UPSCALED, 1.5, 0.95), (AT_2560, 1.5, 0.95), (UPSCALED, 4.0, 0.95), (AT_2560, 4.0, 0.9)] {
        let load = Load { generated, ..load };
        let [before, now] = [card(), following(MOST_MS)].map(|by| course(load, by, 400..2_000));
        assert!(before.in_time < 0.1 && now.in_time >= in_time, "{generated}: {before:?} {now:?}");
        assert!(now.step_ms < before.step_ms + 0.1 && now.stood_ms < 0.3, "{generated}: {before:?} {now:?}");
        assert!(now.delay_ms < before.delay_ms + MOST_MS + 0.1, "{generated}: {before:?} {now:?}");
    }
}

#[test]
fn a_tick_begins_as_before_where_the_image_in_the_middle_does_not_go_to_the_next_camera() {
    for load in [UPSCALED, AT_2560] {
        let told = course(load, following(0.0), 0..1_000);
        assert_eq!(told, course(load, card(), 0..1_000));
        let longer = Load { again: |_| 40.0, ..load };
        let [before, now] = [card(), following(8.0)].map(|by| course(longer, by, 400..2_000));
        assert!((now.delay_ms - before.delay_ms).abs() < 0.1, "too late whatever is done: {before:?} {now:?}");
    }
    let alone = Load { again: |_| 0.0, ..UPSCALED };
    let [before, now] = [card(), following(8.0)].map(|by| course(alone, by, 400..2_000));
    assert!((now.delay_ms - before.delay_ms).abs() < 1.0, "{before:?} {now:?}");
}

#[test]
fn an_image_waits_to_the_end_for_a_camera_said_to_come_by_then() {
    let said = |before_the_end: i64, most_ms: f64| {
        let mut card = Card::new();
        for tick in 0..24 {
            let at = tick * 26_000;
            card.begins(at);
            card.chose(at + 8_000);
            card.taken(at + 9_000, 0);
            card.drawn(Drawn { began: at, ended: at + 30_000, work: 14_000, idle: 0, spare: 9_000, between: 12_000 });
        }
        card.follows_the_camera(us(most_ms), 0);
        card.begins(card.ended().unwrap() - before_the_end);
        card.has_the_next_camera_in_time()
    };
    assert_eq!([said(8_000, 10.0), said(7_999, 10.0), said(8_000, 0.0)], [true, false, false]);
}

#[test]
fn a_camera_goes_with_the_last_tick_that_began_before_it_and_the_first_one_counts() {
    let mut card = Card::new();
    card.chose(500);
    card.begins(1_000);
    card.chose(500);
    assert_eq!(card.ticks[0].chosen, None);
    card.chose(9_000);
    card.chose(9_500);
    card.begins(20_000);
    card.chose(9_000);
    assert_eq!([0, 1].map(|tick| card.ticks[tick].chosen), [Some(9_000), None]);
    card.chose(29_000);
    assert_eq!(card.ticks[1].chosen, Some(29_000));
}

#[test]
fn said_by_what_is_on_its_way_an_image_answers_sooner_and_none_is_lost() {
    for (rough, less_ms) in [(0.3, -0.3), (1.0, 0.8), (1.6, -0.8)] {
        let [before, now] = [today(), card()].map(|by| course(Load { rough, ..LOAD }, by, 500..3_000));
        assert!(now.delay_ms < before.delay_ms - less_ms, "{rough}: {before:?} {now:?}");
        assert!(now.step_ms < before.step_ms * 1.01, "{rough}: {before:?} {now:?}");
        assert!(now.hole_ms < 0.6 && now.wait_ms > 8.0, "{rough}: {now:?}");
    }
}

#[test]
fn an_image_in_the_middle_that_comes_or_goes_is_followed_within_half_a_second() {
    let comes: fn(usize) -> f64 = |image| if (600..900).contains(&image) { 11.1 } else { 0.0 };
    let parts = [500..600, 620..640, 700..900, 906..920, 950..1_050];
    let [before, now] = [today(), card()].map(|by| courses(Load { again: comes, rough: 0.5, ..LOAD }, by, &parts));
    let [alone, settled, there, gone, after] = &now[..] else { unreachable!() };
    assert!(settled.delay_ms < there.delay_ms + 1.5, "{now:?}\n{before:?}");
    assert!((gone.delay_ms - after.delay_ms).abs() < 3.0 && (after.delay_ms - alone.delay_ms).abs() < 2.0, "{now:?}\n{before:?}");
}

fn each_that_leaves(mut look: impl FnMut(Load, usize)) {
    let leaves: [(fn(usize) -> f64, usize); 3] = [
        (|image| if image < 600 { 17.0 } else { 0.0 }, 600),
        (|image| if image < 613 { 11.1 } else { 0.0 }, 613),
        (|image| if image < 627 { 9.0 } else { 0.0 }, 627),
    ];
    let quick = Load { update: 6.0, card: 16.0, ..LOAD };
    let slow = Load { update: 15.5, ..LOAD };
    for load in [quick, LOAD, AT_2560, UPSCALED, slow] {
        for (again, at) in leaves {
            [0.3, 0.5, 1.0].into_iter().for_each(|rough| look(Load { again, rough, ..load }, at));
        }
    }
}

#[test]
fn once_the_image_in_the_middle_is_gone_no_image_of_the_title_shows_long_after_the_one_before() {
    each_that_leaves(|load, at| {
        for by in [card, whole_wait] {
            let [before, now] = [false, true].map(|told| after_it_left(Load { leaving_is_told: told, ..load }, by(), at));
            assert!(before.longest > 1.3 && now.longest < 1.35, "{at}: {before:?} {now:?}");
            assert!(now.later_ms < 1.0 && now.step_ms < before.step_ms + 0.1, "{at}: {before:?} {now:?}");
        }
    });
}

#[test]
fn nor_where_the_player_turned_it_off() {
    let mut longest = [0.0f64; 2];
    each_that_leaves(|load, at| {
        let left = |told| after_it_left(Load { leaving_is_told: told, by_hand: true, ..load }, whole_wait(), at);
        longest = [longest[0].max(left(false).longest), longest[1].max(left(true).longest)];
    });
    assert!(longest[0] > 1.9 && longest[1] < 1.35, "{longest:?}");
}

#[test]
fn nor_where_one_was_lost_a_moment_before() {
    let lost: [fn(usize) -> bool; 6] = [
        |image| image == 598,
        |image| image == 597,
        |image| image == 596,
        |image| image == 595,
        |image| image == 598 || image == 596,
        |image| image.is_multiple_of(2),
    ];
    let again: fn(usize) -> f64 = |image| if image < 600 { 11.1 } else { 0.0 };
    let mut longest = [0.0f64; 2];
    for load in [Load { update: 9.0, card: 16.0, ..LOAD }, LOAD, AT_2560, UPSCALED] {
        for (lost, rough) in lost.into_iter().flat_map(|lost| [0.3, 0.5, 1.0].map(|rough| (lost, rough))) {
            let left = |told| after_it_left(Load { again, lost, rough, leaving_is_told: told, ..load }, whole_wait(), 600);
            longest = [longest[0].max(left(false).longest), longest[1].max(left(true).longest)];
        }
    }
    assert!(longest[0] > 1.6 && longest[1] < 1.35, "{longest:?}");
}

#[test]
fn an_image_in_the_middle_that_comes_and_goes_is_followed_as_before() {
    let every: [fn(usize) -> f64; 3] = [
        |image| if image.is_multiple_of(2) { 11.1 } else { 0.0 },
        |image| if image.is_multiple_of(3) { 11.1 } else { 0.0 },
        |image| if image.is_multiple_of(4) { 0.0 } else { 11.1 },
    ];
    for again in every {
        for load in [LOAD, AT_2560, UPSCALED] {
            let [before, now] =
                [false, true].map(|told| course(Load { again, leaving_is_told: told, ..load }, card(), 500..2_000));
            let apart = (now.step_ms - before.step_ms).abs() + (now.delay_ms - before.delay_ms).abs();
            assert!(apart < 0.1, "{before:?} {now:?}");
        }
    }
}

#[test]
fn a_scene_suddenly_heavier_is_followed_within_a_second() {
    let heavier: fn(usize) -> f64 = |image| if image >= 600 { 1.4 } else { 1.0 };
    let load = Load { heavier, rough: 0.5, ..LOAD };
    let [before, now] = [today(), card()].map(|by| courses(load, by, &[612..630, 700..1_000]));
    assert!(now[0].delay_ms < before[0].delay_ms - 2.0, "{before:?} {now:?}");
    assert!(now[0].delay_ms < now[1].delay_ms + 6.0, "{now:?}");
}

#[test]
fn one_long_image_is_paid_once() {
    let load = |long| Load { long, rough: 0.3, ..LOAD };
    for ms in [60.0, 300.0] {
        let [even, long] = [None, Some((600, ms))].map(|long| course(load(long), card(), 590..680));
        let paid = (long.step_ms - even.step_ms) * 89.0;
        assert!(paid < ms + 45.0, "{ms}: {paid} {even:?} {long:?}");
        assert!(long.longest_ms < ms + 60.0, "{ms}: {long:?}");
    }
}

#[test]
fn one_long_image_in_the_middle_is_paid_once() {
    let long: fn(usize) -> f64 = |image| if image == 600 { 71.1 } else { 11.1 };
    let [even, long] = [LOAD.again, long].map(|again| course(Load { again, rough: 0.3, ..LOAD }, card(), 590..680));
    let paid = (long.step_ms - even.step_ms) * 89.0;
    assert!(paid < 60.0 + 25.0, "{paid} {even:?} {long:?}");
}

#[test]
fn images_in_the_middle_that_are_not_all_as_long_answer_no_later_than_with_the_law_before() {
    let two_in_turn: fn(usize) -> f64 = |image| if image.is_multiple_of(2) { 12.1 } else { 10.1 };
    let by_chance: fn(usize) -> f64 = |image| 11.1 + Noise((image as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)).around(2.0);
    for (again, more_ms) in [(two_in_turn, 1.0), (by_chance, 1.5)] {
        for rough in [0.3, 1.0] {
            let [before, now] = [today(), card()].map(|by| course(Load { again, rough, ..LOAD }, by, 500..2_000));
            assert!(now.delay_ms < before.delay_ms + more_ms, "{rough}: {before:?} {now:?}");
        }
    }
    let one_in_four_without: fn(usize) -> f64 = |image| if image.is_multiple_of(4) { 0.0 } else { 11.1 };
    let found = course(Load { again: one_in_four_without, rough: 0.3, ..LOAD }, card(), 500..2_000);
    assert!(found.delay_ms < 42.0, "{found:?}");
}

#[test]
fn images_in_the_middle_twice_as_long_every_other_time_or_not_there_at_all_do_not_leave_it_ahead_for_good() {
    let twice_as_long: fn(usize) -> f64 = |image| if image.is_multiple_of(2) { 15.1 } else { 7.1 };
    let one_in_two: fn(usize) -> f64 = |image| if image.is_multiple_of(2) { 11.1 } else { 0.0 };
    let one_in_three: fn(usize) -> f64 = |image| if image.is_multiple_of(3) { 11.1 } else { 0.0 };
    for (again, most_ms) in [(twice_as_long, 36.0), (one_in_two, 38.0), (one_in_three, 38.0)] {
        for rough in [0.3, 1.0] {
            let [before, now] = [today(), card()].map(|by| course(Load { again, rough, ..LOAD }, by, 500..2_000));
            assert!(now.delay_ms < most_ms, "{rough}: {before:?} {now:?}");
            assert!(now.step_ms < before.step_ms * 1.07, "{rough}: {before:?} {now:?}");
        }
    }
}

#[test]
fn an_image_whose_lists_stood_behind_the_one_in_the_middle_says_neither_that_they_are_late_nor_that_they_take_long() {
    let image = |at: i64, spare: i64| Drawn { began: at, ended: at + 40_000, work: 14_000, idle: 0, spare, between: 11_000 };
    let after = |spare: i64| {
        let mut card = Card::new();
        for tick in 0..24 {
            let at = tick * 26_000;
            card.begins(at);
            card.taken(at + 9_000, 0);
            card.drawn(image(at, if tick < 12 { 2_000 } else { spare }));
        }
        card.leads.mean().unwrap()
    };
    assert_eq!(after(2_000), 15_000);
    assert_eq!([after(-4_000), after(7_000)], [21_000, 10_000], "later, or sooner, by themselves");
    assert_eq!(after(8_500), 8_500);
    let mut card = Card::new();
    (0..24).for_each(|_| card.missed(8_500, 14_000, true));
    assert_eq!(card.margin(), MARGINS_US[0]);
    (0..24).for_each(|_| card.missed(8_500, 14_000, false));
    assert_eq!(card.margin(), 5_500);
}

#[test]
fn two_images_told_at_once_count_for_two() {
    let image = |at: i64| Drawn { began: at, ended: at + 30_000, work: 14_000, idle: 0, spare: 9_000, between: 11_000 };
    let mut card = Card::new();
    for tick in 0..24 {
        let at = tick * 26_000;
        card.begins(at);
        card.taken(at + 9_000, 0);
        if tick % 2 == 1 {
            card.drawn(image(at - 26_000));
            card.drawn(image(at));
        }
        assert_eq!(card.starts().is_some(), tick >= 6, "tick {tick}");
    }
}

#[test]
fn a_tick_never_waits_where_the_card_waits_for_the_processor() {
    let alone: fn(usize) -> f64 = |_| 0.0;
    for load in [Load { update: 30.0, ..LOAD }, Load { card: 9.0, again: alone, ..LOAD }] {
        let found = course(load, card(), 500..1_500);
        assert!(found.wait_ms < 0.2, "{found:?}");
    }
}

#[test]
fn no_tick_waits_for_images_that_do_not_come() {
    let image = |at: i64| Drawn { began: at, ended: at + 30_000, work: 14_000, idle: 0, spare: 9_000, between: 11_000 };
    let mut card = Card::new();
    for tick in 0..64 {
        let at = tick * 13_000;
        card.begins(at);
        card.taken(at + 9_000, 0);
        assert_eq!(card.starts(), None, "two ticks an image, tick {tick}");
        if tick % 2 == 0 {
            card.drawn(image(at));
        }
    }
    let mut card = Card::new();
    for tick in 0..24 {
        let at = tick * 26_000;
        card.begins(at);
        card.taken(at + 9_000, 0);
        if tick < 12 {
            card.drawn(image(at));
        }
        assert_eq!(card.starts().is_some(), (6..15).contains(&tick), "tick {tick}");
    }
}

#[test]
fn it_knows_nothing_until_an_image_is_told_nor_once_none_is_any_more() {
    let image = |at: i64| Drawn { began: at, ended: at + 30_000, work: 14_000, idle: 0, spare: 9_000, between: 11_000 };
    let mut card = Card::new();
    assert!(!card.knows());
    for tick in 0..40 {
        let at = tick * 26_000;
        card.begins(at);
        card.taken(at + 9_000, 0);
        if tick < 12 {
            card.drawn(image(at));
        }
        assert_eq!(card.knows(), tick < 11 + KEPT as i64, "tick {tick}");
    }
    let mut card = Card::new();
    for tick in 0..24 {
        card.begins(tick * 26_000);
        card.drawn(image(tick * 26_000));
        assert!(!card.knows(), "when its image was taken is not known");
    }
}

#[test]
fn an_image_no_tick_began_teaches_nothing() {
    let mut card = Card::new();
    card.begins(0);
    card.taken(9_000, 1_000);
    card.drawn(Drawn { began: 5_000, ended: 40_000, work: 14_000, idle: 0, spare: 9_000, between: 11_000 });
    assert_eq!((card.works.mean(), card.updates.mean()), (None, Some(8_000)));
    card.drawn(Drawn { began: 400, ended: 40_000, work: 14_000, idle: 1_000, spare: -1_000, between: 11_000 });
    assert_eq!((card.works.mean(), card.leads.mean()), (Some(14_000), Some(40_000 - 15_000 + 1_000 - 9_000)));
}

#[test]
fn the_margin_is_what_one_image_in_eight_misses_by_and_a_hitch_leaves_it_alone() {
    let mut card = Card::new();
    let after = |card: &mut Card, misses: &[i64]| {
        misses.iter().for_each(|&miss| card.missed(miss, 0, false));
        card.margin()
    };
    assert_eq!(after(&mut card, &[-3_000; 7]), FIRST_MARGIN_US, "too few to say");
    assert_eq!(after(&mut card, &[-3_000]), 3_000);
    assert_eq!(after(&mut card, &[0; 24]), MARGINS_US[0]);
    assert_eq!(after(&mut card, &[-90_000, -80_000, -70_000]), MARGINS_US[0], "three hitches in twenty-four images");
    assert_eq!(after(&mut card, &[-90_000]), MARGINS_US[1]);
    assert_eq!(after(&mut card, &[-1_500; 24]), 1_500, "forgotten once they are gone");
}

#[test]
fn it_is_on_with_an_image_in_the_middle_unless_told() {
    assert_eq!([None, Some(""), Some(" 1 "), Some("0")].map(asked_by), [None, None, Some(true), Some(false)]);
    assert_eq!(Sum::NONE.said(2_000), None);
    let mut sum = Sum::NONE;
    sum.add(1_000, 2_000);
    sum.add(-500, 1_000);
    let said = sum.said(1_500).unwrap();
    assert!(said.starts_with("over 2 images the list that came last was 1.25 ms from where it was said, 1 came late by 0.50 ms"), "{said}");
    assert!(said.ends_with("it is now said 1.5 ms before the card asks for it"), "{said}");
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::motion_repair::tests::{Bench, HIGH, SIZE, WIDE, bench, half, made};
use super::super::texture;
use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const STEP: usize = 24;

pub(in crate::presentation::framegen) fn corrected(list: &ID3D12GraphicsCommandList, still: &StillLight, given: &Given) -> bool {
    let host = crate::host::host().expect("the host");
    still.record_with(list, given, build(host).expect("the passes"))
}

fn ground(x: usize, down: usize, dash: bool) -> f64 {
    let grain = (x * 7919 + down * 104_729) ^ (x * down * 31);
    let rough = (grain % 25) as f64 + ((x / 24 + down / 24) % 3) as f64 * 4.0;
    let marked = dash && (180..190).contains(&x) && down % 96 < 60;
    if marked { 210.0 } else { 100.0 + rough }
}

fn lit(x: usize, y: usize, shade: bool) -> f64 {
    if shade && x < 128 && y < HIGH - 9 { 0.4 } else { 1.0 }
}

fn far_at(halves: isize) -> usize {
    (10_000 - halves * STEP as isize / 2) as usize
}

fn drawn(halves: isize, shade: bool, dash: bool) -> Vec<f64> {
    let far = far_at(halves);
    (0..WIDE * HIGH).map(|n| (n % WIDE, n / WIDE)).map(|(x, y)| ground(x, y + far, dash) * lit(x, y, shade)).collect()
}

fn words(picture: &[f64]) -> Vec<u32> {
    picture.iter().map(|&grey| u32::from_le_bytes([grey.round() as u8, (grey * 0.9).round() as u8, (grey * 0.8).round() as u8, 255])).collect()
}

fn drawn_going_across(halves: isize) -> Vec<f64> {
    let far = far_at(halves);
    let light = |x: usize, y: usize| if (64..192).contains(&x) && y > 30 { 0.4 } else { 1.0 };
    (0..WIDE * HIGH).map(|n| (n % WIDE, n / WIDE)).map(|(x, y)| ground(y, x + far, false) * light(x, y)).collect()
}

fn one_from_two(prior: &[f64], next: &[f64], away: usize) -> Vec<f64> {
    (0..WIDE * HIGH)
        .map(|n| match (n.checked_sub(away).map(|n| prior[n]), next.get(n + away)) {
            (Some(prior), Some(next)) => (prior + next) / 2.0,
            (Some(one), None) => one,
            (None, next) => *next.expect("inside one of the two"),
        })
        .collect()
}

struct Trial {
    bench: Bench,
    vectors: ID3D12Resource,
    scene: ID3D12Resource,
    shown: ID3D12Resource,
    output: ID3D12Resource,
    still: StillLight,
}

impl Trial {
    fn new() -> Self {
        let bench = bench();
        let vectors = made(DXGI_FORMAT_R16G16_FLOAT);
        let (scene, shown) = (made(FORMAT), made(FORMAT));
        let written = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..unsafe { scene.GetDesc() } };
        let output = texture(&written, INPUT_REST).expect("a texture");
        Self { bench, vectors, scene, shown, output, still: StillLight::default() }
    }

    fn starts_again(&mut self, ground: [f64; 2]) {
        self.with_a_bar(ground, 0..0, ground);
        self.still = StillLight::default();
    }

    fn led_to(&mut self, shown: impl Fn(isize) -> Vec<f64>) {
        for (number, halves) in [-4, -2, 0].into_iter().enumerate() {
            let picture = words(&shown(halves));
            assert_eq!(self.goes(number as u64, &picture, &picture), picture, "nothing is known to last yet");
        }
    }

    fn with_a_bar(&mut self, ground: [f64; 2], bar: std::ops::Range<isize>, goes: [f64; 2]) {
        let vector = |[x, y]: [f64; 2]| u32::from(half(x)) | u32::from(half(y)) << 16;
        let of = |n: usize| if bar.contains(&((n / WIDE) as isize)) { vector(goes) } else { vector(ground) };
        self.bench.written(&self.vectors, DXGI_FORMAT_R16G16_FLOAT, &(0..WIDE * HIGH).map(of).collect::<Vec<_>>());
    }

    fn goes(&mut self, number: u64, next: &[u32], came: &[u32]) -> Vec<u32> {
        self.goes_with(number, next, None, came)
    }

    fn goes_with(&mut self, number: u64, next: &[u32], shown: Option<&[u32]>, came: &[u32]) -> Vec<u32> {
        self.bench.written(&self.scene, FORMAT, next);
        self.bench.written(&self.shown, FORMAT, shown.unwrap_or(next));
        self.bench.written(&self.output, FORMAT, came);
        let output = self.output.clone();
        let (still, shown) = (&self.still, shown.map(|_| &self.shown));
        let (scene, vectors) = (&self.scene, &self.vectors);
        let (size, reset) = (SIZE, number == 0);
        let given = Given { scene, shown, depth: scene, vectors, output: &output, size, render: size, scale: [1.0; 2], number, reset };
        let mut ran = false;
        self.bench.run(|list| unsafe {
            list.ResourceBarrier(&[transition(&output, INPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            ran = corrected(list, still, &given);
            list.ResourceBarrier(&[transition(&output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, INPUT_REST)]);
        });
        assert_eq!(ran, number > 2, "picture {number}");
        self.bench.read(&output, FORMAT)
    }
}

fn level(of: &[u32], n: usize) -> f64 {
    f64::from(of[n].to_le_bytes()[0])
}

fn off(of: &[u32], truth: &[u32], line: impl Iterator<Item = usize> + Clone) -> f64 {
    let sum = |of: &[u32]| line.clone().map(|n| level(of, n)).sum::<f64>();
    (sum(of) - sum(truth)).abs() / line.clone().count() as f64
}

#[test]
fn a_shadow_that_goes_with_the_car_stays_where_both_images_have_it() {
    let name = "a_shadow_that_goes_with_the_car_stays_where_both_images_have_it";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    let step = STEP as f64;
    for (across, dash) in [(false, false), (false, true), (true, false)] {
        trial.starts_again(if across { [-step, 0.0] } else { [0.0, -step] });
        let draws = |halves: isize| if across { drawn_going_across(halves) } else { drawn(halves, true, dash) };
        let away = if across { STEP / 2 } else { WIDE * STEP / 2 };
        for number in 0..5u64 {
            let [before, truth, next] = [0, 1, 2].map(|more| draws(2 * number as isize + more));
            let came = words(&one_from_two(&before, &next, away));
            let after = trial.goes(number, &words(&next), &came);
            if number < 3 {
                assert_eq!(after, came, "nothing is known to last yet");
                continue;
            }
            let truth = words(&truth);
            let lines: Vec<Vec<usize>> = if across {
                (0..WIDE).map(|x| (40..HIGH).map(|y| y * WIDE + x).collect()).collect()
            } else {
                (0..HIGH).map(|y| (8..120).map(|x| y * WIDE + x).collect()).collect()
            };
            let worst = |of: &[u32]| lines.iter().map(|line| off(of, &truth, line.iter().copied())).fold(0.0, f64::max);
            println!("across {across}, dash {dash}, picture {number}: {:.1} levels off as it came, {:.1} now", worst(&came), worst(&after));
            assert!(worst(&came) > 25.0 && worst(&after) < 8.0, "{:.1}, then {:.1}", worst(&came), worst(&after));
            if dash {
                let marks = (0..WIDE * HIGH).filter(|n| (140..WIDE).contains(&(n % WIDE)));
                let most = marks.map(|n| after[n].to_le_bytes()[0].abs_diff(came[n].to_le_bytes()[0])).max();
                assert!(most.is_some_and(|most| most <= 3), "the marks of the road go with it: {most:?}");
            }
        }
    }
}

#[test]
fn a_shadow_thinner_than_the_way_the_road_goes_stays_whole() {
    let name = "a_shadow_thinner_than_the_way_the_road_goes_stays_whole";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    for high in [8, 10, 16, 20] {
        trial.starts_again([0.0, -(STEP as f64)]);
        let shaded = |n: usize| (40..200).contains(&(n % WIDE)) && (70..70 + high).contains(&(n / WIDE));
        let shown = |halves: isize| -> Vec<f64> {
            drawn(halves, false, false).into_iter().enumerate().map(|(n, ground)| if shaded(n) { ground * 0.4 } else { ground }).collect()
        };
        trial.led_to(shown);
        let [before, truth, next] = [0, 1, 2].map(shown);
        let (came, truth) = (words(&one_from_two(&before, &next, WIDE * STEP / 2)), words(&truth));
        let after = trial.goes(3, &words(&next), &came);
        let line = |y: usize| (60..180).map(move |x| y * WIDE + x);
        let mean = |of: &[u32], lines: std::ops::Range<usize>| lines.clone().map(|y| off(of, &truth, line(y))).sum::<f64>() / lines.len() as f64;
        let (within, beside) = (70..70 + high, 70 + STEP / 2 + high..HIGH - STEP);
        let said = format!(
            "a shadow of {high} lines: {:.1} levels off as it came, {:.1} now; the road away from it {:.1}, {:.1} now",
            mean(&came, within.clone()),
            mean(&after, within.clone()),
            mean(&came, beside.clone()),
            mean(&after, beside.clone())
        );
        println!("{said}");
        assert!(mean(&after, within.clone()) < 0.5 * mean(&came, within) && mean(&after, beside.clone()) < mean(&came, beside) + 0.5, "{said}");
    }
}

#[test]
fn what_goes_by_stays_out_of_the_light_that_stays() {
    let name = "what_goes_by_stays_out_of_the_light_that_stays";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    trial.starts_again([0.0, -(STEP as f64)]);
    let stud = |halves: isize, n: usize| {
        (60..70).contains(&(n % WIDE)) && (108 + 12 * halves..116 + 12 * halves).contains(&((n / WIDE) as isize))
    };
    let shown = |halves: isize| -> Vec<f64> {
        drawn(halves, true, false).into_iter().enumerate().map(|(n, ground)| if stud(halves, n) { 250.0 } else { ground }).collect()
    };
    trial.led_to(shown);
    let [before, next] = [0, 2].map(shown);
    let came = words(&one_from_two(&before, &next, WIDE * STEP / 2));
    let after = trial.goes(3, &words(&next), &came);
    let there = (0..WIDE * HIGH).filter(|&n| stud(1, n));
    let least = there.map(|n| level(&after, n)).fold(255.0, f64::min);
    println!("the stud is at {least:.0} of 250 at least");
    assert!(least > 235.0, "the stud is at {least:.0} of 250");
}

#[test]
fn a_mark_that_goes_out_of_the_shadow_is_left_as_it_came() {
    let name = "a_mark_that_goes_out_of_the_shadow_is_left_as_it_came";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    const SHADE_ENDS: usize = 108;
    let mut trial = Trial::new();
    for (first, long) in [(72, 8), (80, 8), (88, 8), (96, 8), (104, 8), (60, 36), (76, 36)] {
        trial.starts_again([0.0, -(STEP as f64)]);
        let mark = |halves: isize, n: usize| {
            let from = first + STEP as isize / 2 * halves;
            (60..70).contains(&(n % WIDE)) && (from..from + long).contains(&((n / WIDE) as isize))
        };
        let shown = |halves: isize| -> Vec<f64> {
            let shade = |n: usize| if n % WIDE < 128 && n / WIDE < SHADE_ENDS { 0.4 } else { 1.0 };
            let ground = drawn(halves, false, false).into_iter().enumerate();
            ground.map(|(n, ground)| shade(n) * if mark(halves, n) { 250.0 } else { ground }).collect()
        };
        trial.led_to(shown);
        let [before, truth, next] = [0, 1, 2].map(shown);
        let came = words(&one_from_two(&before, &next, WIDE * STEP / 2));
        let after = trial.goes(3, &words(&next), &came);
        let marked = (0..WIDE * HIGH).filter(|&n| mark(1, n));
        let lost = marked.map(|n| level(&came, n).min(truth[n]) - level(&after, n)).fold(0.0, f64::max);
        println!("a mark of {long} lines from line {first}: {lost:.0} levels lost at most");
        assert!(lost <= 6.0, "a mark of {long} lines from line {first}: {lost:.0} levels lost");
    }
}

#[test]
fn a_shadow_of_the_scenery_that_two_images_have_at_one_place_goes_by() {
    let name = "a_shadow_of_the_scenery_that_two_images_have_at_one_place_goes_by";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    for down in [60, 20, 10, 6].map(|up| HIGH as isize - up) {
        trial.starts_again([0.0, -(STEP as f64)]);
        let shown = |halves: isize| -> Vec<f64> {
            let shade = |n: usize| {
                let (x, y) = ((n % WIDE) as isize, (n / WIDE) as isize - STEP as isize / 2 * halves);
                let spot = |at: isize| (x - 100).pow(2) + (y - at).pow(2) <= 64;
                if spot(down) || spot(down - STEP as isize) { 0.4 } else { 1.0 }
            };
            drawn(halves, false, false).into_iter().enumerate().map(|(n, ground)| ground * shade(n)).collect()
        };
        trial.led_to(shown);
        let [before, next] = [0, 2].map(shown);
        let came = words(&one_from_two(&before, &next, WIDE * STEP / 2));
        let after = trial.goes(3, &words(&next), &came);
        let most = (0..WIDE * HIGH).map(|n| (level(&after, n) - level(&came, n)).abs()).fold(0.0, f64::max);
        println!("spots from line {down}: {most:.0} levels changed at most");
        assert!(most <= 3.0, "spots from line {down}: {most:.0} levels changed");
    }
}

#[test]
fn what_is_drawn_over_the_scene_and_a_still_world_are_left_as_they_came() {
    let name = "what_is_drawn_over_the_scene_and_a_still_world_are_left_as_they_came";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    let next = words(&drawn(2, true, false));
    let over = |n: usize| (30..60).contains(&(n % WIDE)) && n / WIDE > 120;
    let shown: Vec<u32> = next.iter().enumerate().map(|(n, &word)| if over(n) { 0xffff_ffff } else { word }).collect();
    let came = words(&one_from_two(&drawn(0, true, false), &drawn(2, true, false), WIDE * STEP / 2));
    let came: Vec<u32> = came.iter().enumerate().map(|(n, &word)| if over(n) { 0xffff_ffff } else { word }).collect();
    trial.starts_again([0.0, -(STEP as f64)]);
    trial.led_to(|halves| drawn(halves, true, false));
    let after = trial.goes_with(3, &next, Some(&shown), &came);
    assert!((0..WIDE * HIGH).filter(|&n| over(n)).all(|n| after[n] == came[n]), "the interface");
    assert_ne!(after, came, "the shadow beside it is put back");
    trial.starts_again([0.0; 2]);
    trial.led_to(|halves| drawn(halves, true, false));
    assert_eq!(trial.goes(3, &next, &came), came, "nothing moves");
}

#[test]
fn a_list_of_the_compute_queue_is_left_alone() {
    let name = "a_list_of_the_compute_queue_is_left_alone";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let trial = Trial::new();
    let beside: ID3D12GraphicsCommandList = unsafe {
        let device = &crate::host::host().expect("the host").device;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE).expect("an allocator");
        device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COMPUTE, &allocator, None).expect("a list")
    };
    let (scene, vectors, output) = (&trial.scene, &trial.vectors, &trial.output);
    let size = SIZE;
    let given = Given { scene, shown: None, depth: scene, vectors, output, size, render: size, scale: [1.0; 2], number: 1, reset: false };
    assert!(!corrected(&beside, &trial.still, &given), "the title may be writing the vectors a compute queue would read");
}

#[test]
fn what_goes_by_in_front_of_the_ground_is_left_as_it_came() {
    let name = "what_goes_by_in_front_of_the_ground_is_left_as_it_came";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    let ground = [0.0, -(STEP as f64)];
    for (first, goes, bright) in [(108, 48, 250.0), (108, 48, 5.0), (88, 48, 250.0), (88, 48, 5.0), (100, 36, 116.0)] {
        trial.starts_again(ground);
        let bar = |halves: isize| first + halves * goes / 2..first + halves * goes / 2 + 8;
        let shown = |halves: isize| -> Vec<u32> {
            let picture = drawn(halves, false, false);
            let there = |n: usize| bar(halves).contains(&((n / WIDE) as isize));
            words(&(0..WIDE * HIGH).map(|n| if there(n) { bright } else { picture[n] }).collect::<Vec<_>>())
        };
        for (number, halves) in [-4, -2, 0].into_iter().enumerate() {
            trial.with_a_bar(ground, bar(halves), [0.0, -(goes as f64)]);
            trial.goes(number as u64, &shown(halves), &shown(halves));
        }
        let [came, next] = [1, 2].map(shown);
        trial.with_a_bar(ground, bar(2), [0.0, -(goes as f64)]);
        let after = trial.goes(3, &next, &came);
        let own = bar(1).start as usize * WIDE..bar(1).end as usize * WIDE;
        let light = |of: &[u32], n: usize| (0..25).map(|k| level(of, n + k % 5 + k / 5 * WIDE)).sum::<f64>() / 25.0;
        let whole = (0..WIDE * (HIGH - 5)).filter(|n| n % WIDE < WIDE - 5);
        let most = whole.map(|n| (light(&after, n) - light(&came, n)).abs()).fold(0.0, f64::max);
        let on_it = own.map(|n| (level(&after, n) - level(&came, n)).abs()).fold(0.0, f64::max);
        let touched = (0..WIDE * HIGH).filter(|&n| (level(&after, n) - level(&came, n)).abs() > 3.0).count();
        let said = format!("a bar of {bright} from line {first}: {on_it:.0} levels off, the light {most:.1} around it, {touched} points");
        println!("{said}");
        assert!(on_it <= 4.0 && most < 3.0 && touched <= 50, "{said}");
    }
}

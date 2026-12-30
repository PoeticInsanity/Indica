// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::motion_repair::tests::{Bench, HIGH, SIZE, WIDE, bench, half, made};
use super::super::texture;
use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const STEP: usize = 24;

pub(in crate::presentation::framegen) fn corrected(list: &ID3D12GraphicsCommandList, edges: &Edges, given: &Given) -> bool {
    let host = crate::host::host().expect("the host");
    edges.record_with(list, given, build(host).expect("the passes"))
}

#[test]
fn a_picture_is_read_as_the_one_before_only_by_the_next() {
    let told = [(None, 0), (None, 7), (Some(6), 7), (Some(6), 8), (Some(7), 7), (Some(u64::MAX), 0)].map(|(last, number)| follows(last, number, false));
    assert_eq!(told, [false, false, true, false, false, true]);
    assert!(!follows(Some(6), 7, true), "nothing is read across a cut");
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

fn drawn(halves: usize, shade: bool, dash: bool) -> Vec<f64> {
    let far = 10_000 - halves * STEP / 2;
    (0..WIDE * HIGH).map(|n| (n % WIDE, n / WIDE)).map(|(x, y)| ground(x, y + far, dash) * lit(x, y, shade)).collect()
}

fn words(picture: &[f64]) -> Vec<u32> {
    picture.iter().map(|&grey| u32::from_le_bytes([grey.round() as u8, (grey * 0.9).round() as u8, (grey * 0.8).round() as u8, 255])).collect()
}

fn drawn_going_across(halves: usize) -> Vec<f64> {
    let far = 10_000 - halves * STEP / 2;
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
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
    scene: ID3D12Resource,
    output: ID3D12Resource,
    edges: Edges,
}

impl Trial {
    fn new() -> Self {
        let bench = bench();
        let depth = made(DXGI_FORMAT_R32_FLOAT);
        let vectors = made(DXGI_FORMAT_R16G16_FLOAT);
        let scene = made(FORMAT);
        let written = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..unsafe { scene.GetDesc() } };
        let output = texture(&written, INPUT_REST).expect("a texture");
        Self { bench, depth, vectors, scene, output, edges: Edges::default() }
    }

    fn starts_again(&mut self, ground: [f64; 2]) {
        self.with_a_bar(ground, 0..0, ground);
        self.edges = Edges::default();
    }

    fn with_a_bar(&mut self, ground: [f64; 2], bar: std::ops::Range<usize>, goes: [f64; 2]) {
        let of = |there: u32, elsewhere: u32| (0..WIDE * HIGH).map(|n| if bar.contains(&(n / WIDE)) { there } else { elsewhere }).collect::<Vec<_>>();
        let vector = |[x, y]: [f64; 2]| u32::from(half(x)) | u32::from(half(y)) << 16;
        self.bench.written(&self.vectors, DXGI_FORMAT_R16G16_FLOAT, &of(vector(goes), vector(ground)));
        self.bench.written(&self.depth, DXGI_FORMAT_R32_FLOAT, &of(0.5f32.to_bits(), 0.1f32.to_bits()));
    }

    fn given(&self, number: u64) -> Given<'_> {
        let (scene, depth, vectors, output) = (&self.scene, &self.depth, &self.vectors, &self.output);
        Given { scene, shown: None, depth, vectors, output, size: SIZE, render: SIZE, scale: [1.0; 2], number, reset: number == 0 }
    }

    fn goes(&mut self, number: u64, next: &[u32], came: &[u32]) -> Vec<u32> {
        self.bench.written(&self.scene, FORMAT, next);
        self.bench.written(&self.output, FORMAT, came);
        let output = self.output.clone();
        let (scene, depth, vectors, edges) = (&self.scene, &self.depth, &self.vectors, &self.edges);
        let given = Given { scene, shown: None, depth, vectors, output: &output, size: SIZE, render: SIZE, scale: [1.0; 2], number, reset: number == 0 };
        let mut ran = false;
        self.bench.run(|list| unsafe {
            list.ResourceBarrier(&[transition(&output, INPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            ran = corrected(list, edges, &given);
            list.ResourceBarrier(&[transition(&output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, INPUT_REST)]);
        });
        assert_eq!(ran, number > 0, "picture {number}");
        self.bench.read(&output, FORMAT)
    }
}

#[test]
fn no_line_cuts_a_shadow_where_one_image_alone_has_the_ground() {
    let name = "no_line_cuts_a_shadow_where_one_image_alone_has_the_ground";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    let beside: ID3D12GraphicsCommandList = unsafe {
        let device = &crate::host::host().expect("the host").device;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE).expect("an allocator");
        device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COMPUTE, &allocator, None).expect("a list")
    };
    for (shade, dash) in [(true, false), (true, true), (false, true)] {
        trial.starts_again([0.0, -(STEP as f64)]);
        let mut last = Vec::new();
        for number in 0..3u64 {
            let pictures = [0, 2].map(|more| drawn(2 * number as usize + more, shade, dash));
            let given_out = words(&one_from_two(&pictures[0], &pictures[1], WIDE * STEP / 2));
            let read = trial.goes(number, &words(&pictures[1]), &given_out);
            assert!(!corrected(&beside, &trial.edges, &trial.given(number + 1)), "the title may be writing the vectors a compute queue would read");
            if number == 0 {
                assert_eq!(read, given_out, "picture {number} is left as it came");
            }
            last = vec![(drawn(2 * number as usize + 1, false, dash), given_out, read)];
        }
        let (lit_ground, came, after) = last.pop().expect("the last picture");
        let light = |of: &[u32], y: usize| -> f64 {
            let row = y * WIDE + 8..y * WIDE + 120;
            let seen: f64 = row.clone().map(|n| f64::from(of[n].to_le_bytes()[0])).sum();
            seen / lit_ground[row].iter().sum::<f64>()
        };
        let alone = HIGH - STEP / 2;
        let line = |of: &[u32]| (light(of, alone) - light(of, alone - 1)).abs();
        let steepest = |of: &[u32]| (alone - 6..HIGH - 1).map(|y| (light(of, y + 1) - light(of, y)).abs()).fold(0.0, f64::max);
        println!("shade {shade}, dash {dash}: a line of {:.3} as it came, {:.3} now; the steepest step below it {:.3}", line(&came), line(&after), steepest(&after));
        if shade {
            assert!(line(&came) > 0.25 && steepest(&after) < 0.08, "{:.3}, then {:.3}", line(&came), steepest(&after));
        }
        let of_the_part = |of: &[u32], columns: std::ops::Range<usize>, rows: std::ops::Range<usize>| -> Vec<u32> {
            rows.flat_map(|y| columns.clone().map(move |x| y * WIDE + x)).map(|n| of[n]).collect()
        };
        let same = |columns: std::ops::Range<usize>, rows: std::ops::Range<usize>, what: &str| {
            assert!(of_the_part(&after, columns.clone(), rows.clone()) == of_the_part(&came, columns, rows), "{what}, shade {shade}, dash {dash}");
        };
        same(140..WIDE, 0..HIGH, "where both images show the ground alike, it is left as it came, marks and all");
        same(0..WIDE, 2 * STEP..HIGH - 2 * STEP, "away from the edges nothing changes");
        same(0..WIDE, alone + 1..HIGH, "what one image alone has stays that image's");
    }
}

#[test]
fn a_light_neither_image_has_there_stays_out() {
    let name = "a_light_neither_image_has_there_stays_out";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    let bumper = HIGH - 2 * STEP..HIGH - STEP / 2 - 4;
    let shown = |halves: usize, bright: f64| -> Vec<u32> {
        let picture = drawn(halves, true, false);
        let lit = |n: usize| if n % WIDE < 128 && bumper.contains(&(n / WIDE)) { bright } else { picture[n] };
        words(&(0..WIDE * HIGH).map(lit).collect::<Vec<_>>())
    };
    let under = |columns: std::ops::Range<usize>| (HIGH - STEP / 2 + 1..HIGH).flat_map(move |y| columns.clone().map(move |x| y * WIDE + x));
    for (bright, stays_out) in [(250.0, true), (40.0, false)] {
        trial.starts_again([0.0, -(STEP as f64)]);
        let [before, next] = [0, 2].map(|halves| shown(halves, bright));
        trial.goes(0, &before, &before);
        let after = trial.goes(1, &next, &next);
        let changed = |columns| under(columns).filter(|&n| after[n] != next[n]).count();
        let (beside, changed) = (changed(128..WIDE), changed(0..128));
        println!("a bumper of {bright}: {changed} points changed under it, {beside} beside it");
        assert!(beside > 0, "the ground beside it goes on");
        assert_eq!(changed == 0, stays_out, "a bumper of {bright} above dark ground: {changed} points changed under it");
    }
}

#[test]
fn ground_that_goes_along_an_edge_is_left_as_it_came() {
    let name = "ground_that_goes_along_an_edge_is_left_as_it_came";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    for slant in [0.0, 0.25, -0.25] {
        trial.starts_again([-(STEP as f64), slant]);
        let pictures = [0, 2].map(drawn_going_across);
        let came = words(&one_from_two(&pictures[0], &pictures[1], STEP / 2));
        let next = words(&pictures[1]);
        trial.goes(0, &words(&pictures[0]), &came);
        let after = trial.goes(1, &next, &came);
        let far = (0..WIDE * HIGH).filter(|n| (40..WIDE - 40).contains(&(n % WIDE)));
        let most = far.map(|n| after[n].to_le_bytes()[0].abs_diff(came[n].to_le_bytes()[0])).max();
        println!("slant {slant}: {most:?} levels at most, along the top and the bottom");
        assert!(most.is_some_and(|most| most <= 3), "slant {slant}: {most:?}");
    }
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
        let bar = |halves: usize| first + halves * goes / 2..first + halves * goes / 2 + 8;
        let shown = |halves: usize| -> Vec<u32> {
            let picture = drawn(halves, false, false);
            words(&(0..WIDE * HIGH).map(|n| if bar(halves).contains(&(n / WIDE)) { bright } else { picture[n] }).collect::<Vec<_>>())
        };
        let [before, came, next] = [0, 1, 2].map(shown);
        trial.with_a_bar(ground, bar(0), [0.0, -(goes as f64)]);
        trial.goes(0, &before, &before);
        trial.with_a_bar(ground, bar(2), [0.0, -(goes as f64)]);
        let after = trial.goes(1, &next, &came);
        let changed: Vec<_> = (0..WIDE * HIGH).filter(|&n| after[n].to_le_bytes()[0].abs_diff(came[n].to_le_bytes()[0]) > 3).collect();
        println!("a bar of {bright} from line {first}: {} points changed, the first {:?}", changed.len(), changed.first().map(|n| n / WIDE));
        assert!(changed.is_empty(), "a bar of {bright} from line {first}: {} points changed", changed.len());
    }
}

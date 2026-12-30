// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::camera::View;
use super::super::motion_repair::tests::{Bench, HIGH, SIZE, WIDE, bench, camera, half, made, still_at};
use super::super::{Inputs, copies_for_test, inputs_for_test, texture};
use super::*;
use crate::host::transition;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const GROUND: f64 = 5.0;
const NEAR: f64 = 2.0;
const WENT: f64 = 0.8;
const POST: std::ops::Range<usize> = 112..144;
const ROWS: std::ops::Range<usize> = 40..104;
const GHOST: u32 = 0xff_c8_c8_c8;
const LATER: u32 = 0xff_5a_5a_5a;
const EARLIER: u32 = 0xff_3c_3c_3c;
const POSTS: u32 = 0xff_fa_fa_fa;

pub(in crate::presentation::framegen) fn mends(list: &ID3D12GraphicsCommandList, uncovered: &Uncovered, given: &Given) -> bool {
    let host = crate::host::host().expect("the host");
    uncovered.record_with(list, given, build(host).expect("the passes"))
}

fn of_the_post(n: usize) -> bool {
    POST.contains(&(n % WIDE)) && ROWS.contains(&(n / WIDE))
}

fn drawn(ground: u32) -> Vec<u32> {
    (0..WIDE * HIGH).map(|n| if of_the_post(n) { POSTS } else { ground }).collect()
}

struct Trial {
    bench: Bench,
    inputs: Inputs,
    scene: ID3D12Resource,
    shown: ID3D12Resource,
    output: ID3D12Resource,
    uncovered: Uncovered,
    gone_on: usize,
    goes_by: f64,
}

impl Trial {
    fn new() -> Trial {
        let bench = bench();
        let guides = [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT].map(made);
        let (scene, shown) = (made(FORMAT), made(FORMAT));
        let written = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..unsafe { scene.GetDesc() } };
        let output = texture(&written, INPUT_REST).expect("a texture");
        let inputs = inputs_for_test(copies_for_test(1, guides), SIZE, 1);
        Trial { bench, inputs, scene, shown, output, uncovered: Uncovered::default(), gone_on: 0, goes_by: 0.0 }
    }

    fn view(&self, x: f64) -> View {
        View::of(&camera(0.0, x), &self.inputs).expect("a view")
    }

    fn goes(&mut self, number: u64, times: f64, (scene, shown): (&[u32], &[u32])) -> (bool, Vec<u32>, f64) {
        let (now, before) = (self.view(number as f64 * WENT), self.view((number as f64 - 1.0) * WENT));
        let gone_on = self.gone_on;
        let of_the_post = |n: usize| n % WIDE >= gone_on && of_the_post(n - gone_on);
        let far = |n: usize| if of_the_post(n) { NEAR } else { GROUND };
        let still = still_at(&now, &before, far);
        let vector = |n: usize| if of_the_post(n) { [-self.goes_by, 0.0] } else { still[n].map(|part| part * times) };
        let words: Vec<u32> = (0..WIDE * HIGH).map(vector).map(|[x, y]| u32::from(half(x)) | u32::from(half(y)) << 16).collect();
        let deep: Vec<u32> = (0..WIDE * HIGH).map(|n| ((now.to_clip[3][2] / far(n) - now.to_clip[2][2]) as f32).to_bits()).collect();
        let copies = self.inputs.copies.clone();
        self.bench.written(&copies.depth, DXGI_FORMAT_R32_FLOAT, &deep);
        self.bench.written(&copies.vectors, DXGI_FORMAT_R16G16_FLOAT, &words);
        self.bench.written(&self.scene, FORMAT, scene);
        self.bench.written(&self.shown, FORMAT, shown);
        let came: Vec<u32> = (0..WIDE * HIGH).map(|n| if of_the_post(n) { POSTS } else { GHOST }).collect();
        self.bench.written(&self.output, FORMAT, &came);
        let of = Of::new(&self.inputs, now, Some(before)).expect("two views");
        let (scene, shown, output, uncovered) = (&self.scene, &self.shown, self.output.clone(), &self.uncovered);
        let (depth, vectors) = (&copies.depth, &copies.vectors);
        let given = Given { scene, shown: Some(shown), depth, vectors, output: &output, size: SIZE, of, number, reset: number == 0 };
        let mut ran = false;
        self.bench.run(|list| unsafe {
            list.ResourceBarrier(&[transition(&output, INPUT_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            ran = mends(list, uncovered, &given);
            list.ResourceBarrier(&[transition(&output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, INPUT_REST)]);
        });
        (ran, self.bench.read(&output, FORMAT), still[0][0])
    }
}

#[test]
fn ground_hidden_in_the_image_before_is_taken_from_the_next() {
    let name = "ground_hidden_in_the_image_before_is_taken_from_the_next";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let mut trial = Trial::new();
    let (first, next) = (drawn(EARLIER), drawn(LATER));
    let (ran, read, went) = trial.goes(0, 1.0, (&first, &first));
    assert!(!ran && went.abs() > 12.0, "{went}");
    assert!((0..WIDE * HIGH).all(|n| read[n] == if of_the_post(n) { POSTS } else { GHOST }), "the first is left as it came");
    let (ran, read, _) = trial.goes(1, 1.0, (&next, &next));
    assert!(ran);
    let was = |x: usize| x as f64 + 0.5 + went / 2.0;
    let inside = |x: usize, by: f64| was(x) > POST.start as f64 + by && was(x) < POST.end as f64 - by;
    let mut taken = 0;
    for (n, &read) in read.iter().enumerate() {
        let (x, y) = (n % WIDE, n / WIDE);
        if of_the_post(n) {
            assert_eq!(read, POSTS, "the post at {x}, {y}");
        } else if inside(x, 0.5) && ROWS.contains(&y) && y > ROWS.start + 2 && y < ROWS.end - 3 {
            assert_eq!(read, LATER, "{x}, {y}: hidden before");
            taken += 1;
        } else if !inside(x, -4.0) || y + 4 < ROWS.start || y > ROWS.end + 4 {
            assert_eq!(read, GHOST, "{x}, {y}: seen in both");
        }
    }
    println!("{taken} points taken from the next image, the ground went {went:.1} points");
    assert!(taken > 300, "{taken}");
    let changed = |of: &[u32]| of.iter().filter(|&&read| read != POSTS && read != GHOST).count();
    let (ran, read, _) = trial.goes(2, 0.5, (&next, &next));
    assert!(ran);
    assert_eq!(changed(&read), 0, "what moves by itself is left as it came");
    let words: Vec<u32> = (0..WIDE * HIGH).map(|n| if n / WIDE < 72 { 0xff_00_00_ff } else { next[n] }).collect();
    let (ran, read, _) = trial.goes(3, 1.0, (&next, &words));
    assert!(ran);
    assert_eq!(changed(&read[..72 * WIDE]), 0, "nothing changes under the interface");
    assert!(changed(&read[72 * WIDE..]) > 100, "and the rest is mended");
    trial.goes_by = 48.0;
    for (number, gone_on, what) in [(4, 48, "a post that goes by"), (5, 0, "the next one"), (6, 0, "a post where another one was")] {
        trial.gone_on = gone_on;
        let (ran, read, _) = trial.goes(number, 1.0, (&next, &next));
        assert!(ran);
        assert_eq!(changed(&read), 0, "{what} stands there half way: the ground behind it is not brought forward");
    }
}

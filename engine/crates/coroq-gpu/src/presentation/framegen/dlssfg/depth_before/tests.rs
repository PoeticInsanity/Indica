// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::motion_repair::tests::{HIGH, SIZE, WIDE, bench, camera, depth_at, half, made, still_world};
use super::super::{copies_for_test, inputs_for_test};
use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

pub(in crate::presentation::framegen::dlssfg) fn given_before<'a>(
    list: &ID3D12GraphicsCommandList,
    copies: &'a InputCopies,
    of: &Of,
) -> &'a ID3D12Resource {
    let host = crate::host::host().expect("the host");
    record_with(list, copies, of, build(host).expect("the pass")).expect("the depth of the image before")
}

#[test]
fn each_point_has_the_depth_it_had_in_the_image_before() {
    let name = "each_point_has_the_depth_it_had_in_the_image_before";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    const STEP: f64 = 0.5;
    let mut bench = bench();
    let guides = [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT].map(made);
    let inputs = inputs_for_test(copies_for_test(1, guides), SIZE, 1);
    let view = |x: f64| View::of(&camera(90.0, x), &inputs).expect("a view");
    let (now, before) = (view(0.0), view(STEP));
    let still = still_world(&now, &before);
    let of_a_car = |n: usize| n % WIDE < WIDE / 3;
    let coming = |n: usize| n % WIDE > 2 * WIDE / 3;
    let words: Vec<u32> = still
        .iter()
        .enumerate()
        .map(|(n, &[x, y])| {
            let times = if of_a_car(n) { 0.0 } else if coming(n) { 2.0 } else { 1.0 };
            u32::from(half(x * times)) | u32::from(half(y * times)) << 16
        })
        .collect();
    let to_depth = |z: f64| now.to_clip[3][2] / z - now.to_clip[2][2];
    let deep: Vec<u32> = (0..WIDE * HIGH).map(|n| (to_depth(depth_at(n)) as f32).to_bits()).collect();
    bench.written(&inputs.copies.depth, DXGI_FORMAT_R32_FLOAT, &deep);
    bench.written(&inputs.copies.vectors, DXGI_FORMAT_R16G16_FLOAT, &words);
    let of = Of::new(&inputs, now, Some(before)).expect("two views");
    let mut out = None;
    bench.run(|list| out = Some(given_before(list, &inputs.copies, &of).clone()));
    let out = bench.read(&out.expect("written"), DXGI_FORMAT_R32_FLOAT);
    for n in 0..WIDE * HIGH {
        let [x, y] = still[n];
        if x.hypot(y) < 2.0 {
            continue;
        }
        let z = now.to_clip[3][2] / (f64::from(f32::from_bits(out[n])) + now.to_clip[2][2]);
        let went = if of_a_car(n) { 0.0 } else if coming(n) { 2.0 * STEP } else { STEP };
        assert!((z - depth_at(n) - went).abs() < 0.08, "texel {n}: {z:.3} from {:.3}, {went} further", depth_at(n));
    }
}

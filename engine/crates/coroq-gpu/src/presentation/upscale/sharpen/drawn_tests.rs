// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::diag::card_time;
use crate::host::transition;
use crate::presentation::upscale::rr::bench::{Bench, half};

type Color = [f32; 3];

const SIZE: [u32; 2] = [70, 45];
const LEVEL: f32 = 1.0 / 255.0;
const STRENGTHS: [f32; 3] = [0.1, 0.5, 1.0];
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

fn prepared<'a>(
    pass: &'a SharpenPass,
    b: &Bench,
    [output, copy]: [&ID3D12Resource; 2],
    (sharpener, hdr, strength): (Sharpener, bool, f32),
) -> Prepared<'a> {
    let desc = unsafe { output.GetDesc() };
    let pipeline = pass.select_pipeline(&b.device, sharpener, hdr).expect("its pipeline");
    let (constants, tile) = constants_for(sharpener, strength, desc.Width as u32, desc.Height, hdr);
    Prepared { pipeline, copy: copy.clone(), desc, constants, tile }
}

fn drawn<T: Copy + Default>(
    sharpener: Sharpener,
    hdr: bool,
    strength: f32,
    format: DXGI_FORMAT,
    texel: impl Fn(u32, u32) -> T,
) -> Vec<T> {
    let mut b = Bench::new();
    let output = b.picture(format, SIZE, texel);
    let copy = b.picture(format, SIZE, |_, _| T::default());
    let pass = SharpenPass::new(&b.device).expect("the pass");
    let prepared = prepared(&pass, &b, [&output, &copy], (sharpener, hdr, strength));
    unsafe {
        b.list.ResourceBarrier(&[transition(&output, READ, WRITTEN), transition(&copy, READ, D3D12_RESOURCE_STATE_COMMON)]);
        pass.encode(&b.device, &b.list, &output, &prepared);
        b.list.ResourceBarrier(&[transition(&output, WRITTEN, READ)]);
    }
    b.read(&[&output]).remove(0)
}

fn mixed(x: u32, y: u32, channel: u32) -> u32 {
    let mixed = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ channel.wrapping_mul(0x27D4_EB2F);
    let mixed = (mixed ^ mixed >> 15).wrapping_mul(0xC2B2_AE3D);
    mixed ^ mixed >> 13
}

fn scene(x: u32, y: u32) -> Color {
    std::array::from_fn(|i| match x / 14 {
        0 => 0.7,
        1 => (x * y) as f32 / 4096.0 + i as f32 * 0.1,
        2 => (mixed(x, y, i as u32) % 1001) as f32 / 1000.0,
        3 => ((x + y) / 3 % 2) as f32,
        _ => [0.0, 0.2, 0.9][(mixed(x, y, 7) as usize + i) % 3],
    })
}

fn cross<T: Copy>(picture: impl Fn(u32, u32) -> T, x: u32, y: u32) -> [T; 5] {
    let [right, bottom] = SIZE.map(|side| side - 1);
    [(x, y.saturating_sub(1)), (x.saturating_sub(1), y), (x, y), ((x + 1).min(right), y), (x, (y + 1).min(bottom))]
        .map(|(x, y)| picture(x, y))
}

fn amds([b, d, e, f, h]: [Color; 5], sharpness: f32, exact: bool, denoise: bool) -> Color {
    let least = |values: &[f32]| values.iter().copied().fold(f32::INFINITY, f32::min);
    let most = |values: &[f32]| values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let within = |v: f32| v.max(0.0).min(1.0);
    let one_over = |v: f32| {
        let near = f32::from_bits(0x7EF1_9FFF_u32.wrapping_sub(v.to_bits()));
        if exact { 1.0 / v } else { near * (-near * v + 2.0) }
    };
    let lumas = [b, d, f, h, e].map(|c| c[2] * 0.5 + (c[0] * 0.5 + c[1]));
    let (around, luma) = (&lumas[..4], lumas[4]);
    let off = 0.25 * around[0] + 0.25 * around[1] + 0.25 * around[2] + 0.25 * around[3] - luma;
    let noise = within(off.abs() * one_over(most(&lumas) - least(&lumas)));
    let limiter = within(luma / least(around));
    let lobes: Color = std::array::from_fn(|i| {
        let ring = [b, d, f, h].map(|c| c[i]);
        let (dark, bright) = (least(&ring), most(&ring));
        (-(dark * (1.0 / (4.0 * bright)) * limiter)).max((1.0 - bright) * (1.0 / (4.0 * dark - 4.0)))
    });
    let lobe = most(&lobes).min(0.0).max(-0.1875) * sharpness * if denoise { 1.0 - 0.5 * noise } else { 1.0 };
    let scale = one_over(4.0 * lobe + 1.0);
    std::array::from_fn(|i| (lobe * b[i] + lobe * d[i] + lobe * h[i] + lobe * f[i] + e[i]) * scale)
}

fn furthest<'a>(pairs: impl Iterator<Item = (&'a [f32; 4], Color)>) -> f32 {
    pairs.flat_map(|(a, b)| [0, 1, 2].map(|i| (a[i] - b[i]).abs())).fold(0.0, f32::max)
}

#[test]
fn rcas_draws_amds_picture() {
    let places = || (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y)));
    for strength in STRENGTHS {
        let alpha = |x: u32, y: u32| (x + y) as f32 / 115.0;
        let picture = drawn(Sharpener::Rcas, false, strength, DXGI_FORMAT_R32G32B32A32_FLOAT, |x, y| {
            let [r, g, b] = scene(x, y);
            [r, g, b, alpha(x, y)]
        });
        let apart = |exact, denoise| {
            let amds = places().map(|(x, y)| amds(cross(scene, x, y), rcas::sharpness_of(strength), exact, denoise));
            furthest(picture.iter().zip(amds))
        };
        let [ours, approximate, without_denoise] = [apart(true, true), apart(false, true), apart(true, false)];
        println!(
            "strength {strength}: {:.4} of a level from the formula, {:.3} from it with AMD's quick reciprocals, {:.1} from it without the denoising",
            ours / LEVEL, approximate / LEVEL, without_denoise / LEVEL
        );
        assert!(ours < LEVEL / 100.0 && approximate <= LEVEL && without_denoise > LEVEL);
        assert!(places().zip(&picture).all(|((x, y), texel)| texel[3] == alpha(x, y)), "the alpha is kept");
    }
}

#[test]
fn rcas_counts_in_stops_as_fsr_does() {
    assert_eq!([1.0, 0.5, 0.0, 7.0].map(rcas::sharpness_of), [1.0, 0.5, 0.25, 1.0]);
    assert!((rcas::sharpness_of(0.1) - 0.287_17).abs() < 1e-4);
}

fn light(x: u32, y: u32) -> [u16; 4] {
    const ODD: [u16; 6] = [0x7C00, 0xFC00, 0x7E00, 0x7BFF, 0xC000, 0x0000];
    let one = |i: u32| match (x / 14, mixed(x, y, i)) {
        (0, _) => 0x4900,
        (1, any) if any.is_multiple_of(5) => ODD[any as usize / 5 % ODD.len()],
        (_, any) => 0x2C00 + (any % 0x1C00) as u16,
    };
    [one(0), one(1), one(2), (mixed(x, y, 9) & 0x3BFF) as u16]
}

#[test]
fn rcas_keeps_a_bright_picture_whole() {
    const BRIGHTEST: f32 = 65504.0;
    let cleaned = |bits: u16| match bits {
        0x7C01.. => 0.0,
        0x7C00 => BRIGHTEST,
        _ => half(bits),
    };
    let seen = |x: u32, y: u32| {
        let [r, g, b, _] = light(x, y);
        [r, g, b].map(cleaned)
    };
    let brightest = |c: Color| c[0].max(c[1]).max(c[2]);
    let to = |c: Color| {
        let m = brightest(c);
        c.map(|v| if m > 0.0 { v * (((1.0 + m).log2() / 16.0).sqrt() / m) } else { 0.0 })
    };
    for strength in STRENGTHS {
        let picture = drawn(Sharpener::Rcas, true, strength, DXGI_FORMAT_R16G16B16A16_FLOAT, light);
        for (at, texel) in picture.iter().enumerate() {
            let (x, y) = (at as u32 % SIZE[0], at as u32 / SIZE[0]);
            let taps = cross(seen, x, y);
            let most = taps.map(brightest).into_iter().fold(0.0, f32::max) * 1.25 + 0.25;
            let sharp = amds(taps.map(to), rcas::sharpness_of(strength), true, true).map(|v| v.max(0.0));
            let high = brightest(sharp);
            let back = ((high.min(1.0).powi(2) * 16.0).exp2() - 1.0).min(most).min(BRIGHTEST);
            for i in 0..3 {
                let (is, should) = (half(texel[i]), if high > 1e-7 { sharp[i] * back / high } else { 0.0 });
                assert!((0.0..=BRIGHTEST).contains(&is), "{x},{y}: {is}");
                assert!((is - should).abs() <= should * 2e-3 + 1e-4, "strength {strength} at {x},{y}: {is} in place of {should}");
            }
            assert_eq!(texel[3], light(x, y)[3], "the alpha is kept");
        }
        let even = &picture[SIZE[0] as usize * 20 + 5][..3];
        assert!(even.iter().all(|bits| (0x48FF..=0x4900).contains(bits)), "an even light stays as it is, but for its last bit: {even:x?}");
    }
}

#[test]
fn each_sharpener_leaves_an_even_picture_and_sharpens_more_with_its_strength() {
    let wave = |x: u32| 0.45 + 0.1 * (x as f32 * std::f32::consts::TAU / 7.0).sin();
    let steepest = |row: &[f32]| row.windows(2).map(|two| (two[1] - two[0]).abs()).fold(0.0, f32::max);
    let before = steepest(&(0..SIZE[0]).map(wave).collect::<Vec<_>>());
    for (sharpener, hdr) in Sharpener::ALL.into_iter().flat_map(|s| [(s, false), (s, true)]) {
        let picture = |strength, texel: &dyn Fn(u32) -> f32| {
            drawn(sharpener, hdr, strength, DXGI_FORMAT_R32G32B32A32_FLOAT, |x, _| [texel(x), texel(x), texel(x), 1.0])
        };
        let even = picture(1.0, &|_| 0.4);
        let moved = furthest(even.iter().map(|texel| (texel, [0.4; 3])));
        assert!(moved < LEVEL, "{} (HDR {hdr}) moves an even picture by {moved}", sharpener.name());
        let steeper = |picture: Vec<[f32; 4]>| {
            let row = &picture[20 * SIZE[0] as usize..][..SIZE[0] as usize];
            steepest(&row.iter().map(|texel| texel[1]).collect::<Vec<_>>()) / before
        };
        let [weak, middle, strong] = STRENGTHS.map(|strength| steeper(picture(strength, &wave)));
        println!("{} (HDR {hdr}): a wave is {weak:.3}, {middle:.3} and {strong:.3} times as steep", sharpener.name());
        assert!(1.0 < weak && weak < middle && middle < strong);
    }
}

#[test]
#[ignore = "times each sharpener, its copy included, on the card of COROQ_PREFERRED_PCI"]
fn what_each_sharpener_costs() {
    const ROUNDS: usize = 9;
    let host = crate::host::host().expect("a card");
    let pass = SharpenPass::new(&host.device).expect("the pass");
    let kinds: Vec<_> = Sharpener::ALL.into_iter().flat_map(|s| [(s, false, 0.5), (s, true, 0.5)]).collect();
    let ms = 1e3 / unsafe { host.graphics().0.GetTimestampFrequency() }.expect("the card's clock") as f64;
    for size in [[1920, 1080], [2560, 1440]] {
        let mut b = Bench::on(host.device.clone());
        let output = b.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, light);
        let copy = b.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, |_, _| [0u16; 4]);
        let each: Vec<_> = kinds.iter().map(|&kind| prepared(&pass, &b, [&output, &copy], kind)).collect();
        let count = 2 * ROUNDS * each.len();
        let stamps = card_time::stamps(count as u32).expect("room for the times");
        let mark = |at: usize| unsafe {
            b.list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }]);
            b.list.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, at as u32);
        };
        unsafe {
            b.list.ResourceBarrier(&[transition(&output, READ, WRITTEN), transition(&copy, READ, D3D12_RESOURCE_STATE_COMMON)]);
            for (n, prepared) in std::iter::repeat_n(&each, ROUNDS).flatten().enumerate() {
                mark(2 * n);
                pass.encode(&b.device, &b.list, &output, prepared);
                mark(2 * n + 1);
            }
            b.list.ResolveQueryData(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, count as u32, &stamps.back, 0);
            b.list.ResourceBarrier(&[transition(&output, WRITTEN, READ)]);
        }
        b.read::<[u16; 4]>(&[&output]);
        let times = unsafe { std::slice::from_raw_parts(stamps.at, count) };
        for (i, (sharpener, hdr, _)) in kinds.iter().enumerate() {
            let took = |round: usize| times[2 * (round * kinds.len() + i)..][..2].to_vec();
            let mut took: Vec<u64> = (0..ROUNDS).map(took).map(|two| two[1].saturating_sub(two[0])).collect();
            took.sort_unstable();
            let [least, middle, most] = [0, ROUNDS / 2, ROUNDS - 1].map(|at| took[at] as f64 * ms);
            println!("{}x{} {} (HDR {hdr}): {middle:.3} ms, from {least:.3} to {most:.3}", size[0], size[1], sharpener.name());
        }
    }
}

#[test]
fn each_word_names_its_sharpener() {
    assert_eq!(Sharpener::ALL.map(Sharpener::word), WORDS);
    assert_eq!(WORDS.map(Sharpener::of_word), Sharpener::ALL.map(Some));
    assert_eq!([Some(" RCAS "), Some("0"), Some("lanczos"), None].map(forced_of), [Some(Sharpener::Rcas), Some(Sharpener::Nis), None, None]);
    for wanted in Sharpener::ALL {
        assert_eq!([dlss::DLSS, dlss::XESS].map(|by| pass_for(by, 0.5, wanted)), [Some(wanted), Some(Sharpener::Nis)]);
        assert_eq!(pass_for(dlss::DLSS, 0.0, wanted), None);
    }
}

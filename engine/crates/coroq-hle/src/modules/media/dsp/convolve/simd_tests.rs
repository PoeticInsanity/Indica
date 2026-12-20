// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{B, Convolver, Kernels, N, fft, simd};

const TOLERANCE: f32 = 1e-5;

fn noise(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed as i32) as f32 / 2_147_483_648.0
}

fn simd() -> Option<Kernels> {
    Some(Kernels::select(None)).filter(|k| k.simd())
}

#[test]
fn zero_selects_the_scalar_path() {
    for setting in [Some("0"), Some(" 0 ")] {
        assert!(!Kernels::select(setting).simd());
    }
    #[cfg(target_arch = "x86_64")]
    assert_eq!(
        Kernels::select(None).simd(),
        std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
    );
}

#[test]
fn transforms_match_the_scalar_radix_two() {
    if simd().is_none() {
        return;
    }
    let mut seed = 7;
    for _ in 0..8 {
        let mut re = [0f32; N];
        let mut im = [0f32; N];
        re[..B].fill_with(|| noise(&mut seed));
        let (mut sr, mut si) = (re, im);
        fft().run(&mut sr, &mut si, false);
        simd::forward(fft(), &mut re, &mut im);
        for k in 0..N {
            assert!((re[k] - sr[k]).abs() < 1e-3 && (im[k] - si[k]).abs() < 1e-3, "forward bin {k}");
        }
        let (mut sr, mut si) = (re, im);
        fft().run(&mut sr, &mut si, true);
        simd::inverse(fft(), &mut re, &mut im);
        for k in 0..N {
            assert!((re[k] - sr[k]).abs() / (N as f32) < TOLERANCE, "inverse sample {k}");
            assert!((im[k] - si[k]).abs() / (N as f32) < TOLERANCE, "inverse sample {k}");
        }
    }
}

#[test]
fn simd_matches_scalar_reverb() {
    let Some(fast) = simd() else {
        return;
    };
    let mut seed = 17;
    let mut worst = 0f32;
    for count in [1, 2, 3, 4, 5, 7, 16, 64] {
        let mut ir: Vec<f32> = (0..N * count).map(|_| noise(&mut seed) * 0.25).collect();
        for sparse in [false, true] {
            if sparse {
                for part in ir.chunks_exact_mut(N).skip(1).step_by(3) {
                    part.fill(0.0);
                }
            }
            for skip_silent in [false, true] {
                let mut reference = Convolver::new(&ir).unwrap();
                reference.kernels = Kernels::select(Some("0"));
                reference.skip_silent = skip_silent;
                let mut candidate = Convolver::new(&ir).unwrap();
                candidate.kernels = fast;
                candidate.skip_silent = skip_silent;
                for i in 0..3 * count + 5 {
                    let mut input = [0f32; B];
                    if i == 0 {
                        input[B - 1] = 1.0;
                    } else if i <= 2 * count && i % 7 != 0 {
                        input.fill_with(|| noise(&mut seed));
                    }
                    if i % 5 == 2 {
                        input[..3].copy_from_slice(&[f32::NAN, f32::NEG_INFINITY, f32::INFINITY]);
                    }
                    let (mut a, mut b) = ([0f32; B], [0f32; B]);
                    reference.process(&input, &mut a, 2.0);
                    candidate.process(&input, &mut b, 2.0);
                    for (j, (x, y)) in a.into_iter().zip(b).enumerate() {
                        let error = (x - y).abs();
                        assert!(error < TOLERANCE, "{count} partitions, block {i}, sample {j}: {x} vs {y}");
                        worst = worst.max(error);
                    }
                }
            }
        }
    }
    eprintln!("largest difference from the scalar path {worst:e}");
}

#[test]
fn silent_partitions_keep_the_delayed_tail_on_both_paths() {
    let mut ir = vec![0.0; 5 * N];
    ir[0] = 0.5;
    ir[3 * N] = -0.25;
    ir[4 * N + 3] = f32::MIN_POSITIVE;
    for kernels in [Kernels::select(Some("0")), Kernels::select(None)] {
        let mut convolver = Convolver::new(&ir).unwrap();
        convolver.kernels = kernels;
        let mut output = [17.0f32; B];
        let mut silence = [-0.0f32; B];
        silence[..3].copy_from_slice(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY]);
        for i in 0..=5 {
            let input = if i == 0 { &[1.0; B] } else { &silence };
            convolver.process(input, &mut output, 2.0);
            let expected = match i {
                0 => 0.5,
                3 => -0.25,
                _ => 0.0,
            };
            assert!(output.iter().all(|&v| (v - expected).abs() < TOLERANCE), "{kernels:?} block {i}");
        }
    }
}

#[test]
fn ramp_matches_the_scalar_gain() {
    if simd().is_none() {
        return;
    }
    let mut seed = 3;
    for len in [0, 1, 7, 8, 9, 512, 1024, 1031] {
        let samples: Vec<f32> = (0..len).map(|_| noise(&mut seed)).collect();
        let (begin, end) = (noise(&mut seed), noise(&mut seed));
        let step = (end - begin) / len.max(1) as f32;
        let mut fast = samples.clone();
        simd::ramp_mono(&mut fast, begin, step);
        for (i, (&x, &y)) in samples.iter().zip(&fast).enumerate() {
            let expected = x * (begin + i as f32 * step);
            assert!((expected - y).abs() < TOLERANCE, "len {len}, sample {i}: {expected} vs {y}");
        }
    }
}

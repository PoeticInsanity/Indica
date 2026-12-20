// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::{B, Fft, N};
#[cfg(target_arch = "x86_64")]
use super::{TILE, TILES, Tile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::modules::media::dsp) struct Kernels {
    avx2_fma: bool,
}

impl Kernels {
    pub(in crate::modules::media::dsp) fn configured() -> Kernels {
        static KERNELS: OnceLock<Kernels> = OnceLock::new();
        *KERNELS.get_or_init(|| {
            let kernels = Kernels::select(std::env::var("COROQ_DSP_SIMD").ok().as_deref());
            tracing::info!(
                on = kernels.avx2_fma,
                "audio DSP: AVX2 and FMA convolution kernels (COROQ_DSP_SIMD; 0 keeps the exact scalar path)"
            );
            kernels
        })
    }

    pub(in crate::modules::media::dsp) fn select(setting: Option<&str>) -> Kernels {
        #[cfg(target_arch = "x86_64")]
        let avx2_fma = setting.map(str::trim) != Some("0")
            && std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma");
        #[cfg(not(target_arch = "x86_64"))]
        let avx2_fma = {
            let _ = setting;
            false
        };
        Kernels { avx2_fma }
    }

    pub(in crate::modules::media::dsp) fn simd(self) -> bool {
        self.avx2_fma
    }
}

pub(super) fn forward(fft: &Fft, re: &mut [f32; N], im: &mut [f32; N]) {
    #[cfg(target_arch = "x86_64")]
    {
        let input: [f32; B] = re[..B].try_into().unwrap();
        for i in (0..N).step_by(4) {
            let j = usize::from(fft.rev[i]);
            let (a, b) = (input[j], input[j + B / 2]);
            re[i..i + 4].copy_from_slice(&[a + b, a, a - b, a]);
            im[i..i + 4].copy_from_slice(&[0.0, -b, 0.0, b]);
        }
        unsafe { x86::late_stages(re, im, &fft.cos, &fft.sin[0]) };
    }
    #[cfg(not(target_arch = "x86_64"))]
    fft.run(re, im, false);
}

pub(super) fn inverse(fft: &Fft, re: &mut [f32; N], im: &mut [f32; N]) {
    #[cfg(target_arch = "x86_64")]
    {
        let (xr, xi) = (*re, *im);
        for i in (0..N).step_by(4) {
            let a = usize::from(fft.rev[i]);
            let b = a + N / 2;
            let c = a + N / 4;
            let d = c + N / 2;
            let (r0, r1) = (xr[a] + xr[b], xr[a] - xr[b]);
            let (i0, i1) = (xi[a] + xi[b], xi[a] - xi[b]);
            let (r2, r3) = (xr[c] + xr[d], xr[c] - xr[d]);
            let (i2, i3) = (xi[c] + xi[d], xi[c] - xi[d]);
            re[i..i + 4].copy_from_slice(&[r0 + r2, r1 - i3, r0 - r2, r1 + i3]);
            im[i..i + 4].copy_from_slice(&[i0 + i2, i1 + r3, i0 - i2, i1 - r3]);
        }
        unsafe { x86::late_stages(re, im, &fft.cos, &fft.sin[1]) };
    }
    #[cfg(not(target_arch = "x86_64"))]
    fft.run(re, im, true);
}

#[cfg(target_arch = "x86_64")]
pub(super) fn accumulate<const SPARSE: bool>(
    yr: &mut [f32; N],
    yi: &mut [f32; N],
    (history, impulse): (&[Tile], &[Tile]),
    parts: usize,
    pairs: &[(usize, usize)],
    wanted: u32,
    masks: &[u32],
) {
    assert!(history.len() == TILES * parts && impulse.len() == TILES * parts);
    assert!(pairs.iter().all(|&(ring, part)| ring < parts && part < parts));
    assert!(!SPARSE || masks.len() == parts);
    unsafe { x86::accumulate::<SPARSE>(yr, yi, (history, impulse), parts, pairs, wanted, masks) };
}

pub(in crate::modules::media::dsp) fn ramp_mono(output: &mut [f32], begin: f32, step: f32) {
    #[cfg(target_arch = "x86_64")]
    {
        let done = unsafe { x86::ramp(output, begin, step) };
        for (i, sample) in output.iter_mut().enumerate().skip(done) {
            *sample *= begin + i as f32 * step;
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    for (i, sample) in output.iter_mut().enumerate() {
        *sample *= begin + i as f32 * step;
    }
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use std::arch::x86_64::*;

    use super::{N, TILE, TILES, Tile};

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn late_stages(re: &mut [f32; N], im: &mut [f32; N], cos: &[f32], sin: &[f32]) {
        let (wr, wi) = (&cos[3..7], &sin[3..7]);
        for (r, i) in re.chunks_exact_mut(8).zip(im.chunks_exact_mut(8)) {
            let (ar, br) = r.split_at_mut(4);
            let (ai, bi) = i.split_at_mut(4);
            for k in 0..4 {
                let (tr, ti) = (br[k] * wr[k] - bi[k] * wi[k], br[k] * wi[k] + bi[k] * wr[k]);
                br[k] = ar[k] - tr;
                bi[k] = ai[k] - ti;
                ar[k] += tr;
                ai[k] += ti;
            }
        }
        let mut half = 8;
        while half < N {
            let (wr, wi) = (&cos[half - 1..2 * half - 1], &sin[half - 1..2 * half - 1]);
            for start in (0..N).step_by(2 * half) {
                for k in (0..half).step_by(8) {
                    let a = start + k;
                    let b = a + half;
                    unsafe {
                        let ar = _mm256_loadu_ps(re.as_ptr().add(a));
                        let ai = _mm256_loadu_ps(im.as_ptr().add(a));
                        let br = _mm256_loadu_ps(re.as_ptr().add(b));
                        let bi = _mm256_loadu_ps(im.as_ptr().add(b));
                        let cr = _mm256_loadu_ps(wr.as_ptr().add(k));
                        let ci = _mm256_loadu_ps(wi.as_ptr().add(k));
                        let tr = _mm256_fmsub_ps(br, cr, _mm256_mul_ps(bi, ci));
                        let ti = _mm256_fmadd_ps(br, ci, _mm256_mul_ps(bi, cr));
                        _mm256_storeu_ps(re.as_mut_ptr().add(a), _mm256_add_ps(ar, tr));
                        _mm256_storeu_ps(im.as_mut_ptr().add(a), _mm256_add_ps(ai, ti));
                        _mm256_storeu_ps(re.as_mut_ptr().add(b), _mm256_sub_ps(ar, tr));
                        _mm256_storeu_ps(im.as_mut_ptr().add(b), _mm256_sub_ps(ai, ti));
                    }
                }
            }
            half *= 2;
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn accumulate<const SPARSE: bool>(
        yr: &mut [f32; N],
        yi: &mut [f32; N],
        (history, impulse): (&[Tile], &[Tile]),
        parts: usize,
        pairs: &[(usize, usize)],
        wanted: u32,
        masks: &[u32],
    ) {
        for t in 0..TILES {
            let bit = 1u32 << t;
            if wanted & bit == 0 {
                continue;
            }
            let ring = history[t * parts..(t + 1) * parts].as_ptr();
            let response = impulse[t * parts..(t + 1) * parts].as_ptr();
            let (mut ar0, mut ai0) = (_mm256_setzero_ps(), _mm256_setzero_ps());
            let (mut ar1, mut ai1) = (_mm256_setzero_ps(), _mm256_setzero_ps());
            let (mut ar2, mut ai2) = (_mm256_setzero_ps(), _mm256_setzero_ps());
            let (mut ar3, mut ai3) = (_mm256_setzero_ps(), _mm256_setzero_ps());
            for &(r, p) in pairs {
                if SPARSE && masks[p] & bit == 0 {
                    continue;
                }
                unsafe {
                    let x = ring.add(r).cast::<f32>();
                    let h = response.add(p).cast::<f32>();
                    macro_rules! term {
                        ($ar:ident, $ai:ident, $o:expr) => {{
                            let xr = _mm256_load_ps(x.add($o));
                            let xi = _mm256_load_ps(x.add(TILE + $o));
                            let hr = _mm256_load_ps(h.add($o));
                            let hi = _mm256_load_ps(h.add(TILE + $o));
                            $ar = _mm256_fmadd_ps(xr, hr, $ar);
                            $ar = _mm256_fnmadd_ps(xi, hi, $ar);
                            $ai = _mm256_fmadd_ps(xr, hi, $ai);
                            $ai = _mm256_fmadd_ps(xi, hr, $ai);
                        }};
                    }
                    term!(ar0, ai0, 0);
                    term!(ar1, ai1, 8);
                    term!(ar2, ai2, 16);
                    term!(ar3, ai3, 24);
                }
            }
            let at = t * TILE;
            unsafe {
                let (re, im) = (yr.as_mut_ptr().add(at), yi.as_mut_ptr().add(at));
                _mm256_storeu_ps(re, ar0);
                _mm256_storeu_ps(im, ai0);
                _mm256_storeu_ps(re.add(8), ar1);
                _mm256_storeu_ps(im.add(8), ai1);
                _mm256_storeu_ps(re.add(16), ar2);
                _mm256_storeu_ps(im.add(16), ai2);
                _mm256_storeu_ps(re.add(24), ar3);
                _mm256_storeu_ps(im.add(24), ai3);
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn ramp(output: &mut [f32], begin: f32, step: f32) -> usize {
        let lanes = _mm256_setr_ps(0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0);
        let (chunks, _) = output.as_chunks_mut::<8>();
        for (i, chunk) in chunks.iter_mut().enumerate() {
            let index = _mm256_add_ps(lanes, _mm256_set1_ps((8 * i) as f32));
            let gain = _mm256_fmadd_ps(index, _mm256_set1_ps(step), _mm256_set1_ps(begin));
            unsafe {
                let x = _mm256_loadu_ps(chunk.as_ptr());
                _mm256_storeu_ps(chunk.as_mut_ptr(), _mm256_mul_ps(x, gain));
            }
        }
        chunks.len() * 8
    }
}

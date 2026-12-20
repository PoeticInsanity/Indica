// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod simd;
#[cfg(test)]
mod simd_tests;

pub(super) use simd::{Kernels, ramp_mono};

const N: usize = 2048;
const B: usize = 1024;
const TRAILER: u32 = 0xFFFF_ACE1;
const TILE: usize = 32;
const TILES: usize = B / TILE;

#[repr(C, align(256))]
#[derive(Clone, Copy)]
struct Tile {
    re: [f32; TILE],
    im: [f32; TILE],
}

impl Tile {
    const ZERO: Tile = Tile {
        re: [0.0; TILE],
        im: [0.0; TILE],
    };
}

const _: () = {
    assert!(B.is_multiple_of(TILE));
    assert!(TILES == u32::BITS as usize);
    assert!(std::mem::offset_of!(Tile, re) == 0);
    assert!(std::mem::offset_of!(Tile, im) == TILE * size_of::<f32>());
    assert!(size_of::<Tile>() == 2 * TILE * size_of::<f32>());
};

struct Fft {
    rev: Vec<u16>,
    cos: Vec<f32>,
    sin: [Vec<f32>; 2],
}

fn fft() -> &'static Fft {
    static FFT: std::sync::OnceLock<Fft> = std::sync::OnceLock::new();
    FFT.get_or_init(|| {
        let bits = N.trailing_zeros();
        let rev = (0..N)
            .map(|i| (i.reverse_bits() >> (usize::BITS - bits)) as u16)
            .collect();
        let mut cos = vec![0f32; N - 1];
        let mut sin = [vec![0f32; N - 1], vec![0f32; N - 1]];
        let mut half = 1;
        while half < N {
            let step = N / (2 * half);
            for k in 0..half {
                let a = -2.0 * std::f64::consts::PI * (k * step) as f64 / N as f64;
                cos[half - 1 + k] = a.cos() as f32;
                sin[0][half - 1 + k] = a.sin() as f32;
                sin[1][half - 1 + k] = -(a.sin() as f32);
            }
            half *= 2;
        }
        Fft { rev, cos, sin }
    })
}

impl Fft {
    fn run(&self, re: &mut [f32; N], im: &mut [f32; N], inverse: bool) {
        for i in 0..N {
            let j = self.rev[i] as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let sin = &self.sin[usize::from(inverse)];
        let mut half = 1;
        while half < N {
            let len = 2 * half;
            let (wr, wi) = (&self.cos[half - 1..len - 1], &sin[half - 1..len - 1]);
            for (re, im) in re.chunks_exact_mut(len).zip(im.chunks_exact_mut(len)) {
                let (ar, br) = re.split_at_mut(half);
                let (ai, bi) = im.split_at_mut(half);
                for k in 0..half {
                    let (tr, ti) = (br[k] * wr[k] - bi[k] * wi[k], br[k] * wi[k] + bi[k] * wr[k]);
                    br[k] = ar[k] - tr;
                    bi[k] = ai[k] - ti;
                    ar[k] += tr;
                    ai[k] += ti;
                }
            }
            half = len;
        }
    }
}

fn silent(input: &[f32]) -> bool {
    input.iter().all(|&v| v == 0.0 || !v.is_finite())
}

fn skip_silent_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DSP_ACTIVE").as_deref() != Ok("0");
        tracing::info!(on, "audio DSP: skip silent partitions (COROQ_DSP_ACTIVE)");
        on
    })
}

fn sparse_tiles_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DSP_SPARSE_TILES").ok().as_deref().map(str::trim) != Some("0");
        tracing::info!(
            on,
            "audio DSP: impulse responses kept in 32-bin tiles, empty tiles skipped (COROQ_DSP_SPARSE_TILES)"
        );
        on
    })
}

pub(super) struct Convolver {
    impulse: Box<[Tile]>,
    history: Box<[Tile]>,
    impulse_tiles: Box<[u32]>,
    all_tiles: u32,
    sparse: bool,
    parts: usize,
    head: usize,
    live: Box<[bool]>,
    live_count: usize,
    active: Vec<(usize, usize)>,
    skip_silent: bool,
    tiles: bool,
    kernels: Kernels,
}

impl Convolver {
    pub(super) fn new(ir: &[f32]) -> Option<Self> {
        if ir.is_empty() || !ir.len().is_multiple_of(N) {
            return None;
        }
        let mut blocks = ir.len() / N;
        if ir[(blocks - 1) * N].to_bits() == TRAILER {
            blocks -= 1;
        }
        while blocks > 0 && ir[(blocks - 1) * N..blocks * N].iter().all(|&v| v == 0.0) {
            blocks -= 1;
        }
        let parts = blocks.max(1);
        let mut impulse = vec![Tile::ZERO; TILES * parts].into_boxed_slice();
        let mut impulse_tiles = vec![0u32; parts].into_boxed_slice();
        for k in 0..blocks {
            let block = &ir[k * N..(k + 1) * N];
            for (t, bins) in block.chunks_exact(2 * TILE).enumerate() {
                let tile = &mut impulse[t * parts + k];
                for (i, bin) in bins.chunks_exact(2).enumerate() {
                    let (r, m) = (bin[0], bin[1]);
                    tile.re[i] = if r.is_finite() { r } else { 0.0 };
                    tile.im[i] = if m.is_finite() { m } else { 0.0 };
                }
                if tile.re.iter().chain(&tile.im).any(|&v| v != 0.0) {
                    impulse_tiles[k] |= 1 << t;
                }
            }
        }
        let all_tiles = impulse_tiles.iter().fold(0, |mask, &tiles| mask | tiles);
        let sparse = impulse_tiles.iter().any(|&tiles| tiles != 0 && tiles != u32::MAX);
        Some(Self {
            impulse,
            history: vec![Tile::ZERO; TILES * parts].into_boxed_slice(),
            impulse_tiles,
            all_tiles,
            sparse,
            parts,
            head: 0,
            live: vec![false; parts].into_boxed_slice(),
            live_count: 0,
            active: Vec::with_capacity(parts),
            skip_silent: skip_silent_on(),
            tiles: sparse_tiles_on(),
            kernels: Kernels::configured(),
        })
    }

    pub(super) fn parts(&self) -> usize {
        self.parts
    }

    fn advance(&mut self) -> usize {
        let head = self.head;
        self.head = if head == 0 { self.parts - 1 } else { head - 1 };
        self.active.clear();
        head
    }

    pub(super) fn skip_silence(&mut self, input: &[f32]) -> bool {
        let idle = self.all_tiles == 0 || (self.live_count == 0 && silent(input));
        if idle {
            self.advance();
        }
        idle
    }

    pub(super) fn process(&mut self, input: &[f32], output: &mut [f32], gain: f32) {
        if self.skip_silence(input) {
            output.fill(0.0);
            return;
        }
        let head = self.advance();
        let mut re = [0f32; N];
        let mut im = [0f32; N];
        let mut nonzero = false;
        for (r, &v) in re[..B].iter_mut().zip(input) {
            *r = if v.is_finite() { v } else { 0.0 };
            nonzero |= *r != 0.0;
        }
        let was_live = self.live[head];
        self.live[head] = nonzero;
        self.live_count = self.live_count - usize::from(was_live) + usize::from(nonzero);
        if nonzero {
            if self.kernels.simd() {
                simd::forward(fft(), &mut re, &mut im);
            } else {
                fft().run(&mut re, &mut im, false);
            }
            let kept = if self.tiles { self.all_tiles } else { u32::MAX };
            for t in 0..TILES {
                if kept & (1 << t) != 0 {
                    let tile = &mut self.history[t * self.parts + head];
                    tile.re.copy_from_slice(&re[t * TILE..(t + 1) * TILE]);
                    tile.im.copy_from_slice(&im[t * TILE..(t + 1) * TILE]);
                }
            }
        } else if was_live {
            for t in 0..TILES {
                self.history[t * self.parts + head] = Tile::ZERO;
            }
        }
        let mut active_tiles = 0u32;
        for (part, ring) in (head..self.parts).chain(0..head).enumerate() {
            let tiles = self.impulse_tiles[part];
            if !self.skip_silent || (tiles != 0 && self.live[ring]) {
                self.active.push((ring, part));
                active_tiles |= tiles;
            }
        }
        if self.active.is_empty() {
            output.fill(0.0);
            return;
        }
        let mut yr = [0f32; N];
        let mut yi = [0f32; N];
        let wanted = if self.tiles { active_tiles } else { u32::MAX };
        if self.tiles && self.sparse {
            self.accumulate::<true>(&mut yr, &mut yi, wanted);
        } else {
            self.accumulate::<false>(&mut yr, &mut yi, wanted);
        }
        self.finish(&mut yr, &mut yi, output, gain);
    }

    fn accumulate<const SPARSE: bool>(&self, yr: &mut [f32; N], yi: &mut [f32; N], wanted: u32) {
        #[cfg(target_arch = "x86_64")]
        if self.kernels.simd() {
            return simd::accumulate::<SPARSE>(
                yr,
                yi,
                (&self.history[..], &self.impulse[..]),
                self.parts,
                &self.active,
                wanted,
                &self.impulse_tiles[..],
            );
        }
        let parts = self.parts;
        for t in 0..TILES {
            let bit = 1u32 << t;
            if wanted & bit == 0 {
                continue;
            }
            let history = &self.history[t * parts..(t + 1) * parts];
            let impulse = &self.impulse[t * parts..(t + 1) * parts];
            let mut sum = Tile::ZERO;
            for &(ring, part) in &self.active {
                if SPARSE && self.impulse_tiles[part] & bit == 0 {
                    continue;
                }
                let (x, h) = (&history[ring], &impulse[part]);
                for i in 0..TILE {
                    sum.re[i] += x.re[i] * h.re[i] - x.im[i] * h.im[i];
                    sum.im[i] += x.re[i] * h.im[i] + x.im[i] * h.re[i];
                }
            }
            yr[t * TILE..(t + 1) * TILE].copy_from_slice(&sum.re);
            yi[t * TILE..(t + 1) * TILE].copy_from_slice(&sum.im);
        }
    }

    fn finish(&self, yr: &mut [f32; N], yi: &mut [f32; N], output: &mut [f32], gain: f32) {
        for bin in 1..B {
            yr[N - bin] = yr[bin];
            yi[N - bin] = -yi[bin];
        }
        yi[0] = 0.0;
        if self.kernels.simd() {
            simd::inverse(fft(), yr, yi);
        } else {
            fft().run(yr, yi, true);
        }
        let scale = gain / N as f32;
        let n = output.len().min(B);
        for (o, &y) in output[..n].iter_mut().zip(&yr[B..B + n]) {
            *o = y * scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_gaps_preserve_the_tail_and_order_across_wraps() {
        let mut ir = vec![0.0; N * 5];
        ir[0] = 0.75;
        ir[N + 1] = f32::NAN;
        ir[2 * N + 5] = 0.125;
        ir[4 * N + 17] = -0.5;
        let mut full = Convolver::new(&ir).unwrap();
        let mut sparse = Convolver::new(&ir).unwrap();
        full.skip_silent = false;
        full.tiles = false;
        sparse.skip_silent = true;
        sparse.tiles = true;
        assert_eq!(sparse.parts(), 5);
        assert!(sparse.sparse);
        for i in 0..20 {
            let mut input = [0.0; B];
            if matches!(i, 0 | 7 | 9 | 11) {
                input[42] = 1.0;
            }
            input[3] = f32::INFINITY;
            let (mut a, mut b) = ([1.0; B], [1.0; B]);
            full.process(&input, &mut a, 1.0);
            sparse.process(&input, &mut b, 1.0);
            for (x, y) in a.iter().zip(&b) {
                assert!((x - y).abs() < 1e-6, "block {i}: {x} vs {y}");
            }
            if i == 4 {
                assert!(b.iter().any(|&v| v != 0.0));
            }
            if i >= 16 {
                assert!(b.iter().all(|&v| v == 0.0));
            }
        }
        assert_eq!(sparse.live_count, 0);
    }

    #[test]
    fn idle_blocks_advance_without_touching_the_history() {
        let mut ir = vec![0.0; N * 3];
        ir[2 * N] = 0.25;
        let mut convolver = Convolver::new(&ir).unwrap();
        let mut output = [1.0; B];
        convolver.process(&[1.0; B], &mut output, 1.0);
        assert_eq!(convolver.live_count, 1);
        let silence = [-0.0; B];
        let head = convolver.head;
        for _ in 0..3 {
            assert!(!convolver.skip_silence(&silence));
        }
        assert_eq!((convolver.live_count, convolver.head), (1, head));
        for _ in 0..3 {
            convolver.process(&silence, &mut output, 1.0);
        }
        assert_eq!(convolver.live_count, 0);
        let head = convolver.head;
        assert!(convolver.skip_silence(&silence));
        assert_ne!(convolver.head, head);
        let empty = Convolver::new(&vec![0.0; N]);
        assert!(empty.is_some_and(|mut c| c.skip_silence(&[1.0; B])));
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::*;
use std::ops::AddAssign;

use super::views::{Measure, View};

pub(super) const HIDDEN_ONES_ARE_KNOWN: usize = 0x230;
pub(super) const MIDDLE: [usize; 3] = [0x38, 0x40, 0x48];
pub(super) const HALF: [usize; 3] = [0x50, 0x58, 0x60];
pub(super) const CASCADES: usize = 0xA0;
pub(super) const HIDDEN: usize = 0xA8;
pub(super) const OUTSIDE: usize = 0xB0;

pub(super) const UNDER: [f32; 3] = [1.0, 2.0, 4.0];
const EVERY_CASCADE: u32 = 0xFFFF;
const AT_ONCE: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Met {
    pub(super) seen: u32,
    pub(super) under: [u32; UNDER.len()],
    pub(super) left_out: u32,
}

impl Met {
    pub(super) const NONE: Met = Met { seen: 0, under: [0; UNDER.len()], left_out: 0 };
}

impl AddAssign for Met {
    fn add_assign(&mut self, more: Met) {
        self.seen = self.seen.saturating_add(more.seen);
        self.under.iter_mut().zip(more.under).for_each(|(all, one)| *all = all.saturating_add(one));
        self.left_out = self.left_out.saturating_add(more.left_out);
    }
}

pub(super) struct Objects {
    count: usize,
    middle: [*const f32; 3],
    half: [*const f32; 3],
    cascades: *mut u32,
    hidden: Option<*const u64>,
    outside: *mut u64,
}

impl Objects {
    pub(super) unsafe fn of(walked: usize, arrays: usize, count: u32) -> Objects {
        let array = |at: usize| unsafe { ((arrays + at) as *const usize).read() };
        let hidden = unsafe { ((walked + HIDDEN_ONES_ARE_KNOWN) as *const u8).read() } == 1;
        Objects {
            count: count as usize,
            middle: MIDDLE.map(|at| array(at) as *const f32),
            half: HALF.map(|at| array(at) as *const f32),
            cascades: array(CASCADES) as *mut u32,
            hidden: hidden.then(|| array(HIDDEN) as *const u64),
            outside: array(OUTSIDE) as *mut u64,
        }
    }

    pub(super) unsafe fn each(&self) -> impl Iterator<Item = ([f32; 3], [f32; 3])> {
        (0..self.count).map(|k| unsafe { (self.middle.map(|of| of.add(k).read()), self.half.map(|of| of.add(k).read())) })
    }

    pub(super) unsafe fn away(&self) -> impl Iterator<Item = u64> {
        (0..self.count).map(|k| unsafe { self.outside.add(k).read() | self.hidden.map_or(0, |hidden| hidden.add(k).read()) })
    }

    #[target_feature(enable = "avx2,fma")]
    unsafe fn in_sight(&self, first: usize, bit: usize) -> u32 {
        let four = |of: *const u64| unsafe { _mm256_loadu_si256(of.add(first).cast()) };
        let outside = four(self.outside);
        let away = self.hidden.map_or(outside, |hidden| _mm256_or_si256(outside, four(hidden)));
        let away = _mm256_and_si256(away, _mm256_set1_epi64x(1 << bit));
        let seen = _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpeq_epi64(away, _mm256_setzero_si256())));
        seen as u32 & ((1 << (self.count - first).min(AT_ONCE)) - 1)
    }

    #[target_feature(enable = "avx2,fma")]
    unsafe fn squared(&self, of: [*const f32; 3], first: usize, from: [f32; 3]) -> __m128 {
        let [x, y, z] = [0, 1, 2].map(|k| unsafe { _mm_sub_ps(_mm_loadu_ps(of[k].add(first)), _mm_set1_ps(from[k])) });
        _mm_fmadd_ps(z, z, _mm_fmadd_ps(y, y, _mm_mul_ps(x, x)))
    }

    #[target_feature(enable = "avx2,fma")]
    unsafe fn in_cascade(&self, first: usize, cascade: usize) -> u32 {
        let four = unsafe { _mm_loadu_si128(self.cascades.add(first).cast()) };
        let at_the_top = _mm_sllv_epi32(four, _mm_set1_epi32(31 - cascade as i32));
        _mm_movemask_ps(_mm_castsi128_ps(at_the_top)) as u32
    }

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn look(&self, bit: usize, view: &View) -> Met {
        let mut met = Met::NONE;
        for first in (0..self.count).step_by(AT_ONCE) {
            let seen = unsafe { self.in_sight(first, bit) };
            if seen == 0 {
                continue;
            }
            let half = unsafe { self.squared(self.half, first, [0.0; 3]) };
            let half_a_pixel = match view.measure {
                Measure::From { at, pixels } => {
                    let away = unsafe { self.squared(self.middle, first, at) };
                    _mm_mul_ps(away, _mm_set1_ps(0.25 / (pixels * pixels)))
                }
                Measure::Flat(pixels) => _mm_set1_ps(0.25 / (pixels * pixels)),
                Measure::Cascades(points) => {
                    for (cascade, point) in points.into_iter().enumerate() {
                        let seen = seen & unsafe { self.in_cascade(first, cascade) };
                        let small = met.add(seen, half, _mm_set1_ps(0.25 * point * point), view.limit);
                        for object in lanes(small).map(|lane| first + lane) {
                            let cascades = unsafe { &mut *self.cascades.add(object) };
                            *cascades &= !(1 << cascade);
                            if *cascades & EVERY_CASCADE == 0 {
                                unsafe { *self.outside.add(object) |= 1 << bit };
                            }
                        }
                    }
                    continue;
                }
            };
            for lane in lanes(met.add(seen, half, half_a_pixel, view.limit)) {
                unsafe { *self.outside.add(first + lane) |= 1 << bit };
            }
        }
        met
    }
}

impl Met {
    #[target_feature(enable = "avx2,fma")]
    fn add(&mut self, seen: u32, half: __m128, half_a_pixel: __m128, limit: f32) -> u32 {
        let small = |pixels: f32| {
            let smaller = _mm_cmplt_ps(half, _mm_mul_ps(half_a_pixel, _mm_set1_ps(pixels * pixels)));
            let solid = _mm_cmpgt_ps(half, _mm_setzero_ps());
            seen & _mm_movemask_ps(_mm_and_ps(smaller, solid)) as u32
        };
        self.seen += seen.count_ones();
        self.under.iter_mut().zip(UNDER).for_each(|(all, pixels)| *all += small(pixels).count_ones());
        let left_out = small(limit);
        self.left_out += left_out.count_ones();
        left_out
    }
}

fn lanes(mask: u32) -> impl Iterator<Item = usize> {
    (0..AT_ONCE).filter(move |lane| mask >> lane & 1 == 1)
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::*;

use super::eye::Point;
use super::rooms::Part;

const BEYOND: f32 = 256.0;
const AT_THE_EYE: f32 = 0.01;

pub(super) type Eight = [f32; 8];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Found {
    pub(super) part: Option<Part>,
    pub(super) cut: u32,
}

#[target_feature(enable = "avx2,fma")]
fn sorted_by_the_sides(points: &[[__m256; 3]; 4], rows: &[Point; 4]) -> [u32; 2] {
    let [mut x, mut y, mut z, mut w] = rows.map(|row| unsafe { _mm_loadu_ps(row.as_ptr()) });
    _MM_TRANSPOSE4_PS(&mut x, &mut y, &mut z, &mut w);
    let sides = [_mm_add_ps(w, x), _mm_sub_ps(w, x), _mm_add_ps(w, y), _mm_sub_ps(w, y), _mm_sub_ps(w, z)];
    let (mut whole, mut cut) = (0xFF, 0);
    for side in sides {
        let mut of = [0.0f32; 4];
        unsafe { _mm_storeu_ps(of.as_mut_ptr(), side) };
        let [a, b, c, d] = of;
        let (a, b, c, d) = (_mm256_set1_ps(a), _mm256_set1_ps(b), _mm256_set1_ps(c), _mm256_set1_ps(d));
        let (mut all, mut any) = (whole, 0);
        for &[x, y, z] in points {
            let along = _mm256_add_ps(_mm256_add_ps(_mm256_mul_ps(x, a), _mm256_mul_ps(y, b)), _mm256_mul_ps(z, c));
            let inside = _mm256_cmp_ps::<_CMP_LE_OQ>(_mm256_setzero_ps(), _mm256_add_ps(along, d));
            let inside = _mm256_movemask_ps(inside) as u32;
            (all, any) = (all & inside, any | inside);
        }
        cut |= whole & any & !all;
        whole = all;
        if whole == 0 {
            break;
        }
    }
    [whole, cut]
}

#[inline]
#[target_feature(enable = "avx2,fma")]
fn along(rows: &[[__m256; 4]; 4], [x, y, z]: [__m256; 3], k: usize) -> __m256 {
    let to = _mm256_fmadd_ps(y, rows[1][k], rows[3][k]);
    _mm256_fmadd_ps(z, rows[2][k], _mm256_fmadd_ps(x, rows[0][k], to))
}

#[inline]
#[target_feature(enable = "avx2,fma")]
fn to_the_edges(side: __m256) -> __m256 {
    _mm256_min_ps(_mm256_max_ps(side, _mm256_set1_ps(-1.0)), _mm256_set1_ps(1.0))
}

#[inline]
#[target_feature(enable = "avx2,fma")]
fn least(side: __m256, of: __m256) -> f32 {
    let eight = _mm256_blendv_ps(_mm256_set1_ps(BEYOND), side, of);
    let four = _mm_min_ps(_mm256_castps256_ps128(eight), _mm256_extractf128_ps::<1>(eight));
    let two = _mm_min_ps(four, _mm_movehl_ps(four, four));
    _mm_cvtss_f32(_mm_min_ss(two, _mm_shuffle_ps::<1>(two, two)))
}

#[inline]
#[target_feature(enable = "avx2,fma")]
fn most(side: __m256, of: __m256) -> f32 {
    -least(_mm256_sub_ps(_mm256_setzero_ps(), side), of)
}

#[target_feature(enable = "avx2,fma")]
fn around(points: &[[__m256; 3]; 4], rows: &[Point; 4], whole: u32) -> Option<Part> {
    let mut wide = [[_mm256_setzero_ps(); 4]; 4];
    for (wide, row) in wide.iter_mut().zip(rows) {
        for (wide, one) in wide.iter_mut().zip(row) {
            *wide = _mm256_set1_ps(*one);
        }
    }
    let (one, least_of_all) = (_mm256_set1_ps(1.0), _mm256_set1_ps(-1.0));
    let (mut left, mut down) = (_mm256_set1_ps(BEYOND), _mm256_set1_ps(BEYOND));
    let (mut right, mut up) = (_mm256_set1_ps(-BEYOND), _mm256_set1_ps(-BEYOND));
    let mut nearest = _mm256_set1_ps(f32::MAX);
    for &point in points {
        let by = along(&wide, point, 3);
        let about = _mm256_rcp_ps(by);
        let once = _mm256_fnmadd_ps(_mm256_fmsub_ps(about, by, one), about, about);
        let across = _mm256_mul_ps(once, along(&wide, point, 0));
        let above = _mm256_mul_ps(once, along(&wide, point, 1));
        (left, right) = (_mm256_min_ps(left, across), _mm256_max_ps(right, across));
        (down, up) = (_mm256_min_ps(down, above), _mm256_max_ps(up, above));
        nearest = _mm256_min_ps(_mm256_mul_ps(once, along(&wide, point, 2)), nearest);
    }
    let at_the_eye = _mm256_cmp_ps::<_CMP_GT_OQ>(_mm256_set1_ps(AT_THE_EYE), nearest);
    let left = _mm256_blendv_ps(to_the_edges(left), least_of_all, at_the_eye);
    let down = _mm256_blendv_ps(to_the_edges(down), least_of_all, at_the_eye);
    let right = _mm256_blendv_ps(to_the_edges(right), one, at_the_eye);
    let up = _mm256_blendv_ps(to_the_edges(up), one, at_the_eye);
    let each = _mm256_setr_epi32(1, 2, 4, 8, 16, 32, 64, 128);
    let whole = _mm256_castsi256_ps(_mm256_cmpeq_epi32(_mm256_and_si256(_mm256_set1_epi32(whole as i32), each), each));
    let open = _mm256_and_ps(_mm256_cmp_ps::<_CMP_LT_OQ>(left, right), _mm256_cmp_ps::<_CMP_LT_OQ>(down, up));
    let seen = _mm256_and_ps(open, whole);
    (_mm256_movemask_ps(seen) != 0).then_some([least(left, seen), least(down, seen), most(right, seen), most(up, seen)])
}

#[target_feature(enable = "avx2,fma")]
pub(super) unsafe fn seen_from(corners: &[Point; 4], places: &[Eight; 3], rows: &[Point; 4]) -> Found {
    let mut points = [[_mm256_setzero_ps(); 3]; 4];
    for (k, place) in places.iter().enumerate() {
        let place = unsafe { _mm256_loadu_ps(place.as_ptr()) };
        for (point, corner) in points.iter_mut().zip(corners) {
            point[k] = _mm256_sub_ps(_mm256_set1_ps(corner[k]), place);
        }
    }
    let [whole, cut] = sorted_by_the_sides(&points, rows);
    let part = if whole == 0 { None } else { around(&points, rows, whole) };
    Found { part, cut }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AHEAD_IS_Z: [Point; 4] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.1, 0.0]];

    fn door(across: f32, ahead: f32) -> [Point; 4] {
        [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[x, y]| [across + x, y, ahead, 1.0])
    }

    fn found(door: [Point; 4], across: Eight) -> Found {
        unsafe { seen_from(&door, &[across, [0.0; 8], [0.0; 8]], &AHEAD_IS_Z) }
    }

    fn near(a: Part, b: Part) -> bool {
        a.into_iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn a_door_in_the_picture_reaches_as_far_as_from_any_place() {
        let Found { part, cut } = found(door(0.0, 4.0), [0.0, 1.0, -1.0, 0.0, 0.5, -2.0, 0.0, 0.0]);
        assert!(cut == 0 && near(part.expect("a door"), [-0.5, -0.25, 0.75, 0.25]), "{part:?} {cut}");
    }

    #[test]
    fn a_door_beyond_an_edge_counts_only_from_where_it_is_seen() {
        let from = [0.0, 0.0, 0.0, 9.0, 0.0, 0.0, 0.0, 0.0];
        let Found { part, cut } = found(door(9.0, 4.0), from);
        assert!(cut == 0 && near(part.expect("a door"), [-0.25, -0.25, 0.25, 0.25]), "{part:?} {cut}");
        assert_eq!(found(door(9.0, 4.0), [0.0; 8]), Found { part: None, cut: 0 });
        assert_eq!(found(door(0.0, -4.0), [0.0; 8]), Found { part: None, cut: 0 }, "a door behind it");
    }

    #[test]
    fn a_door_across_an_edge_is_left_to_the_title() {
        let Found { part, cut } = found(door(0.0, 4.0), [0.0, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0, -4.0]);
        assert!(cut == 0b1000_0010 && near(part.expect("a door"), [-0.25, -0.25, 0.25, 0.25]), "{part:?} {cut}");
    }
}

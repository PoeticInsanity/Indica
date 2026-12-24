// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use crate::diag::turns::Turns;

pub const SWITCH: &str = "COROQ_JITTER_STEPS";
pub const TITLE: [f32; 2] = [f32::from_bits(0x3f41_3fa9), f32::from_bits(0x3f11_e10d)];
pub const SPREAD: [f32; 2] = [0.588_84, 0.695_64];

static READ_BY_THE_TITLE: AtomicPtr<AtomicU64> = AtomicPtr::new(std::ptr::null_mut());

fn wanted_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on"))
}

pub fn wanted() -> bool {
    wanted_by(std::env::var(SWITCH).ok().as_deref())
}

fn side_by_side(steps: [f32; 2]) -> u64 {
    let [x, y] = steps.map(|step| u64::from(step.to_bits()));
    x | y << u32::BITS
}

pub unsafe fn placed(at: *mut AtomicU64) {
    unsafe { (*at).store(side_by_side(SPREAD), Relaxed) };
    READ_BY_THE_TITLE.store(at, Release);
}

pub(super) fn of_the_next_image() {
    static TURNS: Turns = Turns::of(SWITCH);
    let Some(read) = (unsafe { READ_BY_THE_TITLE.load(Acquire).as_ref() }) else { return };
    let steps = side_by_side(if TURNS.on() { SPREAD } else { TITLE });
    if read.load(Relaxed) != steps {
        read.store(steps, Relaxed);
    }
}

pub(super) fn phase(jitter: [f32; 2], phases: u32) -> Option<u32> {
    let of = |steps: [f32; 2], i: u32| steps.map(|step| 0.5 - step.mul_add(i as f32, 0.5).fract());
    (0..phases).find(|&i| [SPREAD, TITLE].into_iter().any(|steps| of(steps, i) == jitter))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAY_KEPT: f32 = 0.5;
    const HALF_SIZE: usize = 4;
    const WHOLE: usize = 1;

    struct Edge {
        normal: [f32; 2],
        at: f32,
        covered: f32,
    }

    fn edges(ways: usize, turned: f32, places: usize) -> Vec<Edge> {
        const GRID: usize = 64;
        let inside = |k: usize| (k as f32 + 0.5) / GRID as f32;
        let mut all = Vec::with_capacity(ways * places);
        for way in 0..ways {
            let angle = turned + std::f32::consts::PI * way as f32 / ways as f32;
            let normal = [angle.cos(), angle.sin()];
            let along = |x: f32, y: f32| normal[0] * x + normal[1] * y;
            let corners = [along(0.0, 0.0), along(1.0, 0.0), along(0.0, 1.0), along(1.0, 1.0)];
            let [first, last] = [corners.into_iter().fold(f32::MAX, f32::min), corners.into_iter().fold(f32::MIN, f32::max)];
            for place in 0..places {
                let at = first + (last - first) * (place as f32 + 0.5) / places as f32;
                let under = (0..GRID * GRID).filter(|k| along(inside(k % GRID), inside(k / GRID)) < at).count();
                all.push(Edge { normal, at, covered: under as f32 / (GRID * GRID) as f32 });
            }
        }
        all
    }

    fn missed(steps: [f32; 2], phases: usize, every: usize, taken: f32, edges: &[Edge]) -> f32 {
        let points: Vec<[f32; 2]> = (0..phases).map(|i| steps.map(|step| step.mul_add(i as f32, 0.5).fract())).collect();
        let before = (6.0 / taken) as usize + 12 * every;
        let ray_taken = if every == WHOLE { 1.0 } else { RAY_KEPT };
        let (mut sum, mut count) = (0.0, 0);
        for edge in edges {
            let sides: Vec<f32> = points
                .iter()
                .map(|p| f32::from(u8::from(edge.normal[0] * p[0] + edge.normal[1] * p[1] < edge.at)))
                .collect();
            for turn in 0..every {
                let (mut ray, mut seen) = (edge.covered, edge.covered);
                for image in 0..before + phases * every {
                    if image % every == turn {
                        ray += ray_taken * (sides[image % phases] - ray);
                    }
                    seen += taken * (ray - seen);
                    if image >= before {
                        sum += (seen - edge.covered).powi(2);
                        count += 1;
                    }
                }
            }
        }
        (sum / count as f32).sqrt()
    }

    fn upright() -> Vec<Edge> {
        edges(1, 0.0, 64)
    }

    fn level() -> Vec<Edge> {
        edges(1, std::f32::consts::FRAC_PI_2, 64)
    }

    #[test]
    fn half_size_reflections_lose_the_teeth_the_title_s_steps_leave() {
        const BY_AN_UPSCALER: f32 = 0.125;
        let (upright, level) = (upright(), level());
        let teeth = |steps, phases, edges: &[Edge]| missed(steps, phases, HALF_SIZE, BY_AN_UPSCALER, edges);
        for phases in (8..=72).step_by(HALF_SIZE) {
            let title = teeth(TITLE, phases, &upright);
            let ours = teeth(SPREAD, phases, &upright).max(teeth(SPREAD, phases, &level));
            assert!(title > 0.3 && ours < 0.65 * title, "{phases} positions: {title} with the title's steps, {ours} with ours");
        }
        const RECONSTRUCTION: usize = 32;
        assert!(teeth(TITLE, RECONSTRUCTION, &upright) > 0.37);
        assert!([&upright, &level].into_iter().all(|edges| teeth(SPREAD, RECONSTRUCTION, edges) < 0.12));
    }

    #[test]
    fn whatever_the_upscaler_and_its_count_nothing_gets_worse() {
        let (every_way, upright, level) = (edges(12, 0.0, 24), upright(), level());
        let half_size = [1.0, 0.125].map(|taken| (HALF_SIZE, taken));
        let whole = [0.25, 0.125, 0.0625].map(|taken| (WHOLE, taken));
        for phases in 8..=72 {
            for (every, taken) in half_size.into_iter().chain(whole) {
                let of = |steps, edges: &[Edge]| missed(steps, phases, every, taken, edges);
                let worst = |steps| of(steps, &upright).max(of(steps, &level));
                let ratios = [of(SPREAD, &every_way) / of(TITLE, &every_way), worst(SPREAD) / worst(TITLE)];
                assert!(ratios[0] < 0.98 && ratios[1] < 0.93, "{phases} positions, one point in {every}, {taken}: {ratios:?}");
            }
        }
    }

    #[test]
    fn a_jitter_names_its_phase_with_either_steps() {
        for phases in [8, 13, 16, 18, 23, 24, 32, 72, 256] {
            for i in 0..phases {
                for steps in [TITLE, SPREAD] {
                    let jitter = steps.map(|step| 0.5 - step.mul_add(i as f32, 0.5).fract());
                    assert_eq!(phase(jitter, phases), Some(i), "{steps:?} {i} of {phases}");
                }
            }
        }
        assert_eq!(phase([0.25, 0.25], 256), None);
    }

    #[test]
    fn the_steps_change_only_when_asked_for() {
        assert!([Some("1"), Some(" 1 "), Some("On")].into_iter().all(wanted_by));
        assert!(![None, Some(""), Some("0"), Some("off")].into_iter().any(wanted_by));
    }

    #[test]
    fn the_title_reads_one_step_after_the_other() {
        let bytes = side_by_side(TITLE).to_le_bytes();
        assert_eq!([&bytes[..4], &bytes[4..]], [&0x3f41_3fa9_u32.to_le_bytes()[..], &0x3f11_e10d_u32.to_le_bytes()[..]]);
    }
}

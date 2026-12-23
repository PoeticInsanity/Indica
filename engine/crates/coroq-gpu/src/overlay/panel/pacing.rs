// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;

pub(crate) const HISTORY: usize = 8192;

const WINDOW_MS: f32 = 10_000.0;
const WINDOW_FRAMES: usize = 1_000;
pub(crate) const TARGETS: [u32; 2] = [30, 60];

const AROUND: usize = 15;
const HITCH_OVER_MS: f32 = 8.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Summary {
    pub frames: u32,
    pub seconds: f32,
    pub average_fps: f32,
    pub low1: Option<f32>,
    pub low01: Option<f32>,
    pub min_ms: f32,
    pub max_ms: f32,
    pub median_ms: f32,
    pub hitches: u32,
    pub held: [f32; 2],
}

fn slowest(n: usize, per_mille: usize) -> usize {
    (n * per_mille).div_ceil(1_000)
}

fn low(frames: &mut [f32], k: usize) -> f32 {
    let k = k.clamp(1, frames.len());
    if k < frames.len() {
        frames.select_nth_unstable_by(k - 1, |a, b| b.total_cmp(a));
    }
    let time: f64 = frames[..k].iter().map(|&ms| f64::from(ms)).sum();
    (k as f64 * 1000.0 / time.max(1e-9)) as f32
}

pub(crate) fn window(times: &VecDeque<f32>, window: &mut Vec<f32>) {
    window.clear();
    let mut total = 0.0f64;
    for &ms in times.iter().rev() {
        if total >= f64::from(WINDOW_MS) && window.len() >= WINDOW_FRAMES {
            break;
        }
        if !(ms.is_finite() && ms >= 0.0) {
            continue;
        }
        window.push(ms);
        total += f64::from(ms);
    }
}

pub(crate) fn hitches(times: &[f32]) -> impl Iterator<Item = usize> + '_ {
    times.windows(2 * AROUND + 1).enumerate().filter_map(|(first, near)| {
        let ms = near[AROUND];
        let shorter = near.iter().filter(|&&other| ms > (2.0 * other).max(other + HITCH_OVER_MS)).count();
        (shorter > AROUND).then_some(first + AROUND)
    })
}

pub(crate) fn summary(window: &mut [f32], nearest_rank: bool) -> Option<Summary> {
    let n = window.len();
    let total: f64 = window.iter().map(|&ms| f64::from(ms)).sum();
    if n < 2 || total <= 0.0 {
        return None;
    }
    let (min_ms, max_ms) = window.iter().fold((f32::MAX, 0.0f32), |(lo, hi), &ms| (lo.min(ms), hi.max(ms)));
    let held = TARGETS.map(|fps| {
        let period = 1000.0 / f64::from(fps);
        window.iter().filter(|&&ms| f64::from(ms) <= period).count() as f32 / n as f32
    });
    let average_fps = (n as f64 * 1000.0 / total) as f32;
    let hitches = hitches(window).count() as u32;
    let k1 = slowest(n, 10);
    let k01 = slowest(n, 1);
    let low1 = low(window, k1);
    let low01 = low(&mut window[..k1], k01);
    let mid = if nearest_rank { (n - 1) / 2 } else { n / 2 };
    window.select_nth_unstable_by(mid, f32::total_cmp);
    let median_ms = window[mid];
    Some(Summary {
        frames: n as u32,
        seconds: (total / 1000.0) as f32,
        average_fps,
        low1: (n >= 100).then_some(low1),
        low01: (n >= 1_000).then_some(low01),
        min_ms,
        max_ms,
        median_ms,
        hitches,
        held,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(times: &[f32]) -> u32 {
        let mut newest_first: Vec<f32> = times.iter().rev().copied().collect();
        summary(&mut newest_first, true).unwrap().hitches
    }

    fn loading(frames: usize) -> Vec<f32> {
        (0..frames).map(|n| if n % 3 == 0 { 2.6 } else { 1.0 }).collect()
    }

    fn play(frames: usize, ms: f32) -> Vec<f32> {
        (0..frames).map(|n| ms * [0.95, 1.0, 1.06, 1.0][n % 4]).collect()
    }

    #[test]
    fn a_hitch_is_a_frame_twice_as_long_as_the_ones_around_it() {
        let mut times = play(1_000, 21.5);
        assert_eq!(counted(&times), 0);
        for at in [200, 201, 500, 731] {
            times[at] = 60.0;
        }
        times[900] = 40.0;
        assert_eq!(counted(&times), 4);
        assert_eq!(hitches(&times).collect::<Vec<_>>(), [200, 201, 500, 731]);
    }

    #[test]
    fn a_change_of_rate_is_no_hitch() {
        assert_eq!(counted(&loading(1_000)), 0);
        for (from, to) in [(1.0, 21.5), (8.3, 35.0), (35.0, 8.3), (16.7, 40.0)] {
            for after in [1, 5, 14, 15, 16, 40, 485, 515, 999] {
                let times = [play(1_000 - after, from), play(after, to)].concat();
                assert_eq!(counted(&times), 0, "{after} frames of {to} ms after {from} ms");
            }
        }
        let mut times = [loading(515), play(485, 21.5)].concat();
        assert_eq!(counted(&times), 0);
        times[514] = 915.6;
        times[700] = 105.6;
        assert_eq!(counted(&times), 2);
    }

    #[test]
    fn a_long_frame_counts_once_the_ones_after_it_are_known() {
        let mut times = play(400, 21.5);
        times.push(80.0);
        assert_eq!(counted(&times), 0);
        times.extend(play(AROUND, 21.5));
        assert_eq!(counted(&times), 1);
        assert_eq!(counted(&play(2 * AROUND, 21.5)), 0);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::f64::consts::PI;
use std::sync::LazyLock;

use super::ring::FLOOR;

const TAPS: usize = 385;
const CUTOFF: f64 = 1_300.0 / 48_000.0;
const SHAPE: f64 = 5.0;

static WEIGHTS: LazyLock<[f32; TAPS]> = LazyLock::new(|| {
    let middle = (TAPS / 2) as f64;
    let weights: [f64; TAPS] = std::array::from_fn(|n| {
        let from = n as f64 - middle;
        let turn = 2.0 * PI * CUTOFF * from;
        let sinc = if from == 0.0 { 1.0 } else { turn.sin() / turn };
        sinc * bessel(SHAPE * (1.0 - (from / middle).powi(2)).sqrt())
    });
    let sum: f64 = weights.iter().sum();
    weights.map(|weight| (weight / sum) as f32)
});

fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..=24 {
        term *= (x / f64::from(2 * k)).powi(2);
        sum += term;
    }
    sum
}

pub struct LowPass {
    past: Box<[[f32; 2 * TAPS]; 2]>,
    at: usize,
    quiet: usize,
}

impl LowPass {
    pub fn new() -> LowPass {
        LazyLock::force(&WEIGHTS);
        LowPass {
            past: Box::new([[0.0; 2 * TAPS]; 2]),
            at: 0,
            quiet: TAPS,
        }
    }

    pub fn rings(&self) -> bool {
        self.quiet < TAPS
    }

    pub fn push(&mut self, frame: [f32; 2]) {
        let mut quiet = true;
        for (past, side) in self.past.iter_mut().zip(frame) {
            let side = if side.is_finite() {
                side.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            quiet &= side.abs() < FLOOR;
            past[self.at] = side;
            past[self.at + TAPS] = side;
        }
        self.at = (self.at + 1) % TAPS;
        self.quiet = if quiet { (self.quiet + 1).min(TAPS) } else { 0 };
    }

    pub fn now(&self) -> [f32; 2] {
        if !self.rings() {
            return [0.0; 2];
        }
        self.past
            .each_ref()
            .map(|past| weighed(&past[self.at..self.at + TAPS]))
    }
}

fn weighed(past: &[f32]) -> f32 {
    let mut lanes = [0.0f32; 8];
    let (past, last) = past.as_chunks::<8>();
    let (weights, last_weights) = WEIGHTS.as_chunks::<8>();
    for (past, weights) in past.iter().zip(weights) {
        for ((lane, past), weight) in lanes.iter_mut().zip(past).zip(weights) {
            *lane += past * weight;
        }
    }
    let last: f32 = last
        .iter()
        .zip(last_weights)
        .map(|(past, weight)| past * weight)
        .sum();
    lanes.iter().sum::<f32>() + last
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudest(hz: f64) -> f32 {
        let mut low_pass = LowPass::new();
        (0..9600)
            .map(|n| {
                let wave = (2.0 * PI * hz * f64::from(n) / 48_000.0).sin() as f32;
                low_pass.push([wave, 0.0]);
                let [left, right] = low_pass.now();
                assert_eq!(right, 0.0);
                if n < 2 * TAPS as i32 { 0.0 } else { left.abs() }
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn what_a_pad_at_three_kilohertz_would_fold_back_is_cut() {
        for hz in [20.0, 80.0, 250.0, 1000.0] {
            assert!((loudest(hz) - 1.0).abs() < 0.01, "{hz} Hz passes");
        }
        assert!((loudest(1300.0) - 0.5).abs() < 0.02);
        for hz in [1500.0, 2000.0, 2920.0, 6000.0, 12_000.0] {
            assert!(loudest(hz) < 0.004, "{hz} Hz is cut");
        }
    }

    #[test]
    fn nonsense_from_the_title_stays_in_bounds() {
        let mut low_pass = LowPass::new();
        for side in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            low_pass.push([side; 2]);
        }
        assert!(!low_pass.rings());
        for _ in 0..TAPS {
            low_pass.push([1.0e30, -9.0]);
        }
        let [left, right] = low_pass.now();
        assert!((left - 1.0).abs() < 1e-5 && (right + 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_click_leaves_the_filter_after_its_length() {
        let mut low_pass = LowPass::new();
        assert_eq!((low_pass.rings(), low_pass.now()), (false, [0.0; 2]));
        low_pass.push([0.5, 0.25]);
        let mut heard = [low_pass.now(); TAPS];
        for heard in &mut heard[1..] {
            low_pass.push([0.0; 2]);
            assert!(low_pass.rings());
            *heard = low_pass.now();
        }
        low_pass.push([0.0; 2]);
        assert_eq!((low_pass.rings(), low_pass.now()), (false, [0.0; 2]));
        for (n, [left, right]) in heard.into_iter().enumerate() {
            assert!(
                (left - 0.5 * WEIGHTS[TAPS - 1 - n]).abs() < 1e-7
                    && (left - 2.0 * right).abs() < 1e-7
            );
        }
        assert_eq!(
            WEIGHTS[..TAPS / 2].iter().rev().collect::<Vec<_>>(),
            WEIGHTS[TAPS / 2 + 1..].iter().collect::<Vec<_>>()
        );
    }
}

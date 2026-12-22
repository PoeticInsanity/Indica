// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::f32::consts::TAU;

pub const RATE: u32 = 48_000;

struct Pitch {
    lowest: f32,
    highest: f32,
}

const HEAVY: Pitch = Pitch {
    lowest: 30.0,
    highest: 55.0,
};
const LIGHT: Pitch = Pitch {
    lowest: 75.0,
    highest: 130.0,
};

pub const OWN: f32 = 0.75;

pub const PEAK: f32 = 0.9;

const FULL_SWINGS_PER_S: f32 = 125.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    rate: f32,
    phase: [f32; 2],
    size: [f32; 2],
}

fn bounded(level: f32) -> f32 {
    if level.is_nan() {
        0.0
    } else {
        level.clamp(0.0, 1.0)
    }
}

impl Wave {
    pub fn at(rate: u32) -> Wave {
        Wave {
            rate: rate as f32,
            phase: [0.0; 2],
            size: [0.0; 2],
        }
    }

    pub fn sounds(&self) -> bool {
        self.size != [0.0; 2]
    }

    pub fn frame(&mut self, levels: [f32; 2]) -> [f32; 2] {
        let target = levels.map(bounded);
        let step = FULL_SWINGS_PER_S / self.rate;
        let mut tone = [0.0f32; 2];
        for (m, pitch) in [HEAVY, LIGHT].iter().enumerate() {
            let size = &mut self.size[m];
            *size = if target[m] > *size {
                (*size + step).min(target[m])
            } else {
                (*size - step).max(target[m])
            };
            if *size == 0.0 {
                self.phase[m] = 0.0;
                continue;
            }
            tone[m] = *size * (TAU * self.phase[m]).sin();
            let hz = pitch.lowest + (pitch.highest - pitch.lowest) * *size;
            self.phase[m] = (self.phase[m] + hz / self.rate).fract();
        }
        [
            PEAK * (OWN * tone[0] + (1.0 - OWN) * tone[1]),
            PEAK * (OWN * tone[1] + (1.0 - OWN) * tone[0]),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOW: u32 = 3_000;

    fn played(wave: &mut Wave, levels: [f32; 2], frames: usize) -> Vec<[f32; 2]> {
        (0..frames).map(|_| wave.frame(levels)).collect()
    }

    fn rises(frames: &[[f32; 2]], side: usize) -> usize {
        frames
            .windows(2)
            .filter(|pair| pair[0][side] <= 0.0 && pair[1][side] > 0.0)
            .count()
    }

    fn peak(frames: &[[f32; 2]], side: usize) -> f32 {
        frames
            .iter()
            .fold(0.0, |most, frame| most.max(frame[side].abs()))
    }

    #[test]
    fn both_rates_play_the_same_tones_as_loud() {
        for (levels, hz, own) in [([1.0, 0.0], 55, 0), ([0.0, 1.0], 130, 1)] {
            for rate in [RATE, SLOW] {
                let frames = played(&mut Wave::at(rate), levels, rate as usize);
                assert!(rises(&frames, own).abs_diff(hz) <= 1);
                assert!((peak(&frames, own) - PEAK * OWN).abs() < 0.01);
                assert!((peak(&frames, 1 - own) - PEAK * (1.0 - OWN)).abs() < 0.01);
            }
        }
    }

    #[test]
    fn a_level_comes_and_goes_in_eight_milliseconds_at_both_rates() {
        for rate in [RATE, SLOW] {
            let ramp = rate as usize / 125;
            let mut wave = Wave::at(rate);
            assert!(!wave.sounds());
            played(&mut wave, [1.0; 2], ramp);
            assert!((wave.size[0] - 1.0).abs() < 1e-4 && wave.size[0] == wave.size[1]);
            played(&mut wave, [0.0; 2], ramp - 1);
            assert!(wave.sounds());
            played(&mut wave, [0.0; 2], 2);
            assert!(!wave.sounds());
            assert_eq!(wave, Wave::at(rate));
        }
    }

    #[test]
    fn nothing_overflows_and_nonsense_is_silence() {
        let loud = played(&mut Wave::at(SLOW), [9.0, f32::INFINITY], SLOW as usize);
        assert!(peak(&loud, 0) <= PEAK + 0.01 && peak(&loud, 1) <= PEAK + 0.01);
        let silent = played(&mut Wave::at(SLOW), [f32::NAN, -1.0], 64);
        assert!(silent.iter().all(|frame| *frame == [0.0; 2]));
    }
}

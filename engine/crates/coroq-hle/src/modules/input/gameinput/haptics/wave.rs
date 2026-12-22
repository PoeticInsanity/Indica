// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::f32::consts::TAU;

pub const RATE: u32 = 48_000;
pub const CHANNELS: usize = 4;
pub const LEFT: usize = 2;
pub const RIGHT: usize = 3;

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

    pub fn fill(&mut self, levels: [f32; 2], out: &mut [f32]) {
        let target = levels.map(bounded);
        for frame in out.chunks_exact_mut(CHANNELS) {
            frame.fill(0.0);
            [frame[LEFT], frame[RIGHT]] = self.frame(target);
        }
    }

    pub fn samples(&mut self, levels: [f32; 2], out: &mut [[i8; 2]]) {
        let target = levels.map(bounded);
        for frame in out {
            *frame = self
                .frame(target)
                .map(|side| (side * f32::from(i8::MAX)).round() as i8);
        }
    }

    fn frame(&mut self, target: [f32; 2]) -> [f32; 2] {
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

    fn endpoint(wave: &mut Wave, levels: [f32; 2], frames: usize) -> Vec<[f32; 2]> {
        let mut out = vec![1.0; frames * CHANNELS];
        wave.fill(levels, &mut out);
        assert!(
            out.chunks_exact(CHANNELS)
                .all(|frame| frame[..LEFT] == [0.0; 2]),
            "the speaker's channels stay silent"
        );
        out.chunks_exact(CHANNELS)
            .map(|frame| [frame[LEFT], frame[RIGHT]])
            .collect()
    }

    fn radio(wave: &mut Wave, levels: [f32; 2], frames: usize) -> Vec<[f32; 2]> {
        let mut out = vec![[0; 2]; frames];
        wave.samples(levels, &mut out);
        out.iter()
            .map(|frame| frame.map(|side| f32::from(side) / 127.0))
            .collect()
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
            let fast = endpoint(&mut Wave::at(RATE), levels, RATE as usize);
            let slow = radio(&mut Wave::at(SLOW), levels, SLOW as usize);
            for frames in [&fast, &slow] {
                assert!(rises(frames, own).abs_diff(hz) <= 1);
                assert!((peak(frames, own) - PEAK * OWN).abs() < 0.01);
                assert!((peak(frames, 1 - own) - PEAK * (1.0 - OWN)).abs() < 0.01);
            }
        }
    }

    #[test]
    fn a_level_comes_and_goes_in_eight_milliseconds_at_both_rates() {
        for rate in [RATE, SLOW] {
            let ramp = rate as usize / 125;
            let mut wave = Wave::at(rate);
            assert!(!wave.sounds());
            wave.fill([1.0; 2], &mut vec![0.0; ramp * CHANNELS]);
            assert!((wave.size[0] - 1.0).abs() < 1e-4 && wave.size[0] == wave.size[1]);
            wave.fill([0.0; 2], &mut vec![0.0; (ramp - 1) * CHANNELS]);
            assert!(wave.sounds());
            wave.fill([0.0; 2], &mut [0.0; 2 * CHANNELS]);
            assert!(!wave.sounds());
            assert_eq!(wave, Wave::at(rate));
        }
    }

    #[test]
    fn nothing_overflows_and_nonsense_is_silence() {
        let loud = radio(&mut Wave::at(SLOW), [9.0, f32::INFINITY], SLOW as usize);
        assert!(peak(&loud, 0) <= PEAK + 0.01 && peak(&loud, 1) <= PEAK + 0.01);
        let silent = radio(&mut Wave::at(SLOW), [f32::NAN, -1.0], 64);
        assert!(silent.iter().all(|frame| *frame == [0.0; 2]));
    }
}

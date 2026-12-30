// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::Levels;
use super::loud::Speaker;
use super::low_pass::LowPass;
use super::ring::{Listener, Ring};
use super::wave::{RATE, Wave};

pub const CHANNELS: usize = 4;
pub const SPEAKER: usize = 1;
pub const LEFT: usize = 2;
pub const RIGHT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Nothing,
    Coming,
    Playing,
}

pub struct Voice<'a> {
    rate: u32,
    wave: Wave,
    title: Listener<'a>,
    low_pass: LowPass,
    levels: Levels,
    left: usize,
    speaker: Option<Speaker<'a>>,
}

impl<'a> Voice<'a> {
    pub fn at(rate: u32, title: &'a Ring) -> Voice<'a> {
        Voice {
            rate,
            wave: Wave::at(rate),
            title: Listener::new(title),
            low_pass: LowPass::new(),
            levels: Levels::default(),
            left: 0,
            speaker: None,
        }
    }

    pub fn speaking(self, sound: &'a Ring) -> Voice<'a> {
        Voice { speaker: Some(Speaker::new(sound)), ..self }
    }

    pub fn hush(&mut self) {
        if let Some(speaker) = &mut self.speaker {
            speaker.hush();
        }
    }

    fn steps(&self) -> usize {
        (RATE / self.rate) as usize
    }

    pub fn begin(&mut self, levels: Levels, frames: usize) -> Sound {
        if let Some(speaker) = &mut self.speaker {
            speaker.begin(frames);
        }
        self.levels = levels;
        let coming = if levels.title == 0 {
            self.title.skip();
            self.left = 0;
            false
        } else {
            self.left = self.title.take(frames * self.steps());
            self.title.sounds()
        };
        if levels.motors() != [0.0; 2]
            || self.wave.sounds()
            || self.low_pass.rings()
            || coming && self.left > 0
        {
            Sound::Playing
        } else if coming {
            Sound::Coming
        } else {
            Sound::Nothing
        }
    }

    pub fn rest(&mut self) {
        self.wave = Wave::at(self.rate);
        if self.low_pass.rings() {
            self.low_pass = LowPass::new();
        }
        self.title.skip();
        self.left = 0;
    }

    pub fn fill(&mut self, out: &mut [f32]) {
        for frame in out.chunks_exact_mut(CHANNELS) {
            frame.fill(0.0);
            if let Some(speaker) = &mut self.speaker {
                frame[SPEAKER] = speaker.next();
            }
            [frame[LEFT], frame[RIGHT]] = self.frame();
        }
    }

    pub fn samples(&mut self, out: &mut [[i8; 2]]) {
        for frame in out {
            *frame = self
                .frame()
                .map(|side| (side * f32::from(i8::MAX)).round() as i8);
        }
    }

    fn frame(&mut self) -> [f32; 2] {
        let tones = self.wave.frame(self.levels.motors());
        let gain = self.title.gain() * f32::from(self.levels.title) / 100.0;
        for _ in 0..self.steps() {
            if self.left > 0 {
                self.left -= 1;
                self.low_pass
                    .push(self.title.next().map(|side| side * gain));
            } else if self.low_pass.rings() {
                self.low_pass.push([0.0; 2]);
            }
        }
        let title = self.low_pass.now();
        [0, 1].map(|side| (tones[side] + title[side]).clamp(-1.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::super::ring::BLOCK;
    use super::*;

    const PULL: usize = 480;
    const MOTORS: Levels = Levels {
        heavy: 0x9000,
        light: 0x3000,
        title: 0,
    };

    fn mix(title: u8) -> Levels {
        Levels {
            heavy: 0,
            light: 0,
            title,
        }
    }

    fn push(ring: &Ring, blocks: usize, left: f32, right: f32) {
        for _ in 0..blocks {
            ring.push(&[left; BLOCK], &[right; BLOCK]);
        }
    }

    fn pull(voice: &mut Voice, levels: Levels) -> (Sound, Vec<f32>) {
        let sound = voice.begin(levels, PULL);
        let mut out = vec![9.0; PULL * CHANNELS];
        voice.fill(&mut out);
        (sound, out)
    }

    #[test]
    fn the_motors_alone_play_exactly_their_tones() {
        let ring = Ring::new();
        let mut voice = Voice::at(RATE, &ring);
        let mut wave = Wave::at(RATE);
        for levels in [mix(0), MOTORS, MOTORS, mix(100), mix(0)] {
            push(&ring, 8, 0.5, 0.5);
            voice.title.skip();
            let (sound, out) = pull(&mut voice, levels);
            assert_eq!(sound == Sound::Nothing, levels == mix(0) && !wave.sounds());
            for frame in out.chunks_exact(CHANNELS) {
                let [left, right] = wave.frame(levels.motors());
                assert_eq!(frame, [0.0, 0.0, left, right]);
            }
        }
    }

    #[test]
    fn the_titles_mix_plays_eight_decibels_louder_at_the_players_strength() {
        for (percent, side) in [(100, 0.502_38), (50, 0.251_19), (1, 0.005_023_8)] {
            let ring = Ring::new();
            let mut voice = Voice::at(RATE, &ring);
            push(&ring, 3, 0.2, -0.1);
            assert_eq!(voice.begin(mix(percent), PULL), Sound::Coming);
            push(&ring, 5, 0.2, -0.1);
            pull(&mut voice, mix(percent));
            let (sound, out) = pull(&mut voice, mix(percent));
            assert_eq!(sound, Sound::Playing);
            for frame in out.chunks_exact(CHANNELS) {
                assert_eq!(frame[..LEFT], [0.0; 2], "the pad's speaker stays silent");
                assert!(
                    (frame[LEFT] - side).abs() < 1e-4 && (frame[RIGHT] + side / 2.0).abs() < 1e-4
                );
            }
        }
    }

    #[test]
    fn a_gain_told_by_the_title_takes_the_place_of_the_eight_decibels() {
        let ring = Ring::new();
        ring.amplify(10.0);
        let mut voice = Voice::at(RATE, &ring);
        push(&ring, 8, 0.05, -0.3);
        pull(&mut voice, mix(100));
        let (_, out) = pull(&mut voice, mix(100));
        for frame in out.chunks_exact(CHANNELS) {
            assert!((frame[LEFT] - 0.5).abs() < 1e-3 && (frame[RIGHT] + 1.0).abs() < 1e-3, "{frame:?}");
        }
    }

    #[test]
    fn both_play_together_and_never_overflow() {
        let ring = Ring::new();
        let mut voice = Voice::at(RATE, &ring);
        let mut wave = Wave::at(RATE);
        let levels = Levels {
            title: 100,
            ..MOTORS
        };
        push(&ring, 8, 0.1, 0.9);
        pull(&mut voice, levels);
        (0..PULL).for_each(|_| _ = wave.frame(levels.motors()));
        let (_, out) = pull(&mut voice, levels);
        for frame in out.chunks_exact(CHANNELS) {
            let [left, right] = wave.frame(levels.motors());
            assert!((frame[LEFT] - left - 0.251_19).abs() < 1e-4);
            assert!((frame[RIGHT] - (right + 1.0).min(1.0)).abs() < 1e-4);
        }
    }

    #[test]
    fn the_speaker_plays_its_own_sound_whatever_the_actuators_play() {
        let (title, sound) = (Ring::new(), Ring::new());
        let mut voice = Voice::at(RATE, &title).speaking(&sound);
        let mut wave = Wave::at(RATE);
        let levels = Levels { title: 100, ..MOTORS };
        for turn in 0..12 {
            push(&title, 2, 0.0, 0.0);
            push(&sound, 2, 0.2, 0.2);
            let (_, out) = pull(&mut voice, levels);
            for frame in out.chunks_exact(CHANNELS) {
                let [left, right] = wave.frame(levels.motors());
                assert_eq!([frame[0], frame[LEFT], frame[RIGHT]], [0.0, left, right]);
                match turn {
                    0..=1 => assert_eq!(frame[SPEAKER], 0.0, "the margin is not there yet"),
                    2 => assert!((0.0..0.401).contains(&frame[SPEAKER])),
                    _ => assert!((frame[SPEAKER] - 0.4).abs() < 1e-4),
                }
            }
        }
        for turn in 0..6 {
            let (_, out) = pull(&mut voice, mix(0));
            assert!(turn < 5 || out.chunks_exact(CHANNELS).all(|frame| frame[SPEAKER] == 0.0));
        }
        push(&sound, 6, 0.2, 0.2);
        voice.hush();
        let (_, out) = pull(&mut voice, mix(0));
        assert!(out.chunks_exact(CHANNELS).all(|frame| frame[SPEAKER] == 0.0), "it is for another pad");
    }

    #[test]
    fn a_muted_mix_stops_with_the_filter_and_is_not_caught_up() {
        let ring = Ring::new();
        let mut voice = Voice::at(RATE, &ring);
        push(&ring, 8, 0.2, 0.2);
        assert_eq!(pull(&mut voice, mix(100)).0, Sound::Playing);
        let (sound, out) = pull(&mut voice, mix(0));
        assert_eq!(sound, Sound::Playing);
        assert!(out[2] > 0.4 && out[PULL * CHANNELS - 1] == 0.0);
        push(&ring, 4, 0.2, 0.2);
        assert_eq!(
            pull(&mut voice, mix(0)),
            (Sound::Nothing, vec![0.0; PULL * CHANNELS])
        );
        assert_eq!(voice.begin(mix(100), PULL), Sound::Nothing);
    }

    #[test]
    fn a_pad_at_three_kilohertz_gets_the_same_mix() {
        let ring = Ring::new();
        let mut voice = Voice::at(3_000, &ring);
        push(&ring, 8, 0.2, -2.0);
        assert_eq!(voice.begin(mix(100), 64), Sound::Playing);
        let mut out = [[0i8; 2]; 64];
        voice.samples(&mut out);
        assert!(out[0][0].abs() < 2 && out[24..].iter().all(|frame| *frame == [64, -127]));
        voice.rest();
        assert_eq!(voice.begin(mix(100), 64), Sound::Nothing);
    }
}

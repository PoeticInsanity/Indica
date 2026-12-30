// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::ring::{Listener, Ring};

const GAIN: f32 = 2.0;
const TOP: f32 = 0.98;
const OPENS: f32 = 1.0 / 96.0;
const RETURNS: f32 = 1.0 / 4_800.0;
const FADES: f32 = 0.98;
const GONE: f32 = 1.0 / 32_768.0;

pub struct Loud {
    open: f32,
    held: f32,
    last: f32,
    tail: f32,
}

impl Loud {
    pub const fn new() -> Loud {
        Loud { open: 0.0, held: 1.0, last: 0.0, tail: 0.0 }
    }

    pub fn play(&mut self, sample: Option<f32>) -> f32 {
        if sample.is_none() && self.open > 0.0 {
            self.open = 0.0;
            self.tail = self.last;
        }
        self.tail = if self.tail.abs() < GONE { 0.0 } else { self.tail * FADES };
        let Some(sample) = sample else {
            return self.tail;
        };
        let loud = if sample.is_finite() { sample * GAIN } else { 0.0 };
        self.open = (self.open + OPENS).min(1.0);
        self.held = (self.held + RETURNS).min(1.0).min(TOP / loud.abs());
        self.last = (loud * self.held * self.open + self.tail * (1.0 - self.open)).clamp(-TOP, TOP);
        self.last
    }
}

pub struct Speaker<'a> {
    sound: Listener<'a>,
    left: usize,
    loud: Loud,
}

impl<'a> Speaker<'a> {
    pub fn new(sound: &'a Ring) -> Speaker<'a> {
        Speaker { sound: Listener::patient(sound), left: 0, loud: Loud::new() }
    }

    pub fn sounds(&self) -> bool {
        self.sound.sounds()
    }

    pub fn begin(&mut self, frames: usize) -> bool {
        self.left = self.sound.take(frames);
        self.left > 0
    }

    pub fn hush(&mut self) {
        self.sound.skip();
        self.left = 0;
    }

    pub fn rest(&mut self) {
        self.hush();
        self.loud = Loud::new();
    }

    pub fn next(&mut self) -> f32 {
        let sample = (self.left > 0).then(|| {
            self.left -= 1;
            self.sound.next()[1]
        });
        self.loud.play(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::super::ring::BLOCK;
    use super::*;

    #[test]
    fn a_speaker_told_to_hush_fades_and_takes_only_what_comes_after() {
        let ring = Ring::new();
        let mut speaker = Speaker::new(&ring);
        let push = |level| (0..6).for_each(|_| ring.push(&[0.0; BLOCK], &[level; BLOCK]));
        push(0.4);
        assert!(speaker.sounds() && speaker.begin(480));
        let last = (0..480).map(|_| speaker.next()).last().unwrap();
        assert!((last - 0.8).abs() < 1e-3, "the right side, twice as loud");
        speaker.hush();
        assert!(!speaker.sounds() && !speaker.begin(480));
        assert!((speaker.next() - 0.8 * FADES).abs() < 1e-3);
        push(0.1);
        assert!(speaker.begin(480));
        let last = (0..480).map(|_| speaker.next()).last().unwrap();
        assert!((last - 0.2).abs() < 1e-3);
        speaker.rest();
        assert_eq!(speaker.next(), 0.0, "nothing is left to fade");
    }

    fn play(loud: &mut Loud, sample: f32, count: usize) -> Vec<f32> {
        (0..count).map(|_| loud.play(Some(sample))).collect()
    }

    fn steps(played: &[f32]) -> f32 {
        played.windows(2).map(|two| (two[1] - two[0]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn a_sound_plays_twice_as_loud_and_opens_in_two_milliseconds() {
        let mut loud = Loud::new();
        let played = play(&mut loud, 0.25, 200);
        assert!((played[0] - 0.5 / 96.0).abs() < 1e-6 && steps(&played) < 0.006);
        assert!(played[96..].iter().all(|side| (side - 0.5).abs() < 1e-5));
    }

    #[test]
    fn a_loud_sound_is_held_under_the_top_and_let_go_slowly() {
        let mut loud = Loud::new();
        play(&mut loud, 0.1, 200);
        let peaks = play(&mut loud, -3.0, 50);
        assert!(peaks.iter().all(|side| (*side + TOP).abs() < 1e-5));
        let after = play(&mut loud, 0.1, 4_800);
        assert!(after[0] < 0.04, "still held right after the peak: {}", after[0]);
        assert!((after[4_799] - 0.2).abs() < 1e-3 && steps(&after) < 0.001, "back within 0.1 s");
    }

    #[test]
    fn a_sound_cut_short_fades_and_never_clicks_when_it_comes_back() {
        let mut loud = Loud::new();
        play(&mut loud, 0.4, 200);
        let tail: Vec<f32> = (0..30).map(|_| loud.play(None)).collect();
        assert!(tail[0] < 0.8 && tail[0] > 0.78 && tail[29] < 0.45 && steps(&tail) < 0.017);
        let back = play(&mut loud, 0.4, 120);
        assert!((back[0] - tail[29]).abs() < 0.02 && steps(&back) < 0.02);
        assert!((back[119] - 0.8).abs() < 1e-3);
        let end = (0..2_000).map(|_| loud.play(None)).last();
        assert_eq!(end, Some(0.0));
    }

    #[test]
    fn a_sample_that_is_not_a_number_is_silence() {
        let mut loud = Loud::new();
        for sample in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(loud.play(Some(sample)), 0.0);
        }
        assert!(loud.play(Some(f32::MAX / 4.0)).is_finite());
        assert!((play(&mut loud, 0.25, 6_000)[5_999] - 0.5).abs() < 1e-3);
    }
}

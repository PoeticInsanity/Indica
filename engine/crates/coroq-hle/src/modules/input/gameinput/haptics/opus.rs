// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use opus_pure::{Application, OpusEncoder, RateControl};

use super::super::dualsense::{SOUND_BYTES, SOUND_PACKETS, SpeakerSound};
use super::loud::Speaker;
use super::ring::Ring;
use super::wave::RATE;

const PACKET: usize = 480;
const PACKETS_PER_S: usize = RATE as usize / PACKET;

const OURS: usize = 16;
const THEIRS: usize = 15;
pub const TAKEN: usize = SOUND_PACKETS * PACKET / THEIRS * OURS;

const PAST: usize = 3;

pub const TAIL: u8 = 47;

pub struct Packets<'a> {
    speaker: Speaker<'a>,
    past: [f32; PAST],
    tail: u8,
    encoder: Option<Box<OpusEncoder>>,
}

fn encoder() -> Result<Box<OpusEncoder>, String> {
    let mut encoder =
        OpusEncoder::new(RATE as i32, 2, Application::RestrictedLowDelay).map_err(|e| e.to_string())?;
    encoder.bitrate_bps = (8 * SOUND_BYTES * PACKETS_PER_S) as i32;
    encoder.rate_control = RateControl::Cbr;
    encoder.complexity = 5;
    Ok(Box::new(encoder))
}

fn between(samples: &[f32; PAST + TAKEN], at: usize) -> f32 {
    let (whole, part) = (at * OURS / THEIRS, (at * OURS % THEIRS) as f32 / THEIRS as f32);
    let [a, b, c, d] = [0, 1, 2, 3].map(|k| samples[whole + k]);
    let bend = 2.0 * a - 5.0 * b + 4.0 * c - d + part * (3.0 * (b - c) + d - a);
    b + 0.5 * part * (c - a + part * bend)
}

impl<'a> Packets<'a> {
    pub fn new(sound: &'a Ring) -> Packets<'a> {
        Packets { speaker: Speaker::new(sound), past: [0.0; PAST], tail: 0, encoder: None }
    }

    fn rest(&mut self) {
        self.speaker.rest();
        self.past = [0.0; PAST];
    }

    pub fn next(&mut self, told: bool) -> Result<Option<SpeakerSound>, String> {
        if !told {
            self.tail = 0;
            self.rest();
            return Ok(None);
        }
        let loud = self.speaker.sounds();
        if self.speaker.begin(TAKEN) && loud {
            self.tail = TAIL;
        } else {
            self.tail = self.tail.saturating_sub(1);
        }
        if self.tail > 0 {
            return self.sound().map(Some);
        }
        if !loud {
            self.rest();
        }
        Ok(None)
    }

    fn sound(&mut self) -> Result<SpeakerSound, String> {
        let mut samples = [0.0; PAST + TAKEN];
        samples[..PAST].copy_from_slice(&self.past);
        samples[PAST..].fill_with(|| self.speaker.next());
        self.past.copy_from_slice(&samples[TAKEN..]);
        let mut both = [0.0; 2 * SOUND_PACKETS * PACKET];
        for (at, frame) in both.chunks_exact_mut(2).enumerate() {
            frame.fill(between(&samples, at));
        }
        let encoder = match &mut self.encoder {
            Some(encoder) => encoder,
            none => none.insert(encoder()?),
        };
        let mut sound = [[0; SOUND_BYTES]; SOUND_PACKETS];
        for (packet, frames) in sound.iter_mut().zip(both.chunks_exact(2 * PACKET)) {
            let bytes = encoder.encode(frames, PACKET, packet).map_err(|e| e.to_string())?;
            if bytes != SOUND_BYTES {
                return Err(format!("a packet of {bytes} bytes"));
            }
        }
        Ok(sound)
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use opus_pure::OpusDecoder;

    use super::super::ring::BLOCK;
    use super::*;

    const FULL_BAND_STEREO_10_MS: u8 = 0xF4;

    struct Mixer<'a> {
        ring: &'a Ring,
        at: usize,
    }

    impl Mixer<'_> {
        fn blocks(&mut self, count: usize, level: f64) {
            for _ in 0..count {
                let side = std::array::from_fn(|i| {
                    (level * (TAU * 1_000.0 * (self.at + i) as f64 / f64::from(RATE)).sin()) as f32
                });
                self.ring.push(&side, &side);
                self.at += BLOCK;
            }
        }
    }

    #[test]
    fn the_pads_time_is_a_sixteenth_shorter_and_reports_join_without_a_step() {
        assert_eq!((TAKEN, PACKETS_PER_S), (4 * BLOCK, 100));
        let line = |from: usize| std::array::from_fn(|i| (from + i) as f32);
        for report in 0..3 {
            let samples: [f32; PAST + TAKEN] = line(report * TAKEN);
            for at in 0..SOUND_PACKETS * PACKET {
                let time = ((report * SOUND_PACKETS * PACKET + at) as f64 * 16.0 / 15.0) as f32 + 1.0;
                assert!((between(&samples, at) - time).abs() < 1e-3, "{report} {at}");
            }
        }
    }

    #[test]
    fn a_sound_comes_back_out_of_its_packets_at_its_level_and_pitch() {
        let ring = Ring::new();
        let mut packets = Packets::new(&ring);
        let mut mixer = Mixer { ring: &ring, at: 0 };
        let mut decoder = OpusDecoder::new(RATE as i32, 2).unwrap();
        let mut heard = Vec::new();
        mixer.blocks(4, 0.2);
        for _ in 0..30 {
            mixer.blocks(4, 0.2);
            for packet in packets.next(true).unwrap().expect("it flows") {
                assert_eq!(packet[0], FULL_BAND_STEREO_10_MS);
                let mut frames = [0.0f32; 2 * PACKET];
                assert_eq!(decoder.decode(&packet, PACKET, &mut frames).unwrap(), PACKET);
                heard.extend(frames.chunks_exact(2).map(|frame| {
                    assert!((frame[0] - frame[1]).abs() < 1e-3, "the pad plays either side");
                    f64::from(frame[1])
                }));
            }
        }
        let heard = &heard[10 * PACKET..];
        let [sine, cosine] = [f64::sin, f64::cos].map(|wave| {
            let along = |(at, side): (usize, &f64)| side * wave(TAU * 1_000.0 * 16.0 / 15.0 * at as f64 / f64::from(RATE));
            2.0 * heard.iter().enumerate().map(along).sum::<f64>() / heard.len() as f64
        });
        let level = sine.hypot(cosine);
        assert!((level - 0.4).abs() < 0.01, "twice as loud as the title's: {level}");
        let power = heard.iter().map(|side| side * side).sum::<f64>() / heard.len() as f64;
        assert!((power - level * level / 2.0).max(0.0).sqrt() < 0.02, "nothing else is heard");
    }

    #[test]
    fn a_pause_is_sent_for_a_second_and_then_nothing_until_enough_of_a_sound_came() {
        let ring = Ring::new();
        let mut packets = Packets::new(&ring);
        let mut mixer = Mixer { ring: &ring, at: 0 };
        let mut turn = |mixer: &mut Mixer, level: f64| {
            mixer.blocks(4, level);
            packets.next(true).unwrap().is_some()
        };
        assert!(!(0..5).any(|_| turn(&mut mixer, 0.0)), "nothing to play");
        for _ in 0..2 {
            assert!(!turn(&mut mixer, 0.2), "the margin is not there yet");
            assert!((0..5).all(|_| turn(&mut mixer, 0.2)));
            let sent = (0..100).take_while(|_| turn(&mut mixer, 0.0)).count();
            assert_eq!(sent, usize::from(TAIL), "what was left of the sound, then the pause");
            assert!(!(0..5).any(|_| turn(&mut mixer, 0.0)));
        }
    }

    #[test]
    fn a_short_pause_does_not_stop_the_packets() {
        let ring = Ring::new();
        let mut packets = Packets::new(&ring);
        let mut mixer = Mixer { ring: &ring, at: 0 };
        mixer.blocks(4, 0.2);
        for turn in 0..120 {
            mixer.blocks(4, if turn % 40 < 5 { 0.2 } else { 0.0 });
            assert!(packets.next(true).unwrap().is_some(), "{turn}");
        }
        assert!(packets.next(false).unwrap().is_none(), "the pad gave its speaker back");
        mixer.blocks(4, 0.2);
        assert!(packets.next(true).unwrap().is_none(), "a new margin is needed");
    }
}

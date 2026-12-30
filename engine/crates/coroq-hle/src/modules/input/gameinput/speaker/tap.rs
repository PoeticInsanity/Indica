// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, PoisonError};

use coroq_game::hooks::SpeakerTaps;

use super::super::haptics;
use super::super::haptics::ring::{BLOCK, FLOOR, Ring};
use super::super::title_mix::{Group, Mixer, read};
use super::title::{self, Part, Placed};
use super::{Live, SOUND, leave};

static FRAME: Mutex<Frame> = Mutex::new(Frame::new(None));

pub(in super::super) unsafe fn hear(mixer: &Mixer, at: usize, live: Live) {
    let Some(placed) = title::placed() else {
        return;
    };
    let mut frame = FRAME.lock().unwrap_or_else(PoisonError::into_inner);
    let fed = || live.wireless || haptics::audio_for(live.pad);
    if !unsafe { frame.hear(placed, mixer, at, live, fed, &SOUND) } {
        leave(live.pad);
    }
}

struct Frame {
    number: Option<u32>,
    sum: [f32; BLOCK],
    line: bool,
}

unsafe fn side<'a>(taps: &SpeakerTaps, mixer: &Mixer, group: usize) -> Option<&'a mut [f32; BLOCK]> {
    unsafe {
        let in_time = read::<u32>(group + taps.domain_at) == 0 || read::<u8>(group + taps.settles_at) != 0;
        if !in_time || mixer.channels(group) != 1 {
            return None;
        }
        mixer.channel(group, 0).map(|side| &mut *side)
    }
}

impl Frame {
    const fn new(number: Option<u32>) -> Frame {
        Frame { number, sum: [0.0; BLOCK], line: false }
    }

    fn turn(&mut self, now: u32, sound: &Ring) -> bool {
        if self.number == Some(now) {
            return false;
        }
        if self.number.is_some_and(|last| last.wrapping_add(1) == now) {
            sound.push(&self.sum, &self.sum);
        }
        *self = Frame::new(Some(now));
        true
    }

    unsafe fn hear(
        &mut self,
        placed: &Placed,
        mixer: &Mixer,
        at: usize,
        live: Live,
        fed: impl FnOnce() -> bool,
        sound: &Ring,
    ) -> bool {
        let taps = &placed.sites.taps;
        let Some(Group { manager, index }) = (unsafe { mixer.group(at) }) else {
            return true;
        };
        if self.turn(unsafe { read(manager + taps.frame_at) }, sound) && !fed() {
            return false;
        }
        let Some(part) = (unsafe { placed.part(at, index) }) else {
            return true;
        };
        let Some(side) = (unsafe { side(taps, mixer, at) }) else {
            return true;
        };
        let taken = match part {
            Part::Marked => live.phone,
            Part::Line { by_phone } => live.phone && by_phone,
            Part::Scanner => live.radio && !self.line,
        };
        if taken {
            for (sum, sample) in self.sum.iter_mut().zip(side.iter()) {
                *sum += sample;
            }
            if live.alone {
                side.fill(0.0);
            }
        }
        if matches!(part, Part::Line { .. }) {
            self.line |= side.iter().any(|sample| sample.abs() >= FLOOR);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::haptics::ring::Listener;
    use super::super::title::fake::{FIRST_BUS, PAD, POLICE, Speaking, sites};
    use super::*;

    const BOTH: Live = Live { pad: 0, phone: true, radio: true, alone: false, wireless: false };

    struct Mix<'a> {
        title: Speaking,
        frame: Frame,
        ring: &'a Ring,
        number: u32,
    }

    impl Mix<'_> {
        fn sounds(&mut self, group: usize, level: f32) {
            self.title.title.sides[group][0].fill(level);
        }

        fn step(&mut self, group: usize, live: Live, fed: bool) -> bool {
            let mixer = self.title.title.mixer();
            let at = self.title.title.at(group);
            unsafe { self.frame.hear(&self.title.placed, &mixer, at, live, || fed, self.ring) }
        }

        fn mixed(&mut self, live: Live) -> f32 {
            let order = [PAD, FIRST_BUS + 1, FIRST_BUS, FIRST_BUS + 7, 0, POLICE, 2];
            self.number = self.number.wrapping_add(1);
            self.title.frame(self.number);
            for group in order {
                assert!(self.step(group, live, true));
            }
            self.frame.sum[BLOCK - 1]
        }

        fn left(&self, group: usize) -> f32 {
            self.title.title.sides[group][0][0]
        }
    }

    fn a_call(ring: &Ring) -> Mix<'_> {
        let mut mix = Mix { title: Speaking::new(), frame: Frame::new(None), ring, number: u32::MAX - 2 };
        for group in 0..FIRST_BUS + 8 {
            mix.sounds(group, 0.0);
        }
        mix.title.give(0, 71, sites().lines.by_phone[0]);
        mix.title.give(1, 72, 0x1234);
        mix
    }

    #[test]
    fn the_phone_and_the_police_are_copied_and_the_pc_keeps_them() {
        let ring = Ring::new();
        let mut mix = a_call(&ring);
        mix.sounds(PAD, 0.1);
        assert_eq!(mix.mixed(BOTH), 0.1);
        mix.sounds(POLICE, 0.2);
        assert_eq!(mix.mixed(BOTH), 0.1 + 0.2);
        assert_eq!(mix.mixed(Live { phone: false, ..BOTH }), 0.2);
        assert_eq!(mix.mixed(Live { radio: false, ..BOTH }), 0.1);
        mix.sounds(FIRST_BUS, 0.4);
        assert_eq!(mix.mixed(BOTH), 0.1 + 0.4, "the police's group carries the call too: not twice");
        assert_eq!([PAD, FIRST_BUS, POLICE].map(|group| mix.left(group)), [0.1, 0.4, 0.2]);
    }

    #[test]
    fn a_call_on_the_pad_alone_leaves_the_pc_and_the_police_still_play() {
        let alone = Live { alone: true, ..BOTH };
        let ring = Ring::new();
        let mut mix = a_call(&ring);
        mix.sounds(FIRST_BUS, 0.4);
        mix.sounds(POLICE, 0.2);
        assert_eq!(mix.mixed(alone), 0.4 + 0.2);
        assert_eq!([FIRST_BUS, POLICE].map(|group| mix.left(group)), [0.0; 2]);
        mix.sounds(FIRST_BUS, 0.4);
        mix.sounds(POLICE, 0.2);
        assert_eq!(mix.mixed(Live { radio: false, ..alone }), 0.4);
        assert_eq!([FIRST_BUS, POLICE].map(|group| mix.left(group)), [0.0, 0.2]);
    }

    #[test]
    fn a_line_of_the_world_stays_on_the_pc_and_never_comes_through_the_police() {
        let alone = Live { alone: true, ..BOTH };
        let ring = Ring::new();
        let mut mix = a_call(&ring);
        mix.sounds(FIRST_BUS + 1, 0.3);
        mix.sounds(POLICE, 0.3);
        for live in [BOTH, alone] {
            assert_eq!(mix.mixed(live), 0.0);
            assert_eq!([FIRST_BUS + 1, POLICE].map(|group| mix.left(group)), [0.3; 2]);
        }
        mix.sounds(FIRST_BUS + 1, FLOOR * 0.9);
        assert_eq!(mix.mixed(BOTH), 0.3, "a line too quiet to be heard");
    }

    #[test]
    fn each_frame_is_handed_over_whole_when_the_next_one_starts() {
        let ring = Ring::new();
        let mut listener = Listener::new(&ring);
        let mut mix = a_call(&ring);
        let mut play = |hole: u32, level: f32| {
            mix.number = mix.number.wrapping_add(hole);
            mix.sounds(PAD, level);
            assert_eq!(mix.mixed(BOTH), level);
        };
        for level in [0.1, 0.2, 0.3, 0.4] {
            play(0, level);
        }
        assert_eq!(listener.take(BLOCK), BLOCK, "three frames, the fourth is not whole yet");
        assert_eq!(listener.next(), [0.1; 2]);
        play(5, 0.9);
        play(0, 0.5);
        let rest: Vec<f32> = (0..listener.take(8 * BLOCK)).map(|_| listener.next()[0]).collect();
        assert_eq!(rest.len(), 4 * BLOCK - 1);
        assert!(!rest.contains(&0.4), "a frame followed by a hole is dropped");
        assert_eq!(rest.last(), Some(&0.9));
    }

    #[test]
    fn a_pad_whose_audio_stops_lets_the_sound_go_at_the_next_frame() {
        let ring = Ring::new();
        let mut mix = a_call(&ring);
        mix.sounds(PAD, 0.1);
        mix.mixed(BOTH);
        assert!(mix.step(PAD, BOTH, false), "asked once a frame only");
        mix.title.frame(mix.number.wrapping_add(1));
        assert!(!mix.step(PAD, BOTH, false));
        assert_eq!(mix.frame.sum[0], 0.0);
    }

    #[test]
    fn a_group_that_is_not_plain_sound_is_left_alone() {
        let taps = sites().taps;
        type Change = fn(&mut Speaking, &SpeakerTaps);
        let changes: [(&str, Change, bool); 4] = [
            ("in the other domain", |title, taps| title.title.set(PAD, taps.domain_at, 1u32), false),
            (
                "brought back from it",
                |title, taps| {
                    title.title.set(PAD, taps.domain_at, 1u32);
                    title.title.set(PAD, taps.settles_at, 1u8);
                },
                true,
            ),
            ("in stereo", |title, _| title.title.set(PAD, title.title.mix.channels_at, 2u32), false),
            ("with no buffer", |title, _| title.title.set(PAD, title.title.mix.buffers_at, 0usize), false),
        ];
        for (what, change, heard) in changes {
            let ring = Ring::new();
            let mut mix = a_call(&ring);
            mix.sounds(PAD, 0.1);
            change(&mut mix.title, &taps);
            assert_eq!(mix.mixed(BOTH), if heard { 0.1 } else { 0.0 }, "{what}");
        }
    }
}

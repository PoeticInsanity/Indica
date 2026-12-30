// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, TryLockError};
use std::thread::Thread;
use std::time::{Duration, Instant};

use super::super::dualsense::{
    Haptics, Out, SAMPLE_BLOCKS, SAMPLE_FRAMES, SAMPLES_REPORT, SPEAKING_REPORT, Sony, Speaker, samples as samples_report,
    speaking as speaking_report,
};
use super::super::speaker::SOUND;
use super::opus::Packets;
use super::ring::{Ring, TITLE};
use super::voice::{Sound, Voice};
use super::{Feel, Levels, Switch, live, now_ms};

const RATE: u32 = 3_000;

const PERIOD: Duration = Duration::from_nanos(SAMPLE_FRAMES as u64 * 1_000_000_000 / RATE as u64);

const SILENT_REPORTS: u8 = 12;

const RUN_DRY: Duration = PERIOD.saturating_mul(3);

const REFUSALS: u8 = 3;

const LISTEN: Duration = Duration::from_millis(10);

const COMING: Duration = Duration::from_millis(4);

pub const LINK_LEAST: u32 = 100;

const LINK_SPAN: Duration = Duration::from_secs(2);

pub fn carries(
    kind: Sony,
    bluetooth: bool,
    longest_output: usize,
    switch: Switch,
    feel: Feel,
) -> bool {
    kind == Sony::DualSense
        && bluetooth
        && longest_output >= SAMPLES_REPORT
        && switch == Switch::Audio
        && feel != Feel::Off
}

pub fn can_speak(kind: Sony, bluetooth: bool, longest_output: usize) -> bool {
    kind == Sony::DualSense && bluetooth && longest_output >= SPEAKING_REPORT
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkCheck {
    first: Option<Instant>,
    reports: u32,
}

impl LinkCheck {
    pub fn report(&mut self, now: Instant) -> Option<u32> {
        let first = *self.first.get_or_insert(now);
        let span = now.saturating_duration_since(first);
        if span < LINK_SPAN {
            self.reports = self.reports.saturating_add(1);
            return None;
        }
        Some((f64::from(self.reports) / span.as_secs_f64()).round() as u32)
    }
}

#[derive(Debug, Default)]
struct Line {
    sequence: u8,
    samples: bool,
}

impl Line {
    fn number(&mut self) -> u8 {
        let number = self.sequence;
        self.sequence = (number + 1) & 0x0F;
        number
    }
}

#[derive(Debug, Default)]
pub struct Radio {
    line: Mutex<Line>,
    for_speaker_only: bool,
    levels: AtomicU64,
    ready: AtomicBool,
    closed: AtomicBool,
    speaks: AtomicBool,
    hushed: AtomicBool,
    sent_at: AtomicU64,
    spoke_at: AtomicU64,
    writer: OnceLock<Thread>,
}

impl Radio {
    pub fn for_speaker_only() -> Radio {
        Radio { for_speaker_only: true, ..Radio::default() }
    }

    pub fn wakes(&self, writer: Thread) {
        let _ = self.writer.set(writer);
    }

    fn wake(&self) {
        if let Some(writer) = self.writer.get() {
            writer.unpark();
        }
    }

    pub fn ready(&self) {
        self.ready.store(true, Ordering::Release);
    }

    pub fn open(&self) -> bool {
        self.ready.load(Ordering::Acquire) && !self.closed.load(Ordering::Acquire)
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.wake();
    }

    pub fn streaming(&self) -> bool {
        self.open() && live(self.sent_at.load(Ordering::Acquire), now_ms())
    }

    pub fn carries_motors(&self) -> bool {
        self.open() && !self.for_speaker_only
    }

    pub fn carries_speaker(&self) -> bool {
        self.open() && !self.hushed.load(Ordering::Acquire)
    }

    fn speaks(&self) -> bool {
        self.speaks.load(Ordering::Acquire) && !self.hushed.load(Ordering::Acquire)
    }

    pub fn speaking(&self) -> bool {
        self.carries_speaker() && live(self.spoke_at.load(Ordering::Acquire), now_ms())
    }

    pub fn hush(&self) {
        self.hushed.store(true, Ordering::Release);
    }

    pub fn levels(&self) -> Levels {
        Levels::of(self.levels.load(Ordering::Acquire))
    }

    pub fn play(&self, levels: Levels) {
        let levels = levels.packed();
        if self.levels.swap(levels, Ordering::AcqRel) != levels {
            self.wake();
        }
    }

    pub fn state(&self, out: &Out, send: impl FnOnce(u8) -> bool) -> Option<bool> {
        let mut line = match self.line.try_lock() {
            Ok(line) => line,
            Err(TryLockError::Poisoned(line)) => line.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let samples = out.haptics == Haptics::Audio;
        line.samples &= samples;
        if out.speaker == Some(Speaker::GivenBack) {
            self.speaks.store(false, Ordering::Release);
        }
        let went = send(line.number());
        if went {
            let mut news = samples && !line.samples;
            line.samples = samples;
            if let Some(Speaker::Taken { .. }) = out.speaker {
                news |= !self.speaks.swap(true, Ordering::AcqRel);
            }
            if news {
                self.wake();
            }
        }
        Some(went)
    }

    pub fn run(&self, length: usize, mut send: impl FnMut(&[u8]) -> bool) {
        let mut writer = Writer::new(length, &TITLE, &SOUND);
        while !self.closed.load(Ordering::Acquire) {
            match writer.step(self, &mut send) {
                Some(due) => {
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                }
                None if TITLE.placed() || self.speaks() => std::thread::park_timeout(LISTEN),
                None => std::thread::park(),
            }
        }
        if writer.sent > 0 || writer.failed > 0 {
            tracing::info!(
                sent = writer.sent,
                with_the_speaker = writer.spoken,
                failed = writer.failed,
                slowest_ms = writer.slowest.as_millis() as u64,
                "DualSense over Bluetooth: the samples stop"
            );
        }
    }
}

fn following(due: Instant, sent: Instant) -> Instant {
    (due + PERIOD).max(sent + PERIOD / 2)
}

#[derive(Debug, Default)]
struct Count {
    block: u8,
    went: Option<Instant>,
}

impl Count {
    fn take(&mut self, now: Instant) -> u8 {
        if self.went.is_none_or(|went| now.saturating_duration_since(went) >= RUN_DRY) {
            self.block = 0;
        }
        let block = self.block;
        self.block = block.wrapping_add(SAMPLE_BLOCKS as u8);
        block
    }
}

struct Writer<'a> {
    length: usize,
    voice: Voice<'a>,
    packets: Packets<'a>,
    count: Count,
    due: Option<Instant>,
    silent: u8,
    refused: u8,
    sent: u64,
    felt: u64,
    spoken: u64,
    failed: u64,
    slowest: Duration,
}

impl<'a> Writer<'a> {
    fn new(length: usize, title: &'a Ring, sound: &'a Ring) -> Writer<'a> {
        Writer {
            length,
            voice: Voice::at(RATE, title),
            packets: Packets::new(sound),
            count: Count::default(),
            due: None,
            silent: 0,
            refused: 0,
            sent: 0,
            felt: 0,
            spoken: 0,
            failed: 0,
            slowest: Duration::ZERO,
        }
    }

    fn rest(&mut self) -> Option<Instant> {
        self.voice.rest();
        self.silent = 0;
        self.due = None;
        None
    }

    fn step(&mut self, radio: &Radio, send: &mut impl FnMut(&[u8]) -> bool) -> Option<Instant> {
        let sound = self.packets.next(radio.speaks()).unwrap_or_else(|why| {
            tracing::warn!("DualSense speaker: silent over Bluetooth, the PC plays everything: {why}");
            radio.hush();
            None
        });
        match self.voice.begin(radio.levels(), SAMPLE_FRAMES) {
            Sound::Playing => self.silent = SILENT_REPORTS,
            _ if self.silent > 0 => self.silent -= 1,
            _ if sound.is_some() => {}
            Sound::Coming => {
                self.due = None;
                return Some(Instant::now() + COMING);
            }
            Sound::Nothing => return self.rest(),
        }
        let mut line = radio.line.lock().unwrap_or_else(PoisonError::into_inner);
        let (felt, sound) = (line.samples, sound.filter(|_| radio.speaks()));
        if !radio.open() || !felt && sound.is_none() {
            return self.rest();
        }
        let started = Instant::now();
        let mut frames = [[0i8; 2]; SAMPLE_FRAMES];
        if felt {
            self.voice.samples(&mut frames);
        }
        let (number, block) = (line.number(), self.count.take(started));
        let report = match &sound {
            Some(sound) => speaking_report(number, block, self.length, &frames, sound),
            None => samples_report(number, block, self.length, &frames),
        };
        let went = send(&report);
        drop(line);
        let now = Instant::now();
        self.slowest = self.slowest.max(now - started);
        if went {
            self.count.went = Some(started);
            radio.sent_at.store(now_ms(), Ordering::Release);
            if sound.is_some() {
                radio.spoke_at.store(now_ms(), Ordering::Release);
            }
            self.went(felt, sound.is_some());
        } else {
            self.failed += 1;
            self.refused += 1;
            if self.refused == REFUSALS {
                self.refused = 0;
                refused(radio, sound.is_some());
            }
        }
        self.due = Some(following(self.due.unwrap_or(started), now));
        self.due
    }

    fn went(&mut self, felt: bool, spoken: bool) {
        if felt && self.felt == 0 {
            tracing::info!(
                "DualSense vibration: the title's motors play on the pad's actuators over Bluetooth (its report 0x32); the \
                 pad's emulation takes them back if the link cannot carry it (COROQ_DS_PS5_FEEL)"
            );
        }
        if spoken && self.spoken == 0 {
            tracing::info!(
                "DualSense speaker: the title's sounds for it go to the pad over Bluetooth (its report 0x39); the PC takes \
                 them back if the link cannot carry it (COROQ_DS_SPEAKER_BT)"
            );
        }
        self.sent += 1;
        self.felt += u64::from(felt);
        self.spoken += u64::from(spoken);
        self.refused = 0;
    }
}

fn refused(radio: &Radio, spoken: bool) {
    if spoken {
        tracing::info!("DualSense speaker: the PC plays everything: the sounds do not go out over Bluetooth");
        radio.hush();
    } else {
        tracing::info!("DualSense vibration: the pad's emulation plays the motors: its samples do not go out over Bluetooth");
        radio.close();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc;

    use super::super::super::dualsense::crc32;
    use super::super::ring::BLOCK;
    use super::*;

    const LONGEST: usize = 547;
    static SILENCE: Ring = Ring::new();
    const FULL: Levels = Levels {
        heavy: 0xFFFF,
        light: 0xFFFF,
        title: 0,
    };
    const MIX: Levels = Levels {
        heavy: 0,
        light: 0,
        title: 100,
    };

    fn told(haptics: Haptics) -> Out {
        Out { haptics, ..Out::default() }
    }

    fn told_to_speak(haptics: Haptics) -> Out {
        Out { speaker: Some(Speaker::Taken { volume: 0x64 }), ..told(haptics) }
    }

    fn mixed(sound: &Ring, blocks: usize) {
        (0..blocks).for_each(|_| sound.push(&[0.2; BLOCK], &[0.2; BLOCK]));
    }

    fn open() -> Radio {
        let radio = Radio::default();
        radio.ready();
        assert_eq!(radio.state(&told(Haptics::Audio), |_| true), Some(true));
        radio
    }

    fn steps(writer: &mut Writer, radio: &Radio, most: usize) -> Vec<Vec<u8>> {
        let mut sent = Vec::new();
        for _ in 0..most {
            let due = writer.step(radio, &mut |report: &[u8]| {
                sent.push(report.to_vec());
                true
            });
            if due.is_none() {
                break;
            }
        }
        sent
    }

    fn silent(report: &[u8]) -> bool {
        report[10..138].iter().all(|&sample| sample == 0)
    }

    #[test]
    fn only_a_writable_dualsense_on_bluetooth_takes_samples_in_its_reports() {
        for kind in [Sony::DualSense, Sony::DualShock4] {
            for bluetooth in [false, true] {
                for output in [0, 48, 78, SAMPLES_REPORT, LONGEST] {
                    for switch in [Switch::Off, Switch::Emulation, Switch::Audio] {
                        for feel in [Feel::Off, Feel::Auto, Feel::On] {
                            assert_eq!(
                                carries(kind, bluetooth, output, switch, feel),
                                kind == Sony::DualSense
                                    && bluetooth
                                    && output >= 142
                                    && switch == Switch::Audio
                                    && feel != Feel::Off,
                                "{kind:?} bluetooth={bluetooth} output={output} {switch:?} {feel:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_link_is_judged_on_two_seconds_of_input() {
        let start = Instant::now();
        let judged = |per_s: u32| {
            let mut check = LinkCheck::default();
            (0..)
                .map(|n| start + Duration::from_secs(1) * n / per_s)
                .find_map(|at| check.report(at).map(|rate| (rate, at - start)))
                .unwrap()
        };
        for per_s in [33, 99, 100, 250, 1000] {
            let (rate, after) = judged(per_s);
            assert_eq!(rate, per_s);
            assert!(after >= LINK_SPAN && after < LINK_SPAN + Duration::from_millis(40));
        }
        let mut check = LinkCheck::default();
        assert_eq!(check.report(start), None);
        assert_eq!(check.report(start + Duration::from_secs(10)), Some(0));
    }

    #[test]
    fn a_report_lasts_as_long_as_its_samples_and_a_late_one_is_not_caught_up() {
        assert_eq!(PERIOD, Duration::from_nanos(21_333_333));
        let due = Instant::now();
        assert_eq!(following(due, due), due + PERIOD);
        assert_eq!(following(due, due + PERIOD / 2), due + PERIOD);
        let late = due + 5 * PERIOD;
        let next = following(due, late);
        assert_eq!(next, late + PERIOD / 2);
        assert_eq!(following(next, next), next + PERIOD);
    }

    #[test]
    fn state_and_samples_share_one_sequence() {
        let radio = open();
        radio.play(FULL);
        let mut writer = Writer::new(LONGEST, &SILENCE, &SILENCE);
        let mut numbers = Vec::new();
        let mut blocks = Vec::new();
        for turn in 0..40 {
            for report in steps(&mut writer, &radio, 1) {
                assert_eq!((report[0], report.len()), (0x32, LONGEST));
                assert_eq!(
                    report[138..142],
                    crc32(&[&[0xA2], &report[..138]]).to_le_bytes()
                );
                numbers.push(report[1] >> 4);
                blocks.push(report[7]);
            }
            if turn % 3 == 0 {
                radio.state(&told(Haptics::Audio), |number| {
                    numbers.push(number);
                    true
                });
            }
        }
        assert_eq!(numbers.len(), 40 + 14);
        assert!(
            numbers
                .iter()
                .zip(1u8..)
                .all(|(&number, n)| number == n & 0x0F)
        );
        assert!(blocks[0] == 0 && blocks.windows(2).all(|two| [0, two[0] + 2].contains(&two[1])));
    }

    #[test]
    fn the_count_goes_on_while_the_pad_has_samples_and_starts_again_once_it_ran_dry() {
        let start = Instant::now();
        let mut count = Count::default();
        let mut report = |periods: u32, went: bool| {
            let now = start + PERIOD * periods;
            let block = count.take(now);
            if went {
                count.went = Some(now);
            }
            block
        };
        assert_eq!([0, 1, 3, 4].map(|at| report(at, true)), [0, 2, 4, 6]);
        assert_eq!([5, 6].map(|at| report(at, false)), [8, 10]);
        assert_eq!(report(7, true), 0, "two were refused, the pad has nothing left");
        assert_eq!([8, 11].map(|at| report(at, true)), [2, 0]);
    }

    #[test]
    fn samples_wait_until_the_pad_was_told_and_stop_before_it_is_told_otherwise() {
        let radio = Radio::default();
        let mut writer = Writer::new(LONGEST, &SILENCE, &SILENCE);
        radio.play(FULL);
        assert!(
            steps(&mut writer, &radio, 1).is_empty(),
            "the link is not judged yet"
        );
        radio.ready();
        assert!(
            steps(&mut writer, &radio, 1).is_empty(),
            "the pad emulates the motors"
        );
        assert_eq!(radio.state(&told(Haptics::Audio), |_| false), Some(false));
        assert!(
            steps(&mut writer, &radio, 1).is_empty(),
            "that report was lost"
        );
        assert_eq!(radio.state(&told(Haptics::Audio), |_| true), Some(true));
        assert_eq!(steps(&mut writer, &radio, 3).len(), 3);
        for emulation in [Haptics::Improved, Haptics::Classic] {
            assert_eq!(radio.state(&told(emulation), |_| false), Some(false));
            assert!(
                steps(&mut writer, &radio, 1).is_empty(),
                "even when it was lost"
            );
            assert_eq!(radio.state(&told(Haptics::Audio), |_| true), Some(true));
            assert_eq!(steps(&mut writer, &radio, 1).len(), 1);
        }
        radio.close();
        assert!(!radio.open());
        assert!(steps(&mut writer, &radio, 1).is_empty());
    }

    #[test]
    fn the_pad_gets_a_little_silence_and_then_nothing() {
        let radio = open();
        let mut writer = Writer::new(0, &SILENCE, &SILENCE);
        assert!(steps(&mut writer, &radio, 9).is_empty(), "nothing to play");
        assert!(PERIOD * u32::from(SILENT_REPORTS) > Duration::from_millis(250), "a short sound would not be heard");
        for _ in 0..2 {
            radio.play(FULL);
            let playing = steps(&mut writer, &radio, 5);
            assert!(playing.len() == 5 && playing.iter().all(|report| !silent(report)));
            assert_eq!(playing[0][7], 0, "a new count after a pause");
            radio.play(Levels::default());
            let ending = steps(&mut writer, &radio, 50);
            assert_eq!(ending.len(), 1 + usize::from(SILENT_REPORTS));
            assert!(!silent(&ending[0]) && ending[1..].iter().all(|report| silent(report)));
            assert!(
                ending[0][58..138].iter().all(|&sample| sample == 0),
                "8 ms to fall silent"
            );
            writer.count.went = writer.count.went.map(|went| went - RUN_DRY);
        }
    }

    #[test]
    fn the_titles_mix_plays_once_enough_of_it_came_and_the_pad_rests_after_it() {
        let title = Ring::new();
        let radio = open();
        radio.play(MIX);
        let mut writer = Writer::new(0, &title, &SILENCE);
        assert!(steps(&mut writer, &radio, 3).is_empty(), "nothing to play");
        let push = |blocks| (0..blocks).for_each(|_| title.push(&[0.2; BLOCK], &[-0.2; BLOCK]));
        for _ in 0..2 {
            for _ in 0..5 {
                push(1);
                let due = writer.step(&radio, &mut |_| unreachable!()).unwrap();
                assert!(due <= Instant::now() + COMING, "looks again soon");
            }
            let mut sent = Vec::new();
            for blocks in [1, 4, 4] {
                push(blocks);
                sent.extend(steps(&mut writer, &radio, 1));
            }
            sent.extend(steps(&mut writer, &radio, 50));
            let loud = sent.iter().take_while(|report| !silent(report)).count();
            assert_eq!((loud, sent.len()), (4, 4 + usize::from(SILENT_REPORTS)));
            for report in &sent[1..3] {
                assert!(report[10..138].chunks(2).all(|frame| frame == [64, 0xC0]));
            }
        }
    }

    #[test]
    fn a_sound_that_comes_during_the_last_silence_keeps_its_own_time() {
        let title = Ring::new();
        let push = |blocks| (0..blocks).for_each(|_| title.push(&[0.5; BLOCK], &[0.5; BLOCK]));
        let radio = open();
        radio.play(MIX);
        let mut writer = Writer::new(0, &title, &SILENCE);
        push(6);
        assert_eq!(steps(&mut writer, &radio, 2).len(), 2);
        push(1);
        let silence = usize::from(SILENT_REPORTS);
        assert_eq!(steps(&mut writer, &radio, silence + 1).len(), silence, "it is not enough yet");
        push(5);
        let due = writer.step(&radio, &mut |report| !silent(report)).unwrap();
        assert_eq!((writer.sent, writer.failed), (silence as u64 + 3, 0));
        assert!(due <= Instant::now() + PERIOD);
    }

    #[test]
    fn three_refusals_in_a_row_give_the_motors_back() {
        let radio = open();
        radio.play(FULL);
        let mut writer = Writer::new(LONGEST, &SILENCE, &SILENCE);
        for went in [false, false, true, false, false] {
            assert!(writer.step(&radio, &mut |_| went).is_some());
            assert!(radio.open());
        }
        writer.step(&radio, &mut |_| false);
        assert!(!radio.open() && !radio.streaming());
        assert_eq!((writer.sent, writer.failed), (1, 5));
        assert_eq!(steps(&mut writer, &radio, 1).len(), 0);
    }

    #[test]
    fn only_a_dualsense_that_takes_the_longest_report_speaks_over_bluetooth() {
        for (kind, bluetooth, output, speaks) in [
            (Sony::DualSense, true, LONGEST, true),
            (Sony::DualSense, true, 600, true),
            (Sony::DualSense, true, LONGEST - 1, false),
            (Sony::DualSense, false, LONGEST, false),
            (Sony::DualShock4, true, LONGEST, false),
        ] {
            assert_eq!(can_speak(kind, bluetooth, output), speaks, "{kind:?} bluetooth={bluetooth} output={output}");
        }
    }

    #[test]
    fn the_speaker_waits_until_the_pad_was_told_and_stops_before_it_is_told_otherwise() {
        let sound = Ring::new();
        let radio = Radio::for_speaker_only();
        radio.ready();
        assert!(radio.carries_speaker() && !radio.carries_motors());
        let mut writer = Writer::new(LONGEST, &SILENCE, &sound);
        mixed(&sound, 12);
        assert!(steps(&mut writer, &radio, 1).is_empty(), "the pad was not told");
        let taken = told_to_speak(Haptics::Improved);
        assert_eq!(radio.state(&taken, |_| false), Some(false));
        mixed(&sound, 12);
        assert!(steps(&mut writer, &radio, 1).is_empty(), "that report was lost");
        assert_eq!(radio.state(&taken, |_| true), Some(true));
        mixed(&sound, 16);
        let sent = steps(&mut writer, &radio, 2);
        for (report, n) in sent.iter().zip(0u8..) {
            assert_eq!((report[0], report[1], report.len()), (0x39, (2 + n) << 4, LONGEST));
            assert!([0, 2 * n].contains(&report[9]));
            assert!(report[414..542].iter().all(|&side| side == 0), "the pad's emulation plays the motors");
            assert_eq!(report[543..], crc32(&[&[0xA2], &report[..543]]).to_le_bytes());
        }
        assert_eq!(sent.len(), 2);
        assert!(sent[0][12..212] != sent[1][12..212]);
        let back = Out { speaker: Some(Speaker::GivenBack), ..told(Haptics::Improved) };
        assert_eq!(radio.state(&back, |_| false), Some(false));
        mixed(&sound, 12);
        assert!(steps(&mut writer, &radio, 1).is_empty(), "even when it was lost");
    }

    #[test]
    fn the_speaker_and_the_actuators_share_their_reports_and_each_ends_on_its_own() {
        let sound = Ring::new();
        let radio = open();
        radio.state(&told_to_speak(Haptics::Audio), |_| true);
        radio.play(FULL);
        let mut writer = Writer::new(0, &SILENCE, &sound);
        let mut turn = |blocks| {
            mixed(&sound, blocks);
            let report = steps(&mut writer, &radio, 1).pop()?;
            let shakes = if report[0] == 0x39 { &report[414..542] } else { &report[10..138] };
            Some((report[0], report.len(), shakes.iter().any(|&side| side != 0)))
        };
        assert_eq!(turn(4), Some((0x32, 142, true)), "the sound's margin is not there yet");
        assert_eq!(turn(4), Some((0x39, 547, true)));
        assert_eq!(turn(4), Some((0x39, 547, true)));
        radio.play(Levels::default());
        assert_eq!(turn(4), Some((0x39, 547, true)), "8 ms to fall silent");
        for _ in 0..60 {
            assert_eq!(turn(4), Some((0x39, 547, false)));
        }
        radio.play(FULL);
        assert_eq!(turn(4), Some((0x39, 547, true)));
        radio.state(&Out { speaker: Some(Speaker::GivenBack), ..told(Haptics::Audio) }, |_| true);
        assert_eq!(turn(4), Some((0x32, 142, true)));
    }

    #[test]
    fn a_link_that_refuses_the_speaker_still_carries_the_motors() {
        let sound = Ring::new();
        let radio = open();
        radio.state(&told_to_speak(Haptics::Audio), |_| true);
        radio.play(FULL);
        let mut writer = Writer::new(LONGEST, &SILENCE, &sound);
        mixed(&sound, 4);
        for _ in 0..3 {
            assert!(radio.carries_speaker());
            mixed(&sound, 4);
            assert!(writer.step(&radio, &mut |report| report[0] != 0x39).is_some());
        }
        assert!(!radio.carries_speaker() && radio.carries_motors());
        mixed(&sound, 4);
        let after = steps(&mut writer, &radio, 3);
        assert!(after.len() == 3 && after.iter().all(|report| report[0] == 0x32));
        assert_eq!((writer.failed, writer.felt, writer.spoken), (3, 3, 0));
    }

    #[test]
    fn a_hushed_speaker_leaves_the_link_open() {
        let sound = Ring::new();
        let radio = open();
        radio.state(&told_to_speak(Haptics::Audio), |_| true);
        assert!(!radio.speaking(), "nothing went out yet");
        let mut writer = Writer::new(LONGEST, &SILENCE, &sound);
        assert!((0..50).any(|_| {
            mixed(&sound, 4);
            writer.step(&radio, &mut |_| true);
            radio.speaking() && radio.streaming()
        }));
        radio.hush();
        assert!(!radio.speaking() && !radio.carries_speaker() && radio.carries_motors());
        mixed(&sound, 8);
        assert!(steps(&mut writer, &radio, 1).is_empty(), "the actuators have nothing to play");
    }

    #[test]
    fn samples_count_as_streaming_for_a_quarter_of_a_second() {
        assert!(live(10, 10) && live(10, 259));
        assert!(!live(10, 260) && !live(0, 1));
        let radio = open();
        assert!(!radio.streaming(), "none went out yet");
        radio.play(FULL);
        let mut writer = Writer::new(LONGEST, &SILENCE, &SILENCE);
        assert!((0..50).any(|_| {
            writer.step(&radio, &mut |_| true);
            radio.streaming()
        }));
        radio.close();
        assert!(!radio.streaming());
    }

    #[test]
    fn a_state_report_never_waits_for_samples_on_their_way() {
        let radio = open();
        radio.play(FULL);
        let mut asked = None;
        Writer::new(LONGEST, &SILENCE, &SILENCE).step(&radio, &mut |_| {
            asked = Some(radio.state(&told(Haptics::Audio), |_| unreachable!()));
            true
        });
        assert_eq!(asked, Some(None));
        assert_eq!(
            radio.state(&told(Haptics::Audio), |number| number == 2),
            Some(true)
        );
    }

    #[test]
    fn the_writer_sleeps_until_a_level_changes_and_ends_with_the_pad() {
        let radio = Arc::new(open());
        let (sent, reports) = mpsc::channel();
        let writes = radio.clone();
        let writer = std::thread::spawn(move || {
            writes.run(LONGEST, |report| sent.send(report[0]).is_ok());
        });
        radio.wakes(writer.thread().clone());
        assert!(reports.recv_timeout(Duration::from_millis(60)).is_err());
        radio.play(FULL);
        for _ in 0..3 {
            assert_eq!(reports.recv_timeout(Duration::from_secs(20)), Ok(0x32));
        }
        radio.close();
        writer.join().unwrap();
        assert!(!radio.streaming());
    }
}

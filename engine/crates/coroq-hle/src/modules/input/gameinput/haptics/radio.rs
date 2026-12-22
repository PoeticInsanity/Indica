// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, TryLockError};
use std::thread::Thread;
use std::time::{Duration, Instant};

use super::super::dualsense::{
    Haptics, SAMPLE_BLOCKS, SAMPLE_FRAMES, SAMPLES_REPORT, Sony, samples as samples_report,
};
use super::ring::{Ring, TITLE};
use super::voice::{Sound, Voice};
use super::{Feel, Levels, Switch, live, now_ms};

const RATE: u32 = 3_000;

const PERIOD: Duration = Duration::from_nanos(SAMPLE_FRAMES as u64 * 1_000_000_000 / RATE as u64);

const SILENT_REPORTS: u8 = 4;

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
    levels: AtomicU64,
    ready: AtomicBool,
    closed: AtomicBool,
    sent_at: AtomicU64,
    writer: OnceLock<Thread>,
}

impl Radio {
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

    pub fn levels(&self) -> Levels {
        Levels::of(self.levels.load(Ordering::Acquire))
    }

    pub fn play(&self, levels: Levels) {
        let levels = levels.packed();
        if self.levels.swap(levels, Ordering::AcqRel) != levels {
            self.wake();
        }
    }

    pub fn state(&self, haptics: Haptics, send: impl FnOnce(u8) -> bool) -> Option<bool> {
        let mut line = match self.line.try_lock() {
            Ok(line) => line,
            Err(TryLockError::Poisoned(line)) => line.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let samples = haptics == Haptics::Audio;
        line.samples &= samples;
        let went = send(line.number());
        if samples && went && !line.samples {
            line.samples = true;
            self.wake();
        }
        Some(went)
    }

    pub fn run(&self, length: usize, mut send: impl FnMut(&[u8]) -> bool) {
        let mut writer = Writer::new(length, &TITLE);
        while !self.closed.load(Ordering::Acquire) {
            match writer.step(self, &mut send) {
                Some(due) => {
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                }
                None if TITLE.placed() => std::thread::park_timeout(LISTEN),
                None => std::thread::park(),
            }
        }
        if writer.sent > 0 || writer.failed > 0 {
            tracing::info!(
                sent = writer.sent,
                failed = writer.failed,
                slowest_ms = writer.slowest.as_millis() as u64,
                "DualSense vibration over Bluetooth: the samples stop"
            );
        }
    }
}

fn following(due: Instant, sent: Instant) -> Instant {
    (due + PERIOD).max(sent + PERIOD / 2)
}

struct Writer<'a> {
    length: usize,
    voice: Voice<'a>,
    block: u8,
    due: Option<Instant>,
    silent: u8,
    refused: u8,
    sent: u64,
    failed: u64,
    slowest: Duration,
}

impl<'a> Writer<'a> {
    fn new(length: usize, title: &'a Ring) -> Writer<'a> {
        Writer {
            length,
            voice: Voice::at(RATE, title),
            block: 0,
            due: None,
            silent: 0,
            refused: 0,
            sent: 0,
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
        match self.voice.begin(radio.levels(), SAMPLE_FRAMES) {
            Sound::Playing => self.silent = SILENT_REPORTS,
            _ if self.silent > 0 => self.silent -= 1,
            Sound::Coming => {
                self.due = None;
                return Some(Instant::now() + COMING);
            }
            Sound::Nothing => return self.rest(),
        }
        let mut line = radio.line.lock().unwrap_or_else(PoisonError::into_inner);
        if !line.samples || !radio.open() {
            return self.rest();
        }
        let started = Instant::now();
        let mut frames = [[0i8; 2]; SAMPLE_FRAMES];
        self.voice.samples(&mut frames);
        let report = samples_report(line.number(), self.block, self.length, &frames);
        self.block = self.block.wrapping_add(SAMPLE_BLOCKS as u8);
        let went = send(&report);
        drop(line);
        let now = Instant::now();
        self.slowest = self.slowest.max(now - started);
        if went {
            radio.sent_at.store(now_ms(), Ordering::Release);
            if self.sent == 0 {
                tracing::info!(
                    "DualSense vibration: the title's motors play on the pad's actuators over Bluetooth (its report \
                     0x32); the pad's emulation takes them back if the link cannot carry it (COROQ_DS_PS5_FEEL)"
                );
            }
            self.sent += 1;
            self.refused = 0;
        } else {
            self.failed += 1;
            self.refused += 1;
            if self.refused == REFUSALS {
                tracing::info!(
                    "DualSense vibration: the pad's emulation plays the motors: its samples do not go out over Bluetooth"
                );
                radio.close();
            }
        }
        self.due = Some(following(self.due.unwrap_or(started), now));
        self.due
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

    fn open() -> Radio {
        let radio = Radio::default();
        radio.ready();
        assert_eq!(radio.state(Haptics::Audio, |_| true), Some(true));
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
        let mut writer = Writer::new(LONGEST, &SILENCE);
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
                radio.state(Haptics::Audio, |number| {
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
        assert!(blocks.iter().zip(0u8..).all(|(&block, n)| block == 2 * n));
    }

    #[test]
    fn samples_wait_until_the_pad_was_told_and_stop_before_it_is_told_otherwise() {
        let radio = Radio::default();
        let mut writer = Writer::new(LONGEST, &SILENCE);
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
        assert_eq!(radio.state(Haptics::Audio, |_| false), Some(false));
        assert!(
            steps(&mut writer, &radio, 1).is_empty(),
            "that report was lost"
        );
        assert_eq!(radio.state(Haptics::Audio, |_| true), Some(true));
        assert_eq!(steps(&mut writer, &radio, 3).len(), 3);
        for emulation in [Haptics::Improved, Haptics::Classic] {
            assert_eq!(radio.state(emulation, |_| false), Some(false));
            assert!(
                steps(&mut writer, &radio, 1).is_empty(),
                "even when it was lost"
            );
            assert_eq!(radio.state(Haptics::Audio, |_| true), Some(true));
            assert_eq!(steps(&mut writer, &radio, 1).len(), 1);
        }
        radio.close();
        assert!(!radio.open());
        assert!(steps(&mut writer, &radio, 1).is_empty());
    }

    #[test]
    fn the_pad_gets_a_little_silence_and_then_nothing() {
        let radio = open();
        let mut writer = Writer::new(0, &SILENCE);
        assert!(steps(&mut writer, &radio, 9).is_empty(), "nothing to play");
        for _ in 0..2 {
            radio.play(FULL);
            let playing = steps(&mut writer, &radio, 5);
            assert!(playing.len() == 5 && playing.iter().all(|report| !silent(report)));
            radio.play(Levels::default());
            let ending = steps(&mut writer, &radio, 50);
            assert_eq!(ending.len(), 1 + usize::from(SILENT_REPORTS));
            assert!(!silent(&ending[0]) && ending[1..].iter().all(|report| silent(report)));
            assert!(
                ending[0][58..138].iter().all(|&sample| sample == 0),
                "8 ms to fall silent"
            );
        }
    }

    #[test]
    fn the_titles_mix_plays_once_enough_of_it_came_and_the_pad_rests_after_it() {
        let title = Ring::new();
        let radio = open();
        radio.play(MIX);
        let mut writer = Writer::new(0, &title);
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
    fn three_refusals_in_a_row_give_the_motors_back() {
        let radio = open();
        radio.play(FULL);
        let mut writer = Writer::new(LONGEST, &SILENCE);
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
    fn samples_count_as_streaming_for_a_quarter_of_a_second() {
        assert!(live(10, 10) && live(10, 259));
        assert!(!live(10, 260) && !live(0, 1));
        let radio = open();
        assert!(!radio.streaming(), "none went out yet");
        radio.play(FULL);
        let mut writer = Writer::new(LONGEST, &SILENCE);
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
        Writer::new(LONGEST, &SILENCE).step(&radio, &mut |_| {
            asked = Some(radio.state(Haptics::Audio, |_| unreachable!()));
            true
        });
        assert_eq!(asked, Some(None));
        assert_eq!(
            radio.state(Haptics::Audio, |number| number == 2),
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

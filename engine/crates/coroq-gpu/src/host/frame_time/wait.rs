// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port for IndicaFX/frame-generation detail timing
// (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Origin {
    #[default]
    Title = 0,
    Texture,
    Small,
    Object,
    Copies,
    ReadNow,
    Neural,
    Generation,
    Candy,
    Other,
    Again,
}

pub(crate) const ORIGINS: usize = 11;

impl Origin {
    pub(crate) const ALL: [Origin; ORIGINS] = [
        Origin::Title,
        Origin::Texture,
        Origin::Small,
        Origin::Object,
        Origin::Copies,
        Origin::ReadNow,
        Origin::Neural,
        Origin::Generation,
        Origin::Candy,
        Origin::Other,
        Origin::Again,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Origin::Title => "title",
            Origin::Texture => "textures",
            Origin::Small => "small",
            Origin::Object => "objects",
            Origin::Copies => "copies",
            Origin::ReadNow => "reads",
            Origin::Neural => "DLSS 5",
            Origin::Generation => "frame generation",
            Origin::Candy => "IndicaFX",
            Origin::Other => "other",
            Origin::Again => "again",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sent {
    pub counter: i64,
    pub origin: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Calibration {
    card: u64,
    counter: i64,
    card_hz: u64,
    counter_hz: i64,
}

impl Calibration {
    pub(crate) fn new(card: u64, counter: i64, card_hz: u64, counter_hz: i64) -> Option<Calibration> {
        (card_hz > 0 && counter_hz > 0).then_some(Calibration { card, counter, card_hz, counter_hz })
    }

    pub(crate) fn card_ticks(&self, counter: i64) -> u64 {
        let moved = (i128::from(counter) - i128::from(self.counter)) * i128::from(self.card_hz) / i128::from(self.counter_hz);
        (i128::from(self.card) + moved).clamp(0, i128::from(u64::MAX)) as u64
    }

    pub(crate) fn counter_at(&self, card: u64) -> i64 {
        let moved = (i128::from(card) - i128::from(self.card)) * i128::from(self.counter_hz) / i128::from(self.card_hz);
        (i128::from(self.counter) + moved).clamp(0, i128::from(i64::MAX)) as i64
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Call {
    pub start: u64,
    pub end: u64,
    pub sent: Option<u64>,
    pub origin: Origin,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wait {
    pub from_previous: bool,
    pub unsent: u64,
    pub sent: u64,
    pub unknown: u64,
    pub by: [[u64; 2]; ORIGINS],
}

impl Wait {
    pub(crate) fn columns_us(&self, card_hz: u64) -> Option<(u32, u32)> {
        if self.unknown != 0 || card_hz == 0 {
            return None;
        }
        let us = |ticks: u64| u32::try_from((u128::from(ticks) * 1_000_000 / u128::from(card_hz)).min(u128::from(u32::MAX - 1))).unwrap_or(u32::MAX - 1);
        Some((us(self.unsent), us(self.sent)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Measure {
    pub busy: u64,
    pub span: u64,
    pub end: u64,
    pub wait: Wait,
    pub neural: u64,
    pub candy: u64,
    pub generation: u64,
}

impl Measure {
    pub(crate) fn load(&self) -> u64 {
        self.busy + self.wait.sent.max(self.generation)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pace {
    pub work: i64,
    pub idle: i64,
    pub spare: i64,
}

impl Pace {
    pub(crate) fn map(self, of: impl Fn(i64) -> i64) -> Pace {
        Pace { work: of(self.work), idle: of(self.idle), spare: of(self.spare) }
    }

    pub(crate) fn led_by(self, title: Pace) -> Pace {
        Pace { work: self.work + self.idle - title.idle, ..title }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Turned {
    pub interval_us: i64,
    pub due: u64,
    pub came: u64,
    pub after_us: Option<i64>,
    pub course_us: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Early {
    pub interval_us: i64,
    pub early: i64,
    pub idle: i64,
    pub held: bool,
    pub after_us: Option<i64>,
    pub course_us: Option<i64>,
}

impl Early {
    pub(crate) fn map(self, of: impl Fn(i64) -> i64) -> Early {
        Early { early: of(self.early), idle: of(self.idle), ..self }
    }
}

impl Turned {
    pub(crate) fn early(self, calls: &[Call], idle: i64) -> Early {
        let passed = self.due.max(self.came);
        let before = calls.iter().filter(|c| c.sent.is_some_and(|sent| sent <= passed));
        let ready = before.map(|c| c.end).fold(self.came, u64::max);
        Early {
            interval_us: self.interval_us,
            early: self.due.wrapping_sub(ready).cast_signed(),
            idle,
            held: self.came < self.due,
            after_us: self.after_us,
            course_us: self.course_us,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Drawn {
    pub began: i64,
    pub ended: i64,
    pub work: i64,
    pub idle: i64,
    pub spare: i64,
    pub between: i64,
}

impl Drawn {
    pub(crate) fn of([began, ended]: [i64; 2], title: Pace, step: Pace) -> Drawn {
        let Pace { work, idle, spare } = title;
        Drawn { began, ended, work, idle, spare, between: step.work + step.idle - work - idle }
    }

    pub(crate) fn free(&self) -> i64 {
        self.ended - self.work - self.idle
    }
}

pub(crate) fn pace(calls: &[Call], free_since: u64) -> Option<Pace> {
    let mut free = free_since;
    let mut pace = Pace { work: 0, idle: 0, spare: i64::MAX };
    for call in calls {
        let sent = call.sent?;
        pace.spare = pace.spare.min(free.wrapping_sub(sent).cast_signed());
        pace.idle += sent.min(call.start).saturating_sub(free).cast_signed();
        free = free.max(call.end);
    }
    pace.work = (free - free_since).cast_signed() - pace.idle;
    (!calls.is_empty()).then_some(pace)
}

pub(crate) fn measure(calls: &mut Vec<Call>, idle_since: Option<u64>) -> Option<Measure> {
    let (mut neural, mut candy, mut generation) = (0, 0, 0);
    calls.retain(|c| {
        match c.origin {
            Origin::Neural => neural += c.end - c.start,
            Origin::Candy => candy += c.end - c.start,
            Origin::Generation => generation += c.end - c.start,
            _ => {}
        }
        c.origin != Origin::Generation
    });
    calls.sort_unstable_by_key(|c| (c.start, c.end));
    let first = calls.first()?.start;
    let (mut from, mut to) = (first, first);
    let (mut busy, mut last) = (0, 0);
    let mut edge = idle_since.map_or(first, |e| e.min(first));
    let mut wait = Wait {
        from_previous: idle_since.is_some_and(|end| end <= first),
        ..Wait::default()
    };
    for call in calls.iter() {
        last = last.max(call.end);
        if call.start > to {
            busy += to - from;
            (from, to) = (call.start, call.end);
        } else {
            to = to.max(call.end);
        }
        if call.start > edge {
            let gap = call.start - edge;
            match call.sent {
                Some(at) => {
                    let unsent = at.saturating_sub(edge).min(gap);
                    wait.unsent += unsent;
                    wait.sent += gap - unsent;
                    wait.by[call.origin as usize][0] += unsent;
                    wait.by[call.origin as usize][1] += gap - unsent;
                }
                None => wait.unknown += gap,
            }
        }
        edge = edge.max(call.end);
    }
    busy += to - from;
    Some(Measure { busy, span: last - first, end: last, wait, neural, candy, generation })
}

pub(crate) const PERIOD: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
pub(crate) struct Totals {
    since: Option<Instant>,
    frames: u32,
    unsent: f64,
    sent: f64,
    unknown: f64,
    busy: f64,
    by: [[f64; 2]; ORIGINS],
}

impl Totals {
    pub(crate) fn add(&mut self, busy: u64, w: &Wait, ms: f64) {
        self.frames += 1;
        self.unsent += w.unsent as f64 * ms;
        self.sent += w.sent as f64 * ms;
        self.unknown += w.unknown as f64 * ms;
        self.busy += busy as f64 * ms;
        for (total, by) in self.by.iter_mut().zip(&w.by) {
            total[0] += by[0] as f64 * ms;
            total[1] += by[1] as f64 * ms;
        }
    }

    pub(crate) fn line(&mut self, now: Instant) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) < PERIOD {
            return None;
        }
        let done = std::mem::take(self);
        self.since = Some(now);
        if done.frames == 0 {
            return None;
        }
        let n = f64::from(done.frames);
        let causes = |which: usize| {
            Origin::ALL
                .iter()
                .filter(|o| done.by[**o as usize][which] / n >= 0.005)
                .map(|o| format!("{} {:.2}", o.name(), done.by[*o as usize][which] / n))
                .collect::<Vec<_>>()
                .join(", ")
        };
        Some(format!(
            "the card's wait by cause per frame over {} frames: {:.2} ms not yet sent ({}), {:.2} ms sent and not started \
             ({}), {:.2} ms of unknown cause; {:.2} ms busy",
            done.frames,
            done.unsent / n,
            causes(0),
            done.sent / n,
            causes(1),
            done.unknown / n,
            done.busy / n,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(start: u64, end: u64, sent: u64, origin: Origin) -> Call {
        Call { start, end, sent: Some(sent), origin }
    }

    #[test]
    fn every_origin_has_its_own_place() {
        for (at, origin) in Origin::ALL.into_iter().enumerate() {
            assert_eq!(origin as usize, at, "{}", origin.name());
        }
    }

    #[test]
    fn a_time_of_the_card_goes_to_the_counter_and_back() {
        let clock = Calibration::new(5_000_000, 90_000_000, 25_000_000, 10_000_000).unwrap();
        for (card, counter) in [(5_000_000, 90_000_000), (5_025_000, 90_010_000), (4_975_000, 89_990_000)] {
            assert_eq!(clock.counter_at(card), counter);
            assert_eq!(clock.card_ticks(counter), card);
        }
        assert_eq!(Calibration::new(100, 10, 1, 1).unwrap().counter_at(0), 0);
    }

    #[test]
    fn candy_is_timed_within_the_frame_even_when_it_overlaps_other_work() {
        let mut calls = vec![
            call(220, 240, 150, Origin::Candy),
            call(100, 200, 90, Origin::Title),
            call(200, 230, 150, Origin::Neural),
            call(240, 260, 160, Origin::Generation),
        ];
        let m = measure(&mut calls, None).unwrap();
        assert_eq!((m.busy, m.load(), m.neural, m.candy, m.generation), (140, 160, 30, 20, 20));
    }

    #[test]
    fn dlss_5_is_in_the_frame_and_frame_generation_beside_it() {
        let mut calls = vec![
            call(230, 250, 160, Origin::Generation),
            call(100, 200, 90, Origin::Title),
            call(200, 230, 150, Origin::Neural),
        ];
        let first = measure(&mut calls, None).unwrap();
        assert_eq!((first.busy, first.span, first.end), (130, 130, 230));
        assert_eq!((first.neural, first.generation, first.load()), (30, 20, 150));

        let behind = measure(&mut vec![call(250, 300, 210, Origin::Title)], Some(first.end)).unwrap();
        assert_eq!((behind.wait.unsent, behind.wait.sent), (0, 20), "sent while the generation ran");
        assert_eq!((behind.busy, behind.load()), (50, 70));

        let later = measure(&mut vec![call(400, 450, 390, Origin::Title)], Some(first.end)).unwrap();
        assert_eq!((later.wait.unsent, later.wait.sent, later.load()), (160, 10, 60));
        assert_eq!(measure(&mut vec![call(0, 9, 0, Origin::Generation)], None), None);
    }

    #[test]
    fn the_list_that_came_last_before_the_card_was_free_tells_what_is_spare() {
        let mut calls = vec![
            call(100, 200, 40, Origin::Title),
            call(200, 230, 150, Origin::Small),
            call(230, 260, 160, Origin::Title),
        ];
        assert_eq!(pace(&calls, 100), Some(Pace { work: 160, idle: 0, spare: 50 }));
        assert_eq!(pace(&calls, 70), Some(Pace { work: 190, idle: 0, spare: 30 }), "sent in time: the card took it late by itself");
        calls.push(call(300, 320, 290, Origin::Generation));
        assert_eq!(pace(&calls, 100), Some(Pace { work: 190, idle: 30, spare: -30 }), "ten of the forty after it was sent");
        calls[1].sent = None;
        assert_eq!(pace(&calls, 100), None);
        assert_eq!(pace(&[], 100), None);
        assert_eq!(Pace { work: 3, idle: 0, spare: -2 }.map(|t| t * 10), Pace { work: 30, idle: 0, spare: -20 });
    }

    #[test]
    fn an_image_is_early_by_the_time_between_its_last_list_before_its_turn_and_the_turn() {
        let early = |due, came, calls: &[Call]| {
            let turned = Turned { interval_us: 33_333, due, came, after_us: Some(9_000), course_us: Some(45_000) };
            let early = turned.early(calls, 7);
            assert_eq!((early.interval_us, early.idle), (33_333, 7));
            assert_eq!((early.after_us, early.course_us), (Some(9_000), Some(45_000)));
            (early.early, early.held)
        };
        let title = |sent, end| call(end - 10, end, sent, Origin::Title);
        let calls = [title(100, 300), title(180, 420), title(600, 700)];
        assert_eq!(early(500, 200, &calls), (80, true), "the list sent after the turn does not count");
        assert_eq!(early(400, 200, &calls), (-20, true), "it came in time, the card had not done with it");
        assert_eq!(early(500, 480, &calls), (20, true), "the processor came after the card");
        assert_eq!(early(500, 530, &calls), (-30, false));
        assert_eq!(early(500, 200, &[Call { sent: None, ..title(100, 450) }]), (300, true), "no time of sending");
        assert_eq!(early(500, 200, &[]), (300, true));
    }

    #[test]
    fn a_call_without_a_send_time_leaves_an_unknown_gap() {
        let mut calls = vec![
            call(10, 20, 0, Origin::Title),
            Call { start: 30, end: 40, sent: None, origin: Origin::Small },
        ];
        let measured = measure(&mut calls, None).unwrap();
        assert_eq!((measured.busy, measured.wait.unknown), (20, 10));
        assert_eq!(measured.wait.columns_us(1_000_000), None);
    }
}

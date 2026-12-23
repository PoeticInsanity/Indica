// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use super::stand::{Looks, away_counts};
use super::{Doing, read_clock_ms};

const FEED_AFTER_MS: u64 = 2_000;
const TRIM_AFTER_MS: u64 = 5_000;
const STANDS_AFTER_MS: u64 = 20_000;
const FEED_CAP_MS: u64 = 120_000;
const FEED_LEASE_MS: u64 = 1_000;
const SAMPLE_EVERY_MS: u64 = 500;
const SAMPLE_FRESH_MS: u64 = 2_000;
const QUERY_STUCK_MS: u64 = 2_000;

pub(super) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_by(std::env::var("COROQ_STALL_LEASE").ok().as_deref());
        tracing::info!(
            "stall watch: {} (COROQ_STALL_LEASE{})",
            if on {
                "the title's watchdog is fed while the submitting thread has been held 2 s or more by the card's \
                 memory or driver, or while no frame has begun for 2 s once the first one has, for at most 120 s \
                 without a frame; a submission prepared for 5 s past the card's target trims our spare card memory \
                 on a thread of its own"
            } else {
                "a stalled submission neither feeds the title's watchdog nor asks for a trim"
            },
            if on { ": on unless 0" } else { "=0" }
        );
        on
    })
}

fn on_by(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

static FEED_UNTIL: AtomicU64 = AtomicU64::new(0);

pub(crate) fn feeds_title_watchdog() -> bool {
    leased(FEED_UNTIL.load(Relaxed), read_clock_ms()) || crate::tape::holds_the_title()
}

fn leased(until: u64, now: u64) -> bool {
    now < until
}

pub(super) fn start(told_elsewhere: bool) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !on() {
        return;
    }
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("coroq-stall-lease".into()).spawn(keep_lease);
        let _ = std::thread::Builder::new().name("coroq-card-sample".into()).spawn(sample_card);
        if !told_elsewhere {
            let _ = std::thread::Builder::new().name("coroq-stall-tell".into()).spawn(|| {
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    tell_pending();
                }
            });
        }
    });
}

pub(super) fn tell_pending() {
    if let Some((seen, steps)) = TOLD.take() {
        tell(seen, steps);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pressure {
    #[default]
    None,
    PastTarget,
    QueryStuck,
}

impl Pressure {
    fn from_word(word: u64) -> Pressure {
        [Pressure::None, Pressure::PastTarget, Pressure::QueryStuck].get(word as usize).copied().unwrap_or_default()
    }
}

struct Sample {
    started: AtomicU64,
    done: AtomicU64,
    past: AtomicU64,
}

impl Sample {
    const fn new() -> Sample {
        Sample { started: AtomicU64::new(0), done: AtomicU64::new(0), past: AtomicU64::new(0) }
    }

    fn begin(&self, now: u64) {
        self.started.store(now, Relaxed);
    }

    fn end(&self, past: Option<bool>, now: u64) {
        self.past.store(past.map_or(0, |p| 1 + u64::from(p)), Relaxed);
        self.done.store(now, Release);
    }

    fn pressure(&self, now: u64) -> Pressure {
        let done = self.done.load(Acquire);
        let started = self.started.load(Relaxed);
        if started > done && now.saturating_sub(started) >= QUERY_STUCK_MS {
            return Pressure::QueryStuck;
        }
        if done != 0 && self.past.load(Relaxed) == 2 && now.saturating_sub(done) <= SAMPLE_FRESH_MS {
            Pressure::PastTarget
        } else {
            Pressure::None
        }
    }
}

static SAMPLE: Sample = Sample::new();

fn sample_card() {
    loop {
        SAMPLE.begin(read_clock_ms());
        let past = crate::memory::card_budget::trim::past_target_now();
        SAMPLE.end(past, read_clock_ms());
        std::thread::sleep(std::time::Duration::from_millis(SAMPLE_EVERY_MS));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Seen {
    now_ms: u64,
    frame_moved: bool,
    past_first_frame: bool,
    frameless_ms: u64,
    phase: u64,
    phase_ms: u64,
    pressure: Pressure,
    card_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Steps {
    feed_until: u64,
    trim: bool,
    began: bool,
    stands: bool,
    capped: bool,
    ended: bool,
}

#[derive(Default)]
struct SubmissionStall {
    told: bool,
    trimmed: bool,
    capped: bool,
}

impl SubmissionStall {
    fn see(&mut self, seen: Seen) -> Steps {
        let mut steps = Steps::default();
        if seen.frame_moved {
            steps.ended = self.told;
            *self = Self::default();
            return steps;
        }
        let submitting = matches!(seen.phase, 1 | 2) && seen.phase_ms >= FEED_AFTER_MS;
        let stands = seen.past_first_frame && seen.frameless_ms >= FEED_AFTER_MS;
        if !submitting && !stands {
            return steps;
        }
        if submitting
            && seen.phase == 1
            && seen.phase_ms >= TRIM_AFTER_MS
            && seen.pressure == Pressure::PastTarget
            && !self.trimmed
        {
            self.trimmed = true;
            steps.trim = true;
        }
        if seen.frameless_ms >= FEED_CAP_MS {
            steps.capped = self.told && !self.capped;
            self.capped = true;
            return steps;
        }
        let held_by_card = submitting && (seen.pressure != Pressure::None || seen.card_ms >= FEED_AFTER_MS);
        if held_by_card || stands {
            steps.began = held_by_card && !self.told;
            steps.stands = !held_by_card && !self.told && seen.frameless_ms >= STANDS_AFTER_MS;
            self.told |= steps.began || steps.stands;
            steps.feed_until = seen.now_ms + FEED_LEASE_MS.min(FEED_CAP_MS - seen.frameless_ms);
        }
        steps
    }
}

pub(super) fn noted_since(before: Doing, before_since: u64, what: Doing, now: u64) -> u64 {
    if waits_on_card(before) && waits_on_card(what) { before_since } else { now }
}

fn waits_on_card(doing: Doing) -> bool {
    matches!(doing, Doing::CardWait | Doing::CardSubmit)
}

fn card_ms(now: u64, notes: impl Iterator<Item = (Doing, u64)>) -> u64 {
    notes.filter(|&(doing, _)| waits_on_card(doing)).map(|(_, since)| now.saturating_sub(since)).max().unwrap_or(0)
}

const BEGAN: u64 = 1;
const TRIM: u64 = 2;
const CAPPED: u64 = 4;
const ENDED: u64 = 8;
const STANDS: u64 = 16;

struct Told {
    events: AtomicU64,
    seen: [AtomicU64; 5],
}

impl Told {
    const fn new() -> Told {
        Told { events: AtomicU64::new(0), seen: [const { AtomicU64::new(0) }; 5] }
    }

    fn publish(&self, seen: Seen, steps: Steps) {
        let events = [
            (steps.began, BEGAN),
            (steps.trim, TRIM),
            (steps.capped, CAPPED),
            (steps.ended, ENDED),
            (steps.stands, STANDS),
        ]
            .iter()
            .filter(|&&(on, _)| on)
            .fold(0, |all, &(_, bit)| all | bit);
        if events == 0 {
            return;
        }
        let values = [seen.phase, seen.phase_ms, seen.frameless_ms, seen.card_ms, seen.pressure as u64];
        for (word, value) in self.seen.iter().zip(values) {
            word.store(value, Relaxed);
        }
        self.events.fetch_or(events, Release);
    }

    fn take(&self) -> Option<(Seen, Steps)> {
        let events = self.events.swap(0, Acquire);
        if events == 0 {
            return None;
        }
        let [phase, phase_ms, frameless_ms, card_ms, pressure] = self.seen.each_ref().map(|w| w.load(Relaxed));
        let seen = Seen { phase, phase_ms, frameless_ms, card_ms, pressure: Pressure::from_word(pressure), ..Seen::default() };
        let steps = Steps {
            began: events & BEGAN != 0,
            stands: events & STANDS != 0,
            trim: events & TRIM != 0,
            capped: events & CAPPED != 0,
            ended: events & ENDED != 0,
            ..Steps::default()
        };
        Some((seen, steps))
    }
}

static TOLD: Told = Told::new();

struct Lease<'a> {
    stall: SubmissionStall,
    past_first_frame: bool,
    frame: u64,
    since: u64,
    until: &'a AtomicU64,
    told: &'a Told,
}

impl<'a> Lease<'a> {
    fn new(frame: u64, now: u64, until: &'a AtomicU64, told: &'a Told) -> Lease<'a> {
        Lease { stall: SubmissionStall::default(), past_first_frame: false, frame, since: now, until, told }
    }

    fn tick(&mut self, now: u64, frame: u64, submitting: (u64, u64), pressure: Pressure, card_ms: u64) -> Steps {
        let frame_moved = frame != self.frame;
        self.past_first_frame |= frame_moved;
        let (phase, phase_ms) = submitting;
        let seen = Seen {
            now_ms: now,
            frame_moved,
            past_first_frame: self.past_first_frame,
            frameless_ms: now.saturating_sub(self.since),
            phase,
            phase_ms,
            pressure,
            card_ms,
        };
        if frame_moved {
            (self.frame, self.since) = (frame, now);
        }
        let steps = self.stall.see(seen);
        self.until.store(steps.feed_until, Relaxed);
        self.told.publish(seen, steps);
        steps
    }
}

fn keep_lease() {
    let mut lease = Lease::new(crate::submission::frame::current(), read_clock_ms(), &FEED_UNTIL, &TOLD);
    let mut looks = Looks::new(read_clock_ms(), away_counts());
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let now = read_clock_ms();
        super::COARSE_CLOCK_MS.store(now, Relaxed);
        if looks.away(now).is_some() {
            lease.since = now;
        }
        lease.tick(
            now,
            crate::submission::frame::current(),
            crate::host::submitting_phase(),
            SAMPLE.pressure(now),
            card_ms(now, super::slot_notes()),
        );
    }
}

fn tell(seen: Seen, steps: Steps) {
    let fed = crate::pipeline::title_watchdog_known();
    let phase = if seen.phase == 1 { "preparing a submission" } else { "waiting for the card to run a submission" };
    let why = match seen.pressure {
        Pressure::PastTarget => "the card's memory past our target under the system's budget".to_owned(),
        Pressure::QueryStuck => "the system's video memory query stuck for 2 s or more".to_owned(),
        Pressure::None => format!("the card's driver busy for {} ms", seen.card_ms),
    };
    if steps.began && fed {
        tracing::warn!(
            "stall: the submitting thread has been {phase} for {} ms with {why}; feeding the title's watchdog for \
             up to {} s without a frame",
            seen.phase_ms,
            FEED_CAP_MS / 1000
        );
    }
    if steps.stands && fed {
        tracing::warn!(
            "stall: no frame has begun for {} s and the card is not what holds it; feeding the title's watchdog, which \
             would end the run at 30 s, for up to {} s without a frame",
            seen.frameless_ms / 1000,
            FEED_CAP_MS / 1000
        );
    }
    if steps.trim {
        use crate::memory::card_budget::trim::SpillTrim;
        let what = match crate::memory::card_budget::trim::spill_trim_now() {
            SpillTrim::Started => "trimming spare card memory now on a thread of its own",
            SpillTrim::StillRunning => "a trim asked before is still running",
            SpillTrim::NoThread => "no thread could be made to trim on",
            SpillTrim::Off => "the VRAM trim is off (COROQ_VRAM_TRIM=0)",
        };
        tracing::warn!(
            "stall: the submitting thread has been {phase} for {} ms with the card's memory past our target under \
             the system's budget; {what}",
            seen.phase_ms
        );
    }
    if steps.capped && fed {
        tracing::warn!(
            "stall: no frame for {} s; this stall no longer feeds the title's watchdog, which ends the run unless \
             frames resume",
            seen.frameless_ms / 1000
        );
    }
    if steps.ended && fed {
        tracing::info!(
            "stall: frames resumed after {} ms without one; the title's watchdog was fed through it",
            seen.frameless_ms
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stalled(now_ms: u64, frameless_ms: u64, phase: u64, phase_ms: u64, pressure: bool, card_ms: u64) -> Seen {
        let pressure = if pressure { Pressure::PastTarget } else { Pressure::None };
        Seen { now_ms, frame_moved: false, past_first_frame: false, frameless_ms, phase, phase_ms, pressure, card_ms }
    }

    fn standing(now_ms: u64, frameless_ms: u64) -> Seen {
        Seen { now_ms, past_first_frame: true, frameless_ms, ..Seen::default() }
    }

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert!(on_by(None));
        assert!(on_by(Some("1")));
        assert!(on_by(Some("")));
        assert!(!on_by(Some("0")));
        assert!(!on_by(Some(" 0 ")));
    }

    #[test]
    fn nothing_is_fed_between_submissions_or_before_two_seconds_or_without_pressure_or_the_card() {
        let mut stall = SubmissionStall::default();
        assert_eq!(stall.see(stalled(10_000, 10_000, 0, 10_000, true, 10_000)), Steps::default());
        assert_eq!(stall.see(stalled(10_000, 10_000, 3, 10_000, true, 10_000)), Steps::default());
        assert_eq!(stall.see(stalled(10_000, 10_000, 1, 1_999, true, 10_000)), Steps::default());
        assert_eq!(stall.see(stalled(10_000, 10_000, 1, 4_000, false, 1_999)), Steps::default());
        assert!(!stall.told);
    }

    #[test]
    fn a_run_past_its_first_frame_is_fed_from_two_seconds_without_a_new_one_and_told_at_twenty() {
        let mut stall = SubmissionStall::default();
        assert_eq!(stall.see(standing(10_000, 1_999)), Steps::default());
        assert_eq!(stall.see(standing(10_001, 2_000)), Steps { feed_until: 11_001, ..Steps::default() });
        assert_eq!(stall.see(standing(28_000, 19_999)), Steps { feed_until: 29_000, ..Steps::default() });
        assert_eq!(stall.see(standing(28_001, 20_000)), Steps { feed_until: 29_001, stands: true, ..Steps::default() });
        assert_eq!(stall.see(standing(50_000, 41_999)), Steps { feed_until: 51_000, ..Steps::default() });
        let back = stall.see(Seen { now_ms: 60_000, frame_moved: true, past_first_frame: true, ..Seen::default() });
        assert_eq!(back, Steps { ended: true, ..Steps::default() });
    }

    #[test]
    fn a_short_stall_is_fed_without_a_word() {
        let mut stall = SubmissionStall::default();
        assert_ne!(stall.see(standing(10_000, 9_000)).feed_until, 0);
        let back = stall.see(Seen { now_ms: 11_000, frame_moved: true, past_first_frame: true, ..Seen::default() });
        assert_eq!(back, Steps::default());
    }

    #[test]
    fn nothing_is_fed_before_the_first_frame() {
        let mut stall = SubmissionStall::default();
        for frameless_ms in [2_000, 20_000, 60_000, 119_000] {
            let waiting = Seen { past_first_frame: false, ..standing(200_000, frameless_ms) };
            assert_eq!(stall.see(waiting), Steps::default());
        }
    }

    #[test]
    fn a_real_hang_is_fed_no_longer_than_the_card_s_stalls() {
        let mut stall = SubmissionStall::default();
        assert!(stall.see(standing(100_000, 60_000)).stands);
        assert_eq!(stall.see(standing(159_900, 119_900)).feed_until, 160_000);
        assert_eq!(stall.see(standing(160_000, 120_000)), Steps { capped: true, ..Steps::default() });
        assert_eq!(stall.see(standing(300_000, 260_000)), Steps::default());
    }

    #[test]
    fn a_stall_the_card_ends_up_holding_is_told_once() {
        let mut stall = SubmissionStall::default();
        assert!(stall.see(standing(50_000, 21_000)).stands);
        let held = Seen { phase: 2, phase_ms: 3_000, card_ms: 3_000, ..standing(60_000, 31_000) };
        assert_eq!(stall.see(held), Steps { feed_until: 61_000, ..Steps::default() });
    }

    #[test]
    fn a_driver_paging_stall_is_fed_on_a_one_second_lease_and_said_once() {
        let mut stall = SubmissionStall::default();
        let first = stall.see(stalled(50_000, 3_000, 2, 2_500, false, 2_500));
        assert_eq!(first, Steps { feed_until: 51_000, began: true, ..Steps::default() });
        let later = stall.see(stalled(70_000, 23_000, 2, 22_500, false, 22_500));
        assert_eq!(later, Steps { feed_until: 71_000, ..Steps::default() });
        let pressured = stall.see(stalled(90_000, 43_000, 1, 3_000, true, 0));
        assert_eq!(pressured.feed_until, 91_000);
        assert!(!pressured.began);
    }

    #[test]
    fn a_stuck_memory_query_feeds_but_never_trims() {
        let mut stall = SubmissionStall::default();
        let stuck = Seen { pressure: Pressure::QueryStuck, ..stalled(30_000, 9_000, 1, 9_000, false, 0) };
        assert_eq!(stall.see(stuck), Steps { feed_until: 31_000, began: true, ..Steps::default() });
    }

    #[test]
    fn the_feed_stops_at_120_seconds_without_a_frame_and_says_so_once() {
        let mut stall = SubmissionStall::default();
        assert_eq!(stall.see(stalled(100_000, 30_000, 2, 30_000, true, 30_000)).feed_until, 101_000);
        assert_eq!(stall.see(stalled(189_600, 119_600, 2, 119_600, true, 119_600)).feed_until, 190_000);
        let capped = stall.see(stalled(190_000, 120_000, 2, 120_000, true, 120_000));
        assert_eq!(capped, Steps { capped: true, ..Steps::default() });
        let after = stall.see(stalled(250_000, 180_000, 2, 180_000, true, 180_000));
        assert_eq!(after, Steps::default());
        assert!(stall.capped);
    }

    #[test]
    fn the_cap_counts_from_the_last_frame_not_from_the_submission() {
        let mut stall = SubmissionStall::default();
        let late = stall.see(stalled(200_000, 125_000, 1, 3_000, true, 3_000));
        assert_eq!(late, Steps::default());
    }

    #[test]
    fn a_frame_ends_the_stall_and_a_new_one_is_fed_and_capped_afresh() {
        let mut stall = SubmissionStall::default();
        stall.see(stalled(10_000, 10_000, 2, 10_000, true, 10_000));
        stall.see(stalled(130_000, 130_000, 2, 130_000, true, 130_000));
        let moved = stall.see(Seen { now_ms: 131_000, frame_moved: true, ..Seen::default() });
        assert_eq!(moved, Steps { ended: true, ..Steps::default() });
        let again = stall.see(stalled(140_000, 9_000, 2, 9_000, false, 9_000));
        assert_eq!(again, Steps { feed_until: 141_000, began: true, ..Steps::default() });
        let unfed_move = SubmissionStall::default().see(Seen { frame_moved: true, ..Seen::default() });
        assert_eq!(unfed_move, Steps::default());
    }

    #[test]
    fn a_trim_is_asked_once_per_stall_after_five_seconds_preparing_under_pressure() {
        let mut stall = SubmissionStall::default();
        assert!(!stall.see(stalled(10_000, 10_000, 1, 4_999, true, 0)).trim);
        assert!(!stall.see(stalled(10_000, 10_000, 1, 6_000, false, 6_000)).trim);
        assert!(!stall.see(stalled(10_000, 10_000, 2, 6_000, true, 6_000)).trim);
        let trimmed = stall.see(stalled(10_000, 10_000, 1, 5_000, true, 0));
        assert!(trimmed.trim);
        assert!(!stall.see(stalled(11_000, 11_000, 1, 6_000, true, 0)).trim);
        stall.see(Seen { frame_moved: true, ..Seen::default() });
        assert!(stall.see(stalled(20_000, 6_000, 1, 6_000, true, 0)).trim);
    }

    #[test]
    fn a_trim_is_still_asked_after_the_cap() {
        let mut stall = SubmissionStall::default();
        let late = stall.see(stalled(200_000, 150_000, 1, 6_000, true, 0));
        assert!(late.trim);
        assert_eq!(late.feed_until, 0);
    }

    #[test]
    fn the_feed_lapses_by_itself_when_its_lease_is_not_renewed() {
        assert!(leased(51_000, 50_000));
        assert!(leased(51_000, 50_999));
        assert!(!leased(51_000, 51_000));
        assert!(!leased(0, 50_000));
    }

    #[test]
    fn only_a_driver_call_or_a_wait_for_the_card_counts_as_the_card_busy() {
        for doing in (0..20).map(Doing::from) {
            assert_eq!(waits_on_card(doing), matches!(doing, Doing::CardWait | Doing::CardSubmit), "{doing:?}");
        }
    }

    #[test]
    fn the_card_is_busy_for_as_long_as_its_oldest_driver_call_or_wait() {
        let notes = [(Doing::GuardsLock, 1_000), (Doing::CardSubmit, 4_000), (Doing::CardWait, 7_000), (Doing::Nothing, 0)];
        assert_eq!(card_ms(10_000, notes.into_iter()), 6_000);
        assert_eq!(card_ms(10_000, notes[2..].iter().copied()), 3_000);
        assert_eq!(card_ms(10_000, notes[..1].iter().copied()), 0);
        assert_eq!(card_ms(10_000, std::iter::empty()), 0);
    }

    #[test]
    fn a_wait_for_the_card_inside_a_driver_call_keeps_the_call_s_start() {
        assert_eq!(noted_since(Doing::CardSubmit, 4_000, Doing::CardWait, 9_000), 4_000);
        assert_eq!(noted_since(Doing::CardWait, 4_000, Doing::CardSubmit, 9_000), 4_000);
        assert_eq!(noted_since(Doing::GuardsLock, 4_000, Doing::CardWait, 9_000), 9_000);
        assert_eq!(noted_since(Doing::CardSubmit, 4_000, Doing::PipelineWait, 9_000), 9_000);
    }

    #[test]
    fn the_memory_sample_presses_only_when_fresh_and_past_the_target_or_its_query_is_stuck() {
        let sample = Sample::new();
        assert_eq!(sample.pressure(60_000), Pressure::None);
        sample.begin(10_000);
        sample.end(Some(true), 10_010);
        assert_eq!(sample.pressure(12_010), Pressure::PastTarget);
        assert_eq!(sample.pressure(12_011), Pressure::None);
        sample.begin(10_500);
        sample.end(Some(false), 10_510);
        assert_eq!(sample.pressure(11_000), Pressure::None);
        sample.begin(10_600);
        sample.end(None, 10_610);
        assert_eq!(sample.pressure(11_000), Pressure::None);
        sample.begin(20_000);
        assert_eq!(sample.pressure(21_999), Pressure::None);
        assert_eq!(sample.pressure(22_000), Pressure::QueryStuck);
        sample.end(Some(true), 22_100);
        assert_eq!(sample.pressure(22_200), Pressure::PastTarget);
    }

    #[test]
    fn what_the_lease_thread_saw_reaches_the_reporting_thread_once() {
        let told = Told::new();
        assert_eq!(told.take(), None);
        let seen = Seen { pressure: Pressure::QueryStuck, ..stalled(5_000, 4_000, 1, 3_000, false, 2_500) };
        told.publish(seen, Steps::default());
        assert_eq!(told.take(), None);
        told.publish(seen, Steps { feed_until: 6_000, began: true, trim: true, ..Steps::default() });
        let (said, steps) = told.take().expect("told");
        assert_eq!(said, Seen { now_ms: 0, ..seen });
        assert_eq!(steps, Steps { began: true, trim: true, ..Steps::default() });
        told.publish(seen, Steps { capped: true, ..Steps::default() });
        told.publish(Seen { frame_moved: true, frameless_ms: 9_000, ..Seen::default() }, Steps { ended: true, ..Steps::default() });
        let (said, steps) = told.take().expect("told");
        assert_eq!(said.frameless_ms, 9_000);
        assert_eq!(steps, Steps { capped: true, ended: true, ..Steps::default() });
        assert_eq!(told.take(), None);
    }

    #[test]
    fn each_lease_tick_stores_the_lease_and_counts_frameless_time_from_the_last_frame() {
        let (lease_word, told) = (AtomicU64::new(0), Told::new());
        let mut lease = Lease::new(7, 1_000, &lease_word, &told);
        let steps = lease.tick(4_000, 7, (2, 2_500), Pressure::None, 2_500);
        assert_eq!(steps.feed_until, 5_000);
        assert_eq!(lease_word.load(Relaxed), 5_000);
        assert!(told.take().expect("began").1.began);
        lease.tick(4_100, 7, (2, 2_600), Pressure::PastTarget, 0);
        assert_eq!(lease_word.load(Relaxed), 5_100);
        lease.tick(4_200, 7, (2, 2_700), Pressure::None, 0);
        assert_eq!(lease_word.load(Relaxed), 0);
        let moved = lease.tick(4_300, 8, (0, 0), Pressure::None, 0);
        assert!(moved.ended);
        assert_eq!(told.take().expect("ended").0.frameless_ms, 3_300);
        lease.tick(6_400, 8, (1, 2_100), Pressure::QueryStuck, 0);
        assert_eq!(lease_word.load(Relaxed), 7_400);
        assert_eq!(told.take().expect("began").0.frameless_ms, 2_100);
        lease.tick(6_500, 9, (0, 0), Pressure::None, 0);
        assert!(told.take().expect("ended").1.ended);
        lease.tick(8_500, 9, (0, 0), Pressure::None, 0);
        assert_eq!(lease_word.load(Relaxed), 9_500);
        assert_eq!(told.take(), None);
        lease.tick(26_500, 9, (0, 0), Pressure::None, 0);
        assert!(told.take().expect("stands").1.stands);
    }

    #[test]
    fn a_lease_that_has_seen_no_frame_move_leaves_a_slow_start_alone() {
        let (lease_word, told) = (AtomicU64::new(0), Told::new());
        let mut lease = Lease::new(0, 1_000, &lease_word, &told);
        lease.tick(40_000, 0, (0, 0), Pressure::None, 0);
        assert_eq!(lease_word.load(Relaxed), 0);
        lease.tick(41_000, 1, (0, 0), Pressure::None, 0);
        assert_eq!(lease_word.load(Relaxed), 0);
        lease.tick(43_000, 1, (0, 0), Pressure::None, 0);
        assert_eq!(lease_word.load(Relaxed), 44_000);
    }

    #[test]
    fn the_lease_thread_runs_with_the_report_off_and_feeds_a_stuck_submission() {
        const CHILD: &str = "COROQ_TEST_STALL_LEASE_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let name = "diag::stall::lease::tests::the_lease_thread_runs_with_the_report_off_and_feeds_a_stuck_submission";
            let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
                .args(["--exact", name, "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .env("COROQ_STALL_S", "0")
                .env_remove("COROQ_STALL_LEASE")
                .output()
                .expect("run the lease thread's child test");
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "{}\n{stdout}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let until = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !done() {
                assert!(std::time::Instant::now() < deadline, "{what}");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        assert_eq!(super::super::read_stall_seconds(), 0);
        super::super::start();
        let coarse_at_start = super::super::COARSE_CLOCK_MS.load(Relaxed);
        crate::host::submitting_for_test(2);
        let waiting = super::super::doing(Doing::CardWait, 0);
        until("a wait for the card past two seconds is fed", &feeds_title_watchdog);
        assert!(super::super::COARSE_CLOCK_MS.load(Relaxed) > coarse_at_start);
        drop(waiting);
        crate::host::submitting_for_test(0);
        until("the lease lapses between submissions", &|| !feeds_title_watchdog());
        crate::memory::card_budget::trim::card_for_test(Some([15 << 30, (15 << 30) + (256 << 20)]));
        crate::host::submitting_for_test(1);
        until("a submission prepared under memory pressure is fed", &feeds_title_watchdog);
        crate::host::submitting_for_test(0);
        crate::memory::card_budget::trim::card_for_test(None);
    }
}

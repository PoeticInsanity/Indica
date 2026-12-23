// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::cmp::Reverse;
use std::sync::OnceLock;
use std::time::Instant;

use super::{Kind, RecordZone, SubmitZone};
use crate::counters::{Counters, PerFrame};
use crate::switch::Switch;

const TARGET: &str = "coroq_gpu::host";

type Slot = u8;

const SUBMISSION: Slot = SubmitZone::NAMES.len() as Slot;

const SLOTS: usize = SubmitZone::NAMES.len() + 1;

const _: () = assert!(SLOTS <= 1 << Slot::BITS, "every slot fits a Slot");

const RECORD_SLOTS: usize = RecordZone::NAMES.len();

const RECORD_BATCH: u32 = 64;

const KINDS: usize = Kind::NAMES.len();

const LEAST_SAID_MS: f64 = 0.2;

static LINES: Switch = Switch::new("COROQ_SUBMIT_STAGES", |value| value == "1");

static NONE: Switch = Switch::new("COROQ_SUBMIT_STAGES", |value| value == "0");

static SUMS: Sums = Sums::new();

thread_local! {
    static THREAD: ThreadTimes = const { ThreadTimes::new() };
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct OpenZones {
    place: Option<Slot>,
    stage: Option<Slot>,
}

#[inline]
fn on() -> bool {
    !NONE.is_on()
}

#[inline]
fn ticks() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

#[inline]
pub(super) fn to(stage: SubmitZone) {
    if on() {
        THREAD.with(|times| times.to(&SUMS, slot(stage), ticks()));
    }
}

#[inline]
pub(super) fn enter_place(place: SubmitZone) -> Option<OpenZones> {
    enter(slot(place), None)
}

#[inline]
pub(super) fn enter_submission() -> Option<OpenZones> {
    enter(SUBMISSION, Some(slot(SubmitZone::Lock)))
}

pub(super) fn leave(set_aside: OpenZones) {
    THREAD.with(|times| times.leave(&SUMS, set_aside, ticks()));
}

#[inline]
pub(super) fn record_start() -> Option<u64> {
    if !LINES.is_on() {
        return None;
    }
    let now = ticks();
    THREAD.with(|times| times.charge(&SUMS, now));
    Some(now)
}

#[inline]
pub(super) fn record_end(zone: RecordZone, started: u64) {
    let now = ticks();
    THREAD.with(|times| times.record(&SUMS, zone as usize, started, now));
}

#[inline]
pub(super) fn inner_start() -> Option<u64> {
    let inside = on() && THREAD.with(|times| times.open.get().place.is_some());
    inside.then(ticks)
}

pub(super) fn inner_end(kind: Kind, started: u64) {
    SUMS.inner
        .add(kind as usize, ticks().saturating_sub(started));
}

#[inline]
pub fn stage_totals() -> Option<StageTotals> {
    on().then(|| SUMS.totals(Running::now()))
}

#[cfg(windows)]
fn thread_cycles() -> u64 {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Threading::GetCurrentThread;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
    }
    let mut cycles = 0u64;
    if unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) } == 0 {
        0
    } else {
        cycles
    }
}

#[cfg(not(windows))]
fn thread_cycles() -> u64 {
    0
}

pub fn log_stage_times(frames: f64) {
    static FIRST: OnceLock<Running> = OnceLock::new();
    if !LINES.is_on() {
        return;
    }
    let now = Running::now();
    let ms_a_tick = now.ms_a_tick(FIRST.get_or_init(|| now));
    if let Some(line) = SUMS.line(PerFrame(frames), ms_a_tick) {
        tracing::info!(target: TARGET, "{line}");
    }
}

#[inline]
fn enter(place: Slot, stage: Option<Slot>) -> Option<OpenZones> {
    if !on() {
        return None;
    }
    Some(THREAD.with(|times| times.enter(&SUMS, place, stage, ticks())))
}

#[inline]
fn slot(zone: SubmitZone) -> Slot {
    zone as Slot
}

#[derive(Clone, Copy, Debug)]
struct Running {
    at: Instant,
    ticks: u64,
    cycles: u64,
}

impl Running {
    fn now() -> Running {
        let cycles = thread_cycles();
        Running {
            at: Instant::now(),
            ticks: ticks(),
            cycles,
        }
    }

    fn ms_a_tick(&self, before: &Running) -> f64 {
        let ticks = self.ticks.saturating_sub(before.ticks).max(1) as f64;
        self.at.saturating_duration_since(before.at).as_secs_f64() * 1e3 / ticks
    }

    fn since(&self, before: &Running) -> f64 {
        let ran = self.cycles.saturating_sub(before.cycles);
        ran.min(self.ticks.saturating_sub(before.ticks)) as f64 * self.ms_a_tick(before)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StageTotals {
    spent: [u64; SLOTS],
    inner: [u64; KINDS],
    running: Running,
}

impl StageTotals {
    pub fn since(&self, before: &StageTotals) -> String {
        let ms_a_tick = self.running.ms_a_tick(&before.running);
        let listed = |names: &[&str], now: &[u64], then: &[u64]| {
            let mut spent: Vec<(u64, &str)> = now
                .iter()
                .zip(then)
                .enumerate()
                .map(|(i, (now, then))| {
                    (
                        now.saturating_sub(*then),
                        names.get(i).copied().unwrap_or("submission"),
                    )
                })
                .filter(|&(ticks, _)| ticks as f64 * ms_a_tick >= LEAST_SAID_MS)
                .collect();
            spent.sort_by_key(|&(ticks, _)| Reverse(ticks));
            let said: Vec<String> = spent
                .iter()
                .map(|(ticks, name)| format!("{name} {:.1} ms", *ticks as f64 * ms_a_tick))
                .collect();
            if said.is_empty() {
                "none over 0.2 ms".to_owned()
            } else {
                said.join(", ")
            }
        };
        format!(
            "{}; inside them, {}; the presenting thread ran for {:.1} ms",
            listed(SubmitZone::NAMES, &self.spent, &before.spent),
            listed(Kind::NAMES, &self.inner, &before.inner),
            self.running.since(&before.running),
        )
    }
}

struct Sums {
    ever: Counters<SLOTS>,
    inner: Counters<KINDS>,
    since_line: Counters<SLOTS>,
    calls: Counters<SLOTS>,
    record: Counters<RECORD_SLOTS>,
    record_calls: Counters<RECORD_SLOTS>,
}

impl Sums {
    const fn new() -> Sums {
        Sums {
            ever: Counters::new(),
            inner: Counters::new(),
            since_line: Counters::new(),
            calls: Counters::new(),
            record: Counters::new(),
            record_calls: Counters::new(),
        }
    }

    fn totals(&self, running: Running) -> StageTotals {
        StageTotals {
            spent: self.ever.read_all(),
            inner: self.inner.read_all(),
            running,
        }
    }

    fn line(&self, per: PerFrame, ms_a_tick: f64) -> Option<String> {
        let spent = self.since_line.take_all();
        let calls = self.calls.take_all();
        let record = self.record.take_all();
        let record_calls = self.record_calls.take_all();
        let ms = |ticks: u64| per.of(ticks) * ms_a_tick;
        let listed = |names: &[&str], ticks: &[u64], calls: &[u64]| {
            let mut timed: Vec<usize> = (0..ticks.len()).filter(|&slot| ticks[slot] > 0).collect();
            timed.sort_by_key(|&slot| Reverse(ticks[slot]));
            let zone = |slot: usize| {
                let name = names.get(slot).copied().unwrap_or("submission");
                format!("{name} {:.3} ms ({:.1})", ms(ticks[slot]), per.of(calls[slot]))
            };
            timed.into_iter().map(zone).collect::<Vec<String>>()
        };
        let zones = listed(SubmitZone::NAMES, &spent, &calls);
        let recorded = listed(RecordZone::NAMES, &record, &record_calls);
        if zones.is_empty() && recorded.is_empty() {
            return None;
        }
        let mut line = format!(
            "the submitting thread's stages per frame over {:.0} frames: {}; in all {:.3} ms",
            per.0,
            if zones.is_empty() {
                "none".to_owned()
            } else {
                zones.join(", ")
            },
            ms(spent.iter().sum()),
        );
        if !recorded.is_empty() {
            line.push_str("; on the recording threads, ");
            line.push_str(&recorded.join(", "));
        }
        Some(line)
    }
}

struct ThreadTimes {
    open: Cell<OpenZones>,
    since: Cell<Option<u64>>,
    held_ticks: [Cell<u64>; RECORD_SLOTS],
    held_calls: [Cell<u64>; RECORD_SLOTS],
    held: Cell<u32>,
}

impl ThreadTimes {
    const fn new() -> ThreadTimes {
        let open = OpenZones {
            place: None,
            stage: None,
        };
        ThreadTimes {
            open: Cell::new(open),
            since: Cell::new(None),
            held_ticks: [const { Cell::new(0) }; RECORD_SLOTS],
            held_calls: [const { Cell::new(0) }; RECORD_SLOTS],
            held: Cell::new(0),
        }
    }

    fn record(&self, sums: &Sums, slot: usize, started: u64, now: u64) {
        let spent = now.saturating_sub(started);
        self.held_ticks[slot].set(self.held_ticks[slot].get() + spent);
        self.held_calls[slot].set(self.held_calls[slot].get() + 1);
        self.since.set(Some(now));
        self.held.set(self.held.get() + 1);
        if self.held.get() >= RECORD_BATCH {
            self.hand_on(sums);
        }
    }

    fn hand_on(&self, sums: &Sums) {
        self.held.set(0);
        for slot in 0..RECORD_SLOTS {
            let (ticks, calls) = (
                self.held_ticks[slot].replace(0),
                self.held_calls[slot].replace(0),
            );
            if calls > 0 {
                sums.record.add(slot, ticks);
                sums.record_calls.add(slot, calls);
            }
        }
    }

    #[inline]
    fn charge(&self, sums: &Sums, now: u64) {
        let OpenZones { place, stage } = self.open.get();
        if let (Some(slot), Some(since)) = (stage.or(place), self.since.get()) {
            let spent = now.saturating_sub(since);
            sums.ever.add(usize::from(slot), spent);
            if LINES.is_on() {
                sums.since_line.add(usize::from(slot), spent);
            }
        }
        self.since.set(Some(now));
    }

    #[inline]
    fn to(&self, sums: &Sums, stage: Slot, now: u64) {
        self.charge(sums, now);
        self.open.set(OpenZones {
            stage: Some(stage),
            ..self.open.get()
        });
        if LINES.is_on() {
            sums.calls.add(usize::from(stage), 1);
        }
    }

    #[inline]
    fn enter(&self, sums: &Sums, place: Slot, stage: Option<Slot>, now: u64) -> OpenZones {
        self.charge(sums, now);
        if LINES.is_on() {
            sums.calls.add(usize::from(place), 1);
            if let Some(stage) = stage {
                sums.calls.add(usize::from(stage), 1);
            }
        }
        self.open.replace(OpenZones {
            place: Some(place),
            stage,
        })
    }

    #[inline]
    fn leave(&self, sums: &Sums, set_aside: OpenZones, now: u64) {
        self.charge(sums, now);
        self.open.set(set_aside);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const TICKS_A_US: u64 = 4;

    fn at(us: u64) -> u64 {
        1_000 + us * TICKS_A_US
    }

    #[test]
    fn the_stages_of_one_image_outlive_the_line_of_every_five_seconds() {
        let sums = Sums::new();
        let times = ThreadTimes::new();
        let start = Instant::now();
        let running = |us: u64, ran_us: u64| Running {
            at: start + Duration::from_micros(us),
            ticks: at(us),
            cycles: ran_us * TICKS_A_US,
        };
        let outer = times.enter(&sums, SUBMISSION, Some(slot(SubmitZone::Lock)), at(0));
        times.to(&sums, slot(SubmitZone::Steps), at(100));
        times.leave(&sums, outer, at(1_100));
        let before = sums.totals(running(1_100, 500));
        let outer = times.enter(&sums, SUBMISSION, Some(slot(SubmitZone::Lock)), at(2_000));
        times.to(&sums, slot(SubmitZone::Steps), at(2_150));
        sums.since_line.add(usize::from(slot(SubmitZone::Steps)), 1);
        assert!(sums.line(PerFrame(1.0), 1.0).is_some());
        times.to(&sums, slot(SubmitZone::Execute), at(9_150));
        times.leave(&sums, outer, at(9_650));
        sums.inner.add(Kind::HeapPass as usize, 300 * TICKS_A_US);
        sums.inner.add(Kind::Landings as usize, 6_000 * TICKS_A_US);
        let text = sums.totals(running(11_100, 2_500)).since(&before);
        assert_eq!(
            text,
            "submit: steps (copies, refreshes, fills) 7.0 ms, submit: execute and signal 0.5 ms; inside them, \
             wait: landings or the card 6.0 ms, wait: the heap pass 0.3 ms; the presenting thread ran for 2.0 ms"
        );
        assert_eq!(
            before.since(&before),
            "none over 0.2 ms; inside them, none over 0.2 ms; the presenting thread ran for 0.0 ms"
        );
    }

    #[test]
    fn unless_asked_for_the_line_only_the_images_stages_are_kept() {
        assert!(on() && !LINES.is_on());
        let sums = Sums::new();
        let times = ThreadTimes::new();
        let outer = times.enter(&sums, SUBMISSION, Some(slot(SubmitZone::Lock)), at(0));
        times.leave(&sums, outer, at(700));
        assert_eq!(sums.ever.get(usize::from(slot(SubmitZone::Lock))), 700 * TICKS_A_US);
        assert!(sums.line(PerFrame(1.0), 1.0).is_none());
        assert!(record_start().is_none());
        assert!(stage_totals().is_some());
    }

    #[test]
    fn a_stage_of_a_real_wait_is_told_in_milliseconds() {
        let before = stage_totals().unwrap();
        let outer = enter_submission().unwrap();
        to(SubmitZone::Preludes);
        std::thread::sleep(Duration::from_millis(30));
        leave(outer);
        let text = stage_totals().unwrap().since(&before);
        let told: f64 = text.split("submit: preludes ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
        assert!((29.0..200.0).contains(&told), "{text}");
        const CHANGES: u32 = 1_000_000;
        let outer = enter_submission().unwrap();
        let since = Instant::now();
        for _ in 0..CHANGES / 2 {
            to(SubmitZone::Steps);
            to(SubmitZone::Preludes);
        }
        let ns = since.elapsed().as_nanos() as f64 / f64::from(CHANGES);
        leave(outer);
        println!("a change of stage takes {ns:.1} ns");
        assert!(ns < 2_000.0, "{ns}");
    }
}

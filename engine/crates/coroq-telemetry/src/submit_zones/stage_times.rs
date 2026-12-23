// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::cmp::Reverse;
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

const LEAST_SAID_NS: u64 = 200_000;

static STAGES: Switch = Switch::new("COROQ_SUBMIT_STAGES", |value| value == "1");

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
pub(super) fn to(stage: SubmitZone) {
    if STAGES.is_on() {
        THREAD.with(|times| times.to(&SUMS, slot(stage), Instant::now()));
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
    THREAD.with(|times| times.leave(&SUMS, set_aside, Instant::now()));
}

#[inline]
pub(super) fn record_start() -> Option<Instant> {
    if !STAGES.is_on() {
        return None;
    }
    let now = Instant::now();
    THREAD.with(|times| times.charge(&SUMS, now));
    Some(now)
}

#[inline]
pub(super) fn record_end(zone: RecordZone, started: Instant) {
    let now = Instant::now();
    THREAD.with(|times| times.record(&SUMS, zone as usize, started, now));
}

#[inline]
pub(super) fn inner_start() -> Option<Instant> {
    let inside = STAGES.is_on() && THREAD.with(|times| times.open.get().place.is_some());
    inside.then(Instant::now)
}

pub(super) fn inner_end(kind: Kind, started: Instant) {
    SUMS.inner_ns
        .add(kind as usize, started.elapsed().as_nanos() as u64);
}

#[inline]
pub fn stage_totals() -> Option<StageTotals> {
    STAGES.is_on().then(|| SUMS.totals(running()))
}

fn running() -> Running {
    let cycles = thread_cycles();
    let clock = unsafe { core::arch::x86_64::_rdtsc() };
    Running {
        at: Instant::now(),
        clock,
        cycles,
    }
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
    if !STAGES.is_on() {
        return;
    }
    if let Some(line) = SUMS.line(PerFrame(frames)) {
        tracing::info!(target: TARGET, "{line}");
    }
}

#[inline]
fn enter(place: Slot, stage: Option<Slot>) -> Option<OpenZones> {
    if !STAGES.is_on() {
        return None;
    }
    Some(THREAD.with(|times| times.enter(&SUMS, place, stage, Instant::now())))
}

#[inline]
fn slot(zone: SubmitZone) -> Slot {
    zone as Slot
}

#[derive(Clone, Copy, Debug)]
struct Running {
    at: Instant,
    clock: u64,
    cycles: u64,
}

impl Running {
    fn since(&self, before: &Running) -> f64 {
        let clock = self.clock.saturating_sub(before.clock).max(1) as f64;
        let share = self.cycles.saturating_sub(before.cycles) as f64 / clock;
        share.min(1.0) * self.at.saturating_duration_since(before.at).as_secs_f64() * 1e3
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StageTotals {
    spent_ns: [u64; SLOTS],
    inner_ns: [u64; KINDS],
    running: Running,
}

impl StageTotals {
    pub fn since(&self, before: &StageTotals) -> String {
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
                .filter(|&(ns, _)| ns >= LEAST_SAID_NS)
                .collect();
            spent.sort_by_key(|&(ns, _)| Reverse(ns));
            let said: Vec<String> = spent
                .iter()
                .map(|(ns, name)| format!("{name} {:.1} ms", *ns as f64 / 1e6))
                .collect();
            if said.is_empty() {
                "none over 0.2 ms".to_owned()
            } else {
                said.join(", ")
            }
        };
        format!(
            "{}; inside them, {}; the presenting thread ran for {:.1} ms",
            listed(SubmitZone::NAMES, &self.spent_ns, &before.spent_ns),
            listed(Kind::NAMES, &self.inner_ns, &before.inner_ns),
            self.running.since(&before.running),
        )
    }
}

struct Sums {
    time_ns: Counters<SLOTS>,
    ever_ns: Counters<SLOTS>,
    inner_ns: Counters<KINDS>,
    calls: Counters<SLOTS>,
    record_ns: Counters<RECORD_SLOTS>,
    record_calls: Counters<RECORD_SLOTS>,
}

impl Sums {
    const fn new() -> Sums {
        Sums {
            time_ns: Counters::new(),
            ever_ns: Counters::new(),
            inner_ns: Counters::new(),
            calls: Counters::new(),
            record_ns: Counters::new(),
            record_calls: Counters::new(),
        }
    }

    fn totals(&self, running: Running) -> StageTotals {
        StageTotals {
            spent_ns: self.ever_ns.read_all(),
            inner_ns: self.inner_ns.read_all(),
            running,
        }
    }

    fn line(&self, per: PerFrame) -> Option<String> {
        let time_ns = self.time_ns.take_all();
        let calls = self.calls.take_all();
        let record_ns = self.record_ns.take_all();
        let record_calls = self.record_calls.take_all();
        let ms = |ns: u64| per.of(ns) / 1e6;
        let listed = |names: &[&str], ns: &[u64], calls: &[u64]| {
            let mut timed: Vec<usize> = (0..ns.len()).filter(|&slot| ns[slot] > 0).collect();
            timed.sort_by_key(|&slot| Reverse(ns[slot]));
            let zone = |slot: usize| {
                let name = names.get(slot).copied().unwrap_or("submission");
                format!("{name} {:.3} ms ({:.1})", ms(ns[slot]), per.of(calls[slot]))
            };
            timed.into_iter().map(zone).collect::<Vec<String>>()
        };
        let zones = listed(SubmitZone::NAMES, &time_ns, &calls);
        let recorded = listed(RecordZone::NAMES, &record_ns, &record_calls);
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
            ms(time_ns.iter().sum()),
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
    since: Cell<Option<Instant>>,
    held_ns: [Cell<u64>; RECORD_SLOTS],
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
            held_ns: [const { Cell::new(0) }; RECORD_SLOTS],
            held_calls: [const { Cell::new(0) }; RECORD_SLOTS],
            held: Cell::new(0),
        }
    }

    fn record(&self, sums: &Sums, slot: usize, started: Instant, now: Instant) {
        let spent = now.saturating_duration_since(started).as_nanos() as u64;
        self.held_ns[slot].set(self.held_ns[slot].get() + spent);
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
            let (ns, calls) = (
                self.held_ns[slot].replace(0),
                self.held_calls[slot].replace(0),
            );
            if calls > 0 {
                sums.record_ns.add(slot, ns);
                sums.record_calls.add(slot, calls);
            }
        }
    }

    fn charge(&self, sums: &Sums, now: Instant) {
        let OpenZones { place, stage } = self.open.get();
        if let (Some(slot), Some(since)) = (stage.or(place), self.since.get()) {
            let spent = now.saturating_duration_since(since).as_nanos() as u64;
            sums.time_ns.add(usize::from(slot), spent);
            sums.ever_ns.add(usize::from(slot), spent);
        }
        self.since.set(Some(now));
    }

    fn to(&self, sums: &Sums, stage: Slot, now: Instant) {
        self.charge(sums, now);
        self.open.set(OpenZones {
            stage: Some(stage),
            ..self.open.get()
        });
        sums.calls.add(usize::from(stage), 1);
    }

    fn enter(&self, sums: &Sums, place: Slot, stage: Option<Slot>, now: Instant) -> OpenZones {
        self.charge(sums, now);
        sums.calls.add(usize::from(place), 1);
        if let Some(stage) = stage {
            sums.calls.add(usize::from(stage), 1);
        }
        self.open.replace(OpenZones {
            place: Some(place),
            stage,
        })
    }

    fn leave(&self, sums: &Sums, set_aside: OpenZones, now: Instant) {
        self.charge(sums, now);
        self.open.set(set_aside);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_stages_of_one_image_outlive_the_line_of_every_five_seconds() {
        let sums = Sums::new();
        let times = ThreadTimes::new();
        let start = Instant::now();
        let at = |us: u64| start + Duration::from_micros(us);
        let running = |us: u64, ran_us: u64| Running {
            at: at(us),
            clock: us,
            cycles: ran_us,
        };
        let outer = times.enter(&sums, SUBMISSION, Some(slot(SubmitZone::Lock)), at(0));
        times.to(&sums, slot(SubmitZone::Steps), at(100));
        times.leave(&sums, outer, at(1_100));
        let before = sums.totals(running(1_100, 500));
        let outer = times.enter(&sums, SUBMISSION, Some(slot(SubmitZone::Lock)), at(2_000));
        times.to(&sums, slot(SubmitZone::Steps), at(2_150));
        assert!(sums.line(PerFrame(1.0)).is_some());
        times.to(&sums, slot(SubmitZone::Execute), at(9_150));
        times.leave(&sums, outer, at(9_650));
        sums.inner_ns.add(Kind::HeapPass as usize, 300_000);
        sums.inner_ns.add(Kind::Landings as usize, 6_000_000);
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
}

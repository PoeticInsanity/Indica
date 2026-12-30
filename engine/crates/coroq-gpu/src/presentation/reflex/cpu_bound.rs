// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Once, OnceLock};
use std::time::Instant;

use smallvec::SmallVec;

use super::screen_again;
use super::sleep_cost::{REST_MOST, SleepCost};
use super::worth::{Rate, WORTH_US};
use super::{Api, Calls, FRAME_COUNTER, FrameReport, LatencyResult, make_version};
use crate::diag::turns::Turns;

pub(super) const REPORTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CpuSleep {
    Auto,
    Always,
    Never,
}

pub(super) fn parse_cpu_sleep(value: &str) -> CpuSleep {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => CpuSleep::Auto,
        "always" => CpuSleep::Always,
        "never" => CpuSleep::Never,
        _ => {
            tracing::warn!(value, "Reflex: COROQ_REFLEX_CPU_SLEEP is not auto, always or never; auto is used");
            CpuSleep::Auto
        }
    }
}

pub(super) fn cpu_sleep_policy() -> CpuSleep {
    static POLICY: OnceLock<CpuSleep> = OnceLock::new();
    static TURNS: Turns = Turns::of("COROQ_REFLEX_CPU_SLEEP");
    let policy = *POLICY.get_or_init(|| {
        let policy = parse_cpu_sleep(&std::env::var("COROQ_REFLEX_CPU_SLEEP").unwrap_or_default());
        tracing::info!(
            ?policy,
            "Reflex: the driver's sleep while the processor limits the frame rate (COROQ_REFLEX_CPU_SLEEP: auto pauses \
             the low latency mode through NVAPI while the card has idle time, always keeps it, never pauses it)"
        );
        policy
    });
    if policy == CpuSleep::Auto || TURNS.on() { policy } else { CpuSleep::Auto }
}

pub(super) const fn should_sleep(policy: CpuSleep, cpu_bound: bool, held: bool) -> bool {
    held || match policy {
        CpuSleep::Auto => !cpu_bound,
        CpuSleep::Always => true,
        CpuSleep::Never => false,
    }
}

pub(super) const fn cpu_bound_in(verdict: u64, generation: u64) -> bool {
    generation != 0 && verdict == generation
}

pub(super) const fn follows_cpu_bound(active: bool, nvapi: bool, policy: CpuSleep) -> bool {
    active && nvapi && matches!(policy, CpuSleep::Auto)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Load {
    pub(crate) gpu_wait_us: u64,
    pub(crate) present_us: u64,
    pub(crate) paced_us: u64,
    pub(crate) capped: bool,
    pub(crate) useful_us: u64,
    pub(crate) frame_us: u64,
    pub(crate) limit_us: u64,
    pub(crate) slept_us: u64,
    pub(crate) queued: Option<u64>,
    pub(crate) between: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Reading {
    pub(super) busy: u64,
    pub(super) newest: u64,
    pub(super) behind: u64,
}

impl Reading {
    fn at(self, presented: u64) -> Result<Self, Unread> {
        let behind = presented.wrapping_sub(self.newest);
        if behind > STALE { Err(Unread::Stale(behind)) } else { Ok(Self { behind, ..self }) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unread {
    Not,
    NoFunction,
    Refused(i32),
    Few,
    Stale(u64),
    Frozen(u64),
    Disordered,
    Foreign,
    Untimed,
}

pub(super) const STALE: u64 = 32;

pub(super) const WINDOW: usize = 4;
const _: () = assert!(WINDOW >= 2);
pub(super) const SHARE_FRAMES: usize = 16;

fn has_gpu_times(r: &FrameReport) -> bool {
    r.gpu_start != 0 && r.gpu_end > r.gpu_start && r.gpu_active_us != 0
}

fn log_foreign(own: &[&FrameReport], foreign: &[&FrameReport]) {
    static SAID: Once = Once::new();
    SAID.call_once(|| {
        let game = own[own.len() - 1];
        let overlay = foreign.iter().rev().copied().find(|r| has_gpu_times(r)).unwrap_or(foreign[0]);
        tracing::info!(
            own = own.len(),
            timed_own = own.iter().filter(|r| has_gpu_times(r)).count(),
            foreign = foreign.len(),
            timed_foreign = foreign.iter().filter(|r| has_gpu_times(r)).count(),
            own_frame = game.frame,
            own_gpu_start = game.gpu_start,
            own_gpu_end = game.gpu_end,
            own_gpu_active_us = game.gpu_active_us,
            own_gpu_frame_us = game.gpu_frame_us,
            foreign_frame = %format_args!("{:#018x}", overlay.frame),
            foreign_gpu_start = overlay.gpu_start,
            foreign_gpu_end = overlay.gpu_end,
            foreign_gpu_active_us = overlay.gpu_active_us,
            foreign_gpu_frame_us = overlay.gpu_frame_us,
            "Reflex: the driver's reports also hold frames another program marked (an overlay); the automatic policy \
             reads the title's frames, measures the time between their GPU ends and counts the other program's GPU \
             work in between"
        );
    });
}

fn log_clean_times(previous: &FrameReport, last: &FrameReport) {
    static SAID: Once = Once::new();
    SAID.call_once(|| {
        tracing::info!(
            frame = last.frame,
            gpu_end_delta = %(i128::from(last.gpu_end) - i128::from(previous.gpu_end)),
            gpu_frame_us = last.gpu_frame_us,
            gpu_end_minus_start = last.gpu_end - last.gpu_start,
            gpu_active_us = last.gpu_active_us,
            "Reflex: a driver's report of the title's frames alone, its GPU clock next to its microseconds"
        );
    });
}

pub(super) fn gpu_busy(
    reports: &[FrameReport; REPORTS],
    since: u64,
    presented: u64,
    last_issued: u64,
) -> Result<Reading, Unread> {
    let mut own = SmallVec::<[&FrameReport; REPORTS]>::new();
    let mut foreign = SmallVec::<[&FrameReport; REPORTS]>::new();
    for r in reports {
        if r.frame > last_issued {
            foreign.push(r);
        } else if r.frame > since && r.frame <= presented {
            own.push(r);
        }
    }
    let mixed = !foreign.is_empty();
    if own.len() < WINDOW {
        return Err(if mixed { Unread::Foreign } else { Unread::Few });
    }
    if mixed {
        log_foreign(&own, &foreign);
    }
    let mut from = own.len() - WINDOW;
    let newest = &own[from..];
    if newest.windows(2).any(|pair| pair[0].frame >= pair[1].frame) {
        return Err(Unread::Disordered);
    }
    let timed = |r: &FrameReport| has_gpu_times(r) && (mixed || r.gpu_frame_us != 0);
    if newest.iter().any(|r| !timed(r)) || (mixed && newest.windows(2).any(|pair| pair[0].gpu_end >= pair[1].gpu_end)) {
        return Err(if mixed { Unread::Foreign } else { Unread::Untimed });
    }
    let limit = SHARE_FRAMES + usize::from(mixed);
    while from > 0 && own.len() - from < limit {
        let older = own[from - 1];
        if older.frame >= own[from].frame || !timed(older) || (mixed && older.gpu_end >= own[from].gpu_end) {
            break;
        }
        from -= 1;
    }
    let last = newest[WINDOW - 1];
    let counted = &own[from + usize::from(mixed)..];
    let span = if mixed { last.gpu_end - own[from].gpu_end } else { counted.iter().map(|r| u64::from(r.gpu_frame_us)).sum() };
    let mut active: u64 = counted.iter().map(|r| u64::from(r.gpu_active_us)).sum();
    for r in &foreign {
        if has_gpu_times(r)
            && r.gpu_end > own[from].gpu_end
            && r.gpu_end <= last.gpu_end
            && counted.binary_search_by_key(&r.gpu_end, |game| game.gpu_end).is_err()
        {
            active += u64::from(r.gpu_active_us);
        }
    }
    let busy = active * 100 / span;
    let reading = Reading { busy: busy.min(100), newest: last.frame, behind: 0 }.at(presented)?;
    if !mixed {
        log_clean_times(newest[WINDOW - 2], last);
    }
    Ok(reading)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Keeps {
    Pacing = 0,
    Unread = 1,
    GpuBusy = 2,
    GpuWait = 3,
    Present = 4,
    Cap = 5,
    Worth = 6,
    Screen = 7,
}

impl Keeps {
    const fn card(self) -> bool {
        !matches!(self, Self::Pacing | Self::Cap | Self::Worth)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Begins,
    Rests(u64),
    Ends(Keeps),
}

pub(super) struct CpuBound {
    own: bool,
    paced_us: u64,
    presents: [u64; WINDOW],
    at: usize,
    queued: u32,
    screens: u32,
    world: bool,
    before_it: bool,
    calm: u32,
    useful_us: u64,
    pub(super) need: u32,
    busy: u32,
    eased: u32,
    pub(super) without: Option<u32>,
    pub(super) kept: [u32; 8],
    pub(super) cost: SleepCost,
}

pub(super) const CALM_FRAMES: u32 = 32;
const _: () = assert!(SHARE_FRAMES <= REPORTS && CALM_FRAMES as usize >= SHARE_FRAMES + 2 * WINDOW);
pub(super) const BUSY_FRAMES: u32 = 3 * WINDOW as u32 + 1;
pub(super) const SHORT_STRETCH: u32 = 240;
pub(super) const CALM_MOST: u32 = 128;
pub(super) const EASE_FRAMES: u32 = 128;
const BUSY_PERCENT: [u64; 2] = [88, 96];
const WAIT_US: [u64; 2] = [500, 2_000];
const PRESENT_US: [u64; 2] = [2_000, 5_000];
const PACED: u64 = 16;
const QUEUED: u64 = 2;
const QUEUED_FRAMES: u32 = 16;
const HELD_US: u64 = 1_000;

impl CpuBound {
    pub(super) const fn new() -> Self {
        Self::left_to_ours(false)
    }

    const fn left_to_ours(own: bool) -> Self {
        Self {
            own,
            paced_us: 0,
            presents: [0; WINDOW],
            at: 0,
            queued: 0,
            screens: 0,
            world: true,
            before_it: false,
            calm: 0,
            useful_us: 0,
            need: CALM_FRAMES,
            busy: 0,
            eased: 0,
            without: None,
            kept: [0; 8],
            cost: SleepCost::new(),
        }
    }

    pub(super) fn world(&mut self, drawn: bool) {
        if drawn && !self.world {
            self.queued = 0;
            if std::mem::take(&mut self.before_it) {
                self.need = CALM_FRAMES;
            }
        }
        self.world = drawn;
    }

    pub(super) fn present_us(&self) -> u64 {
        self.presents.iter().sum::<u64>() / WINDOW as u64
    }

    fn held_us(&self, between: bool) -> u64 {
        if !between {
            return self.present_us();
        }
        let longest = self.presents.iter().copied().max().unwrap_or(0);
        (self.presents.iter().sum::<u64>() - longest) / (WINDOW as u64 - 1)
    }

    fn keeps(&self, load: Load, busy: Option<u64>, held: bool) -> Option<Keeps> {
        let level = usize::from(self.without.is_some());
        if held {
            return Some(Keeps::Pacing);
        }
        let blocked = self.held_us(load.between) >= PRESENT_US[level];
        if self.own {
            let capped = load.limit_us != 0 && load.capped && self.paced_us >= WAIT_US[level];
            return [(self.queued >= QUEUED_FRAMES, Keeps::Screen), (blocked, Keeps::Present), (capped, Keeps::Cap)]
                .into_iter()
                .find_map(|(over, why)| over.then_some(why));
        }
        let Some(busy) = busy else { return Some(Keeps::Unread) };
        let waits = [
            (load.gpu_wait_us >= WAIT_US[level], Keeps::GpuWait),
            (blocked, Keeps::Present),
            (load.capped && load.paced_us >= WAIT_US[level], Keeps::Cap),
        ]
        .into_iter()
        .find_map(|(over, why)| over.then_some(why));
        if busy < BUSY_PERCENT[level] || (waits.is_none() && level == 1 && self.busy < BUSY_FRAMES) {
            return waits;
        }
        Some(Keeps::GpuBusy)
    }

    fn ease(&mut self, keeps: Option<Keeps>) {
        if self.own {
            return;
        }
        match keeps {
            None => self.eased += 1,
            Some(Keeps::GpuBusy) => self.eased = self.eased.saturating_sub(1),
            Some(_) => {}
        }
        if self.eased >= EASE_FRAMES {
            self.eased = 0;
            self.need = (self.need / 2).max(CALM_FRAMES);
        }
    }

    pub(super) fn frame(&mut self, load: Load, busy: Option<u64>, held: bool) -> Option<Change> {
        self.presents[self.at] = load.present_us;
        self.at = (self.at + 1) % WINDOW;
        self.paced_us = (self.paced_us * (PACED - 1) + load.paced_us) / PACED;
        let waits = load.queued.is_some_and(|images| images >= QUEUED + u64::from(load.between))
            || self.without.is_some() && load.queued != Some(0) && self.held_us(load.between) >= HELD_US;
        self.queued = if waits { self.queued + 1 } else { self.queued.saturating_sub(2) };
        let full = busy.is_some_and(|busy| busy >= BUSY_PERCENT[1]);
        self.busy = if full { self.busy.saturating_add(1) } else { 0 };
        let read = busy.filter(|_| !held);
        if let Some(frames) = self.without
            && read.is_some()
            && self.cost.rests(load)
        {
            self.without = Some(frames.saturating_add(1));
            return None;
        }
        let keeps = self.keeps(load, busy, held);
        if let Some(why) = keeps {
            self.kept[why as usize] += 1;
        }
        let Some(frames) = self.without else {
            let cost = match read.filter(|_| !self.own) {
                Some(busy) => self.cost.asleep(load, busy),
                None => {
                    self.cost.restart();
                    None
                }
            };
            (self.calm, self.useful_us) =
                if keeps.is_none() { (self.calm + 1, self.useful_us + load.useful_us) } else { (0, 0) };
            self.ease(keeps);
            if cost.is_none() && self.calm < self.need {
                return None;
            }
            let (images, useful_us) = (std::mem::take(&mut self.calm), std::mem::take(&mut self.useful_us));
            if cost.is_none() && !self.own && useful_us >= WORTH_US * u64::from(images) {
                self.kept[Keeps::Worth as usize] += images;
                return None;
            }
            self.without = Some(0);
            self.cost.restart();
            let Some(cost_us) = cost else { return Some(Change::Begins) };
            self.cost.rest();
            return Some(Change::Rests(cost_us));
        };
        let Some(why) = keeps else {
            let frames = frames.saturating_add(1);
            self.without = Some(frames);
            if frames >= SHORT_STRETCH {
                self.need = CALM_FRAMES;
            }
            if frames >= REST_MOST {
                self.screens = 0;
            }
            return None;
        };
        let (counts, most) = if self.own { (why != Keeps::Pacing, REST_MOST) } else { (why.card(), CALM_MOST) };
        self.before_it |= self.own && counts && !self.world;
        if why == Keeps::Screen {
            self.need = screen_again::rest(self.screens, self.world && screen_again::on());
            self.screens = self.screens.saturating_add(u32::from(self.world));
        } else if counts && frames < SHORT_STRETCH {
            self.need = (self.need * 2).min(most);
        }
        (self.eased, self.queued) = (0, 0);
        self.without = None;
        self.cost.restart();
        Some(Change::Ends(why))
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Stamp {
    pub(super) generation: u64,
    pub(super) since: u64,
    pub(super) presented: u64,
}

const IN_FLIGHT: u64 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Course {
    images: u64,
    us: u64,
}

impl Course {
    const NONE: Self = Self { images: 0, us: 0 };

    pub(super) fn said(self) -> String {
        match self.images {
            0 => "none".to_owned(),
            n => format!("{:.1} ms ({n} images)", self.us as f64 / 1e3 / n as f64),
        }
    }
}

pub(super) struct Watch {
    pub(super) generation: u64,
    pub(super) bound: CpuBound,
    pub(super) rate: Rate,
    pub(super) reading: Result<Reading, Unread>,
    seen: u64,
    next: usize,
    since: u64,
    pub(super) readings: u64,
    pub(super) usable: u64,
    pub(super) busy_sum: u64,
    pub(super) read_us: u64,
    pub(super) read_longest_us: u64,
    changed: u64,
    pub(super) courses: [Course; 2],
    results: LatencyResult,
}

impl Watch {
    pub(super) const fn new() -> Self {
        Self {
            generation: 0,
            bound: CpuBound::new(),
            rate: Rate::new(),
            reading: Err(Unread::Not),
            seen: 0,
            next: 0,
            since: 0,
            readings: 0,
            usable: 0,
            busy_sum: 0,
            read_us: 0,
            read_longest_us: 0,
            changed: 0,
            courses: [Course::NONE; 2],
            results: LatencyResult::ZERO,
        }
    }

    pub(super) fn reset(&mut self, generation: u64, since: u64) {
        self.generation = generation;
        self.bound = CpuBound::left_to_ours(self.bound.own);
        self.reading = Err(Unread::Not);
        self.seen = 0;
        self.next = 0;
        self.since = self.since.max(since);
        self.changed = self.since;
    }

    pub(super) fn leave_it(&mut self, own: bool) -> bool {
        let changes = self.bound.own != own;
        if changes {
            self.bound = CpuBound::left_to_ours(own);
        }
        changes
    }

    pub(super) fn frame(&mut self, api: &Api, load: Load, held: bool, stamp: impl Fn() -> Stamp) -> Option<Change> {
        let now = stamp();
        if self.generation != now.generation {
            self.reset(now.generation, now.since);
        }
        if self.due() {
            self.read(api, now.presented);
            let after = stamp();
            if self.generation != after.generation {
                self.reset(after.generation, after.since);
                return None;
            }
        }
        self.reading = self.reading.and_then(|r| r.at(now.presented));
        let change = self.bound.frame(load, self.reading.ok().map(|r| r.busy), held);
        if change.is_some() {
            self.changed = now.presented;
        }
        change
    }

    fn follow(&mut self, after: u64) {
        let without = usize::from(self.bound.without.is_some());
        for r in &self.results.frames {
            if r.frame <= after || r.frame > self.seen || r.simulation_start == 0 || r.gpu_end <= r.simulation_start {
                continue;
            }
            let way = match r.frame {
                n if n > self.changed + IN_FLIGHT => without,
                n if n <= self.changed => 1 - without,
                _ => continue,
            };
            self.courses[way].images += 1;
            self.courses[way].us += r.gpu_end - r.simulation_start;
        }
    }

    fn due(&mut self) -> bool {
        let due = self.next == 0;
        self.next = if due { WINDOW - 1 } else { self.next - 1 };
        due
    }

    fn read(&mut self, api: &Api, presented: u64) {
        let Calls::Nvapi { latency: Some(latency), .. } = api.calls else {
            self.reading = Err(Unread::NoFunction);
            return;
        };
        self.results.frames.fill(FrameReport::ZERO);
        self.results.version = make_version::<LatencyResult>();
        let before = Instant::now();
        let status = unsafe { latency(api.device as *mut c_void, &mut self.results) };
        let us = before.elapsed().as_micros() as u64;
        self.read_us += us;
        self.read_longest_us = self.read_longest_us.max(us);
        self.readings += 1;
        self.reading = if status == 0 {
            gpu_busy(&self.results.frames, self.since, presented, FRAME_COUNTER.load(Relaxed).max(presented))
        } else {
            Err(Unread::Refused(status))
        };
        let Ok(reading) = self.reading else { return };
        if reading.newest <= self.seen && self.bound.without.is_none() {
            self.reading = Err(Unread::Frozen(reading.newest));
            return;
        }
        let after = self.seen.max(self.since);
        self.seen = self.seen.max(reading.newest);
        self.follow(after);
        self.usable += 1;
        self.busy_sum += reading.busy;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Marker, SleepMode};
    use super::*;
    use std::collections::VecDeque;

    const FREE: Load = Load {
        gpu_wait_us: 0,
        present_us: 400,
        paced_us: 0,
        capped: true,
        useful_us: 0,
        frame_us: 0,
        limit_us: 0,
        slept_us: 0,
        queued: None,
        between: false,
    };

    fn until(state: &mut CpuBound, load: Load, busy: u64, most: u32) -> Option<(u32, Change)> {
        (1..=most).find_map(|n| state.frame(load, Some(busy), false).map(|to| (n, to)))
    }

    fn begun() -> CpuBound {
        let mut s = CpuBound::new();
        assert_eq!(until(&mut s, FREE, 50, 40), Some((CALM_FRAMES, Change::Begins)));
        s
    }

    fn reports(newest: u64, active: u32) -> [FrameReport; REPORTS] {
        std::array::from_fn(|i| {
            let frame = newest + 1 + i as u64 - REPORTS as u64;
            let gpu_end = 1_000_000 + frame * 25_000;
            FrameReport { frame, gpu_start: gpu_end - 24_500, gpu_end, gpu_active_us: active, gpu_frame_us: 25_000, ..FrameReport::ZERO }
        })
    }

    fn rtss(counter: usize) -> FrameReport {
        FrameReport { frame: 0x5254_5353_0000_0000 | counter as u64, ..FrameReport::ZERO }
    }

    fn interleaved(newest: u64, active: u32) -> [FrameReport; REPORTS] {
        let own = reports(newest, active);
        let mut mixed = [FrameReport::ZERO; REPORTS];
        for (i, pair) in mixed.chunks_exact_mut(2).rev().enumerate() {
            pair[0] = rtss(REPORTS / 2 - i);
            pair[1] = own[REPORTS - 1 - i];
            pair[1].gpu_frame_us = 1;
        }
        mixed
    }

    unsafe extern "C" fn any_mode(_: *mut c_void, _: *mut SleepMode) -> i32 {
        0
    }

    unsafe extern "C" fn any_sleep(_: *mut c_void) -> i32 {
        0
    }

    unsafe extern "C" fn any_marker(_: *mut c_void, _: *mut Marker) -> i32 {
        0
    }

    fn told(latency: unsafe extern "C" fn(*mut c_void, *mut LatencyResult) -> i32) -> Api {
        Api { device: 0, calls: Calls::Nvapi { set_sleep_mode: any_mode, sleep: any_sleep, marker: any_marker, latency: Some(latency) } }
    }

    thread_local! {
        static TELLS: std::cell::Cell<(u64, u32)> = const { std::cell::Cell::new((0, 0)) };
        static REPORTED: std::cell::RefCell<VecDeque<FrameReport>> = const { std::cell::RefCell::new(VecDeque::new()) };
    }

    #[test]
    fn policies_never_take_the_sleep_from_generation_or_a_limit() {
        for (value, policy) in
            [("", CpuSleep::Auto), (" AUTO ", CpuSleep::Auto), ("0", CpuSleep::Auto), ("Always", CpuSleep::Always), ("never", CpuSleep::Never)]
        {
            assert_eq!(parse_cpu_sleep(value), policy, "{value}");
        }
        for policy in [CpuSleep::Auto, CpuSleep::Always, CpuSleep::Never] {
            assert!(should_sleep(policy, true, true) && should_sleep(policy, false, true));
        }
        assert!(should_sleep(CpuSleep::Auto, false, false) && !should_sleep(CpuSleep::Auto, true, false));
        assert!(should_sleep(CpuSleep::Always, true, false) && !should_sleep(CpuSleep::Never, false, false));
    }

    #[test]
    fn only_nvapi_in_the_automatic_policy_follows_the_processor() {
        assert!(follows_cpu_bound(true, true, CpuSleep::Auto));
        for policy in [CpuSleep::Auto, CpuSleep::Always, CpuSleep::Never] {
            assert!(!follows_cpu_bound(true, false, policy));
            assert!(!follows_cpu_bound(false, true, policy));
        }
        assert!(!follows_cpu_bound(true, true, CpuSleep::Always));
        assert!(!follows_cpu_bound(true, true, CpuSleep::Never));
        assert!(!cpu_bound_in(0, 0));
        assert!(cpu_bound_in(1, 1) && !cpu_bound_in(0, 1));
    }

    #[test]
    fn the_busy_share_is_active_time_whatever_the_span_of_a_split_frame() {
        assert_eq!(gpu_busy(&reports(200, 8_750), 0, 203, 203), Ok(Reading { busy: 35, newest: 200, behind: 3 }));
        assert_eq!(gpu_busy(&reports(200, 24_250), 0, 200, 200), Ok(Reading { busy: 97, newest: 200, behind: 0 }));
        assert_eq!(gpu_busy(&reports(200, 40_000), 0, 200, 200).map(|r| r.busy), Ok(100));
        let mut mixed = reports(200, 25_000);
        for (r, frame) in mixed[REPORTS - SHARE_FRAMES..].iter_mut().zip([10_000, 10_000, 10_000, 70_000].into_iter().cycle()) {
            (r.gpu_active_us, r.gpu_frame_us) = (5_000, frame);
        }
        assert_eq!(gpu_busy(&mixed, 0, 200, 200).map(|r| r.busy), Ok(20));
    }

    #[test]
    fn interleaved_markers_measure_only_our_gpu_intervals() {
        let mut mixed = interleaved(200, 5_000);
        assert_eq!(gpu_busy(&mixed, 0, 203, 203), Ok(Reading { busy: 20, newest: 200, behind: 3 }));
        mixed[REPORTS - 7].gpu_active_us = 25_000;
        mixed[REPORTS - 1].gpu_active_us = 20_000;
        mixed[REPORTS - 1].gpu_frame_us = 0;
        assert_eq!(gpu_busy(&mixed, 196, 200, 200).map(|r| r.busy), Ok(40));
    }

    #[test]
    fn gpu_work_split_between_the_title_and_an_overlay_counts_toward_the_same_interval() {
        let mut mixed = interleaved(200, 5_000);
        for pair in mixed.chunks_exact_mut(2) {
            pair[0].gpu_end = pair[1].gpu_end - 5_000;
            pair[0].gpu_start = pair[0].gpu_end - 18_000;
            pair[0].gpu_active_us = 18_000;
        }
        assert_eq!(gpu_busy(&mixed, 196, 200, 200).map(|r| r.busy), Ok(92));
    }

    #[test]
    fn overlay_reports_repeating_the_title_s_ends_do_not_count_twice() {
        let mut mixed = interleaved(200, 5_000);
        for pair in mixed.chunks_exact_mut(2) {
            pair[0] = FrameReport { frame: pair[0].frame, ..pair[1] };
        }
        assert_eq!(gpu_busy(&mixed, 0, 200, 200).map(|r| r.busy), Ok(20));
    }

    #[test]
    fn issued_frames_waiting_for_their_present_are_neither_finished_nor_foreign() {
        let mut pending = reports(202, 5_000);
        for r in &mut pending {
            r.gpu_frame_us = 12_500;
        }
        assert_eq!(gpu_busy(&pending, 0, 200, 202), Ok(Reading { busy: 40, newest: 200, behind: 0 }));
        assert_eq!(gpu_busy(&pending, 197, 200, 202), Err(Unread::Few));
        pending[REPORTS - 1] = rtss(1);
        pending[REPORTS - 2].gpu_end = pending[REPORTS - 3].gpu_end - 1;
        pending[REPORTS - 2].gpu_start = pending[REPORTS - 2].gpu_end - 5_000;
        assert_eq!(gpu_busy(&pending, 196, 200, 202).map(|r| r.busy), Ok(20));
    }

    #[test]
    fn overlay_work_outside_the_measured_span_or_without_times_is_ignored() {
        let mut mixed = interleaved(200, 5_000);
        let anchor = mixed[REPORTS - 7].gpu_end;
        let last = mixed[REPORTS - 1].gpu_end;
        for end in [anchor - 1, anchor, last + 1] {
            mixed[REPORTS - 2] = FrameReport { gpu_end: end, gpu_start: end - 20_000, gpu_active_us: 20_000, ..rtss(32) };
            assert_eq!(gpu_busy(&mixed, 196, 200, 200).map(|r| r.busy), Ok(20));
        }
        mixed[REPORTS - 2].gpu_end = last - 1;
        mixed[REPORTS - 2].gpu_start = 0;
        assert_eq!(gpu_busy(&mixed, 196, 200, 200).map(|r| r.busy), Ok(20));
    }

    #[test]
    fn the_share_goes_back_only_as_far_as_good_reports_do() {
        let mut jitter = reports(200, 5_000);
        for r in &mut jitter[REPORTS - WINDOW..] {
            r.gpu_active_us = 25_000;
        }
        let busy = |reports: &[FrameReport; REPORTS], since| gpu_busy(reports, since, 200, 200).map(|r| r.busy);
        assert_eq!(busy(&jitter, 0), Ok(40));
        assert_eq!(busy(&jitter, 196), Ok(100));
        assert_eq!(busy(&jitter, 192), Ok(60));
        let spoils: [fn(&mut FrameReport); 3] = [|r| r.gpu_start = 0, |r| r.gpu_frame_us = 0, |r| r.frame = 197];
        for spoil in spoils {
            let mut bad = jitter;
            spoil(&mut bad[REPORTS - WINDOW - 1]);
            assert_eq!(busy(&bad, 0), Ok(100));
        }
    }

    #[test]
    fn reports_that_say_nothing_sure_give_no_busy_share() {
        let good = reports(200, 5_000);
        assert_eq!(gpu_busy(&[FrameReport::ZERO; REPORTS], 0, 200, 200), Err(Unread::Few));
        assert!(gpu_busy(&good, 0, 200 + STALE, 200 + STALE).is_ok());
        assert_eq!(gpu_busy(&good, 0, 201 + STALE, 201 + STALE), Err(Unread::Stale(STALE + 1)));
        assert_eq!(gpu_busy(&good, 197, 201, 201), Err(Unread::Few));
        assert!(gpu_busy(&good, 196, 201, 201).is_ok());
        let spoils: [fn(&mut FrameReport); 5] = [
            |r| r.gpu_start = 0,
            |r| r.gpu_active_us = 0,
            |r| r.gpu_frame_us = 0,
            |r| r.gpu_end = r.gpu_start,
            |r| (r.gpu_active_us, r.gpu_start, r.gpu_end) = (0, 0, 0),
        ];
        for spoil in spoils {
            for at in REPORTS - WINDOW..REPORTS {
                let mut bad = good;
                spoil(&mut bad[at]);
                assert_eq!(gpu_busy(&bad, 0, 200, 200), Err(Unread::Untimed));
            }
        }
    }

    #[test]
    fn only_the_title_s_reports_must_be_in_order() {
        let good = reports(200, 5_000);
        let window = |frames: [u64; WINDOW], presented| {
            let mut reports = good;
            for (r, frame) in reports[REPORTS - WINDOW..].iter_mut().zip(frames) {
                r.frame = frame;
            }
            gpu_busy(&reports, 0, presented, presented)
        };
        assert!(window([195, 197, 198, 200], 201).is_ok());
        for frames in [[200, 199, 198, 197], [197, 199, 198, 200], [197, 198, 198, 200], [200; 4], [201, 198, 199, 200]] {
            assert_eq!(window(frames, 201), Err(Unread::Disordered), "{frames:?}");
        }
        assert_eq!(window([197, 198, 199, 200], 199).unwrap().newest, 199);
        assert_eq!(window([197, 198, 199, u64::MAX], 200).unwrap().newest, 199);
        assert_eq!(gpu_busy(&good, 0, 100, 100), Err(Unread::Foreign));
        assert_eq!(window([199, rtss(1).frame, 198, 200], 200), Err(Unread::Disordered));
        assert_eq!(window([198, rtss(1).frame, 198, 200], 200), Err(Unread::Disordered));
    }

    #[test]
    fn a_foreign_tail_leaves_the_newest_title_report_and_its_age_intact() {
        let mut mixed = reports(200, 5_000);
        for (i, r) in mixed[REPORTS - WINDOW..].iter_mut().enumerate() {
            *r = rtss(i + 1);
        }
        assert_eq!(gpu_busy(&mixed, 0, 200, 200), Ok(Reading { busy: 20, newest: 196, behind: 4 }));
        assert_eq!(gpu_busy(&mixed, 0, 197 + STALE, 197 + STALE), Err(Unread::Stale(STALE + 1)));
        assert_eq!(gpu_busy(&mixed, 193, 200, 200), Err(Unread::Foreign));
        assert_eq!(gpu_busy(&std::array::from_fn(rtss), 0, 200, 200), Err(Unread::Foreign));
    }

    #[test]
    fn foreign_markers_cannot_hide_missing_or_reversed_title_times() {
        let mut mixed = reports(200, 5_000);
        mixed[REPORTS - 1] = rtss(1);
        let spoils: [fn(&mut FrameReport); 3] = [|r| r.gpu_active_us = 0, |r| r.gpu_end = 0, |r| r.gpu_start = 0];
        for spoil in spoils {
            for at in REPORTS - 1 - WINDOW..REPORTS - 1 {
                let mut bad = mixed;
                spoil(&mut bad[at]);
                assert_eq!(gpu_busy(&bad, 0, 200, 200), Err(Unread::Foreign));
            }
        }
        for back in [0, 1] {
            let mut bad = mixed;
            bad[REPORTS - 3].gpu_end = bad[REPORTS - 2].gpu_end + back;
            assert_eq!(gpu_busy(&bad, 0, 200, 200), Err(Unread::Foreign));
        }
    }

    #[test]
    fn with_an_overlay_the_sleep_is_paused_only_while_the_title_s_times_are_usable() {
        unsafe extern "C" fn latency(_: *mut c_void, results: *mut LatencyResult) -> i32 {
            let (newest, active) = TELLS.get();
            unsafe { (*results).frames = interleaved(newest, active) };
            0
        }
        let api = told(latency);
        let mut watch = Watch::new();
        let mut frame = |presented, active| {
            TELLS.set((presented - 1, active));
            watch.frame(&api, FREE, false, || Stamp { generation: 1, since: 0, presented })
        };
        let last = 200 + u64::from(CALM_FRAMES);
        assert!((201..last).all(|n| frame(n, 5_000).is_none()));
        assert_eq!(frame(last, 5_000), Some(Change::Begins));
        assert_eq!(frame(last + 1, 0), Some(Change::Ends(Keeps::Unread)));
        assert_eq!(watch.reading, Err(Unread::Foreign));
    }

    #[test]
    fn an_unknown_card_keeps_or_returns_the_sleep() {
        let mut s = CpuBound::new();
        assert!((0..2000).all(|_| s.frame(FREE, None, false).is_none()));
        assert_eq!(s.kept[Keeps::Unread as usize], 2000);
        assert_eq!(begun().frame(FREE, None, false), Some(Change::Ends(Keeps::Unread)));
    }

    #[test]
    fn cpu_bound_frames_drop_the_sleep_and_a_busy_card_returns_it() {
        let mut s = begun();
        assert_eq!(until(&mut s, FREE, 92, 1000), None);
        assert_eq!(until(&mut s, FREE, 96, 1000), Some((BUSY_FRAMES, Change::Ends(Keeps::GpuBusy))));
        assert_eq!(until(&mut s, FREE, 92, 1000), None);
        assert_eq!(until(&mut CpuBound::new(), FREE, 97, 2000), None);
    }

    #[test]
    fn the_frame_cap_ends_a_stretch_without_a_longer_wait_for_the_next() {
        let capped = Load { paced_us: 2_270, ..FREE };
        let mut s = CpuBound::new();
        for _ in 0..20 {
            assert_eq!(until(&mut s, FREE, 25, 40), Some((CALM_FRAMES, Change::Begins)));
            assert_eq!(s.frame(capped, Some(25), false), Some(Change::Ends(Keeps::Cap)));
            assert_eq!(s.need, CALM_FRAMES);
        }
        let mut s = begun();
        assert_eq!(s.frame(capped, Some(97), false), Some(Change::Ends(Keeps::GpuBusy)));
        assert_eq!(s.need, 2 * CALM_FRAMES);
        let mut s = begun();
        assert!(s.frame(Load { gpu_wait_us: 2_000, ..FREE }, Some(25), false).is_some());
        assert_eq!(s.need, 2 * CALM_FRAMES);
    }

    #[test]
    fn generation_or_a_limit_returns_the_sleep_without_a_penalty() {
        let mut s = CpuBound::new();
        assert!((0..1000).all(|_| s.frame(FREE, Some(40), true).is_none()));
        assert_eq!(until(&mut s, FREE, 40, 40), Some((CALM_FRAMES, Change::Begins)));
        assert_eq!(s.frame(FREE, Some(40), true), Some(Change::Ends(Keeps::Pacing)));
        assert_eq!(s.need, CALM_FRAMES);
    }

    #[test]
    fn a_scene_at_the_edge_of_both_limits_switches_ever_less() {
        let mut s = CpuBound::new();
        let mut switches = 0;
        for _ in 0..10_000 {
            let busy = if s.without.is_some() { 97 } else { 70 };
            switches += u32::from(s.frame(FREE, Some(busy), false).is_some());
        }
        assert_eq!(s.need, CALM_MOST);
        assert!(switches < 160, "{switches}");
        assert!(until(&mut s, FREE, 50, 2 * CALM_MOST).is_some() || s.without.is_some());
        until(&mut s, FREE, 50, SHORT_STRETCH + 1);
        assert_eq!(s.need, CALM_FRAMES);
    }

    #[test]
    fn a_busy_card_has_to_last_but_a_wait_does_not() {
        let mut s = begun();
        for _ in 0..50 {
            assert_eq!(until(&mut s, FREE, 99, BUSY_FRAMES - 1), None);
            assert_eq!(until(&mut s, FREE, 95, 1), None);
        }
        assert_eq!(s.need, CALM_FRAMES);
        assert_eq!(until(&mut s, FREE, 99, BUSY_FRAMES), Some((BUSY_FRAMES, Change::Ends(Keeps::GpuBusy))));
        let blocked = Load { present_us: 20_000, ..FREE };
        for (load, busy, held, why) in [
            (Load { gpu_wait_us: 2_000, ..FREE }, Some(99), false, Keeps::GpuBusy),
            (Load { gpu_wait_us: 2_000, ..FREE }, Some(80), false, Keeps::GpuWait),
            (blocked, Some(99), false, Keeps::GpuBusy),
            (blocked, Some(80), false, Keeps::Present),
            (Load { paced_us: 2_000, ..FREE }, Some(80), false, Keeps::Cap),
            (FREE, Some(99), true, Keeps::Pacing),
            (FREE, None, false, Keeps::Unread),
        ] {
            assert_eq!(begun().frame(load, busy, held), Some(Change::Ends(why)));
        }
    }

    #[test]
    fn a_longer_wait_eases_unless_the_card_stays_busy() {
        let most = || CpuBound { need: CALM_MOST, ..CpuBound::new() };
        let mut s = most();
        assert_eq!(until(&mut s, FREE, 98, 5_000), None);
        assert!((0..5_000).all(|_| s.frame(FREE, None, false).is_none()));
        assert_eq!(until(&mut s, Load { gpu_wait_us: 2_000, ..FREE }, 50, 5_000), None);
        assert_eq!(until(&mut s, Load { paced_us: 2_000, ..FREE }, 50, 5_000), None);
        assert_eq!(s.need, CALM_MOST);
        let mut s = most();
        let begins = (1..=1_000).find(|n| s.frame(FREE, Some(if n % 40 == 0 { 90 } else { 82 }), false).is_some());
        assert!(begins.is_some_and(|n| n <= 2 * EASE_FRAMES + 2 * 40), "{begins:?}");
    }

    #[test]
    fn a_card_the_sleep_holds_under_its_limit_does_not_switch_back_and_forth() {
        let mut s = CpuBound::new();
        let mut changes = Vec::new();
        for n in 0..20_000 {
            let busy = match n % 100 {
                _ if s.without.is_some() => 98,
                0..40 => 86,
                _ => 92,
            };
            changes.extend(s.frame(FREE, Some(busy), false));
        }
        assert_eq!(changes, [Change::Begins, Change::Ends(Keeps::GpuBusy)]);
        assert_eq!(s.need, 2 * CALM_FRAMES);
    }

    fn played(images: u32, of: impl Fn(u32, bool) -> (Load, u64)) -> (CpuBound, Vec<(u32, Change)>, u32) {
        played_from(CpuBound::new(), images, of)
    }

    fn played_from(mut s: CpuBound, images: u32, of: impl Fn(u32, bool) -> (Load, u64)) -> (CpuBound, Vec<(u32, Change)>, u32) {
        let (mut changes, mut asleep) = (Vec::new(), 0);
        for n in 0..images {
            let sleeps = s.without.is_none();
            asleep += u32::from(sleeps);
            let (load, busy) = of(n, sleeps);
            changes.extend(s.frame(load, Some(busy), false).map(|change| (n, change)));
        }
        (s, changes, asleep)
    }

    const TIMED: Load = Load { frame_us: 16_800, slept_us: 7_000, ..FREE };

    #[test]
    fn a_card_the_sleep_leaves_idle_goes_without_it_most_of_the_time() {
        let awake = (Load { frame_us: 14_700, ..FREE }, 98);
        let (s, changes, asleep) = played(20_000, |_, sleeps| if sleeps { (TIMED, 89) } else { awake });
        assert!(asleep < 800, "{asleep}");
        assert_eq!(s.cost.rests, 7);
        assert_eq!(changes.len(), 13, "{changes:?}");
        for pair in changes.chunks(2) {
            assert_eq!(pair[0].1, Change::Rests(1_848), "{pair:?}");
            assert!(pair.get(1).is_none_or(|end| end.1 == Change::Ends(Keeps::GpuBusy)), "{pair:?}");
        }
        let uneven = |n: u32, sleeps| if sleeps { (TIMED, if n % 100 < 40 { 85 } else { 92 }) } else { awake };
        let (s, _, asleep) = played(20_000, uneven);
        assert!(asleep < 1_000 && s.cost.rests == 7, "{asleep} {}", s.cost.rests);
    }

    #[test]
    fn a_card_the_sleep_keeps_busy_or_a_limit_that_is_held_keeps_the_sleep() {
        assert_eq!(played(20_000, |_, _| (TIMED, 95)).1, []);
        let (_, changes, _) = played(5_000, |n, sleeps| {
            let paced_us = if n % 3 == 0 { 2_000 } else { 0 };
            (Load { frame_us: 16_667, limit_us: 16_667, paced_us, ..TIMED }, if sleeps { 70 } else { 72 })
        });
        assert_eq!(changes, []);
    }

    #[test]
    fn a_card_idle_for_another_reason_than_the_sleep_keeps_it() {
        let (_, changes, _) = played(20_000, |_, _| (Load { slept_us: 300, ..TIMED }, 89));
        assert_eq!(changes, []);
    }

    #[test]
    fn a_rest_ends_at_once_for_generation_or_an_unknown_card() {
        for (busy, held, why) in [(Some(98), true, Keeps::Pacing), (None, false, Keeps::Unread)] {
            let mut s = CpuBound::new();
            assert!(matches!(until(&mut s, TIMED, 89, 200), Some((96, Change::Rests(1_848)))));
            assert_eq!(until(&mut s, TIMED, 99, 300), None);
            assert_eq!(s.cost.left(), 300);
            assert_eq!(s.frame(TIMED, busy, held), Some(Change::Ends(why)));
            assert_eq!(s.cost.left(), 0);
        }
    }

    #[test]
    fn a_screen_the_sleep_was_waiting_for_gets_it_back_and_is_seldom_asked_again() {
        let (s, _, asleep) = played(30_000, |_, sleeps| {
            (Load { frame_us: 16_667, present_us: if sleeps { 400 } else { 9_000 }, ..TIMED }, 89)
        });
        assert!(s.cost.rests <= 9, "{}", s.cost.rests);
        assert!(asleep > 29_000, "{asleep}");
    }

    const LIMIT_US: u64 = 16_667;
    const LIMITED: Load = Load { frame_us: LIMIT_US, limit_us: LIMIT_US, ..FREE };

    fn left() -> CpuBound {
        let mut s = CpuBound::left_to_ours(true);
        assert_eq!(until(&mut s, FREE, 99, 40), Some((CALM_FRAMES, Change::Begins)));
        s
    }

    #[test]
    fn left_to_the_engine_s_wait_only_a_limit_or_generation_brings_the_sleep_back() {
        for (load, busy) in [
            (FREE, Some(99)),
            (FREE, None),
            (Load { gpu_wait_us: 9_000, useful_us: 9_000, slept_us: 9_000, ..FREE }, Some(99)),
            (Load { paced_us: 9_000, ..FREE }, Some(60)),
            (Load { paced_us: 9_000, capped: false, ..LIMITED }, Some(60)),
        ] {
            let mut s = left();
            assert!((0..2_000).all(|_| s.frame(load, busy, false).is_none()), "{load:?}");
        }
        assert_eq!(left().frame(FREE, None, true), Some(Change::Ends(Keeps::Pacing)));
        let blocked = Load { present_us: 9_000, ..FREE };
        assert_eq!(until(&mut left(), blocked, 60, 8), Some((3, Change::Ends(Keeps::Present))));
        let mut s = left();
        assert_eq!(s.frame(Load { paced_us: 20_000, ..LIMITED }, Some(60), false), None, "one image that waited says nothing");
        let held = until(&mut left(), Load { paced_us: 4_000, ..LIMITED }, 60, 40);
        assert!(matches!(held, Some((8..=16, Change::Ends(Keeps::Cap)))), "{held:?}");
    }

    #[test]
    fn a_scene_near_its_limit_has_one_wait_and_keeps_it() {
        use super::super::worth::Rate;
        const SLEEP_COSTS_US: u64 = 1_200;
        let scene = |work_us: u64| {
            let rate = std::cell::RefCell::new(Rate::new());
            let (_, changes, asleep) = played_from(CpuBound::left_to_ours(true), 6_000, |n, sleeps| {
                let uneven = [0, 700, 300, 1_100, 200, 900][n as usize % 6];
                let work_us = work_us - 533 + uneven + if sleeps { SLEEP_COSTS_US } else { 0 };
                let frame_us = work_us.max(LIMIT_US);
                let capped = rate.borrow_mut().reaches(frame_us, LIMIT_US);
                (Load { frame_us, paced_us: frame_us - work_us, capped, ..LIMITED }, 70)
            });
            (changes.into_iter().map(|(_, change)| change).collect::<Vec<_>>(), asleep)
        };
        for work_us in [18_500, 17_000, 16_600, 16_000, 15_400] {
            let (changes, asleep) = scene(work_us);
            assert_eq!(changes, [Change::Begins], "{work_us} us of work");
            assert!(asleep < 200, "{work_us} us of work: {asleep}");
        }
        for work_us in [14_400, 13_500, 9_000] {
            let (changes, asleep) = scene(work_us);
            assert_eq!(changes, [], "{work_us} us of work");
            assert_eq!(asleep, 6_000);
        }
    }

    #[test]
    fn a_screen_that_only_the_sleep_does_not_wait_for_is_seldom_asked_again() {
        let (_, changes, asleep) = played_from(CpuBound::left_to_ours(true), 30_000, |_, sleeps| {
            (Load { present_us: if sleeps { 400 } else { 9_000 }, ..FREE }, 70)
        });
        assert!(changes.len() <= 28 && asleep > 29_900, "{} changes, {asleep} with the sleep", changes.len());
    }

    struct Screen {
        ahead: usize,
        read: bool,
        between: bool,
        now: u64,
        images: VecDeque<(u64, u64)>,
    }

    impl Screen {
        const CARD_US: u64 = 9_000;

        fn step(&mut self, draws_us: u64, refresh_us: u64, sleeps: bool) -> Load {
            if !self.between {
                return self.image(draws_us, refresh_us, sleeps);
            }
            let middle = self.image(draws_us / 2, refresh_us, sleeps);
            let own = self.image(draws_us - draws_us / 2, refresh_us, sleeps);
            Load { frame_us: middle.frame_us + own.frame_us, between: true, ..own }
        }

        fn image(&mut self, draws_us: u64, refresh_us: u64, sleeps: bool) -> Load {
            let last = self.images.back().map_or(0, |&(_, shown)| shown);
            let called = (self.now + draws_us).max(if sleeps { last } else { 0 });
            let waits = |now: u64, images: &VecDeque<(u64, u64)>| images.iter().filter(|&&(_, shown)| shown > now).count();
            let mut now = called;
            while waits(now, &self.images) >= self.ahead {
                now = self.images.iter().map(|&(_, shown)| shown).filter(|&shown| shown > now).min().unwrap();
            }
            let queued = 1 + waits(now, &self.images) as u32;
            let on_card = self.images.iter().filter(|&&(done, _)| done > now).count() as u64;
            let done = called + Self::CARD_US;
            self.images.push_back((done, done.max(last + 1).div_ceil(refresh_us) * refresh_us));
            if self.images.len() > 8 {
                self.images.pop_front();
            }
            let frame_us = now - self.now;
            self.now = now;
            let queued = self.read.then(|| crate::presentation::lead::waiting_of(queued, on_card));
            Load { frame_us, present_us: 300 + now - called, queued, ..FREE }
        }
    }

    fn on_a_screen(steps_a_second: u64, refresh_us: u64, ahead: usize, read: bool, between: bool) -> (Vec<(u32, Change)>, u32) {
        let screen = std::cell::RefCell::new(Screen { ahead, read, between, now: 0, images: VecDeque::new() });
        let (_, changes, asleep) = played_from(CpuBound::left_to_ours(true), 30_000, |n, sleeps| {
            let uneven = [0, 700, 300, 1_100, 200, 900][n as usize % 6];
            (screen.borrow_mut().step(1_000_000 / steps_a_second - 533 + uneven, refresh_us, sleeps), 90)
        });
        (changes, asleep)
    }

    #[test]
    fn a_screen_that_keeps_finished_images_waiting_gets_the_sleep_back_and_is_seldom_asked_again() {
        const HZ_60: u64 = 16_667;
        for (images_a_second, ahead, read, soon) in [(75, 3, true, 60), (62, 3, true, 120), (75, 2, true, 60), (75, 3, false, 60)] {
            let (changes, asleep) = on_a_screen(images_a_second, HZ_60, ahead, read, false);
            let name = format!("{images_a_second} a second, {ahead} ahead, read: {read}; {asleep} with the sleep, {changes:?}");
            assert_eq!(changes[0], (CALM_FRAMES - 1, Change::Begins), "{name}");
            assert!(changes[1].0 < CALM_FRAMES + soon && changes[1].1 == Change::Ends(Keeps::Screen), "{name}");
            assert!(changes.len() <= 20 && asleep > 28_800, "{name}");
            let left: Vec<u32> = changes.iter().filter(|(_, change)| *change == Change::Begins).map(|&(at, _)| at).collect();
            let back = changes.iter().filter(|(_, change)| *change != Change::Begins).map(|&(at, _)| at);
            let rests: Vec<u32> = back.zip(&left[1..]).map(|(at, left)| left - at).collect();
            let near = |(rest, expected): (&u32, u32)| (expected..expected + 4).contains(rest);
            assert!(rests.iter().zip([600, 1_200, 2_400, REST_MOST, REST_MOST]).all(near) && rests.len() > 5, "{name}");
        }
    }

    #[test]
    fn a_screen_that_held_images_once_is_forgotten_after_a_long_time_without_the_sleep() {
        let held = Load { queued: Some(3), ..FREE };
        let free = Load { queued: Some(0), ..FREE };
        let rest = |s: &mut CpuBound| {
            assert!(matches!(until(s, held, 90, 40), Some((_, Change::Ends(Keeps::Screen)))));
            until(s, free, 90, 10_000).map(|(images, _)| images)
        };
        let mut s = left();
        assert_eq!([rest(&mut s), rest(&mut s)], [Some(600), Some(1_200)]);
        assert_eq!(until(&mut s, free, 90, REST_MOST), None);
        assert_eq!(rest(&mut s), Some(600));
    }

    #[test]
    fn what_a_menu_tells_is_asked_as_seldom_as_before_and_ends_with_the_menu() {
        let held = Load { queued: Some(3), ..FREE };
        let blocked = Load { present_us: 9_000, ..FREE };
        let capped = Load { paced_us: 4_000, ..LIMITED };
        let free = Load { queued: Some(0), ..FREE };
        let brought_back = |s: &mut CpuBound, load: Load, why: Keeps| {
            assert!(matches!(until(s, load, 90, 40), Some((_, Change::Ends(ended))) if ended == why), "{why:?}");
        };
        for (menu, why, rests) in [
            (held, Keeps::Screen, [REST_MOST; 4]),
            (blocked, Keeps::Present, [64, 128, 256, 512]),
            (capped, Keeps::Cap, [64, 128, 256, 512]),
        ] {
            let mut s = left();
            s.world(false);
            for rest in rests {
                brought_back(&mut s, menu, why);
                let left = until(&mut s, free, 90, 2 * REST_MOST);
                let near = matches!(left, Some((images, Change::Begins)) if images.abs_diff(rest) < 8);
                assert!(near, "{why:?}, {rest}: {left:?}");
            }
            brought_back(&mut s, menu, why);
            s.world(true);
            let left = until(&mut s, free, 90, 2 * REST_MOST);
            let soon = matches!(left, Some((images, Change::Begins)) if images < CALM_FRAMES + 8);
            assert!(soon, "{why:?}: {left:?}");
        }
        let mut s = left();
        brought_back(&mut s, held, Keeps::Screen);
        s.world(false);
        assert_eq!(until(&mut s, free, 90, 100), None);
        s.world(true);
        assert_eq!(until(&mut s, free, 90, REST_MOST), Some((500, Change::Begins)), "a menu that tells nothing changes nothing");
    }

    #[test]
    fn a_screen_that_takes_each_image_leaves_the_wait_to_the_engine() {
        for (images_a_second, refresh_us) in [(62, 6_944), (100, 6_944), (58, 16_667), (62, 13_333)] {
            for read in [true, false] {
                let (changes, asleep) = on_a_screen(images_a_second, refresh_us, 3, read, false);
                assert_eq!(changes, [(CALM_FRAMES - 1, Change::Begins)], "{images_a_second} a second, a refresh of {refresh_us} us");
                assert_eq!(asleep, CALM_FRAMES);
            }
        }
    }

    #[test]
    fn a_screen_is_judged_by_both_images_of_a_step() {
        for (steps_a_second, refresh_us, slow) in [(38, 16_667, true), (45, 13_333, true), (29, 16_667, false), (28, 6_944, false)] {
            for read in [true, false] {
                let (changes, _) = on_a_screen(steps_a_second, refresh_us, 3, read, true);
                let name = format!("{steps_a_second} steps a second, a refresh of {refresh_us} us, read: {read}; {changes:?}");
                assert_eq!(changes[0], (CALM_FRAMES - 1, Change::Begins), "{name}");
                let back = changes.get(1).map(|(_, change)| *change);
                assert_eq!(back, slow.then_some(Change::Ends(Keeps::Screen)), "{name}");
            }
        }
    }

    const STEP_US: u64 = 33_500;

    fn with_an_image_between(seen_after_us: u64, called_before_us: u64, known: bool) -> Vec<(u32, Change)> {
        let of = |half_steps: &u64| half_steps * STEP_US / 2;
        let queued = 1 + (1..=8).filter(|n| of(n) < called_before_us + seen_after_us).count() as u32;
        let on_card = |odd: u64| (1..=8).filter(|n| n % 2 == odd && of(n) < called_before_us).count() as u64;
        let queued = crate::presentation::lead::waiting_of(queued, on_card(0) + if known { on_card(1) } else { 0 });
        let load = Load { queued: Some(queued), between: known, ..FREE };
        played_from(CpuBound::left_to_ours(true), 30_000, |_, _| (load, 90)).1
    }

    #[test]
    fn an_image_between_two_of_the_title_s_is_not_one_the_screen_keeps_waiting() {
        for (seen_after_us, called_before_us) in
            [7_000, 14_000, 18_000, 22_000].into_iter().flat_map(|seen| [38_000, 31_000, 18_000].map(|called| (seen, called)))
        {
            let changes = with_an_image_between(seen_after_us, called_before_us, true);
            assert_eq!(changes, [(CALM_FRAMES - 1, Change::Begins)], "seen {seen_after_us} us after, called {called_before_us} us before");
        }
        for (seen_after_us, called_before_us) in [(18_000, 31_000), (22_000, 38_000)] {
            let changes = with_an_image_between(seen_after_us, called_before_us, false);
            assert_eq!(changes, [], "the driver kept its sleep: seen {seen_after_us} us after, called {called_before_us} us before");
        }
    }

    #[test]
    fn with_an_image_between_a_long_present_alone_leaves_the_wait_to_the_engine() {
        let changes = |between: bool, present_us: &dyn Fn(u32) -> u64| {
            let of = |n: u32, sleeps: bool| (Load { present_us: if sleeps { 300 } else { present_us(n) }, between, ..FREE }, 90);
            played_from(CpuBound::left_to_ours(true), 2_000, of).1
        };
        let one_long = |n: u32| if n % 300 == 299 { 20_400 } else { 300 };
        assert_eq!(changes(true, &one_long), [(CALM_FRAMES - 1, Change::Begins)]);
        assert_eq!(changes(false, &one_long)[1], (299, Change::Ends(Keeps::Present)));
        assert_eq!(changes(true, &|_| 9_000)[..2].iter().map(|&(_, change)| change).collect::<Vec<_>>(), [Change::Begins, Change::Ends(Keeps::Present)]);
    }

    #[test]
    fn a_screen_that_keeps_a_whole_step_waiting_gets_the_sleep_back_with_an_image_between_too() {
        let mut s = left();
        assert!(matches!(until(&mut s, Load { queued: Some(3), between: true, ..FREE }, 90, 40), Some((_, Change::Ends(Keeps::Screen)))));
        let mut s = left();
        assert_eq!(until(&mut s, Load { queued: Some(2), between: true, ..FREE }, 90, 4_000), None);
    }

    #[test]
    fn each_side_starts_anew_when_the_sleep_is_left_or_taken_back() {
        let mut w = Watch::new();
        assert!(!w.leave_it(false) && w.leave_it(true) && !w.leave_it(true));
        assert_eq!(until(&mut w.bound, FREE, 99, 40), Some((CALM_FRAMES, Change::Begins)));
        w.reset(5, 9);
        assert!(w.bound.own && w.bound.without.is_none(), "a new mode for the driver keeps the side");
        assert_eq!(until(&mut w.bound, FREE, 99, 40), Some((CALM_FRAMES, Change::Begins)));
        assert!(w.leave_it(false));
        assert_eq!(until(&mut w.bound, FREE, 99, 2_000), None, "a busy card keeps the driver's sleep, as before");
    }

    #[test]
    fn reports_are_read_at_every_fourth_frame_and_at_once_after_a_reset() {
        let mut w = Watch::new();
        let due: Vec<bool> = (0..9).map(|_| w.due()).collect();
        assert_eq!(due, [true, false, false, false, true, false, false, false, true]);
        w.reading = Ok(Reading { busy: 10, newest: 70, behind: 1 });
        w.reset(3, 77);
        assert!(w.due());
        assert_eq!((w.generation, w.reading, w.since, w.changed), (3, Err(Unread::Not), 77, 77));
    }

    struct Route {
        w: Watch,
        presented: u64,
    }

    impl Route {
        fn new() -> Self {
            REPORTED.with_borrow_mut(VecDeque::clear);
            Self { w: Watch::new(), presented: 0 }
        }

        fn drive(&mut self, frames: u64, of: impl Fn(u64) -> (u32, u32)) -> Vec<(u64, Change)> {
            unsafe extern "C" fn latency(_: *mut c_void, results: *mut LatencyResult) -> i32 {
                REPORTED.with_borrow(|reported| {
                    for (i, r) in reported.iter().enumerate() {
                        unsafe { (*results).frames[REPORTS - reported.len() + i] = *r };
                    }
                });
                0
            }
            let api = told(latency);
            let mut changes = Vec::new();
            for n in 1..=frames {
                self.presented += 1;
                let presented = self.presented;
                let stamp = || Stamp { generation: 1, since: 0, presented };
                changes.extend(self.w.frame(&api, FREE, false, stamp).map(|change| (n, change)));
                let (gpu_frame_us, gpu_active_us) = of(n);
                let gpu_end = 1_000_000 + presented * 25_000;
                REPORTED.with_borrow_mut(|reported| {
                    if reported.len() == REPORTS {
                        reported.pop_front();
                    }
                    reported.push_back(FrameReport {
                        frame: presented,
                        gpu_start: gpu_end - 24_500,
                        gpu_end,
                        gpu_active_us,
                        gpu_frame_us,
                        ..FrameReport::ZERO
                    });
                });
            }
            changes
        }
    }

    const CARD: (u32, u32) = (20_000, 19_600);
    const PROCESSOR: (u32, u32) = (25_000, 20_500);

    fn jitter(every: u64) -> impl Fn(u64) -> (u32, u32) {
        move |n| match (n % every, n % 2) {
            (0..4, _) => (20_700, 20_500),
            (_, 0) => (22_000, 18_000),
            _ => (28_000, 22_000),
        }
    }

    #[test]
    fn each_image_counts_on_the_side_it_was_made_on() {
        let mut watch = Watch::new();
        let report = |frame: u64, us: u64| FrameReport { frame, simulation_start: 1_000, gpu_end: 1_000 + us, ..FrameReport::ZERO };
        let mut told = |changed: u64, without: Option<u32>, reports: &[FrameReport]| {
            (watch.changed, watch.bound.without) = (changed, without);
            watch.results.frames.fill(FrameReport::ZERO);
            watch.results.frames[..reports.len()].copy_from_slice(reports);
            let after = std::mem::replace(&mut watch.seen, reports.iter().map(|r| r.frame).filter(|&n| n < 1_000).max().unwrap());
            watch.follow(after);
            watch.courses.map(|c| (c.images, c.us))
        };
        assert_eq!(told(0, None, &[report(10, 20_000), report(11, 22_000), report(5_000, 90_000)]), [(2, 42_000), (0, 0)]);
        let across = [report(11, 22_000), report(12, 24_000), report(13, 50_000), report(16, 50_000), report(17, 30_000)];
        assert_eq!(told(12, Some(5), &across), [(3, 66_000), (1, 30_000)]);
        assert_eq!(told(12, Some(9), &[report(18, 32_000), FrameReport { simulation_start: 0, ..report(19, 1) }]), [(3, 66_000), (2, 62_000)]);
        assert_eq!(watch.courses.map(Course::said), ["22.0 ms (3 images)", "31.0 ms (2 images)"]);
        assert_eq!(Course::NONE.said(), "none");
    }

    #[test]
    fn a_cpu_bound_route_with_short_busy_spikes_stays_without_the_sleep() {
        for every in [40, 90, 171] {
            let mut r = Route::new();
            let begins = r.drive(200, jitter(every));
            assert!(matches!(begins[..], [(n, Change::Begins)] if n <= 100), "{begins:?}");
            assert_eq!(r.drive(10_000, jitter(every)), []);
            assert_eq!(r.w.bound.need, CALM_FRAMES);
        }
    }

    #[test]
    fn a_burst_of_under_half_a_second_does_not_return_the_sleep() {
        for every in [97, 98, 99, 100] {
            let mut r = Route::new();
            r.drive(200, |_| PROCESSOR);
            let mut most = 0;
            for _ in 0..40 {
                assert_eq!(r.drive(18, |_| CARD), []);
                most = most.max(r.w.reading.unwrap().busy);
                assert_eq!(r.drive(every - 18, |_| PROCESSOR), []);
            }
            assert!(most >= BUSY_PERCENT[1], "{most}");
        }
    }

    #[test]
    fn a_card_at_its_limit_has_the_sleep_back_within_a_second_and_keeps_it() {
        let mut r = Route::new();
        assert_eq!(r.drive(5_000, |_| CARD), []);
        assert!(matches!(r.drive(400, |_| PROCESSOR)[..], [(_, Change::Begins)]));
        let ends = r.drive(5_000, |_| CARD);
        assert!(matches!(ends[..], [(n, Change::Ends(Keeps::GpuBusy))] if (16..=40).contains(&n)), "{ends:?}");
    }

    #[test]
    fn one_long_frame_never_takes_the_sleep_from_a_card_at_its_limit() {
        for at in 0..4 {
            let hitches = |n: u64| if n % 101 == at { (200_000, 19_600) } else { CARD };
            assert_eq!(Route::new().drive(5_000, hitches), []);
        }
    }

    #[test]
    fn a_route_back_from_the_card_to_the_processor_is_not_held_back() {
        let mut r = Route::new();
        r.drive(400, |_| PROCESSOR);
        for _ in 0..8 {
            r.drive(60, |_| CARD);
            r.drive(CALM_MOST.into(), |_| PROCESSOR);
        }
        r.drive(500, |_| CARD);
        assert!(r.w.bound.without.is_none());
        assert_eq!(r.w.bound.need, CALM_MOST);
        let begins = r.drive(600, jitter(90));
        assert!(matches!(begins[..], [(n, Change::Begins)] if n <= 300), "{begins:?}");
        r.drive(SHORT_STRETCH.into(), jitter(90));
        assert_eq!(r.w.bound.need, CALM_FRAMES);
        r.drive(500, |_| CARD);
        let begins = r.drive(600, |_| PROCESSOR);
        assert!(matches!(begins[..], [(n, Change::Begins)] if n <= 60), "{begins:?}");
    }
}

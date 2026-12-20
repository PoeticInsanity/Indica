// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::Instant;

use super::{Api, Calls, FrameReport, LatencyResult, make_version};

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
    *POLICY.get_or_init(|| {
        let policy = parse_cpu_sleep(&std::env::var("COROQ_REFLEX_CPU_SLEEP").unwrap_or_default());
        tracing::info!(
            ?policy,
            "Reflex: the driver's sleep while the processor limits the frame rate (COROQ_REFLEX_CPU_SLEEP: auto pauses \
             the low latency mode through NVAPI while the card has idle time, always keeps it, never pauses it)"
        );
        policy
    })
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
    Untimed,
}

pub(super) const STALE: u64 = 32;

pub(super) const WINDOW: usize = 4;

pub(super) fn gpu_busy(reports: &[FrameReport; REPORTS], since: u64, presented: u64) -> Result<Reading, Unread> {
    let newest = &reports[REPORTS - WINDOW..];
    if newest.iter().any(|r| r.frame <= since) {
        return Err(Unread::Few);
    }
    if newest.windows(2).any(|pair| pair[0].frame >= pair[1].frame) || newest.iter().any(|r| r.frame > presented) {
        return Err(Unread::Disordered);
    }
    let untimed =
        |r: &FrameReport| r.gpu_start == 0 || r.gpu_end <= r.gpu_start || r.gpu_active_us == 0 || r.gpu_frame_us == 0;
    if newest.iter().any(untimed) {
        return Err(Unread::Untimed);
    }
    let sum = |of: fn(&FrameReport) -> u32| newest.iter().map(|r| u64::from(of(r))).sum::<u64>();
    let busy = sum(|r| r.gpu_active_us) * 100 / sum(|r| r.gpu_frame_us);
    Reading { busy: busy.min(100), newest: newest[WINDOW - 1].frame, behind: 0 }.at(presented)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Keeps {
    Pacing = 0,
    Unread = 1,
    GpuBusy = 2,
    GpuWait = 3,
    Present = 4,
    Cap = 5,
}

impl Keeps {
    const fn card(self) -> bool {
        !matches!(self, Self::Pacing | Self::Cap)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Begins,
    Ends(Keeps),
}

pub(super) struct CpuBound {
    presents: [u64; WINDOW],
    at: usize,
    calm: u32,
    pub(super) need: u32,
    pub(super) without: Option<u32>,
    pub(super) kept: [u32; 6],
}

pub(super) const CALM_FRAMES: u32 = 16;
pub(super) const SHORT_STRETCH: u32 = 240;
pub(super) const CALM_MOST: u32 = 512;
const BUSY_PERCENT: [u64; 2] = [88, 96];
const WAIT_US: [u64; 2] = [500, 2_000];
const PRESENT_US: [u64; 2] = [2_000, 5_000];

impl CpuBound {
    pub(super) const fn new() -> Self {
        Self { presents: [0; WINDOW], at: 0, calm: 0, need: CALM_FRAMES, without: None, kept: [0; 6] }
    }

    pub(super) fn present_us(&self) -> u64 {
        self.presents.iter().sum::<u64>() / WINDOW as u64
    }

    fn keeps(&self, load: Load, busy: Option<u64>, held: bool) -> Option<Keeps> {
        let level = usize::from(self.without.is_some());
        if held {
            return Some(Keeps::Pacing);
        }
        let Some(busy) = busy else { return Some(Keeps::Unread) };
        [
            (busy >= BUSY_PERCENT[level], Keeps::GpuBusy),
            (load.gpu_wait_us >= WAIT_US[level], Keeps::GpuWait),
            (self.present_us() >= PRESENT_US[level], Keeps::Present),
            (load.paced_us >= WAIT_US[level], Keeps::Cap),
        ]
        .into_iter()
        .find_map(|(over, why)| over.then_some(why))
    }

    pub(super) fn frame(&mut self, load: Load, busy: Option<u64>, held: bool) -> Option<Change> {
        self.presents[self.at] = load.present_us;
        self.at = (self.at + 1) % WINDOW;
        let keeps = self.keeps(load, busy, held);
        if let Some(why) = keeps {
            self.kept[why as usize] += 1;
        }
        let Some(frames) = self.without else {
            self.calm = if keeps.is_none() { self.calm + 1 } else { 0 };
            if self.calm < self.need {
                return None;
            }
            self.calm = 0;
            self.without = Some(0);
            return Some(Change::Begins);
        };
        let Some(why) = keeps else {
            let frames = frames.saturating_add(1);
            self.without = Some(frames);
            if frames >= SHORT_STRETCH {
                self.need = CALM_FRAMES;
            }
            return None;
        };
        if why.card() && frames < SHORT_STRETCH {
            self.need = (self.need * 2).min(CALM_MOST);
        }
        self.without = None;
        Some(Change::Ends(why))
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Stamp {
    pub(super) generation: u64,
    pub(super) since: u64,
    pub(super) presented: u64,
}

pub(super) struct Watch {
    pub(super) generation: u64,
    pub(super) bound: CpuBound,
    pub(super) reading: Result<Reading, Unread>,
    seen: u64,
    next: usize,
    since: u64,
    pub(super) readings: u64,
    pub(super) usable: u64,
    pub(super) busy_sum: u64,
    pub(super) read_us: u64,
    pub(super) read_longest_us: u64,
    results: LatencyResult,
}

impl Watch {
    pub(super) const fn new() -> Self {
        Self {
            generation: 0,
            bound: CpuBound::new(),
            reading: Err(Unread::Not),
            seen: 0,
            next: 0,
            since: 0,
            readings: 0,
            usable: 0,
            busy_sum: 0,
            read_us: 0,
            read_longest_us: 0,
            results: LatencyResult::ZERO,
        }
    }

    pub(super) fn reset(&mut self, generation: u64, since: u64) {
        self.generation = generation;
        self.bound = CpuBound::new();
        self.reading = Err(Unread::Not);
        self.seen = 0;
        self.next = 0;
        self.since = self.since.max(since);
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
        self.bound.frame(load, self.reading.ok().map(|r| r.busy), held)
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
        self.reading = if status == 0 { gpu_busy(&self.results.frames, self.since, presented) } else { Err(Unread::Refused(status)) };
        let Ok(reading) = self.reading else { return };
        if reading.newest <= self.seen && self.bound.without.is_none() {
            self.reading = Err(Unread::Frozen(reading.newest));
            return;
        }
        self.seen = self.seen.max(reading.newest);
        self.usable += 1;
        self.busy_sum += reading.busy;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Load = Load { gpu_wait_us: 0, present_us: 400, paced_us: 0 };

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
        assert_eq!(gpu_busy(&reports(200, 8_750), 0, 203), Ok(Reading { busy: 35, newest: 200, behind: 3 }));
        assert_eq!(gpu_busy(&reports(200, 24_250), 0, 200), Ok(Reading { busy: 97, newest: 200, behind: 0 }));
        assert_eq!(gpu_busy(&reports(200, 40_000), 0, 200).map(|r| r.busy), Ok(100));
        let mut mixed = reports(200, 25_000);
        for (r, frame) in mixed[REPORTS - WINDOW..].iter_mut().zip([10_000, 10_000, 10_000, 70_000]) {
            (r.gpu_active_us, r.gpu_frame_us) = (5_000, frame);
        }
        assert_eq!(gpu_busy(&mixed, 0, 200).map(|r| r.busy), Ok(20));
    }

    #[test]
    fn reports_that_say_nothing_sure_give_no_busy_share() {
        let good = reports(200, 5_000);
        assert_eq!(gpu_busy(&[FrameReport::ZERO; REPORTS], 0, 200), Err(Unread::Few));
        assert!(gpu_busy(&good, 0, 200 + STALE).is_ok());
        assert_eq!(gpu_busy(&good, 0, 201 + STALE), Err(Unread::Stale(STALE + 1)));
        assert_eq!(gpu_busy(&good, 197, 201), Err(Unread::Few));
        assert!(gpu_busy(&good, 196, 201).is_ok());
        let spoils: [fn(&mut FrameReport); 4] =
            [|r| r.gpu_start = 0, |r| r.gpu_active_us = 0, |r| r.gpu_frame_us = 0, |r| r.gpu_end = r.gpu_start];
        for spoil in spoils {
            for at in REPORTS - WINDOW..REPORTS {
                let mut bad = good;
                spoil(&mut bad[at]);
                assert_eq!(gpu_busy(&bad, 0, 200), Err(Unread::Untimed));
            }
        }
        assert_eq!(gpu_busy(&good, 0, 100), Err(Unread::Disordered));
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
        assert_eq!(until(&mut s, FREE, 96, 1000), Some((1, Change::Ends(Keeps::GpuBusy))));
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
        assert!(switches < 60, "{switches}");
    }

    #[test]
    fn reports_are_read_at_every_fourth_frame_and_at_once_after_a_reset() {
        let mut w = Watch::new();
        let due: Vec<bool> = (0..9).map(|_| w.due()).collect();
        assert_eq!(due, [true, false, false, false, true, false, false, false, true]);
        w.reading = Ok(Reading { busy: 10, newest: 70, behind: 1 });
        w.reset(3, 77);
        assert!(w.due());
        assert_eq!((w.generation, w.reading, w.since), (3, Err(Unread::Not), 77));
    }
}

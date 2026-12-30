// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::perf::Held;
use crate::memory::card_budget::pressure;
use crate::memory::commit;
use crate::presentation::middle_image;

pub(super) mod load;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Limit {
    #[default]
    Unknown,
    FrameCap,
    Gpu,
    Vram,
    Ram,
    Cpu,
    Shaders,
    Refresh,
}

pub const KINDS: usize = 8;

impl Limit {
    pub const ALL: [Limit; KINDS] =
        [Limit::Unknown, Limit::FrameCap, Limit::Gpu, Limit::Vram, Limit::Ram, Limit::Cpu, Limit::Shaders, Limit::Refresh];

    pub const fn index(self) -> usize {
        self as usize
    }

    const fn of_index(i: u8) -> Limit {
        match i {
            1 => Limit::FrameCap,
            2 => Limit::Gpu,
            3 => Limit::Vram,
            4 => Limit::Ram,
            5 => Limit::Cpu,
            6 => Limit::Shaders,
            7 => Limit::Refresh,
            _ => Limit::Unknown,
        }
    }

    fn told(self, refresh_holds: impl Fn() -> bool) -> Limit {
        if self == Limit::FrameCap && refresh_holds() { Limit::Refresh } else { self }
    }

    pub const fn word(self) -> &'static str {
        match self {
            Limit::Unknown => "unknown",
            Limit::FrameCap => "frame limit",
            Limit::Gpu => "graphics card",
            Limit::Vram => "video memory",
            Limit::Ram => "system memory",
            Limit::Cpu => "processor",
            Limit::Shaders => "shader preparation",
            Limit::Refresh => "variable refresh limit",
        }
    }
}

pub const BUSY_ENTER: f32 = 0.93;
pub const BUSY_LEAVE: f32 = 0.90;
pub const CAP_HELD: f32 = 0.97;
pub const WINDOW: usize = 4;
pub const MAJORITY: usize = 3;
pub const SHADERS_HEAVY: u64 = 10;
pub const SHADERS_SOME: u64 = 4;
pub const CAP_SHORT: f32 = 0.90;
pub const UNCAPPED_SHORT: f32 = 45.0;
const ROUND: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub fps: f32,
    pub frame_ms: f32,
    pub busy: Option<f32>,
    pub waits: f32,
    pub world: bool,
    pub cap: Option<f32>,
    pub vram_short: bool,
    pub ram_short: bool,
    pub shaders: u64,
}

fn falls_short(r: &Round) -> bool {
    match r.cap {
        Some(cap) => r.fps < CAP_SHORT * cap,
        None => r.fps < UNCAPPED_SHORT,
    }
}

fn shaders_hold(r: &Round) -> bool {
    r.shaders >= SHADERS_HEAVY || (r.shaders >= SHADERS_SOME && falls_short(r))
}

pub fn classify(r: &Round, shown: Limit) -> Limit {
    classify_with(r, shown, gpu_first())
}

fn classify_with(r: &Round, shown: Limit, gpu_first: bool) -> Limit {
    if !r.world
        || !r.fps.is_finite()
        || r.fps <= 0.0
        || !r.frame_ms.is_finite()
        || r.frame_ms <= 0.0
    {
        return Limit::Unknown;
    }
    if r.cap.is_some_and(|cap| r.fps >= CAP_HELD * cap) {
        return Limit::FrameCap;
    }
    if r.vram_short {
        return Limit::Vram;
    }
    if shaders_hold(r) {
        return Limit::Shaders;
    }
    let threshold = match (gpu_first, shown) {
        (true, Limit::Gpu) => BUSY_LEAVE,
        (true, _) => BUSY_ENTER,
        (false, Limit::Gpu) => 0.80,
        (false, _) => 0.90,
    };
    let busy = r
        .busy
        .filter(|&b| !gpu_first || (b.is_finite() && b >= 0.0));
    if busy.is_some_and(|b| b >= threshold) {
        return Limit::Gpu;
    }
    if r.ram_short {
        return Limit::Ram;
    }
    if busy.is_some_and(|b| r.waits < 1.0 - b) {
        Limit::Cpu
    } else {
        Limit::Unknown
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Judge {
    recent: [Limit; WINDOW],
    filled: usize,
    shown: Limit,
}

impl Judge {
    pub const fn new() -> Judge {
        Judge {
            recent: [Limit::Unknown; WINDOW],
            filled: 0,
            shown: Limit::Unknown,
        }
    }

    pub const fn shown(&self) -> Limit {
        self.shown
    }

    pub fn push(&mut self, round: &Round) -> Limit {
        self.push_with(round, gpu_first())
    }

    fn push_with(&mut self, round: &Round, gpu_first: bool) -> Limit {
        let limit = classify_with(round, self.shown, gpu_first);
        self.recent.rotate_left(1);
        self.recent[WINDOW - 1] = limit;
        self.filled = (self.filled + 1).min(WINDOW);
        if self.filled == 1 && limit == Limit::FrameCap {
            self.shown = limit;
        }
        if self.filled == WINDOW {
            let held = |l: Limit| self.recent.iter().filter(|&&r| r == l).count();
            let majority = [
                Limit::FrameCap,
                Limit::Gpu,
                Limit::Vram,
                Limit::Ram,
                Limit::Cpu,
                Limit::Shaders,
                Limit::Unknown,
            ]
            .into_iter()
            .find(|&l| held(l) >= MAJORITY);
            if let Some(l) = majority {
                self.shown = l;
            }
        }
        let unread = round.busy.is_none() || !round.world;
        if gpu_first && unread && limit == Limit::Unknown && self.shown == Limit::Cpu {
            *self = Self::new();
        }
        self.shown
    }
}

impl Default for Judge {
    fn default() -> Self {
        Judge::new()
    }
}

pub(super) fn gpu_first() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_LIMITER_GPU_FIRST").is_none_or(|v| v != "0"))
}

pub(crate) fn reads_card_clock() -> bool {
    enabled() && !gpu_first()
}

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_LIMITER_HINT").ok().as_deref());
        tracing::info!(on, "limiter: the panel's and the menu's limiter row (COROQ_LIMITER_HINT)");
        on
    })
}

fn switch_on(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

static CAP: AtomicU32 = AtomicU32::new(0);
static WORLD: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicU8 = AtomicU8::new(0);
static ASK: AtomicU8 = AtomicU8::new(0);
static BUSY: AtomicU32 = AtomicU32::new(0x7fc0_0000);
const ASK_ROUNDS: u8 = 8;

pub fn set_cap(cap: Option<u32>) {
    CAP.store(cap.unwrap_or(0), Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cap {
    pub shown: u32,
    pub rendered: f32,
}

const UNLIMITED_US: u32 = 1_000;
const SAME_RATE: f32 = 0.03;

fn cap_of(interval_us: u32, pictures: u32, set: Option<u32>, counts_displayed: bool) -> Option<Cap> {
    if interval_us <= UNLIMITED_US {
        return None;
    }
    let rendered = 1e6 / interval_us as f32;
    let displayed = rendered * pictures.max(1) as f32;
    let same = |set: u32, rate: f32| (set as f32 - rate).abs() <= SAME_RATE * rate;
    let counted = if counts_displayed { displayed } else { rendered };
    let shown = set.filter(|&n| same(n, rendered) || same(n, displayed)).unwrap_or(counted.round() as u32);
    Some(Cap { shown, rendered })
}

fn drawn(steps: f32, twice: bool, cap: Option<Cap>) -> (f32, Option<f32>) {
    let each = if twice { 2.0 } else { 1.0 };
    (each * steps, cap.map(|cap| each * cap.rendered))
}

pub(super) fn cap() -> Option<Cap> {
    use crate::submission::frame;
    let set = Some(CAP.load(Relaxed)).filter(|&c| c > 0);
    cap_of(frame::interval_us(), frame::pictures_now(), set, frame::displayed_cap().is_some())
}

pub(crate) fn world(in_world: bool) {
    WORLD.store(in_world, Relaxed);
}

struct Caps {
    judged: Option<u32>,
    last: Option<u32>,
}

impl Caps {
    const fn new() -> Caps {
        Caps { judged: None, last: None }
    }

    fn changed(&mut self, cap: Option<u32>) -> bool {
        let steady = std::mem::replace(&mut self.last, cap) == cap;
        steady && std::mem::replace(&mut self.judged, cap) != cap
    }
}

struct Live {
    judge: Judge,
    caps: Caps,
    since: Option<Instant>,
    frames: u32,
    held: Held,
}

static LIVE: Mutex<Live> = Mutex::new(Live {
    judge: Judge::new(),
    caps: Caps::new(),
    since: None,
    frames: 0,
    held: Held::NONE,
});

impl Live {
    fn begin(&mut self, now: Instant) {
        (self.since, self.frames, self.held) = (Some(now), 0, Held::now());
    }

    fn judge_anew(&mut self, now: Instant) {
        self.judge = Judge::new();
        self.begin(now);
        SHOWN.store(0, Relaxed);
        BUSY.store(f32::NAN.to_bits(), Relaxed);
    }
}

pub fn index() -> Option<usize> {
    current().map(Limit::index)
}

pub(super) fn current() -> Option<Limit> {
    if !enabled() {
        return None;
    }
    ASK.store(ASK_ROUNDS, Relaxed);
    Some(verdict())
}

fn judged() -> Limit {
    Limit::of_index(SHOWN.load(Relaxed))
}

fn verdict() -> Limit {
    judged().told(crate::submission::frame::refresh_holds)
}

pub(super) fn benchmark(panel: Option<Limit>) -> Option<Limit> {
    if gpu_first() { Some(judged()) } else { panel }
}

pub(crate) fn shown() -> Option<Limit> {
    enabled().then(verdict)
}

pub(super) fn busy() -> Option<f32> {
    Some(f32::from_bits(BUSY.load(Relaxed))).filter(|b| b.is_finite())
}

fn measuring_run() -> bool {
    static BENCH: OnceLock<bool> = OnceLock::new();
    *BENCH.get_or_init(|| gpu_first() && super::bench::run_dir().is_some())
}

pub(super) fn tick() {
    let panel = enabled() && (super::perf::visible() || ASK.load(Relaxed) > 0);
    if !measuring_run() && !panel {
        return;
    }
    let now = Instant::now();
    let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(since) = live.since else {
        live.begin(now);
        return;
    };
    if live.caps.changed(cap().map(|c| c.shown)) {
        live.judge_anew(now);
        return;
    }
    live.frames += 1;
    let elapsed = now.duration_since(since);
    if elapsed < ROUND {
        return;
    }
    if elapsed > 3 * ROUND {
        live.judge_anew(now);
        return;
    }
    let seconds = elapsed.as_secs_f32();
    let extra_ms = middle_image::running();
    let (fps, cap) = drawn(live.frames as f32 / seconds, extra_ms.is_some(), cap());
    let step_ms = seconds * 1000.0 / live.frames as f32;
    let extra_ms = extra_ms.unwrap_or_default();
    let held = live.held;
    live.begin(now);
    let waits = live.held.longest_ms(held) / (seconds * 1000.0);
    let busy = if gpu_first() {
        load::share(now, step_ms, extra_ms)
    } else {
        super::perf::card_time()[0]
            .map(|ms| (ms + extra_ms) / step_ms)
            .or_else(|| super::perf::per_second()[2].map(|percent| percent / 100.0))
    };
    BUSY.store(busy.unwrap_or(f32::NAN).to_bits(), Relaxed);
    let round = Round {
        fps,
        frame_ms: step_ms,
        busy,
        waits,
        world: WORLD.load(Relaxed),
        cap,
        vram_short: pressure::vram_short(),
        ram_short: commit::room().ram_used_up(commit::judge()),
        shaders: crate::pipeline::waited_for(),
    };
    let before = live.judge.shown();
    let after = live.judge.push(&round);
    SHOWN.store(after as u8, Relaxed);
    drop(live);
    let _ = ASK.fetch_update(Relaxed, Relaxed, |a| a.checked_sub(1));
    if after != before {
        tracing::info!(
            "limiter: {} (was {}); last round {fps:.1} fps, card busy {}, processor waiting {:.0}%, cap {:?}, vram short {}, ram short {}, \
             pipelines waited for {}",
            after.word(),
            before.word(),
            busy.map_or_else(|| "n/a".to_owned(), |b| format!("{:.0}%", b * 100.0)),
            waits * 100.0,
            round.cap,
            round.vram_short,
            round.ram_short,
            round.shaders
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(fps: f32, cap: Option<f32>, shaders: u64) -> Round {
        Round {
            fps,
            frame_ms: 1000.0 / fps,
            busy: Some(0.5),
            waits: 0.0,
            world: true,
            cap,
            vram_short: false,
            ram_short: false,
            shaders,
        }
    }

    #[test]
    fn pipelines_waited_for_limit_when_many_or_when_frames_fall_short() {
        assert_eq!(classify_with(&round(40.0, None, SHADERS_HEAVY), Limit::Unknown, true), Limit::Shaders);
        assert_eq!(classify_with(&round(40.0, None, SHADERS_SOME), Limit::Unknown, true), Limit::Shaders);
        assert_eq!(classify_with(&round(60.0, None, SHADERS_SOME), Limit::Unknown, true), Limit::Cpu);
        assert_eq!(classify_with(&round(30.0, Some(30.0), SHADERS_HEAVY), Limit::Unknown, true), Limit::FrameCap);
        assert_eq!(classify_with(&round(25.0, Some(30.0), SHADERS_SOME), Limit::Unknown, true), Limit::Shaders);
    }

    #[test]
    fn the_card_holds_the_rate_only_while_it_hardly_waits_for_work() {
        let held = |busy: f32, waits: f32, shown| {
            classify_with(&Round { busy: Some(busy), waits, ..round(50.0, None, 0) }, shown, true)
        };
        for (busy, waits) in [(0.99, 0.9), (0.95, 0.7), (0.94, 0.0)] {
            assert_eq!(held(busy, waits, Limit::Unknown), Limit::Gpu, "{busy}");
        }
        for (busy, waits) in [(0.92, 0.02), (0.88, 0.02), (0.74, 0.02), (0.72, 0.08)] {
            assert_eq!(held(busy, waits, Limit::Unknown), Limit::Cpu, "{busy}");
        }
        assert_eq!(held(0.91, 0.02, Limit::Gpu), Limit::Gpu);
        assert_eq!(held(0.89, 0.02, Limit::Gpu), Limit::Cpu);
    }

    #[test]
    fn nothing_is_blamed_while_the_processor_waits_as_long_as_the_card() {
        let between = Round { busy: Some(0.6), waits: 0.5, ..round(60.0, None, 0) };
        let processor = Round { busy: Some(0.7), waits: 0.02, ..between };
        assert_eq!(classify_with(&between, Limit::Unknown, true), Limit::Unknown);
        let mut judge = Judge::new();
        (0..WINDOW).for_each(|_| _ = judge.push_with(&processor, true));
        assert_eq!(judge.shown(), Limit::Cpu);
        assert_eq!(judge.push_with(&between, true), Limit::Cpu);
        assert_eq!(judge.push_with(&between, true), Limit::Cpu);
        assert_eq!(judge.push_with(&between, true), Limit::Unknown);
        (0..WINDOW).for_each(|_| _ = judge.push_with(&processor, true));
        assert_eq!(judge.push_with(&Round { busy: None, ..processor }, true), Limit::Unknown);
    }

    #[test]
    fn a_new_limit_is_said_from_its_first_round() {
        let held = round(60.0, Some(60.0), 0);
        let by_the_card = Round { busy: Some(0.98), ..round(50.0, Some(60.0), 0) };
        assert_eq!(Judge::new().push_with(&held, true), Limit::FrameCap);
        let mut judge = Judge::new();
        assert_eq!(judge.push_with(&by_the_card, true), Limit::Unknown);
        assert_eq!(judge.push_with(&held, true), Limit::Unknown);
        let mut caps = Caps::new();
        let mut looks = |caps_seen: &[Option<u32>]| caps_seen.iter().map(|&cap| caps.changed(cap)).collect::<Vec<_>>();
        assert_eq!(looks(&[None, Some(60), Some(60), Some(60)]), [false, false, true, false]);
        assert_eq!(looks(&[Some(120), Some(60), Some(60)]), [false; 3]);
        assert_eq!(looks(&[Some(30), Some(30), None, None]), [false, true, false, true]);
    }

    #[test]
    fn a_limit_on_displayed_frames_holds_the_rendered_ones() {
        let cap = cap_of(33_334, 2, Some(60), true).unwrap();
        assert_eq!(cap.shown, 60);
        assert!((cap.rendered - 30.0).abs() < 0.01);
        assert_eq!(classify_with(&round(30.0, Some(cap.rendered), 0), Limit::Unknown, true), Limit::FrameCap);
        assert_eq!(cap_of(16_667, 2, Some(60), false).unwrap().shown, 60);
        assert_eq!(cap_of(16_667, 1, Some(60), true).unwrap().shown, 60);
    }

    #[test]
    fn a_limit_holds_once_both_images_of_a_step_reach_it() {
        let said = |steps: f32, interval_us: u32, limit: u32| {
            let (fps, cap) = drawn(steps, true, cap_of(interval_us, 2, Some(limit), true));
            classify_with(&Round { busy: Some(0.98), ..round(fps, cap, 0) }, Limit::Unknown, true)
        };
        assert_eq!([said(45.0, 14_493, 138), said(15.0, 33_334, 60)], [Limit::Gpu; 2], "half of the limit is not the limit");
        assert_eq!([said(68.9, 14_493, 138), said(30.0, 33_334, 60)], [Limit::FrameCap; 2]);
        assert_eq!(drawn(45.0, false, cap_of(16_667, 1, Some(60), true)).0, 45.0);
    }

    #[test]
    fn a_limit_nobody_set_is_said_as_it_is_paced() {
        assert_eq!(cap_of(7_234, 1, None, true).unwrap().shown, 138);
        assert_eq!(cap_of(14_468, 2, None, true).unwrap().shown, 138);
        assert_eq!(cap_of(66_667, 1, Some(60), false).unwrap().shown, 15);
        assert_eq!(cap_of(0, 1, Some(60), true), None);
        assert_eq!(cap_of(1_000, 1, None, false), None);
    }

    #[test]
    fn the_hint_is_on_unless_turned_off() {
        assert!(switch_on(None));
        assert!(switch_on(Some("1")));
        for off in ["0", " off ", "FALSE", "no"] {
            assert!(!switch_on(Some(off)), "{off:?}");
        }
        assert_eq!(Limit::of_index(Limit::Shaders as u8), Limit::Shaders);
        assert_eq!(Limit::Refresh.index() + 1, KINDS);
        for limit in Limit::ALL {
            assert_eq!(limit.told(|| false), limit);
            assert_eq!(limit.told(|| true), if limit == Limit::FrameCap { Limit::Refresh } else { limit });
        }
    }
}

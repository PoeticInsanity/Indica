// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::host::frame_time::{Mean, Times, recent};
use crate::presentation::middle_image;

use super::latency::Latency;
use super::panel::pacing::HISTORY;

pub fn unified_metrics() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var_os("COROQ_OVERLAY_METRICS").is_some_and(|v| v == "1")
    });
    *ON
}

static ADVANCED: AtomicBool = AtomicBool::new(false);
static HIDDEN: AtomicU8 = AtomicU8::new(0);

pub fn configure(advanced: bool, hidden: u8) {
    ADVANCED.store(advanced, Ordering::Relaxed);
    set_hidden(hidden);
}

pub fn set_hidden(hidden: u8) {
    HIDDEN.store(hidden, Ordering::Relaxed);
}

pub fn advanced() -> bool {
    ADVANCED.load(Ordering::Relaxed)
}

pub(crate) fn hidden() -> u8 {
    HIDDEN.load(Ordering::Relaxed)
}

static TOGGLES: AtomicU32 = AtomicU32::new(UNREAD);
const UNREAD: u32 = u32::MAX;

fn shows(toggles: u32) -> bool {
    !toggles.is_multiple_of(2)
}

fn toggles() -> u32 {
    let t = TOGGLES.load(Ordering::Acquire);
    if t != UNREAD {
        return t;
    }
    let on = std::env::var("COROQ_PERF_OVERLAY").is_ok_and(|v| !matches!(v.trim(), "" | "0"));
    let _ = TOGGLES.compare_exchange(UNREAD, u32::from(on), Ordering::AcqRel, Ordering::Acquire);
    TOGGLES.load(Ordering::Acquire)
}

pub fn visible() -> bool {
    shows(toggles())
}

pub fn toggle() {
    toggles();
    let _frames = lock();
    if !shows(TOGGLES.fetch_add(1, Ordering::AcqRel).wrapping_add(1)) {
        super::hide_corner();
        super::panel::system::want(0);
    } else {
        super::show_corner();
    }
}

static SECOND: [AtomicU32; 3] = [const { AtomicU32::new(0x7fc0_0000) }; 3];

pub(crate) fn second(cpu_ms: f64, gpu_ms: f64, busy_percent: f64) {
    for (slot, v) in SECOND.iter().zip([cpu_ms, gpu_ms, busy_percent]) {
        slot.store((v as f32).to_bits(), Ordering::Relaxed);
    }
    super::presents::second();
    super::live::second();
}

pub(crate) fn per_second() -> [Option<f32>; 3] {
    SECOND.each_ref().map(|v| Some(f32::from_bits(v.load(Ordering::Relaxed))).filter(|v| v.is_finite()))
}

static CARD: [AtomicU32; 2] = [const { AtomicU32::new(0x7fc0_0000) }; 2];

pub(crate) fn card(mean: Option<Mean>) {
    super::limiter::load::card(mean);
    let times = mean.map_or([f32::NAN; 2], |m| [m.times.busy, m.times.span]);
    for (slot, v) in CARD.iter().zip(times) {
        slot.store(v.to_bits(), Ordering::Relaxed);
    }
}

pub(crate) fn card_time() -> [Option<f32>; 2] {
    CARD.each_ref().map(|v| Some(f32::from_bits(v.load(Ordering::Relaxed))).filter(|v| v.is_finite()))
}

thread_local! {
    static HELD_US: Cell<u64> = const { Cell::new(0) };
}

static TICK_HELD_US: AtomicU64 = AtomicU64::new(0);

pub(crate) fn held(us: u64) {
    HELD_US.with(|held| held.set(held.get().saturating_add(us)));
}

pub(crate) fn tick_held(us: u64) {
    TICK_HELD_US.fetch_add(us, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Held([u64; 2]);

impl Held {
    pub(super) const NONE: Held = Held([0; 2]);

    pub(super) fn now() -> Held {
        Held([TICK_HELD_US.load(Ordering::Relaxed), HELD_US.with(Cell::get)])
    }

    pub(super) fn longest_ms(self, since: Held) -> f32 {
        let [tick, presenting] = [0, 1].map(|k| self.0[k].saturating_sub(since.0[k]));
        tick.max(presenting) as f32 / 1000.0
    }
}

fn processor_ms(elapsed_ms: f32, frames: u32, held_ms: f32) -> f32 {
    ((elapsed_ms - held_ms) / frames.max(1) as f32).max(0.0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Timing {
    pub fps: f32,
    pub displayed: f32,
    pub extra: f32,
    pub frame_ms: f32,
    pub cpu_ms: Option<f32>,
    pub gpu_ms: Option<f32>,
    pub neural_ms: Option<f32>,
    pub generation_ms: Option<f32>,
    pub latency: Option<Latency>,
}

pub(crate) fn timing() -> Timing {
    let card = recent::mean();
    let part = |ms: fn(&Times<f32>) -> f32| card.as_ref().map(ms).filter(|&ms| ms > 0.0);
    let step = with_frames(|f| Timing {
        fps: f.fps,
        displayed: f.displayed,
        extra: f.extra,
        frame_ms: f.frame_ms,
        cpu_ms: f.cpu_ms,
        gpu_ms: part(|card| card.load),
        neural_ms: part(|card| card.neural),
        generation_ms: part(|card| card.generation),
        latency: super::latency::figure(f.frame_ms),
    });
    of_a_picture(step.unwrap_or_default(), middle_image::seen_by_the_player())
}

pub(super) fn pictures_of_a_step() -> f32 {
    pictures(middle_image::seen_by_the_player())
}

fn pictures(extra_ms: Option<f32>) -> f32 {
    if extra_ms.is_some() { 2.0 } else { 1.0 }
}

fn of_a_picture(step: Timing, extra_ms: Option<f32>) -> Timing {
    let each = |ms: f32| ms / pictures(extra_ms);
    Timing { cpu_ms: step.cpu_ms.map(each), gpu_ms: step.gpu_ms.map(|ms| each(ms + extra_ms.unwrap_or_default())), ..step }
}

const FIGURES: Duration = Duration::from_millis(500);
const BREAK: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
struct Count {
    since: Instant,
    frames: u32,
    middle: u32,
    shown: u64,
    held: Held,
}

impl Count {
    fn from(now: Instant, held: Held) -> Count {
        Count {
            since: now,
            frames: 0,
            middle: 0,
            shown: super::presents::shown(),
            held,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Timed {
    AtTheCall,
    AsShown,
}

pub(crate) struct Frames {
    pub times: VecDeque<f32>,
    total: u64,
    last: Option<Instant>,
    timed: Option<u64>,
    by: Timed,
    held: Held,
    count: Count,
    pub fps: f32,
    pub frame_ms: f32,
    pub displayed: f32,
    extra: f32,
    cpu_ms: Option<f32>,
}

impl Frames {
    fn new(now: Instant) -> Frames {
        let held = Held::now();
        Frames {
            times: VecDeque::with_capacity(HISTORY),
            total: 0,
            last: None,
            timed: None,
            by: Timed::AtTheCall,
            held,
            count: Count::from(now, held),
            fps: 0.0,
            frame_ms: 0.0,
            displayed: 0.0,
            extra: 0.0,
            cpu_ms: None,
        }
    }

    fn step(&mut self, now: Instant) -> bool {
        self.picture(now, Timed::AtTheCall, false)
    }

    fn picture(&mut self, now: Instant, by: Timed, middle: bool) -> bool {
        if std::mem::replace(&mut self.by, by) != by {
            self.last = None;
            self.count = Count::from(now, self.held);
        }
        let Some(last) = self.last.replace(now) else { return false };
        let elapsed = now.duration_since(last);
        if elapsed >= BREAK {
            self.times.clear();
            self.count = Count::from(now, self.held);
            return false;
        }
        if self.times.len() == HISTORY {
            self.times.pop_front();
        }
        self.times.push_back(elapsed.as_secs_f32() * 1000.0);
        self.total += 1;
        self.count.frames += 1;
        self.count.middle += u32::from(middle);
        self.counted(now)
    }

    fn recent(&self, out: &mut Vec<f32>, span_ms: f32) -> u64 {
        let mut taken = 0.0;
        for &ms in self.times.iter().rev() {
            if taken >= span_ms {
                break;
            }
            taken += ms;
            out.push(ms);
        }
        out.reverse();
        self.total
    }

    fn counted(&mut self, now: Instant) -> bool {
        let (was, elapsed) = (self.count, now.duration_since(self.count.since));
        if elapsed < FIGURES {
            return false;
        }
        let next = Count::from(now, self.held);
        let (seconds, ms) = (elapsed.as_secs_f32(), elapsed.as_secs_f32() * 1000.0);
        [self.fps, self.extra] = [was.frames, was.middle].map(|pictures| pictures as f32 / seconds);
        self.frame_ms = ms / was.frames as f32;
        self.displayed = next.shown.saturating_sub(was.shown) as f32 / seconds;
        self.cpu_ms = Some(processor_ms(ms, was.frames - was.middle, next.held.longest_ms(was.held)));
        self.count = next;
        true
    }
}

static FRAMES: Mutex<Option<Frames>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<Frames>> {
    FRAMES.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(any(feature = "menu-captures", feature = "overlay-shot"))]
pub(in crate::overlay) fn capture_frames(times: VecDeque<f32>, timing: Timing) {
    let mut frames = Frames::new(Instant::now());
    frames.times = times;
    (frames.fps, frames.frame_ms, frames.displayed) = (timing.fps, timing.frame_ms, timing.displayed);
    (frames.extra, frames.cpu_ms) = (timing.extra, timing.cpu_ms);
    *lock() = Some(frames);
}

pub(crate) fn with_frames<R>(f: impl FnOnce(&Frames) -> R) -> Option<R> {
    lock().as_ref().map(f)
}

pub(crate) fn window(out: &mut Vec<f32>) -> Option<(Instant, Option<u64>)> {
    match lock().as_ref() {
        Some(f) => {
            super::panel::pacing::window(&f.times, out);
            f.last.map(|last| (last, f.timed))
        }
        None => {
            out.clear();
            None
        }
    }
}

pub(crate) fn recent(out: &mut Vec<f32>, span_ms: f32) -> u64 {
    out.clear();
    with_frames(|f| f.recent(out, span_ms)).unwrap_or_default()
}

pub(crate) fn frame(timed: Option<u64>) {
    super::presents::title_frame();
    super::limiter::tick();
    super::advisor::frame();
    let now = Instant::now();
    let mut held = lock();
    let f = held.get_or_insert_with(|| Frames::new(now));
    f.timed = timed;
    f.held = Held::now();
    let fresh = !crate::host::pictures_are_followed() && f.step(now);
    if visible() {
        if !super::corner_shown() {
            super::show_corner();
        }
        super::panel::system::want(match (advanced(), super::bench_runs()) {
            (true, _) => 2,
            (false, false) => 1,
            (false, true) => 0,
        });
    }
    drop(held);
    if fresh {
        super::panel::system::counted();
    }
}

pub(crate) fn shown(at: Instant, middle: bool) {
    let fresh = lock().as_mut().is_some_and(|f| f.picture(at, Timed::AsShown, middle));
    if fresh {
        super::panel::system::counted();
    }
}

static TRANSLATE: std::sync::OnceLock<fn(&str) -> String> = std::sync::OnceLock::new();

pub fn set_translator(f: fn(&str) -> String) {
    let _ = TRANSLATE.set(f);
}

pub(crate) fn translated(key: &str) -> String {
    TRANSLATE.get().map_or_else(|| key.to_owned(), |f| f(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_processor_time_is_the_frame_without_the_longest_wait() {
        let since = Held([40_000, 7_000]);
        let after = |tick: u64, presenting: u64| {
            processor_ms(500.0, 20, Held([40_000 + tick, 7_000 + presenting]).longest_ms(since))
        };
        assert_eq!(after(0, 0), 25.0);
        assert_eq!(after(300_000, 100_000), 10.0);
        assert_eq!(after(0, 200_000), 15.0);
        assert_eq!(after(900_000, 0), 0.0);
        assert_eq!(Held::NONE.longest_ms(since), 0.0);
    }

    #[test]
    fn a_step_that_draws_two_pictures_gives_the_time_of_each() {
        let step = Timing { fps: 80.0, frame_ms: 12.5, cpu_ms: Some(24.6), gpu_ms: Some(12.3), ..Timing::default() };
        let of = |extra_ms| {
            let each = of_a_picture(step, extra_ms);
            (each.fps, each.frame_ms, each.cpu_ms.unwrap(), each.gpu_ms.unwrap())
        };
        assert_eq!(of(None), (80.0, 12.5, 24.6, 12.3));
        assert_eq!(of(Some(10.3)), (80.0, 12.5, 12.3, 11.3));
    }

    #[test]
    fn figures_count_whole_intervals_every_half_second() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut f = Frames::new(start);
        assert!((0..20).all(|k| !f.step(at(k * 25))));
        assert!(f.step(at(500)));
        assert!((f.fps - 40.0).abs() < 0.01 && (f.frame_ms - 25.0).abs() < 0.01);
        assert!((f.cpu_ms.unwrap() - 25.0).abs() < 0.01);
        assert!(!f.step(at(900)));
        assert!(f.step(at(1000)));
        assert!((f.fps - 4.0).abs() < 0.01);
        assert_eq!(f.times.len(), 22);
    }

    #[test]
    fn the_last_frames_are_given_in_order_with_their_running_count() {
        let start = Instant::now();
        let mut f = Frames::new(start);
        for ms in [0, 10, 30, 60, 100] {
            f.step(start + Duration::from_millis(ms));
        }
        let mut last = Vec::new();
        assert_eq!(f.recent(&mut last, 50.0), 4);
        assert_eq!(last.iter().map(|ms| ms.round() as u32).collect::<Vec<_>>(), [30, 40]);
        last.clear();
        assert_eq!((f.recent(&mut last, 5_000.0), last.len()), (4, 4));
    }

    #[test]
    fn a_picture_between_two_of_the_titles_counts_and_leaves_the_processors_time_alone() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut f = Frames::new(start);
        (0..4).for_each(|k| _ = f.step(at(k * 7)));
        assert_eq!(f.times.len(), 3);
        for k in 0..=20u64 {
            f.picture(at(100 + k * 25), Timed::AsShown, false);
            let shown = f.picture(at(112 + k * 25), Timed::AsShown, true);
            assert!(!shown || k == 20);
        }
        assert_eq!(f.times.len(), 3 + 41, "the time from the last call to the first picture seen is no picture's");
        assert!((f.fps - 80.0).abs() < 1.0 && (f.frame_ms - 12.5).abs() < 0.2, "{} {}", f.fps, f.frame_ms);
        assert!((f.extra - 40.0).abs() < 1.0, "half of them are not the title's: {}", f.extra);
        assert!((f.cpu_ms.unwrap() - 25.0).abs() < 0.7, "{:?}", f.cpu_ms);
        f.step(at(700));
        assert_eq!(f.times.len(), 3 + 41);
    }

    #[test]
    fn a_late_picture_between_two_of_the_titles_lowers_the_slowest_frames() {
        let start = Instant::now();
        let lows = |late: u64| {
            let mut f = Frames::new(start);
            for k in 0..400u64 {
                let at = |ms: u64| start + Duration::from_millis(k * 24 + ms);
                f.picture(at(0), Timed::AsShown, false);
                f.picture(at(12 + if k % 20 == 7 { late } else { 0 }), Timed::AsShown, true);
            }
            let mut window = Vec::new();
            super::super::panel::pacing::window(&f.times, &mut window);
            let summary = super::super::panel::pacing::summary(&mut window, true).unwrap();
            (summary.average_fps.round(), summary.low1.unwrap().round())
        };
        assert_eq!(lows(0), (83.0, 83.0));
        assert_eq!(lows(8), (83.0, 50.0), "the title's own frames all come on time");
    }

    #[test]
    fn a_game_left_aside_does_not_leave_a_frame_of_a_minute() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut f = Frames::new(start);
        for k in 0..=20 {
            f.step(at(k * 25));
        }
        assert!(!f.step(at(60_500)));
        assert!(f.times.is_empty() && f.fps > 0.0);
        assert!(!f.step(at(60_525)));
        assert_eq!(f.times.len(), 1);
        f.step(at(63_525));
        assert_eq!(f.times.back().copied(), Some(3000.0));
    }
}

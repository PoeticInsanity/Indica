// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::Interface;

use super::nvapi;
use crate::diag::turns::Turns;

pub(crate) const SWITCH: &str = "COROQ_FG_FLIP_METERING";
const MOST_PICTURES: u32 = 8;
const NOT_FLIPPED_ALONE: u32 = 1;
const MIRRORED: u32 = 2;

#[repr(C)]
struct FlipConfig {
    version: u32,
    spaced: u32,
    kept_from: u32,
    presented: u32,
    lasts_ms: f32,
    least_control_ms: f32,
}

const _: () = assert!(size_of::<FlipConfig>() == 24);
const VERSION: u32 = size_of::<FlipConfig>() as u32 | 2 << 16;

type Tell = unsafe extern "C" fn(*mut c_void, u32, *mut FlipConfig) -> i32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Asked {
    No,
    Timed,
    Untimed,
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("1") => Asked::Timed,
        Some("2") => Asked::Untimed,
        _ => Asked::No,
    }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| asked_by(std::env::var(SWITCH).ok().as_deref()))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Series {
    pub(crate) pictures: u32,
    pub(crate) lasts: Duration,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Answer {
    Spaced,
    NotNow(u32),
    Refused(i32),
}

fn tell(tell: Tell, queue: *mut c_void, screen: u32, series: Option<Series>, timed: bool) -> Answer {
    let mut config = FlipConfig {
        version: VERSION,
        spaced: series.map_or(0, |s| s.pictures),
        kept_from: 0,
        presented: series.map_or(1, |s| s.pictures),
        lasts_ms: series.filter(|_| timed).map_or(0.0, |s| s.lasts.as_secs_f32() * 1000.0),
        least_control_ms: 0.0,
    };
    match unsafe { tell(queue, screen, &mut config) } {
        0 if config.kept_from == 0 => Answer::Spaced,
        0 => Answer::NotNow(config.kept_from),
        status => Answer::Refused(status),
    }
}

#[derive(Default)]
struct Spacing {
    next: Option<Series>,
    left: u32,
    told: bool,
    spaced: bool,
    refused: bool,
}

impl Spacing {
    const fn new() -> Spacing {
        Spacing { next: None, left: 0, told: false, spaced: false, refused: false }
    }

    fn active(&self) -> bool {
        self.next.is_some() || self.told
    }

    fn before_present(&mut self, mut tell: impl FnMut(Option<Series>) -> Answer) -> Option<Answer> {
        if let Some(series) = self.next.take() {
            let answer = tell(Some(series));
            self.spaced = answer == Answer::Spaced;
            self.refused = matches!(answer, Answer::Refused(_));
            self.told |= !self.refused;
            self.left = series.pictures - 1;
            return Some(answer);
        }
        if self.left > 0 {
            self.left -= 1;
        } else if self.told {
            tell(None);
            self.told = false;
            self.spaced = false;
        }
        None
    }
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static SPACING: Mutex<Spacing> = Mutex::new(Spacing::new());
static SCREEN: AtomicU64 = AtomicU64::new(0);
static ANSWERS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static LONGEST_US: AtomicU64 = AtomicU64::new(0);
static TELL: OnceLock<Option<Tell>> = OnceLock::new();

fn spacing() -> std::sync::MutexGuard<'static, Spacing> {
    SPACING.lock().unwrap_or_else(|e| e.into_inner())
}

fn function() -> Option<Tell> {
    *TELL.get_or_init(|| {
        let found = nvapi::interface().and_then(|query| {
            nvapi::initialize(query)?;
            nvapi::function(query, 0xF314_8C42, "NvAPI_D3D12_SetFlipConfig")
        });
        match found {
            Ok(address) => Some(unsafe { std::mem::transmute::<*mut c_void, Tell>(address) }),
            Err(why) => {
                tracing::warn!("frame generation: the card is not asked to space the pictures of a series ({SWITCH}): {why}");
                None
            }
        }
    })
}

pub(crate) fn asked_for() -> bool {
    asked() != Asked::No
}

pub(crate) fn follow(host: &crate::host::Host) {
    const EVERY: Duration = Duration::from_secs(2);
    static READ: Mutex<Option<(usize, Instant)>> = Mutex::new(None);
    if asked() == Asked::No {
        return;
    }
    let Some(window) = crate::host::shown_window() else { return };
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    if read.is_some_and(|(of, at)| of == window.0 as usize && at.elapsed() < EVERY) {
        return;
    }
    *read = Some((window.0 as usize, Instant::now()));
    let screen = crate::host::adapter::screen::source(window, unsafe { host.device.GetAdapterLuid() });
    SCREEN.store(screen.map_or(0, |id| u64::from(id) + 1), Relaxed);
    static SAID: AtomicBool = AtomicBool::new(false);
    if screen.is_none() && !SAID.swap(true, Relaxed) {
        tracing::info!(
            "frame generation: the window's screen is not wired to this card, or Windows does not name it: the engine spaces the \
             pictures of a series ({SWITCH}; looked at every {} s, said once)",
            EVERY.as_secs()
        );
    }
}

pub(crate) fn wanted() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() != Asked::No && TURNS.on() && SCREEN.load(Relaxed) != 0 && function().is_some() && !spacing().refused
}

pub(crate) fn starts(series: Series) {
    let mut spacing = spacing();
    spacing.next = Some(Series { pictures: series.pictures.clamp(1, MOST_PICTURES), ..series });
    ACTIVE.store(true, Relaxed);
}

pub(crate) fn spaced() -> bool {
    ACTIVE.load(Relaxed) && spacing().spaced
}

pub(crate) fn before_present() {
    if !ACTIVE.load(Relaxed) {
        return;
    }
    let (Some(call), Some(queue)) = (function(), crate::host::swap_chain_queue()) else { return };
    let screen = SCREEN.load(Relaxed).saturating_sub(1) as u32;
    let timed = asked() == Asked::Timed;
    let mut spacing = spacing();
    let began = Instant::now();
    let answer = spacing.before_present(|series| tell(call, queue.queue.as_raw(), screen, series, timed));
    ACTIVE.store(spacing.active(), Relaxed);
    drop(spacing);
    if let Some(answer) = answer {
        LONGEST_US.fetch_max(began.elapsed().as_micros() as u64, Relaxed);
        say(answer);
    }
}

fn say(answer: Answer) {
    static SAID: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
    match answer {
        Answer::Spaced => {
            ANSWERS[0].fetch_add(1, Relaxed);
            if !SAID[0].swap(true, Relaxed) {
                tracing::info!("frame generation: the card spaces the pictures of each series on the screen itself ({SWITCH})");
            }
        }
        Answer::NotNow(why) => {
            ANSWERS[1].fetch_add(1, Relaxed);
            if !SAID[1].swap(true, Relaxed) {
                tracing::info!(
                    windows_composes = why & NOT_FLIPPED_ALONE != 0,
                    mirrored = why & MIRRORED != 0,
                    why,
                    "frame generation: the card does not space a series now, and the engine does ({SWITCH}; asked again at \
                     each series, said once)"
                );
            }
        }
        Answer::Refused(status) => {
            ANSWERS[2].fetch_add(1, Relaxed);
            tracing::warn!(
                status,
                "frame generation: the driver refused to space the pictures of a series (NvAPI_D3D12_SetFlipConfig): the \
                 engine does it for the rest of the run ({SWITCH})"
            );
        }
    }
}

pub(crate) fn line() {
    let [spaced, not_now, refused] = ANSWERS.each_ref().map(|n| n.swap(0, Relaxed));
    let longest_us = LONGEST_US.swap(0, Relaxed);
    if spaced + not_now + refused != 0 {
        tracing::info!(
            spaced,
            not_now,
            refused,
            longest_us,
            "frame generation: series the card was asked to space since the last line, and its longest answer ({SWITCH})"
        );
    }
}

#[cfg(test)]
pub(crate) mod for_test {
    use std::sync::atomic::{AtomicI32, AtomicU32};

    use super::*;

    static TOLD: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static KEPT_FROM: AtomicU32 = AtomicU32::new(0);
    static STATUS: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn driver(_: *mut c_void, _: u32, config: *mut FlipConfig) -> i32 {
        let config = unsafe { &mut *config };
        TOLD.lock().unwrap_or_else(|e| e.into_inner()).push(config.spaced);
        config.kept_from = KEPT_FROM.load(Relaxed);
        STATUS.load(Relaxed)
    }

    pub(crate) fn takes_the_place_of_the_driver() {
        assert!(TELL.set(Some(driver)).is_ok(), "the driver was already asked");
        SCREEN.store(1, Relaxed);
    }

    pub(crate) fn answers(kept_from: u32, status: i32) {
        KEPT_FROM.store(kept_from, Relaxed);
        STATUS.store(status, Relaxed);
    }

    pub(crate) fn told() -> Vec<u32> {
        std::mem::take(&mut *TOLD.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    type Call = (usize, u32, [u32; 4], [f32; 2]);

    thread_local! {
        static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "C" fn note(queue: *mut c_void, screen: u32, config: *mut FlipConfig) -> i32 {
        let c = unsafe { &mut *config };
        let words = [c.version, c.spaced, c.kept_from, c.presented];
        CALLS.with_borrow_mut(|calls| calls.push((queue as usize, screen, words, [c.lasts_ms, c.least_control_ms])));
        if screen == 5 {
            c.kept_from = NOT_FLIPPED_ALONE;
        }
        if screen == 9 { -3 } else { 0 }
    }

    fn series(pictures: u32) -> Series {
        Series { pictures, lasts: Duration::from_micros(24_500) }
    }

    #[test]
    fn the_driver_is_told_the_pictures_of_a_series_and_how_long_it_lasts() {
        let queue = 0x40 as *mut c_void;
        assert_eq!(tell(note, queue, 0, Some(series(3)), true), Answer::Spaced);
        assert_eq!(tell(note, queue, 0, Some(series(3)), false), Answer::Spaced);
        assert_eq!(tell(note, queue, 1, None, true), Answer::Spaced);
        assert_eq!(tell(note, queue, 5, Some(series(2)), true), Answer::NotNow(1));
        assert_eq!(tell(note, queue, 9, Some(series(2)), true), Answer::Refused(-3));
        let version = 24 | 2 << 16;
        assert_eq!(
            CALLS.with_borrow(Vec::clone),
            [
                (0x40, 0, [version, 3, 0, 3], [24.5, 0.0]),
                (0x40, 0, [version, 3, 0, 3], [0.0, 0.0]),
                (0x40, 1, [version, 0, 0, 1], [0.0, 0.0]),
                (0x40, 5, [version, 2, 0, 2], [24.5, 0.0]),
                (0x40, 9, [version, 2, 0, 2], [24.5, 0.0]),
            ]
        );
    }

    fn presents(spacing: &mut Spacing, count: usize, answer: Answer) -> Vec<Option<Series>> {
        let mut told = Vec::new();
        for _ in 0..count {
            spacing.before_present(|series| {
                told.push(series);
                answer
            });
        }
        told
    }

    #[test]
    fn a_series_is_told_once_before_its_first_picture() {
        let mut spacing = Spacing::new();
        for _ in 0..2 {
            spacing.next = Some(series(3));
            assert_eq!(presents(&mut spacing, 3, Answer::Spaced), [Some(series(3))]);
            assert!(spacing.spaced && spacing.active());
        }
    }

    #[test]
    fn a_present_outside_a_series_takes_the_spacing_back_once() {
        let mut spacing = Spacing::new();
        assert_eq!(presents(&mut spacing, 2, Answer::Spaced), []);
        spacing.next = Some(series(2));
        assert_eq!(presents(&mut spacing, 5, Answer::Spaced), [Some(series(2)), None]);
        assert!(!spacing.spaced && !spacing.active());
    }

    #[test]
    fn a_refusal_leaves_nothing_to_take_back() {
        let mut spacing = Spacing::new();
        spacing.next = Some(series(2));
        assert_eq!(presents(&mut spacing, 4, Answer::Refused(-3)), [Some(series(2))]);
        assert!(spacing.refused && !spacing.spaced && !spacing.active());
    }

    #[test]
    fn a_window_that_windows_composes_is_asked_about_at_each_series() {
        let mut spacing = Spacing::new();
        spacing.next = Some(series(2));
        presents(&mut spacing, 2, Answer::NotNow(NOT_FLIPPED_ALONE));
        assert!(!spacing.spaced && !spacing.refused && spacing.active());
        spacing.next = Some(series(2));
        presents(&mut spacing, 1, Answer::Spaced);
        assert!(spacing.spaced);
    }

    #[test]
    fn only_one_and_two_ask_for_it() {
        assert_eq!([Some("1"), Some(" 2 ")].map(asked_by), [Asked::Timed, Asked::Untimed]);
        assert!([None, Some(""), Some("0"), Some("on")].into_iter().all(|v| asked_by(v) == Asked::No));
    }
}

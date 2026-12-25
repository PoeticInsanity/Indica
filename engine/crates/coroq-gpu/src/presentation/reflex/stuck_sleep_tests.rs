// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::ops::Range;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};

use super::{API, Api, Calls, LatencyResult, Marker, Mode, SleepMode, begin_tick, frame_presented, tick_end};
use crate::host::frame_time::{Pace, recent};
use crate::presentation::framegen::dlssfg::generated_by_swap_chain as generate;
use crate::presentation::{lead, low_latency};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const STUCK_US: u64 = 30_480;
const LISTS: [(f64, f64); 4] = [(0.12, 0.1), (0.3, 0.15), (0.76, 0.6), (0.94, 0.15)];
const AHEAD: usize = 3;
const LATE: usize = 3;
const TRIES: usize = 4;

const SLOW: Image = Image { update: 14.0, render: 32.0, card: 18.0 };
const QUICK: Image = Image { update: 6.0, render: 8.0, card: 18.0 };
const WORLD: Image = Image { update: 12.5, render: 17.0, card: 22.2 };

static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
static LAST_US: AtomicU64 = AtomicU64::new(0);
static HELD_US: AtomicU64 = AtomicU64::new(0);

fn now_us() -> u64 {
    BEGAN.elapsed().as_micros() as u64
}

fn sleep_until(us: u64) {
    std::thread::sleep(Duration::from_micros(us.saturating_sub(now_us())));
}

unsafe extern "C" fn set_mode(_: *mut c_void, _: *mut SleepMode) -> i32 {
    0
}

unsafe extern "C" fn sleep(_: *mut c_void) -> i32 {
    let held = HELD_US.load(Relaxed);
    if held > 0 {
        sleep_until(LAST_US.load(Relaxed) + held);
    }
    0
}

unsafe extern "C" fn mark(_: *mut c_void, _: *mut Marker) -> i32 {
    0
}

unsafe extern "C" fn no_report(_: *mut c_void, _: *mut LatencyResult) -> i32 {
    -1
}

#[derive(Clone, Copy)]
struct Image {
    update: f64,
    render: f64,
    card: f64,
}

#[derive(Debug, Default)]
struct Course {
    image_ms: f64,
    idle_ms: f64,
    delay_ms: f64,
    held_ms: f64,
}

struct Title {
    rendered: f64,
    ends: Vec<f64>,
    paces: Vec<Pace>,
}

impl Title {
    fn plays(&mut self, images: Range<usize>, of: impl Fn(usize) -> Image) -> Course {
        let (count, first) = (images.len() as f64, self.ends[self.ends.len() - 1]);
        let mut course = Course::default();
        for image in images {
            let Image { update, render, card } = of(image);
            let came = now_us();
            lead::at_tick();
            begin_tick();
            let began = now_us();
            LAST_US.store(began, Relaxed);
            course.held_ms += (began - came) as f64 / 1e3 / count;
            let began = began as f64 / 1e3;
            let taken = (began + update).max(self.rendered);
            self.rendered = taken + render;
            let before = self.ends[self.ends.len() - 1];
            let (mut end, mut spare, mut idle) = (before, f64::MAX, 0.0);
            for (at, share) in LISTS {
                let sent = taken + at * render;
                spare = spare.min(end - sent);
                idle += (sent - end).max(0.0);
                end = end.max(sent) + share * card;
            }
            tick_end();
            self.ends.push(end);
            self.paces.push(Pace { work: (card * 1e3) as i64, idle: (idle * 1e3) as i64, spare: (spare * 1e3) as i64 });
            if let Some(known) = self.paces.len().checked_sub(1 + LATE) {
                recent::paced(self.paces[known]);
            }
            frame_presented(((end - before) * 1e3) as u32);
            course.idle_ms += idle / count;
            course.delay_ms += (end - began) / count;
            let free = self.ends[self.ends.len().saturating_sub(1 + AHEAD)];
            sleep_until((taken.max(free) * 1e3) as u64);
        }
        course.image_ms = (self.ends[self.ends.len() - 1] - first) / count;
        course
    }
}

#[test]
fn a_driver_s_sleep_stuck_since_a_slow_arrival_does_not_hold_the_images_generated_by_the_layer() {
    if !is_the_child() {
        in_a_process_of_its_own(
            module_path!(),
            "a_driver_s_sleep_stuck_since_a_slow_arrival_does_not_hold_the_images_generated_by_the_layer",
            false,
        );
        return;
    }
    unsafe {
        std::env::set_var("COROQ_VENDOR_AS", "nvidia");
        std::env::set_var("COROQ_OVERLAY_ADAPTER", "0");
    }
    assert_ne!(unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) }, 0);
    let calls = Calls::Nvapi { set_sleep_mode: set_mode, sleep, marker: mark, latency: Some(no_report) };
    assert!(API.set(Ok(Api { device: 0, calls })).is_ok());
    low_latency::set_level(Mode::On);
    generate(1);
    let mut title = Title { rendered: 0.0, ends: vec![0.0], paces: Vec::new() };
    let arrival = title.plays(0..72, |image| if image % 12 < 8 { SLOW } else { QUICK });
    assert!(arrival.image_ms > 24.0 && arrival.idle_ms > 6.0, "the arrival: {arrival:?}");
    HELD_US.store(STUCK_US, Relaxed);
    let first = title.plays(0..128, |_| WORLD);
    println!("the arrival: {arrival:?}\nthe first images after it: {first:?}");
    let card = WORLD.card;
    let follows_the_card = (1..=TRIES).any(|_| {
        let then = title.plays(0..40, |_| WORLD);
        println!("the next ones: {then:?}");
        then.image_ms < card + 4.0 && then.idle_ms < 4.0
    });
    assert!(
        follows_the_card,
        "the card needs {card} ms for an image, the driver gives {STUCK_US} us from one update to the next: in {TRIES} \
         tries the images never came close to the card's pace"
    );
}

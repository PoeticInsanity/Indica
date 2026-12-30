// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod busy;

use std::cell::Cell;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use coroq_telemetry::frame_file::{self, Picture, Row};

pub use coroq_telemetry::frame_file::crash_report;

pub fn start() -> bool {
    super::hitch_window::start();
    super::load_stall::start();
    frame_file::start(crate::overlay::bench::presented, super::session::frame_path)
}

pub fn flush() {
    super::load_stall::report(true);
    crate::host::middle::hands_are_written();
    frame_file::flush();
}

thread_local! {
    static TITLE_CHAIN: Cell<usize> = const { Cell::new(0) };
}

#[inline]
pub(crate) fn presenting(swap_chain: usize, generated: bool) {
    #[cfg(test)]
    tests::LINES.with_borrow_mut(|lines| lines.push((swap_chain, generated)));
    let row = row(swap_chain, if generated { Picture::Generated } else { Picture::Title });
    if let Some(row) = row
        && row.now()
    {
        paired(row);
    }
}

pub(crate) fn presenting_the_middle(swap_chain: usize) {
    if let Some(row) = row(swap_chain, Picture::Middle) {
        row.now();
    }
}

fn row(swap_chain: usize, picture: Picture) -> Option<Row> {
    if picture == Picture::Title {
        TITLE_CHAIN.set(swap_chain);
    }
    let recording = super::session::recording();
    recording.then(|| Row::of(swap_chain, picture, crate::overlay::bench::presented, super::session::frame_path)).flatten()
}

fn paired(row: Row) {
    if let Some(line) = row.line()
        && *BUSY_ON
    {
        let mut held = lock_busy();
        held.pairing.line(line);
        give_out(&mut held.pairing);
    }
}

pub(crate) struct ShownLater(Option<Row>);

pub(crate) fn shown_later(swap_chain: usize, middle: bool) -> ShownLater {
    let row = row(swap_chain, if middle { Picture::Middle } else { Picture::Title });
    row.into_iter().for_each(paired);
    ShownLater(row)
}

impl ShownLater {
    pub(crate) fn at(self, at: Instant) {
        if let Some(row) = self.0 {
            row.at(at);
        }
    }
}

pub(crate) fn generated_behind(pictures: u32) {
    let chain = TITLE_CHAIN.get();
    if chain != 0 {
        (0..pictures).for_each(|_| presenting(chain, true));
    }
}

static BUSY_ON: LazyLock<bool> = LazyLock::new(|| {
    let on = std::env::var_os("COROQ_FRAME_BUSY").is_none_or(|v| v != "0");
    if !on {
        tracing::info!(
            target: "coroq_gpu::diag::frame_file",
            "frame file: the card's and the engine's times at work left out (COROQ_FRAME_BUSY=0)"
        );
    }
    on
});

#[inline]
fn taking() -> bool {
    frame_file::is_open() && *BUSY_ON
}

struct Busy {
    pairing: busy::Pairing,
    last: Option<busy::ThreadReading>,
}

static BUSY: Mutex<Busy> = Mutex::new(Busy { pairing: busy::Pairing::new(), last: None });

fn lock_busy() -> std::sync::MutexGuard<'static, Busy> {
    BUSY.lock().unwrap_or_else(|e| e.into_inner())
}

fn give_out(pairing: &mut busy::Pairing) {
    pairing.take(|f| frame_file::frame_busy(f.line, f.gpu_us, f.cpu_us, f.wait));
}

pub(crate) fn frame_ended(timed: Option<u64>, shown_later: bool) {
    if !taking() {
        return;
    }
    let now = thread_reading();
    let recording = super::session::recording();
    let mut held = lock_busy();
    let state = &mut *held;
    let before = std::mem::replace(&mut state.last, now);
    let cpu_us = before.zip(now).and_then(|(before, now)| busy::cpu_us(&before, &now));
    state.pairing.reserve();
    state.pairing.ended(timed, cpu_us, recording, shown_later);
    give_out(&mut state.pairing);
}

pub(crate) fn card_time(timed: u64, busy_ms: Option<f64>, wait: Option<(u32, u32)>) {
    if !taking() {
        return;
    }
    let gpu_us = busy_ms.map(|ms| (ms * 1000.0).round().clamp(0.0, f64::from(u32::MAX)) as u32);
    let mut held = lock_busy();
    held.pairing.card(timed, gpu_us, wait);
    give_out(&mut held.pairing);
}

thread_local! {
    static SPUN: Cell<u64> = const { Cell::new(0) };
}

#[inline]
pub(crate) fn spin_starts() -> Option<u64> {
    taking().then(tsc)
}

#[inline]
pub(crate) fn spin_ended(started: Option<u64>) {
    if let Some(started) = started {
        SPUN.with(|spun| spun.set(spun.get() + tsc().saturating_sub(started)));
    }
}

#[inline]
fn tsc() -> u64 {
    #[allow(unused_unsafe)]
    unsafe {
        core::arch::x86_64::_rdtsc()
    }
}

fn thread_reading() -> Option<busy::ThreadReading> {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(thread: windows_sys::Win32::Foundation::HANDLE, cycles: *mut u64) -> i32;
    }
    let mut cycles = 0u64;
    if unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) } == 0 {
        return None;
    }
    let tsc = tsc();
    let thread = unsafe { GetCurrentThreadId() };
    Some(busy::ThreadReading { thread, cycles, tsc, at: std::time::Instant::now(), spun: SPUN.with(Cell::get) })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::overlay::presents;

    thread_local! {
        pub(super) static LINES: RefCell<Vec<(usize, bool)>> = const { RefCell::new(Vec::new()) };
    }

    #[test]
    fn the_pictures_a_generator_presents_itself_are_written_beside_the_titles() {
        presents::generated(1);
        assert!(LINES.take().is_empty());
        let before = presents::shown();
        for more in [1, 1, 0, 3] {
            presenting(7, false);
            presents::generated(more);
        }
        let lines = LINES.take();
        assert_eq!(lines.iter().filter(|&&line| line == (7, false)).count(), 4);
        assert_eq!(lines.iter().filter(|&&line| line == (7, true)).count(), 5);
        assert_eq!(&lines[..4], [(7, false), (7, true), (7, false), (7, true)]);
        assert!(presents::shown() - before >= 5);
    }
}

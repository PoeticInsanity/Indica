// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::*;
use windows::core::HRESULT;

use super::behind::{self, Behind};
use super::tearing::SwapChain;
use crate::diag::hitch::{self, Activity};
use crate::diag::long_present::{self, Part};
use crate::host::present_queue::{halfway, swap_chain_queue};
use crate::presentation::framegen::{fsrswap, streamline, xefg};
use crate::presentation::keep_alive::Showing;

mod late;

const SWITCH: &str = "COROQ_PRESENT_ROOM";
const WITHIN: Duration = Duration::from_millis(500);
const WINDOWS_TAKES: u32 = 3;

static TOLD: Mutex<Told> = Mutex::new(Told::NONE);

thread_local! {
    static AT_ONCE: Cell<bool> = const { Cell::new(false) };
    static LEFT_OUT: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Asked {
    Off,
    Waits,
    LeavesOut,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Told {
    waited: u32,
    took: Duration,
    longest: Duration,
    overdue: u32,
    let_go: u32,
    left_out: u32,
}

impl Told {
    const NONE: Told = Told { waited: 0, took: Duration::ZERO, longest: Duration::ZERO, overdue: 0, let_go: 0, left_out: 0 };

    fn note(&mut self, took: Duration, let_go: Option<u32>) {
        self.waited += 1;
        self.took += took;
        self.longest = self.longest.max(took);
        self.overdue += u32::from(let_go.is_some());
        self.let_go += let_go.unwrap_or_default();
    }

    fn said(self) -> String {
        let ms = |of: Duration| of.as_secs_f64() * 1e3;
        format!(
            "room before Present: {} images found as many before them as Windows takes, none of them finished, and were \
             presented once the oldest was, {:.2} ms later on average and {:.2} ms at most; {} of them after {} ms with none \
             finished, {} held images let go before their time, {} images left out as Windows had no room for them \
             ({SWITCH}=0: presented at once, and Windows can then keep every call to the card waiting for 2 s; wait: none \
             left out)",
            self.waited,
            ms(self.took) / f64::from(self.waited.max(1)),
            ms(self.longest),
            self.overdue,
            WITHIN.as_millis(),
            self.let_go,
            self.left_out,
        )
    }
}

fn told() -> std::sync::MutexGuard<'static, Told> {
    TOLD.lock().unwrap_or_else(|e| e.into_inner())
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    #[cfg(test)]
    if NONE_LEFT_OUT_FOR_TEST.load(std::sync::atomic::Ordering::Relaxed) {
        return Asked::Waits;
    }
    *ASKED.get_or_init(|| asked_by(std::env::var(SWITCH).ok().as_deref()))
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("0") => Asked::Off,
        Some("wait") => Asked::Waits,
        _ => Asked::LeavesOut,
    }
}

pub(super) fn on() -> bool {
    asked() != Asked::Off && swap_chain_queue().is_some()
}

fn waits_for(last: u64, takes: Option<u32>, behind_a_gate: u64) -> u64 {
    takes.map_or(behind_a_gate, |takes| (last + 1).saturating_sub(takes.max(1).into()))
}

pub(super) fn presented(behind: &Behind, mark: u64) {
    if on() && halfway::holds_one() {
        behind.stands_behind_a_gate(mark);
    }
}

pub(super) fn presents(call: impl FnOnce(DXGI_PRESENT) -> HRESULT) -> HRESULT {
    let result = call(if AT_ONCE.take() { DXGI_PRESENT_DO_NOT_WAIT } else { DXGI_PRESENT(0) });
    let left_out = result == DXGI_ERROR_WAS_STILL_DRAWING;
    LEFT_OUT.set(left_out);
    if left_out {
        told().left_out += 1;
    }
    result
}

pub(crate) fn why_not_shown() -> Showing {
    if LEFT_OUT.take() { Showing::Busy } else { Showing::Failed }
}

impl SwapChain {
    pub(crate) fn makes_room(&self) {
        AT_ONCE.set(false);
        let Some(behind) = behind::known().filter(|_| on()) else { return };
        late::went_on(behind.reached());
        let last = behind.last();
        if behind.reached() >= last {
            return;
        }
        let takes = self.takes();
        let first = waits_for(last, takes, behind.last_behind_a_gate());
        if behind.reached() >= first {
            return;
        }
        let _timed = hitch::timed(Activity::RoomWaits);
        let _part = long_present::inside(Part::Room);
        let from = Instant::now();
        if behind.reaches(first, late::LONG) {
            return told().note(from.elapsed(), None);
        }
        late::begins(first, from);
        let let_go = (!behind.reaches(first, WITHIN - late::LONG)).then(halfway::lets_all_go);
        late::ends(let_go);
        let there = let_go.is_none_or(|let_go| let_go > 0 && behind.reaches(first, late::LONG));
        AT_ONCE.set(!there && takes.is_some() && asked() == Asked::LeavesOut);
        told().note(from.elapsed(), let_go);
    }

    fn takes(&self) -> Option<u32> {
        if streamline::live() || xefg::live() || fsrswap::taken() {
            return None;
        }
        let images = unsafe { self.raw.GetDesc1() }.ok()?.BufferCount;
        Some(WINDOWS_TAKES.min(images.saturating_sub(1)))
    }
}

pub(in crate::host) fn line() {
    let told = std::mem::replace(&mut *told(), Told::NONE);
    if told.waited > 0 {
        tracing::info!(target: "coroq_gpu::host", "{}", told.said());
    }
}

#[cfg(test)]
pub(super) static NONE_LEFT_OUT_FOR_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn left_out_for_test() -> u32 {
    told().left_out
}

#[cfg(test)]
mod tests;

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod camera;
mod card;
mod lately;
mod limit;
mod pace;
mod update;

pub(crate) use limit::watched as follows_a_limit;
#[cfg(test)]
pub(crate) use pace::{Law, camera_comes_in_time_for_test};
pub(crate) use pace::{chose_its_camera, has_the_next_camera_in_time, placed_again, sooner_for_the_camera};
pub(super) use pace::{began, handed_over as update_handed_over, turn as own_turn};

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

const KEPT: usize = 8;
const MOST_QUEUED: u32 = 4;

pub const MOST_WAIT: Duration = Duration::from_millis(50);

static PRESENTS: Mutex<VecDeque<u64>> = Mutex::new(VecDeque::new());
static BETWEEN: Mutex<VecDeque<u64>> = Mutex::new(VecDeque::new());

static TICKS: AtomicU64 = AtomicU64::new(0);
static LEAD_SUM: AtomicU64 = AtomicU64::new(0);
static LEAD_MAX: AtomicU64 = AtomicU64::new(0);
static WAITED: AtomicU64 = AtomicU64::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);

pub(crate) fn presented(submission: u64) {
    remember(&mut PRESENTS.lock().unwrap_or_else(PoisonError::into_inner), submission);
}

pub(crate) fn presented_between(submission: u64) {
    remember(&mut BETWEEN.lock().unwrap_or_else(PoisonError::into_inner), submission);
}

pub fn remember(presents: &mut VecDeque<u64>, submission: u64) {
    if presents.len() == KEPT {
        presents.pop_front();
    }
    presents.push_back(submission);
}

pub fn lead_of(presents: &VecDeque<u64>, finished: u64) -> u64 {
    presents.iter().filter(|&&submission| submission > finished).count() as u64
}

pub(super) fn waiting_for_the_screen(queued: u32, between: bool) -> u64 {
    let finished = crate::host::finished();
    let on_card = |presents: &Mutex<VecDeque<u64>>| lead_of(&presents.lock().unwrap_or_else(PoisonError::into_inner), finished);
    waiting_beside([on_card(&PRESENTS), on_card(&BETWEEN)], queued, between)
}

fn waiting_beside([on_card, between_them]: [u64; 2], queued: u32, between: bool) -> u64 {
    waiting_of(queued, on_card + if between { between_them } else { 0 })
}

pub(super) fn waiting_of(queued: u32, on_card: u64) -> u64 {
    if queued > MOST_QUEUED { 0 } else { u64::from(queued).saturating_sub(1 + on_card) }
}

pub fn bound_target(presents: &VecDeque<u64>, finished: u64, most: u64) -> Option<u64> {
    let on_card: Vec<u64> = presents.iter().copied().filter(|&s| s > finished).collect();
    let over = on_card.len().checked_sub(most as usize).filter(|&n| n > 0)?;
    Some(on_card[over - 1])
}

pub fn bound_by(value: Option<&str>) -> Option<u64> {
    value?.trim().parse::<u64>().ok().filter(|n| (1..=3).contains(n))
}

fn bound() -> Option<u64> {
    static BOUND: OnceLock<Option<u64>> = OnceLock::new();
    *BOUND.get_or_init(|| {
        let bound = bound_by(std::env::var("COROQ_FG_LEAD").ok().as_deref());
        if let Some(most) = bound {
            tracing::warn!(
                most,
                "frame lead: under the layer's own frame generation a game tick waits until at most {most} of the \
                 title's presented frames are on the card (COROQ_FG_LEAD, a card test's switch)"
            );
        }
        bound
    })
}

pub(super) fn layer_generates() -> bool {
    use crate::presentation::framegen::{dlssfg, streamline, xefg};
    dlssfg::generated_each() > 0 && !streamline::live() && !xefg::live()
}

pub(crate) fn asks_when_an_image_is_done() -> bool {
    pace::on() && card::watched()
}

pub(super) fn images_added() -> bool {
    layer_generates() || super::middle_image::running().is_some()
}

static WAITS_AFTER: AtomicBool = AtomicBool::new(false);

pub fn at_tick() {
    let after = super::low_latency::waits_after_xell();
    WAITS_AFTER.store(after, Relaxed);
    if !after {
        pace::wait();
    }
    let finished = crate::host::finished();
    let (lead, target) = {
        let presents = PRESENTS.lock().unwrap_or_else(PoisonError::into_inner);
        let target = match bound() {
            Some(most) if layer_generates() => bound_target(&presents, finished, most),
            _ => None,
        };
        (lead_of(&presents, finished), target)
    };
    TICKS.fetch_add(1, Relaxed);
    LEAD_SUM.fetch_add(lead, Relaxed);
    LEAD_MAX.fetch_max(lead, Relaxed);
    let Some(target) = target else { return };
    let _zone = coroq_telemetry::zone!("frame lead: the tick waits for the card");
    let began = Instant::now();
    while crate::host::finished() < target && began.elapsed() < MOST_WAIT {
        std::thread::sleep(Duration::from_micros(200));
    }
    let us = began.elapsed().as_micros() as u64;
    crate::overlay::perf::tick_held(us);
    WAITED.fetch_add(1, Relaxed);
    WAITED_US.fetch_add(us, Relaxed);
}

pub(super) fn the_maker_has_slept() {
    if WAITS_AFTER.swap(false, Relaxed) {
        pace::wait();
    }
}

pub(crate) fn line() {
    let ticks = TICKS.swap(0, Relaxed);
    if ticks == 0 {
        return;
    }
    pace::line(ticks);
    let waited = WAITED.swap(0, Relaxed);
    tracing::debug!(
        "frame lead since the last line: {} game ticks, the title's presented frames still on the card at a tick's \
         start {:.2} on average, {} at most; ticks that waited for the bound {} ({:.2} ms on average)",
        ticks,
        LEAD_SUM.swap(0, Relaxed) as f64 / ticks as f64,
        LEAD_MAX.swap(0, Relaxed),
        waited,
        WAITED_US.swap(0, Relaxed) as f64 / 1e3 / waited.max(1) as f64,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_between_two_that_the_card_still_draws_does_not_wait_for_the_screen() {
        let on_card = [VecDeque::from([4, 7]), VecDeque::from([5, 8])].map(|presents| lead_of(&presents, 6));
        assert_eq!(on_card, [1, 1]);
        assert_eq!([false, true].map(|between| waiting_beside(on_card, 4, between)), [2, 1]);
    }
}

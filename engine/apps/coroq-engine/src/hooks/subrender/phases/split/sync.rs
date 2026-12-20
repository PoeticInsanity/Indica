// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Wait, switches};

struct Light {
    epoch: u64,
    past_46: bool,
    past_47: bool,
    a_done: bool,
    b_done: bool,
    a1_done: bool,
}

static LIGHT: (Mutex<Light>, Condvar) = (
    Mutex::new(Light { epoch: 0, past_46: true, past_47: true, a_done: true, b_done: true, a1_done: true }),
    Condvar::new(),
);
static EPOCH: AtomicU64 = AtomicU64::new(0);
static PAST_46: AtomicBool = AtomicBool::new(true);
static PAST_47: AtomicBool = AtomicBool::new(true);
static A_DONE: AtomicBool = AtomicBool::new(true);
static B_DONE: AtomicBool = AtomicBool::new(true);
static A1_DONE: AtomicBool = AtomicBool::new(true);
static C_TIMEOUTS: AtomicU64 = AtomicU64::new(0);

const C_AFTER_A1_MOST: Duration = Duration::from_secs(1);

static P11: (Mutex<(u64, bool)>, Condvar) = (Mutex::new((0, true)), Condvar::new());
static P11_EPOCH: AtomicU64 = AtomicU64::new(0);
static P11_READY: AtomicBool = AtomicBool::new(true);

pub(super) static PROFILE_FRAMES: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_A_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_A2_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_B_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_C_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_B_WAIT_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_C_WAIT_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_P11_FRAMES: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_P11_A_US: AtomicU64 = AtomicU64::new(0);
pub(super) static PROFILE_P11_B_US: AtomicU64 = AtomicU64::new(0);

thread_local! {
    pub(super) static MY_EPOCH: Cell<u64> = const { Cell::new(0) };
    pub(super) static BLOCKED_US: Cell<u64> = const { Cell::new(0) };
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn now_us() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

pub(super) fn epoch() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

pub(super) fn light_reset(wait_for_a1: bool) {
    let mut g = locked(&LIGHT.0);
    g.epoch = g.epoch.wrapping_add(1);
    g.past_46 = false;
    g.past_47 = false;
    g.a_done = false;
    g.b_done = false;
    g.a1_done = !wait_for_a1;
    EPOCH.store(g.epoch, Ordering::Release);
    PAST_46.store(false, Ordering::Release);
    PAST_47.store(false, Ordering::Release);
    A_DONE.store(false, Ordering::Release);
    B_DONE.store(false, Ordering::Release);
    A1_DONE.store(!wait_for_a1, Ordering::Release);
    drop(g);
    LIGHT.1.notify_all();
}

pub(super) fn past_46() {
    if PAST_46.swap(true, Ordering::AcqRel) {
        return;
    }
    locked(&LIGHT.0).past_46 = true;
    LIGHT.1.notify_all();
}

pub(super) fn past_47() {
    PAST_46.store(true, Ordering::Release);
    if PAST_47.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = locked(&LIGHT.0);
    let missed_46 = !g.past_46;
    g.past_46 = true;
    g.past_47 = true;
    drop(g);
    if missed_46 || switches().sync == Wait::Past47 {
        LIGHT.1.notify_all();
    }
}

pub(super) fn a_done() {
    PAST_46.store(true, Ordering::Release);
    PAST_47.store(true, Ordering::Release);
    if A_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = locked(&LIGHT.0);
    g.past_46 = true;
    g.past_47 = true;
    g.a_done = true;
    drop(g);
    LIGHT.1.notify_all();
}

pub(super) fn a1_done() {
    if A1_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    locked(&LIGHT.0).a1_done = true;
    LIGHT.1.notify_all();
}

pub(super) fn b_done() {
    if B_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = locked(&LIGHT.0);
    g.b_done = true;
    let both = g.a_done;
    drop(g);
    if both && switches().sync == Wait::Full {
        LIGHT.1.notify_all();
    }
}

fn wait_light(ready: impl Fn(&Light) -> bool, profile: &AtomicU64) {
    wait_light_within(ready, profile, None);
}

fn wait_light_within(ready: impl Fn(&Light) -> bool, profile: &AtomicU64, most: Option<Duration>) -> bool {
    let start = now_us();
    let mine = MY_EPOCH.with(Cell::get);
    let deadline = most.map(|most| Instant::now() + most);
    let mut g = locked(&LIGHT.0);
    let mut met = true;
    while g.epoch == mine && !ready(&g) {
        match deadline {
            None => g = LIGHT.1.wait(g).unwrap_or_else(|e| e.into_inner()),
            Some(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    met = false;
                    break;
                }
                g = LIGHT.1.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
    }
    drop(g);
    let waited = now_us().saturating_sub(start);
    BLOCKED_US.with(|b| b.set(b.get().saturating_add(waited)));
    if switches().profile {
        profile.fetch_add(waited, Ordering::Relaxed);
    }
    met
}

pub(super) fn wait_past_46() {
    if !PAST_46.load(Ordering::Acquire) {
        wait_light(|g| g.past_46, &PROFILE_B_WAIT_US);
    }
}

pub(super) fn wait_for_c(four_way: bool) {
    let mode = switches().sync;
    let ready = A1_DONE.load(Ordering::Acquire)
        && match mode {
            Wait::None | Wait::Past46 => PAST_46.load(Ordering::Acquire),
            Wait::Past47 => PAST_47.load(Ordering::Acquire),
            Wait::Full => A_DONE.load(Ordering::Acquire) && B_DONE.load(Ordering::Acquire),
        };
    if ready {
        return;
    }
    let met = wait_light_within(
        |g| {
            g.a1_done
                && match mode {
                    Wait::None | Wait::Past46 => g.past_46,
                    Wait::Past47 => g.past_47,
                    Wait::Full => g.a_done && g.b_done,
                }
        },
        &PROFILE_C_WAIT_US,
        four_way.then_some(C_AFTER_A1_MOST),
    );
    if !met {
        let n = C_TIMEOUTS.fetch_add(1, Ordering::Relaxed) + 1;
        if n == 1 || n.is_power_of_two() {
            tracing::warn!(
                "render phases: lighting part C waited {} ms for its producers and went on ({n} so far)",
                C_AFTER_A1_MOST.as_millis()
            );
        }
    }
}

pub(super) fn wait_a_done() {
    if !A_DONE.load(Ordering::Acquire) {
        wait_light(|g| g.a_done, &PROFILE_B_WAIT_US);
    }
}

pub(super) fn p11_reset(ready: bool) {
    let mut g = locked(&P11.0);
    g.0 = g.0.wrapping_add(1);
    g.1 = ready;
    P11_EPOCH.store(g.0, Ordering::Release);
    P11_READY.store(ready, Ordering::Release);
    drop(g);
    P11.1.notify_all();
}

pub(super) fn p11_ready() -> bool {
    P11_READY.load(Ordering::Acquire)
}

pub(super) fn p11_signal() {
    if P11_READY.swap(true, Ordering::AcqRel) {
        return;
    }
    locked(&P11.0).1 = true;
    P11.1.notify_all();
}

pub(super) fn p11_wait() {
    if P11_READY.load(Ordering::Acquire) {
        return;
    }
    let mine = P11_EPOCH.load(Ordering::Acquire);
    let mut g = locked(&P11.0);
    while g.0 == mine && !g.1 {
        g = P11.1.wait(g).unwrap_or_else(|e| e.into_inner());
    }
}

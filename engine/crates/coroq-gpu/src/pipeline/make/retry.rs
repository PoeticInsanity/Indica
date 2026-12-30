// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::E_OUTOFMEMORY;

use super::{HostPipeline, Pending};
use crate::pipeline::pressure;

pub(in crate::pipeline) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PIPELINE_OOM_RETRY").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "pipelines: one the host refuses for want of memory, its device live, is made again once the commit \
             has room (COROQ_PIPELINE_OOM_RETRY, =0: refused for the run)"
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    ForMemory,
    WithRoom,
}

thread_local! {
    static REFUSED: Cell<Option<Refusal>> = const { Cell::new(None) };
    static INJECT: Cell<bool> = const { Cell::new(false) };
}

const REFUSAL_ROOM_MB: u64 = 4096;

fn refusal_room_mb() -> u64 {
    static MB: OnceLock<u64> = OnceLock::new();
    *MB.get_or_init(|| room_of(std::env::var("COROQ_PIPELINE_OOM_REFUSAL_ROOM_MB").ok().as_deref()))
}

fn room_of(value: Option<&str>) -> u64 {
    value.and_then(|v| v.trim().parse().ok()).unwrap_or(REFUSAL_ROOM_MB)
}

fn compiler_refusal(margin_mb: u64, room_mb: u64, card_short: bool) -> bool {
    room_mb > 0 && margin_mb >= room_mb && !card_short
}

const REFUSAL_TRIES: u32 = 2;

fn refusal_tries() -> u32 {
    static TRIES: OnceLock<u32> = OnceLock::new();
    *TRIES.get_or_init(|| tries_of(std::env::var("COROQ_PIPELINE_OOM_REFUSAL_TRIES").ok().as_deref()))
}

fn tries_of(value: Option<&str>) -> u32 {
    value.and_then(|v| v.trim().parse().ok()).unwrap_or(REFUSAL_TRIES)
}

static COMPILER_REFUSED: AtomicU64 = AtomicU64::new(0);

pub(in crate::pipeline) fn for_memory(error: &windows::core::Error) -> bool {
    if error.code() != E_OUTOFMEMORY || !on() || !device_live() {
        return false;
    }
    let margin = commit_margin_mb();
    if compiler_refusal(margin, refusal_room_mb(), crate::memory::card_budget::room_short(64 << 20)) {
        if COMPILER_REFUSED.fetch_add(1, Relaxed) == 0 {
            tracing::warn!(
                commit_margin_mb = margin,
                tries = refusal_tries(),
                "pipelines: the driver refused a pipeline for want of memory with {margin} MB of commit room and room \
                 on the card: taken for its compiler's refusal, the other pipelines not held back, its other form \
                 tried where it has one (COROQ_PIPELINE_OOM_REFUSAL_ROOM_MB, 4096 by default, 0: always memory); \
                 without one it is tried again this many times (COROQ_PIPELINE_OOM_REFUSAL_TRIES)"
            );
        }
        REFUSED.set((refusal_tries() > 0).then_some(Refusal::WithRoom));
        return false;
    }
    REFUSED.set(Some(Refusal::ForMemory));
    super::super::guard::stop();
    true
}

pub(in crate::pipeline) fn begin() {
    REFUSED.set(None);
}

pub(super) fn refusal() -> Option<Refusal> {
    REFUSED.take()
}

fn device_live() -> bool {
    #[cfg(test)]
    if let Some(live) = TEST_DEVICE.with(|d| {
        d.borrow()
            .as_ref()
            .map(|d| unsafe { d.GetDeviceRemovedReason() }.is_ok())
    }) {
        return live;
    }
    crate::host::host().is_some_and(|h| unsafe { h.device.GetDeviceRemovedReason() }.is_ok())
}

#[cfg(test)]
type TestDevice = Option<windows::Win32::Graphics::Direct3D12::ID3D12Device>;

#[cfg(test)]
thread_local! {
    static TEST_DEVICE: std::cell::RefCell<TestDevice> = const { std::cell::RefCell::new(None) };
}

fn inject_at() -> Option<u64> {
    static AT: OnceLock<Option<u64>> = OnceLock::new();
    *AT.get_or_init(|| {
        let value = std::env::var("COROQ_PIPELINE_OOM_TEST").ok();
        let at = value
            .and_then(|v| v.trim().parse().ok())
            .filter(|&n: &u64| n > 0);
        if let Some(n) = at {
            tracing::warn!(
                n,
                "pipelines: making {n} of a used pipeline is refused for want of memory, once \
                 (COROQ_PIPELINE_OOM_TEST)"
            );
        }
        at
    })
}

pub(super) struct Injection(bool);

impl Injection {
    pub(super) fn begin(used: bool) -> Injection {
        static SEEN: AtomicU64 = AtomicU64::new(0);
        let on = used && inject_at().is_some_and(|n| SEEN.fetch_add(1, Relaxed) + 1 == n);
        if on {
            INJECT.set(true);
        }
        Injection(on)
    }

    pub(super) fn on(&self) -> bool {
        self.0
    }
}

impl Drop for Injection {
    fn drop(&mut self) {
        if self.0 {
            INJECT.set(false);
        }
    }
}

pub(in crate::pipeline) fn injected() -> Option<windows::core::Error> {
    if INJECT.get() {
        return Some(windows::core::Error::new(
            E_OUTOFMEMORY,
            "refused for want of memory by COROQ_PIPELINE_OOM_TEST",
        ));
    }
    held_back(commit_margin_mb()).then(|| {
        HELD_BACK.fetch_add(1, Relaxed);
        windows::core::Error::new(
            E_OUTOFMEMORY,
            "held back in the commit's emergency (COROQ_PIPELINE_EMERGENCY_HOLD)",
        )
    })
}

pub(crate) const EMERGENCY_MB: u64 = 768;

fn hold_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_PIPELINE_EMERGENCY_HOLD").map_or(true, |v| v.trim() != "0"))
}

pub(in crate::pipeline) fn held_back(margin_mb: u64) -> bool {
    margin_mb < EMERGENCY_MB && hold_on()
}

static HELD_BACK: AtomicU64 = AtomicU64::new(0);

pub(crate) const COMPILE_MB: u64 = 384;

fn slots_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_PIPELINE_COMMIT_SLOTS").map_or(true, |v| v.trim() != "0"))
}

pub(in crate::pipeline) fn slots_for(margin_mb: u64, limit_mb: u64) -> u64 {
    let threshold = crate::memory::commit::margin_threshold_mb(limit_mb);
    if threshold == 0 || margin_mb >= threshold {
        return u64::MAX;
    }
    compile_slots(margin_mb)
}

fn compile_slots(free_mb: u64) -> u64 {
    (free_mb.saturating_sub(EMERGENCY_MB) / COMPILE_MB).max(1)
}

fn free_ram_mb(room: &crate::memory::commit::Room) -> Option<u64> {
    let counts = crate::memory::commit::physical_budgets_on() && !crate::pipeline::offline::by_measure();
    counts.then(|| room.available_mb.saturating_mul(super::ram_weight()))
}

fn must_wait(in_flight: u64, margin_mb: u64, limit_mb: u64, ram_mb: Option<u64>) -> bool {
    let slots = slots_for(margin_mb, limit_mb);
    in_flight >= ram_mb.map_or(slots, |free| slots.min(compile_slots(free)))
}

static IN_FLIGHT: Mutex<u64> = Mutex::new(0);
static SLOT_FREED: Condvar = Condvar::new();
static SLOT_WAITS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LAST_BEGUN: Mutex<Option<(String, Instant)>> = Mutex::new(None);

thread_local! {
    static IN_SLOT: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::pipeline) struct Slot(bool);

impl Drop for Slot {
    fn drop(&mut self) {
        if !self.0 {
            return;
        }
        IN_SLOT.set(false);
        let mut n = IN_FLIGHT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *n = n.saturating_sub(1);
        drop(n);
        SLOT_FREED.notify_all();
    }
}

fn slot(name: &str) -> Slot {
    if !slots_on() || IN_SLOT.get() {
        return Slot(false);
    }
    let began = Instant::now();
    let mut waited = false;
    let mut n = IN_FLIGHT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    while *n > 0 && {
        let r = crate::memory::commit::room();
        must_wait(*n, r.margin_mb, r.limit_mb, free_ram_mb(&r))
    } {
        waited = true;
        n = SLOT_FREED
            .wait_timeout(n, Duration::from_millis(50))
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0;
    }
    *n += 1;
    drop(n);
    IN_SLOT.set(true);
    if waited {
        SLOT_WAITS[0].fetch_add(1, Relaxed);
        SLOT_WAITS[1].fetch_add(began.elapsed().as_millis() as u64, Relaxed);
    }
    *LAST_BEGUN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((name.to_owned(), Instant::now()));
    Slot(true)
}

pub(in crate::pipeline) fn driver_slot(name: &str) -> windows::core::Result<Slot> {
    match pressure::driver_limit() {
        None => Ok(slot(name)),
        Some(limit) => free_slot(name, limit, 0).ok_or_else(pressure::defer),
    }
}

pub(in crate::pipeline) fn slot_to_spare(name: &str) -> Option<Slot> {
    free_slot(name, pressure::driver_limit().unwrap_or(usize::MAX), 1)
}

fn free_slot(name: &str, limit: usize, left_free: u64) -> Option<Slot> {
    if limit == 0 {
        return None;
    }
    if IN_SLOT.get() {
        return Some(Slot(false));
    }
    let r = crate::memory::commit::room();
    let ram = free_ram_mb(&r);
    let mut n = IN_FLIGHT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let taken = *n + left_free;
    if taken >= limit as u64 || (slots_on() && must_wait(taken, r.margin_mb, r.limit_mb, ram)) {
        return None;
    }
    *n += 1;
    drop(n);
    IN_SLOT.set(true);
    *LAST_BEGUN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        Some((name.to_owned(), Instant::now()));
    Some(Slot(true))
}

pub(crate) fn slot_counts() -> (u64, u64, u64, Option<(String, u64)>) {
    let n = *IN_FLIGHT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let last = LAST_BEGUN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|(name, at)| (name.clone(), at.elapsed().as_millis() as u64));
    (n, SLOT_WAITS[0].load(Relaxed), SLOT_WAITS[1].load(Relaxed), last)
}

pub(crate) fn held_back_counts() -> (u64, u64) {
    (HELD_BACK.load(Relaxed), COUNTS[DROPPED].load(Relaxed))
}

fn commit_margin_mb() -> u64 {
    crate::memory::commit::room().margin_mb
}

static COUNTS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
const REFUSED_N: usize = 0;
const ASKED: usize = 1;
const MADE: usize = 2;
const REFUSED_AGAIN: usize = 3;
const GAVE_UP: usize = 4;
const DROPPED: usize = 5;
const SERVED: usize = 6;

static ANY: AtomicBool = AtomicBool::new(false);
static KEYS: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub(super) fn after_refusal(p: &Pending, refusal: Option<Refusal>, injected: bool) {
    if refusal.is_none() && !injected {
        return;
    }
    COUNTS[REFUSED_N].fetch_add(1, Relaxed);
    KEYS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashSet::new)
        .insert(p.key.clone());
    ANY.store(true, Relaxed);
    let asked = refusal.is_some() && retrier().is_some_and(|r| r.ask(&p.key));
    tracing::warn!(
        key = %p.key,
        injected,
        asked_again = asked,
        commit_margin_mb = margin_mb(),
        "pipelines: the host refused a pipeline for want of memory, its device live; {}",
        if asked && refusal == Some(Refusal::WithRoom) {
            "it is tried again soon, the memory may have been short for an instant, its draws and dispatches dropped \
             until then"
        } else if asked {
            "it is made again once the commit has room, its draws and dispatches dropped until then"
        } else {
            "it stays refused for the run (COROQ_PIPELINE_OOM_RETRY=0, the run's cap, or a removed device)"
        }
    );
}

pub(super) fn made_again(p: &Pending) -> Option<&HostPipeline> {
    if let Some(made) = p.retried.get() {
        COUNTS[SERVED].fetch_add(1, Relaxed);
        return Some(&**made);
    }
    if ANY.load(Relaxed)
        && KEYS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|k| k.contains(&p.key))
    {
        COUNTS[DROPPED].fetch_add(1, Relaxed);
    }
    None
}

pub(in crate::pipeline) fn say_soon() {
    if !ANY.load(Relaxed) {
        return;
    }
    static SAID: Mutex<(Option<Instant>, [u64; 7])> = Mutex::new((None, [0; 7]));
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let now: [u64; 7] = std::array::from_fn(|i| COUNTS[i].load(Relaxed));
    if now == said.1
        || said
            .0
            .is_some_and(|at| at.elapsed() < Duration::from_secs(10))
    {
        return;
    }
    *said = (Some(Instant::now()), now);
    drop(said);
    tracing::info!(
        refused = now[REFUSED_N],
        asked_again = now[ASKED],
        made_again = now[MADE],
        refused_again = now[REFUSED_AGAIN],
        given_up = now[GAVE_UP],
        dropped_while_refused = now[DROPPED],
        served_once_made_again = now[SERVED],
        "pipelines refused for want of memory since the start: refused, asked again, made again, refused again \
         for another reason, given up; their draws and dispatches dropped while refused, and served once made again"
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Attempt {
    Made,
    ForMemory,
    WithRoom,
    Refused,
}

fn lasts() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PIPELINE_OOM_RETRY_LASTS").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "pipelines: one refused for want of memory at each attempt is {} (COROQ_PIPELINE_OOM_RETRY_LASTS)",
            if on { "tried again about once a minute for as long as the game runs" } else { "given up after 3, and 64 a run at most are tried" }
        );
        on
    })
}

#[derive(Clone, Copy)]
struct Rules {
    delay: Duration,
    gap: Duration,
    poll: Duration,
    most: u64,
    tries: u32,
    with_room: u32,
    lasts: bool,
}

const RULES: Rules = Rules {
    delay: Duration::from_secs(2),
    gap: Duration::from_millis(500),
    poll: Duration::from_millis(250),
    most: 64,
    tries: 3,
    with_room: REFUSAL_TRIES,
    lasts: false,
};

const WAITING_MOST: usize = 4096;

const DOUBLINGS_MOST: u32 = 5;

impl Rules {
    fn full(&self, state: &State) -> bool {
        if self.lasts { state.asks.len() >= WAITING_MOST } else { state.taken >= self.most }
    }

    fn again_after(&self, tries: u32) -> Option<Duration> {
        (self.lasts || tries < self.tries).then(|| self.wait(tries))
    }

    fn wait(&self, tries: u32) -> Duration {
        self.delay * 2u32.pow(tries.min(DOUBLINGS_MOST))
    }
}

const ROOM_MB: u64 = 1024;

struct Ask {
    key: String,
    due: Instant,
    tries: u32,
    with_room: u32,
    asked: Instant,
    room_since: Option<Instant>,
}

struct State {
    asks: Vec<Ask>,
    trying: Option<String>,
    taken: u64,
}

impl State {
    fn holds(&self, key: &str) -> bool {
        self.trying.as_deref() == Some(key) || self.asks.iter().any(|a| a.key == key)
    }

    fn try_now(&mut self, at: usize) -> Ask {
        let ask = self.asks.swap_remove(at);
        self.trying = Some(ask.key.clone());
        ask
    }
}

type Remake = Box<dyn Fn(&str) -> Attempt + Send + Sync>;
type Check = Box<dyn Fn() -> bool + Send + Sync>;

pub(super) struct Retrier {
    rules: Rules,
    state: Mutex<State>,
    wake: Condvar,
    remake: Remake,
    room: Check,
    live: Check,
}

impl Retrier {
    fn start(rules: Rules, remake: Remake, room: Check, live: Check) -> Option<&'static Retrier> {
        let retrier: &'static Retrier = Box::leak(Box::new(Retrier {
            rules,
            state: Mutex::new(State {
                asks: Vec::new(),
                trying: None,
                taken: 0,
            }),
            wake: Condvar::new(),
            remake,
            room,
            live,
        }));
        match std::thread::Builder::new()
            .name("coroq-pipeline-retry".into())
            .spawn(|| retrier.run())
        {
            Ok(_) => Some(retrier),
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "pipelines: no thread to make again those refused for want of memory"
                );
                None
            }
        }
    }

    pub(super) fn ask(&self, key: &str) -> bool {
        if !(self.live)() {
            return false;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.asks.iter().any(|a| a.key == key) {
            return false;
        }
        if self.rules.full(&state) {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    taken = state.taken,
                    waiting = state.asks.len(),
                    "pipelines: no more of those refused for want of memory are taken to be made again; the next ones \
                     stay refused"
                );
            });
            return false;
        }
        state.taken += 1;
        let now = Instant::now();
        state.asks.push(Ask {
            key: key.to_owned(),
            due: now + self.rules.delay,
            tries: 0,
            with_room: 0,
            asked: now,
            room_since: None,
        });
        COUNTS[ASKED].fetch_add(1, Relaxed);
        self.wake.notify_one();
        true
    }

    fn run(&'static self) {
        let mut next = Instant::now();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if state.asks.is_empty() {
                state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            if !(self.live)() {
                let n = state.asks.len() as u64;
                state.asks.clear();
                COUNTS[GAVE_UP].fetch_add(n, Relaxed);
                tracing::info!(
                    n,
                    "pipelines: the device is removed, none of those refused for want of memory is made again"
                );
                continue;
            }
            let now = Instant::now();
            let due = state
                .asks
                .iter()
                .map(|a| a.due)
                .min()
                .unwrap_or(now)
                .max(next);
            if due > now {
                state = self
                    .wake
                    .wait_timeout(state, due - now)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
                continue;
            }
            if !(self.room)() {
                for a in &mut state.asks {
                    a.room_since = None;
                }
                state = self
                    .wake
                    .wait_timeout(state, self.rules.poll)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
                continue;
            }
            drop(state);
            let limit = pressure::limit();
            state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            for a in state.asks.iter_mut().filter(|a| a.due <= now) {
                a.room_since.get_or_insert(now);
            }
            let Some(at) = (0..state.asks.len())
                .filter(|&i| state.asks[i].due <= now)
                .min_by_key(|&i| state.asks[i].due)
            else {
                continue;
            };
            let Ok(Some((ask, permit))) =
                pressure::take(limit, || Some(state.try_now(at)))
            else {
                state = self
                    .wake
                    .wait_timeout(state, self.rules.poll)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
                continue;
            };
            drop(state);
            let attempt = (self.remake)(&ask.key);
            drop(permit);
            let ended = Instant::now();
            next = ended + self.rules.gap;
            let tries = ask.tries + 1;
            let room_ms = ask
                .room_since
                .map_or(0, |t| ended.duration_since(t).as_millis() as u64);
            state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.trying = None;
            if pressure::take_deferred() {
                state.asks.push(Ask {
                    due: next,
                    room_since: None,
                    ..ask
                });
                continue;
            }
            let since_refused = ended.duration_since(ask.asked).as_secs_f64();
            match attempt {
                Attempt::Made => {
                    COUNTS[MADE].fetch_add(1, Relaxed);
                    tracing::info!(
                        key = %ask.key,
                        tries,
                        s_since_refused = format_args!("{since_refused:.1}"),
                        ms_since_room = room_ms,
                        commit_margin_mb = margin_mb(),
                        "pipelines: a pipeline the host refused for want of memory is made again, and \
                         served from now on"
                    );
                }
                Attempt::ForMemory => {
                    let again = self.rules.again_after(tries);
                    if tries == self.rules.tries {
                        tracing::warn!(
                            key = %ask.key,
                            tries,
                            "pipelines: refused for want of memory at each attempt, {}",
                            if again.is_some() { "it is tried again about once a minute" } else { "it stays refused for the run" }
                        );
                    }
                    match again {
                        Some(delay) => state.asks.push(Ask { due: ended + delay, tries, room_since: None, ..ask }),
                        None => {
                            COUNTS[GAVE_UP].fetch_add(1, Relaxed);
                        }
                    }
                }
                Attempt::WithRoom if ask.with_room + 1 < self.rules.with_room => {
                    let with_room = ask.with_room + 1;
                    state.asks.push(Ask {
                        due: ended + self.rules.wait(with_room),
                        tries,
                        with_room,
                        room_since: None,
                        ..ask
                    });
                }
                Attempt::WithRoom => {
                    COUNTS[GAVE_UP].fetch_add(1, Relaxed);
                    tracing::warn!(
                        key = %ask.key,
                        tries,
                        commit_margin_mb = margin_mb(),
                        "pipelines: refused again for want of memory with room to spare, this is the compiler's \
                         refusal; it stays refused for the run"
                    );
                }
                Attempt::Refused => {
                    COUNTS[REFUSED_AGAIN].fetch_add(1, Relaxed);
                    tracing::warn!(
                        key = %ask.key,
                        tries,
                        "pipelines: made again after a refusal for want of memory, the host refused it for \
                         another reason; it stays refused for the run"
                    );
                }
            }
        }
    }
}

pub(super) fn holds(key: &str) -> bool {
    ANY.load(Relaxed)
        && retrier().is_some_and(|r| r.state.lock().unwrap_or_else(|e| e.into_inner()).holds(key))
}

fn retrier() -> Option<&'static Retrier> {
    static RETRIER: OnceLock<Option<&'static Retrier>> = OnceLock::new();
    *RETRIER.get_or_init(|| {
        if !on() {
            return None;
        }
        let rules = Rules { lasts: lasts(), with_room: refusal_tries(), ..RULES };
        Retrier::start(rules, Box::new(remake), Box::new(room), Box::new(live))
    })
}

fn remake(key: &str) -> Attempt {
    let Some(p) = super::SHARED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|s| s.get(key).cloned())
    else {
        return Attempt::Refused;
    };
    if p.retried.get().is_some() {
        return Attempt::Made;
    }
    super::BUSY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let made = match &p.base {
        None => HostPipeline::with_replacements(&p.shaders, p.graphics.as_deref(), false).ok(),
        Some(base) => HostPipeline::with_replacements(&p.shaders, base.graphics.as_deref(), true).ok(),
    };
    super::BUSY.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    let refusal = refusal();
    match made {
        Some(made) => {
            if p.retried.set(Box::new(made)).is_ok() && p.feeds_calls() {
                crate::submission::indirect::unwritten::made_again();
            }
            Attempt::Made
        }
        None => match refusal {
            Some(Refusal::ForMemory) => Attempt::ForMemory,
            Some(Refusal::WithRoom) => Attempt::WithRoom,
            None => Attempt::Refused,
        },
    }
}

fn room() -> bool {
    margin_mb() >= ROOM_MB
        && super::super::guard::card_cap().is_none_or(|c| (super::making_now() as usize) < c.cap)
}

fn live() -> bool {
    !super::STOPPING.load(std::sync::atomic::Ordering::Acquire) && device_live()
}

fn margin_mb() -> u64 {
    commit_margin_mb()
}

#[cfg(test)]
mod refusal_tests {
    use super::{REFUSAL_ROOM_MB, REFUSAL_TRIES, compiler_refusal, room_of, tries_of};

    #[test]
    fn out_of_memory_with_gigabytes_of_room_is_the_compilers_refusal() {
        assert!(compiler_refusal(23_663, REFUSAL_ROOM_MB, false));
        assert!(!compiler_refusal(23_663, REFUSAL_ROOM_MB, true));
        assert!(!compiler_refusal(4095, REFUSAL_ROOM_MB, false));
        assert!(!compiler_refusal(23_663, 0, false));
        assert_eq!(room_of(None), REFUSAL_ROOM_MB);
        assert_eq!(room_of(Some(" 0 ")), 0);
        assert_eq!(room_of(Some("x")), REFUSAL_ROOM_MB);
        assert_eq!([None, Some("x"), Some(" 0 "), Some("5")].map(tries_of), [REFUSAL_TRIES, REFUSAL_TRIES, 0, 5]);
    }
}

#[cfg(test)]
mod held_tests {
    use super::*;

    #[test]
    fn a_key_is_held_from_its_ask_to_the_end_of_its_last_attempt() {
        let now = Instant::now();
        let ask =
            |key: &str| Ask { key: key.to_owned(), due: now, tries: 0, with_room: 0, asked: now, room_since: None };
        let mut state = State { asks: vec![ask("a"), ask("b")], trying: None, taken: 2 };
        assert!(state.holds("a") && state.holds("b") && !state.holds("c"));
        let tried = state.try_now(0);
        assert_eq!((tried.key.as_str(), state.asks.len()), ("a", 1));
        assert!(state.holds("a") && state.holds("b"));
        state.trying = None;
        assert!(!state.holds("a") && state.holds("b"));
    }
}

#[cfg(test)]
mod whole_tests {
    use std::sync::Arc;

    use super::super::{MAKING, SHARED};
    use super::*;
    use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
    use crate::submission::list::missing_tests::program;

    #[test]
    fn a_program_refused_as_memory_ran_out_for_an_instant_is_there_soon_after() {
        const NAME: &str = "a_program_refused_as_memory_ran_out_for_an_instant_is_there_soon_after";
        if !is_the_child() {
            for tries in ["2", "0"] {
                let run = a_process_for(module_path!(), NAME, true)
                    .env("COROQ_PIPELINE_OOM_TEST", "1")
                    .env("COROQ_PIPELINE_OOM_REFUSAL_ROOM_MB", "1")
                    .env("COROQ_PIPELINE_OOM_REFUSAL_TRIES", tries)
                    .output()
                    .expect("the test in a process of its own");
                let (said, wrong) = (String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
                assert!(run.status.success() && said.contains("1 passed"), "{tries}: {said}\n{wrong}");
            }
            return;
        }
        crate::host::install_warp();
        let p = Arc::new(Pending::new(vec![program(1)], None));
        p.asked.store(0, Relaxed);
        p.queue_state.store(MAKING, Relaxed);
        SHARED.lock().unwrap().get_or_insert_with(Default::default).insert(p.key.clone(), p.clone());
        assert!(p.make() && !p.available());
        let tried_again = refusal_tries() > 0;
        assert_eq!(p.refused(), !tried_again);
        let since = Instant::now();
        while tried_again && !p.available() && since.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!((p.available(), p.refused()), (tried_again, !tried_again));
    }
}

#[cfg(test)]
mod lasting_tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;

    const SOON: Rules = Rules {
        delay: Duration::from_millis(1),
        gap: Duration::ZERO,
        poll: Duration::from_millis(1),
        most: 4,
        tries: 3,
        with_room: 2,
        lasts: true,
    };

    type Tried = Arc<Mutex<HashMap<String, (u32, bool)>>>;

    fn a_pc_that_answers(rules: Rules, answers: Vec<Attempt>) -> (&'static Retrier, Tried) {
        let tried = Tried::default();
        let noted = tried.clone();
        let remake = move |key: &str| {
            let mut tried = noted.lock().unwrap();
            let (times, made) = tried.entry(key.to_owned()).or_default();
            let answer = answers.get(*times as usize).copied().unwrap_or(Attempt::Made);
            *times += 1;
            *made = answer == Attempt::Made;
            answer
        };
        (Retrier::start(rules, Box::new(remake), Box::new(|| true), Box::new(|| true)).expect("a thread"), tried)
    }

    fn a_pc_short_of_memory(rules: Rules, refusals: u32) -> (&'static Retrier, Tried) {
        a_pc_that_answers(rules, vec![Attempt::ForMemory; refusals as usize])
    }

    fn settled(tried: &Tried, key: &str, refusals: u32) -> bool {
        let since = Instant::now();
        loop {
            match tried.lock().unwrap().get(key) {
                Some(&(_, true)) => return true,
                Some(&(times, false)) if times > refusals => return false,
                _ if since.elapsed() > Duration::from_secs(20) => return false,
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_pipeline_refused_for_memory_is_made_as_soon_as_the_pc_has_some_however_late() {
        let (retrier, tried) = a_pc_short_of_memory(SOON, 8);
        assert!(retrier.ask("late"));
        assert!(settled(&tried, "late", 8), "{:?}", tried.lock().unwrap());
        let (retrier, tried) = a_pc_short_of_memory(Rules { lasts: false, ..SOON }, 8);
        assert!(retrier.ask("late"));
        assert!(!settled(&tried, "late", 2));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(tried.lock().unwrap().get("late"), Some(&(3, false)), "given up for the run");
    }

    #[test]
    fn a_pipeline_refused_with_room_to_spare_is_tried_twice_more() {
        let answers = |of: &[Attempt]| {
            let (retrier, tried) = a_pc_that_answers(SOON, of.to_vec());
            assert!(retrier.ask("one"));
            let since = Instant::now();
            while retrier.state.lock().unwrap().holds("one") && since.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(1));
            }
            tried.lock().unwrap().get("one").copied()
        };
        let (room, memory) = (Attempt::WithRoom, Attempt::ForMemory);
        assert_eq!(answers(&[]), Some((1, true)), "the memory was short for an instant");
        assert_eq!(answers(&[room]), Some((2, true)));
        assert_eq!(answers(&[room; 9]), Some((2, false)), "the compiler's refusal");
        assert_eq!(answers(&[memory, memory, memory, memory, room, memory]), Some((7, true)), "short for longer");
        assert_eq!(answers(&[Attempt::Refused; 2]), Some((1, false)));
    }

    #[test]
    fn a_long_run_has_no_end_of_pipelines_to_make_again() {
        let (retrier, tried) = a_pc_short_of_memory(SOON, 0);
        for n in 0..3 * SOON.most {
            let key = format!("pipeline {n}");
            assert!(retrier.ask(&key), "{key}");
            assert!(settled(&tried, &key, 0), "{key}");
        }
        let (retrier, tried) = a_pc_short_of_memory(Rules { lasts: false, ..SOON }, 0);
        let taken = (0..3 * SOON.most).take_while(|n| retrier.ask(&format!("pipeline {n}"))).count();
        assert_eq!(taken as u64, SOON.most, "{:?}", tried.lock().unwrap());
    }

    #[test]
    fn what_waits_is_bounded_and_the_wait_grows_to_a_minute() {
        let now = Instant::now();
        let ask = |n: usize| Ask { key: n.to_string(), due: now, tries: 0, with_room: 0, asked: now, room_since: None };
        let mut state = State { asks: (1..WAITING_MOST).map(ask).collect(), trying: None, taken: 1 << 20 };
        let rules = Rules { lasts: true, ..RULES };
        assert!(!rules.full(&state) && RULES.full(&state));
        state.asks.push(ask(0));
        assert!(rules.full(&state));
        let waits = |rules: Rules| [1, 2, 3, 4, 5, 60].map(|tries| rules.again_after(tries).map(|d| d.as_secs()));
        assert_eq!(waits(RULES), [Some(4), Some(8), None, None, None, None]);
        assert_eq!(waits(rules), [Some(4), Some(8), Some(16), Some(32), Some(64), Some(64)]);
    }
}

pub(crate) mod graphics;

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::diag::{long_present, long_send};

const PATIENCE: Duration = Duration::from_millis(250);

struct Gate {
    held: Mutex<bool>,
    freed: Condvar,
    holder: AtomicU32,
}

impl Gate {
    const fn new() -> Gate {
        Gate { held: Mutex::new(false), freed: Condvar::new(), holder: AtomicU32::new(0) }
    }
}

static ONE: Gate = Gate::new();
static APART: Gate = Gate::new();
static WAITED: AtomicU64 = AtomicU64::new(0);
static WAITED_NS: AtomicU64 = AtomicU64::new(0);
static OUTSIDE: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| match std::env::var("COROQ_QUEUE_LOCK").ok().as_deref().map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => crate::submission::record_workers::enabled(),
    })
}

pub(crate) fn serial<R>(call: impl FnOnce() -> R) -> R {
    if !INSIDE.get() && !graphics::inside() {
        super::issue::unlined_call();
    }
    if !on() || INSIDE.get() {
        return call();
    }
    let _turn = Turn::take(&ONE);
    call()
}

fn apart_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| apart_by(std::env::var("COROQ_FG_PRESENT_APART").ok().as_deref()))
}

fn apart_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) fn serial_apart<R>(own: bool, call: impl FnOnce() -> R) -> R {
    if !INSIDE.get() && !graphics::inside() {
        super::issue::unlined_call();
    }
    if !on() || INSIDE.get() {
        return call();
    }
    let _turn = Turn::take(gate_for(own, apart_asked()));
    call()
}

fn gate_for(own: bool, apart: bool) -> &'static Gate {
    if own && apart { &APART } else { &ONE }
}

struct Turn {
    gate: &'static Gate,
    held: bool,
}

impl Turn {
    fn take(gate: &'static Gate) -> Self {
        let started = Instant::now();
        let mut held = gate.held.lock().unwrap_or_else(|e| e.into_inner());
        let mut waited = false;
        let _part = held.then(|| long_present::inside(long_present::Part::QueueTurn));
        let _long = held.then(|| long_send::behind(long_send::Call::EveryTurn, gate.holder.load(Relaxed)));
        while *held {
            waited = true;
            let left = PATIENCE.saturating_sub(started.elapsed());
            if left.is_zero() {
                OUTSIDE.fetch_add(1, Relaxed);
                WAITED_NS.fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
                INSIDE.set(true);
                return Self { gate, held: false };
            }
            held = gate.freed.wait_timeout(held, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        *held = true;
        gate.holder.store(long_send::this_thread(), Relaxed);
        if waited {
            WAITED.fetch_add(1, Relaxed);
            WAITED_NS.fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
        }
        INSIDE.set(true);
        Self { gate, held: true }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        INSIDE.set(false);
        if self.held {
            *self.gate.held.lock().unwrap_or_else(|e| e.into_inner()) = false;
            self.gate.freed.notify_one();
        }
    }
}

pub(crate) fn take(frames: f64) -> (f64, f64, f64) {
    (
        WAITED.swap(0, Relaxed) as f64 / frames,
        WAITED_NS.swap(0, Relaxed) as f64 / frames / 1e6,
        OUTSIDE.swap(0, Relaxed) as f64 / frames,
    )
}

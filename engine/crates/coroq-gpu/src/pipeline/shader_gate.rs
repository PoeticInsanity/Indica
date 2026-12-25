// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use super::Shader;

const SWITCH: &str = "COROQ_SHADER_GATE";
const STRIPES: u64 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    Striped,
    ByProgram,
}

static AT_THE_DRIVER: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static LET_GO: Condvar = Condvar::new();

static HELD: AtomicU64 = AtomicU64::new(0);
static WAITED: AtomicU64 = AtomicU64::new(0);

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = mode_of(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on = mode != Mode::Off,
            by_program = mode == Mode::ByProgram,
            "pipelines: creations that share a program reach the driver one at a time, those that share none never wait \
             for each other ({SWITCH}=striped: as before, a creation also waits for one in {STRIPES} of the others; 0 off)"
        );
        mode
    })
}

fn mode_of(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("0") => Mode::Off,
        Some("striped") => Mode::Striped,
        _ => Mode::ByProgram,
    }
}

thread_local! {
    static FAMILY: RefCell<Option<Vec<u64>>> = const { RefCell::new(None) };
    static HOLDING: Cell<bool> = const { Cell::new(false) };
}

fn number(hash: &str, mode: Mode) -> u64 {
    let h = hash.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    if mode == Mode::Striped { h % STRIPES } else { h }
}

fn numbers<'a>(hashes: impl IntoIterator<Item = &'a str>, mode: Mode) -> Option<Vec<u64>> {
    if mode == Mode::Off {
        return None;
    }
    let mut out: Vec<u64> = hashes.into_iter().map(|hash| number(hash, mode)).collect();
    out.sort_unstable();
    out.dedup();
    Some(out)
}

pub(crate) struct Scope {
    previous: Option<Vec<u64>>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        let previous = self.previous.take();
        FAMILY.with_borrow_mut(|f| *f = previous);
    }
}

pub(crate) fn scope(shaders: &[Arc<Shader>]) -> Scope {
    scope_hashes(shaders.iter().map(|s| s.hash.as_str()))
}

pub(crate) fn scope_hashes<'a>(hashes: impl IntoIterator<Item = &'a str>) -> Scope {
    let family = numbers(hashes, mode());
    let previous = FAMILY.with_borrow_mut(|f| std::mem::replace(f, family));
    Scope { previous }
}

pub(crate) struct Held {
    programs: Vec<u64>,
    of_this_thread: PhantomData<*const ()>,
}

impl Drop for Held {
    fn drop(&mut self) {
        at_the_driver().retain(|one| !self.programs.contains(one));
        LET_GO.notify_all();
        HOLDING.set(false);
    }
}

fn at_the_driver() -> MutexGuard<'static, Vec<u64>> {
    AT_THE_DRIVER.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock(programs: Vec<u64>) -> Option<Held> {
    if programs.is_empty() || HOLDING.get() {
        return None;
    }
    let mut waited = false;
    let mut busy = at_the_driver();
    while programs.iter().any(|one| busy.contains(one)) {
        waited = true;
        busy = LET_GO.wait(busy).unwrap_or_else(PoisonError::into_inner);
    }
    busy.extend_from_slice(&programs);
    drop(busy);
    HOLDING.set(true);
    HELD.fetch_add(1, Relaxed);
    if waited && WAITED.fetch_add(1, Relaxed) == 0 {
        note_first_wait();
    }
    Some(Held { programs, of_this_thread: PhantomData })
}

fn note_first_wait() {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!("pipelines: a creation waited for another one sharing a program ({SWITCH})");
    }
}

pub(crate) fn hold() -> Option<Held> {
    lock(FAMILY.with_borrow(|f| f.clone())?)
}

pub(crate) fn release<T>(shaders: &[Arc<Shader>], value: T) {
    release_hashes(shaders.iter().map(|s| s.hash.as_str()), value);
}

pub(crate) fn release_hashes<'a, T>(hashes: impl IntoIterator<Item = &'a str>, value: T) {
    let _held = numbers(hashes, mode()).and_then(lock);
    crate::host::release_warm_pipeline(value);
}

#[cfg(test)]
mod tests;

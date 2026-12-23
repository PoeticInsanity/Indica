// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{OnceLock, Weak};
use std::time::{Duration, Instant};

use super::runtime::{Handle, STILL_BUILDING, result_words, succeeded};
use super::{API, created, lock};
use crate::presentation::upscale::ahead::LOOKS_EVERY;
use crate::presentation::upscale::ngx_lock;

const MOST: Duration = Duration::from_secs(30);

pub(super) fn used() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_XESS_AHEAD").ok().as_deref());
        tracing::info!(
            on,
            "XeSS: {} (COROQ_XESS_AHEAD: on unless 0)",
            if on {
                "its programs are built in the loading, and no picture waits for them for more than half a second"
            } else {
                "its programs are built on the title's thread, at the first picture that needs them"
            }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

static BUILDING: AtomicU32 = AtomicU32::new(0);

pub(crate) fn making() -> bool {
    BUILDING.load(Relaxed) > 0
}

pub(super) struct Told(());

pub(super) fn announce() -> Told {
    BUILDING.fetch_add(1, Relaxed);
    Told(())
}

impl Drop for Told {
    fn drop(&mut self) {
        BUILDING.fetch_sub(1, Relaxed);
    }
}

pub(super) struct Built {
    handle: usize,
    pub(super) flags: u32,
}

impl Built {
    pub(super) fn taken(self) -> Handle {
        let handle = self.handle as Handle;
        std::mem::forget(self);
        handle
    }
}

impl Drop for Built {
    fn drop(&mut self) {
        let Some(api) = API.get() else { return };
        let _held = lock();
        let result = unsafe { (api.destroy)(self.handle as Handle) };
        if !succeeded(result) {
            tracing::warn!(result, "XeSS: a context built ahead could not be destroyed");
        }
    }
}

pub(super) fn build(flags: u32, context: &Weak<AtomicU64>) -> Option<Built> {
    let _inside = ngx_lock::enter().filter(|_| context.strong_count() > 0)?;
    let (api, host) = (API.get()?, crate::host::host()?);
    let (start, state) = api.build?;
    let began = Instant::now();
    let made = {
        let _held = lock();
        created(api, host)
    };
    let not_ahead = |why: String| tracing::warn!("XeSS: its programs are not built ahead: {why}");
    let handle = made.map_err(not_ahead).ok()?;
    let built = Built { handle: handle as usize, flags };
    let called = |call: &dyn Fn() -> i32| {
        let _held = lock();
        call()
    };
    let mut result = called(&|| unsafe { start(handle, std::ptr::null_mut(), false, flags) });
    if succeeded(result) {
        result = STILL_BUILDING;
    }
    while result == STILL_BUILDING && began.elapsed() < MOST {
        std::thread::sleep(LOOKS_EVERY);
        result = called(&|| unsafe { state(handle) });
    }
    if result != STILL_BUILDING && !succeeded(result) {
        not_ahead(format!("{} ({result})", result_words(result)));
        return None;
    }
    tracing::info!(
        flags = format_args!("{flags:#x}"),
        built_ms = format_args!("{:.0}", began.elapsed().as_secs_f64() * 1e3),
        whole = result != STILL_BUILDING,
        "XeSS: its programs are built, off the title's thread"
    );
    Some(built)
}

#[cfg(test)]
mod tests {
    use super::on_of;

    #[test]
    fn the_programs_are_built_ahead_unless_turned_off() {
        assert!(on_of(None) && on_of(Some("1")) && on_of(Some("")));
        assert!(!on_of(Some("0")) && !on_of(Some(" 0 ")));
    }
}

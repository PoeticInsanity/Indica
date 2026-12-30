// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList;

use super::LEASE_OWN;
use crate::diag::turns::Turns;
use crate::submission::allocators::{self, Lease};
use crate::submission::list::notes;
use crate::submission::record_workers;

const SWITCH: &str = "COROQ_LISTS_OPENED_LATE";

#[cfg(test)]
thread_local! {
    pub(crate) static FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(super) fn on() -> bool {
    #[cfg(test)]
    if let Some(on) = FORCED.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let on = *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref(), notes::on());
        tracing::info!(
            on,
            "command lists: a list is opened for the card's driver {} ({SWITCH}, by default as COROQ_LISTS_NOTED)",
            if on { "by the thread that writes its first command there" } else { "by the thread that resets it" }
        );
        on
    });
    on && TURNS.on()
}

fn asked(value: Option<&str>, noted: bool) -> bool {
    match value.map(str::trim) {
        None | Some("") => noted,
        Some(value) => matches!(value, "1" | "on" | "true"),
    }
}

#[derive(Default)]
pub(super) struct Leases {
    held: [Option<Lease>; 2],
    owed: bool,
}

pub(super) type Shared = Arc<Mutex<Leases>>;

pub(super) fn shared(own: Option<Lease>) -> Shared {
    Arc::new(Mutex::new(Leases { held: [own, None], owed: false }))
}

pub(super) fn lock(leases: &Mutex<Leases>) -> MutexGuard<'_, Leases> {
    leases.lock().unwrap_or_else(|e| e.into_inner())
}

impl Leases {
    pub(super) fn none(&self) -> bool {
        self.held[LEASE_OWN].is_none() && !self.owed
    }

    pub(super) fn owe(&mut self) {
        self.held[LEASE_OWN] = None;
        self.owed = true;
    }

    pub(super) fn memory(&self) -> impl Iterator<Item = allocators::Memory> {
        self.held.iter().flatten().map(Lease::memory)
    }

    pub(super) fn closed(&self, side: usize) {
        if let Some(lease) = &self.held[side] {
            lease.closed();
        }
    }

    pub(super) fn open(&mut self, side: usize, list: &ID3D12GraphicsCommandList) -> windows::core::Result<()> {
        self.held[side] = None;
        self.owed &= side != LEASE_OWN;
        let kind = allocators::kind_of(list);
        self.held[side] = Some(allocators::open(kind, list)?);
        Ok(())
    }
}

pub(super) fn closer(leases: &Shared) -> Option<Box<dyn FnOnce() + Send>> {
    let now = lock(leases);
    if now.owed {
        let leases = Arc::clone(leases);
        return Some(Box::new(move || lock(&leases).closed(LEASE_OWN)));
    }
    now.held[LEASE_OWN].as_ref().map(|lease| Box::new(lease.closer()) as Box<dyn FnOnce() + Send>)
}

static BY_WORKER: AtomicU64 = AtomicU64::new(0);
static IN_PLACE: AtomicU64 = AtomicU64::new(0);
static NEVER: AtomicU64 = AtomicU64::new(0);
static NS: AtomicU64 = AtomicU64::new(0);

pub(super) fn opening(leases: Shared, list: ID3D12GraphicsCommandList) -> Box<dyn FnOnce() + Send> {
    Box::new(move || {
        let started = Instant::now();
        let kind = allocators::kind_of(&list);
        let opened = allocators::open(kind, &list);
        let mut now = lock(&leases);
        now.owed = false;
        match opened {
            Ok(lease) => now.held[LEASE_OWN] = Some(lease),
            Err(e) => {
                drop(now);
                crate::host::fail_hr(e.code(), format_args!("a host command list did not reset ({e})"));
            }
        }
        let by = if record_workers::on_stream_worker() { &BY_WORKER } else { &IN_PLACE };
        by.fetch_add(1, Relaxed);
        NS.fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
    })
}

pub(in crate::host) fn never_opened() {
    NEVER.fetch_add(1, Relaxed);
}

#[cfg(test)]
pub(crate) fn opened_for_test() -> [u64; 3] {
    [&BY_WORKER, &IN_PLACE, &NEVER].map(|n| n.load(Relaxed))
}

pub(crate) fn log(frames: f64) {
    let [by_worker, in_place, never, ns] =
        [&BY_WORKER, &IN_PLACE, &NEVER, &NS].map(|n| n.swap(0, Relaxed) as f64 / frames);
    if by_worker + in_place + never > 0.0 {
        tracing::info!(
            "command lists opened late, per frame: {by_worker:.1} by the workers that write them, {in_place:.1} in place, \
             {never:.1} closed empty and never opened; {:.3} ms in all",
            ns / 1e6
        );
    }
}

#[cfg(test)]
mod tests {
    use super::asked;

    #[test]
    fn the_lists_are_opened_late_where_others_record_the_lighting_unless_told_otherwise() {
        for noted in [false, true] {
            assert_eq!([None, Some(""), Some(" ")].map(|value| asked(value, noted)), [noted; 3]);
            assert_eq!([Some("1"), Some(" on "), Some("true")].map(|value| asked(value, noted)), [true; 3]);
            assert_eq!([Some("0"), Some("off")].map(|value| asked(value, noted)), [false; 2]);
        }
    }
}

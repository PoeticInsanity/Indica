// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::AcqRel, Ordering::Release};
use std::time::Instant;

use super::warp;

const SWITCH: &str = "COROQ_FRAME_WARP_AHEAD";

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = super::switch_of(std::env::var(SWITCH).ok().as_deref(), true);
        tracing::info!(
            on,
            "frame warp: its passes are made {} ({SWITCH})",
            if on {
                "by a thread of their own as soon as it is asked for, the pictures shown as drawn until they are ready"
            } else {
                "by the presenting thread, at the first picture that needs them"
            }
        );
        on
    })
}

pub(super) fn ask() {
    if crate::host::made().is_some() {
        ready();
    }
}

pub(super) fn ready() -> bool {
    if warp::tried() || !on() {
        return true;
    }
    let Some(host) = crate::host::made() else {
        return true;
    };
    static ASKED: AtomicBool = AtomicBool::new(false);
    if ASKED.swap(true, AcqRel) {
        return warp::tried();
    }
    let makes = move || {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        let began = Instant::now();
        let made = warp::pipelines(&host.device).is_ok();
        tracing::info!(made, made_ms = began.elapsed().as_millis() as u64, "frame warp: its passes, made by a thread of their own");
    };
    match std::thread::Builder::new().name("coroq-warp-make".to_owned()).spawn(makes) {
        Ok(_) => warp::tried(),
        Err(error) => {
            tracing::warn!(%error, "frame warp: no thread of their own for its passes, the presenting thread makes them");
            ASKED.store(false, Release);
            true
        }
    }
}

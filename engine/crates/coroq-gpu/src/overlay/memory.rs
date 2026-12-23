// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

fn apart() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("COROQ_OVERLAY_MEMORY_BACK").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "overlay: the memory F9, F10 and the signs no longer use goes back {} (COROQ_OVERLAY_MEMORY_BACK: on unless 0)",
            if on { "on a thread of its own" } else { "on the presenting thread, while the picture is drawn" }
        );
        on
    });
    *ON
}

struct Gone(ID3D12Resource);

unsafe impl Send for Gone {}

static BACK: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn back_since() -> [u64; 3] {
    [0, 1, 2].map(|i| BACK[i].swap(0, Relaxed))
}

fn free(gone: Gone) {
    let _step = super::step("memory given back");
    let began = Instant::now();
    drop(gone.0);
    let ns = began.elapsed().as_nanos() as u64;
    BACK[0].fetch_add(1, Relaxed);
    BACK[1].fetch_add(ns, Relaxed);
    BACK[2].fetch_max(ns, Relaxed);
}

fn thread() -> Option<&'static Sender<Gone>> {
    static THREAD: OnceLock<Option<Sender<Gone>>> = OnceLock::new();
    THREAD
        .get_or_init(|| {
            let (hand, handed) = channel::<Gone>();
            std::thread::Builder::new()
                .name("coroq-overlay".into())
                .spawn(move || handed.into_iter().for_each(free))
                .map_err(|e| tracing::warn!(error = %e, "overlay: no thread to give its memory back"))
                .ok()
                .map(|_| hand)
        })
        .as_ref()
}

pub(super) fn ready() {
    let _ = apart().then(thread);
}

pub(super) fn give_back(resource: ID3D12Resource) {
    let gone = Gone(resource);
    match apart().then(thread).flatten() {
        Some(thread) => {
            if let Err(back) = thread.send(gone) {
                free(back.0);
            }
        }
        None => free(gone),
    }
}

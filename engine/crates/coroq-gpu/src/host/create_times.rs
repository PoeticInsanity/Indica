// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::memory::host_pools::Place;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Kind {
    TextureHeap = 0,
    TextureOwn,
    TextureCommitted,
    CopiesBuffer,
    CopiesHeap,
    StructureOwn,
    StructureShared,
}

const KINDS: usize = 7;

impl Kind {
    const ALL: [Kind; KINDS] = [
        Kind::TextureHeap,
        Kind::TextureOwn,
        Kind::TextureCommitted,
        Kind::CopiesBuffer,
        Kind::CopiesHeap,
        Kind::StructureOwn,
        Kind::StructureShared,
    ];

    fn name(self) -> &'static str {
        match self {
            Kind::TextureHeap => "texture pool heaps",
            Kind::TextureOwn => "heaps of one texture",
            Kind::TextureCommitted => "committed textures",
            Kind::CopiesBuffer => "copies' committed buffers",
            Kind::CopiesHeap => "copies' fresh heaps",
            Kind::StructureOwn => "buffers of one ray tracing structure",
            Kind::StructureShared => "buffers shared by ray tracing structures",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Thread {
    Title = 0,
    Layer,
    Submitting,
}

const THREADS: usize = 3;

impl Thread {
    const ALL: [Thread; THREADS] = [Thread::Title, Thread::Layer, Thread::Submitting];

    fn name(self) -> &'static str {
        match self {
            Thread::Title => "title",
            Thread::Layer => "layer",
            Thread::Submitting => "submitting",
        }
    }
}

thread_local! {
    static SUBMITS: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn submitting_thread() {
    SUBMITS.set(true);
}

fn thread_kind() -> Thread {
    if SUBMITS.get() {
        Thread::Submitting
    } else if std::thread::current().name().is_some_and(|n| n.starts_with("coroq-")) {
        Thread::Layer
    } else {
        Thread::Title
    }
}

pub(crate) fn waited_for() -> bool {
    thread_kind() != Thread::Layer
}

pub(crate) const OVER_MS: [u64; 3] = [5, 20, 100];

const FIELDS: usize = 6;

static COUNTS: [[[AtomicU64; FIELDS]; THREADS]; KINDS] = [const { [const { [const { AtomicU64::new(0) }; FIELDS] }; THREADS] }; KINDS];

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| super::frame_time::split_enabled(std::env::var_os("COROQ_CARD_WAIT_SPLIT").as_deref()))
}

fn count(kind: Kind, thread: Thread, micros: u64, heap: Option<(u64, Place)>) {
    let c = &COUNTS[kind as usize][thread as usize];
    c[0].fetch_add(1, Relaxed);
    for (i, over) in OVER_MS.iter().enumerate() {
        if micros > over * 1000 {
            c[1 + i].fetch_add(1, Relaxed);
        }
    }
    c[4].fetch_add(micros, Relaxed);
    c[5].fetch_max(micros, Relaxed);
    let activity = if thread == Thread::Title {
        crate::diag::hitch::Activity::TitleKernelCreations
    } else {
        crate::diag::hitch::Activity::LayerKernelCreations
    };
    crate::diag::hitch::note_us(activity, micros);
    crate::diag::hitch::long_calls::made(kind.name(), micros, heap);
}

fn noted(kind: Kind, since: std::time::Instant, heap: Option<(u64, Place)>) {
    if on() {
        count(kind, thread_kind(), since.elapsed().as_micros() as u64, heap);
    }
}

pub(crate) fn note(kind: Kind, since: std::time::Instant) {
    noted(kind, since, None);
}

pub(crate) fn heap(since: std::time::Instant, bytes: u64, place: Place) {
    noted(Kind::CopiesHeap, since, Some((bytes, place)));
}

#[inline]
pub(crate) fn start() -> Option<std::time::Instant> {
    on().then(std::time::Instant::now)
}

#[inline]
pub(crate) fn end(kind: Kind, started: Option<std::time::Instant>) {
    if let Some(started) = started {
        note(kind, started);
    }
}

pub(crate) extern "C" fn from_allocator(kind: u32, micros: u64) {
    let kind = if kind == 0 { Kind::TextureHeap } else { Kind::TextureOwn };
    count(kind, thread_kind(), micros, None);
}

pub(crate) fn line() {
    static SAID: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    if !on() {
        return;
    }
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        let since = *said.get_or_insert(now);
        if now.saturating_duration_since(since) < std::time::Duration::from_secs(5) {
            return;
        }
        *said = Some(now);
    }
    if let Some(text) = describe(|kind, thread| std::array::from_fn(|i| COUNTS[kind as usize][thread as usize][i].swap(0, Relaxed))) {
        tracing::info!(target: "coroq_gpu::host", "{text}");
    }
}

fn describe(mut take: impl FnMut(Kind, Thread) -> [u64; FIELDS]) -> Option<String> {
    let mut parts = Vec::new();
    for kind in Kind::ALL {
        let mut by = Vec::new();
        for thread in Thread::ALL {
            let [calls, a, b, c, micros, longest] = take(kind, thread);
            if calls > 0 {
                by.push(format!(
                    "{} {calls} ({:.1} ms; over {} ms {a}, over {} ms {b}, over {} ms {c}; longest {:.1} ms)",
                    thread.name(),
                    micros as f64 / 1e3,
                    OVER_MS[0],
                    OVER_MS[1],
                    OVER_MS[2],
                    longest as f64 / 1e3
                ));
            }
        }
        if !by.is_empty() {
            parts.push(format!("{}: {}", kind.name(), by.join("; ")));
        }
    }
    (!parts.is_empty()).then(|| format!("the kernel's creations of memory since the last line, by thread: {}", parts.join(" | ")))
}

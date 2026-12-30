// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{PREPARING, StepFrom};
use crate::diag::turns::Turns;
use crate::host::{FILL_ON_CPU, fill_way, fill_ways};

const SWITCH: &str = "COROQ_COPY_TIMED_EACH";

static TURNS: Turns = Turns::of(SWITCH);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Source {
    TableConstants,
    RootConstants,
    TitleSends,
    Refreshed,
    BySize,
}

const SOURCES: usize = Source::BySize as usize + 1;

static COPIED: [[AtomicU64; 2]; SOURCES] = [const { [const { AtomicU64::new(0) }; 2] }; SOURCES];

impl StepFrom {
    pub(super) fn source(self) -> Source {
        match self {
            Self::FillTable => Source::TableConstants,
            Self::FillRoot => Source::RootConstants,
            Self::CopyRegion | Self::CopyResource | Self::FillUpload | Self::FillFootprint => Source::TitleSends,
        }
    }
}

fn asked(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1" | "on" | "true"))
}

fn timed_each() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the time of the copies a submission makes is taken {} ({SWITCH}: off by default, for trials; 1 at each copy, as before)",
            if on { "at each copy" } else { "once for each lot of them done one after the other" }
        );
        on
    }) && TURNS.on()
}

#[cfg(test)]
thread_local! {
    static READINGS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn clock() -> Instant {
    #[cfg(test)]
    READINGS.set(READINGS.get() + 1);
    Instant::now()
}

#[derive(Default)]
pub(super) struct Told {
    counts: [[u64; 2]; SOURCES],
    lot: Option<Instant>,
    took: Duration,
    filled: u64,
    timed_each: bool,
}

impl Told {
    pub(super) fn of_a_submission() -> Told {
        Told { timed_each: timed_each(), ..Told::default() }
    }

    pub(super) fn lot_begins(&mut self) {
        if self.lot.is_none() {
            self.lot = Some(clock());
        }
    }

    pub(super) fn lot_ends(&mut self) {
        if let Some(began) = self.lot.take() {
            self.took += clock() - began;
        }
    }

    pub(super) fn filled(&mut self) {
        if self.timed_each {
            fill_way(FILL_ON_CPU);
        } else {
            self.filled += 1;
        }
    }

    pub(super) fn copied(&mut self, made: StepFrom, bytes: usize) {
        self.add(made.source(), bytes);
        if self.timed_each {
            self.lot_ends();
            self.gives_time();
        }
    }

    fn gives_time(&mut self) {
        PREPARING[0].fetch_add(std::mem::take(&mut self.took).as_nanos() as u64, Relaxed);
    }

    pub(super) fn add(&mut self, source: Source, bytes: usize) {
        let [copies, total] = &mut self.counts[source as usize];
        *copies += u64::from(bytes > 0);
        *total += bytes as u64;
    }

    pub(super) fn buffer(&mut self, [refreshed, by_size]: [usize; 2]) {
        self.add(Source::Refreshed, refreshed);
        self.add(Source::BySize, by_size);
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        self.lot_ends();
        if !self.took.is_zero() {
            self.gives_time();
        }
        if self.filled > 0 {
            fill_ways(FILL_ON_CPU, self.filled);
        }
        for (sum, [copies, bytes]) in COPIED.iter().zip(self.counts).filter(|(_, [copies, _])| *copies > 0) {
            sum[0].fetch_add(copies, Relaxed);
            sum[1].fetch_add(bytes, Relaxed);
            PREPARING[1].fetch_add(bytes, Relaxed);
        }
    }
}

pub(in crate::host) fn line(frames: f64) -> String {
    let [tables, roots, sends, refreshed, by_size] = COPIED.each_ref().map(|sum| {
        let [copies, bytes] = sum.each_ref().map(|n| n.swap(0, Relaxed) as f64 / frames);
        format!("{copies:.0} in {:.2} MB", bytes / 1e6)
    });
    format!(
        "copied before an image is sent, per frame: constants of tables {tables}, constants of roots {roots}, the title's \
         uploads and copies {sends}, buffers refreshed {refreshed}, buffers by size {by_size}"
    )
}

#[cfg(test)]
mod tests;

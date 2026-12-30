// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList7, ID3D12Resource};
use windows::core::Interface;

use super::super::recording::Recording;
use crate::diag::turns::Turns;
use crate::submission::barriers::card_copy;

pub(crate) const SWITCH: &str = "COROQ_CARD_CONSTANTS_TOGETHER";
pub(crate) const LONGEST: usize = 64;
const MOST_WRITTEN: usize = 1024;

pub(crate) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(std::env::var(SWITCH).ok().as_deref().map(str::trim), Some("1" | "on" | "true"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "constants the card wrote, copied before the launch that reads them: {} ({SWITCH}: off by default, 1 on)",
            if on {
                "those of the launches the title starts together are copied together, between two waits"
            } else {
                "each copy lies between two waits of its own"
            }
        );
        on
    })
}

pub(crate) fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && TURNS.on()
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) struct Copied {
    pub(crate) to: (ID3D12Resource, u64),
    pub(crate) from: (ID3D12Resource, u64),
    pub(crate) bytes: u64,
    pub(crate) zeros: Option<(ID3D12Resource, u64)>,
}

impl Copied {
    fn record(&self, list: &ID3D12GraphicsCommandList7) {
        let ((to, at), (from, first)) = (&self.to, &self.from);
        unsafe {
            list.CopyBufferRegion(to, *at, from, *first, self.bytes);
            if let Some((zeros, tail)) = &self.zeros {
                list.CopyBufferRegion(to, at + self.bytes, zeros, 0, *tail);
            }
        }
    }
}

pub(crate) struct Row {
    read_before: bool,
    copies: Mutex<Vec<Copied>>,
}

impl Row {
    fn new(read_before: bool, first: Copied) -> Arc<Row> {
        Arc::new(Row { read_before, copies: Mutex::new(vec![first]) })
    }

    pub(super) fn takes(&self, copied: Copied) -> Result<(), Copied> {
        let mut copies = lock(&self.copies);
        if copies.len() >= LONGEST {
            return Err(copied);
        }
        copies.push(copied);
        Ok(())
    }

    fn record(&self, list: &ID3D12GraphicsCommandList7) {
        let copies = lock(&self.copies);
        let of = |side: fn(&Copied) -> &ID3D12Resource| {
            let mut all = Vec::with_capacity(2);
            for buffer in copies.iter().map(|copied| side(copied).as_raw()) {
                if !all.contains(&buffer) {
                    all.push(buffer);
                }
            }
            all
        };
        let (from, to) = (of(|copied| &copied.from.0), of(|copied| &copied.to.0));
        let compute = card_copy::on_compute(list);
        let read_before = &to[..usize::from(self.read_before)];
        card_copy::record_all(list, &card_copy::before_copies(compute, &from, read_before));
        copies.iter().for_each(|copied| copied.record(list));
        card_copy::record_all(list, &card_copy::after_copies(compute, &from, &to));
    }
}

pub(crate) struct Since {
    kept: bool,
    open: AtomicBool,
    past_a_write: AtomicBool,
    written: Mutex<Vec<(u64, u64)>>,
}

impl Default for Since {
    fn default() -> Since {
        let [open, past_a_write] = [const { AtomicBool::new(false) }; 2];
        Since { kept: asked(), open, past_a_write, written: Mutex::default() }
    }
}

impl Since {
    fn begins(&self) {
        self.past_a_write.store(false, Relaxed);
        self.open.store(true, Relaxed);
    }

    #[inline]
    pub(crate) fn close(&self) {
        if self.open.load(Relaxed) {
            self.open.store(false, Relaxed);
        }
    }

    pub(crate) fn forget(&self) {
        self.close();
        if self.kept {
            lock(&self.written).clear();
        }
    }

    #[inline]
    pub(crate) fn wrote(&self, address: u64, len: u64) {
        if self.kept {
            let range = (address, address.saturating_add(len));
            let mut written = lock(&self.written);
            if written.len() < MOST_WRITTEN && written.last() != Some(&range) {
                written.push(range);
            }
        }
    }

    #[inline]
    pub(crate) fn a_launch_wrote(&self) {
        if self.open.load(Relaxed) {
            self.past_a_write.store(true, Relaxed);
        }
    }

    fn may_have_changed(&self, address: u64, len: u64) -> bool {
        if !self.past_a_write.load(Relaxed) {
            return false;
        }
        let written = lock(&self.written);
        let end = address.saturating_add(len);
        written.len() >= MOST_WRITTEN || written.iter().any(|&(from, to)| from < end && address < to)
    }
}

impl Recording<windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList> {
    #[track_caller]
    pub(crate) fn copies_constants(&self, title: (u64, u64), read_before: bool, copied: Copied) {
        let since = &self.notes().constants;
        let open = since.open.load(Relaxed);
        let changed = open && since.may_have_changed(title.0, title.1);
        let copied = if open && !changed {
            match self.constants_join(copied) {
                Ok(()) => return count(&JOINED),
                Err(copied) => copied,
            }
        } else {
            copied
        };
        let row = Row::new(read_before, copied);
        let recorded = Arc::clone(&row);
        self.call(move |list| recorded.record(list));
        if self.constants_begin(&row) {
            since.begins();
        }
        count(&ROWS);
        if changed {
            count(&CHANGED);
        }
    }
}

static ROWS: AtomicU64 = AtomicU64::new(0);
static JOINED: AtomicU64 = AtomicU64::new(0);
static CHANGED: AtomicU64 = AtomicU64::new(0);

fn count(what: &AtomicU64) {
    what.fetch_add(1, Relaxed);
}

fn counted() -> [u64; 3] {
    [&ROWS, &JOINED, &CHANGED].map(|n| n.swap(0, Relaxed))
}

#[cfg(test)]
pub(crate) fn counted_for_test() -> [u64; 3] {
    counted()
}

pub(crate) fn second(frames: f64) {
    const LINE_EVERY: u64 = 5;
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !asked() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    let frames = FRAMES.swap(0, Relaxed);
    let [rows, joined, changed] = counted();
    if rows + joined > 0 && frames > 0 {
        let an_image = |n: u64| n as f64 / frames as f64;
        tracing::info!(
            target: "coroq_gpu::host",
            "constants the card wrote, an image, over {frames} images: {:.1} copies while they go together, in {:.1} rows \
             of two waits each, {:.1} of them begun because a launch may have written the bytes; {:.1} waits less ({SWITCH})",
            an_image(rows + joined),
            an_image(rows),
            an_image(changed),
            an_image(2 * joined),
        );
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_IMAGE_HEAPS_IN_PLACE";

pub const HEAPS: usize = 3;

static TURNS: Turns = Turns::of(SWITCH);

fn wanted(asked: Option<&str>, reached: bool) -> bool {
    reached && asked.is_some_and(|asked| asked.trim() == "1")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var(SWITCH).ok().as_deref(), super::direct::wanted());
        tracing::info!(
            on,
            "the heaps the title fills anew for each image: what it writes there {} ({SWITCH}=1, for trials, where the \
             processor writes the card's memory; COROQ_TURNS={SWITCH}:8f compares both)",
            if on {
                "goes in place at once, held back only by what the card was given before the title took that piece"
            } else {
                "waits for the copy queue while a submission is cut and not sent, or saw the same 64 KB"
            }
        );
        on
    })
}

struct Piece {
    range: AtomicU64,
    cut: AtomicU64,
}

impl Piece {
    const fn new() -> Piece {
        Piece { range: AtomicU64::new(0), cut: AtomicU64::new(0) }
    }

    fn taken(&self, from: usize, to: usize, cut: u64) {
        let range = if u32::try_from(to).is_ok() { (from as u64) << 32 | to as u64 } else { 0 };
        self.cut.store(cut, Relaxed);
        self.range.store(range, Release);
    }

    fn cut_before(&self, from: usize, to: usize) -> Option<u64> {
        let range = self.range.load(Acquire);
        let inside = (range >> 32) as usize <= from && to <= range as u32 as usize;
        inside.then(|| self.cut.load(Relaxed))
    }
}

static FILLED: [Piece; HEAPS] = [const { Piece::new() }; HEAPS];

pub fn taken(pieces: [(usize, usize); HEAPS]) {
    super::fetched::being_made(&pieces);
    if !on() {
        return;
    }
    let ((start, stop), cut) = (super::published(), super::direct::last_cut());
    for (piece, (base, len)) in FILLED.iter().zip(pieces) {
        let inside = base >= start && base.saturating_add(len) <= stop;
        let (from, to) = if inside { (base - start, base - start + len) } else { (0, 0) };
        piece.taken(from, to, cut);
    }
}

pub(super) fn cut_before(from: usize, to: usize) -> Option<u64> {
    if !on() || !TURNS.on() {
        return None;
    }
    FILLED.iter().find_map(|piece| piece.cut_before(from, to))
}

#[cfg(test)]
mod tests;

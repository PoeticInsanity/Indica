// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use crate::diag::turns::Turns;

pub mod in_card;

const SWITCH: &str = "COROQ_IMAGE_HEAPS_IN_PLACE";

pub const HEAPS: usize = 3;
pub(crate) const IMAGES: usize = 3;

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

#[derive(Clone, Copy)]
struct Last {
    taken: usize,
    pieces: [[(u64, u64); HEAPS]; IMAGES],
}

struct Around(Mutex<Last>);

impl Around {
    const fn new() -> Around {
        Around(Mutex::new(Last { taken: 0, pieces: [[(0, 0); HEAPS]; IMAGES] }))
    }

    fn takes(&self, pieces: &[(usize, usize); HEAPS]) {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let image = last.taken % IMAGES;
        last.taken = last.taken.wrapping_add(1);
        last.pieces[image] = pieces.map(|(base, len)| (base as u64, base.saturating_add(len) as u64));
    }

    fn in_turn(&self, whole: &Range<u64>) -> Vec<Range<u64>> {
        let last = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let from_the_oldest = (0..IMAGES).flat_map(|image| last.pieces[(last.taken + image) % IMAGES]);
        let mut within = Vec::new();
        for (from, end) in from_the_oldest {
            if from < end && whole.start <= from && end <= whole.end && !within.contains(&(from..end)) {
                within.push(from..end);
            }
        }
        within
    }
}

static AROUND: Around = Around::new();

pub(crate) fn pieces_in_turn(whole: &Range<u64>) -> Vec<Range<u64>> {
    AROUND.in_turn(whole)
}

pub fn taken(pieces: [(usize, usize); HEAPS]) {
    super::fetched::being_made(&pieces);
    AROUND.takes(&pieces);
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

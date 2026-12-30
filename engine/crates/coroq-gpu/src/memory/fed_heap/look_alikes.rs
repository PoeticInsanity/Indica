// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::frame_pages::{BLOCK, LASTING, SIDES};
use super::{Event, image_heaps, published};
use crate::memory::by_address;

const WORD: usize = 4;
const BESIDE: usize = 4;
const MOST_SAID: u64 = 16;

const LOOKED: usize = 0;
const FOUND: usize = 1;
const BROUGHT_BACK: usize = 2;
const OUT_OF_REACH: usize = 3;
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn place(title: usize) -> &'static str {
    let (start, stop) = published();
    if SIDES.card_side(title, 1).is_some() {
        "the pages of constants"
    } else if LASTING.card_side(title, 1).is_some() {
        "the lasting data in the card"
    } else if image_heaps::in_card::card_side(title, 1).is_some() {
        "the heaps of each image in the card"
    } else if (start..stop).contains(&title) {
        "the rest of the heap"
    } else {
        "no part of the heap"
    }
}

fn written_as(event: Event) -> &'static str {
    match event {
        Event::Material => "a block or a table of a material",
        Event::RecordPool => "a record of the pool",
        Event::InstanceLists => "a list of instances",
        Event::WriteBack => "a piece the title writes back itself",
        Event::Flip => "what was left to write back with the image",
        Event::TransientRelease | Event::TransientKick | Event::TransientRetired => "a page of constants",
        Event::Layer => "a write of the layer's own",
    }
}

fn around(count: usize, k: usize, word: impl Fn(usize) -> u32) -> [Vec<u32>; 2] {
    [k.saturating_sub(BESIDE)..k, k + 2..(k + 2 + BESIDE).min(count)].map(|beside| beside.map(&word).collect())
}

#[cold]
fn seen(at: usize, [low, high]: [u32; 2], [before, after]: [Vec<u32>; 2], told: Option<(Event, (usize, usize))>) -> String {
    let start = published().0;
    let address = u64::from(high) << 32 | u64::from(low);
    let title = BLOCK.title_side(address as usize).unwrap_or_default();
    let lies = match told {
        Some((event, (from, to))) => format!("{:#x} into {} of {:#x} bytes", at - from, written_as(event), to - from),
        None => "read back from the card".to_owned(),
    };
    format!(
        "the words {low:08x} {high:08x} look like {address:#x}, {:#x} into the heap ({}); they lie at {at:#x}, {:#x} into the \
         heap ({}), {lies}, between {before:08x?} and {after:08x?}",
        title.wrapping_sub(start),
        place(title),
        at.wrapping_sub(start),
        place(at),
    )
}

fn among(from: usize, count: usize, word: impl Fn(usize) -> u32, told: Option<(Event, (usize, usize))>) {
    if count < 2 {
        return;
    }
    let mut low = word(0);
    for k in 1..count {
        let high = word(k);
        let address = u64::from(high) << 32 | u64::from(low);
        if BLOCK.title_side(address as usize).is_some() && COUNTS[FOUND].fetch_add(1, Relaxed) < MOST_SAID {
            tracing::warn!(
                "what the card reads of the title's: {}; programs that read memory by an address ran {} times so far (the first \
                 {MOST_SAID} are said)",
                seen(from + (k - 1) * WORD, [low, high], around(count, k - 1, &word), told),
                by_address::ran()
            );
        }
        low = high;
    }
    COUNTS[LOOKED].fetch_add(((count - 1) * WORD) as u64, Relaxed);
}

pub(super) fn in_what_is_told((from, to): (usize, usize), event: Event) {
    let whole = (from, to);
    let (from, to) = match published() {
        (start, stop) if stop != 0 => (from.max(start).next_multiple_of(WORD), to.min(stop)),
        _ => (from.next_multiple_of(WORD), to),
    };
    let shut = LASTING.part_inside(from, to).unwrap_or((to, to));
    for (from, to) in [(from, shut.0), (shut.1.next_multiple_of(WORD), to)] {
        let word = |k: usize| unsafe { ((from + k * WORD) as *const u32).read_volatile() };
        among(from, to.saturating_sub(from) / WORD, word, Some((event, whole)));
    }
}

pub(super) fn in_what_was_read(from: usize, words: &[u32]) {
    among(from, words.len(), |k| words[k], None);
}

#[inline]
pub(crate) fn read_by_a_program(address: u64) -> u64 {
    if let Some(title) = BLOCK.title_side(address as usize) {
        brought_back(address, title);
        return title as u64;
    }
    if address >= by_address::REACH && by_address::ran() != 0 && COUNTS[OUT_OF_REACH].fetch_add(1, Relaxed) < MOST_SAID {
        tracing::warn!(
            "what the card reads of the title's: a program is given {address:#x} to read memory from by itself, past the {:#x} \
             it reaches; it reads zeros (the first {MOST_SAID} are said)",
            by_address::REACH
        );
    }
    address
}

#[cold]
fn brought_back(address: u64, title: usize) {
    if COUNTS[BROUGHT_BACK].fetch_add(1, Relaxed) < MOST_SAID {
        tracing::warn!(
            "what the card reads of the title's: a program is given {address:#x} to read memory from by itself, an address of \
             the card's side, {:#x} into the heap ({}); it gets the title's, {title:#x} (the first {MOST_SAID} are said)",
            title.wrapping_sub(published().0),
            place(title)
        );
    }
    image_heaps::in_card::read_by_a_program(title);
}

pub(super) fn line() {
    let [looked, found, brought_back, out_of_reach] = COUNTS.each_ref().map(|count| count.load(Relaxed));
    if looked + brought_back + out_of_reach != 0 {
        tracing::info!(
            "what the card reads of the title's, looked through for addresses of the card's side since the start: {:.1} MB, \
             {found} pairs of words that look like one; programs that read memory by an address ran {} times, were given one of \
             the card's side {brought_back} times, to be none, and one past what they reach {out_of_reach} times",
            looked as f64 / 1e6,
            by_address::ran()
        );
    }
}

#[cfg(test)]
pub(super) fn found() -> u64 {
    COUNTS[FOUND].load(Relaxed)
}

#[cfg(test)]
pub(super) mod tests;

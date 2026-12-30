// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::SeqCst};

use super::{direct, feed, frame_pages, holds, published, title_memory};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_BONES_SHUT";
const PAGE: usize = 4 << 10;

static UNTIL: OnceLock<Box<[AtomicU64]>> = OnceLock::new();
static LAST: AtomicU64 = AtomicU64::new(0);

const KEPT_OUT: usize = 0;
const BEHIND: usize = 1;
static COUNTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(SWITCH).map_or(true, |asked| asked.trim() != "0"))
}

fn pages_of(from: usize, to: usize) -> std::ops::RangeInclusive<usize> {
    from / PAGE..=(to - 1) / PAGE
}

pub(crate) fn may_close(at: u64, len: usize) -> bool {
    len != 0 && !title_memory::stands() && holds(at, len as u64) && !frame_pages::meets(at as usize, len)
}

pub(crate) fn closes(places: impl Iterator<Item = (u64, usize)>, number: u64) -> usize {
    let (start, stop) = published();
    if !on() || stop == 0 {
        return 0;
    }
    let until = UNTIL.get_or_init(|| (0..(stop - start).div_ceil(PAGE)).map(|_| AtomicU64::new(0)).collect());
    LAST.fetch_max(number, SeqCst);
    let _decided = (direct::in_use() && !direct::unlocked()).then(feed);
    let mut pages = 0;
    for (at, len) in places.filter(|&(at, len)| len != 0 && holds(at, len as u64)) {
        let (from, to) = (at as usize - start, at as usize - start + len);
        let _order = direct::hold(from, to);
        for page in pages_of(from, to) {
            pages += usize::from(until[page].fetch_max(number, SeqCst) < number);
        }
    }
    pages
}

fn until(from: usize, to: usize, finished: u64) -> Option<u64> {
    let last = LAST.load(Acquire);
    if last <= finished || from >= to {
        return None;
    }
    let Some(pages) = UNTIL.get()?.get(pages_of(from, to)) else { return Some(last) };
    pages.iter().map(|page| page.load(Acquire)).max().filter(|&number| number > finished)
}

pub(super) fn shut(from: usize, to: usize, finished: u64) -> bool {
    until(from, to, finished).is_some()
}

pub(super) fn may_keep_out(from: usize, to: usize) {
    COUNTS[KEPT_OUT].fetch_add(u64::from(shut(from, to, crate::host::finished())), Relaxed);
}

pub(crate) fn goes_behind(places: impl Iterator<Item = (u64, u64)>) -> Option<u64> {
    let finished = crate::host::finished();
    if LAST.load(Acquire) <= finished {
        return None;
    }
    let behind = places.filter_map(|(at, len)| until(at as usize, (at + len) as usize, finished)).max();
    COUNTS[BEHIND].fetch_add(u64::from(behind.is_some()), Relaxed);
    behind
}

pub(crate) fn taken() -> String {
    let [kept_out, behind] = COUNTS.each_ref().map(|count| count.swap(0, Relaxed));
    if !on() {
        return format!(", none of it shut meanwhile ({SWITCH}=0)");
    }
    format!(
        ", shut meanwhile to what the title writes in place ({SWITCH}): {kept_out} of its writes were queued instead, {behind} \
         sends of its copies went behind"
    )
}

#[cfg(test)]
mod tests;

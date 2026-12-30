// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use super::rooms::{NOTHING, Part, Seen, is_nothing};

const MOST_ADDED: u32 = 64;
const MOST_IN_SIGHT: u32 = 224;

static MAY_ADD: AtomicU32 = AtomicU32::new(MOST_ADDED);
static THE_TITLES_LAST: AtomicU32 = AtomicU32::new(0);
static ADDED_LAST: AtomicU32 = AtomicU32::new(0);
static SINCE_THE_LAST_LINE: Mutex<[Doors; 2]> = Mutex::new([Doors::NONE; 2]);

pub(super) fn may_add(asked: Option<&str>) -> u32 {
    let most = match asked.map(str::trim) {
        Some("all") => u32::MAX,
        asked => asked.and_then(|asked| asked.parse().ok()).unwrap_or(MOST_ADDED),
    };
    MAY_ADD.store(most, Relaxed);
    THE_TITLES_LAST.store(0, Relaxed);
    most
}

#[derive(Clone, Copy)]
struct Added {
    through: Seen,
    at_the_most: u32,
    doors: u32,
    left_out: u32,
    from_its_other_side: bool,
    asked_at: Option<u32>,
}

thread_local! {
    static ADDED: Cell<Option<Added>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct Doors {
    pictures: u64,
    in_sight: u64,
    most: u32,
    added: u64,
    left_out: u64,
}

impl Doors {
    const NONE: Doors = Doors { pictures: 0, in_sight: 0, most: 0, added: 0, left_out: 0 };
}

impl fmt::Display for Doors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Doors { pictures, in_sight, most, added, left_out } = *self;
        let [in_sight, added, left_out] = [in_sight, added, left_out].map(|all| all as f64 / pictures.max(1) as f64);
        write!(f, "{in_sight:.1} on average, {most} at the most, {added:.1} added and {left_out:.1} left out ({pictures} pictures)")
    }
}

pub(super) struct WithAndWithout([Doors; 2]);

impl fmt::Display for WithAndWithout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [without, with] = &self.0;
        write!(f, "doors in sight: {with} with the margin, {without} without")
    }
}

impl Added {
    fn count_the_last(&mut self, in_sight: u32) {
        self.doors += u32::from(self.asked_at.take().is_some_and(|before| in_sight > before));
    }

    fn may_be_one_more(&self, in_sight: u32) -> bool {
        self.at_the_most == u32::MAX || self.doors < self.at_the_most && in_sight < MOST_IN_SIGHT
    }
}

fn at_the_most(may_add: u32, the_titles: u32) -> u32 {
    if may_add == u32::MAX { may_add } else { may_add.min(MOST_IN_SIGHT.saturating_sub(the_titles)) }
}

pub(super) fn begins(seen: Option<Seen>) {
    let at_the_most = at_the_most(MAY_ADD.load(Relaxed), THE_TITLES_LAST.load(Relaxed));
    let added = |through| Added { through, at_the_most, doors: 0, left_out: 0, from_its_other_side: false, asked_at: None };
    ADDED.set(seen.map(added));
}

pub(super) fn ends(in_sight: u32) {
    let through = ADDED.take().map(|mut added| {
        added.count_the_last(in_sight);
        (added.doors, added.left_out)
    });
    let (added, left_out) = through.unwrap_or_default();
    THE_TITLES_LAST.store(in_sight.saturating_sub(added), Relaxed);
    ADDED_LAST.store(added, Relaxed);
    let doors = &mut SINCE_THE_LAST_LINE.lock().unwrap_or_else(PoisonError::into_inner)[usize::from(through.is_some())];
    doors.pictures += 1;
    doors.in_sight += u64::from(in_sight);
    doors.most = doors.most.max(in_sight);
    doors.added += u64::from(added);
    doors.left_out += u64::from(left_out);
}

pub(super) fn added_last() -> u32 {
    ADDED_LAST.load(Relaxed)
}

pub(super) fn since_the_last_line() -> WithAndWithout {
    let doors = &mut *SINCE_THE_LAST_LINE.lock().unwrap_or_else(PoisonError::into_inner);
    WithAndWithout(std::mem::replace(doors, [Doors::NONE; 2]))
}

pub(super) fn seen_from_its_other_side(in_sight: u32) -> bool {
    let Some(mut added) = ADDED.get() else { return true };
    added.count_the_last(in_sight);
    added.from_its_other_side = added.may_be_one_more(in_sight);
    ADDED.set(Some(added));
    added.from_its_other_side
}

fn cut([left, down, right, up]: Part, [l, d, r, u]: Part) -> Part {
    [left.max(l), down.max(d), right.min(r), up.min(u)]
}

pub(super) fn let_in(own: Part, cut_by: impl Fn() -> Part, in_sight: u32, wider: impl FnOnce(Part) -> Part) -> Part {
    let Some(mut added) = ADDED.get() else { return wider(own) };
    added.count_the_last(in_sight);
    let from_its_other_side = std::mem::take(&mut added.from_its_other_side);
    let is_the_titles = !from_its_other_side && added.through.holds_in_its_own_picture(cut(own, cut_by()));
    let part = if is_the_titles {
        wider(own)
    } else if added.may_be_one_more(in_sight) {
        let part = wider(own);
        added.asked_at = (!is_nothing(cut(part, cut_by()))).then_some(in_sight);
        part
    } else {
        added.left_out += u32::from(!is_nothing(cut(own, cut_by())));
        NOTHING
    };
    ADDED.set(Some(added));
    part
}

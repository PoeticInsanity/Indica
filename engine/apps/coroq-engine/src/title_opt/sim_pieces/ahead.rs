// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::ops::AddAssign;
use std::ptr::null;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use super::{Pieces, Record, update_record};

#[cfg(test)]
mod tests;

pub(super) const SWITCH: &str = "COROQ_UPDATE_AHEAD";

const MOST: u32 = 8;
const SHARES: u32 = 8;
const ROOM_FROM: usize = 24;

pub(super) const WITH_PARTS: usize = 0x0008_eee0;
const WITH_BONES: usize = 0x0007_92d0;
const WIDE: usize = 0x04ee_aa70;

const ACTOR_OF_AN_OBJECT: usize = 0x28;
const SHAPE: usize = 0x08;
const PARTS_COUNT: usize = 0x1c;
const PARTS_LIST: usize = 0x20;
const PARTS_KINDS: usize = 0x28;
const KIND_LOOKED_FOR: u64 = 1 << (31 + 9);
const KIND_OF_A_PART: usize = 0x10;

const LINES_OF_AN_OBJECT: [usize; 5] = [0x70, 0x9c, 0xc4, 0x100, 0x138];
const LINES_OF_AN_ACTOR: [usize; 3] = [0xc4, 0x100, 0x138];
const LINES_WITH_BONES: [usize; 6] = [0x228, 0x298, 0x2d0, 0x2f0, 0x310, 0x33c];
const LINES_WHEN_WIDE: [usize; 7] = [0x208, 0x240, 0x280, 0x2c0, 0x320, 0x37c, 0x39c];
const NAMED_BY_AN_OBJECT_WITH_BONES: [(usize, usize); 4] = [(0x110, 0x90), (0x130, 0), (0x148, 0), (0x80, 0x148)];

const TOLD_AFTER: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Seen {
    objects: u32,
    groups: u32,
    with_parts: u32,
    with_bones: u32,
    wide: u32,
}

impl AddAssign for Seen {
    fn add_assign(&mut self, more: Seen) {
        self.objects += more.objects;
        self.groups += more.groups;
        self.with_parts += more.with_parts;
        self.with_bones += more.with_bones;
        self.wide += more.wide;
    }
}

pub(in crate::title_opt) fn wanted(asked: Option<bool>, cut_in_pieces: bool, processors: usize) -> bool {
    asked.unwrap_or(!cut_in_pieces && processors < ROOM_FROM)
}

fn share(left: u32) -> u32 {
    (left / SHARES).clamp(1, MOST)
}

unsafe fn named(from: *const u8, at: usize) -> *const u8 {
    unsafe { from.add(at).cast::<*const u8>().read() }
}

unsafe fn parts(actor: *const u8) -> &'static [*const u8] {
    unsafe {
        let count = actor.add(PARTS_COUNT).cast::<u32>().read().min(MOST) as usize;
        let list = named(actor, PARTS_LIST).cast::<*const u8>();
        if actor.add(PARTS_KINDS).cast::<u64>().read() & KIND_LOOKED_FOR == 0 || count == 0 || list.is_null() {
            return &[];
        }
        std::slice::from_raw_parts(list, count)
    }
}

unsafe fn ask(taken: &[Record], next: &[Record], title: usize, line: impl Fn(*const u8)) -> Seen {
    let object = |record: &Record| (record.flags & 1 != 0 && !record.object.is_null()).then_some(record.object.cast_const());
    let mut seen = Seen { objects: taken.len() as u32, groups: 1, ..Seen::default() };
    let mut met = [(null::<u8>(), null::<u8>()); MOST as usize];
    let mut found = 0;
    for object in taken.iter().chain(next).filter_map(object) {
        line(object.wrapping_add(ACTOR_OF_AN_OBJECT));
    }
    unsafe {
        for object in taken.iter().filter_map(object) {
            let actor = named(object, ACTOR_OF_AN_OBJECT);
            if !actor.is_null() {
                line(actor);
                met[found] = (object, actor);
                found += 1;
            }
        }
        for (object, actor) in &met[..found] {
            LINES_OF_AN_OBJECT.iter().for_each(|at| line(object.wrapping_add(*at)));
            LINES_OF_AN_ACTOR.iter().for_each(|at| line(actor.wrapping_add(*at)));
        }
        let mut with_parts = [null::<u8>(); MOST as usize];
        for &(object, actor) in &met[..found] {
            let update = named(actor, 0).cast::<usize>().add(2).read().wrapping_sub(title);
            if update == WITH_PARTS {
                with_parts[seen.with_parts as usize] = actor;
                seen.with_parts += 1;
                let shape = named(actor, SHAPE);
                if !shape.is_null() {
                    line(shape.wrapping_add(0x10));
                }
                if let Some(first) = parts(actor).first() {
                    line(std::ptr::from_ref(first).cast());
                }
            } else if update == WITH_BONES {
                seen.with_bones += 1;
                LINES_WITH_BONES.iter().for_each(|at| line(actor.wrapping_add(*at)));
                for (from, at) in NAMED_BY_AN_OBJECT_WITH_BONES {
                    let to = named(object, from);
                    if !to.is_null() {
                        line(to.wrapping_add(at));
                    }
                }
            } else if update == WIDE {
                seen.wide += 1;
                LINES_WHEN_WIDE.iter().for_each(|at| line(actor.wrapping_add(*at)));
            }
        }
        for &actor in &with_parts[..seen.with_parts as usize] {
            parts(actor).iter().for_each(|part| line(part.wrapping_add(KIND_OF_A_PART)));
        }
    }
    seen
}

pub(super) unsafe fn update(group: &Pieces, records: *const Record, frame: u32, title: usize) {
    let of = |from: u32, to: u32| unsafe { std::slice::from_raw_parts(records.add(from as usize), (to - from) as usize) };
    let mut seen = Seen::default();
    loop {
        let count = group.count.load(Ordering::Relaxed);
        let take = share(count.saturating_sub(group.next.load(Ordering::Relaxed)));
        let first = group.next.fetch_add(take, Ordering::SeqCst);
        if first >= count {
            break;
        }
        let end = first.saturating_add(take).min(count);
        let next = end.saturating_add(take).min(count);
        seen += unsafe { ask(of(first, end), of(end, next), title, |at| _mm_prefetch::<_MM_HINT_T0>(at.cast())) };
        for record in of(first, end) {
            unsafe { update_record(record, frame) };
        }
    }
    tell(seen);
}

fn tell(seen: Seen) {
    static OBJECTS: AtomicU64 = AtomicU64::new(0);
    static COUNTS: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
    if seen.objects == 0 || OBJECTS.load(Ordering::Relaxed) >= TOLD_AFTER {
        return;
    }
    for (all, more) in COUNTS.iter().zip([seen.groups, seen.with_parts, seen.with_bones, seen.wide]) {
        all.fetch_add(more, Ordering::Relaxed);
    }
    let before = OBJECTS.fetch_add(u64::from(seen.objects), Ordering::Relaxed);
    let objects = before + u64::from(seen.objects);
    if before < TOLD_AFTER && objects >= TOLD_AFTER {
        let [groups, with_parts, with_bones, wide] = [0, 1, 2, 3].map(|i| f64::from(COUNTS[i].load(Ordering::Relaxed)));
        let of = |n: f64| 100.0 * n / objects as f64;
        tracing::info!(
            "title_opt: the first {objects} objects updated: {:.1} at a time; {:.0} % with parts, {:.0} % with bones, {:.0} % wide ({SWITCH})",
            objects as f64 / groups.max(1.0),
            of(with_parts),
            of(with_bones),
            of(wide),
        );
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::given::{Given, binds};
use super::objects::POSE;
use super::{Block, Image, Seen, Table, bones, cloth, instances};

const OF_A_BLOCK: usize = 4 << 10;
pub(crate) const OF_A_LOT: usize = 64 << 10;

static NOTES: AtomicBool = AtomicBool::new(false);

thread_local! {
    static KNOWN: RefCell<Vec<Range<u64>>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) at: u64,
    pub(crate) len: usize,
    pub(crate) what: &'static str,
    pub(crate) number: u32,
    pub(crate) told_by: u64,
}

pub(crate) fn begins() {
    NOTES.store(true, Relaxed);
}

pub(crate) fn known_already(at: u64, len: usize) {
    if NOTES.load(Relaxed) {
        KNOWN.with_borrow_mut(|known| known.push(at..at + len as u64));
    }
}

pub(crate) fn taken() -> Vec<Range<u64>> {
    KNOWN.take()
}

pub(crate) fn names(image: &Image<'_>, seen: &Seen) -> Vec<Named> {
    let named = |what: &'static str, most: usize| {
        move |&(number, Block { at, len }, _): &Given| Named { at, len: most.min(len as usize), what, number, told_by: at }
    };
    let where_they_were = |&(_, now, held): &Given| {
        let len = OF_A_LOT.min(now.len as usize);
        Named { at: held, len, what: "a lot of things where they were", number: instances::BEFORE, told_by: now.at }
    };
    let told = |(at, len, told_by): (u64, usize, u64)| {
        Named { at, len, what: "what is told of a body", number: bones::BODY, told_by }
    };
    let worn = |worn: &cloth::Worn| {
        let (ring, told_by) = (worn.ring(), worn.card);
        let len = (ring.end - ring.start) as usize;
        let nodes = Named { at: ring.start, len, what: "cloth", number: cloth::NOW, told_by };
        [Named { at: told_by, len: cloth::TOLD, what: "what is told of cloth", number: cloth::CARD, told_by }, nodes]
    };
    let lots = seen.instances.iter().filter(|(number, ..)| *number == instances::NOW);
    let mut names: Vec<Named> = (seen.constants.iter().map(named("constants", OF_A_BLOCK)))
        .chain(seen.views.iter().map(named("a view", OF_A_LOT)))
        .chain(seen.objects.iter().map(named("the pose of a thing", 2 * POSE)))
        .chain(seen.strands.iter().map(named("the poses of hair", OF_A_LOT)))
        .chain(seen.instances.iter().map(named("a lot of things", OF_A_LOT)))
        .chain(seen.alone.iter().map(named("a lot of things alone", OF_A_LOT)))
        .chain(seen.turns.iter().map(named("how far wheels turned", OF_A_LOT)))
        .chain(lots.map(where_they_were))
        .chain(seen.cloth.iter().flat_map(worn))
        .chain(bones::told_at(seen).map(told))
        .chain(bones::where_posed(image, seen))
        .collect();
    names.retain(|named| named.at != 0 && named.len != 0);
    names.sort_unstable_by_key(|named| (named.at, named.len, named.number));
    names.dedup_by_key(|named| (named.at, named.len));
    names
}

pub(crate) fn tables_that_bind(tables: &[Table], at: u64, most: usize) -> Vec<(u64, u32)> {
    tables.iter().filter_map(|table| Some((table.at, binds(*table, at)?))).take(most).collect()
}

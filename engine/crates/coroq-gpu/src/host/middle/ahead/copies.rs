// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use crate::host::sends::changes_state;
use crate::memory::fed_heap;
use crate::memory::shadow::{self, Shadow};

fn holds(copy: &Shadow, part: &Range<u64>) -> bool {
    let (start, len) = copy.span();
    start <= part.start && part.end <= start + len
}

#[derive(Default)]
struct Blocks {
    by_start: Vec<Range<u64>>,
    reach: Vec<u64>,
}

impl Blocks {
    fn of(mut blocks: Vec<Range<u64>>) -> Blocks {
        blocks.sort_unstable_by_key(|block| (block.start, block.end));
        blocks.dedup();
        let mut furthest = 0;
        let reach = |block: &Range<u64>| {
            furthest = furthest.max(block.end);
            furthest
        };
        Blocks { reach: blocks.iter().map(reach).collect(), by_start: blocks }
    }

    fn hold(&self, part: &Range<u64>) -> bool {
        let begun = self.by_start.partition_point(|block| block.start <= part.start);
        begun > 0 && part.end <= self.reach[begun - 1]
    }

    fn within(&self, part: Range<u64>) -> impl Iterator<Item = Range<u64>> + '_ {
        let begun = self.by_start.partition_point(|block| block.start < part.end);
        let reaches = {
            let start = part.start;
            move |&n: &usize| start < self.reach[n]
        };
        let common = move |n: usize| self.by_start[n].start.max(part.start)..self.by_start[n].end.min(part.end);
        (0..begun).rev().take_while(reaches).map(common).filter(|common| !common.is_empty())
    }
}

#[derive(Default)]
pub(in crate::host::middle) struct Copies {
    beside: Blocks,
    staying: Blocks,
    stay: Vec<Range<u64>>,
    found: BTreeMap<u64, Arc<Shadow>>,
}

impl Copies {
    pub(in crate::host::middle) fn beside(beside: Vec<Range<u64>>) -> Copies {
        Copies { beside: Blocks::of(beside), ..Copies::default() }
    }

    pub(super) fn and_staying(self, staying: Vec<Range<u64>>) -> Copies {
        Copies { staying: Blocks::of(staying), ..self }
    }

    pub(in crate::host::middle) fn holding(&mut self, part: &Range<u64>) -> Option<(&Arc<Shadow>, u64)> {
        let copy = match fed_heap::copy_holding(part.start, part.end - part.start) {
            Some(heaps) => heaps,
            None => self.beside_the_heap(part)?,
        };
        let to = copy.offset_in(part.start)?;
        Some((copy, to))
    }

    pub(super) fn may_go_beside(&self, part: &Range<u64>) -> bool {
        self.beside.hold(part) || self.staying.hold(part)
    }

    fn beside_the_heap(&mut self, part: &Range<u64>) -> Option<&Arc<Shadow>> {
        if !self.may_go_beside(part) {
            return None;
        }
        let known = self.found.range(..=part.start).next_back().filter(|(_, copy)| holds(copy, part));
        let start = match known.map(|(start, _)| *start) {
            Some(start) => start,
            None => {
                let len = part.end - part.start;
                let copy = shadow::held(part.start, len).then(|| shadow::find(part.start, len)).flatten()?;
                if !holds(&copy, part) || copy.opened_in_place() || !changes_state(&copy.buffer) {
                    return None;
                }
                let start = copy.span().0;
                self.found.insert(start, copy);
                start
            }
        };
        if !self.beside.hold(part) {
            self.stay.push(part.clone());
        }
        self.found.get(&start)
    }

    pub(super) fn go_up_again(&self) {
        for part in &self.stay {
            shadow::object_bytes_changed(part.start as usize, (part.end - part.start) as usize);
        }
        for (start, len) in self.found.values().map(|copy| copy.span()) {
            for part in self.beside.within(start..start + len) {
                shadow::object_bytes_changed(part.start as usize, (part.end - part.start) as usize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks() -> Vec<Range<u64>> {
        let mut last = 1u64;
        let mut next = move |most: u64| {
            last = last.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (last >> 33) % most
        };
        let mut block = |_| {
            let start = next(4_000);
            start..start + 1 + next(120)
        };
        (0..300).map(&mut block).collect()
    }

    #[test]
    fn a_part_is_beside_the_heap_where_one_block_holds_the_whole_of_it() {
        let (given, known) = (blocks(), Blocks::of(blocks()));
        let mut held = 0;
        for start in 0..4_200 {
            for len in [1, 16, 64, 119, 121] {
                let part = start..start + len;
                let one = given.iter().any(|block| block.start <= part.start && part.end <= block.end);
                assert_eq!(known.hold(&part), one, "{part:?}");
                held += u32::from(one);
            }
        }
        assert!(held > 1_000);
        assert!(!Blocks::default().hold(&(0..1)));
    }

    #[test]
    fn a_copy_goes_up_again_where_it_meets_the_blocks_and_nowhere_else() {
        let (given, known) = (blocks(), Blocks::of(blocks()));
        for start in (0..4_200).step_by(7) {
            for len in [1, 64, 900] {
                let copy = start..start + len;
                let common = |block: &Range<u64>| block.start.max(copy.start)..block.end.min(copy.end);
                let mut met: Vec<_> = given.iter().map(common).filter(|part| !part.is_empty()).map(|part| (part.start, part.end)).collect();
                met.sort_unstable();
                met.dedup();
                let mut said: Vec<_> = known.within(copy.clone()).map(|part| (part.start, part.end)).collect();
                said.sort_unstable();
                said.dedup();
                assert_eq!(said, met, "{copy:?}");
            }
        }
    }
}

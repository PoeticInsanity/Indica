// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};

use super::super::methods::CLOSE;
use super::super::record::{COPIES, FENCES, FINALS, HANDLES, HEAP, LENT, PIECES, TEXTURES, VIEWS};
use super::super::pages::PAGE;
use super::after::scratch_as_it_was;
use super::standing::sent;
use super::{Player, memory, released};
use crate::device::object::This;
use crate::diag::card_time;
use crate::memory::{fed_heap, finals, regions};
use crate::memory::shadow::recorded as copies;
use crate::memory::streamed::card_pieces::{self, recorded as pieces};
use crate::raytracing::structures::recorded as structures;
use crate::submission::descriptor::recorded;
use crate::textures::events::recorded as streamed;
use crate::textures::mips::recorded as handles;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Again {
    pub pages: usize,
    pub objects_released: usize,
    pub objects_made: usize,
    pub buffers: usize,
    pub copies: usize,
    pub finals: [usize; 2],
    pub geometry: [usize; 2],
    pub lent: [usize; 2],
    pub textures: [usize; 3],
    pub structures: usize,
    pub slots: usize,
}

const BACK: &str = "back at the start, no frame's work";

fn apart<const N: usize>(now: &[u64], then: &[u64], named: impl Fn(&[u64; N]) -> [u64; 4]) -> [Vec<[u64; N]>; 2] {
    let rows = |words: &[u64]| -> BTreeMap<[u64; 4], [u64; N]> { words.as_chunks::<N>().0.iter().map(|row| (named(row), *row)).collect() };
    let (now, then) = (rows(now), rows(then));
    let without = |these: &BTreeMap<_, [u64; N]>, those: &BTreeMap<[u64; 4], _>| {
        these.iter().filter(|(name, _)| !those.contains_key(*name)).map(|(_, row)| *row).collect()
    };
    [without(&now, &then), without(&then, &now)]
}

impl Player {
    pub(super) fn closed_but(&mut self, kept: &BTreeSet<u32>) {
        let open = std::mem::take(&mut self.open);
        let (kept, closed): (BTreeSet<u32>, BTreeSet<u32>) = open.into_iter().partition(|slot| kept.contains(slot));
        self.open = kept;
        for slot in closed {
            let list = self.program.objects[slot as usize].live as This;
            if !list.is_null() {
                type Close = extern "system" fn(This) -> i32;
                let close = unsafe { std::mem::transmute::<*const (), Close>((*list).table().add(CLOSE).read()) };
                close(list);
            }
        }
    }

    pub fn again(&mut self, whole: bool) -> Result<Again> {
        self.on_no_thread(Some(BACK));
        let costs = self.costs.take();
        let done = self.back_at_the_start(whole);
        self.costs = costs;
        self.on_no_thread(None);
        done
    }

    fn on_no_thread(&mut self, what: Option<&'static str>) {
        card_time::name_guest_phase(what);
        self.thread = u16::MAX;
    }

    fn back_at_the_start(&mut self, whole: bool) -> Result<Again> {
        let mut done = Again::default();
        let start = self.windows.first().map_or(0, |window| window.start);
        ensure!(crate::host::idle(), "the card did not end its work");
        self.closed_but(&BTreeSet::new());
        self.fills.clear();
        self.doing.clear();
        self.owed.clear();
        self.by_the_card = memory::Patches::default();
        for live in self.program.made_since(start).into_iter().chain(self.program.taken(&self.never_reset)) {
            released(live as This);
            done.objects_released += 1;
        }
        self.program.relived();
        self.over.extend(streamed::those_written_over(&self.streamed));
        let over = self.over.clone();
        let gone: Vec<usize> = self.needed.iter().copied().filter(|&n| self.program.is_gone(n)).collect();
        let names: BTreeSet<u64> = gone.iter().map(|&n| self.program.made_at(n)).collect();
        copies::hold_back(true);
        for &n in &gone {
            done.objects_made += usize::from(self.run(n));
        }
        copies::hold_back(false);
        self.on_no_thread(Some(BACK));
        self.textures_as_they_were(&mut done)?;
        let changed = self.pages_as_they_were()?;
        done.pages = changed.iter().map(|range| range.1 / PAGE).sum();
        fed_heap::recorded::owned_again(self.rows(HEAP, 0)?.get(2..).unwrap_or_default());
        fed_heap::recorded::sent_again(changed.iter().copied());
        self.lent_as_it_was(&mut done)?;
        let rows = self.rows(COPIES, 0)?;
        let lost = copies::absent(&rows, |address| self.program.live_at(address));
        done.buffers = lost.len() / copies::ROW;
        copies::stand(&lost, |address| self.program.live_at(address));
        self.finals_as_they_were(&mut done)?;
        let geometry = self.geometry_as_it_was(&mut done)?;
        for pair in self.facts(FENCES)?.as_chunks::<2>().0 {
            if let Some(fence) = self.program.live_at(pair[0]) {
                crate::device::fence::signal(fence as This, pair[1]);
            }
        }
        let remade = structures::changed();
        let built = self.structures_built(|row| row.is_top() || row.one_of(&remade))?;
        done.structures = built.bottoms + built.tops;
        recorded::views_in(&self.table(VIEWS, 0)?, |address| self.program.live_at(address));
        recorded::kept_views_cleared();
        done.slots = self.photographed.as_ref().map_or(0, |pages| self.slots_as_in(pages)[1]);
        self.contents(0, |name| whole || names.contains(&name) || over.contains(&name))?;
        if whole {
            scratch_as_it_was();
        }
        let rows = if whole { rows } else { [copies::meeting(&rows, &changed), lost].concat() };
        done.copies = self.copies_made(&rows, true)?.copies;
        if !geometry.is_empty() {
            self.pieces_filled(|address, id| geometry.contains(&(address, id)))?;
        }
        sent()?;
        crate::pipeline::wait_until_all_made();
        self.on_no_thread(None);
        self.begun_again()?;
        Ok(done)
    }

    fn pages_as_they_were(&mut self) -> Result<Vec<(usize, usize)>> {
        let known = self.photographed.get_or_insert_default();
        let wanted: BTreeSet<usize> = self.touched.iter().copied().filter(|at| !known.contains_key(at)).collect();
        if !wanted.is_empty() {
            known.extend(memory::photographed(&self.reader, &wanted)?);
        }
        let (heaps, mut ranges) = (self.heap_ranges(), Vec::<(usize, usize)>::new());
        for (&at, page) in self.photographed.iter().flatten() {
            for (from, to) in memory::outside(&heaps, at, page.len()) {
                memory::put(from, &page[from - at..to - at]);
            }
            match ranges.last_mut() {
                Some(last) if last.0 + last.1 == at => last.1 += PAGE,
                _ => ranges.push((at, PAGE)),
            }
        }
        Ok(ranges)
    }

    fn textures_as_they_were(&self, done: &mut Again) -> Result<()> {
        let (tracked, handed) = (self.rows(TEXTURES, 0)?, self.rows(HANDLES, 0)?);
        let [_, slots, _] = handles::stand(&handed, &self.streamed);
        let [_, entries, _] = streamed::stand(&tracked, &self.streamed);
        done.textures = [streamed::left(&tracked) + handles::left(&handed), slots + entries, self.over.len()];
        Ok(())
    }

    fn lent_as_it_was(&self, done: &mut Again) -> Result<()> {
        let [more, less] = apart::<3>(&regions::recorded(), &self.rows(LENT, 0)?, |row| [row[0], row[1], row[2], 0]);
        done.lent = [more.len(), less.len()];
        for [start, _, taken] in more {
            if taken != 0 {
                regions::untake(start as usize);
            }
        }
        for [start, end, taken] in less {
            if taken != 0 {
                regions::take(start as usize, (end - start) as usize);
            }
        }
        Ok(())
    }

    fn finals_as_they_were(&self, done: &mut Again) -> Result<()> {
        let [more, less] = apart::<4>(&finals::recorded(), &self.rows(FINALS, 0)?, |row| *row);
        done.finals = [more.len(), less.len()];
        more.into_iter().for_each(|[_, start, end, _]| finals::ended_again([start, end]));
        less.into_iter().for_each(finals::made_again);
        Ok(())
    }

    fn geometry_as_it_was(&self, done: &mut Again) -> Result<BTreeSet<(u64, u32)>> {
        let named = |row: &[u64; pieces::ROW]| [row[0], row[1], 0, 0];
        let [more, less] = apart(&pieces::rows().0, &self.rows(PIECES, 0)?, named);
        done.geometry = [more.len(), less.len()];
        more.iter().for_each(|row| card_pieces::unmade(row[0]));
        pieces::stand(less.as_flattened());
        Ok(less.iter().map(|row| (row[0], row[1] as u32)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_that_came_and_rows_that_went_are_told_apart() {
        let (now, then) = ([1, 10, 2, 20, 4, 40], [2, 21, 3, 30]);
        let named = |row: &[u64; 2]| [row[0], 0, 0, 0];
        assert_eq!(apart::<2>(&now, &then, named), [vec![[1, 10], [4, 40]], vec![[3, 30]]]);
        assert_eq!(apart::<2>(&now, &now, named), [Vec::<[u64; 2]>::new(), Vec::new()]);
    }

    #[test]
    fn buffers_that_meet_what_changed_are_found() {
        let rows = [[0, 10], [10, 20], [15, 40], [50, 60]].map(|[start, end]| [start, end, 0, 0, 0, 0, 0, 0]).concat();
        let met = |ranges: &[(usize, usize)]| -> Vec<u64> {
            copies::meeting(&rows, ranges).as_chunks::<{ copies::ROW }>().0.iter().map(|row| row[0]).collect()
        };
        assert_eq!(met(&[(20, 5), (45, 5)]), [15]);
        assert_eq!(met(&[(9, 2)]), [0, 10]);
        assert_eq!(met(&[(30, 1), (59, 1)]), [15, 50]);
        assert!(met(&[]).is_empty());
    }
}

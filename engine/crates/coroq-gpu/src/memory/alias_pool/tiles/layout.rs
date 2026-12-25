// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

pub(super) type Page = [usize; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) page: Page,
    pub(super) from: u32,
    pub(super) to: u32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Asked {
    pub(super) class: usize,
    pub(super) whole: Option<u32>,
    pub(super) parts: Vec<Option<Part>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Spot {
    pub(super) heap: u32,
    pub(super) tile: u32,
}

#[derive(Default)]
struct Held {
    page: Option<Page>,
    by: Vec<(u32, u32, u32)>,
}

pub(super) struct Heap {
    pub(super) class: usize,
    most: usize,
    tiles: Vec<Held>,
}

impl Heap {
    pub(super) fn tiles(&self) -> usize {
        self.tiles.len()
    }
}

pub(super) struct Laid {
    pub(super) spots: Vec<Vec<Spot>>,
    pub(super) heaps: Vec<Heap>,
}

struct Floor<'a> {
    asked: &'a [Asked],
    shares: &'a [Vec<bool>],
    most: usize,
    heaps: Vec<Heap>,
    on_page: HashMap<(usize, Page), Vec<Spot>>,
    holes: Vec<Spot>,
}

impl Floor<'_> {
    fn held(&self, at: Spot) -> Option<&Held> {
        self.heaps[at.heap as usize].tiles.get(at.tile as usize)
    }

    fn joins(&self, i: usize, part: Option<Part>, held: &Held) -> bool {
        part.is_some_and(|part| {
            held.page == Some(part.page)
                && held.by.iter().all(|&(j, from, to)| {
                    j as usize != i && self.shares[i][j as usize] && part.from < to && from < part.to
                })
        })
    }

    fn joined(&self, i: usize, at: Spot) -> Option<usize> {
        let parts = &self.asked[i].parts;
        if at.tile as usize + parts.len() > self.heaps[at.heap as usize].most {
            return None;
        }
        let mut joined = 0;
        for (k, part) in parts.iter().enumerate() {
            let Some(held) = self.held(Spot { tile: at.tile + k as u32, ..at }) else { break };
            if held.by.is_empty() {
                continue;
            }
            if !self.joins(i, *part, held) {
                return None;
            }
            joined += 1;
        }
        Some(joined)
    }

    fn whole(&mut self, i: usize, align: usize) -> Spot {
        let asked = &self.asked[i];
        let mut tried = HashSet::new();
        let mut best: Option<(usize, Spot)> = None;
        for (k, part) in asked.parts.iter().enumerate() {
            let there = part.and_then(|part| self.on_page.get(&(asked.class, part.page)));
            for spot in there.into_iter().flatten() {
                let Some(start) = (spot.tile as usize).checked_sub(k).filter(|start| start % align == 0) else { continue };
                let at = Spot { tile: start as u32, ..*spot };
                if tried.insert(at)
                    && let Some(joined) = self.joined(i, at)
                    && best.is_none_or(|(most, _)| joined > most)
                {
                    best = Some((joined, at));
                }
            }
        }
        let (class, tiles) = (asked.class, asked.parts.len());
        best.map_or_else(|| self.room(class, tiles, align), |(_, at)| at)
    }

    fn room(&mut self, class: usize, tiles: usize, align: usize) -> Spot {
        let fits = |heap: &Heap| heap.class == class && heap.tiles.len().next_multiple_of(align) + tiles <= heap.most;
        let heap = self.heaps.iter().position(fits).unwrap_or_else(|| {
            self.heaps.push(Heap { class, most: self.most.max(tiles), tiles: Vec::new() });
            self.heaps.len() - 1
        });
        Spot { heap: heap as u32, tile: self.heaps[heap].tiles.len().next_multiple_of(align) as u32 }
    }

    fn fresh(&mut self, class: usize) -> Spot {
        while let Some(n) = self.holes.iter().position(|hole| self.heaps[hole.heap as usize].class == class) {
            let hole = self.holes.swap_remove(n);
            if self.held(hole).is_some_and(|held| held.by.is_empty()) {
                return hole;
            }
        }
        self.room(class, 1, 1)
    }

    fn put(&mut self, i: usize, part: Option<Part>, at: Spot) {
        let heap = &mut self.heaps[at.heap as usize];
        while heap.tiles.len() <= at.tile as usize {
            if heap.tiles.len() < at.tile as usize {
                self.holes.push(Spot { tile: heap.tiles.len() as u32, ..at });
            }
            heap.tiles.push(Held::default());
        }
        let held = &mut heap.tiles[at.tile as usize];
        if held.by.is_empty() {
            held.page = part.map(|part| part.page);
            if let Some(page) = held.page {
                self.on_page.entry((heap.class, page)).or_default().push(at);
            }
        }
        let (from, to) = part.map_or((0, 0), |part| (part.from, part.to));
        held.by.push((i as u32, from, to));
    }

    fn mapped(&mut self, i: usize) -> Vec<Spot> {
        let (asked, class) = (self.asked, self.asked[i].class);
        let mut spots: Vec<Spot> = Vec::with_capacity(asked[i].parts.len());
        for part in &asked[i].parts {
            let next = spots.last().map(|last| Spot { tile: last.tile + 1, ..*last });
            let there = part.and_then(|part| self.on_page.get(&(class, part.page)));
            let joined = there
                .into_iter()
                .flatten()
                .copied()
                .filter(|&at| self.held(at).is_some_and(|held| self.joins(i, *part, held)))
                .min_by_key(|&at| Some(at) != next);
            let at = joined.unwrap_or_else(|| self.fresh(class));
            self.put(i, *part, at);
            spots.push(at);
        }
        spots
    }
}

pub(super) fn lay(asked: &[Asked], shares: &[Vec<bool>], most: usize) -> Laid {
    let mut floor =
        Floor { asked, shares, most, heaps: Vec::new(), on_page: HashMap::new(), holes: Vec::new() };
    let mut order: Vec<usize> = (0..asked.len()).collect();
    order.sort_by_key(|&i| (asked[i].whole.is_none(), std::cmp::Reverse(asked[i].parts.len()), i));
    let mut spots = vec![Vec::new(); asked.len()];
    for i in order {
        spots[i] = match asked[i].whole {
            None => floor.mapped(i),
            Some(align) => {
                let at = floor.whole(i, align.max(1) as usize);
                let run: Vec<Spot> = (0..asked[i].parts.len()).map(|k| Spot { tile: at.tile + k as u32, ..at }).collect();
                for (part, &at) in asked[i].parts.iter().zip(&run) {
                    floor.put(i, *part, at);
                }
                run
            }
        };
    }
    Laid { spots, heaps: floor.heaps }
}

impl Laid {
    pub(super) fn tiles(&self) -> usize {
        self.heaps.iter().map(Heap::tiles).sum()
    }

    pub(super) fn held(&self) -> impl Iterator<Item = Vec<usize>> {
        let by = |held: &Held| held.by.iter().map(|&(i, _, _)| i as usize).collect();
        self.heaps.iter().flat_map(|heap| &heap.tiles).map(by)
    }

    pub(super) fn without_page(&self) -> usize {
        self.heaps.iter().flat_map(|heap| &heap.tiles).filter(|held| held.page.is_none()).count()
    }

    pub(super) fn together(&self) -> Vec<Vec<bool>> {
        let mut together = vec![vec![false; self.spots.len()]; self.spots.len()];
        for held in self.heaps.iter().flat_map(|heap| &heap.tiles) {
            for (n, a) in held.by.iter().enumerate() {
                for b in &held.by[..n] {
                    together[a.0 as usize][b.0 as usize] = true;
                    together[b.0 as usize][a.0 as usize] = true;
                }
            }
        }
        together
    }

    pub(super) fn respects(&self, asked: &[Asked], shares: &[Vec<bool>], most: usize) -> bool {
        let mut held: HashMap<Spot, Vec<(usize, Option<Part>)>> = HashMap::new();
        let mut largest = vec![0; self.heaps.len()];
        for (i, (one, spots)) in asked.iter().zip(&self.spots).enumerate() {
            let there = |at: &Spot| {
                self.heaps.get(at.heap as usize).is_some_and(|h| h.class == one.class && (at.tile as usize) < h.tiles())
            };
            if one.parts.len() != spots.len() || !spots.iter().all(there) {
                return false;
            }
            if let (Some(align), Some(first)) = (one.whole, spots.first()) {
                let run = |(k, at): (usize, &Spot)| at.heap == first.heap && at.tile == first.tile + k as u32;
                if first.tile % align.max(1) != 0 || !spots.iter().enumerate().all(run) {
                    return false;
                }
                largest[first.heap as usize] = largest[first.heap as usize].max(spots.len());
            }
            for (part, &at) in one.parts.iter().zip(spots) {
                held.entry(at).or_default().push((i, *part));
            }
        }
        let meet = |a: Option<Part>, b: Option<Part>| {
            a.zip(b).is_some_and(|(a, b)| a.page == b.page && a.from < b.to && b.from < a.to)
        };
        asked.len() == self.spots.len()
            && self.heaps.iter().zip(&largest).all(|(heap, &largest)| heap.tiles() <= most.max(largest))
            && held.values().all(|by| {
                by.iter().enumerate().all(|(n, &(i, a))| by[..n].iter().all(|&(j, b)| i != j && shares[i][j] && meet(a, b)))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE_PAGE: (u32, u32) = (0, 1 << 16);

    fn part(page: usize) -> Option<Part> {
        Some(Part { page: [0, page], from: WHOLE_PAGE.0, to: WHOLE_PAGE.1 })
    }

    fn over(pages: impl IntoIterator<Item = usize>) -> Asked {
        Asked { class: 0, whole: None, parts: pages.into_iter().map(part).collect() }
    }

    fn all(n: usize) -> Vec<Vec<bool>> {
        (0..n).map(|i| (0..n).map(|j| i != j).collect()).collect()
    }

    fn apart(shares: &mut [Vec<bool>], i: usize, j: usize) {
        (shares[i][j], shares[j][i]) = (false, false);
    }

    fn laid(asked: &[Asked], shares: &[Vec<bool>], most: usize) -> Laid {
        let laid = lay(asked, shares, most);
        assert!(laid.respects(asked, shares, most));
        laid
    }

    #[test]
    fn members_over_the_same_pages_take_the_same_tiles_wherever_the_pages_lie() {
        let asked = [over([5, 9, 2, 7]), over([7, 5]), over([2, 11])];
        let laid = laid(&asked, &all(3), usize::MAX);
        assert_eq!(laid.tiles(), 5);
        assert_eq!(laid.spots[1], [laid.spots[0][3], laid.spots[0][0]]);
        assert_eq!(laid.spots[2][0], laid.spots[0][2]);
        let together = laid.together();
        assert!(together[0][1] && together[0][2] && !together[1][2]);
    }

    #[test]
    fn members_that_may_not_share_get_a_tile_each_for_the_same_page() {
        let asked = [over([1, 2]), over([1, 2]), over([1, 2])];
        let mut shares = all(3);
        apart(&mut shares, 0, 1);
        let laid = laid(&asked, &shares, usize::MAX);
        assert_eq!(laid.tiles(), 4);
        assert!(!laid.together()[0][1]);
    }

    #[test]
    fn members_on_other_bytes_of_a_page_do_not_meet_there() {
        let half = |from, to| Asked { parts: vec![Some(Part { page: [0, 1], from, to })], ..Asked::default() };
        let asked = [half(0, 1 << 15), half(1 << 15, 1 << 16), half(1 << 14, 3 << 14)];
        let laid = laid(&asked, &all(3), usize::MAX);
        assert_ne!(laid.spots[0], laid.spots[1]);
        assert_eq!(laid.tiles(), 2);
    }

    #[test]
    fn a_tile_no_page_stands_for_is_shared_with_nobody() {
        let tail = |page| Asked { parts: vec![part(page), None], ..Asked::default() };
        let laid = laid(&[tail(1), tail(1), tail(1)], &all(3), usize::MAX);
        assert_eq!((laid.tiles(), laid.without_page()), (4, 3));
    }

    #[test]
    fn a_member_whose_page_comes_twice_never_has_two_tiles_on_one() {
        let laid = laid(&[over([3, 3]), over([3])], &all(2), usize::MAX);
        assert_ne!(laid.spots[0][0], laid.spots[0][1]);
        assert_eq!(laid.tiles(), 2);
    }

    #[test]
    fn whole_members_lie_in_one_aligned_run_and_the_others_join_them_page_by_page() {
        let whole = |align, pages: std::ops::Range<usize>| Asked { whole: Some(align), ..over(pages) };
        let asked = [whole(1, 0..6), whole(1, 2..6), whole(4, 20..23), over([5, 21, 0]), whole(1, 3..9)];
        let laid = laid(&asked, &all(5), usize::MAX);
        assert_eq!(laid.spots[1][0], laid.spots[0][2]);
        assert_eq!(laid.spots[2][0].tile % 4, 0);
        assert_eq!(laid.spots[3], [laid.spots[0][5], laid.spots[2][1], laid.spots[0][0]]);
        assert_eq!(laid.spots[4][0], laid.spots[0][3]);
        assert_eq!(laid.heaps.len(), 1);
    }

    #[test]
    fn buffers_and_textures_stay_in_heaps_of_their_own() {
        let buffer = Asked { class: 2, whole: Some(1), ..over([1, 2, 3]) };
        let laid = laid(&[over([1, 2, 3]), buffer], &all(2), usize::MAX);
        assert_eq!((laid.heaps.len(), laid.tiles()), (2, 6));
        assert!(!laid.together()[0][1]);
    }

    #[test]
    fn heaps_keep_to_their_size_but_for_a_larger_whole_member() {
        let whole = Asked { whole: Some(1), ..over(100..120) };
        let asked = [over(0..15), over(5..25), whole, over([104, 3])];
        let laid = laid(&asked, &all(4), 8);
        assert!(laid.heaps.iter().all(|heap| heap.tiles() <= 8 || heap.tiles() == 20));
        assert_eq!(laid.tiles(), 25 + 20);
        assert_eq!(laid.spots[3], [laid.spots[2][4], laid.spots[0][3]]);
    }

    struct Numbers(u64);

    impl Numbers {
        fn below(&mut self, below: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % below as u64) as usize
        }
    }

    #[test]
    fn random_pools_keep_every_rule_and_take_no_more_than_memory_of_their_own() {
        for seed in 1..=60 {
            let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15 ^ (seed * 77));
            let n = 2 + numbers.below(60);
            let asked: Vec<Asked> = (0..n)
                .map(|_| {
                    let (first, tiles) = (numbers.below(400), 1 + numbers.below(90));
                    let step = 1 + 6 * numbers.below(2);
                    let mut one = over((0..tiles).map(|k| (first + k * step) % 400));
                    if numbers.below(4) == 0 {
                        one.parts.extend(std::iter::repeat_n(None, 1 + numbers.below(3)));
                    }
                    if numbers.below(5) == 0 {
                        let last = numbers.below(1 << 15) as u32 + 1;
                        if let Some(Some(part)) = one.parts.last_mut() {
                            part.to = last;
                        }
                    }
                    if numbers.below(4) == 0 {
                        one.whole = Some(if numbers.below(6) == 0 { 64 } else { 1 });
                    }
                    one.class = 2 * usize::from(numbers.below(9) == 0);
                    one
                })
                .collect();
            let mut shares = all(n);
            for _ in 0..numbers.below(3 * n) {
                let (i, j) = (numbers.below(n), numbers.below(n));
                apart(&mut shares, i, j);
            }
            let most = [usize::MAX, 64, 200][numbers.below(3)];
            let laid = laid(&asked, &shares, most);
            let own: usize = asked.iter().map(|one| one.parts.len().next_multiple_of(one.whole.unwrap_or(1) as usize)).sum();
            assert!(laid.tiles() <= own + 64 * laid.heaps.len(), "{seed}: {} tiles against {own}", laid.tiles());
            let again = lay(&asked, &shares, most);
            assert_eq!(again.spots, laid.spots);
        }
    }

    #[test]
    fn a_layout_that_breaks_a_rule_is_told() {
        let asked = [over([1, 2]), over([1, 2])];
        let mut shares = all(2);
        let laid = lay(&asked, &shares, usize::MAX);
        assert!(laid.respects(&asked, &shares, usize::MAX));
        assert!(!laid.respects(&asked, &shares, 1));
        assert!(!laid.respects(&[over([1, 2]), over([1, 3])], &shares, usize::MAX));
        assert!(!laid.respects(&[over([1, 2]), over([1])], &shares, usize::MAX));
        assert!(!laid.respects(&[over([1, 2]), Asked { class: 2, ..over([1, 2]) }], &shares, usize::MAX));
        apart(&mut shares, 0, 1);
        assert!(!laid.respects(&asked, &shares, usize::MAX));
    }
}

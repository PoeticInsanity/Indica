// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::RangeInclusive;

use super::PAGE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub bytes: u32,
    pub first: u32,
    pub last: u32,
}

impl Target {
    pub fn pages(&self) -> usize {
        (u64::from(self.bytes) / PAGE) as usize
    }
}

pub struct Layout {
    pages: Vec<Option<Vec<u32>>>,
    room: usize,
}

struct Ring {
    taken: Vec<bool>,
    next: usize,
}

impl Ring {
    fn take(&mut self) -> usize {
        let free = |range: std::ops::Range<usize>| range.into_iter().find(|&page| !self.taken[page]);
        let Some(page) = free(self.next..self.taken.len()).or_else(|| free(0..self.next)) else { return 0 };
        self.taken[page] = true;
        self.next = (page + 1) % self.taken.len();
        page
    }
}

pub fn place(targets: &[Target], steps: RangeInclusive<u32>, room: usize) -> Layout {
    let mut ring = Ring { taken: vec![false; room], next: 0 };
    let mut pages: Vec<Option<Vec<u32>>> = vec![None; targets.len()];
    for step in steps {
        for (pages, target) in pages.iter_mut().zip(targets).filter(|(_, target)| target.first == step) {
            *pages = Some((0..target.pages()).map(|_| ring.take() as u32).collect());
        }
        for (pages, _) in pages.iter().zip(targets).filter(|(_, target)| target.last == step) {
            for &page in pages.iter().flatten() {
                if let Some(taken) = ring.taken.get_mut(page as usize) {
                    *taken = false;
                }
            }
        }
    }
    Layout { pages, room }
}

impl Layout {
    pub fn pages(&self, target: usize) -> Option<&[u32]> {
        self.pages[target].as_deref()
    }

    pub fn each_neighbours(&self, mut told: impl FnMut(usize, &[u32])) {
        let mut on_page: Vec<Vec<u32>> = vec![Vec::new(); self.room];
        for (target, pages) in self.pages.iter().enumerate() {
            for &page in pages.iter().flatten() {
                if let Some(targets) = on_page.get_mut(page as usize) {
                    targets.push(target as u32);
                }
            }
        }
        let mut neighbours = Vec::new();
        for (target, pages) in self.pages.iter().enumerate() {
            neighbours.clear();
            let targets = pages.iter().flatten().filter_map(|&page| on_page.get(page as usize));
            neighbours.extend(targets.flatten().filter(|&&other| other as usize != target));
            neighbours.sort_unstable();
            neighbours.dedup();
            told(target, &neighbours);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searched(targets: &[Target], layout: &Layout) -> Vec<Vec<u32>> {
        let pages = |target: usize| layout.pages(target).unwrap_or_default();
        let share = |a: usize, b: usize| a != b && pages(a).iter().any(|page| pages(b).contains(page));
        let all = 0..targets.len();
        all.clone().map(|a| all.clone().filter(|&b| share(a, b)).map(|b| b as u32).collect()).collect()
    }

    fn told(layout: &Layout) -> Vec<Vec<u32>> {
        let mut lists = Vec::new();
        layout.each_neighbours(|target, neighbours| {
            assert_eq!(target, lists.len());
            lists.push(neighbours.to_vec());
        });
        lists
    }

    fn live(targets: &[Target], step: u32) -> usize {
        targets.iter().filter(|t| (t.first..=t.last).contains(&step)).map(Target::pages).sum()
    }

    fn some_targets(seed: u64, count: usize) -> Vec<Target> {
        let mut state = seed | 1;
        let mut below = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        (0..count)
            .map(|_| {
                let first = below(60) as u32;
                let bytes = if below(8) == 0 { below(PAGE) } else { PAGE * (1 + below(90)) };
                Target { bytes: bytes as u32, first, last: first + below(20) as u32 }
            })
            .collect()
    }

    #[test]
    fn pages_are_taken_in_a_ring_and_given_back_after_the_step_that_ends_their_target() {
        let target = |pages: u32, first, last| Target { bytes: pages * PAGE as u32, first, last };
        let targets = [target(3, 1, 1), target(2, 1, 4), target(2, 2, 3), target(3, 4, 4), target(1, 9, 9), target(0, 1, 9)];
        let layout = place(&targets, 1..=4, 7);
        let pages = |target| layout.pages(target);
        assert_eq!([pages(0), pages(1), pages(2)], [Some(&[0, 1, 2][..]), Some(&[3, 4]), Some(&[5, 6])]);
        assert_eq!(pages(3), Some(&[0, 1, 2][..]), "the ring goes on from its start");
        assert_eq!([pages(4), pages(5)], [None, Some(&[][..])], "a target of no step is not placed");
        assert_eq!(told(&layout), [vec![3], vec![], vec![], vec![0], vec![], vec![]]);
    }

    #[test]
    fn targets_alive_together_never_share_a_page_and_those_that_share_one_are_told_of_each_other() {
        for seed in 1..40 {
            let targets = some_targets(seed, 120);
            let steps = targets.iter().map(|t| t.first).min().unwrap()..=targets.iter().map(|t| t.last).max().unwrap();
            let room = steps.clone().map(|step| live(&targets, step)).max().unwrap();
            let layout = place(&targets, steps, room);
            let lists = told(&layout);
            assert_eq!(lists, searched(&targets, &layout), "{seed}");
            for (a, list) in lists.iter().enumerate() {
                assert!(layout.pages(a).is_some_and(|pages| pages.len() == targets[a].pages()));
                for &b in list {
                    let (a, b) = (targets[a], targets[b as usize]);
                    assert!(a.last < b.first || b.last < a.first, "{seed}: {a:?} {b:?}");
                }
            }
        }
    }
}

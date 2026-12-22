// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::super::{Picked, Picks};
use super::*;

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) % n
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    fn range(&mut self) -> Range {
        let from = 256 * self.below(6);
        (from, from + 256 * (1 + self.below(6)))
    }

    fn watch(&mut self) -> Range {
        let from = 4096 * self.below(24);
        (from, from + 4096 * (1 + self.below(3)))
    }

    fn entry(&mut self) -> Option<u32> {
        (!self.one_in(8)).then(|| self.below(30) as u32)
    }

    fn copy(&mut self, copies: &[Arc<u64>]) -> Option<Copied<u64>> {
        let (from, to) = self.range();
        (!self.one_in(6)).then(|| (copies[self.below(copies.len() as u64) as usize].clone(), from, to))
    }
}

fn again(picked: &Picked<u64>) -> Picked<u64> {
    Picked { copy: picked.copy.clone(), watch: picked.watch, entry: picked.entry }
}

fn next_pick(dice: &mut Dice, copies: &[Arc<u64>], was: Option<&Picked<u64>>) -> Option<Picked<u64>> {
    if dice.one_in(8) {
        return None;
    }
    let Some(mut now) = was.map(again).filter(|_| !dice.one_in(3)) else {
        return Some(Picked { copy: dice.copy(copies), watch: dice.watch(), entry: dice.entry() });
    };
    match dice.below(5) {
        0 => now.watch = dice.watch(),
        1 => now.entry = dice.entry(),
        2 => now.copy = dice.copy(copies),
        3 => {
            if let Some(copy) = &mut now.copy {
                (copy.1, copy.2) = dice.range();
            }
        }
        _ => {}
    }
    Some(now)
}

type Ranges = Vec<(usize, u64, u64)>;

fn listed(list: &Published<u64>) -> Ranges {
    let mut all: Ranges = list.all.iter().map(|(copy, from, to)| (Arc::as_ptr(copy) as usize, *from, *to)).collect();
    all.sort_unstable();
    all
}

fn asks(copy: &u64) -> bool {
    copy.is_multiple_of(3)
}

fn recounted(picks: &Picks<u64>) -> (Ranges, u32) {
    let mut all: BTreeMap<usize, Range> = BTreeMap::new();
    let mut views = 0;
    for (copy, from, to) in picks.slots.values().filter_map(|p| p.copy.as_ref()) {
        let at = all.entry(Arc::as_ptr(copy) as usize).or_insert((*from, *to));
        *at = (at.0.min(*from), at.1.max(*to));
        views += 1;
    }
    (all.into_iter().map(|(copy, (from, to))| (copy, from, to)).collect(), views)
}

#[test]
fn bounds_kept_beside_each_copy_list_what_a_full_recount_lists() {
    for indexed in [false, true] {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let mut copies: Vec<Arc<u64>> = (0..10).map(Arc::new).collect();
        let mut ways = [false, true].map(|keep| Picks::<u64>::with(indexed, keep, asks));
        let (mut made, mut apart) = ([0; 2], 0);
        for step in 0..60_000 {
            if dice.one_in(40) {
                let k = dice.below(copies.len() as u64) as usize;
                copies[k] = Arc::new(step);
            }
            let slot = dice.below(60) as u32;
            let now = next_pick(&mut dice, &copies, ways[0].slots.get(&slot));
            let changed = ways.each_mut().map(|picks| picks.update(slot, now.as_ref().map(again)));
            assert_eq!(changed[0], changed[1], "step {step}");
            if dice.one_in(3) {
                let (expected, views) = recounted(&ways[0]);
                let lists = ways.each_mut().map(|picks| picks.spans.published());
                assert!(lists[0].1 || !lists[1].1, "step {step}: a list made again that two trees keep");
                for (k, (list, new)) in lists.iter().enumerate() {
                    assert_eq!(listed(list), expected, "step {step}, way {k}");
                    let asking: Vec<u32> = (0..).zip(&list.all).filter(|(_, (copy, ..))| asks(copy)).map(|(k, _)| k).collect();
                    assert_eq!(list.asking, asking, "step {step}, way {k}");
                    assert_eq!((ways[k].spans.views(), ways[k].spans.len()), (views, expected.len()), "step {step}, way {k}");
                    made[k] += u32::from(*new);
                }
            }
            if dice.one_in(20) {
                let changes: Vec<Range> = (0..dice.below(4)).map(|_| dice.watch()).collect();
                let ended: Vec<u32> = (0..dice.below(3)).map(|_| dice.below(30) as u32).collect();
                let [old, new] = ways.each_mut().map(|picks| {
                    picks.passes = 1;
                    let mut selected = picks.select_pass(&[slot], Some(changes.clone()), Some(ended.clone()), Vec::new, false);
                    selected.sort();
                    selected.slots
                });
                assert_eq!(old, new, "step {step}");
            }
            let [old, new] = &ways;
            assert_eq!(old.by_entry, new.by_entry, "step {step}");
            assert!(old.by_watch == new.by_watch && old.index.is_some() == new.index.is_some(), "step {step}");
            apart += u32::from(new.spans.copies.values().any(|span| matches!(span.reads, Reads::Apart(_))));
        }
        assert!(made[1] > 1_000 && made[1] <= made[0] && apart > 1_000, "{made:?} {apart}");
        for picks in &mut ways {
            (0..60).for_each(|slot| assert!(picks.update(slot, None) || !picks.slots.contains_key(&slot)));
            assert!(picks.spans.published().0.all.is_empty() && picks.spans.views() == 0);
        }
        assert!(copies.iter().all(|copy| Arc::strong_count(copy) == 1));
    }
}

#[test]
#[ignore = "a measure"]
fn what_a_pass_over_changed_views_costs_each_way() {
    const COPIES: u64 = 6_000;
    const SLOTS: u64 = 25_000;
    const CHANGED: u64 = 330;
    let copies: Vec<Arc<u64>> = (0..COPIES).map(Arc::new).collect();
    let mut ways = [false, true].map(|keep| Picks::<u64>::with(true, keep, asks));
    let mut dice = Dice(0x2545_F491_4F6C_DD1D);
    let mut next = 0;
    let mut pick = |dice: &mut Dice| {
        let k = dice.below(COPIES);
        let from = if dice.one_in(10) { 256 * dice.below(8) } else { 0 };
        next += 1;
        Picked { copy: Some((copies[k as usize].clone(), from, 4096)), watch: (k << 16, (k << 16) + 4096), entry: Some(next) }
    };
    for slot in 0..SLOTS as u32 {
        let now = pick(&mut dice);
        ways.iter_mut().for_each(|picks| {
            picks.update(slot, Some(again(&now)));
        });
    }
    let mut times = [const { [const { Vec::new() }; 2] }; 2];
    for round in 0..400 {
        let now: Vec<(u32, Picked<u64>)> = (0..CHANGED).map(|_| (dice.below(SLOTS) as u32, pick(&mut dice))).collect();
        for way in [round % 2, 1 - round % 2] {
            let mine: Vec<_> = now.iter().map(|(slot, now)| (*slot, again(now))).collect();
            let started = Instant::now();
            for (slot, now) in mine {
                ways[way].update(slot, Some(now));
            }
            times[way][0].push(started.elapsed().as_nanos());
            let started = Instant::now();
            let list = ways[way].spans.list();
            times[way][1].push(started.elapsed().as_nanos());
            assert!(list.all.len() as u64 <= COPIES);
        }
    }
    let [old, new] = times.map(|way| {
        way.map(|mut each| {
            each.sort_unstable();
            each[each.len() / 2] as f64 / 1e3
        })
    });
    println!(
        "{CHANGED} views changed among {SLOTS} over {COPIES} copies: {:.1} us with two trees, {:.1} us with the bounds kept; \
         the list made whole: {:.1} us, {:.1} us",
        old[0], new[0], old[1], new[1]
    );
}

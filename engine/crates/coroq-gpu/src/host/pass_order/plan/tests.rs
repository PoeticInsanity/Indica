// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }
}

#[derive(Clone, Default)]
struct Made {
    touches: Vec<Touch>,
    section: u32,
    groups: u32,
}

#[derive(Default)]
struct Story {
    passes: Vec<Made>,
    shifts: Vec<Shift>,
    sections: u32,
}

const IMAGE: u64 = 1 << 63;

fn touch(from: u64, to: u64, writes: bool) -> Touch {
    Touch { from, to, writes }
}

fn image(name: u64, writes: bool) -> Touch {
    touch(IMAGE | name, (IMAGE | name) + 1, writes)
}

impl Story {
    fn wait(mut self) -> Self {
        self.sections += 1;
        self
    }

    fn shift(mut self, name: u64) -> Self {
        self.shifts.push(Shift { texture: IMAGE | name, behind: self.passes.len() });
        self
    }

    fn pass(mut self, groups: u32, touches: &[Touch]) -> Self {
        self.passes.push(Made { touches: touches.to_vec(), section: self.sections, groups });
        self
    }

    fn passes(&self) -> Vec<Pass<'_>> {
        self.passes.iter().map(|p| Pass { touches: &p.touches, section: p.section, groups: p.groups }).collect()
    }

    fn ordered(&self) -> Option<Order> {
        let passes = self.passes();
        order(&passes, &met(&passes), &self.shifts, self.sections)
    }

    fn thrown(dice: &mut Dice) -> Self {
        let mut story = Story::default();
        let count = 2 + dice.below(60) as usize;
        let spread = 2 + dice.below(40);
        while story.passes.len() < count {
            if dice.below(4) > 0 {
                story = story.wait();
                for _ in 0..dice.below(3) {
                    let name = dice.below(8);
                    story = story.shift(name);
                }
            }
            let touches: Vec<Touch> = (0..1 + dice.below(5))
                .map(|_| match dice.below(3) {
                    0 => image(dice.below(8), dice.below(3) == 0),
                    _ => {
                        let from = 16 * dice.below(spread);
                        touch(from, from + 1 + dice.below(40), dice.below(3) == 0)
                    }
                })
                .collect();
            let groups = dice.below(5000) as u32;
            story = story.pass(groups, &touches);
        }
        if dice.below(2) == 0 { story.wait() } else { story }
    }
}

fn shares(a: &Made, b: &Made) -> bool {
    a.touches.iter().any(|x| b.touches.iter().any(|y| (x.writes || y.writes) && x.from < y.to && y.from < x.to))
}

fn keeps(story: &Story, order: &Order) {
    assert_eq!(proof::keeps(&story.passes(), &story.shifts, story.sections, order), Ok(()));
    assert!(order.waits() < story.sections);
}

#[test]
fn whatever_the_passes_share_the_waits_they_need_are_kept() {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let (mut made, mut spared) = (0, 0);
    for _ in 0..4000 {
        let story = Story::thrown(&mut dice);
        let passes = story.passes();
        let met = met(&passes);
        for (n, pass) in story.passes.iter().enumerate() {
            for (before, other) in story.passes[..n].iter().enumerate() {
                assert_eq!(met[n] >> before & 1 == 1, shares(other, pass), "{before} and {n}");
            }
        }
        if let Some(mut order) = order(&passes, &met, &story.shifts, story.sections) {
            keeps(&story, &order);
            order.turned_round(&met);
            keeps(&story, &order);
            made += 1;
            spared += story.sections - order.waits();
        }
    }
    assert!(made > 500 && spared > made, "{made} orders, {spared} waits spared");
}

#[test]
fn passes_with_nothing_in_common_go_together_the_widest_first() {
    let story = Story::default()
        .wait()
        .pass(1, &[touch(0, 10, true)])
        .wait()
        .pass(900, &[touch(10, 20, true)])
        .wait()
        .pass(30, &[touch(20, 30, true), touch(500, 600, false)])
        .wait();
    let order = story.ordered().expect("an order");
    assert_eq!(order, Order { steps: vec![vec![1, 2, 0]], shifts: vec![], head: true, tail: true });
}

#[test]
fn what_reads_waits_for_what_writes_and_the_rest_does_not() {
    let story = Story::default()
        .wait()
        .pass(1, &[touch(0, 10, true)])
        .wait()
        .pass(1, &[touch(0, 10, false), touch(10, 20, true)])
        .wait()
        .pass(1, &[touch(100, 110, true)])
        .wait()
        .pass(1, &[touch(100, 110, false), touch(110, 120, true)]);
    let order = story.ordered().expect("an order");
    assert_eq!(order, Order { steps: vec![vec![0, 2], vec![1, 3]], shifts: vec![], head: true, tail: true });
}

#[test]
fn a_change_of_layout_stands_between_those_before_and_those_after() {
    let story = Story::default()
        .pass(1, &[image(1, true)])
        .wait()
        .shift(1)
        .pass(1, &[image(1, false), touch(0, 10, true)])
        .wait()
        .pass(1, &[touch(10, 20, true)])
        .wait()
        .shift(2)
        .pass(1, &[image(2, false), touch(20, 30, true)])
        .wait()
        .pass(1, &[touch(30, 40, true)]);
    let order = story.ordered().expect("an order");
    assert_eq!(order.shifts, [1, 0]);
    assert_eq!(order.steps, [vec![0, 2, 3, 4], vec![1]]);
    assert!(order.head && order.tail);
}

#[test]
fn a_chain_keeps_the_order_of_the_title() {
    let link = |n: u64| [touch(10 * n, 10 * n + 10, false), touch(10 * n + 10, 10 * n + 20, true)];
    let story = (0..6).fold(Story::default(), |story, n| story.pass(1, &link(n)).wait());
    assert_eq!(story.ordered(), None);
}

#[test]
fn passes_that_share_without_a_wait_are_never_turned_round() {
    let story = Story::default()
        .pass(1, &[touch(0, 10, true)])
        .pass(9, &[touch(0, 10, true)])
        .wait()
        .pass(5, &[touch(20, 30, true)])
        .wait()
        .pass(7, &[touch(30, 40, true)])
        .wait();
    let mut order = story.ordered().expect("an order");
    assert_eq!(order.steps, [vec![0, 1, 2, 3]]);
    let passes = story.passes();
    order.turned_round(&met(&passes));
    assert_eq!(order.steps, [vec![0, 1, 2, 3]]);
}

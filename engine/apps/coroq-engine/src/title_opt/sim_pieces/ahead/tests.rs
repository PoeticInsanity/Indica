// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;

use super::*;

const TITLE: usize = 0x1_4000_0000;
const NOWHERE: usize = 0x11;

#[repr(C, align(64))]
struct Block([u64; 0x80]);

impl Block {
    fn at(&self) -> usize {
        std::ptr::from_ref(self).addr()
    }

    fn set(&mut self, at: usize, value: usize) {
        self.0[at / 8] = value as u64;
    }
}

struct World {
    objects: Vec<Block>,
    actors: Vec<Block>,
    records: Vec<Record>,
    lists: Vec<[usize; 8]>,
    _methods: Vec<[usize; 3]>,
}

fn part(object: usize, n: usize) -> usize {
    0x7000_0000 + object * 0x1_0000 + n * 0x100
}

fn world(updates: &[usize], parts: usize, announced: bool) -> World {
    let empty = || updates.iter().map(|_| Block([NOWHERE as u64; 0x80])).collect::<Vec<_>>();
    let (mut objects, mut actors) = (empty(), empty());
    let methods: Vec<[usize; 3]> = updates.iter().map(|update| [0, 0, TITLE + update]).collect();
    let lists: Vec<[usize; 8]> = (0..updates.len()).map(|i| std::array::from_fn(|n| part(i, n))).collect();
    for (i, (object, actor)) in objects.iter_mut().zip(&mut actors).enumerate() {
        let (list, kinds) = if announced { (lists[i].as_ptr().addr(), KIND_LOOKED_FOR) } else { (NOWHERE, !KIND_LOOKED_FOR) };
        actor.set(0, methods[i].as_ptr().addr());
        actor.set(0x18, parts << 32);
        actor.set(PARTS_LIST, list);
        actor.set(PARTS_KINDS, kinds as usize);
        object.set(ACTOR_OF_AN_OBJECT, actor.at());
    }
    let record = |object: &Block| Record { object: object.at() as *mut u8, _reserved: 0, flags: 1, data: 0, _rest: 0 };
    let records = objects.iter().map(record).collect();
    World { objects, actors, records, lists, _methods: methods }
}

fn asked(taken: &[Record], next: &[Record]) -> (Seen, Vec<usize>) {
    let lines = RefCell::new(Vec::new());
    let seen = unsafe { ask(taken, next, TITLE, |at| lines.borrow_mut().push(at.addr())) };
    (seen, lines.into_inner())
}

#[test]
fn the_lines_each_kind_of_object_reads_are_asked_for() {
    let world = world(&[WITH_PARTS, WITH_BONES, WIDE, 0x1234], 3, true);
    let (seen, lines) = asked(&world.records, &[]);
    assert_eq!(seen, Seen { objects: 4, groups: 1, with_parts: 1, with_bones: 1, wide: 1 });
    let has = |at: usize| lines.contains(&at);
    for (object, actor) in world.objects.iter().zip(&world.actors) {
        assert!(LINES_OF_AN_OBJECT.iter().chain(&[ACTOR_OF_AN_OBJECT]).all(|at| has(object.at() + at)));
        assert!(LINES_OF_AN_ACTOR.iter().chain(&[0]).all(|at| has(actor.at() + at)));
    }
    for (i, own) in [(1, &LINES_WITH_BONES[..]), (2, &LINES_WHEN_WIDE[..])] {
        for (other, actor) in world.actors.iter().enumerate() {
            assert!(own.iter().all(|at| has(actor.at() + at) == (other == i)), "object {other}, lines of {i}");
        }
    }
    assert!((0..3).all(|n| has(part(0, n) + KIND_OF_A_PART)));
    assert!(!has(part(0, 3) + KIND_OF_A_PART));
    assert!((1..4).all(|i| !has(part(i, 0) + KIND_OF_A_PART)));
    assert!(has(NOWHERE + 0x90));
}

#[test]
fn each_step_is_asked_for_every_object_before_the_next_step() {
    let world = world(&[WITH_PARTS; 8], 2, true);
    let (_, lines) = asked(&world.records, &[]);
    let places = |of: &dyn Fn(usize) -> Vec<usize>| -> (usize, usize) {
        let at: Vec<usize> = (0..8).flat_map(of).map(|line| lines.iter().position(|l| *l == line).unwrap()).collect();
        (*at.iter().min().unwrap(), *at.iter().max().unwrap())
    };
    let steps = [
        places(&|i| vec![world.objects[i].at() + ACTOR_OF_AN_OBJECT]),
        places(&|i| vec![world.actors[i].at()]),
        places(&|i| LINES_OF_AN_OBJECT.map(|at| world.objects[i].at() + at).to_vec()),
        places(&|i| vec![world.lists[i].as_ptr().addr()]),
        places(&|i| (0..2).map(|n| part(i, n) + KIND_OF_A_PART).collect()),
    ];
    assert!(steps.windows(2).all(|two| two[0].1 < two[1].0), "{steps:?}");
}

#[test]
fn a_list_that_is_not_announced_is_never_followed() {
    for (parts, announced) in [(3, false), (0, true), (0, false)] {
        let world = world(&[WITH_PARTS; 3], parts, announced);
        let (seen, lines) = asked(&world.records, &[]);
        assert_eq!(seen.with_parts, 3);
        assert!((0..3).all(|i| !lines.contains(&(part(i, 0) + KIND_OF_A_PART))));
        assert!((0..3).all(|i| !lines.contains(&world.lists[i].as_ptr().addr())));
    }
    let world = world(&[WITH_PARTS], 1000, true);
    let (_, lines) = asked(&world.records, &[]);
    assert_eq!(lines.iter().filter(|at| (0x7000_0000..0x7001_0000).contains(*at)).count(), MOST as usize);
}

#[test]
fn a_record_without_an_object_or_an_actor_asks_for_nothing_of_it() {
    let mut world = world(&[WITH_PARTS; 4], 2, true);
    world.records[0].flags = 0;
    world.records[0].object = NOWHERE as *mut u8;
    world.records[1].object = std::ptr::null_mut();
    world.objects[2].set(ACTOR_OF_AN_OBJECT, 0);
    let (seen, lines) = asked(&world.records, &[]);
    assert_eq!((seen.objects, seen.with_parts), (4, 1));
    let of = |at: usize| lines.iter().filter(|l| (at..at + 0x400).contains(l)).count();
    assert_eq!(of(NOWHERE), 1, "the shape of the last object alone");
    let asked_of = |i: usize| (of(world.objects[i].at()), of(world.actors[i].at()));
    assert_eq!(asked_of(2), (1, 0));
    assert_eq!(asked_of(3), (1 + LINES_OF_AN_OBJECT.len(), 1 + LINES_OF_AN_ACTOR.len()));
}

#[test]
fn of_the_objects_after_these_only_the_first_line_is_asked_for() {
    let world = world(&[WITH_PARTS; 5], 2, true);
    let (seen, lines) = asked(&world.records[..2], &world.records[2..]);
    assert_eq!((seen.objects, seen.with_parts), (2, 2));
    for i in 2..5 {
        let of = |at: usize| lines.iter().filter(|l| (at..at + 0x400).contains(l)).copied().collect::<Vec<_>>();
        assert_eq!(of(world.objects[i].at()), [world.objects[i].at() + ACTOR_OF_AN_OBJECT]);
        assert!(of(world.actors[i].at()).is_empty());
    }
}

#[test]
fn the_last_objects_are_shared() {
    assert!((0..=2 * SHARES).filter(|left| left / SHARES < 2).all(|left| share(left) == 1));
    assert!((0..5000).all(|left| (1..=MOST).contains(&share(left)) && share(left) * SHARES <= left.max(SHARES)));
    assert_eq!(share(MOST * SHARES), MOST);
}

#[test]
fn it_works_by_itself_on_few_processors_and_a_switch_decides_on_any() {
    for processors in 1..=64 {
        assert_eq!(wanted(None, false, processors), processors < 24, "{processors} processors");
        assert!(!wanted(None, true, processors), "the pieces asked for on {processors} processors are what is tried");
        for asked in [false, true] {
            assert!([false, true].iter().all(|pieces| wanted(Some(asked), *pieces, processors) == asked));
        }
    }
}

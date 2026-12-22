// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use super::super::title_for_test::*;
use super::*;
use crate::host::AskedOfList;
use crate::memory::buffer_objects::{self, Heap, Object};
use crate::memory::shadow::{self, ONE_BY_ONE};
use crate::submission::frame::begun_for_test;

const PART: usize = 64 << 10;
const PARTS: usize = 8;
#[cfg(feature = "diagnostics")]
const SETTLING: usize = 2 + SWEEP_PASSES;
#[cfg(not(feature = "diagnostics"))]
const SETTLING: usize = 2;

struct Heaped {
    title: Title,
    objects: Objects,
    written: Vec<Arc<Object>>,
    parts: usize,
}

impl Heaped {
    fn new() -> Self {
        let (title, objects) = Title::new(0x0DDB_1A5E_5BAD_5EED, 96, 16);
        let parts = title.memory as usize + (1 << 20);
        let written: Vec<_> = (0..PARTS)
            .map(|k| Object::new(parts + k * PART, 4096 * (1 + k), 0, 0, Heap::WcHeap, true, false))
            .collect();
        written.iter().for_each(|object| shadow::register_object(object.clone()));
        for k in PARTS..2 * PARTS {
            assert!(crate::memory::regions::take(parts + k * PART, PART));
            shadow::register(k, (parts + k * PART) as u64, PART as u64);
        }
        Heaped { title, objects, written, parts }
    }

    fn change(&mut self) {
        let Heaped { title, objects, written, parts } = self;
        for _ in 0..objects.dice.below(6) {
            let at = title.at(objects.dice.below(title.slots));
            if objects.dice.one_in(4) {
                title.describe(objects, at);
            } else {
                let from = *parts + objects.dice.below(3 * PARTS as u32) as usize * PART;
                let bytes = 256 * u64::from(1 + objects.dice.below(16));
                placed_buffer(&mut objects.dice, from as u64, bytes, at);
            }
        }
        if objects.dice.one_in(6) {
            title.replace_object(objects);
        }
        if objects.dice.one_in(3) {
            title.tell_a_change(objects);
        }
        let k = objects.dice.below(PARTS as u32) as usize;
        match objects.dice.below(4) {
            0 => buffer_objects::lock_opened(&written[k]),
            1 if written[k].lock_open() => {
                buffer_objects::lock_closing(&written[k]);
            }
            _ => {}
        }
    }

    fn list(&self) -> HostList {
        crate::host::made().expect("a device").new_list().expect("a list")
    }

    fn ask(&self, list: &HostList) {
        let mut state = State::default();
        state.set_heaps(&[self.title.heap as This]);
        assert!(state.heap_buffers(list).is_some());
    }

    fn pass(&self, one_by_one: bool) -> [(HostList, AskedOfList); 2] {
        begun_for_test(1);
        ONE_BY_ONE.set(one_by_one);
        let lists = [self.list(), self.list()];
        lists.iter().for_each(|list| self.ask(list));
        order::ahead(&[&lists[1]]);
        lists.map(|list| {
            let asked = list.asked_for_test();
            (list, asked)
        })
    }
}

#[test]
fn copies_held_as_one_are_asked_for_what_they_are_one_by_one() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "copies_held_as_one_are_asked_for_what_they_are_one_by_one", true);
    }
    crate::host::install_warp();
    let mut heaped = Heaped::new();
    let mut most = [0; 4];
    for step in 0..600 {
        heaped.change();
        for _ in 0..SETTLING {
            heaped.pass(step % 2 == 0);
        }
        let first = heaped.objects.dice.one_in(2);
        let [a, b] = [first, !first].map(|one_by_one| heaped.pass(one_by_one));
        let (old, new) = if first { (&a, &b) } else { (&b, &a) };
        for (k, ((_, old), (_, new))) in old.iter().zip(new).enumerate() {
            assert_eq!(old, new, "step {step}, list {k}");
            for (most, n) in most.iter_mut().zip([old.held.len(), old.refreshed.len(), old.open.len(), old.textures.len()]) {
                *most = n.max(*most);
            }
        }
        assert_eq!((&old[0].1.held, &old[0].1.open), (&old[1].1.held, &old[1].1.open), "step {step}: the list ahead of the pass");
    }
    println!("the most copies held, refreshed, objects open and textures of a list: {most:?}");
    assert!(most[0] > 12 && most[1] > 4 && most[2] > 2);
}

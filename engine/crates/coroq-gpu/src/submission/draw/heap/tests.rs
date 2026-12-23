// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::*;

use super::super::title_for_test::*;
use super::*;
use crate::host::AskedOfList;
use crate::memory::buffer_objects::{self, Heap, Object};
use crate::memory::shadow::{self, ONE_BY_ONE};
use crate::submission::descriptor as title;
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

#[test]
fn what_the_title_lets_go_at_its_reset_leaves_its_slots_and_the_card_at_once() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "what_the_title_lets_go_at_its_reset_leaves_its_slots_and_the_card_at_once",
            true,
        );
    }
    crate::host::install_warp();
    const SLOTS: u32 = 8;
    let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..texture(PLANE, 64, 1, 1) };
    let heap = view_heap(SLOTS, true);
    let at = |slot: u32| title::heap(heap).end() - u64::from(SLOTS - slot) * 32;
    let host = title::heap(heap).host().expect("a host heap");
    let shown = |slot: u32| {
        let target = object(&desc);
        title::create_uav(NOTHING, target, std::ptr::null(), &words(&texture_uav()), at(slot));
        assert!(host.mirror(slot, at(slot), true).is_some() && host.keeps(slot));
        let copy = crate::textures::resource::host_copy(target).expect("its host side");
        let mark: ID3D12Fence =
            unsafe { crate::host::made().expect("a device").device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a mark");
        unsafe { copy.texture.SetPrivateDataInterface(&windows::core::GUID::from_u128(0x6b1f), &mark) }.expect("marked");
        (target, mark)
    };
    let lives = |mark: &ID3D12Fence| crate::host::references(mark) > 1;
    begun_for_test(9);
    let [(old, old_mark), (_, kept_mark)] = [0, 1].map(shown);
    begun_for_test(1);
    crate::presentation::upscale::dlss::resetting();
    let (new, new_mark) = shown(2);
    assert!([&old_mark, &kept_mark, &new_mark].into_iter().all(lives));
    let began = std::time::Instant::now();
    [old, new].into_iter().for_each(release);
    while lives(&old_mark) && began.elapsed() < std::time::Duration::from_secs(10) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    println!("the old target left the card after {:.0} ms", began.elapsed().as_secs_f64() * 1e3);
    assert!(!lives(&old_mark) && !host.keeps(0), "the title let it go at its reset");
    assert!(lives(&kept_mark) && host.keeps(1), "the title keeps it");
    assert!(lives(&new_mark) && host.keeps(2), "it was made after the reset: its slot shows it until it is written again");
}

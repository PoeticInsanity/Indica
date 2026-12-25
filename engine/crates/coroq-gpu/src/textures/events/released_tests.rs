// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

#[test]
fn handles_released_together_leave_as_one_at_a_time() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "handles_released_together_leave_as_one_at_a_time", false);
    }
    let key = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
    let shape = handle_shape(&key, 0).expect("a shape");
    let places: Vec<(u64, u64, Arc<Hosted>)> = (0..6)
        .map(|i| (crate::textures::mips::HANDLE | 1 << 24 | i, 0x1000 + 32 * i, Hosted::unallocated_handle()))
        .collect();
    for (handle, slot, hosted) in &places {
        handle_shows(*handle, key, 0, shape.clone(), hosted.clone());
        handle_shows(*handle, key, 0, shape.clone(), Hosted::unallocated_handle());
        with_tracker(|r| {
            r.by_handle.insert(*slot, SlotView { address: *handle, key, view: [0; 10] });
            r.by_address.entry(*handle).or_default().push((*slot, hosted.clone()));
        });
    }
    let shown = |(handle, slot, hosted): &(u64, u64, Arc<Hosted>)| {
        with_tracker(|r| {
            let unbound = with_drain_work(|q| q.unbind.iter().filter(|(s, h)| s == slot && Arc::ptr_eq(h, hosted)).count());
            let lingers = r.lingering.get(slot).is_some_and(|(s, h)| s.address == *handle && Arc::ptr_eq(h, hosted));
            let here = [
                r.entries.contains_key(handle),
                r.waiting.contains_key(handle),
                r.by_address.contains_key(handle),
                r.by_handle.contains_key(slot),
            ];
            (here, hosted.left(), lingers, unbound)
        })
    };
    let (all, none) = (([true; 4], false, false, 0), ([false; 4], true, true, 1));
    assert_eq!(places.iter().map(shown).collect::<Vec<_>>(), [all; 6]);
    places[..2].iter().for_each(|place| handle_released(place.0));
    handles_released(&[places[2].0, places[3].0]);
    handles_released(&[]);
    handles_released(&[places[2].0]);
    assert_eq!(places.iter().map(shown).collect::<Vec<_>>(), [none, none, none, none, all, all]);
}

#[test]
fn only_the_slots_that_show_an_older_texture_are_made_again() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "only_the_slots_that_show_an_older_texture_are_made_again",
            false,
        );
    }
    let key = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
    let shape = handle_shape(&key, 0).expect("a shape");
    let handle = crate::textures::mips::HANDLE | 1 << 24 | 7;
    let [older, now] = [(); 2].map(|()| Hosted::unallocated_handle());
    let slots: Vec<u64> = (0..6).map(|i| 0x1000 + 32 * i).collect();
    with_tracker(|r| {
        let shown = slots.iter().map(|&slot| (slot, if slot & 32 == 0 { older.clone() } else { now.clone() }));
        r.by_address.insert(handle, shown.collect());
    });
    assert_eq!(slots_to_remake(handle), slots, "the registry has no texture there");
    handle_shows(handle, key, 0, shape, now);
    assert_eq!(slots_to_remake(handle), [slots[0], slots[2], slots[4]]);
    assert!(slots_to_remake(handle + 1).is_empty());
}

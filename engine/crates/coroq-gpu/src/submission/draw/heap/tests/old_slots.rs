// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Weak;

use windows::core::Interface;

use super::*;

fn until(what: &str, meanwhile: impl Fn(), done: impl Fn() -> bool) {
    let began = std::time::Instant::now();
    while !done() {
        assert!(began.elapsed() < std::time::Duration::from_secs(30), "{what}");
        meanwhile();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn looked_for(copy: usize, lists: &Weak<()>) -> usize {
    title::let_go_now(&[(copy, title::LetGo { bytes: 0, lists: lists.clone() })].into_iter().collect())
}

struct Old {
    mark: ID3D12Fence,
    copy: usize,
    names_it: This,
    lists: Weak<()>,
}

impl Old {
    fn let_go((target, mark): (This, ID3D12Fence)) -> Self {
        let copy = crate::textures::resource::host_copy(target).expect("its host side").texture.as_raw() as usize;
        let names_it = list_opened();
        let lists = crate::host::lists_open_now();
        release(target);
        Old { mark, copy, names_it, lists }
    }

    fn looked_for(&self) -> usize {
        looked_for(self.copy, &self.lists)
    }

    fn its_list_is_done(&self) {
        list_sent(self.names_it);
        let done = || self.lists.strong_count() == 0;
        until("the card is done with the list that names it", a_list_sent_as_a_title_does, done);
    }
}

fn written_again(seen_at_the_next_draw_only: bool) {
    crate::host::install_warp();
    let heap = view_heap(SLOTS, true);
    let host = title::heap(heap).host().expect("a host heap");
    begun_for_test(9);
    let first = Old::let_go(shown(heap, 0));
    assert_eq!(first.looked_for(), 1);
    let second = Old::let_go(if seen_at_the_next_draw_only {
        let second = shown(heap, 5);
        let [from, to] = [5, 0].map(|slot| title::heap(heap).end() - u64::from(SLOTS - slot) * 32);
        unsafe { std::ptr::copy_nonoverlapping(from as *const u8, to as *mut u8, 32) };
        assert!(host.mirror(0, to, true).is_some());
        second
    } else {
        shown(heap, 0)
    });
    assert_ne!(second.looked_for(), 0);
    first.its_list_is_done();
    until("nothing holds the first any more", a_list_sent_as_a_title_does, || !lives(&first.mark));
    assert_ne!(second.looked_for(), 0);
    assert!(host.keeps(0) && lives(&second.mark), "a list not sent yet names what the title wrote there since");
    second.its_list_is_done();
    second.looked_for();
    assert!(!host.keeps(0), "the card is done with the second too");
    until("nothing holds the second any more", a_list_sent_as_a_title_does, || !lives(&second.mark));
}

#[test]
fn a_slot_written_again_waits_for_its_new_view() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_slot_written_again_waits_for_its_new_view", true);
    }
    written_again(false);
}

#[test]
fn a_slot_seen_with_a_new_view_at_a_draw_waits_for_that_view() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_slot_seen_with_a_new_view_at_a_draw_waits_for_that_view",
            true,
        );
    }
    written_again(true);
}

#[test]
fn a_slot_whose_buffer_is_gone_waits_for_the_lists_open_when_it_is_seen() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_slot_whose_buffer_is_gone_waits_for_the_lists_open_when_it_is_seen",
            true,
        );
    }
    crate::host::install_warp();
    begun_for_test(9);
    let Heaped { title: shown, objects: mut others, parts, .. } = Heaped::new();
    let heap = title::heap(shown.heap as This);
    let host = heap.host().expect("a host heap");
    let (slot, from) = (5, (parts + PARTS * PART) as u64);
    let at = heap.handle(slot).expect("a slot of the heap");
    placed_buffer_read(&mut others.dice, from, 4096, at);
    assert!(host.mirror(slot, at, true).is_some() && host.keeps(slot));
    let look = |lists: &OpenLists| resolve_slot(host, slot, Some(at), false, Was::Buffer, lists);
    assert!(matches!(look(&OpenLists::default()), Resolved::Now(Some(_))), "its buffer is there");
    (0..AHEAD_OF_THE_CARD).for_each(|_| list_sent(list_opened()));
    let names_it = list_opened();
    shadow::unregister(PARTS, from);
    assert!(matches!(look(&OpenLists::default()), Resolved::Dropped(_)), "its buffer is gone");
    let sent = crate::host::started();
    until("the card is done with what was sent before", a_list_sent_as_a_title_does, || crate::host::finished() >= sent);
    let clear = || host.unmake_due(|index| heap.handle(index));
    clear();
    assert!(host.keeps(slot), "a list not sent yet may name it");
    list_sent(names_it);
    until("the card is done with that list too", a_list_sent_as_a_title_does, || {
        clear();
        !host.keeps(slot)
    });
}

#[derive(PartialEq)]
enum Then {
    ALook,
    NoLook,
}

fn on_a_card_far_behind(sent_since: u64, then: Then) {
    unsafe { std::env::set_var("COROQ_CARD_EMULATE_MB", "512") };
    crate::host::install_warp();
    let card = crate::host::made().expect("a device");
    let gate: ID3D12Fence = unsafe { card.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    let open = |value| unsafe { gate.Signal(value) }.expect("the card goes on");
    let heap = view_heap(SLOTS, true);
    let host = title::heap(heap).host().expect("a host heap");
    begun_for_test(9);
    let (old, mark) = shown(heap, 0);
    let copy = crate::textures::resource::host_copy(old).expect("its host side").texture.as_raw() as usize;
    begun_for_test(1);
    card.hold_queue(GRAPHICS, &gate, 1);
    list_sent(list_opened());
    card.hold_queue(GRAPHICS, &gate, 2);
    crate::presentation::upscale::dlss::resetting();
    assert!(crate::presentation::upscale::reset::before_the_new_ones(), "the card has no room for the new ones");
    release(old);
    let look = || looked_for(copy, &Weak::new());
    assert_eq!(look(), 1);
    for _ in 0..sent_since {
        list_sent(list_opened());
        assert_eq!(look(), 1, "the card has drawn nothing yet");
    }
    LOOKS_ARE_OVER.store(then == Then::NoLook, std::sync::atomic::Ordering::Release);
    open(1);
    until("the card draws what was sent before the reset", || (), || crate::host::finished() != 0);
    match then {
        Then::ALook => {
            look();
            assert!(!host.keeps(0), "the first look after the card drew what was sent before the title let it go");
        }
        Then::NoLook => until("it goes without another look", || (), || !host.keeps(0)),
    }
    assert_eq!(crate::host::finished(), 1, "what was sent later still waits on the card");
    if sent_since > 0 {
        open(2);
    }
    until("the card has its memory back", || (), || !lives(&mark));
    open(2);
}

#[test]
fn an_old_target_goes_once_a_card_without_room_drew_what_was_sent_before() {
    if !is_the_child() {
        let name = "an_old_target_goes_once_a_card_without_room_drew_what_was_sent_before";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    on_a_card_far_behind(0, Then::ALook);
}

#[test]
fn what_is_sent_later_does_not_keep_the_slot_of_an_old_target() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "what_is_sent_later_does_not_keep_the_slot_of_an_old_target",
            true,
        );
    }
    on_a_card_far_behind(3, Then::ALook);
}

#[test]
fn an_old_target_does_not_wait_for_the_next_look() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "an_old_target_does_not_wait_for_the_next_look", true);
    }
    on_a_card_far_behind(0, Then::NoLook);
}

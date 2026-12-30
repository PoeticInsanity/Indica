// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};

use super::super::title_for_test::*;
use super::*;
use crate::host::landed_slots;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::descriptor::{self as title, dynamic_slots_counted, dynamic_slots_wait_for_test};
use crate::submission::frame::begun_for_test;
use crate::submission::list;
use crate::submission::queue::host_queues::GRAPHICS;

const BUNDLE: u32 = 64;
const BUNDLES: usize = 16;
const LISTS: usize = 4;
const SOON: Duration = Duration::from_secs(30);

struct Slots {
    heap: This,
    host: &'static HostHeap,
}

struct Gate(ID3D12Fence);

unsafe impl Send for Gate {}

impl Gate {
    fn before_the_next_lists() -> Gate {
        let host = crate::host::made().expect("a device");
        let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        unsafe { host.graphics().0.Wait(&gate, 1) }.expect("a card that waits");
        Gate(gate)
    }

    fn opens(&self) {
        unsafe { self.0.Signal(1) }.expect("a card that goes on");
    }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < SOON, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn all_landed(sent: &[u64]) {
    let last = sent.iter().copied().max().unwrap_or(0);
    until("the card has run the lists", || crate::host::finished() >= last);
}

impl Slots {
    fn new() -> Slots {
        crate::host::install_warp();
        let heap = view_heap(64, true);
        Slots { heap, host: title::heap(heap).host().expect("a host heap") }
    }

    fn few() -> Slots {
        let slots = Slots::new();
        let left = BUNDLE * BUNDLES as u32;
        assert!(slots.host.dynamic(slots.host.free_for_test() - left).is_some());
        assert_eq!(slots.host.free_for_test(), left);
        slots
    }

    fn a_list(&self, bundles: usize) -> (This, Vec<Option<u32>>) {
        let iid = &crate::textures::resource::PAGEABLE_IIDS[1];
        let allocator = made(|out| list::create_allocator(NOTHING, 0, iid, out));
        let opened = made(|out| list::create_list(NOTHING, 0, 0, allocator, NOTHING, iid, out));
        let runs = list::with_recording(opened, |list, state| {
            state.set_heaps(&[self.heap]);
            let ctx = state.view_ctx(list).expect("a view heap");
            (0..bundles).map(|_| state.bundle_run(ctx, BUNDLE)).collect()
        });
        (opened, runs.expect("a list to record"))
    }

    fn sent(&self, bundles: usize) -> u64 {
        let (opened, runs) = self.a_list(bundles);
        assert!(runs.iter().all(Option::is_some));
        sent(opened)
    }

    fn all_on_the_card(&self) -> Vec<u64> {
        let sent = (0..LISTS).map(|_| self.sent(BUNDLES / LISTS)).collect();
        assert_eq!(self.host.free_for_test(), 0);
        sent
    }

    fn all_free(&self) {
        let left = BUNDLE * BUNDLES as u32;
        until("every slot is given back", || self.host.free_for_test() == left);
        until("nothing is on the card", || !landed_slots::next_landing(Duration::ZERO));
        begun_for_test(1);
    }
}

fn sent(opened: This) -> u64 {
    type Close = extern "system" fn(This) -> i32;
    let close = unsafe { std::mem::transmute::<*const (), Close>((*opened).table().add(9).read()) };
    assert_eq!(close(opened), 0);
    let (lists, order) = list::detach(&[opened]);
    crate::host::made().expect("a device").execute_late(lists, order, GRAPHICS, [0; 2]);
    crate::host::started()
}

#[test]
fn a_draw_without_a_slot_waits_for_the_card_and_never_for_long() {
    if !is_the_child() {
        let name = "a_draw_without_a_slot_waits_for_the_card_and_never_for_long";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let slots = Slots::few();
    begun_for_test(1);
    dynamic_slots_wait_for_test(SOON);
    let gate = Gate::before_the_next_lists();
    let on_the_card = slots.all_on_the_card();
    assert_eq!(dynamic_slots_counted(), [0; 4]);
    let began = Instant::now();
    let card = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        gate.opens();
    });
    let (opened, runs) = slots.a_list(1);
    println!("slots after {:.1} ms, {:?}", began.elapsed().as_secs_f64() * 1e3, dynamic_slots_counted());
    assert!(runs[0].is_some() && began.elapsed() >= Duration::from_millis(40));
    assert!(crate::host::finished() >= on_the_card[0], "only a list the card has run gives its slots");
    let [_, _, stood, without] = dynamic_slots_counted();
    assert_eq!([stood, without], [1, 0]);
    card.join().expect("the card goes on");
    all_landed(&[sent(opened)]);
    slots.all_free();

    let most = Duration::from_millis(60);
    dynamic_slots_wait_for_test(most);
    let gate = Gate::before_the_next_lists();
    let on_the_card = slots.all_on_the_card();
    let began = Instant::now();
    let (opened, runs) = slots.a_list(3);
    println!("no slot after {:.1} ms, {:?}", began.elapsed().as_secs_f64() * 1e3, dynamic_slots_counted());
    assert_eq!((runs, slots.host.free_for_test()), (vec![None; 3], 0));
    assert!(began.elapsed() >= most);
    let [_, _, stood, without] = dynamic_slots_counted();
    assert_eq!([stood, without], [2, 3], "an image waits once for a card that does not come");
    begun_for_test(1);
    assert_eq!(slots.a_list(1).1, [None]);
    let [_, _, stood, without] = dynamic_slots_counted();
    assert_eq!([stood, without], [3, 4], "the next one tries again");
    gate.opens();
    all_landed(&on_the_card);
    slots.all_free();

    let (kept, runs) = slots.a_list(BUNDLES);
    assert!(runs.iter().all(Option::is_some));
    assert_eq!(slots.a_list(1).1, [None]);
    let [_, _, stood, without] = dynamic_slots_counted();
    assert_eq!([stood, without], [3, 5], "nothing is on the card: nothing to wait for");
    all_landed(&[sent(opened), sent(kept)]);
    slots.all_free();
}

#[test]
fn with_room_left_only_the_thread_of_the_landed_lists_gives_slots_back() {
    if !is_the_child() {
        let name = "with_room_left_only_the_thread_of_the_landed_lists_gives_slots_back";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let slots = Slots::new();
    landed_slots::starve_for_test(true);
    let whole = slots.host.free_for_test();
    let sent: Vec<u64> = (0..LISTS).map(|_| slots.sent(BUNDLES)).collect();
    all_landed(&sent);
    until("the lists have landed", || landed_slots::owed_for_test() == LISTS);
    let (_, runs) = slots.a_list(BUNDLES);
    assert!(runs.iter().all(Option::is_some));
    assert_eq!((dynamic_slots_counted(), landed_slots::owed_for_test()), ([0; 4], LISTS));
    let of_a_list = BUNDLE * BUNDLES as u32;
    assert_eq!(slots.host.free_for_test(), whole - of_a_list * (LISTS as u32 + 1));
    landed_slots::starve_for_test(false);
    until("the thread gives them back", || slots.host.free_for_test() == whole - of_a_list);
    assert_eq!((dynamic_slots_counted(), landed_slots::owed_for_test()), ([0; 4], 0));
}

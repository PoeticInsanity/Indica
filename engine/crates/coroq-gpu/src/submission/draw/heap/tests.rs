// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::*;

use super::super::title_for_test::*;
use super::*;
use crate::host::AskedOfList;
use crate::memory::alias_pool::left::LOOKS_ARE_OVER;
use crate::memory::alias_pool::tiles::tests::{colour_at, one_memory_at_two_addresses};
use crate::memory::buffer_objects::{self, Heap, Object};
use crate::memory::shadow::{self, ONE_BY_ONE};
use crate::submission::frame::begun_for_test;
use crate::submission::queue::host_queues::GRAPHICS;
use crate::submission::{descriptor as title, list};

mod ended_kinds;
mod old_slots;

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

const SLOTS: u32 = 8;

fn shown(heap: This, slot: u32) -> (This, ID3D12Fence) {
    let target = object(&D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..texture(PLANE, 64, 1, 1) });
    (target, shown_by(heap, slot, target))
}

fn shown_by(heap: This, slot: u32, target: This) -> ID3D12Fence {
    let at = title::heap(heap).end() - u64::from(SLOTS - slot) * 32;
    let host = title::heap(heap).host().expect("a host heap");
    title::create_uav(NOTHING, target, std::ptr::null(), &words(&texture_uav()), at);
    assert!(host.mirror(slot, at, true).is_some() && host.keeps(slot));
    mark_on(&crate::textures::resource::host_copy(target).expect("its host side").texture)
}

fn mark_on(object: &ID3D12Object) -> ID3D12Fence {
    let mark: ID3D12Fence =
        unsafe { crate::host::made().expect("a device").device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a mark");
    unsafe { object.SetPrivateDataInterface(&windows::core::GUID::from_u128(0x6b1f), &mark) }.expect("marked");
    mark
}

fn list_opened() -> This {
    let iid = &crate::textures::resource::PAGEABLE_IIDS[1];
    let allocator = made(|out| list::create_allocator(NOTHING, 0, iid, out));
    made(|out| list::create_list(NOTHING, 0, 0, allocator, NOTHING, iid, out))
}

fn list_closed(list: This) {
    let close = unsafe { std::mem::transmute::<*const (), extern "system" fn(This) -> i32>((*list).table().add(9).read()) };
    assert_eq!(close(list), 0);
}

fn list_sent(list: This) {
    list_closed(list);
    let (lists, order) = list::detach(&[list]);
    crate::host::made().expect("a device").execute_late(lists, order, GRAPHICS, [0; 2]);
}

const AHEAD_OF_THE_CARD: u64 = 3;

fn a_list_sent_as_a_title_does() {
    if crate::host::started() < crate::host::finished() + AHEAD_OF_THE_CARD {
        list_sent(list_opened());
    }
}

fn lives(mark: &ID3D12Fence) -> bool {
    crate::host::references(mark) > 1
}

fn gone(mark: &ID3D12Fence, mut meanwhile: impl FnMut()) -> f64 {
    let began = std::time::Instant::now();
    while lives(mark) && began.elapsed() < std::time::Duration::from_secs(30) {
        meanwhile();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    began.elapsed().as_secs_f64() * 1e3
}

const NO_ROOM: Option<&str> = Some("512");

fn let_go_at_a_reset(asked: Option<&str>, card_mb: Option<&str>, at_once: bool) {
    for (switch, value) in [("COROQ_CARD_AS", None), ("COROQ_OLD_TARGETS_FIRST", asked), ("COROQ_CARD_EMULATE_MB", card_mb)] {
        match value {
            Some(value) => unsafe { std::env::set_var(switch, value) },
            None => unsafe { std::env::remove_var(switch) },
        }
    }
    crate::host::install_warp();
    assert_eq!(crate::memory::ballast::bytes(), 0, "what the software card holds is the PC's memory");
    let heap = view_heap(SLOTS, true);
    let host = title::heap(heap).host().expect("a host heap");
    begun_for_test(9);
    let [(old, old_mark), (_, kept_mark)] = [0, 1].map(|slot| shown(heap, slot));
    let pooled = colour_at(one_memory_at_two_addresses(), 64, 64);
    let pooled_mark = shown_by(heap, 3, pooled);
    begun_for_test(1);
    LOOKS_ARE_OVER.store(true, std::sync::atomic::Ordering::Release);
    release(pooled);
    crate::presentation::upscale::dlss::resetting();
    let (new, new_mark) = shown(heap, 2);
    assert!([&old_mark, &kept_mark, &new_mark, &pooled_mark].into_iter().all(lives));
    [old, new].into_iter().for_each(release);
    let next_picture = list_opened();
    LOOKS_ARE_OVER.store(false, std::sync::atomic::Ordering::Release);
    if at_once {
        println!("the old target left the card after {:.0} ms", gone(&old_mark, || ()));
        println!("the pool's old target left it {:.0} ms later", gone(&pooled_mark, || ()));
        assert_eq!(crate::host::list_fence::title_lists_open(), 1, "the list of the next picture is not sent yet");
        assert!(!lives(&pooled_mark) && !host.keeps(3), "the title let its pool go just before its reset told of itself");
    } else {
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(lives(&old_mark), "it stays until the title has sent its next picture");
        list_sent(next_picture);
        println!("the old target left {:.0} ms after the next picture", gone(&old_mark, a_list_sent_as_a_title_does));
    }
    assert!(!lives(&old_mark) && !host.keeps(0), "the title let it go at its reset");
    assert!(lives(&kept_mark) && host.keeps(1), "the title keeps it");
    assert!(lives(&new_mark) && host.keeps(2), "it was made after the reset: its slot shows it until it is written again");
}

#[test]
fn old_targets_leave_after_the_next_picture_where_the_card_has_room() {
    if !is_the_child() {
        let name = "old_targets_leave_after_the_next_picture_where_the_card_has_room";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let_go_at_a_reset(None, None, false);
}

#[test]
fn old_targets_leave_their_slots_and_the_card_at_once_where_it_has_no_room() {
    if !is_the_child() {
        let name = "old_targets_leave_their_slots_and_the_card_at_once_where_it_has_no_room";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let_go_at_a_reset(None, NO_ROOM, true);
}

#[test]
fn old_targets_leave_at_once_on_any_card_when_the_switch_says_so() {
    if !is_the_child() {
        let name = "old_targets_leave_at_once_on_any_card_when_the_switch_says_so";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let_go_at_a_reset(Some("1"), None, true);
}

#[test]
fn old_targets_leave_after_the_next_picture_on_any_card_when_the_switch_says_so() {
    if !is_the_child() {
        let name = "old_targets_leave_after_the_next_picture_on_any_card_when_the_switch_says_so";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let_go_at_a_reset(Some("0"), NO_ROOM, false);
}

#[test]
fn a_list_not_sent_yet_keeps_the_target_it_names_and_the_slot_that_shows_it() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_list_not_sent_yet_keeps_the_target_it_names_and_the_slot_that_shows_it",
            true,
        );
    }
    crate::host::install_warp();
    let heap = view_heap(SLOTS, true);
    let host = title::heap(heap).host().expect("a host heap");
    begun_for_test(9);
    let (old, mark) = shown(heap, 0);
    let open = list_opened();
    let names = crate::textures::resource::host_copy(old).expect("its host side");
    list::host_list(open).expect("a host list").keep(&names.texture);
    drop(names);
    begun_for_test(1);
    crate::presentation::upscale::dlss::resetting();
    release(old);
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(lives(&mark) && host.keeps(0), "the title recorded a list that names it and has not sent it yet");
    list_sent(open);
    println!("the target left the card {:.0} ms after the list was sent", gone(&mark, a_list_sent_as_a_title_does));
    assert!(!lives(&mark) && !host.keeps(0), "the card is done with the list");
}

fn let_go_by_the_layer() -> [(&'static str, ID3D12Fence); 3] {
    let device = &crate::host::made().expect("a device").device;
    let on_the_card = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let (part, buffers) = (PART as u64, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS);
    let room = D3D12_HEAP_DESC { SizeInBytes: part, Properties: on_the_card, Flags: buffers, ..Default::default() };
    let slots = D3D12_DESCRIPTOR_HEAP_DESC {
        Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
        NumDescriptors: SLOTS,
        ..Default::default()
    };
    let (mut memory, mut picture): (Option<ID3D12Heap>, Option<ID3D12Resource>) = (None, None);
    let views: ID3D12DescriptorHeap = unsafe {
        let (none, common) = (D3D12_HEAP_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON);
        device.CreateHeap(&room, &mut memory).expect("memory");
        device.CreateCommittedResource(&on_the_card, none, &texture(PLANE, 64, 1, 1), common, None, &mut picture).expect("a picture");
        device.CreateDescriptorHeap(&slots).expect("views")
    };
    let (memory, picture) = (memory.expect("memory"), picture.expect("a picture"));
    let marks = [("memory", mark_on(&memory)), ("a texture", mark_on(&picture)), ("descriptors", mark_on(&views))];
    crate::host::retire(memory);
    crate::host::retire(picture);
    crate::host::retire(views);
    marks
}

#[test]
fn a_list_closed_empty_holds_nothing_back_even_with_the_layers_marks_in_it() {
    const NAME: &str = "a_list_closed_empty_holds_nothing_back_even_with_the_layers_marks_in_it";
    const SWITCH: &str = "COROQ_LIST_FENCE_MARKS";
    if !is_the_child() {
        for [markers, times, switch] in [["0", "0", "1"], ["1", "0", "1"], ["0", "1", "1"], ["1", "0", "0"]] {
            let mut test = a_process_for(module_path!(), NAME, true);
            test.env("COROQ_GPU_MARKERS", markers).env("COROQ_CARD_TIMES", times).env(SWITCH, switch);
            let output = test.output().expect("a process");
            let said = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && said.contains("1 passed"), "{said}\n{}", String::from_utf8_lossy(&output.stderr));
            print!("markers {markers}, times {times}, {SWITCH}={switch}: {said}");
        }
        return;
    }
    crate::host::install_warp();
    list_closed(list_opened());
    let marks = let_go_by_the_layer();
    for _ in 0..20 {
        a_list_sent_as_a_title_does();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if std::env::var(SWITCH).is_ok_and(|asked| asked == "0") {
        return assert!(marks.iter().all(|(_, mark)| lives(mark)), "nothing waits for the list: this replays nothing");
    }
    for (what, mark) in &marks {
        println!("{what} left {:.0} ms later", gone(mark, a_list_sent_as_a_title_does));
        assert!(!lives(mark), "{what} still waits for a list the title closed empty");
    }
    assert_eq!(crate::host::list_fence::title_lists_open(), 0);
}

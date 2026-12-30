// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::{BESIDE_FOR_TEST, MOVES_FOR_TEST};
use crate::memory::shadow;
use crate::memory::wc_heap::final_ranges::{self, Lock, Resource};

const RING: usize = 0x34_0000_0000;
const MEMBER: usize = 192 << 10;
const APART: usize = 256 << 10;
const WITHIN: u64 = 0x1_0200;
const GPU_WRITES: u16 = 0x88;
const OWN_MEMORY: u16 = 4;

const LIT_ONCE: &str = "draw each image once, its lights in a ring the title rewrites";
const LIT_TWICE: &str = "draw each image and the one in the middle, their lights in a ring the title rewrites";
const LIT_FURTHER_ON: &str = "draw an image in the middle after each, its lights in a ring the title rewrites";
const LIT_WHERE_NOBODY_SAYS: &str = "draw an image in the middle after each, its lights in a ring nobody knows";

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [LIT_FURTHER_ON, LIT_WHERE_NOBODY_SAYS].contains(&role) {
        child.env(SWITCH, "1");
    }
}

pub(super) fn member(image: u64) -> Resource {
    let memory = RING + (image % PLACES) as usize * APART;
    Resource { mem_flags: OWN_MEMORY, bind: GPU_WRITES, memory, len: MEMBER }
}

fn lights_of(image: u64) -> u64 {
    member(image).memory as u64 + WITHIN
}

pub(super) fn a_ring() {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    const MEM_WRITE_WATCH: u32 = 0x20_0000;
    let (len, kind) = (PLACES as usize * APART, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH);
    let there = unsafe { VirtualAlloc(RING as *const _, len, kind, PAGE_READWRITE) } as usize;
    assert_eq!(there, RING);
    crate::memory::regions::reserved(RING, len, 0x2000_3000, 0x283, 0x2404, false);
    for n in 0..PLACES {
        let resource = member(n);
        final_ranges::ring_filling(true);
        final_ranges::taken_rings_making(true);
        final_ranges::creating(GPU_WRITES, OWN_MEMORY, true, false);
        shadow::register(n as usize + 1, resource.memory as u64, resource.len as u64);
        final_ranges::created(resource, false);
        final_ranges::create_ended(true);
        final_ranges::taken_rings_making(false);
        final_ranges::ring_filling(false);
        assert!(crate::memory::regions::in_taken(resource.memory, resource.len), "the card owns it");
    }
}

pub(super) fn rewritten_by(image: u64, writes: impl FnOnce(u64)) {
    let resource = member(image);
    let lock = Lock { ptr: resource.memory, size: resource.len, mode: 2, resource: Some(resource) };
    final_ranges::locked(lock);
    writes(resource.memory as u64);
    final_ranges::unlocking(lock);
}

fn rewritten(image: u64, lights: &[[f32; 4]]) {
    rewritten_by(image, |_| lights.iter().zip(0..).for_each(|(lights, n)| write(lights_of(image) + n * CONSTANTS, lights)));
}

fn further_on(image: &Image<'_>, ahead: f32) -> Vec<Patch> {
    let number = RECORDED.load(Ordering::Relaxed);
    if number == 0 || ahead < 0.0 {
        return Vec::new();
    }
    let bytes = |of: [f32; 4]| of.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
    let (at, was) = (lights_of(number), bytes(as_the_title_gives(number)));
    let mut read = [0u8; 16];
    assert!((image.read_all)(&[(at, read.len())], &mut read));
    assert_eq!(read[..], was[..], "image {number}");
    vec![Patch { at, was: was.into(), now: bytes(in_the_middle(number)).into() }]
}

fn lit(role: &str) {
    let scene = Moving::new();
    a_ring();
    crate::pipeline::wait_until_all_made();
    let host = crate::host::host().expect("a card");
    if [LIT_FURTHER_ON, LIT_WHERE_NOBODY_SAYS].contains(&role) {
        crate::host::PresentQueue::for_test(host);
        MOVES_FOR_TEST.set(further_on).expect("set once");
    }
    if role == LIT_FURTHER_ON {
        let blocks = (0..PLACES).map(member).map(|one| one.memory as u64..(one.memory + one.len) as u64);
        BESIDE_FOR_TEST.set(blocks.collect()).expect("set once");
    }
    scene.begun();
    let card = Card::new(host);
    let on_the_card = |at: u64, len: u64| {
        let copy = shadow::find(at, len).expect("a copy on the card");
        read_back(host, &card, &copy.buffer, copy.offset_in(at).expect("inside"), len as usize / 4)
    };
    let said = |image: u64| {
        let lights = on_the_card(lights_of(image), 16);
        assert_eq!(lights[..], as_the_title_gives(image).map(f32::to_bits)[..], "image {image}, once the one in the middle is drawn");
        let sums = on_the_card(address(scene.sums), SUMS_BYTES);
        let [_, stored] = scene.turned(image);
        let (sums, picture) = (summed(sums.iter().flat_map(|word| word.to_le_bytes())), summed(texels(stored).into_iter()));
        println!("image {image} ends with sums {sums:016x} and texels {picture:016x}");
    };
    let recorded = |list, image| {
        RECORDED.store(image, Ordering::Relaxed);
        let both = role == LIT_TWICE;
        let lights = [as_the_title_gives(image), in_the_middle(image)];
        rewritten(image, &lights[..if both { 2 } else { 1 }]);
        scene.recorded_by(list, image, lights_of(image));
        if both {
            let [_, stored] = scene.turned(image);
            for written in [stored, scene.sums] {
                turned(list, written, STORED, READ);
                turned(list, written, READ, STORED);
            }
            scene.averaged(list, image, lights_of(image) + CONSTANTS);
        }
    };
    scene.images.all(recorded, said);
    host.log_messages();
}

#[test]
fn what_lies_beside_the_heap_is_moved_on_and_comes_back() {
    if let Some((role, _)) = role() {
        lit(&role);
        return;
    }
    let test = "beside::what_lies_beside_the_heap_is_moved_on_and_comes_back";
    let told = told_by(test, [LIT_ONCE, LIT_TWICE, LIT_FURTHER_ON, LIT_WHERE_NOBODY_SAYS]);
    let [once, twice, further_on, nobody] = told.each_ref().map(|told| ends(told));
    assert_eq!(once.len(), ONE_AT_A_TIME as usize + 1);
    assert!(twice.windows(2).all(|two| two[0] != two[1]), "nothing moves: {twice:?}");
    assert!(once.iter().zip(&twice).all(|(once, twice)| once != twice), "{twice:?}");
    assert_eq!(further_on, twice);
    assert_eq!(nobody, once, "an image whose lights stay behind is not drawn");
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, 0, IMAGES + 1, 1]);
    assert_eq!(told[2].matches(", 1.0 of them outside the title's graphics heap").count() as u64, IMAGES);
    told.iter().for_each(|told| without_a_fault(told));
}

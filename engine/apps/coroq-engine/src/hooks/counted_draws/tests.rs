// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use super::super::title_image::{self, aims_at};
use super::*;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
};

const NOTHING: u8 = 0x90;
const CALL: usize = BETWEEN + TO_THE_CALL;
const LEN: usize = CALL + THE_ARGUMENTS_TAKEN.len();
const ENTER: [u8; 4] = [0x48, 0x83, 0xEC, 0x28];
const LEAVE: [u8; 5] = [0x48, 0x83, 0xC4, 0x28, 0xC3];

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn of_the_title() -> [u8; LEN] {
    let mut code = [NOTHING; LEN];
    code[..HEAP_OF_THE_LISTS.len()].copy_from_slice(&HEAP_OF_THE_LISTS);
    code[BETWEEN..][..HEAP_OF_THE_ARGUMENTS.len()].copy_from_slice(&HEAP_OF_THE_ARGUMENTS);
    code[CALL..].copy_from_slice(&THE_ARGUMENTS_TAKEN);
    code
}

fn heap(chosen: &[u8], counted: u32) -> u32 {
    let code = [&[0x57, 0x89, 0xcf][..], chosen, &[0x44, 0x89, 0xc0, 0x5f, 0xc3]].concat();
    unsafe {
        let page = VirtualAlloc(std::ptr::null(), code.len(), MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
        assert!(!page.is_null());
        std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
        let run: extern "system" fn(u32) -> u32 = std::mem::transmute(page);
        let heap = run(counted);
        VirtualFree(page, 0, MEM_RELEASE);
        heap
    }
}

#[test]
fn the_arguments_of_a_draw_the_title_counts_come_from_the_heap_of_its_lists() {
    let _turn = ONE_AT_A_TIME.lock();
    let chosen = |code: &[u8; LEN]| [0, 4].map(|counted| heap(&code[BETWEEN..][..HEAP_OF_THE_ARGUMENTS.len()], counted));
    let mut code = of_the_title();
    assert_eq!(chosen(&code), [1, 1]);
    unsafe { install(code.as_mut_ptr() as usize + BETWEEN, 0) }.unwrap();
    assert_eq!(chosen(&code), [1, 5]);
    let changed = |at: usize| (BETWEEN..BETWEEN + HEAP_OF_THE_ARGUMENTS.len()).contains(&at) || at > CALL;
    assert!(code.iter().zip(of_the_title()).enumerate().all(|(at, (&now, before))| now == before || changed(at)));
}

#[test]
fn the_title_holds_the_code_that_is_changed() {
    let events = coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.heap_events).expect("a known build");
    assert_eq!(events.args_heap, HERE);
    title_image::assert_holds(HERE - BETWEEN, &HEAP_OF_THE_LISTS);
    title_image::assert_holds(HERE, &HEAP_OF_THE_ARGUMENTS);
    title_image::assert_holds(HERE + TO_THE_CALL, &THE_ARGUMENTS_TAKEN);
    assert_eq!(aims_at(HERE + TO_THE_CALL, &THE_ARGUMENTS_TAKEN, 1, 0), HERE + TO_THE_HEAPS);
}

#[test]
fn other_code_is_left_as_it_is() {
    let _turn = ONE_AT_A_TIME.lock();
    for byte in [1, HEAP_OF_THE_LISTS.len() - 4, BETWEEN + 2, CALL, CALL + 2] {
        let mut code = of_the_title();
        code[byte] ^= 1;
        let before = code;
        let done = unsafe { install(code.as_mut_ptr() as usize + BETWEEN, 0) };
        assert!(matches!(done, Err(DetourError::OtherCode(_))));
        assert_eq!(code, before);
    }
}

#[test]
fn the_lists_keep_room_and_every_other_call_goes_as_it_was() {
    let _turn = ONE_AT_A_TIME.lock();
    let page = |rva: usize| (rva & !0xFFF)..(rva & !0xFFF) + 0x1000;
    let (call, heaps) = (HERE + TO_THE_CALL, HERE + TO_THE_HEAPS);
    let base = title_image::with_pages(page(heaps).end, &[page(HERE), page(heaps)]);
    let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
    write(HERE - BETWEEN, &of_the_title());
    write(call - ENTER.len(), &ENTER);
    write(call + THE_ARGUMENTS_TAKEN.len(), &LEAVE);
    let cursors = [const { AtomicU64::new(0) }; 6];
    let take: Take = unsafe { std::mem::transmute(base + call - ENTER.len()) };
    let says: [&[u8]; 3] = [&[0x48, 0x89, 0xC8, 0xC3], &[0x89, 0xD0, 0xC3], &[0x44, 0x89, 0xC0, 0xC3]];
    let asked = |heap: u32| {
        says.map(|code| {
            write(heaps, code);
            take(0x500, 3, heap)
        })
    };
    let least = 0x500 + LEFT_TO_THE_LISTS;
    cursors[5].store(least << 32, Ordering::Relaxed);
    assert_eq!([1, 4, 5].map(asked), [1, 4, 5].map(|heap| [0x500, 3, heap as usize]), "as the title has it");
    unsafe { install(base + HERE, cursors.as_ptr() as usize) }.expect("placed");
    for (top, bottom, heap) in [
        (least, 0, 5),
        (least - 1, 0, 1),
        (0x10_0000, 0x10_0000 - least, 5),
        (0x10_0000, 0x10_0001 - least, 1),
        (0x100, 0x200, 1),
    ] {
        cursors[5].store(top << 32 | bottom, Ordering::Relaxed);
        assert_eq!(asked(5), [0x500, 3, heap], "{top:#x} {bottom:#x}");
        assert_eq!([1, 4].map(asked), [1, 4].map(|heap| [0x500, 3, heap as usize]), "{top:#x} {bottom:#x}");
    }
    assert!(unsafe { install(base + HERE, cursors.as_ptr() as usize) }.is_err());
}

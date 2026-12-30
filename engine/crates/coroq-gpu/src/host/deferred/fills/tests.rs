// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_NOACCESS, PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualAlloc, VirtualProtect,
};

use super::super::{Batch, StepFrom};
use super::*;
use crate::host::HostList;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const PAGE: usize = 4 << 10;

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % end
    }
}

fn memory(bytes: usize) -> usize {
    let at = unsafe { VirtualAlloc(std::ptr::null(), bytes, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    assert_ne!(at, 0);
    at
}

fn a_heap_of_the_title(bytes: usize) -> usize {
    let at = memory(bytes);
    regions::reserved(at, bytes, 0x2000_3000, 0x283, 0x2404, false);
    at
}

fn pages_the_runtime_shows(bytes: usize) -> usize {
    let at = memory(bytes);
    title_pages::title_memory_view(at, bytes, 1, 0);
    at
}

fn put(at: usize, bytes: usize, seed: u64) {
    let words = unsafe { std::slice::from_raw_parts_mut(at as *mut u64, bytes / 8) };
    words.iter_mut().enumerate().for_each(|(n, word)| *word = (seed ^ n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
}

fn sent(lists: &[HostList], together: bool) {
    let mut batch = Batch { fills: together.then(Fills::of_a_submission), ..Batch::default() };
    lists.iter().for_each(|list| list.run_deferred(&mut batch));
    batch.flush();
}

#[test]
fn the_switch_takes_what_turns_it_on() {
    assert!(["1", " on ", "true"].into_iter().all(|said| asked(Some(said))));
    assert!([None, Some(""), Some("0"), Some("off")].into_iter().all(|said| !asked(said)));
}

#[test]
fn fills_held_together_give_the_bytes_each_gave_alone() {
    const NAME: &str = "fills_held_together_give_the_bytes_each_gave_alone";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    const BYTES: usize = 1 << 20;
    const FILLS: usize = 1200;
    const LARGEST: usize = 1500;
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let [first, second] = [(); 2].map(|()| a_heap_of_the_title(BYTES));
    let shown = pages_the_runtime_shows(BYTES);
    let other = memory(BYTES);
    assert_eq!(title_pages::view_holding(shown + 5, BYTES - 5), Some((shown, shown + BYTES)));
    assert_eq!(title_pages::view_holding(shown + 5, BYTES - 4), None);
    assert_eq!(regions::committed_heap_holding(second + 9, 1), Some((second, second + BYTES)));
    assert!([shown, other].into_iter().all(|at| regions::committed_heap_holding(at, 1).is_none()));
    let hole = second + 40 * PAGE;
    let taken = first + 64 * PAGE;
    assert!(regions::take(taken, 2 * PAGE), "a buffer the card owns in the first heap");
    let mut random = Random(0x5EED_CAFE);
    let mut fills = Vec::new();
    for n in 0..FILLS {
        let len = if n % 50 == 0 { 0 } else { 1 + random.below(LARGEST) };
        let from = match random.below(10) {
            0..=2 => first,
            3..=4 => second,
            5..=8 => shown,
            _ => other,
        };
        fills.push((from + random.below(BYTES - len), len));
    }
    fills.extend([(hole - 100, 300), (hole + PAGE - 8, 64), (hole + 16, 256), (taken - 32, 64), (taken + 100, 600)]);
    fills.extend([(first + BYTES - 7, 7), (second + BYTES - 1, 1), (first, 1), (shown, LARGEST), (shown + BYTES - 9, 9)]);
    let fresh = || {
        let mut was: PAGE_PROTECTION_FLAGS = 0;
        assert_ne!(unsafe { VirtualProtect(hole as *const _, PAGE, PAGE_READWRITE, &mut was) }, 0);
        [first, second, shown, other].into_iter().enumerate().for_each(|(n, at)| put(at, BYTES, 7 * n as u64 + 3));
        assert_ne!(unsafe { VirtualProtect(hole as *const _, PAGE, PAGE_NOACCESS, &mut was) }, 0);
    };
    let filled = |together: bool| {
        fresh();
        let mut to = vec![0xA5u8; fills.iter().map(|&(_, len)| len + 1).sum()];
        let lists = [(); 5].map(|()| host.new_list().expect("a list"));
        let mut at = 0;
        for (n, &(from, len)) in fills.iter().enumerate() {
            let list = &lists[n * lists.len() / fills.len()];
            list.defer_fill(unsafe { to.as_mut_ptr().add(at) }, from as *const u8, len, StepFrom::FillRoot);
            at += len + 1;
            if n % 37 == 36 {
                let [near, far] = [0, 9].map(|more| fills[(n + more) % fills.len()].0 & !7);
                list.defer(move || {
                    for word in [near, far].into_iter().filter(|&word| word & !(PAGE - 1) != hole) {
                        unsafe { (word as *mut u64).write_unaligned(n as u64 ^ 0xDEAD_BEEF_0BAD_F00D) };
                    }
                });
            }
        }
        let [times, held, _, alone, _] = DONE.each_ref().map(|count| count.load(Relaxed));
        sent(&lists, together);
        let done = [(TIMES, times), (HELD, held), (ALONE, alone)].map(|(count, was)| DONE[count].load(Relaxed) - was);
        (to, done)
    };
    let (alone, told) = filled(false);
    assert_eq!(told, [0; 3], "one after the other, nothing is held");
    let (together, [times, held, left]) = filled(true);
    assert_eq!((times, held), (fills.len() as u64 / 37 + 1, fills.len() as u64));
    println!("{held} fills in {times} times, {left} of them one by one");
    let unknown = fills.iter().filter(|&&(from, len)| len > 0 && (other..other + BYTES).contains(&from)).count() as u64;
    assert!((unknown + 4..unknown + 30).contains(&left), "{left} of {held} one by one, {unknown} of memory nothing tells of");
    let mut at = 0;
    for (n, &(from, len)) in fills.iter().enumerate() {
        assert_eq!(alone[at..at + len], together[at..at + len], "fill {n}: {len} bytes at {from:#x}");
        assert_eq!([alone[at + len], together[at + len]], [0xA5; 2], "fill {n}: nothing past its end");
        at += len + 1;
    }
    assert!(alone.iter().filter(|&&byte| byte == 0xA5).count() < alone.len() / 50);
}

#[test]
fn fills_are_done_before_a_step_that_may_write_and_after_those_that_do_not() {
    const NAME: &str = "fills_are_done_before_a_step_that_may_write_and_after_those_that_do_not";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let from = a_heap_of_the_title(PAGE);
    let to = Box::leak(Box::new([0u64; 5]));
    let at = to.as_mut_ptr() as usize;
    let lists = [(); 3].map(|()| host.new_list().expect("a list"));
    unsafe { (from as *mut u64).write(1) };
    let fill = |list: usize, n: usize| lists[list].defer_fill((at + 8 * n) as *mut u8, from as *const u8, 8, StepFrom::FillRoot);
    fill(0, 0);
    lists[1].defer(move || unsafe { (from as *mut u64).write(2) });
    fill(1, 1);
    fill(1, 2);
    lists[2].defer_host(move || unsafe {
        let seen = (at as *const u64).add(2).read();
        (from as *mut u64).write(seen + 1);
    });
    fill(2, 3);
    fill(2, 4);
    let before = DONE[TIMES].load(Relaxed);
    sent(&lists, true);
    assert_eq!((*to, DONE[TIMES].load(Relaxed) - before), ([1, 2, 2, 3, 3], 3), "those of a list wait for the next one's");
}

#[test]
fn fills_left_undone_are_not_those_of_the_submission_after() {
    let (from, mut to) = ([7u8; 64], [0u8; 64]);
    let mut left = Fills::of_a_submission();
    assert!(left.hold(&Step::Fill(to.as_mut_ptr() as usize, from.as_ptr() as usize, from.len(), StepFrom::FillRoot)));
    drop(left);
    let mut after = Fills::of_a_submission();
    assert!(after.0.is_empty() && after.0.capacity() > 0, "the room is kept, not what was held");
    after.run();
    assert_eq!(to, [0; 64]);
}

#[test]
fn what_reads_the_fills_before_the_flush_finds_them_done_and_the_flush_does_none_again() {
    const NAME: &str = "what_reads_the_fills_before_the_flush_finds_them_done_and_the_flush_does_none_again";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let from = a_heap_of_the_title(PAGE);
    put(from, PAGE, 11);
    let mut to = vec![0u8; PAGE];
    let list = host.new_list().expect("a list");
    for at in (0..PAGE).step_by(256) {
        list.defer_fill(unsafe { to.as_mut_ptr().add(at) }, (from + at) as *const u8, 256, StepFrom::FillRoot);
    }
    let title = unsafe { std::slice::from_raw_parts(from as *const u8, PAGE) };
    let count = || [TIMES, HELD].map(|count| DONE[count].load(Relaxed));
    let before = count();
    let mut batch = Batch { fills: Some(Fills::of_a_submission()), ..Batch::default() };
    list.run_deferred(&mut batch);
    assert!(to.iter().all(|&byte| byte == 0) && count() == before, "held until then");
    batch.fills_done();
    assert_eq!(to, title);
    unsafe { (from as *mut u64).write(0) };
    batch.fills_done();
    batch.flush();
    assert_eq!((to[..8] == title[..8], count()), (false, [before[0] + 1, before[1] + PAGE as u64 / 256]));
}

#[test]
#[ignore = "times the processor for a few seconds, run alone with --ignored --nocapture"]
fn what_a_fill_costs_alone_and_together() {
    const NAME: &str = "what_a_fill_costs_alone_and_together";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    const BYTES: usize = 24 << 20;
    const LISTS: usize = 200;
    const SENT_AT_ONCE: usize = 25;
    const FILLS: usize = 17;
    const PASSES: usize = 60;
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let mut random = Random(0x1234_5678_9ABC_DEF1);
    for (heaps, shown) in [(0, false), (24, false), (0, true)] {
        (0..heaps).for_each(|_| {
            a_heap_of_the_title(PAGE);
        });
        let heap = if shown { pages_the_runtime_shows(BYTES) } else { a_heap_of_the_title(BYTES) };
        put(heap, BYTES, 5);
        let mut sources = Vec::new();
        let lists: Vec<HostList> = (0..LISTS)
            .map(|_| {
                let list = host.new_list().expect("a list");
                for _ in 0..FILLS {
                    let len = 64 + 16 * random.below(32);
                    let from = heap + 16 * random.below((BYTES - len) / 16);
                    let (_, _, _, to) = list.scratch_view(len as u64).expect("room to fill");
                    list.defer_fill(to, from as *const u8, len, StepFrom::FillTable);
                    sources.push((from, len));
                }
                list
            })
            .collect();
        let mut took = [const { Vec::new() }; 4];
        for pass in 0..4 * PASSES {
            let (together, cold) = (pass % 2 == 1, pass % 4 < 2);
            for &(from, len) in &sources {
                for line in (from & !(LINE - 1)..from + len).step_by(LINE) {
                    if cold {
                        unsafe { std::arch::x86_64::_mm_clflush(line as *const u8) };
                    } else {
                        std::hint::black_box(unsafe { (line as *const u8).read_volatile() });
                    }
                }
            }
            unsafe { std::arch::x86_64::_mm_mfence() };
            let started = Instant::now();
            lists.chunks(SENT_AT_ONCE).for_each(|lists| sent(lists, together));
            took[2 * usize::from(cold) + usize::from(together)].push(started.elapsed().as_nanos() as u64);
        }
        let [near_alone, near_together, far_alone, far_together] = took.map(|mut took| {
            took.sort_unstable();
            took[took.len() / 2] as f64 / (LISTS * FILLS) as f64
        });
        println!(
            "{}, {} bytes a fill: from memory {far_alone:.0} ns alone, {far_together:.0} together; already \
             near the processor {near_alone:.0} and {near_together:.0}; an image of {} fills: {:.3} ms less",
            if shown { "pages the runtime shows".to_owned() } else { format!("a heap of the title, {heaps} more before it") },
            sources.iter().map(|source| source.1).sum::<usize>() / sources.len(),
            LISTS * FILLS,
            (far_alone - far_together) * (LISTS * FILLS) as f64 / 1e6,
        );
    }
}

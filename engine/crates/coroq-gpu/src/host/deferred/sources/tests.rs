// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::super::Batch;
use super::super::fills::Fills;
use super::*;
use crate::diag::refresh_asks::{Ask, Who};
use crate::memory::shadow;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const PART: usize = 64 << 10;
const EACH_TIMED: [bool; 2] = [false, true];

fn memory(bytes: usize) -> usize {
    let at = unsafe { VirtualAlloc(std::ptr::null(), bytes, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    assert_ne!(at, 0);
    at
}

#[test]
fn each_step_is_told_under_what_asked_for_it() {
    const NAME: &str = "each_step_is_told_under_what_asked_for_it";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let [from, to] = [memory(PART), memory(PART)];
    for (together, timed_each) in [(false, false), (true, false), (false, true)] {
        let list = host.new_list().expect("a list");
        let fill = |len: usize, asked: StepFrom| list.defer_fill(to as *mut u8, from as *const u8, len, asked);
        let copy = |len: usize, asked: StepFrom| list.defer_copy(to as *mut u8, from as *const u8, len, asked);
        [100, 0, 100, 100].into_iter().for_each(|len| fill(len, StepFrom::FillTable));
        copy(4_000, StepFrom::CopyRegion);
        [210, 210].into_iter().for_each(|len| fill(len, StepFrom::FillRoot));
        copy(8_000, StepFrom::CopyResource);
        fill(1_000, StepFrom::FillUpload);
        fill(2_000, StepFrom::FillFootprint);
        let mut batch = Batch { fills: together.then(Fills::of_a_submission), ..Batch::default() };
        batch.told.timed_each = timed_each;
        list.run_deferred(&mut batch);
        batch.flush();
        assert_eq!(batch.told.counts, [[3, 300], [2, 420], [4, 15_000], [0, 0], [0, 0]], "together: {together}, timed each: {timed_each}");
    }
}

#[test]
fn buffers_brought_up_to_date_are_told_apart_from_those_copied_by_size() {
    const NAME: &str = "buffers_brought_up_to_date_are_told_apart_from_those_copied_by_size";
    const BUFFERS: usize = 9;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let title = memory(2 * BUFFERS * PART);
    let buffers: [_; BUFFERS] = std::array::from_fn(|n| {
        let at = title + 2 * n * PART;
        shadow::register(n + 1, at as u64, PART as u64);
        (at, shadow::find(at as u64, PART as u64).expect("a copy"))
    });
    assert!(buffers.iter().all(|(_, copy)| !copy.owned()), "each is a copy of the title's memory");
    let ask = |len: usize| Ask::sized(Who::Fill, len as u64);
    for refreshed in [0, 1, 2, BUFFERS - 1] {
        let list = host.new_list().expect("a list");
        for (at, copy) in &buffers[..refreshed] {
            list.defer_refresh(copy, *at, 300, ask(300));
        }
        let (at, copy) = &buffers[BUFFERS - 1];
        list.defer_exact(copy, *at, 96, ask(96));
        let mut batch = Batch::default();
        list.run_deferred(&mut batch);
        batch.flush_one(&buffers[0].1);
        batch.flush();
        let bytes = 300 * refreshed as u64;
        assert_eq!(batch.told.counts, [[0, 0], [0, 0], [0, 0], [refreshed as u64, bytes], [1, 96]]);
    }
}

#[test]
fn a_lot_of_small_copies_reads_the_clock_when_it_begins_and_when_it_ends() {
    const NAME: &str = "a_lot_of_small_copies_reads_the_clock_when_it_begins_and_when_it_ends";
    const COPIES: usize = 2_000;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let [from, to, title] = [memory(PART), memory(PART), memory(PART)];
    shadow::register(1, title as u64, PART as u64);
    let buffer = shadow::find(title as u64, PART as u64).expect("a copy");
    for timed_each in EACH_TIMED {
        for lots in [1, 2, 5] {
            let list = host.new_list().expect("a list");
            for lot in 0..lots {
                if lot > 0 {
                    list.defer_host(|| {});
                }
                for n in 0..COPIES {
                    list.defer_fill((to + 16 * n) as *mut u8, (from + 16 * n) as *const u8, 16, StepFrom::FillRoot);
                    if n % 100 == 50 {
                        list.defer_refresh(&buffer, title + n, 16, Ask::sized(Who::Fill, 16));
                    }
                }
            }
            list.defer_copy(to as *mut u8, from as *const u8, 4_000, StepFrom::CopyRegion);
            let mut batch = Batch::default();
            batch.told.timed_each = timed_each;
            let (given, readings, began) = (PREPARING[0].load(Relaxed), READINGS.get(), Instant::now());
            list.run_deferred(&mut batch);
            let wall = began.elapsed();
            let copies = lots * COPIES;
            let read = 1 + if timed_each { copies } else { lots };
            assert_eq!(READINGS.get() - readings, 2 * read as u64, "{copies} copies, timed each: {timed_each}");
            assert_eq!(batch.told.filled, if timed_each { 0 } else { copies as u64 });
            let took = batch.told.took + Duration::from_nanos(PREPARING[0].load(Relaxed) - given);
            assert!(took > Duration::from_micros(1) && took <= wall, "{copies} copies in {took:?} of {wall:?}");
            drop(batch);
            assert_eq!(PREPARING[0].load(Relaxed) - given, took.as_nanos() as u64, "what was not given is given at the end");
        }
    }
}

#[test]
fn a_submission_is_told_once_and_its_sources_add_up() {
    const NAME: &str = "a_submission_is_told_once_and_its_sources_add_up";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, false);
    }
    let mut told = Told::default();
    told.add(StepFrom::FillTable.source(), 250_000);
    told.add(StepFrom::FillTable.source(), 250_000);
    told.add(StepFrom::FillRoot.source(), 420_000);
    told.add(StepFrom::CopyRegion.source(), 1_500_000);
    told.buffer([3_000_000, 0]);
    told.buffer([0, 60_000]);
    assert_eq!(PREPARING[1].load(Relaxed), 0, "nothing until the submission ends");
    drop(told);
    assert_eq!(PREPARING[1].load(Relaxed), 5_480_000);
    assert_eq!(
        line(0.5),
        "copied before an image is sent, per frame: constants of tables 4 in 1.00 MB, constants of roots 2 in 0.84 MB, the \
         title's uploads and copies 2 in 3.00 MB, buffers refreshed 2 in 6.00 MB, buffers by size 2 in 0.12 MB"
    );
    assert_eq!(line(1.0).matches(" 0 in 0.00 MB").count(), SOURCES, "told once");
}

#[test]
fn each_copy_is_timed_only_where_it_is_asked() {
    assert!(["1", " on ", "true"].into_iter().all(|said| asked(Some(said))));
    assert!([None, Some(""), Some("0"), Some("off")].into_iter().all(|said| !asked(said)));
}

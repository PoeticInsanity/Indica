// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize};

use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_POINTERS,
};
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc, VirtualProtect};

use super::*;
use crate::device::object::This;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
use crate::submission::list;
use crate::submission::queue::host_queues::GRAPHICS;
use crate::textures::resource::PAGEABLE_IIDS;

const NOTHING: This = std::ptr::null();

const SOON: Duration = Duration::from_secs(10);

struct End {
    kind: FailureKind,
    code: u32,
    text: String,
    after: Duration,
}

static ENDS: Mutex<Vec<End>> = Mutex::new(Vec::new());

static SINCE: OnceLock<Instant> = OnceLock::new();

fn the_run_ends(failure: &HostFailure) -> ! {
    let after = SINCE.get().map_or(Duration::ZERO, Instant::elapsed);
    let end = End { kind: failure.kind, code: failure.code, text: failure.text.to_owned(), after };
    ENDS.lock().unwrap_or_else(|e| e.into_inner()).push(end);
    loop {
        std::thread::park();
    }
}

fn ends() -> usize {
    ENDS.lock().unwrap_or_else(|e| e.into_inner()).len()
}

pub(in crate::host) fn until(what: &str, done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn given_back(object: This) {
    let release = unsafe { std::mem::transmute::<*const (), extern "system" fn(This) -> u32>((*object).table().add(2).read()) };
    assert_eq!(release(object), 0);
}

pub(in crate::host) fn a_list_open() -> This {
    let iid = &PAGEABLE_IIDS[1];
    let (mut allocator, mut opened) = (NOTHING, NOTHING);
    assert_eq!(list::create_allocator(NOTHING, 0, iid, &mut allocator), 0);
    assert_eq!(list::create_list(NOTHING, 0, 0, allocator, NOTHING, iid, &mut opened), 0);
    given_back(allocator);
    opened
}

fn a_list_is_sent(host: &Host) {
    sent(host, a_list_open());
}

pub(in crate::host) fn sent(host: &Host, opened: This) {
    sent_together(host, &[opened]);
}

pub(in crate::host) fn sent_together(host: &Host, opened: &[This]) {
    for &opened in opened {
        let close = unsafe { std::mem::transmute::<*const (), extern "system" fn(This) -> i32>((*opened).table().add(9).read()) };
        assert_eq!(close(opened), 0);
    }
    let (lists, order) = list::detach(opened);
    host.execute_late(lists, order, GRAPHICS, [0; 2]);
    opened.iter().copied().for_each(given_back);
}

struct Kept(Arc<AtomicU32>);

impl Drop for Kept {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn shown(host: &Host) {
    if let Err(gone) = unsafe { host.device.GetDeviceRemovedReason() } {
        crate::host::fail_hr(gone.code(), format_args!("a picture shown on a card that is gone"));
    }
}

fn a_title_plays(host: &'static Host) -> Arc<AtomicU32> {
    let pictures = Arc::new(AtomicU32::new(0));
    let sent = pictures.clone();
    std::thread::spawn(move || {
        loop {
            a_list_is_sent(host);
            if sent.fetch_add(1, Ordering::Relaxed) % 3 == 0 {
                super::super::flights::settle_for_sync();
                shown(host);
            }
        }
    });
    pictures
}

fn a_game_on_the_software_card() -> &'static Host {
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends);
    let host = crate::host::host().expect("the software card");
    let pictures = a_title_plays(host);
    until("the title plays", || pictures.load(Ordering::Relaxed) > 60);
    host
}

fn told(what: &str) {
    until("the run ends", || ends() > 0);
    std::thread::sleep(Duration::from_millis(500));
    let ends = ENDS.lock().unwrap_or_else(|e| e.into_inner());
    let first = &ends[0];
    println!("{what}: ended {:.0} ms later, {} threads told of it; {}", first.after.as_secs_f64() * 1e3, ends.len(), first.text);
    assert!(first.after < SOON, "{:?}", first.after);
    for end in &*ends {
        assert_eq!((end.kind, end.code), (FailureKind::Removed, DECLARED_AS.0 as u32), "{}", end.text);
    }
}

#[test]
fn a_card_lost_in_the_middle_of_a_game_ends_it_within_seconds() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_card_lost_in_the_middle_of_a_game_ends_it_within_seconds", true);
    }
    let host = a_game_on_the_software_card();
    SINCE.set(Instant::now()).expect("once");
    assert!(crate::host::remove_device_for_test());
    told("a card lost");
    unsafe { host.device.GetDeviceRemovedReason() }.expect_err("the device was removed");
}

#[test]
fn a_loss_declared_for_a_test_ends_the_run_and_leaves_the_card_alone() {
    if !is_the_child() {
        let name = "a_loss_declared_for_a_test_ends_the_run_and_leaves_the_card_alone";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let host = a_game_on_the_software_card();
    SINCE.set(Instant::now()).expect("once");
    assert!(lose_for_test(host, false), "a card that is not the software one");
    let let_go = Arc::new(AtomicU32::new(0));
    super::super::objects::retire(Kept(let_go.clone()));
    super::super::objects::retire_sent(Kept(let_go.clone()));
    told("a loss declared");
    assert!(ENDS.lock().unwrap_or_else(|e| e.into_inner())[0].text.contains(DECLARED_BY));
    assert_eq!(let_go.load(Ordering::Relaxed), 0, "the card works: nothing it may still read is let go");
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the device was not touched");
    let done: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    unsafe { host.queues[GRAPHICS].Signal(&done, 1) }.expect("a signal");
    until("the card goes on", || unsafe { done.GetCompletedValue() } == 1);
    let sent = host.signalled.each_ref().map(|s| s.load(Ordering::Acquire));
    let reached = host.fences.each_ref().map(|f| unsafe { f.GetCompletedValue() });
    assert_eq!(sent, reached, "nothing of the title's is left on the card");
}

const COPIES: usize = 200;

fn a_long_list_is_sent(host: &Host) {
    const BYTES: u64 = 64 << 20;
    let pool = crate::memory::host_pools::Pool::Diagnostics;
    let [from, to] = std::array::from_fn(|_| host.uav_buffer(pool, BYTES).expect("a buffer"));
    let opened = a_list_open();
    list::with_state(opened, |l, _| {
        for n in 0..COPIES {
            l.note_mesh(|| format!("copy {n}"), None);
            l.list.copy_buffer(&to, 0, &from, 0, BYTES);
        }
    });
    sent(host, opened);
    std::mem::forget([from, to]);
}

#[test]
fn a_loss_the_stall_watch_finds_names_the_work_the_card_was_at() {
    if !is_the_child() {
        let name = "a_loss_the_stall_watch_finds_names_the_work_the_card_was_at";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    const SAID: &str = "no frame begun, as the stall watch says it";
    unsafe { std::env::set_var("COROQ_D3D12_DRED", "1") };
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends);
    let host = crate::host::host().expect("the software card");
    a_long_list_is_sent(host);
    std::thread::sleep(Duration::from_millis(100));
    let (taken, held) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _line = super::super::flights::line();
        taken.send(()).expect("told");
        std::thread::sleep(Duration::from_millis(60));
    });
    held.recv().expect("another thread has the flights");
    std::thread::spawn(|| {
        assert!(claim_report(), "the stall watch is the first to report");
        assert!(crate::host::remove_device_for_test());
        crate::host::fail(format_args!("{SAID}"));
    });
    until("the run ends", || ends() > 0);
    let ends = ENDS.lock().unwrap_or_else(|e| e.into_inner());
    let text = &ends[0].text;
    println!("{text}");
    assert!(text.contains(&format!("{SAID}; 1 submissions in flight of 1 lists")), "{text}");
    for n in COPIES - 6..COPIES {
        assert!(text.contains(&format!("list 0 of 1, of its {COPIES}: copy {n}")), "copy {n}: {text}");
    }
}

#[test]
fn what_the_card_was_at_when_it_was_lost_is_never_said_done() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_the_card_was_at_when_it_was_lost_is_never_said_done", true);
    }
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends);
    let host = crate::host::host().expect("the software card");
    let before = crate::host::started();
    a_list_is_sent(host);
    until("a short list is done", || crate::host::done_on_card() > before);
    let short = crate::host::done_on_card();
    a_long_list_is_sent(host);
    until("the long list is sent", || crate::host::started() > short);
    std::thread::sleep(Duration::from_millis(100));
    let fence = host.signalled[GRAPHICS].load(Ordering::Acquire);
    assert_eq!(crate::host::done_on_card(), short, "the card is at the long one");
    assert_eq!(host.reach(&host.fences[GRAPHICS], fence), Reach::Running);
    SINCE.set(Instant::now()).expect("once");
    assert!(crate::host::remove_device_for_test());
    told("a card lost in the middle of a submission");
    assert_eq!(host.reach(&host.fences[GRAPHICS], fence), Reach::Lost);
    assert_eq!(crate::host::done_on_card(), short, "what the card read may not be written again");
}

const WRITERS: usize = 8;

const PART: usize = 64 << 10;

fn written_by_the_title(at: usize) -> Arc<[AtomicU64; WRITERS]> {
    let written = Arc::new([const { AtomicU64::new(0) }; WRITERS]);
    for n in 0..WRITERS {
        let count = written.clone();
        std::thread::spawn(move || {
            let part = (at + n * PART) as *mut u64;
            for turn in 1u64.. {
                (0..PART / 8).for_each(|word| unsafe { part.add(word).write_volatile(turn) });
                count[n].store(turn, Ordering::Release);
            }
        });
    }
    until("every thread writes", || written.iter().all(|turn| turn.load(Ordering::Acquire) > 3));
    written
}

static AWAY: AtomicUsize = AtomicUsize::new(0);

fn memory_a_test_takes_away() -> usize {
    let at = unsafe { VirtualAlloc(std::ptr::null(), WRITERS * PART, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as usize;
    assert_ne!(at, 0);
    AWAY.store(at, Ordering::Release);
    card_memory_mapped(at, WRITERS * PART);
    at
}

fn open_to_the_title(open: bool) {
    let (at, mut before) = (AWAY.load(Ordering::Acquire), 0);
    let how = if open { PAGE_READWRITE } else { PAGE_NOACCESS };
    assert_ne!(unsafe { VirtualProtect(at as *const _, WRITERS * PART, how, &mut before) }, 0);
}

#[test]
fn a_title_goes_on_writing_in_the_memory_of_a_lost_card_until_its_end() {
    if !is_the_child() {
        let name = "a_title_goes_on_writing_in_the_memory_of_a_lost_card_until_its_end";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let host = a_game_on_the_software_card();
    let pool = crate::memory::host_pools::Pool::FedHeap;
    let (buffer, _heap, data) = host.uav_buffer_in_mapped_heap(pool, (WRITERS * PART) as u64, 0).expect("a mapped heap");
    let written = written_by_the_title(data as usize);
    SINCE.set(Instant::now()).expect("once");
    assert!(crate::host::remove_device_for_test());
    told("a card lost as eight threads write in its memory");
    let before = written.each_ref().map(|turn| turn.load(Ordering::Acquire));
    until("they still write", || written.iter().zip(before).all(|(turn, before)| turn.load(Ordering::Acquire) > before + 3));
    unsafe { host.device.GetDeviceRemovedReason() }.expect_err("the device was removed");
    drop(buffer);
}

#[test]
fn a_write_that_fails_because_the_card_is_gone_is_told_as_its_loss() {
    if !is_the_child() {
        let name = "a_write_that_fails_because_the_card_is_gone_is_told_as_its_loss";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends);
    crate::host::host().expect("the software card");
    let at = memory_a_test_takes_away();
    written_by_the_title(at);
    SINCE.set(Instant::now()).expect("once");
    open_to_the_title(false);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(ends(), 0, "nothing is told before the card is known to be lost");
    assert!(crate::host::remove_device_for_test());
    told("the card's memory taken away before its loss is known");
    let ends = ENDS.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(ends.len(), 1);
    assert!(ends[0].text.contains("found as the processor reached the card's memory"), "{}", ends[0].text);
}

static OPENED: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn opens(_: *mut EXCEPTION_POINTERS) -> i32 {
    open_to_the_title(true);
    OPENED.fetch_add(1, Ordering::AcqRel);
    EXCEPTION_CONTINUE_EXECUTION
}

fn the_run_ends_with_a_fault(failure: &HostFailure) -> ! {
    unsafe { (AWAY.load(Ordering::Acquire) as *mut u64).write_volatile(9) };
    the_run_ends(failure)
}

#[test]
fn the_thread_that_tells_of_the_loss_is_not_stopped_by_a_fault_of_its_own() {
    if !is_the_child() {
        let name = "the_thread_that_tells_of_the_loss_is_not_stopped_by_a_fault_of_its_own";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends_with_a_fault);
    crate::host::host().expect("the software card");
    memory_a_test_takes_away();
    unsafe { AddVectoredExceptionHandler(0, Some(opens)) };
    open_to_the_title(false);
    SINCE.set(Instant::now()).expect("once");
    assert!(crate::host::remove_device_for_test());
    std::thread::spawn(|| stop("a test"));
    told("a fault of the thread that tells of the loss");
    assert_eq!(OPENED.load(Ordering::Acquire), 1);
}

#[test]
fn a_write_that_fails_on_a_card_that_works_is_left_to_the_others() {
    if !is_the_child() {
        let name = "a_write_that_fails_on_a_card_that_works_is_left_to_the_others";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends);
    crate::host::host().expect("the software card");
    let at = memory_a_test_takes_away();
    unsafe { AddVectoredExceptionHandler(0, Some(opens)) };
    open_to_the_title(false);
    let began = Instant::now();
    unsafe { (at as *mut u64).write_volatile(7) };
    let took = began.elapsed();
    println!("left to the others after {:.0} ms", took.as_secs_f64() * 1e3);
    assert!((reached::TOLD_LATE..reached::TOLD_LATE * 4).contains(&took), "{took:?}");
    assert_eq!((OPENED.load(Ordering::Acquire), unsafe { (at as *const u64).read_volatile() }), (1, 7));
    assert_eq!(ends(), 0, "the card works");
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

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

fn until(what: &str, done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn a_list_is_sent(host: &Host) {
    let iid = &PAGEABLE_IIDS[1];
    let (mut allocator, mut opened) = (NOTHING, NOTHING);
    assert_eq!(list::create_allocator(NOTHING, 0, iid, &mut allocator), 0);
    assert_eq!(list::create_list(NOTHING, 0, 0, allocator, NOTHING, iid, &mut opened), 0);
    let close = unsafe { std::mem::transmute::<*const (), extern "system" fn(This) -> i32>((*opened).table().add(9).read()) };
    assert_eq!(close(opened), 0);
    let (lists, order) = list::detach(&[opened]);
    host.execute_late(lists, order, GRAPHICS, [0; 2]);
}

struct Kept(Arc<AtomicU32>);

impl Drop for Kept {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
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

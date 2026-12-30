// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::mpsc::channel;

use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const AT_MOST: Duration = Duration::from_millis(40);

struct Bench {
    device: ID3D12Device,
    graphics: ID3D12CommandQueue,
    queue: PresentQueue,
}

impl Bench {
    fn new() -> Bench {
        crate::host::install_warp();
        let device = crate::host::host().expect("the host").device.clone();
        let direct = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
        let graphics: ID3D12CommandQueue = unsafe { device.CreateCommandQueue(&direct) }.expect("a queue");
        let queue = PresentQueue::new(&device, &graphics).expect("a present queue");
        Bench { device, graphics, queue }
    }

    fn fence(&self) -> ID3D12Fence {
        unsafe { self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence")
    }
}

fn reaches(fence: &ID3D12Fence, value: u64) -> Option<Instant> {
    let started = Instant::now();
    while unsafe { fence.GetCompletedValue() } < value {
        if started.elapsed() > Duration::from_secs(20) {
            return None;
        }
        std::thread::sleep(Duration::from_micros(50));
    }
    Some(Instant::now())
}

#[test]
fn a_picture_is_shown_at_its_time() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_picture_is_shown_at_its_time", true);
    }
    let bench = Bench::new();
    let gate = Gate::start(&bench.queue, AT_MOST).expect("a gate");
    let [drawn, shown] = [(); 2].map(|()| bench.fence());
    let after = Duration::from_millis(30);
    for picture in 1..=5u64 {
        let (tell, told) = channel();
        let when = move |at| {
            tell.send(at).expect("a listener");
            Some(at + after)
        };
        gate.hold(&bench.queue, (&drawn, picture), when).expect("held");
        bench.queue.signal(&shown, picture).expect("shown behind the gate");
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(unsafe { shown.GetCompletedValue() }, picture - 1, "not drawn yet");
        unsafe { bench.graphics.Signal(&drawn, picture) }.expect("drawn");
        let at = told.recv_timeout(Duration::from_secs(20)).expect("the time it was drawn");
        let held = reaches(&shown, picture).expect("shown") - at;
        assert!(held >= after, "{held:?}");
    }
    let started = Instant::now();
    while gate.line().told.opened < 5 && started.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_micros(50));
    }
    let told = gate.take_told();
    assert_eq!((told.late, told.opened), (0, 5));
    assert!(told.longest <= told.went_on && told.stayed <= 5);
}

#[test]
fn another_thread_that_keeps_the_gate_s_is_told_apart_from_a_call() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "another_thread_that_keeps_the_gate_s_is_told_apart_from_a_call", true);
    }
    let bench = Bench::new();
    let gate = Gate::start(&bench.queue, AT_MOST).expect("a gate");
    let until = |what: &str, seen: fn(&Told) -> bool| {
        let started = Instant::now();
        while !seen(&gate.line().told) {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
        gate.take_told()
    };
    let kept = Duration::from_millis(60);
    let line = gate.line();
    unsafe { SetEvent(gate.told) }.expect("the thread wakes");
    std::thread::sleep(kept);
    drop(line);
    let told = until("the thread has the line", |told| told.kept >= Duration::from_millis(30));
    assert_eq!(told.call, Duration::ZERO, "no call was made: {told:?}");
    let drawn = bench.fence();
    gate.hold(&bench.queue, (&drawn, 1), Some).expect("held");
    unsafe { bench.graphics.Signal(&drawn, 1) }.expect("drawn");
    until("a call is timed", |told| told.call > Duration::ZERO);
}

#[test]
fn a_picture_drawn_while_another_is_held_is_told_when_it_was_drawn() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_picture_drawn_while_another_is_held_is_told_when_it_was_drawn", true);
    }
    let bench = Bench::new();
    let starts: [fn(&PresentQueue, Duration) -> windows::core::Result<Arc<Gate>>; 2] = [Gate::that_sees_each, Gate::start];
    let late = starts.map(|start| {
        let gate = start(&bench.queue, Duration::from_millis(400)).expect("a gate");
        let drawn = bench.fence();
        let (tell, told) = channel();
        let held = Duration::from_millis(200);
        gate.hold(&bench.queue, (&drawn, 1), move |at| Some(at + held)).expect("held");
        gate.watch((&drawn, 2), move |at| tell.send(at).expect("a listener")).expect("watched");
        unsafe { bench.graphics.Signal(&drawn, 1) }.expect("drawn");
        std::thread::sleep(Duration::from_millis(20));
        unsafe { bench.graphics.Signal(&drawn, 2) }.expect("drawn while the first is held");
        let seen = reaches(&drawn, 2).expect("drawn");
        told.recv_timeout(Duration::from_secs(20)).expect("the time it was drawn").saturating_duration_since(seen)
    });
    assert!(late[0] < Duration::from_millis(60), "{late:?}");
    assert!(late[1] > Duration::from_millis(100), "the thread saw it once the first had gone: {late:?}");
}

#[test]
fn the_card_goes_on_while_a_picture_is_held() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_card_goes_on_while_a_picture_is_held", true);
    }
    let bench = Bench::new();
    let gate = Gate::start(&bench.queue, AT_MOST).expect("a gate");
    let [drawn, shown, next] = [(); 3].map(|()| bench.fence());
    let (went_on, may_show) = channel();
    let when = move |at| may_show.recv_timeout(Duration::from_secs(60)).ok().map(|()| at);
    bench.queue.wait_for(&drawn, 1).expect("behind the picture");
    gate.hold(&bench.queue, (&drawn, 1), when).expect("held");
    bench.queue.signal(&shown, 1).expect("shown behind the gate");
    unsafe {
        bench.graphics.Signal(&drawn, 1).expect("drawn");
        bench.graphics.Signal(&next, 1).expect("the picture after it");
    }
    reaches(&next, 1).expect("the picture after it is drawn");
    assert_eq!(unsafe { shown.GetCompletedValue() }, 0, "held");
    went_on.send(()).expect("the thread waits");
    reaches(&shown, 1).expect("shown");
}

#[test]
fn pictures_are_seen_in_order_and_only_those_held_have_a_gate() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "pictures_are_seen_in_order_and_only_those_held_have_a_gate", true);
    }
    let bench = Bench::new();
    let gate = Gate::start(&bench.queue, AT_MOST).expect("a gate");
    let [drawn, shown] = [(); 2].map(|()| bench.fence());
    let (tell, told) = channel();
    for picture in 1..=40u64 {
        let tell = tell.clone();
        if picture % 2 == 0 {
            let when = move |at| {
                tell.send(picture).expect("a listener");
                Some(at)
            };
            gate.hold(&bench.queue, (&drawn, picture), when).expect("held");
        } else {
            gate.watch((&drawn, picture), move |_| tell.send(picture).expect("a listener")).expect("watched");
        }
        bench.queue.signal(&shown, picture).expect("shown");
        unsafe { bench.graphics.Signal(&drawn, picture) }.expect("drawn");
        assert_eq!(told.recv_timeout(Duration::from_secs(20)), Ok(picture));
        reaches(&shown, picture).expect("shown");
    }
    assert_eq!(gate.line().gates, 20);
}

#[test]
fn a_picture_nobody_opens_is_let_go_by_a_later_one() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_picture_nobody_opens_is_let_go_by_a_later_one", true);
    }
    let bench = Bench::new();
    let gate = Gate::start(&bench.queue, AT_MOST).expect("a gate");
    let [drawn, shown] = [(); 2].map(|()| bench.fence());
    let (tell, told) = channel();
    let (free, stays) = channel::<()>();
    let when = move |_| {
        tell.send(()).expect("a listener");
        let _ = stays.recv_timeout(Duration::from_secs(60));
        None
    };
    unsafe { bench.graphics.Signal(&drawn, 9) }.expect("drawn");
    reaches(&drawn, 9).expect("drawn");
    gate.hold(&bench.queue, (&drawn, 1), when).expect("held");
    bench.queue.signal(&shown, 1).expect("shown behind the gate");
    told.recv_timeout(Duration::from_secs(20)).expect("the thread is busy with it");
    gate.watch((&drawn, 2), |_| ()).expect("the next picture");
    let seen = Instant::now();
    gate.watch((&drawn, 3), |_| ()).expect("another one at once");
    std::thread::sleep(Duration::from_millis(5));
    assert!(unsafe { shown.GetCompletedValue() } == 0 || seen.elapsed() >= AT_MOST);
    std::thread::sleep(AT_MOST);
    assert_eq!(unsafe { shown.GetCompletedValue() }, 0, "nothing opens it by itself");
    gate.watch((&drawn, 4), |_| ()).expect("one that comes too late for it");
    reaches(&shown, 1).expect("let go");
    assert_eq!([gate.take_told(), gate.take_told()].map(|told| told.late), [1, 0]);
    free.send(()).expect("the thread again");
    let (tell, told) = channel();
    gate.hold(&bench.queue, (&drawn, 5), move |at| {
        tell.send(()).expect("a listener");
        Some(at)
    })
    .expect("held");
    bench.queue.signal(&shown, 2).expect("shown behind the gate");
    told.recv_timeout(Duration::from_secs(20)).expect("the thread goes on with the pictures left");
    reaches(&shown, 2).expect("shown");
}

#[test]
fn a_thread_that_ends_leaves_the_gate_open() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_thread_that_ends_leaves_the_gate_open", true);
    }
    let bench = Bench::new();
    let gate = Gate::start(&bench.queue, AT_MOST).expect("a gate");
    let [drawn, shown] = [(); 2].map(|()| bench.fence());
    gate.hold(&bench.queue, (&drawn, 1), |at| Some(at)).expect("held");
    bench.queue.signal(&shown, 1).expect("shown behind the gate");
    assert_eq!(unsafe { shown.GetCompletedValue() }, 0);
    drop(OpenForGood(&gate));
    reaches(&shown, 1).expect("open");
    gate.hold(&bench.queue, (&drawn, 2), |at| Some(at)).expect("nothing to hold it with");
    let line = gate.line();
    assert_eq!((line.gates, line.pictures.len()), (1, 0));
    drop(line);
    unsafe { drawn.Signal(9) }.expect("the thread goes back to sleep");
}

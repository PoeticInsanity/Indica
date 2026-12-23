// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

pub(super) struct Bench {
    device: ID3D12Device,
    graphics: ID3D12CommandQueue,
    after: ID3D12Fence,
    pub(super) queue: PresentQueue,
    lists: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)>,
}

pub(super) fn until(what: &str, done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_micros(100));
    }
}

impl Bench {
    pub(super) fn new(most: Duration) -> Bench {
        let device = crate::host::host().expect("the host").device.clone();
        unsafe {
            let direct = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
            let graphics: ID3D12CommandQueue = device.CreateCommandQueue(&direct).expect("a queue");
            let after = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            let queue = PresentQueue::new(&device, &graphics).expect("a present queue");
            assert!(queue.first.set(First::start(&queue, most)).is_ok());
            Bench { device, graphics, after, queue, lists: Vec::new() }
        }
    }

    pub(super) fn gate(&self) -> ID3D12Fence {
        unsafe { self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence")
    }

    pub(super) fn picture(&mut self) -> u64 {
        let (allocator, list) = unsafe {
            let allocator: ID3D12CommandAllocator =
                self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
            list.Close().expect("a closed list");
            (allocator, list)
        };
        let sent = self.queue.run_generated(&[], &list, None).expect("a picture sent");
        self.lists.push((allocator, list));
        self.queue.goes_first();
        sent
    }

    pub(super) fn first(&self) -> &First {
        self.queue.first.get().expect("asked for").as_ref().expect("made")
    }

    fn put(&self, marks: u64) {
        until("the graphics queue is told", || self.first().put.load(Relaxed) == marks);
    }

    pub(super) fn goes_on(&self) -> u64 {
        unsafe { self.after.GetCompletedValue() }
    }

    pub(super) fn next_work(&self, value: u64) {
        unsafe { self.graphics.Signal(&self.after, value) }.expect("a signal");
    }
}

#[test]
fn the_graphics_queue_waits_for_a_picture_and_goes_on_without_one_that_does_not_come() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "the_graphics_queue_waits_for_a_picture_and_goes_on_without_one_that_does_not_come",
            true,
        );
    }
    unsafe { std::env::set_var(SWITCH, "1") };
    crate::host::install_warp();
    let taken = || [&MARKS, &LEFT_OUT, &STOOD, &LET_GO].map(|n| n.load(Relaxed));

    let mut patient = Bench::new(Duration::from_secs(15));
    let screen = patient.gate();
    unsafe { patient.queue.queue.Wait(&screen, 1) }.expect("a wait nobody is told of");
    let sent = patient.picture();
    patient.put(1);
    patient.next_work(1);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!((patient.goes_on(), patient.queue.completed()), (0, sent - 1), "the next work stands behind the picture");
    unsafe { screen.Signal(1) }.expect("the screen takes it");
    until("the next work goes on once the picture is shown", || patient.goes_on() == 1);
    assert!(patient.queue.completed() >= sent);
    until("the wait is counted", || taken() == [1, 0, 1, 0]);

    let drawn = patient.gate();
    patient.queue.wait_for(&drawn, 1).expect("a wait");
    patient.picture();
    assert_eq!(taken(), [1, 1, 1, 0], "a picture that is not drawn yet holds nothing back");
    patient.next_work(2);
    until("the next work goes on", || patient.goes_on() == 2);
    unsafe { drawn.Signal(1) }.expect("it is drawn");
    patient.picture();
    assert_eq!(taken()[..2], [2, 1], "the next one goes first again");

    LONGEST_NS.store(0, Relaxed);
    let mut hurried = Bench::new(MOST);
    let screen = hurried.gate();
    unsafe { hurried.queue.queue.Wait(&screen, 1) }.expect("a wait nobody is told of");
    let sent = hurried.picture();
    hurried.put(1);
    hurried.next_work(1);
    until("the next work goes on without the picture", || hurried.goes_on() == 1);
    until("it was let go", || taken()[3] == 1);
    assert_eq!(hurried.queue.completed(), sent - 1);
    until("it had stood for its time", || LONGEST_NS.load(Relaxed) >= MOST.as_nanos() as u64);
    unsafe { screen.Signal(1) }.expect("the screen takes it");
    for value in 2..=400 {
        hurried.picture();
        hurried.next_work(value);
    }
    until("four hundred pictures and all the work between them", || hurried.goes_on() == 400);
    until("each picture is shown", || hurried.queue.completed() == sent + 399 && hurried.first().passed() == 400);
    line();
}

#[test]
fn it_is_off_unless_asked_for() {
    let asked = [None, Some("0"), Some(""), Some("1"), Some(" on "), Some("2")].map(asked_by);
    assert_eq!(asked, [Asked::Off, Asked::Off, Asked::Off, Asked::Behind, Asked::Behind, Asked::Ahead]);
}

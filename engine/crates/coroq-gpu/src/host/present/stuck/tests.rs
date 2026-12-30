// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use super::*;
use crate::diag::frame_file;
use crate::host::present::one_at_a_time::before;
use crate::host::{Host, Screen};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const STUCK: fn(u64, At) -> Option<Stuck> = |number, at| Some(Stuck { number, at, returned: true });

#[test]
fn the_switch_sets_the_time_or_leaves_it_out() {
    let values = [None, Some(""), Some(" 0 "), Some("250"), Some("soon")].map(after_by);
    assert_eq!(values, [Some(1_000), Some(1_000), None, Some(250), Some(1_000)]);
}

#[test]
fn an_image_stands_at_the_first_step_that_is_not_over() {
    assert_eq!(At::of(true, false, true, false), Some(At::Waits));
    assert_eq!(At::of(true, true, true, false), Some(At::Held));
    assert_eq!(At::of(false, false, true, false), Some(At::List));
    assert_eq!(At::of(false, true, false, false), Some(At::Call));
    assert_eq!(At::of(false, true, true, false), Some(At::Behind));
    assert_eq!(At::of(false, true, true, true), None);
}

#[test]
fn an_image_is_told_once_after_a_second_and_again_when_it_goes_on() {
    let mut watch = Watch::new();
    let mut pass = |ms: u64, stuck: Option<Stuck>| watch.pass(ms, stuck, AFTER_MS);
    assert_eq!(pass(0, None), None);
    assert_eq!([pass(100, STUCK(1, At::List)), pass(1_000, STUCK(1, At::List))], [None, None]);
    assert_eq!(pass(1_050, STUCK(2, At::List)), None, "another image: it goes on");
    assert_eq!(pass(1_950, STUCK(2, At::Behind)), None, "it is one step further, and its time goes on");
    assert_eq!(pass(2_100, STUCK(2, At::Behind)), STUCK(2, At::Behind).map(|stuck| Turn::Stuck(1_050, stuck)));
    assert_eq!(pass(2_200, STUCK(2, At::Call)), None, "the same image is still stuck");
    assert_eq!(pass(9_000, STUCK(2, At::Behind)), None, "it is told once");
    assert_eq!(pass(9_100, None), Some(Turn::GoesOn(8_050)));
    assert_eq!(pass(9_200, None), None);
}

#[test]
fn the_time_a_pc_sleeps_does_not_count_and_the_lines_come_to_an_end() {
    let mut watch = Watch::new();
    assert_eq!(watch.pass(0, STUCK(1, At::List), AFTER_MS), None);
    watch.awake(60_000);
    assert_eq!(watch.pass(60_100, STUCK(1, At::List), AFTER_MS), None);
    let mut told = 0;
    for number in 2..40 {
        let from = 100_000 * number;
        watch.pass(from, STUCK(number, At::List), AFTER_MS);
        told += u32::from(matches!(watch.pass(from + 2_000, STUCK(number, At::List), AFTER_MS), Some(Turn::Stuck(..))));
    }
    assert_eq!(told, TOLD_MOST);
}

#[test]
fn the_line_says_what_is_finished_and_what_is_around() {
    let around = |counter: bool, taker: &str| Around {
        waits: "the graphics queue's fence, 9 waited for, 8 reached".to_owned(),
        queue: "the present queue: last number set 7, last seen finished 6".to_owned(),
        counter,
        generation: "off".to_owned(),
        taker: taker.to_owned(),
    };
    let said = told(1_040, Stuck { number: 7, at: At::List, returned: true }, &around(true, "drawer.dll 1.2.0.0"));
    assert!(said.starts_with("an image has been stuck for 1.0 s: our last list for it is not finished, and no wait"), "{said}");
    assert!(said.contains("; Present is back; the present queue: last number set 7, last seen finished 6; F9 shown;"), "{said}");
    assert!(said.contains("; frame generation: off; the program that takes the images before Windows: drawer.dll 1.2.0.0 ("));
    assert!(!said.contains("9 waited for"), "{said}");
    let said = told(1_000, Stuck { number: 7, at: At::Waits, returned: true }, &around(true, "none seen"));
    assert!(said.contains("other work of ours (the graphics queue's fence, 9 waited for, 8 reached); Present is back;"), "{said}");
    let said = told(12_300, Stuck { number: 7, at: At::Behind, returned: true }, &around(false, "none seen"));
    assert!(said.starts_with("an image has been stuck for 12.3 s: our last list for it is finished, and what comes"), "{said}");
    assert!(said.contains("; F9 closed;") && said.contains("before Windows: none seen ("), "{said}");
    let said = told(2_000, Stuck { number: 7, at: At::Call, returned: false }, &around(false, "none seen"));
    assert!(said.contains("our last list for it is finished, and the call to Present or"), "{said}");
    assert!(said.contains("; Present is not seen back;"), "{said}");
}

fn until(what: &str, over: impl Fn() -> bool) {
    let from = Instant::now();
    while !over() {
        assert!(from.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn gate(host: &Host) -> ID3D12Fence {
    unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence")
}

fn marked() -> &'static behind::Behind {
    behind::known().expect("the images are followed")
}

struct Shows {
    screen: Screen,
    queue: &'static PresentQueue,
    device: ID3D12Device,
    lists: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)>,
    watch: Watch,
    clock: u64,
}

impl Shows {
    fn new(host: &'static Host) -> Shows {
        let screen = Screen::new(host, [64, 48]);
        let (queue, device) = (PresentQueue::for_test(host), host.device.clone());
        Shows { screen, queue, device, lists: Vec::new(), watch: Watch::new(), clock: 0 }
    }

    fn sends(&mut self, after: &[(&ID3D12Fence, u64)]) -> u64 {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let (allocator, list) = unsafe {
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            list.Close().expect("closed");
            (allocator, list)
        };
        let sent = self.queue.run(after, &list, None).expect("a picture sent");
        self.lists.push((allocator, list));
        sent
    }

    fn one(&mut self, after: &[(&ID3D12Fence, u64)], another_program: impl FnOnce(&ID3D12CommandQueue)) -> u64 {
        let sent = self.sends(after);
        let image = before(false, None);
        another_program(&self.queue.queue);
        unsafe { self.screen.swap_chain().present() }.ok().expect("presented");
        drop(image);
        sent
    }

    fn finished(&self, sent: u64) {
        until("our list", || self.queue.completed() >= sent);
    }

    fn line_after(&mut self, ms: u64) -> Option<String> {
        self.clock += ms;
        let line = self.watch.line(self.clock);
        if let Some(line) = &line {
            println!("{line}");
        }
        line
    }

    fn told_after_a_second(&mut self) -> String {
        assert_eq!([self.line_after(100), self.line_after(900)], [None, None]);
        self.line_after(100).expect("it is told after a second")
    }

    fn goes_on(&mut self, opens: &ID3D12Fence, value: u64) {
        unsafe { opens.Signal(value) }.expect("it goes on");
        until("what was behind", || marked().reached() == *marked().marked.lock().expect("a mark"));
        assert_eq!(self.line_after(100).as_deref(), Some("the image that was stuck went on after 1.1 s"));
        assert_eq!(self.line_after(5_000), None);
    }
}

#[test]
fn a_stuck_image_is_told_with_our_list_finished_or_not() {
    if !is_the_child() {
        for ms in ["1000", "0"] {
            let with = [(SWITCH, ms), ("COROQ_PRESENT_ROOM", "0")];
            in_a_process_with(module_path!(), "a_stuck_image_is_told_with_our_list_finished_or_not", true, &with);
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the host");
    let mut shows = Shows::new(host);
    if after_ms().is_none() {
        shows.one(&[], |_| ());
        assert!(behind::known().is_none() && images().given == 0, "nothing is followed, no signal is given");
        assert_eq!([shows.line_after(100), shows.line_after(9_000)], [None, None]);
        return;
    }
    for image in 1..=40 {
        shows.one(&[], |_| ());
        assert_eq!(*marked().marked.lock().expect("a mark"), image, "one signal for each image");
        assert_eq!(shows.line_after(16), None);
    }
    until("the images", || marked().reached() == 40);
    assert_eq!([shows.line_after(100), shows.line_after(5_000)], [None, None], "none is stuck");

    let opens = gate(host);
    shows.one(&[(&opens, 1)], |_| ());
    let said = shows.told_after_a_second();
    assert!(said.contains("our last list for it is not finished: the queue that shows it waits for other work of ours"));
    assert!(said.contains(" (another fence, 1 waited for, 0 reached); Present is back;"), "{said}");
    assert!(said.contains("; Present is back; the present queue: last number set 41, last seen finished 40;"), "{said}");
    assert!(said.contains("41, not seen finished") && said.contains("; F9 closed; frame generation: "), "{said}");
    assert!(said.contains("the program that takes the images before Windows: none seen"), "{said}");
    shows.goes_on(&opens, 1);

    unsafe { shows.queue.queue.Wait(&opens, 2) }.expect("a wait nobody noted");
    shows.one(&[], |_| ());
    let said = shows.told_after_a_second();
    assert!(said.contains("our last list for it is not finished, and no wait of ours is known"), "{said}");
    shows.goes_on(&opens, 2);

    let sent = shows.one(&[], |queue| unsafe { queue.Wait(&opens, 3) }.expect("another program's work"));
    shows.finished(sent);
    let said = shows.told_after_a_second();
    assert!(said.contains("our last list for it is finished, and what comes behind it is not"), "{said}");
    assert!(said.contains("last number set 43, last seen finished 43;"), "{said}");
    shows.goes_on(&opens, 3);

    let (drawn, sent) = (gate(host), shows.sends(&[]));
    let image = before(false, None);
    halfway::middle(shows.queue, (&drawn, 1), frame_file::shown_later(0, true));
    image.waits_too();
    unsafe { shows.screen.swap_chain().present() }.ok().expect("presented");
    drop(image);
    shows.finished(sent);
    let said = shows.told_after_a_second();
    assert!(said.contains("our last list for it is finished, and the queue that shows it waits for other work of ours"), "{said}");
    assert!(said.contains(" (the gate that holds an image until its time: another fence, 1 waited for, 0 reached);"), "{said}");
    shows.goes_on(&drawn, 1);

    let sent = shows.sends(&[]);
    let image = before(false, None);
    shows.finished(sent);
    let said = shows.told_after_a_second();
    assert!(said.contains("our last list for it is finished, and the call to Present or the signal"), "{said}");
    assert!(said.contains("; Present is not seen back;"), "{said}");
    drop(image);
    shows.goes_on(&opens, 3);
}

#[test]
fn an_image_of_the_graphics_queue_is_followed_too() {
    if !is_the_child() {
        in_a_process_with(module_path!(), "an_image_of_the_graphics_queue_is_followed_too", true, &[]);
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the host");
    let (drawn, mut watch) = (gate(host), Watch::new());
    drop(before(false, Some((&drawn, 1))));
    assert_eq!([watch.line(0), watch.line(900)], [None, None]);
    let said = watch.line(1_000).expect("it is told");
    println!("{said}");
    assert!(said.contains("our last list for it is not finished, and no wait of ours is known"), "{said}");
    assert!(said.contains("no queue of its own shows the images: the graphics queue does"), "{said}");
    unsafe { drawn.Signal(1) }.expect("it is drawn");
    until("the signal behind", || marked().reached() == 1);
    assert_eq!(watch.line(1_100).as_deref(), Some("the image that was stuck went on after 1.1 s"));
}

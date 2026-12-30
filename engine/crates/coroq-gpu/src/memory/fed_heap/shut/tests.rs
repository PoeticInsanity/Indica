// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};

use super::*;
use crate::host::Host;
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::fed_heap::title_memory::tests::{heap_of, read_back, shown_to_the_layer};
use crate::memory::fed_heap::{Event, fetched, in_place, written};
use crate::submission::draw::title_for_test::{a_process_for, in_a_process_of_its_own, is_the_child};
use crate::submission::list::compute_tests::{compute_list, host_that_says_what_is_wrong, landed, sent};
use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};

const START: usize = 0x34_0000_0000;
const LEN: usize = 4 << 20;
const BONE: usize = 48;
const BODIES: usize = 48;
const BODY: usize = 14 * BONE;
const APART: usize = 20_000;
const WRITERS: usize = 3;
const FETCHED: &str = "COROQ_HEAP_FETCHED";
const IN_PLACE: [(&str, &str); 2] = [("COROQ_GPU_UPLOAD_HEAPS", "1"), ("COROQ_FED_HEAP_DIRECT", "1")];
const LOST: &str = "bodies the title wrote last are not on the card";

fn place(body: usize) -> usize {
    START + 1_000 + body * APART
}

fn words(body: usize) -> impl Iterator<Item = &'static AtomicU32> {
    (0..BODY / 4).map(move |n| unsafe { &*((place(body) + 4 * n) as *const AtomicU32) })
}

fn poses(body: usize, pose: u32) {
    words(body).zip(0..).for_each(|(word, n)| word.store(pose << 12 | n, Relaxed));
    written(place(body), BODY, Event::WriteBack);
}

fn posed(body: usize) -> Vec<u8> {
    words(body).flat_map(|word| word.load(Relaxed).to_le_bytes()).collect()
}

fn heap() -> windows::Win32::Graphics::Direct3D12::ID3D12Resource {
    shown_to_the_layer(START, LEN);
    let heap = heap_of(START as u64, LEN);
    assert!(heap.fed() && !heap.is_the_titles() && crate::memory::fed_heap::made());
    heap.buffer.clone()
}

fn written_without_a_stop_while_poses_go_back(host: &Host, rounds: usize) -> [usize; 3] {
    let (card, buffer) = (Card::new(host), heap());
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    landed(sent(compute_list(), COMPUTE, "the whole heap"), "the whole heap");
    let (mut lost, mut put_back, mut opened) = (0, 0, 0);
    for round in 0..rounds {
        let left = AtomicUsize::new(WRITERS);
        std::thread::scope(|scope| {
            for writer in 0..WRITERS {
                let left = &left;
                scope.spawn(move || {
                    for turn in 0..60 {
                        for body in (writer..BODIES).step_by(WRITERS) {
                            poses(body, (round * 64 + turn) as u32);
                            (0..(body * 7 + turn) % 40).for_each(|_| std::hint::spin_loop());
                        }
                        std::thread::sleep(Duration::from_micros(100));
                    }
                    left.fetch_sub(1, SeqCst);
                });
            }
            while left.load(SeqCst) != 0 {
                let owed: Vec<_> = (0..BODIES).map(|body| (place(body) as u64, posed(body))).collect();
                opened += 1;
                host.hold_queue(GRAPHICS, &gate, opened);
                host.puts_back_for_test(&owed);
                put_back += 1;
                sent(compute_list(), COMPUTE, "while the title writes");
                std::thread::sleep(Duration::from_micros(300));
                sent(compute_list(), COMPUTE, "while the title writes on");
                unsafe { gate.Signal(opened) }.expect("the gate opens");
            }
        });
        landed(sent(compute_list(), COMPUTE, "all the title wrote"), "all the title wrote");
        landed(host.puts_back_for_test(&[]), "all that went back");
        for body in 0..BODIES {
            let seen = read_back(host, &card, &buffer, (place(body) - START) as u64, BODY / 4);
            let seen: Vec<u8> = seen.into_iter().flat_map(u32::to_le_bytes).collect();
            lost += usize::from(seen != posed(body));
        }
    }
    [lost, put_back, rounds * BODIES]
}

#[test]
fn nothing_the_title_writes_while_poses_go_back_is_lost() {
    const NAME: &str = "nothing_the_title_writes_while_poses_go_back_is_lost";
    const BY_COPIES: (&str, &str) = ("COROQ_GPU_UPLOAD_HEAPS", "none");
    if is_the_child() {
        let host = host_that_says_what_is_wrong(&["COROQ_ASYNC_COMPUTE"]);
        let [lost, put_back, all] = written_without_a_stop_while_poses_go_back(host, 12);
        println!("{lost} of {all} {LOST}, {put_back} times put back{}", taken());
        println!("in place {}, fetched {}", in_place(), fetched::by_the_card());
        return;
    }
    let ways: [(&str, &[(&str, &str)], [bool; 2]); 5] = [
        ("in place", &IN_PLACE, [true, false]),
        ("through copies", &[BY_COPIES], [false; 2]),
        ("fetched by the card", &[BY_COPIES, (FETCHED, "all")], [false, true]),
        ("in place, open", &[IN_PLACE[0], IN_PLACE[1], (SWITCH, "0")], [true, false]),
        ("through copies, open", &[BY_COPIES, (SWITCH, "0")], [false; 2]),
    ];
    let mut wrong = Vec::new();
    for (way, asked, [placed, by_the_card]) in ways {
        let mut child = a_process_for(module_path!(), NAME, true);
        let output = child.envs(asked.iter().copied()).output().expect("a process of its own");
        let [said, errors] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
        assert!(output.status.success() && said.contains("1 passed"), "{way}: {said}\n{errors}");
        let line = said.lines().find(|line| line.contains(LOST)).expect("it is told");
        println!("{way}: {line}");
        assert!(said.contains(&format!("in place {placed}, fetched {by_the_card}")), "{way}: {said}");
        let (is_open, loses) = (way.ends_with("open"), !line.starts_with("0 of "));
        if is_open != loses {
            wrong.push(format!("{way}: {line}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_page_is_shut_only_until_what_goes_back_is_there() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_page_is_shut_only_until_what_goes_back_is_there", true);
    }
    host_that_says_what_is_wrong(&[]);
    drop(heap());
    let places = |bodies: std::ops::Range<usize>| bodies.map(|body| (place(body) as u64, BODY));
    let finished = crate::host::finished();
    assert_eq!(closes(places(0..2), finished + 5), 2);
    assert_eq!(closes(places(1..3), finished + 6), 2, "the one shut before stays shut for longer");
    assert_eq!(closes(places(0..3), finished + 5), 0);
    let shut = |body: usize, finished: u64| shut(place(body) - START, place(body) - START + BODY, finished);
    assert_eq!([0, 1, 2, 3].map(|body| shut(body, finished + 4)), [true, true, true, false]);
    assert_eq!([0, 1, 2, 3].map(|body| shut(body, finished + 5)), [false, true, true, false]);
    assert!((0..4).all(|body| !shut(body, finished + 6)));
    assert!(!super::shut(place(3) - START, place(3) - START, finished), "nothing is asked for");
    assert!(super::shut(LEN, LEN + 1, finished) && !super::shut(LEN, LEN + 1, finished + 6), "past the heap: not known");
    let across = (START + 2 * PAGE - 8) as u64;
    assert_eq!(closes([(across, 16), (0x1000, 16), (across, 0)].into_iter(), finished + 7), 2, "a body over two pages");
    let behind = |at: u64, len: u64| goes_behind([(at - START as u64, len)].into_iter());
    assert_eq!([behind(across, 4), behind(across + 2 * PAGE as u64, 8)], [Some(finished + 7), None]);
}

#[test]
fn the_camera_does_not_go_back_once_the_title_was_let_go() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_camera_does_not_go_back_once_the_title_was_let_go", true);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_ASYNC_COMPUTE"]);
    let (card, buffer) = (Card::new(host), heap());
    landed(sent(compute_list(), COMPUTE, "the whole heap"), "the whole heap");
    let (camera, bones) = (0, 1);
    for (image, waits) in [(1, false), (2, true)] {
        [camera, bones].into_iter().for_each(|body| poses(body, 1));
        let [fresh, owed] = [camera, bones].map(|body| (place(body) as u64, posed(body)));
        poses(camera, 2);
        landed(sent(compute_list(), COMPUTE, "the title's next camera"), "the title's next camera");
        crate::host::middle::bones_back_said_for_test();
        host.gives_up_for_test(image, waits, [fresh, owed]);
        landed(host.puts_back_for_test(&[]), "all that went back");
        let seen = read_back(host, &card, &buffer, (place(camera) - START) as u64, 1)[0];
        assert_eq!(seen, if waits { 1 << 12 } else { 2 << 12 }, "the title waits for it: {waits}");
        let said = crate::host::middle::bones_back_said_for_test();
        assert!(said.contains("next image was drawn, 1 times, 1 bodies"), "the bones go back all the same: {said}");
    }
}

#[test]
fn what_it_takes_to_shut_the_pages_of_an_image_is_told() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_it_takes_to_shut_the_pages_of_an_image_is_told", true);
    }
    const OF_AN_IMAGE: usize = 43;
    let host = host_that_says_what_is_wrong(&["COROQ_ASYNC_COMPUTE"]);
    drop(heap());
    landed(sent(compute_list(), COMPUTE, "the whole heap"), "the whole heap");
    (0..BODIES).for_each(|body| poses(body, 1));
    for (how, apart) in [("side by side", BODY), ("each on pages of its own", APART), ("each on two pages", 90_096)] {
        let there = |body: usize| START + 1_000 + body * apart;
        let body = |at: usize| unsafe { std::slice::from_raw_parts(at as *const u8, BODY) }.to_vec();
        let owed: Vec<_> = (0..OF_AN_IMAGE).map(|n| (there(n) as u64, body(there(n)))).collect();
        crate::host::middle::bones_back_said_for_test();
        for _ in 0..200 {
            landed(host.puts_back_for_test(&owed), how);
        }
        println!("{how}{}", crate::host::middle::bones_back_said_for_test());
    }
}

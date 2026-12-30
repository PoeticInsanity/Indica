// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::channel;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use super::*;
use crate::diag::frame_file;
use crate::host::present::one_at_a_time::before;
use crate::host::present_queue::PresentQueue;
use crate::host::{Host, Screen};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const IMAGES: usize = 8;
const TAKES: usize = 3;
const LATER: Duration = Duration::from_millis(30);

#[derive(Debug)]
struct Shown {
    before_it: u64,
    called: Duration,
    took: Duration,
}

struct Shows {
    host: &'static Host,
    screen: Screen,
    queue: &'static PresentQueue,
}

impl Shows {
    fn new() -> Shows {
        crate::host::install_warp();
        let host = crate::host::host().expect("the host");
        let shows = Shows { host, screen: Screen::new(host, [64, 48]), queue: PresentQueue::for_test(host) };
        assert_eq!(shows.screen.swap_chain().takes(), Some(TAKES as u32), "a chain of four images");
        shows
    }

    fn fence(&self) -> ID3D12Fence {
        unsafe { self.host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence")
    }

    fn one(&self, from: Instant) -> Shown {
        let (shown, result) = self.tries(from);
        let left_out = shown.called >= WITHIN && result == DXGI_ERROR_WAS_STILL_DRAWING;
        assert!(left_out || result.is_ok(), "{result:?}: {shown:?}");
        shown
    }

    fn tries(&self, from: Instant) -> (Shown, HRESULT) {
        let one = before(false, None);
        self.screen.swap_chain().makes_room();
        let (called, before_it) = (from.elapsed(), unfinished());
        let result = unsafe { self.screen.swap_chain().present() };
        let took = from.elapsed() - called;
        drop(one);
        (Shown { before_it, called, took }, result)
    }

    fn several(&self, full: impl Fn()) -> [Shown; IMAGES] {
        let (from, before) = (Instant::now(), self.screen.presents());
        let shown = std::array::from_fn(|image| {
            if image == TAKES {
                full();
            }
            self.one(from)
        });
        println!("{shown:.1?}");
        let on_time = shown.iter().all(|image| image.called < WITHIN);
        assert!(!on_time || self.screen.presents() - before == IMAGES as u32, "none is left out: {shown:?}");
        assert_eq!([0, 1, 2].map(|image| shown[image].before_it), [0, 1, 2], "those Windows takes are presented at once");
        if asked() != Asked::Off {
            assert!(!on_time || shown[TAKES..].iter().all(|image| image.before_it < TAKES as u64), "{shown:?}");
            assert!(shown[TAKES].called - shown[TAKES - 1].called >= LATER, "{shown:?}");
            assert!(from.elapsed() < Duration::from_secs(1), "{:?}", from.elapsed());
        } else {
            assert_eq!(shown[TAKES].before_it, TAKES as u64, "one more is presented as it stands");
        }
        assert!(behind::known().expect("marks").reaches(behind::known().expect("marks").last(), Duration::from_secs(20)));
        shown
    }
}

fn unfinished() -> u64 {
    behind::known().map_or(0, |behind| behind.last() - behind.reached())
}

fn with_and_without(name: &str) -> bool {
    if is_the_child() {
        return false;
    }
    for room in ["1", "0"] {
        in_a_process_with(module_path!(), name, true, &[(SWITCH, room)]);
    }
    true
}

#[test]
fn the_switch_leaves_it_out() {
    let asked = [None, Some(""), Some("1"), Some("wait"), Some(" 0 ")].map(asked_by);
    assert_eq!(asked, [Asked::LeavesOut, Asked::LeavesOut, Asked::LeavesOut, Asked::Waits, Asked::Off]);
}

#[test]
fn an_image_waits_for_the_oldest_of_those_windows_takes() {
    assert_eq!([0, 1, 2, 3, 9].map(|last| waits_for(last, Some(3), 9)), [0, 0, 0, 1, 7]);
    assert_eq!([1, 9].map(|last| waits_for(last, Some(0), 0)), [1, 9]);
    assert_eq!([0, 4].map(|gated| waits_for(9, None, gated)), [0, 4], "how many it takes is not known");
}

#[test]
fn where_the_limit_is_not_known_only_an_image_behind_a_gate_is_waited_for() {
    if !is_the_child() {
        let name = "where_the_limit_is_not_known_only_an_image_behind_a_gate_is_waited_for";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "1")]);
    }
    let shows = Shows::new();
    crate::presentation::framegen::fsrswap::takes_for_test();
    assert_eq!(shows.screen.swap_chain().takes(), None);
    let (slow, drawn, from) = (shows.fence(), shows.fence(), Instant::now());
    shows.queue.wait_for(&slow, 1).expect("behind slow work");
    let two = [(); 2].map(|()| shows.one(from));
    halfway::middle(shows.queue, (&drawn, 1), frame_file::shown_later(0, true));
    let middle = shows.one(from);
    assert_eq!([two[0].before_it, two[1].before_it, middle.before_it], [0, 1, 2], "nothing stood behind a gate");
    assert_eq!(*told(), Told::NONE, "its own gate does not keep it: {middle:?}");
    std::thread::scope(|scope| {
        let opens = scope.spawn(|| {
            std::thread::sleep(LATER);
            let opened = from.elapsed();
            unsafe { slow.Signal(1) }.expect("the slow work is done");
            unsafe { drawn.Signal(1) }.expect("drawn");
            opened
        });
        let next = shows.one(from);
        assert_eq!(next.before_it, 0, "{next:?}");
        let opened = opens.join().expect("the gate opened");
        assert!(next.called >= opened, "the gate opened after {opened:?}: {next:?}");
    });
    let told = *told();
    assert_eq!((told.waited, told.overdue), (1, 0), "{told:?}");
}

fn chain_that_waits(queue: &PresentQueue, limit: Option<u32>) -> SwapChain {
    let flags = limit.map_or(0, |_| DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32);
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: 64,
        Height: 48,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 4,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        Flags: flags,
        ..Default::default()
    };
    let chain = unsafe {
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let chain = factory.CreateSwapChainForComposition(&queue.queue, &desc, None).expect("a chain without a window");
        chain.cast::<IDXGISwapChain3>().expect("a swap chain")
    };
    if let Some(limit) = limit {
        unsafe { chain.SetMaximumFrameLatency(limit) }.expect("a limit");
    }
    SwapChain::for_test(chain)
}

#[test]
fn windows_takes_at_least_as_many_images_as_are_counted_on() {
    if !is_the_child() {
        let name = "windows_takes_at_least_as_many_images_as_are_counted_on";
        return in_a_process_with(module_path!(), name, true, &[(SWITCH, "0")]);
    }
    let shows = Shows::new();
    let gate = shows.fence();
    let found: Vec<_> = [None, Some(1), Some(2), Some(3)].into_iter().zip(1..).map(|(limit, turn)| {
        let chain = chain_that_waits(shows.queue, limit);
        let taken = AtomicU32::new(0);
        shows.queue.wait_for(&gate, turn).expect("behind a gate");
        let found = std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..TAKES {
                    unsafe { chain.present() }.ok().expect("presented");
                    taken.fetch_add(1, Relaxed);
                }
            });
            std::thread::sleep(Duration::from_millis(400));
            let found = (limit, chain.takes(), taken.load(Relaxed));
            unsafe { gate.Signal(turn) }.expect("open");
            found
        });
        shows.queue.idle();
        found
    }).collect();
    println!("the limit asked for, what is counted on, what Windows took of {TAKES}: {found:?}");
    assert!(found.iter().all(|&(_, counted, took)| counted == Some(TAKES as u32) && took == TAKES as u32), "{found:?}");
}

#[test]
fn the_line_gives_the_mean_the_longest_and_those_overdue() {
    let mut told = Told::NONE;
    told.note(Duration::from_millis(4), None);
    told.note(Duration::from_millis(500), Some(2));
    told.left_out += 1;
    let said = told.said();
    assert!(said.starts_with("room before Present: 2 images "), "{said}");
    assert!(said.contains(" 252.00 ms later on average and 500.00 ms at most"), "{said}");
    let overdue = "; 1 of them after 500 ms with none finished, 2 held images let go before their time, 1 images left out ";
    assert!(said.contains(overdue), "{said}");
}

#[test]
fn no_image_is_presented_behind_a_closed_gate_once_windows_has_all_it_takes() {
    if with_and_without("no_image_is_presented_behind_a_closed_gate_once_windows_has_all_it_takes") {
        return;
    }
    let shows = Shows::new();
    let drawn = shows.fence();
    let opened = [1, 2, 3, 4, 5, 6u64].map(|turn| {
        let (full, fills) = channel();
        std::thread::scope(|scope| {
            let drawn = &drawn;
            let opens = scope.spawn(move || {
                let from: Instant = fills.recv_timeout(Duration::from_secs(20)).expect("Windows has all it takes");
                std::thread::sleep(LATER);
                unsafe { drawn.Signal(turn) }.expect("drawn");
                from.elapsed()
            });
            halfway::middle(shows.queue, (drawn, turn), frame_file::shown_later(0, true));
            shows.several(|| full.send(Instant::now()).expect("the thread waits"));
            opens.join().expect("drawn")
        })
    });
    let told = *told();
    let late = opened.iter().filter(|&&took| took >= WITHIN - late::LONG).count() as u32;
    assert_eq!(told.waited > 0, asked() != Asked::Off, "{told:?}");
    assert!(told.overdue <= late && told.let_go <= late, "only behind a gate opened late: {opened:?}, {told:?}");
    let call = halfway::longest_call().expect("a gate");
    println!("the longest call of the gate's thread: {call:.1?}");
    assert!(call > Duration::ZERO, "a call is timed");
}

#[test]
fn work_another_thread_has_yet_to_send_is_not_kept_waiting() {
    if with_and_without("work_another_thread_has_yet_to_send_is_not_kept_waiting") {
        return;
    }
    let shows = Shows::new();
    let (sent, graphics) = (shows.fence(), shows.host.graphics().0);
    for turn in 1..=6u64 {
        let (full, fills) = channel();
        std::thread::scope(|scope| {
            let sent = &sent;
            let other = scope.spawn(move || {
                fills.recv_timeout(Duration::from_secs(20)).expect("Windows has all it takes");
                std::thread::sleep(LATER);
                let called = Instant::now();
                unsafe { graphics.Signal(sent, turn) }.expect("sent");
                called.elapsed()
            });
            shows.queue.wait_for(sent, turn).expect("behind the other thread's work");
            shows.several(|| full.send(()).expect("the thread waits"));
            let took = other.join().expect("sent");
            println!("the other thread's call: {took:.1?}");
            assert!(asked() == Asked::Off || took < Duration::from_millis(500), "{took:?}");
        });
    }
}

#[test]
fn an_image_that_waited_is_told_with_what_held_it() {
    let held = || "the copies".to_owned();
    let late = |took| late::Late { mark: 1, from: Instant::now(), held: held(), by: late::By::Unknown, took };
    let waited = late(Some(Duration::from_millis(312))).went_on("given by a thread");
    assert_eq!(waited, "room before Present: an image waited 312.0 ms for an older one, held by the copies: given by a thread");
    assert!(late(None).went_on("given at last").contains("the older image is done, seen "));
    let overdue = late(None).overdue(2, "nobody yet");
    assert!(overdue.contains("still held by the copies: nobody yet; 2 held images let go before their time"), "{overdue}");
}

#[test]
fn the_thread_that_gives_a_number_late_is_named() {
    if !is_the_child() {
        return in_a_process_with(module_path!(), "the_thread_that_gives_a_number_late_is_named", true, &[(SWITCH, "1")]);
    }
    let shows = Shows::new();
    let (graphics, fence) = (shows.host.graphics().0, shows.host.graphics().1);
    let value = unsafe { fence.GetCompletedValue() } + 1_000;
    let (from, (named, ends)) = (Instant::now(), channel());
    shows.queue.wait_for(fence, value).expect("behind the graphics queue");
    std::thread::scope(|scope| {
        let gives = move || {
            std::thread::sleep(late::LONG * 3);
            unsafe { graphics.Signal(fence, value) }.expect("given");
            crate::host::queue_trail::signal(graphics, fence, value);
            let _ = ends.recv_timeout(Duration::from_secs(20));
        };
        std::thread::Builder::new().name("gives-it-late".into()).spawn_scoped(scope, gives).expect("a thread");
        let shown = [(); TAKES + 1].map(|()| shows.one(from));
        assert!(shown[TAKES].called >= late::LONG * 3 && shown[TAKES].before_it < TAKES as u64, "{shown:?}");
        std::thread::sleep(Duration::from_millis(20));
        let who = late::who_for_test().expect("awaited");
        assert!(who.starts_with(&format!("the graphics queue's fence at {value}, given ")), "{who}");
        assert!(who.ends_with(" ms after the wait began (thread gives-it-late)"), "{who}");
        named.send(()).expect("it waits");
    });
    let told = *told();
    assert_eq!((told.waited, told.overdue), (1, 0), "{told:?}");
}

#[test]
fn an_image_windows_has_no_room_for_is_left_out_and_the_other_threads_go_on() {
    if !is_the_child() {
        let name = "an_image_windows_has_no_room_for_is_left_out_and_the_other_threads_go_on";
        for past in ["1", "wait"] {
            in_a_process_with(module_path!(), name, true, &[(SWITCH, past)]);
        }
        return;
    }
    let shows = Shows::new();
    let (slow, chain, from) = (shows.fence(), shows.screen.swap_chain(), Instant::now());
    shows.queue.wait_for(&slow, 1).expect("behind work that does not come");
    let _ = [(); TAKES].map(|()| shows.one(from));
    let one = before(false, None);
    chain.makes_room();
    let called = Instant::now();
    let result = unsafe { chain.present() };
    let took = called.elapsed();
    drop(one);
    println!("{:?}: {result:?} after {took:.1?}", asked());
    if asked() == Asked::Waits {
        assert!(result.is_ok() && took > Duration::from_secs(1), "{result:?} {took:?}");
        return unsafe { slow.Signal(1) }.expect("it comes");
    }
    assert_eq!(result, DXGI_ERROR_WAS_STILL_DRAWING);
    assert!(took < Duration::from_millis(100), "{took:?}");
    let signalled = Instant::now();
    unsafe { slow.Signal(1) }.expect("it comes");
    assert!(signalled.elapsed() < Duration::from_millis(100), "no call is kept waiting");
    let next = shows.one(from);
    assert!(next.took < Duration::from_millis(500), "{next:?}");
    assert_eq!(shows.screen.presents(), TAKES as u32 + 1, "only one is left out");
    let told = *told();
    assert_eq!((told.overdue, told.let_go, told.left_out), (1, 0, 1), "{told:?}");
}

#[test]
fn an_image_held_for_too_long_is_let_go() {
    if !is_the_child() {
        return in_a_process_with(module_path!(), "an_image_held_for_too_long_is_let_go", true, &[(SWITCH, "1")]);
    }
    let shows = Shows::new();
    let (drawn, from) = (shows.fence(), Instant::now());
    halfway::middle(shows.queue, (&drawn, 1), frame_file::shown_later(0, true));
    let _ = [(); TAKES].map(|()| shows.one(from));
    let (shown, result) = shows.tries(from);
    assert!(shown.called >= WITHIN && shown.took < Duration::from_secs(1), "{shown:?}");
    let told = std::mem::replace(&mut *told(), Told::NONE);
    assert_eq!((told.waited, told.overdue, told.let_go), (1, 1, 1));
    let left_out = result == DXGI_ERROR_WAS_STILL_DRAWING;
    assert!(left_out || result.is_ok(), "{result:?}");
    assert_eq!(told.left_out, u32::from(left_out), "only where the oldest is slow to leave once let go");
    let behind = behind::known().expect("marks");
    assert!(behind.reaches(behind.last(), Duration::from_secs(20)), "all of them leave");
    unsafe { drawn.Signal(1) }.expect("drawn at last");
    halfway::middle(shows.queue, (&drawn, 2), frame_file::shown_later(0, true));
    shows.one(from);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(unfinished(), 1, "the next one is held again");
    unsafe { drawn.Signal(2) }.expect("drawn");
    assert!(behind.reaches(behind.last(), Duration::from_secs(20)));
}

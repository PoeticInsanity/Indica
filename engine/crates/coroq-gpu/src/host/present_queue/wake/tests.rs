// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::E_OUTOFMEMORY;

use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

struct Bench {
    device: ID3D12Device,
    queue: PresentQueue,
    lists: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)>,
}

fn comes(done: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while !done() {
        if started.elapsed() > Duration::from_secs(20) {
            return false;
        }
        std::thread::sleep(Duration::from_micros(100));
    }
    true
}

fn until(what: &str, done: impl Fn() -> bool) {
    assert!(comes(done), "{what}");
}

fn counted(woken: bool) -> [u64; 7] {
    SIDES[usize::from(woken)].all().map(|n| n.load(Relaxed))
}

impl Bench {
    fn new() -> Bench {
        crate::host::install_warp();
        let device = crate::host::host().expect("the host").device.clone();
        unsafe {
            let direct = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
            let graphics: ID3D12CommandQueue = device.CreateCommandQueue(&direct).expect("a queue");
            let queue = PresentQueue::new(&device, &graphics).expect("a present queue");
            Bench { device, queue, lists: Vec::new() }
        }
    }

    fn asked() -> Bench {
        unsafe { std::env::set_var(Lever::PresentQueueWake.switch(), "1") };
        Bench::new()
    }

    fn behind_a_gate(&self) -> ID3D12Fence {
        let gate: ID3D12Fence = unsafe { self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        unsafe { self.queue.queue.Wait(&gate, 1) }.expect("a wait nobody is told of");
        gate
    }

    fn picture(&mut self) -> windows::core::Result<u64> {
        let (allocator, list) = unsafe {
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.Close()?;
            (allocator, list)
        };
        let sent = self.queue.run_generated(&[], &list, None);
        self.lists.push((allocator, list));
        sent
    }

    fn followed(&mut self, wake: &Wake, wakes: bool) -> (u64, Duration, Beside) {
        let mut tries = 0;
        loop {
            tries += 1;
            let mut works = Beside::new(&self.device).expect("two queues");
            let screen = self.behind_a_gate();
            let sent = self.picture().expect("a picture sent");
            let (called, given) = (AtomicBool::new(false), counted(true)[5]);
            let (stood, took) = std::thread::scope(|scope| {
                let follows = scope.spawn(|| {
                    let from = Instant::now();
                    called.store(true, Relaxed);
                    let stood = wake.follow(sent, wakes, &Timer::new(), &mut works).map_err(|e| e.message());
                    (stood, from.elapsed())
                });
                comes(|| called.load(Relaxed) && (!wakes || counted(true)[5] > given));
                std::thread::sleep(LONG * 6);
                opens(&screen);
                follows.join().expect("a thread")
            });
            let stood = stood.expect("followed");
            if (took - stood < LONG && stood < AGAIN) || tries == 20 {
                return (sent, stood, works);
            }
        }
    }

    fn watched(&self) -> &Wake {
        self.queue.wake.get().expect("asked for").as_ref().expect("made")
    }
}

fn opens(gate: &ID3D12Fence) {
    unsafe { gate.Signal(1) }.expect("a signal");
}

#[test]
fn a_picture_that_stays_is_given_one_small_work_first() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_picture_that_stays_is_given_one_small_work_first", true);
    }
    let mut bench = Bench::asked();
    dlssfg::generated_by_swap_chain(1);
    for stop in 1..=3 {
        let screen = bench.behind_a_gate();
        let sent = bench.picture().expect("a picture sent");
        until("a small work is given", || counted(true)[5] == stop);
        std::thread::sleep(LONG * 3);
        assert_eq!((bench.queue.completed(), counted(true)[0], counted(true)[5]), (sent - 1, stop - 1, stop), "one for the stop");
        opens(&screen);
        until("it is counted once it left", || counted(true)[4] == stop);
    }
    let [_, late, late_ns, longest_ns, long, ..] = counted(true);
    assert_eq!((late, long), (3, 3));
    let least = 3 * LONG.as_nanos() as u64;
    assert!(longest_ns >= least && late_ns >= longest_ns + 2 * least, "{late_ns} {longest_ns}");
    for _ in 0..200 {
        bench.picture().expect("a picture sent");
    }
    until("every picture is counted", || counted(true)[0] + counted(false)[0] == 203);
    let stayed_a_second = bench.watched().given_up.load(Relaxed);
    assert!(stayed_a_second || counted(false) == [0; 7], "outside a measured flight every picture is looked after");
    until("the line starts the counts again", || {
        line();
        [counted(true), counted(false)] == [[0; 7]; 2]
    });
}

#[test]
fn each_queue_beside_is_given_one_work_and_none_when_the_picture_is_left_to_itself() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "each_queue_beside_is_given_one_work_and_none_when_the_picture_is_left_to_itself",
            true,
        );
    }
    let mut bench = Bench::new();
    let wake = Wake::start(&bench.queue, AFTER, Beside::new).expect("a watcher");
    for (wakes, given) in [(false, [0, 0]), (true, [1, 1])] {
        let (sent, stood, mut works) = bench.followed(&wake, wakes);
        assert!(stood >= LONG, "{stood:?}");
        assert_eq!(works.given(), given);
        assert_eq!(wake.follow(sent, true, &Timer::new(), &mut works).expect("it left already"), Duration::ZERO);
        assert_eq!(works.given(), given);
    }
}

#[test]
fn a_picture_that_waits_for_the_screen_has_a_refresh_more_to_leave() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_picture_that_waits_for_the_screen_has_a_refresh_more_to_leave", true);
    }
    let mut bench = Bench::new();
    let wake = Wake::start(&bench.queue, AFTER, Beside::new).expect("a watcher");
    let mut works = Beside::new(&bench.device).expect("two queues");
    let refresh = Duration::from_secs(60);
    wake.tell(0, refresh).expect("told");
    assert_eq!(wake.after(), AFTER + refresh);
    let screen = bench.behind_a_gate();
    let sent = bench.picture().expect("a picture sent");
    std::thread::scope(|scope| {
        let follows = scope.spawn(|| wake.follow(sent, true, &Timer::new(), &mut works).map_err(|e| e.message()));
        std::thread::sleep(LONG * 3);
        opens(&screen);
        follows.join().expect("a thread").expect("followed");
    });
    assert_eq!(works.given(), [0, 0], "it left within its refresh");
}

#[test]
fn what_is_sent_behind_a_picture_that_stays_is_given_no_work_of_its_own() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_is_sent_behind_a_picture_that_stays_is_given_no_work_of_its_own", true);
    }
    let mut bench = Bench::asked();
    dlssfg::generated_by_swap_chain(1);
    let screen = bench.behind_a_gate();
    let stays = bench.picture().expect("a picture sent");
    until("a small work is given", || counted(true)[5] == 1);
    for _ in 0..2 {
        std::thread::sleep(AGAIN + LONG);
        bench.picture().expect("a picture sent");
    }
    std::thread::sleep(LONG * 3);
    assert_eq!((bench.queue.completed(), counted(true)[0], counted(true)[5]), (stays - 1, 0, 1), "one for the stop");
    opens(&screen);
    until("the three are counted once they left", || counted(true)[0] + counted(false)[0] == 3);
    assert!(counted(true)[5] <= 2, "the two behind it are one more stop at most");
}

#[test]
fn a_picture_that_still_stays_is_given_more_works_and_none_is_given_after_a_second() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_picture_that_still_stays_is_given_more_works_and_none_is_given_after_a_second",
            true,
        );
    }
    let mut bench = Bench::asked();
    dlssfg::generated_by_swap_chain(1);
    let screen = bench.behind_a_gate();
    let from = Instant::now();
    bench.picture().expect("a picture sent");
    until("no more are given", || bench.watched().given_up.load(Relaxed));
    let (took, given) = (from.elapsed(), counted(true));
    let again = u64::from(took < NO_LONGER + AGAIN)..=4;
    assert!(took >= NO_LONGER && given[5] == 1 && again.contains(&given[6]), "{took:?} {given:?}");
    std::thread::sleep(AGAIN * 2);
    assert_eq!(counted(true), given, "the same picture stays on");
    opens(&screen);
    until("it is counted once it left", || counted(true)[0] == 1);
    let screen = bench.behind_a_gate();
    bench.picture().expect("a picture sent");
    std::thread::sleep(LONG * 3);
    opens(&screen);
    until("the next one is left to itself", || counted(false)[0] == 1);
    assert_eq!(counted(true)[5..], given[5..]);
}

#[test]
fn works_are_given_again_once_none_was_for_a_while() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "works_are_given_again_once_none_was_for_a_while", true);
    }
    unsafe { std::env::set_var("COROQ_PRESENT_QUEUE_WAKE_REST_S", "1") };
    let mut bench = Bench::asked();
    dlssfg::generated_by_swap_chain(1);
    let screen = bench.behind_a_gate();
    bench.picture().expect("a picture sent");
    until("no more are given", || bench.watched().given_up.load(Relaxed));
    opens(&screen);
    until("it is counted once it left", || counted(true)[0] == 1);
    std::thread::sleep(Duration::from_millis(1100));
    let screen = bench.behind_a_gate();
    bench.picture().expect("a picture sent");
    until("the next one that stays is given a small work", || counted(true)[5] == 2);
    opens(&screen);
    until("it is counted too", || counted(true)[0] == 2);
}

#[test]
fn the_rest_is_a_minute_unless_asked_and_zero_is_for_the_run() {
    let waits = [None, Some("x"), Some(" 5 "), Some("0")].map(rest_by);
    assert_eq!(waits, [Some(REST), Some(REST), Some(Duration::from_secs(5)), None]);
    assert!(none_given(rest_by(None)).starts_with("for 60 s") && none_given(None).contains("started again"));
}

#[test]
fn nothing_is_given_while_no_picture_is_generated() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "nothing_is_given_while_no_picture_is_generated", true);
    }
    let mut bench = Bench::asked();
    let screen = bench.behind_a_gate();
    let sent = bench.picture().expect("a picture sent");
    std::thread::sleep(LONG * 2);
    assert_eq!(bench.queue.completed(), sent - 1);
    assert!(bench.queue.wake.get().is_none(), "nobody watches");
    dlssfg::generated_by_swap_chain(1);
    bench.picture().expect("a picture sent");
    until("the first one of frame generation is given a small work", || counted(true)[5] == 1);
    opens(&screen);
    until("it is counted once it left", || counted(true)[0] == 1);
    dlssfg::generated_by_swap_chain(0);
    let screen = bench.behind_a_gate();
    bench.picture().expect("a picture sent");
    std::thread::sleep(LONG * 2);
    opens(&screen);
    assert_eq!((counted(true)[0], counted(true)[5], counted(false)), (1, 1, [0; 7]), "frame generation is off again");
}

#[test]
fn the_pictures_go_on_without_the_queues_beside() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_pictures_go_on_without_the_queues_beside", true);
    }
    let mut bench = Bench::asked();
    dlssfg::generated_by_swap_chain(1);
    let wake = Wake::start(&bench.queue, AFTER, |_| Err(E_OUTOFMEMORY.into())).expect("a watcher");
    assert!(bench.queue.wake.set(Ok(wake)).is_ok());
    until("the watcher ends", || bench.watched().over.load(Relaxed));
    let mut last = 0;
    for _ in 0..50 {
        last = bench.picture().expect("a picture sent");
    }
    until("every picture leaves", || bench.queue.completed() == last);
    assert_eq!((counted(false), counted(true)), ([0; 7], [0; 7]));
}

#[test]
fn a_lost_card_ends_the_watch_at_once() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_lost_card_ends_the_watch_at_once", true);
    }
    let mut bench = Bench::asked();
    dlssfg::generated_by_swap_chain(1);
    let _screen = bench.behind_a_gate();
    let sent = bench.picture().expect("a picture sent");
    until("a small work is given", || counted(true)[5] == 1);
    let lost = Instant::now();
    assert!(crate::host::remove_device_for_test());
    until("the picture is no longer waited for", || counted(true)[0] == 1);
    assert!(bench.picture().is_err(), "nothing more is sent");
    bench.queue.sees_it_leave(sent + 1);
    until("the watcher ends", || bench.watched().over.load(Relaxed));
    bench.queue.sees_it_leave(sent + 2);
    assert!(lost.elapsed() < Duration::from_secs(5), "{:?}", lost.elapsed());
    assert_eq!((counted(true)[0], counted(true)[5]), (1, 1));
}

#[test]
fn nvidia_cards_alone_are_looked_after_unless_asked() {
    const MAKERS: [u32; 4] = [0x10de, 0x1002, 0x8086, 0x1414];
    let state = |value, vendor| vendor_profile::state(Lever::PresentQueueWake, value, vendor) == Some(true);
    for value in [None, Some("auto")] {
        assert_eq!(MAKERS.map(|vendor| state(value, vendor)), [true, false, false, false]);
    }
    assert!(MAKERS.iter().all(|&vendor| state(Some("1"), vendor) && !state(Some("0"), vendor)));
}

#[test]
fn a_side_counts_the_pictures_that_stay_and_the_longest() {
    let side = Side::new();
    side.note(3, Duration::ZERO, AFTER);
    side.note(1, AFTER - Duration::from_nanos(1), AFTER);
    side.note(1, Duration::from_millis(6), AFTER);
    side.note(2, Duration::from_millis(12), AFTER);
    assert_eq!(side.all().map(|n| n.load(Relaxed)), [7, 2, 18_000_000, 12_000_000, 1, 0, 0]);
}

#[test]
fn the_log_tells_what_the_works_given_beside_came_to() {
    let ms = Duration::from_millis;
    assert!(left_at_last(ms(203), 2, ms(3)).contains("left 203.0 ms after it was sent, 3.0 ms after the last of 2 small works"));
    let [done, not] = [true, false].map(|done| no_more(ms(1005), 5, done));
    assert!(done.contains("has not left 1005.0 ms after it was sent; small works given beside meanwhile: 5, the last done;"));
    assert!(not.contains("meanwhile: 5, the last not done either; no more are given"));
}

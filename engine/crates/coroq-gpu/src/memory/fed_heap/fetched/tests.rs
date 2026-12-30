// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::RwLock;
use std::sync::atomic::AtomicU32;

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::*;

use crate::diag::turns;
use crate::host::Host;
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::fed_heap::title_memory::tests::{heap_of, read_back, shown_to_the_layer};
use crate::memory::fed_heap::{self, cards_own};
use crate::memory::host_pools::Pool;
use crate::memory::hybrid::direct_reads;
use crate::memory::unified::tests::opened_late;
use crate::submission::draw::title_for_test::{a_process_for, in_a_process_of_its_own, is_the_child};
use crate::submission::list::compute_tests::{compute_list, host_that_says_what_is_wrong, landed, sent};
use crate::submission::queue::host_queues::COMPUTE;
use crate::textures::views::title_pages;

const START: usize = 0x32_0000_0000;
const LEN: usize = 6 << 20;
const BELOW: usize = 3 * GRAIN;
const THREADS: usize = 4;
const EVERY: [Event; EVENTS] = [
    Event::WriteBack,
    Event::Flip,
    Event::TransientRelease,
    Event::TransientKick,
    Event::TransientRetired,
    Event::Material,
    Event::RecordPool,
    Event::InstanceLists,
    Event::Layer,
];

struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % most as u64) as usize
    }
}

fn title(from: usize, to: usize) -> &'static mut [u8] {
    unsafe { std::slice::from_raw_parts_mut((START + from) as *mut u8, to - from) }
}

fn bytes_of(words: Vec<u32>) -> Vec<u8> {
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn shown() {
    assert_eq!(shown_to_the_layer(START - BELOW, BELOW + LEN), (START - BELOW) as u64);
    title(0, LEN).iter_mut().enumerate().for_each(|(k, byte)| *byte = (k / 5) as u8 ^ (k >> 12) as u8);
}

struct Heap<'a> {
    host: &'a Host,
    card: Card,
    buffer: ID3D12Resource,
    expected: Vec<u8>,
}

impl<'a> Heap<'a> {
    fn new(host: &'a Host) -> Heap<'a> {
        shown();
        Heap::opened(host)
    }

    fn opened(host: &'a Host) -> Heap<'a> {
        let heap = heap_of(START as u64, LEN);
        assert!(heap.fed() && !heap.is_the_titles() && fed_heap::on() && fed_heap::made());
        Heap { host, card: Card::new(host), buffer: heap.buffer.clone(), expected: title(0, LEN).to_vec() }
    }

    fn send(&self, what: &str) {
        landed(sent(compute_list(), COMPUTE, what), what);
        assert!(!fed_heap::queued(), "{what}: all of it went");
    }

    fn on_the_card(&self) -> Vec<u8> {
        bytes_of(read_back(self.host, &self.card, &self.buffer, 0, LEN / 4))
    }

    fn written_by_the_card(&mut self, from: usize, to: usize, value: u8) {
        let len = to - from;
        let (upload, data) = self.host.upload_buffer(Pool::Upload, len as u64).expect("an upload buffer");
        unsafe { std::slice::from_raw_parts_mut(data, len) }.fill(value);
        let heap = &self.buffer;
        self.card.run(self.host, |list| unsafe { list.CopyBufferRegion(heap, from as u64, &upload, 0, len as u64) });
        self.expected[from..to].fill(value);
    }
}

fn announced_by_threads(ranges: &[(usize, usize)]) {
    std::thread::scope(|scope| {
        for thread in 0..THREADS {
            scope.spawn(move || {
                for (k, &(from, to)) in ranges.iter().enumerate().skip(thread).step_by(THREADS) {
                    fed_heap::written(START + from, to - from, EVERY[k % EVENTS]);
                }
            });
        }
    });
}

fn holds_what_was_announced(host: &Host, rounds: usize) {
    let mut heap = Heap::new(host);
    let whole = source().expect("the title's memory opened to the card");
    heap.send("the whole heap");
    assert!(heap.on_the_card() == heap.expected, "what stood there before");
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let mut own: Vec<(usize, usize)> = Vec::new();
    for round in 0..rounds {
        let what = format!("round {round}");
        let mut ranges = Vec::new();
        if round % 3 == 1 {
            ranges.append(&mut own);
            own.extend((0..3).map(|k| {
                let from = k * (LEN / 3) + 256 * dice.below(4_000);
                (from, from + 4 + 4 * dice.below(9_000))
            }));
        }
        cards_own(&own.iter().map(|&(from, to)| (START + from, START + to)).collect::<Vec<_>>());
        let cards = own.clone();
        cards
            .iter()
            .enumerate()
            .for_each(|(k, &(from, to))| heap.written_by_the_card(from, to, (round * 3 + k) as u8 | 0x80));
        for _ in 0..300 {
            let most = [16, 300, 5_000, 90_000][dice.below(4)];
            let len = 1 + dice.below(most);
            let from = dice.below(LEN - len);
            ranges.push((from, from + len));
        }
        ranges.extend(cards.iter().map(|&(from, to)| (from.saturating_sub(3), (to + 5).min(LEN))));
        for &(from, to) in &ranges {
            title(from, to).iter_mut().for_each(|byte| *byte = dice.below(256) as u8);
        }
        announced_by_threads(&ranges);
        heap.send(&what);
        let seen = heap.on_the_card();
        let is_the_cards = |at: usize| cards.iter().any(|&(from, to)| (from..to).contains(&at));
        for &(from, to) in &ranges {
            for at in (from..to).filter(|&at| !is_the_cards(at)) {
                heap.expected[at] = title(at, at + 1)[0];
            }
        }
        let wrong = seen.iter().zip(&heap.expected).position(|(seen, expected)| seen != expected);
        assert_eq!(
            wrong.map(|at| (at, is_the_cards(at), seen[at], heap.expected[at])),
            None,
            "{what}: the first byte that differs"
        );
    }
    let counts = COUNTS.each_ref().map(|c| c.load(Relaxed));
    println!("fetched: {counts:?} in {rounds} rounds");
    let first = usize::from(!direct::in_use());
    assert_eq!(counts[SENDS] as usize, rounds + first);
    assert!(counts[BESIDE] > 0 && whole.from.offset == BELOW as u64);
}

fn loses_nothing_while_it_sends(host: &Host, rounds: usize) {
    const SLOT: usize = 48;
    const BLOCK: usize = 40_000;
    let mut heap = Heap::new(host);
    heap.send("the whole heap");
    let (mut own, mut sends): ([(usize, usize); 2], usize) = ([(0, 0); 2], 0);
    for round in 0..rounds {
        let left = AtomicUsize::new(THREADS);
        let whole = RwLock::new(());
        let before = own;
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                let (left, whole) = (&left, &whole);
                scope.spawn(move || {
                    let mut dice = Dice(0x9E37_79B9_7F4A_7C15 ^ ((round * THREADS + thread + 1) as u64) << 32);
                    for k in 0..3_000 {
                        turns::of_a_replay(dice.below(2) as u32);
                        let (base, step) = if dice.below(12) == 0 { (LEN / 2, BLOCK) } else { (0, SLOT) };
                        let from = base + step * (THREADS * dice.below(LEN / 2 / step / THREADS) + thread);
                        let value = dice.below(256) as u8;
                        let _whole = whole.read();
                        title(from, from + step).iter_mut().enumerate().for_each(|(n, byte)| *byte = value ^ n as u8);
                        fed_heap::written(START + from, step, EVERY[k % EVENTS]);
                    }
                    left.fetch_sub(1, SeqCst);
                });
            }
            let mut since = 0;
            while left.load(SeqCst) > 0 || since < 4 {
                if since == 3 {
                    own = [(100_000 + 4 * round, 140_004), (LEN - 300_000, LEN - 200_000 + 4 * round)];
                    let _between_two = whole.write();
                    cards_own(&own.map(|(from, to)| (START + from, START + to)));
                }
                let number = sent(compute_list(), COMPUTE, "while the title writes");
                if since == 3 {
                    landed(number, "the copies the card's own work waits for");
                    own.iter().for_each(|&(from, to)| heap.written_by_the_card(from, to, 0xC0 | round as u8));
                }
                since += 1;
            }
            sends += since;
        });
        before.iter().for_each(|&(from, to)| fed_heap::written(START + from, to - from, Event::Flip));
        heap.send(&format!("round {round}"));
        let seen = heap.on_the_card();
        let expected = |at: usize| {
            let is_the_cards = own.iter().any(|&(from, to)| (from..to).contains(&at));
            if is_the_cards { 0xC0 | round as u8 } else { title(at, at + 1)[0] }
        };
        let wrong = (0..LEN).find(|&at| seen[at] != expected(at));
        assert_eq!(wrong.map(|at| (at, seen[at], expected(at))), None, "round {round}: the first byte that differs");
    }
    println!("fetched: {:?} in {sends} submissions", COUNTS.each_ref().map(|c| c.load(Relaxed)));
}

struct Stops<'a>(&'a AtomicBool);

impl Drop for Stops<'_> {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
    }
}

fn written_without_a_stop(base: usize, told: bool, meanwhile: impl FnOnce(&AtomicUsize)) -> usize {
    const WRITERS: usize = 3;
    const PAGE: usize = 4096;
    const IN_A_PAGE: [usize; 3] = [0, 1_340, PAGE - 4];
    let (stop, lost) = (AtomicBool::new(false), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for writer in 0..WRITERS {
            let (stop, lost) = (&stop, &lost);
            scope.spawn(move || {
                let places =
                    (writer..LEN / PAGE).step_by(WRITERS).flat_map(|k| IN_A_PAGE.map(|at| base + k * PAGE + at));
                let word = |at: usize| unsafe { &*(at as *const AtomicU32) };
                let mut held: Vec<(usize, u32)> = places.map(|at| (at, word(at).load(Relaxed))).collect();
                for turn in 1.. {
                    let last = stop.load(SeqCst);
                    let tells = told && (last || turn % 8 == 0);
                    let mut gone = 0;
                    for (at, value) in &mut held {
                        gone += usize::from(word(*at).load(Relaxed) != *value);
                        *value = value.wrapping_add(0x0101_0101);
                        word(*at).store(*value, Relaxed);
                        if tells {
                            fed_heap::written(*at, 4, Event::WriteBack);
                        }
                    }
                    if last {
                        gone += held.iter().filter(|(at, value)| word(*at).load(Relaxed) != *value).count();
                    }
                    if gone > 0 {
                        lost.fetch_add(gone, Relaxed);
                    }
                    if last {
                        break;
                    }
                }
            });
        }
        let _stops = Stops(&stop);
        meanwhile(&lost);
    });
    lost.into_inner()
}

fn loses_no_write_while_it_opens_and_fetches(host: &Host, rounds: usize) {
    const TIMES: usize = 40;
    shown();
    let mut heap = None;
    for round in 0..rounds {
        let what = format!("round {round}");
        if round == rounds / 2 {
            assert!(source().is_some_and(|source| lock(&source.beside).capacity() < 4 * 3 * LEN / 4096));
            cards_own(&[]);
        }
        let lost = written_without_a_stop(START, true, |_| {
            for _ in 0..TIMES {
                heap.get_or_insert_with(|| Heap::opened(host));
                let again = title_memory::opened_for_the_card(START as u64, LEN as u64).expect("opened to the card");
                landed(sent(compute_list(), COMPUTE, &what), &what);
                assert!(source().is_some() && again.offset == BELOW as u64);
            }
        });
        assert_eq!(lost, 0, "{what}: writes lost in the title's memory");
        let heap = heap.as_ref().expect("the heap");
        heap.send(&what);
        let seen = heap.on_the_card();
        let wrong = (0..LEN).find(|&at| seen[at] != title(at, at + 1)[0]);
        assert_eq!(wrong.map(|at| (at, seen[at], title(at, at + 1)[0])), None, "{what}: the first byte that differs");
    }
    let other = unsafe { VirtualAlloc(std::ptr::null(), LEN, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    assert_ne!(other, 0);
    let section = source().expect("the title's memory opened to the card").from.section;
    let ways: [(&str, usize, &dyn Fn() -> bool); 2] = [
        ("by its address", other, &|| direct_reads::placed(other, LEN).is_ok()),
        ("by the address of a second view", START, &|| opened_late(section, BELOW + LEN)),
    ];
    println!("fetched: {} openings of memory opened before the title had it, no write lost", 1 + rounds * TIMES);
    for (way, base, opens) in ways {
        let mut opened = 0;
        let lost = written_without_a_stop(base, false, |lost| {
            while opened < 400 && lost.load(Relaxed) == 0 && opens() {
                opened += 1;
            }
        });
        println!("fetched: {way}, while the title writes, {lost} writes lost in {opened} openings");
        assert!(opened == 0 || lost > 0, "the judge sees the writes that an opening {way} loses");
    }
}

fn asked_of(cards: &str) {
    unsafe { std::env::set_var(SWITCH, cards) };
}

#[test]
fn only_where_the_processor_cannot_write_the_card_unless_all_are_asked_for() {
    let of = |value| [false, true].map(|mapped| asked(value, mapped));
    assert_eq!(of(Some("all")), [true, true]);
    assert_eq!(of(Some(" 1 ")), [true, false]);
    assert_eq!(of(Some("0")), [false, false]);
    assert_eq!([None, Some("")].map(of), [[WHERE_NOT_MAPPED, false]; 2]);
}

#[test]
fn the_card_holds_what_the_title_announced_and_what_it_wrote_itself() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "the_card_holds_what_the_title_announced_and_what_it_wrote_itself",
            true,
        );
    }
    asked_of("all");
    holds_what_was_announced(host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE"]), 40);
}

#[test]
fn nothing_the_title_writes_while_its_heap_is_opened_and_fetched_is_lost() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "nothing_the_title_writes_while_its_heap_is_opened_and_fetched_is_lost",
            true,
        );
    }
    asked_of("all");
    loses_no_write_while_it_opens_and_fetches(host_that_says_what_is_wrong(&["COROQ_ASYNC_COMPUTE"]), 8);
}

#[test]
fn what_the_title_writes_over_in_place_goes_up_as_it_was_announced() {
    const NAME: &str = "what_the_title_writes_over_in_place_goes_up_as_it_was_announced";
    if !is_the_child() {
        for upload_heaps in ["", "none"] {
            let output = a_process_for(module_path!(), NAME, true).env("COROQ_GPU_UPLOAD_HEAPS", upload_heaps).output();
            let output = output.expect("the test in a process of its own");
            let [said, wrong] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{upload_heaps:?}: {said}\n{wrong}");
        }
        return;
    }
    asked_of("all");
    let mut heap = Heap::new(host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE"]));
    heap.send("the whole heap");
    for event in EVERY {
        for len in [48, 3_000, 200_000] {
            let from = 400_000 * (event as usize + 1) + len;
            title(from, from + len).fill(1);
            fed_heap::written(START + from, len, event);
            title(from, from + len).fill(2);
            heap.expected[from..from + len].fill(if written_over(event) { 1 } else { 2 });
        }
    }
    heap.send("announced, then written over");
    assert!(heap.on_the_card() == heap.expected);
}

#[test]
fn pages_the_title_writes_on_the_card_are_never_fetched_over() {
    use crate::memory::fed_heap::frame_pages;
    const NAME: &str = "pages_the_title_writes_on_the_card_are_never_fetched_over";
    const PAGES: (usize, usize) = (2 << 20, (2 << 20) + 6 * (128 << 10));
    const ASKED: [(&str, &str); 3] =
        [(SWITCH, "all"), ("COROQ_FRAME_PAGES_IN_CARD", "1"), ("COROQ_SHARED_MEMORY_IN_PLACE", "1")];
    if !is_the_child() {
        let output = a_process_for(module_path!(), NAME, true).envs(ASKED).output().expect("a process of its own");
        let [said, wrong] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
        assert!(output.status.success() && said.contains("1 passed"), "{said}\n{wrong}");
        return;
    }
    let mut heap = Heap::new(host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE"]));
    assert!(source().is_some() && direct::in_use());
    let (first, end) = PAGES;
    let hand_over = || frame_pages::hand_over(START + first, end - first);
    fed_heap::written(START + end - 64, 128, Event::WriteBack);
    assert!(waiting(first, end) && !waiting(0, first) && hand_over().is_none(), "a fetch into them is still to come");
    heap.send("what was announced there before");
    assert!(crate::host::idle() && !waiting(first, end));
    let card = hand_over().expect("the pages are the card's own memory");
    unsafe { std::slice::from_raw_parts_mut(card as *mut u8, end - first) }.fill(0xC3);
    title(first, end).fill(0x11);
    heap.expected[first..end].fill(0xC3);
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    for round in 0..6 {
        let mut ranges = vec![(first - 2_000, first), (end, end + 2_000), (first - 1, first), (end, end + 1)];
        for _ in 0..200 {
            let most = [60, 900, 60_000][dice.below(3)];
            let len = 1 + dice.below(most);
            let below = dice.below(2) == 0;
            let from = if below { dice.below(first - len) } else { end + dice.below(LEN - end - len) };
            ranges.push((from, from + len));
        }
        for &(from, to) in &ranges {
            title(from, to).fill(dice.below(256) as u8);
        }
        announced_by_threads(&ranges);
        heap.send(&format!("round {round}"));
        for (from, to) in ranges {
            heap.expected[from..to].copy_from_slice(title(from, to));
        }
        assert!(heap.on_the_card() == heap.expected, "round {round}");
    }
    assert!(COUNTS[RANGES].load(Relaxed) > 0 && !frame_pages::repaired());
}

#[test]
fn what_the_title_changes_under_the_cards_copy_is_told() {
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_the_title_changes_under_the_cards_copy_is_told", true);
    }
    asked_of("all");
    let switches = ["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_HEAP_FETCHED_WATCH"];
    let host = host_that_says_what_is_wrong(&switches);
    let mut heap = Heap::new(host);
    heap.send("the whole heap");
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    host.hold_copies(&gate, 1);
    host.hold_scatter(&gate, 1);
    for (from, to) in [(1_000, 4_000), (500_000, 700_000)] {
        title(from, to).fill(1);
        fed_heap::written(START + from, to - from, Event::WriteBack);
        heap.expected[from..to].fill(1);
    }
    let held = sent(compute_list(), COMPUTE, "announced, then held");
    assert_eq!(watched::told().as_flattened().iter().sum::<u64>(), 0, "nothing changed yet");
    title(4_100, 5_000).fill(2);
    for (from, to) in [(2_000, 2_500), (699_000, 700_000)] {
        title(from, to).fill(2);
        heap.expected[from..to].fill(2);
    }
    let (since, mut under_way) = (Instant::now(), 0);
    while under_way < 1_500 {
        assert!(since.elapsed() < Duration::from_secs(20), "{under_way} bytes told");
        std::thread::sleep(Duration::from_millis(1));
        let [taken, now, ending] = watched::told();
        assert_eq!([taken, ending], [taken.map(|_| 0); 2]);
        assert_eq!(now.iter().sum::<u64>(), now[Event::WriteBack as usize]);
        under_way += now[Event::WriteBack as usize];
    }
    assert_eq!(under_way, 1_500);
    unsafe { gate.Signal(1) }.expect("the copies let go");
    landed(held, "announced, then held");
    assert!(heap.on_the_card() == heap.expected, "the card took what stood there as it copied");
    title(1_000, 1_500).fill(3);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(watched::told().as_flattened().iter().sum::<u64>(), 0, "the copy is over");
}

#[test]
fn the_titles_fence_is_written_after_the_cards_copies() {
    use crate::device::{fence, object::This};
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_titles_fence_is_written_after_the_cards_copies", true);
    }
    asked_of("all");
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE"]);
    let mut heap = Heap::new(host);
    heap.send("the whole heap");
    let [looked_at, waits, _, given_up] = crate::host::fences_after_copies();
    assert!(looked_at > 0 && [waits, given_up] == [0; 2], "{looked_at} looks, {waits} waits, {given_up} given up");
    let mut end: This = std::ptr::null();
    assert_eq!(fence::create(std::ptr::null(), 0, 0, &fence::FENCE_INTERFACES[0], &mut end), 0);
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    host.hold_copies(&gate, 1);
    host.hold_scatter(&gate, 1);
    title(1_000, 4_000).fill(1);
    fed_heap::written(START + 1_000, 3_000, Event::WriteBack);
    heap.expected[1_000..4_000].fill(1);
    let held = sent(compute_list(), COMPUTE, "announced, then held");
    let copies = host.copies_sent();
    assert!(crate::host::late_signal(end, 1), "the title's fence stands behind the submission");
    std::thread::sleep(Duration::from_millis(50));
    assert!(!host.copies_over(copies) && fence::value(end) == 0, "neither the copies nor the fence");
    std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(Duration::from_millis(30));
            unsafe { gate.Signal(1) }.expect("the copies let go");
        });
        host.after_copies([copies].into_iter());
        assert!(host.copies_over(copies), "it waited for them");
    });
    landed(held, "announced, then held");
    let since = Instant::now();
    while fence::value(end) < 1 {
        assert!(since.elapsed() < Duration::from_secs(20), "the title's fence was never written");
        std::thread::sleep(Duration::from_millis(1));
    }
    let [looked_at, waits, waited_us, given_up] = crate::host::fences_after_copies();
    assert!(looked_at >= 2 && waits == 1 && waited_us > 0 && given_up == 0);
    assert!(heap.on_the_card() == heap.expected);
}

#[test]
fn a_heap_the_title_maps_again_is_copied_by_the_processor() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_heap_the_title_maps_again_is_copied_by_the_processor", true);
    }
    asked_of("all");
    let mut heap = Heap::new(host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE"]));
    let opened = source().expect("the title's memory opened to the card");
    let mut wrote = |from: usize, to: usize, value: u8| {
        title(from, to).fill(value);
        fed_heap::written(START + from, to - from, Event::WriteBack);
        heap.expected[from..to].fill(value);
    };
    wrote(100, 900, 1);
    let (section, offset) = (opened.from.section, opened.from.offset);
    title_pages::title_memory_view(START + (1 << 20), GRAIN, section, offset + (1 << 20));
    title_pages::title_memory_view(START - GRAIN, GRAIN, section + 1, 0);
    title_pages::title_memory_view(START + LEN, GRAIN, section + 1, 0);
    assert!(!MOVED.load(SeqCst), "the same memory at the same place, or memory beside the heap");
    title_pages::title_memory_view(START + (1 << 20), GRAIN, section + 1, 0);
    assert!(MOVED.load(SeqCst));
    wrote(700, 5_000, 2);
    wrote((1 << 20) + 5, (1 << 20) + 90_000, 3);
    cards_own(&[]);
    heap.send("after the title mapped other memory");
    assert!(heap.on_the_card() == heap.expected);
    assert_eq!(COUNTS[SENDS].load(Relaxed), 0, "none of it was copied from the title's memory by the card");
}

#[test]
fn a_piece_that_takes_the_number_of_the_heaps_memory_is_not_the_heaps() {
    const NAME: &str = "a_piece_that_takes_the_number_of_the_heaps_memory_is_not_the_heaps";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    asked_of("all");
    let mut heap = Heap::new(host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE"]));
    let opened = source().expect("the title's memory opened to the card");
    let (section, offset) = (opened.from.section, opened.from.offset);
    let mapped_again = || title_pages::title_memory_view(START + (1 << 20), GRAIN, section, offset + (1 << 20));
    mapped_again();
    assert!(!MOVED.load(SeqCst), "the same memory at the same place");
    early::given_to_another_piece(section, LEN);
    mapped_again();
    assert!(MOVED.load(SeqCst), "another piece under the same number, at the same place");
    title(700, 5_000).fill(2);
    fed_heap::written(START + 700, 4_300, Event::WriteBack);
    heap.expected[700..5_000].fill(2);
    cards_own(&[]);
    heap.send("after another piece took the number");
    assert!(heap.on_the_card() == heap.expected);
    assert_eq!(COUNTS[SENDS].load(Relaxed), 0, "none of it was copied from the memory opened before");
}

#[test]
fn cards_the_processor_cannot_write_copy_the_heap_themselves() {
    use crate::host::card_as::{self, tests as cards};
    const NAME: &str = "cards_the_processor_cannot_write_copy_the_heap_themselves";
    if !cards::is_the_child() {
        let some =
            cards::that_are(|card| ["rtx2060", "rtx4060", "rx6600", "a750", "b580", "780m"].contains(&card.word));
        assert_eq!(some.len(), 6);
        for some in some.chunks(3) {
            cards::of_cards(some, module_path!(), NAME, &[(SWITCH, "1")]);
            for asked in ["", "1"] {
                cards::of_cards(some, module_path!(), NAME, &[(SWITCH, asked), ("COROQ_GPU_UPLOAD_HEAPS", "none")]);
            }
            cards::of_cards(some, module_path!(), NAME, &[(SWITCH, "all")]);
        }
        return;
    }
    let host = host_that_says_what_is_wrong(&["COROQ_ASYNC_COMPUTE"]);
    let word = card_as::sheet().expect("a card").word;
    let (mapped, asked) = (direct::wanted(), switch().unwrap_or_default());
    assert_eq!(wanted(), asked == "all" || !mapped && (asked == "1" || WHERE_NOT_MAPPED), "{word}, {asked:?}");
    if wanted() {
        holds_what_was_announced(host, 6);
        assert_eq!(direct::in_use(), mapped, "{word}");
    }
}

fn by_the_driver(told: &'static str) -> [(&'static str, &'static str); 4] {
    [
        ("COROQ_GPU_UPLOAD_HEAPS", "none"),
        ("COROQ_HEAP_BY_DRIVER", "1"),
        ("COROQ_TABLES_BY_DRIVER", if told.contains(',') { "" } else { "0" }),
        ("COROQ_TEST_HEAP_BY_DRIVER", told),
    ]
}

#[test]
fn a_heap_the_driver_put_on_the_card_is_fetched_only_when_all_are() {
    use crate::host::card_as::tests as cards;
    use crate::host::gpu_upload::by_driver;
    const NAME: &str = "a_heap_the_driver_put_on_the_card_is_fetched_only_when_all_are";
    if !cards::is_the_child() {
        for (word, told) in [
            ("rtx2060", "none card 214 210 window"),
            ("rx6600", "card none 0 0 ordinary"),
            ("rtx2060", "none pc 214 210 copies"),
            ("rtx2060", "none card 420 400 window,window"),
            ("rtx2060", "none card 224 192 window,copies"),
        ] {
            let card = cards::that_are(|card| card.word == word);
            for asked in ["1", "all"] {
                let set = [by_the_driver(told).as_slice(), &[(SWITCH, asked)]].concat();
                for (sheet, said) in cards::of_cards(&card, module_path!(), NAME, &set) {
                    let (_, ways) = said.split_once("by the driver: ").expect("the ways taken");
                    println!("{}, {told}, {SWITCH}={asked}: {}", sheet.word, ways.lines().next().unwrap_or_default());
                }
            }
        }
        return;
    }
    let host = host_that_says_what_is_wrong(&["COROQ_ASYNC_COMPUTE"]);
    let told = std::env::var("COROQ_TEST_HEAP_BY_DRIVER").expect("what the driver does");
    let (placed, all) = (by_driver::chosen(), switch().as_deref() == Some("all"));
    println!("by the driver: {placed}, fetched by the card: {}", wanted());
    assert_eq!([placed, direct::wanted(), wanted()], [!told.ends_with("copies"), placed, all || !placed]);
    assert_eq!(by_driver::tables::in_window(), told.contains("window,"), "the constants and the tables come first");
    if wanted() {
        holds_what_was_announced(host, 6);
        assert_eq!(direct::in_use(), placed);
    }
}

#[test]
fn announcements_that_change_ways_while_submissions_run_lose_nothing() {
    use crate::host::card_as::tests as cards;
    const NAME: &str = "announcements_that_change_ways_while_submissions_run_lose_nothing";
    if !cards::is_the_child() {
        let [offered, placed] =
            [&["rtx2060", "rtx4060"][..], &["rx6600"]].map(|words| cards::that_are(|card| words.contains(&card.word)));
        assert_eq!([offered.len(), placed.len()], [2, 1]);
        for turns in ["COROQ_HEAP_FETCHED:1f", ""] {
            let asked = [(SWITCH, "all"), ("COROQ_TURNS", turns)];
            let by_the_driver = [by_the_driver("card none 0 0 ordinary").as_slice(), &asked].concat();
            for (some, set) in [(&offered, &asked[..]), (&placed, &by_the_driver)] {
                for (sheet, said) in cards::of_cards(some, module_path!(), NAME, set) {
                    said.lines()
                        .filter(|line| line.contains("fetched:"))
                        .for_each(|line| println!("{} {turns} {line}", sheet.word));
                }
            }
        }
        return;
    }
    let host = host_that_says_what_is_wrong(&["COROQ_ASYNC_COMPUTE"]);
    loses_nothing_while_it_sends(host, 12);
    println!("fetched: beside what the processor {}", if direct::in_use() { "writes in place" } else { "queues" });
}

#[test]
#[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
fn the_card_holds_what_the_title_announced_on_a_card_of_this_pc() {
    asked_of("all");
    unsafe { std::env::set_var("COROQ_ASYNC_COMPUTE", "1") };
    holds_what_was_announced(crate::host::host().expect("a card"), 40);
}

#[test]
#[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
fn nothing_the_title_writes_is_lost_on_a_card_of_this_pc() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "nothing_the_title_writes_is_lost_on_a_card_of_this_pc", false);
    }
    asked_of("all");
    unsafe { std::env::set_var("COROQ_ASYNC_COMPUTE", "1") };
    loses_no_write_while_it_opens_and_fetches(crate::host::host().expect("a card"), 8);
}

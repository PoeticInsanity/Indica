// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64};

use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

use super::*;
use crate::host::compute_queue::behind::{self, tally};
use crate::host::late_open;
use crate::submission::draw::title_for_test::in_a_process_with;

type Calls = ID3D12CommandQueue_Vtbl;

static REAL: OnceLock<Calls> = OnceLock::new();
static SENT: AtomicU64 = AtomicU64::new(0);

unsafe extern "system" fn execute(this: *mut c_void, count: u32, lists: *const *mut c_void) {
    SENT.fetch_add(u64::from(count), Relaxed);
    unsafe { (REAL.get().expect("the queues' own calls").ExecuteCommandLists)(this, count, lists) }
}

fn count_the_lists_sent(device: &ID3D12Device) {
    unsafe {
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
        let calls: *mut Calls = *queue.as_raw().cast::<*mut Calls>();
        assert!(REAL.set(calls.read()).is_ok());
        let mut was = 0;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<Calls>(), PAGE_READWRITE, &mut was), 0);
        (*calls).ExecuteCommandLists = execute;
        assert_ne!(VirtualProtect(calls.cast(), size_of::<Calls>(), was, &mut was), 0);
    }
}

fn behind(on: bool) {
    *behind::FORCED.lock().unwrap() = Some(on);
}

fn went() -> u64 {
    tally::for_test()[tally::WENT]
}

fn kept_open() -> usize {
    behind::kept_open_for_test().load(Relaxed)
}

fn turned(resource: This, layout: [u32; 2]) -> TextureEntry {
    let access = layout.map(|layout| match layout {
        7 => 0x800,
        8 => 0x400,
        _ => ACCESS_COMMON,
    });
    entry(resource, layout, access)
}

fn a_fence() -> This {
    let mut fence: This = std::ptr::null();
    let made = crate::device::fence::create(std::ptr::null(), 0, 0, &crate::device::fence::FENCE_INTERFACES[0], &mut fence);
    assert!(made == S_OK && !fence.is_null());
    fence
}

struct Copies {
    host: &'static crate::host::Host,
    card: Card,
    textures: [This; 4],
}

impl Copies {
    fn new(switches: &[&str]) -> Self {
        let host = host_that_says_what_is_wrong(switches);
        late_open::FORCED.set(Some(true));
        count_the_lists_sent(&host.device);
        Copies { host, card: Card::new(host), textures: [(); 4].map(|()| texture(R32_UINT, UNORDERED, 0)) }
    }

    fn fills(&self, n: usize, word: u32) {
        let texture = resource::host_side(self.textures[n]).expect("a host texture").0;
        self.card.filled_in(self.host, (&texture.texture, 0), D3D12_RESOURCE_STATE_COMMON, word);
    }

    fn holds(&self, n: usize, word: u32) -> bool {
        let texture = resource::host_side(self.textures[n]).expect("a host texture").0;
        every_word(&self.card.read_in(self.host, (&texture.texture, 0), D3D12_RESOURCE_STATE_COMMON), word)
    }

    fn copy_and_barriers(&self, lists: &mut Frames) -> [This; 2] {
        let [a, b, ..] = self.textures;
        let copy = lists.record(|list| {
            moves(list, &[turned(a, [0, 7]), turned(b, [0, 8])]);
            copy_resource(list, b, a);
        });
        [copy, lists.record(|list| moves(list, &[turned(a, [7, 0]), turned(b, [8, 0])]))]
    }

    fn three_copies_in_eight_lists(&self, lists: &mut Frames) -> [This; 8] {
        let [a, b, c, d] = self.textures;
        let mut record = |changes: &[TextureEntry], copy: Option<[This; 2]>| {
            lists.record(|list| {
                if !changes.is_empty() {
                    moves(list, changes);
                }
                if let Some([to, from]) = copy {
                    copy_resource(list, to, from);
                }
            })
        };
        [
            record(&[turned(a, [0, 7]), turned(b, [0, 8])], Some([b, a])),
            record(&[turned(a, [7, 0]), turned(b, [8, 7]), turned(c, [0, 8])], None),
            record(&[], Some([c, b])),
            record(&[turned(a, [0, 8]), turned(b, [7, 0])], None),
            record(&[turned(a, [8, 0]), turned(c, [8, 7]), turned(d, [0, 8])], None),
            record(&[], None),
            record(&[], Some([d, c])),
            record(&[turned(c, [7, 0]), turned(d, [8, 0])], None),
        ]
    }
}

const IN_PACKETS: [(&str, &str); 3] = [("COROQ_CARD_TIMES", "0"), ("COROQ_D3D12_DRED", "0"), ("COROQ_GPU_MARKERS", "0")];

#[test]
fn barriers_alone_go_at_the_end_of_the_list_sent_before_them() {
    const NAME: &str = "barriers_alone_go_at_the_end_of_the_list_sent_before_them";
    const ROUNDS: u32 = 24;
    if !is_the_child() {
        for (timed, named) in [("0", "0"), ("1", "0"), ("0", "1")] {
            let more = [("COROQ_CARD_TIMES", timed), ("COROQ_PASS_NAMES", named), ("COROQ_FOLD_BARRIERS", "0")];
            in_a_process_with(module_path!(), NAME, true, &[&IN_PACKETS[..], &more].concat());
        }
        return;
    }
    let timed = std::env::var("COROQ_CARD_TIMES").is_ok_and(|timed| timed == "1");
    let named = std::env::var("COROQ_PASS_NAMES").is_ok_and(|named| named == "1");
    let copies = Copies::new(&["COROQ_D3D12_DEBUG"]);
    let queue = TitleQueue::new(GRAPHICS_KIND);
    let mut lists = Frames::new(GRAPHICS_KIND, 24);
    let sent = [false, true].map(|on| {
        behind(on);
        let (before, opened, mut sent) = (went(), late_open::opened_for_test(), 0);
        for round in 1..=ROUNDS {
            let word = round << 8 | u32::from(on);
            copies.fills(0, word);
            let lists = copies.three_copies_in_eight_lists(&mut lists);
            let from = SENT.load(Relaxed);
            queue.execute(&lists);
            landed(crate::host::started(), "copies, and barriers between them");
            sent += SENT.load(Relaxed) - from;
            assert!((1..4).all(|n| copies.holds(n, word)), "round {round}, behind {on}");
            assert_eq!(kept_open(), 0);
        }
        let never = late_open::opened_for_test()[2] - opened[2];
        println!("timed {timed}, behind {on}: {sent} lists sent, {} went behind, {never} never opened", went() - before);
        assert_eq!(went() - before, if on && !timed { 4 * u64::from(ROUNDS) } else { 0 });
        sent
    });
    let [begun, ended] = crate::diag::card_time::named::TURNED.each_ref().map(|turned| turned.load(Relaxed));
    println!("timed {timed}, named {named}: {begun} names begun, {ended} ended");
    assert_eq!((begun > 0, ended), (named, begun), "each name that begins ends");
    let fewer = if timed { 0 } else { 4 * u64::from(ROUNDS) };
    assert_eq!(sent[0] - sent[1], fewer, "a list less for each that holds barriers alone: {sent:?}");
}

#[test]
fn barriers_keep_a_list_of_their_own_where_something_may_wait_between() {
    const NAME: &str = "barriers_keep_a_list_of_their_own_where_something_may_wait_between";
    const ROUNDS: u32 = 6;
    static SIGN: AtomicU32 = AtomicU32::new(0);
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &IN_PACKETS);
    }
    let copies = Copies::new(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_QUEUE_WAIT_GPU"]);
    assert!(crate::host::compute_queue::asynchronous());
    behind(true);
    let [graphics, compute] = [GRAPHICS_KIND, COMPUTE_KIND].map(TitleQueue::new);
    let [mut lists, mut others] = [GRAPHICS_KIND, COMPUTE_KIND].map(|kind| Frames::new(kind, 12));
    let fence = a_fence();
    let waits = lists.record(|list| wait_value64(list, SIGN.as_ptr() as u64, ALWAYS, 0, 0));
    graphics.execute(&[waits]);
    let mut word = 0;
    let mut round = |what: &str, goes: u64, why: Option<usize>, sends: &mut dyn FnMut(u32)| {
        for _ in 0..ROUNDS {
            word += 1;
            copies.fills(0, word);
            let before = tally::for_test();
            sends(word);
            landed(crate::host::started(), what);
            let after = tally::for_test();
            assert_eq!(after[tally::WENT] - before[tally::WENT], goes, "{what}");
            assert!(why.is_none_or(|why| after[why] > before[why]), "{what}: {before:?} then {after:?}");
            assert!(copies.holds(1, word), "{what}");
        }
    };
    round("a fence between them", 0, Some(tally::NONE_BEFORE), &mut |word| {
        let [copy, barriers] = copies.copy_and_barriers(&mut lists);
        graphics.execute(&[copy]);
        graphics.signal(fence, 2 * u64::from(word) - 1);
        graphics.execute(&[barriers]);
        graphics.signal(fence, 2 * u64::from(word));
        reached(fence, 2 * u64::from(word), "a fence between them");
    });
    round("a value a queue may wait for, written between them", 1, None, &mut |word| {
        let [a, b, ..] = copies.textures;
        let copy = lists.record(|list| {
            moves(list, &[turned(a, [0, 7]), turned(b, [0, 8])]);
            copy_resource(list, b, a);
            write32(list, SIGN.as_ptr() as u64, word, 0, 0);
        });
        let ended = unsafe { &(*copy.cast::<List>()).earlier };
        assert!(ended.len() == 1 && ended[0].host.ends_at_write() && !ended[0].host.list.takes_more_for_test());
        assert!(host_list(copy).expect("a host list").list.takes_more_for_test(), "what comes after the write goes on");
        let barriers = lists.record(|list| moves(list, &[turned(a, [7, 0]), turned(b, [8, 0])]));
        graphics.execute(&[copy, barriers]);
    });
    assert_eq!(SIGN.load(std::sync::atomic::Ordering::Acquire), 2 * ROUNDS);
    round("a list closed already", 0, Some(tally::CLOSED_BEFORE), &mut |_| {
        behind::kept_open_for_test().fetch_add(behind::MOST, Relaxed);
        let [copy, barriers] = copies.copy_and_barriers(&mut lists);
        behind::kept_open_for_test().fetch_sub(behind::MOST, Relaxed);
        graphics.execute(&[copy, barriers]);
    });
    round("the queue for compute", 0, None, &mut |_| {
        let [copy, barriers] = copies.copy_and_barriers(&mut others);
        assert!(on_compute(copy) && on_compute(barriers));
        compute.execute(&[copy, barriers]);
    });
    let before = went();
    let [copy, barriers] = copies.copy_and_barriers(&mut lists);
    graphics.execute(&[copy, barriers, copy, barriers]);
    let said = said_of(crate::host::started(), "lists named twice, which the driver refuses");
    assert!(said.iter().all(|said| said.contains("past previous executions of the command list")), "{said:?}");
    assert_eq!((went() - before, kept_open()), (0, 0), "lists named twice");
}

#[test]
fn barriers_behind_a_list_that_is_given_up_still_go() {
    const NAME: &str = "barriers_behind_a_list_that_is_given_up_still_go";
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &IN_PACKETS);
    }
    let copies = Copies::new(&["COROQ_D3D12_DEBUG"]);
    behind(true);
    let queue = TitleQueue::new(GRAPHICS_KIND);
    let mut lists = Frames::new(GRAPHICS_KIND, 8);
    let [a, b, c, d] = copies.textures;
    for word in 1..=4 {
        copies.fills(0, word);
        let given_up = lists.record(|list| {
            moves(list, &[turned(c, [0, 7]), turned(d, [0, 8])]);
            copy_resource(list, d, c);
            moves(list, &[turned(c, [7, 0]), turned(d, [8, 0])]);
        });
        host_list(given_up).expect("a host list").list.refuses_to_close_for_test();
        let barriers = lists.record(|list| moves(list, &[turned(a, [0, 7]), turned(b, [0, 8])]));
        let copy = lists.record(|list| copy_resource(list, b, a));
        let last = lists.record(|list| moves(list, &[turned(a, [7, 0]), turned(b, [8, 0])]));
        let before = went();
        queue.execute(&[given_up, barriers, copy, last]);
        landed(crate::host::started(), "a list given up, and what goes on after it");
        assert_eq!(went() - before, 2);
        assert!(copies.holds(1, word));
    }
    assert_eq!(kept_open(), 0);
}

#[test]
fn lists_kept_open_by_several_threads_are_closed_whether_they_are_sent_or_not() {
    const NAME: &str = "lists_kept_open_by_several_threads_are_closed_whether_they_are_sent_or_not";
    const THREADS: usize = 4;
    const PAIRS: usize = 20;
    const FRAMES: u32 = 60;
    static MARKS: [[AtomicU32; PAIRS]; THREADS] = [const { [const { AtomicU32::new(0) }; PAIRS] }; THREADS];
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &IN_PACKETS);
    }
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        told(why);
        std::process::exit(101);
    }));
    let _host = Copies::new(&["COROQ_D3D12_DEBUG"]);
    behind(true);
    let queue = TitleQueue::new(GRAPHICS_KIND);
    let own: Vec<[usize; 2]> = MARKS.iter().map(|_| [(); 2].map(|()| texture(R32_UINT, UNORDERED, 0) as usize)).collect();
    let step = std::sync::Barrier::new(THREADS + 1);
    let frames: [Mutex<Vec<usize>>; THREADS] = std::array::from_fn(|_| Mutex::default());
    std::thread::scope(|scope| {
        for ((marks, own), frames) in MARKS.iter().zip(&own).zip(&frames) {
            let step = &step;
            scope.spawn(move || {
                late_open::FORCED.set(Some(true));
                let [from, to] = own.map(|texture| texture as This);
                let mut lists = Frames::new(GRAPHICS_KIND, 3 * (2 * PAIRS + 1));
                for frame in 1..=FRAMES {
                    let mut recorded = Vec::new();
                    for (n, mark) in marks.iter().enumerate() {
                        recorded.push(lists.record(|list| {
                            moves(list, &[turned(from, [0, 7]), turned(to, [0, 8])]);
                            (0..if n % 5 == 0 { 300 } else { 1 }).for_each(|_| copy_resource(list, to, from));
                            write32(list, mark.as_ptr() as u64, frame, 0, 0);
                        }) as usize);
                        recorded.push(lists.record(|list| moves(list, &[turned(from, [7, 0]), turned(to, [8, 0])])) as usize);
                    }
                    lists.record(|list| copy_resource(list, to, from));
                    *frames.lock().unwrap() = recorded;
                    step.wait();
                    step.wait();
                }
                lists.lists.iter().for_each(|&list| assert_eq!(reset(list, lists.allocator, std::ptr::null()), S_OK));
            });
        }
        for frame in 1..=FRAMES {
            step.wait();
            let of_a_thread = |frame: &Mutex<Vec<usize>>| std::mem::take(&mut *frame.lock().unwrap());
            queue.execute(&frames.iter().flat_map(of_a_thread).map(|list| list as This).collect::<Vec<_>>());
            step.wait();
            if frame % 3 == 0 {
                landed(crate::host::started(), "a frame of lists");
                assert!(MARKS.iter().flatten().all(|mark| mark.load(std::sync::atomic::Ordering::Acquire) >= frame));
            }
        }
    });
    landed(crate::host::started(), "the last frame");
    let told = tally::for_test();
    let alive = crate::submission::allocators::alive_for_test();
    println!("{told:?}, {alive} allocators alive");
    let pairs = (THREADS * PAIRS) as u64 * u64::from(FRAMES);
    let closed = told[tally::CLOSED_BEFORE];
    assert_eq!(told[tally::WENT] + closed, pairs, "each went behind, or kept its own as every place was taken");
    assert!(told[tally::WENT] > pairs / 2 && told[tally::NO_PLACE] > 0);
    assert_eq!(kept_open(), 0, "those never sent are closed when they are begun again");
    assert!(alive < 4 * (THREADS * PAIRS) as u64, "{alive} allocators");
}

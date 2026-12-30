// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::compute_tests::{host_that_says_what_is_wrong, landed, sent};
use super::*;
use crate::host::HostList;
use crate::host::compute_queue::constant_rows::{self, LONGEST, SWITCH};
use crate::host::middle::Word;
use crate::memory::host_pools::Pool;
use crate::memory::shadow::Shadow;
use crate::submission::barriers::stages::DISPATCHED;
use crate::submission::barriers::{ACCESS_COMMON, GlobalBarrier, SYNC_ALL, sync_wait, title_groups};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
use crate::submission::queue::host_queues::GRAPHICS;

const EVERYTHING: GlobalBarrier = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] };
const BLOCK: usize = 64 << 10;
pub(super) const FIRST: usize = 16;
pub(super) const STEP: usize = 240;
const WORDS: usize = 52;
const REACH: usize = 64;
pub(super) const DIRECT: &str = "COROQ_DEFERRED_RECORD";

pub(super) type View = [u32; REACH];

fn word(nth: usize, at: usize, turn: u32) -> u32 {
    turn << 24 | (nth as u32) << 8 | at as u32
}

pub(super) fn wanted(nth: usize, turn: u32) -> View {
    std::array::from_fn(|at| if at < WORDS { word(nth, at, turn) } else { 0 })
}

pub(super) fn words() -> [Word; 2] {
    let host = crate::host::host().expect("the host");
    let (buffer, data) = host.upload_buffer(Pool::Bind, 256).expect("two words");
    unsafe { data.cast::<[u64; 2]>().write([0, 1]) };
    Word::two_for_test(buffer)
}

pub(super) struct Title {
    pub(super) memory: usize,
    shadow: Arc<Shadow>,
    fed: (ID3D12Resource, *mut u8),
}

pub(super) struct Asked<'a> {
    pub(super) list: &'a HostList,
    pub(super) title: &'a Title,
    fed: usize,
    views: Vec<(ID3D12Resource, u64)>,
}

impl Asked<'_> {
    pub(super) fn writes(&mut self, views: Range<usize>, turn: u32) {
        let (place, bytes) = (FIRST + views.start * STEP, views.len() * STEP);
        assert!(self.fed + bytes <= BLOCK && place + bytes <= BLOCK);
        let words = unsafe { self.title.fed.1.add(self.fed).cast::<u32>() };
        for (n, nth) in views.enumerate() {
            (0..STEP / 4).for_each(|at| unsafe { words.add(n * STEP / 4 + at).write(word(nth, at, turn)) });
        }
        let (to, from, first) = (self.title.shadow.buffer.clone(), self.title.fed.0.clone(), self.fed as u64);
        let at = self.title.shadow.offset((self.title.memory + place) as u64);
        self.fed += bytes;
        self.list.list.notes().next_call(DISPATCHED);
        self.list.list.call(move |l| unsafe { l.CopyBufferRegion(&to, at, &from, first, bytes as u64) });
    }

    pub(super) fn made(&mut self, views: Range<usize>, turn: u32) {
        sync_wait(self.list);
        self.writes(views, turn);
        sync_wait(self.list);
    }

    pub(super) fn copied(&mut self, nth: usize) {
        let address = (self.title.memory + FIRST + nth * STEP) as u64;
        let view = self
            .list
            .card_constants_reaching(&self.title.shadow, address, 4 * WORDS as u64, 4 * REACH as u64)
            .expect("copied on the card");
        self.views.push(view);
    }

    pub(super) fn launch(&mut self, nth: usize) {
        self.copied(nth);
        self.list.list.notes().next_call(DISPATCHED);
        self.list.list.call(|_| {});
    }
}

impl Title {
    pub(super) fn new() -> Title {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        let memory = unsafe { VirtualAlloc(std::ptr::null(), BLOCK, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
        assert!(memory != 0 && crate::memory::regions::take(memory, BLOCK));
        let host = crate::host::host().expect("the host");
        let shadow = crate::memory::shadow::find(memory as u64, BLOCK as u64).expect("the card's records");
        Title { memory, shadow, fed: host.upload_buffer(Pool::Bind, BLOCK as u64).expect("their bytes") }
    }

    pub(super) fn played(&self, what: &str, play: impl FnOnce(&mut Asked)) -> (Vec<View>, [u64; 3]) {
        let host = crate::host::host().expect("the host");
        let mut allocator: This = std::ptr::null();
        assert_eq!(create_allocator(std::ptr::null(), 0, &ALLOCATOR_IIDS[0], &mut allocator), S_OK);
        let mut list: This = std::ptr::null();
        let made = create_list(std::ptr::null(), 0, 0, allocator, std::ptr::null(), &LIST_IIDS[0], &mut list);
        assert!(made == S_OK && !list.is_null());
        let bytes = 4 * REACH as u64;
        let back = host.read_back_buffer(Pool::Bind, BLOCK as u64).expect("a buffer to read");
        constant_rows::counted_for_test();
        let count = with_recording(list, |host, _| {
            let mut asked = Asked { list: host, title: self, fed: 0, views: Vec::new() };
            play(&mut asked);
            host.list7.global_barrier(EVERYTHING);
            for (n, (view, at)) in asked.views.iter().enumerate() {
                let (from, at, to) = (view.clone(), *at, back.clone());
                host.list.call(move |l| unsafe { l.CopyBufferRegion(&to, n as u64 * bytes, &from, at, bytes) });
            }
            asked.views.len()
        })
        .expect("a list that records");
        let counted = constant_rows::counted_for_test();
        landed(sent(list, GRAPHICS, what), what);
        let mut from = std::ptr::null_mut();
        let read = unsafe {
            back.Map(0, None, Some(&mut from)).expect("mapped");
            let read = std::slice::from_raw_parts(from.cast::<View>(), count).to_vec();
            back.Unmap(0, None);
            read
        };
        (read, counted)
    }
}

#[test]
fn constants_the_card_wrote_are_copied_together_for_the_launches_a_title_starts_together() {
    const NAME: &str = "constants_the_card_wrote_are_copied_together_for_the_launches_a_title_starts_together";
    if !is_the_child() {
        for with in [("0", "1"), ("1", "1"), ("1", "0")] {
            in_a_process_with(module_path!(), NAME, true, &[(SWITCH, with.0), (DIRECT, with.1), ("COROQ_CARD_TIMES", "0")]);
        }
        return;
    }
    host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    let is = |name: &str| std::env::var(name).as_deref() == Ok("1");
    let title = Title::new();
    let rows_of = |rows: u64, joined: u64, changed: u64| match (is(SWITCH), is(DIRECT)) {
        (true, true) => [rows, joined, changed],
        (true, false) => [rows + joined, 0, 0],
        (false, _) => [0; 3],
    };
    let rows = |rows: u64, joined: u64| rows_of(rows, joined, 0);
    let of = |views: Range<usize>, turn: u32| views.map(move |nth| wanted(nth, turn));

    let all = |asked: &mut Asked| {
        asked.made(0..42, 1);
        (0..42).for_each(|nth| asked.launch(nth));
    };
    assert_eq!(title.played("launches together", all), (of(0..42, 1).collect(), rows(1, 41)));

    let again = |asked: &mut Asked| {
        asked.made(0..5, 2);
        (0..5).for_each(|nth| asked.launch(nth));
        asked.made(0..5, 3);
        (0..5).for_each(|nth| asked.launch(nth));
    };
    let both: Vec<View> = of(0..5, 2).chain(of(0..5, 3)).collect();
    assert_eq!(title.played("written again behind a wait", again), (both, rows(2, 8)));

    let nothing = |asked: &mut Asked| {
        asked.made(0..6, 4);
        (0..3).for_each(|nth| asked.launch(nth));
        title_groups(asked.list, 0, std::ptr::null());
        (3..6).for_each(|nth| asked.launch(nth));
    };
    let what = "behind a wait of the title that leaves nothing to record";
    assert_eq!(title.played(what, nothing), (of(0..6, 4).collect(), rows(2, 4)));

    let declared = |asked: &mut Asked| {
        asked.made(0..8, 5);
        (0..3).for_each(|nth| asked.launch(nth));
        asked.writes(4..5, 6);
        let at = asked.title.memory + FIRST + 4 * STEP;
        asked.title.shadow.gpu_writes(asked.list, at as u64, STEP as u64);
        (3..8).for_each(|nth| asked.launch(nth));
    };
    let one_later: Vec<View> = (0..8).map(|nth| wanted(nth, if nth == 4 { 6 } else { 5 })).collect();
    assert_eq!(title.played("one written by a launch in between", declared), (one_later, rows_of(2, 6, 1)));

    let declared_before = |asked: &mut Asked, again: bool| {
        let at = asked.title.memory + FIRST + 4 * STEP;
        asked.title.shadow.gpu_writes(asked.list, at as u64, STEP as u64);
        asked.made(0..8, 10);
        (0..3).for_each(|nth| asked.launch(nth));
        if again {
            asked.writes(4..5, 11);
        }
        asked.list.bump_indirect_epoch();
        (3..4).for_each(|nth| asked.launch(nth));
        if !again {
            asked.made(4..5, 11);
        }
        (4..8).for_each(|nth| asked.launch(nth));
    };
    let one_later: Vec<View> = (0..8).map(|nth| wanted(nth, if nth == 4 { 11 } else { 10 })).collect();
    let what = "one written again by a launch, that the list declared once, before the row";
    assert_eq!(title.played(what, |asked| declared_before(asked, true)), (one_later.clone(), rows_of(2, 6, 1)));
    let what = "the same behind a wait of the title";
    assert_eq!(title.played(what, |asked| declared_before(asked, false)), (one_later, rows(2, 6)));

    let elsewhere = |asked: &mut Asked| {
        let at = asked.title.memory + FIRST + 9 * STEP;
        asked.title.shadow.gpu_writes(asked.list, at as u64, STEP as u64);
        asked.made(0..8, 12);
        for nth in 0..8 {
            asked.launch(nth);
            asked.list.bump_indirect_epoch();
        }
    };
    let what = "launches that write elsewhere";
    assert_eq!(title.played(what, elsewhere), (of(0..8, 12).collect(), rows(1, 7)));

    let nothing_between = |asked: &mut Asked| {
        let at = asked.title.memory + FIRST;
        asked.title.shadow.gpu_writes(asked.list, at as u64, 8 * STEP as u64);
        asked.made(0..8, 13);
        (0..8).for_each(|nth| asked.launch(nth));
    };
    let what = "launches that write nothing, of bytes written before the row";
    assert_eq!(title.played(what, nothing_between), (of(0..8, 13).collect(), rows(1, 7)));

    let long = |asked: &mut Asked| {
        asked.made(0..150, 7);
        (0..150).for_each(|nth| asked.launch(nth));
    };
    let many = 150_u64.div_ceil(LONGEST as u64);
    assert_eq!(title.played("a long row", long), (of(0..150, 7).collect(), rows(many, 150 - many)));

    let past_a_packet = |asked: &mut Asked| {
        asked.made(0..40, 8);
        for nth in 0..40 {
            (0..9).for_each(|_| asked.list.list.topology(4));
            asked.launch(nth);
        }
    };
    let what = "more commands than a packet holds";
    assert_eq!(title.played(what, past_a_packet), (of(0..40, 8).collect(), rows(2, 38)));

    let left_out = |asked: &mut Asked| {
        asked.made(0..4, 9);
        asked.list.list.leaves_out(words()[1], 1);
        asked.launch(0);
        asked.list.list.leaves_out_to_here();
        (1..4).for_each(|nth| asked.launch(nth));
    };
    let (read, counted) = title.played("behind a launch left out", left_out);
    assert_eq!((&read[1..], counted), (&of(1..4, 9).collect::<Vec<_>>()[..], rows(2, 2)));
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::*;
use crate::host::HostList;
use crate::memory::host_pools::Pool;
use crate::submission::barriers::{ACCESS_COMMON, GlobalBarrier, SYNC_ALL};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
use crate::submission::indirect::together::{self, SWITCH};
use crate::submission::indirect::{clamp_into_parts, split_flags};
use crate::submission::queue::host_queues::GRAPHICS;

const EVERYTHING: GlobalBarrier = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] };
const TABLE: u64 = 0x2_0000_0000;
const STEP: u64 = 32;
const BYTES: u64 = 64 << 10;
const PARTS: usize = 4;
const PART: u64 = PARTS as u64 * 12;
const LIMIT: u32 = 65_535;
const WITH_ROWS: &str = "2561af9577c47289";
const IN_A_LINE: &str = "2dc364df5d3278b8";
const NEVER_FIRST: &str = "940c2635dc1312f4";

type Counts = [u32; 3];
type Parts = [Counts; PARTS];

const MADE: [Counts; 16] = [
    [0, 1, 1],
    [1, 1, 1],
    [6, 1, 1],
    [LIMIT, 1, 1],
    [LIMIT + 1, 1, 1],
    [200_000, 1, 1],
    [4 * LIMIT, 1, 1],
    [4 * LIMIT + 1, 1, 1],
    [LIMIT + 1, 3, 1],
    [5, 2, 1],
    [3, 3, 3],
    [1 << 20, 1, 1],
    [1 << 10, 1 << 10, 1],
    [1 << 10, 1 << 10, 2],
    [u32::MAX, u32::MAX, u32::MAX],
    [7, 0, 1],
];

fn expected(made: Counts, program: &str) -> Parts {
    let rows = program == WITH_ROWS;
    let mut groups = made.map(|n| n.min(LIMIT));
    if groups[2] <= 1 && (rows || groups[1] <= 1) && made[0] <= 4 * LIMIT {
        groups[0] = made[0];
    }
    if groups.iter().map(|&n| u64::from(n)).product::<u64>() > 1 << 20 {
        groups = [0; 3];
    }
    std::array::from_fn(|part| [groups[0].saturating_sub(part as u32 * LIMIT).min(LIMIT), groups[1], groups[2]])
}

struct Table {
    allocator: This,
    card: ID3D12Resource,
    fed: (ID3D12Resource, *mut u8),
}

struct Asked<'a> {
    list: &'a HostList,
    table: &'a Table,
    fed: u64,
    slots: Vec<(ID3D12Resource, u64)>,
}

impl Asked<'_> {
    fn launch(&mut self, nth: usize, program: &str) {
        let place = nth as u64 * STEP;
        let how = (split_flags(program), program);
        let records = ((&self.table.card, place), TABLE + place);
        let (slot, at, _) = clamp_into_parts(self.list, records, PARTS as u32, how, None, &|_| {}).expect("bounded");
        self.slots.push((slot, at));
    }

    fn made(&mut self, first: usize, made: &[Counts]) {
        let (from, to) = (self.table.fed.0.clone(), self.table.card.clone());
        let (place, bytes, at) = (first as u64 * STEP, made.len() as u64 * STEP, self.fed);
        self.fed += bytes;
        assert!(self.fed <= BYTES);
        for (n, counts) in made.iter().enumerate() {
            unsafe { self.table.fed.1.add((at + n as u64 * STEP) as usize).cast::<Counts>().write(*counts) };
        }
        self.list.list7.global_barrier(EVERYTHING);
        self.list.list.call(move |l| unsafe { l.CopyBufferRegion(&to, place, &from, at, bytes) });
        self.list.list7.global_barrier(EVERYTHING);
    }
}

impl Table {
    fn new() -> Table {
        let mut allocator: This = std::ptr::null();
        assert_eq!(create_allocator(std::ptr::null(), 0, &ALLOCATOR_IIDS[0], &mut allocator), S_OK);
        let host = crate::host::host().expect("the host");
        let card = host.uav_buffer(Pool::Bind, BYTES).expect("a table on the card");
        Table { allocator, card, fed: host.upload_buffer(Pool::Bind, BYTES).expect("its bytes") }
    }

    fn played(&self, play: impl FnOnce(&mut Asked)) -> (Vec<Parts>, [u64; 3]) {
        let host = crate::host::host().expect("the host");
        let mut list: This = std::ptr::null();
        let made = create_list(std::ptr::null(), 0, 0, self.allocator, std::ptr::null(), &LIST_IIDS[0], &mut list);
        assert!(made == S_OK && !list.is_null());
        together::counted_for_test();
        let back = host.read_back_buffer(Pool::Bind, BYTES).expect("a buffer to read");
        let count = with_recording(list, |host, _| {
            let mut asked = Asked { list: host, table: self, fed: 0, slots: Vec::new() };
            play(&mut asked);
            host.list7.global_barrier(EVERYTHING);
            for (n, (slot, at)) in asked.slots.iter().enumerate() {
                let (from, at, to) = (slot.clone(), *at, back.clone());
                host.list.call(move |l| unsafe { l.CopyBufferRegion(&to, n as u64 * PART, &from, at, PART) });
            }
            asked.slots.len()
        })
        .expect("a list that records");
        let counted = together::counted_for_test();
        assert_eq!(close(list), S_OK);
        let (taken, order) = detach(&[list]);
        host.execute_late(taken, order, GRAPHICS, [0; 2]);
        let (sent, since) = (crate::host::started(), Instant::now());
        while crate::host::finished() < sent {
            assert!(since.elapsed() < Duration::from_secs(20), "not landed");
            std::thread::sleep(Duration::from_millis(2));
        }
        unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
        let mut from = std::ptr::null_mut();
        let read = unsafe {
            back.Map(0, None, Some(&mut from)).expect("mapped");
            let read = std::slice::from_raw_parts(from.cast::<Parts>(), count).to_vec();
            back.Unmap(0, None);
            read
        };
        (read, counted)
    }
}

#[test]
fn launches_started_together_are_bounded_together_and_read_what_they_read_alone() {
    const NAME: &str = "launches_started_together_are_bounded_together_and_read_what_they_read_alone";
    if !is_the_child() {
        return ["0", "1"].into_iter().for_each(|on| in_a_process_with(module_path!(), NAME, true, &[(SWITCH, on)]));
    }
    crate::host::install_warp();
    let on = std::env::var(SWITCH).as_deref() == Ok("1");
    let table = Table::new();
    let programs = |n: usize| if n % 3 == 1 { IN_A_LINE } else { WITH_ROWS };
    let alone = |launches: u64, bounds: u64, written: u64| {
        if on { [launches, bounds, written] } else { [launches, launches, 0] }
    };
    let wanted: Vec<Parts> = MADE.iter().enumerate().map(|(n, &made)| expected(made, programs(n))).collect();
    let all = |asked: &mut Asked| {
        asked.made(0, &MADE);
        (0..MADE.len()).for_each(|n| asked.launch(n, programs(n)));
    };
    let launches = MADE.len() as u64;
    assert_eq!(
        table.played(all),
        (wanted.clone(), alone(launches, 2, 0)),
        "the first run is learned at its second launch"
    );
    assert_eq!(table.played(all), (wanted.clone(), alone(launches, 1, 0)), "from then on one bound for the run");

    let halves = |asked: &mut Asked| {
        asked.made(0, &MADE);
        (0..5).for_each(|n| asked.launch(n, WITH_ROWS));
        asked.made(0, &[[9, 1, 1]; 5]);
        (0..5).for_each(|n| asked.launch(n, WITH_ROWS));
    };
    let mut both: Vec<Parts> = MADE[..5].iter().map(|&made| expected(made, WITH_ROWS)).collect();
    both.extend([expected([9, 1, 1], WITH_ROWS); 5]);
    assert_eq!(table.played(halves), (both, alone(10, 2, 0)), "counts written again behind a barrier are read again");

    let doubted = |asked: &mut Asked| {
        asked.made(0, &MADE);
        (0..3).for_each(|n| asked.launch(n, WITH_ROWS));
        asked.list.list.notes().together.wrote(TABLE + 4 * STEP + 8, 16);
        (3..8).for_each(|n| asked.launch(n, WITH_ROWS));
    };
    let as_made: Vec<Parts> = MADE[..8].iter().map(|&made| expected(made, WITH_ROWS)).collect();
    assert_eq!(table.played(doubted), (as_made, alone(8, 2, 1)), "a count a launch may have written is bounded again");

    let many: Vec<Counts> = (0..150).map(|n| [n % 7, 1, 1]).collect();
    let long = |asked: &mut Asked| {
        asked.made(0, &many);
        (0..many.len()).for_each(|n| asked.launch(n, WITH_ROWS));
    };
    let as_made: Vec<Parts> = many.iter().map(|&made| expected(made, WITH_ROWS)).collect();
    assert_eq!(
        table.played(long),
        (as_made, alone(150, 3, 0)),
        "a long run takes one bound every {} launches",
        together::AT_ONCE
    );

    let single = |asked: &mut Asked| {
        asked.made(0, &MADE);
        asked.launch(5, NEVER_FIRST);
        asked.made(0, &MADE);
        asked.launch(6, NEVER_FIRST);
    };
    let as_made = vec![expected(MADE[5], NEVER_FIRST), expected(MADE[6], NEVER_FIRST)];
    assert_eq!(table.played(single), (as_made, alone(2, 2, 0)), "launches behind waits of the title keep a bound each");
}

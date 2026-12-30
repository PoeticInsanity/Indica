// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;

use super::super::title_image::{Roomy, aims_at, assert_holds, jump, roomy, with_code};
use super::*;

const READY_AFTER: usize = 0x4E5_3470;
const STARTS: usize = 0x4E5_3EF0;
const CODE: [(usize, usize); 11] = [
    (0x3_F3F0, 0x29),
    (0x3_F470, 0x416),
    (0x3_F890, 0x81F),
    (READY_AFTER, 0x2EA),
    (0x4E5_3760, 0x113),
    (0x4E5_3880, 0x190),
    (0x4E5_3A10, 0x39),
    (0x4E5_3A50, 0x78),
    (0x4E5_3AD0, 0x14A),
    (ENDS, 0x2B5),
    (0x4E5_46D0, 0x100),
];

thread_local! {
    static ASKED: RefCell<Option<Vec<usize>>> = const { RefCell::new(None) };
    static ENDS_HEARD: RefCell<Vec<[usize; 3]>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn asked_for(follower: At) {
    ASKED.with_borrow_mut(|asked| asked.iter_mut().for_each(|asked| asked.push(follower as usize)));
}

unsafe fn put<T>(to: At, offset: usize, value: T) {
    unsafe { to.add(offset).cast::<T>().write(value) }
}

unsafe extern "win64" fn hears_an_end(ended: At, state: At, with_its_own: u32) {
    ENDS_HEARD.with_borrow_mut(|heard| heard.push([ended as usize, state as usize, with_its_own as usize]));
}

#[test]
fn an_ended_task_has_its_followers_fetched_and_ends_as_before() {
    let title = super::super::title_image::with_pages(ENDS + 0x1000, &[ENDS & !0xFFF..(ENDS & !0xFFF) + 0x1000]);
    jump(title + ENDS, hears_an_end as *const () as usize);
    BASE.store(title, Release);
    let mut memory = roomy(0x1000);
    let task = memory.as_mut_ptr();
    let nowhere: Vec<usize> = (1..=200).map(|i| i * 0x1000).collect();
    for count in [0, 1, 2, AT_ONCE, AT_ONCE + 1, 200] {
        unsafe {
            put(task, task::COUNT, count as u16);
            put(task, task::FOLLOWERS, if count == 0 { std::ptr::null() } else { nowhere.as_ptr() });
        }
        let before = memory.to_vec();
        for with_its_own in [0, 1] {
            ASKED.set(Some(Vec::new()));
            unsafe { ends(task, task.wrapping_add(8), with_its_own) };
            assert_eq!(ASKED.take().unwrap(), nowhere[..count.min(AT_ONCE)], "{count} followers");
            assert_eq!(ENDS_HEARD.take(), [[task as usize, task as usize + 8, with_its_own as usize]]);
        }
        assert!(memory[..] == before[..], "nothing is written");
    }
}

#[test]
fn the_places_are_the_title_s() {
    for (rva, bytes) in &ENDS_CALLS {
        assert_holds(*rva, bytes);
        assert_eq!(aims_at(*rva, bytes, 1, 0), ENDS);
    }
    assert!(["1", " on", "TRUE"].iter().all(|value| asked(Some(value))));
    assert!([None, Some("0"), Some(""), Some("2")].into_iter().all(|value| !asked(value)));
}

const MAP: usize = 0x1000;
const HELD: usize = 0x2C00;
const OWNER: usize = 0x3000;
const ROWS: usize = 0x1_0000;
const ROW: usize = 0x220;
const APART: usize = 4352 + 0x800;
const FOLLOWERS: usize = 4352;
const CONDITION: usize = 4352 + 0x400;
const LONG: [(u64, usize); 8] = [(48, 1), (31, 2), (9, 3), (5, 4), (4, 6), (1, 9), (1, 14), (1, 40)];

unsafe extern "win64" fn starts_nothing() {}

unsafe extern "win64" fn yes() -> u8 {
    1
}

struct Graph {
    memory: Roomy,
    tasks: Vec<usize>,
    conditions: Vec<bool>,
    follow: Vec<Vec<usize>>,
}

impl Graph {
    fn new(tasks: usize) -> Self {
        let mut seed = 0xBE7C_4000_0000_0001u64;
        let mut below = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 8) as usize % n
        };
        let mut follow = vec![Vec::new(); tasks];
        for (i, follow) in follow.iter_mut().enumerate() {
            let mut share = below(100) as u64;
            let long = LONG.iter().find(|(of, _)| {
                share < *of || {
                    share -= of;
                    false
                }
            });
            let last = (i + 400).min(tasks - 1);
            for _ in 0..long.map_or(0, |(_, many)| *many).min(last - i) {
                let to = i + 1 + below(last - i);
                if !follow.contains(&to) {
                    follow.push(to);
                }
            }
        }
        let first = ROWS + tasks * ROW;
        let mut order: Vec<usize> = (0..tasks).collect();
        (1..tasks).rev().for_each(|i| order.swap(i, below(i + 1)));
        Self {
            memory: roomy(first + tasks * APART),
            tasks: order.iter().map(|&i| first + i * APART).collect(),
            conditions: (0..tasks).map(|_| below(10) < 4).collect(),
            follow,
        }
    }

    fn begins(&mut self) -> usize {
        let place = self.memory.as_mut_ptr();
        unsafe {
            std::ptr::write_bytes(place, 0, ROWS);
            let map = place.add(MAP);
            put(map, 0x1860, 512u32);
            put(map, 0x1868, place.add(HELD));
            put(map, 0x1AA0, place.add(ROWS));
            put(place, OWNER + 0xB0, 1u32 << 30);
            for (i, &at) in self.tasks.iter().enumerate() {
                let task = place.add(at);
                std::ptr::write_bytes(task, 0, 0x140);
                put(task, task::OWNER, place.add(OWNER));
                put(task, task::FOLLOWERS, task.add(FOLLOWERS));
                put(task, task::COUNT, self.follow[i].len() as u16);
                put(task, 0xCE, i as i16);
                put(task, 0xF4, 3u8);
                if self.conditions[i] {
                    put(task, 0xE8, task.add(CONDITION));
                    put(task, CONDITION + 0x50, yes as *const () as usize);
                }
                for (j, &to) in self.follow[i].iter().enumerate() {
                    put(task, FOLLOWERS + 8 * j, place.add(self.tasks[to]));
                }
            }
            for &to in self.follow.iter().flatten() {
                *place.add(self.tasks[to] + task::LEFT) += 1;
            }
        }
        place as usize
    }
}

fn on_processor(at: u32) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};
    assert_ne!(unsafe { SetThreadAffinityMask(GetCurrentThread(), 1 << at) }, 0);
}

fn ticks() -> u64 {
    unsafe { std::arch::x86_64::_rdtsc() }
}

unsafe fn half_of_the_ends(
    base: usize,
    ends: Ends,
    place: At,
    me: usize,
    tasks: &[usize],
    turn: &AtomicUsize,
) -> [u64; 2] {
    let after: unsafe extern "win64" fn(At, At, At, u32, u32) = unsafe { std::mem::transmute(base + READY_AFTER) };
    let (mut state, mut out, mut spent) = ([0u64; 0xB00 / 8], [0u64; 0x900 / 8], [0; 2]);
    let (state, out) = (state.as_mut_ptr().cast::<u8>(), out.as_mut_ptr().cast::<u8>());
    for i in (me..tasks.len()).step_by(2) {
        unsafe {
            let task = place.add(tasks[i]);
            task.cast_const().add(task::OWNER).read_volatile();
            while turn.load(Acquire) != i {
                std::hint::spin_loop();
            }
            for (at, room) in [(0, 0x78u32), (0x3D0, 0x78), (0x458, 0x40), (0x668, 0x40)] {
                put(state, at, room);
                put(state, at + 4, 0u32);
                put(state, at + 8, state.add(at + 0x10));
            }
            put(state, 0xA90, place.add(MAP));
            put(state, 0xA88, task);
            let from = ticks();
            ends(task, state, 1);
            let locked = ticks();
            after(state, out, std::ptr::null_mut(), 7, 0);
            let over = ticks();
            spent[0] += over - locked;
            spent[1] += over - from;
        }
        turn.store(i + 1, Release);
    }
    spent
}

#[test]
#[ignore = "a bench: what the title's code costs an ended task, two threads in turn, with and without the fetch"]
fn followers_bench() {
    let Some(base) = with_code(&CODE, &[STARTS]) else { return };
    jump(base + STARTS, starts_nothing as *const () as usize);
    BASE.store(base, Release);
    let plain: Ends = unsafe { std::mem::transmute(base + ENDS) };
    let ways: [(&str, Ends); 2] = [("as the title", plain), ("fetched ahead", ends)];
    let mut graph = Graph::new(1500);
    for processors in [[4, 8], [6, 10], [6, 22]] {
        let mut costs = [const { Vec::new() }; 2];
        for _ in 0..200 {
            for ((_, ends), costs) in ways.iter().zip(&mut costs) {
                let (place, turn) = (graph.begins(), &AtomicUsize::new(0));
                let tasks = &graph.tasks;
                let spent = std::thread::scope(|scope| {
                    let half = |me: usize| {
                        scope.spawn(move || {
                            on_processor(processors[me]);
                            unsafe { half_of_the_ends(base, *ends, place as At, me, tasks, turn) }
                        })
                    };
                    [half(0), half(1)].map(|thread| thread.join().unwrap())
                });
                costs.push([0, 1].map(|k| spent[0][k] + spent[1][k]));
            }
        }
        for ((name, _), mut costs) in ways.iter().zip(costs) {
            let [locked, all] = [0, 1].map(|k| {
                costs.sort_by_key(|cost| cost[k]);
                costs[costs.len() / 4][k] / graph.tasks.len() as u64
            });
            println!("processors {processors:?}, {name}: {locked} ticks an end under the lock, {all} in all");
        }
    }
}

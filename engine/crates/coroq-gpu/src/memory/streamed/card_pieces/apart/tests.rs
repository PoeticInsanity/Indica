// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::mpsc;
use std::time::Duration;

use super::super::upload_tests::{LEN, OBJECT, title_memory};
use super::super::*;
use super::*;
use crate::diag::turns;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const BASE: u64 = 0x5000_0000_0000;
const APART: u32 = 0;
const TOGETHER: u32 = 1;

fn by_turns() {
    unsafe {
        std::env::set_var(SWITCH, "1");
        std::env::set_var("COROQ_TURNS", format!("{SWITCH}:1f"));
    }
    turns::of_a_replay(APART);
    assert!(on());
    turns::of_a_replay(TOGETHER);
    assert!(kept() && !on());
    turns::of_a_replay(APART);
}

fn count() -> [u64; 4] {
    COUNT.each_ref().map(|n| n.load(Relaxed))
}

pub(in super::super) fn chance() -> impl FnMut(u64) -> u64 {
    let mut last = 0x9E37_79B9_7F4A_7C15_u64;
    move |most| {
        last ^= last << 13;
        last ^= last >> 7;
        last ^= last << 17;
        last % most
    }
}

fn piece(id: u64, at: u64, len: u64) -> Piece {
    let slot = slot_of(at);
    Piece {
        id,
        slot,
        offset: at - slot_address(slot),
        len,
        system: 0x7000_0000_0000 + (id as usize) * 0x100_0000,
        used: len as usize,
        object: id as usize,
        bind: 1,
        kind: Kind::Placed,
        sent: true,
        marks: Marks::new(false),
        aside: Default::default(),
        span: None,
        in_place: None,
        #[cfg(feature = "diagnostics")]
        bound: false,
    }
}

#[test]
fn zero_alone_puts_the_lock_back() {
    let asked = [None, Some(""), Some("0"), Some(" 0 "), Some("1"), Some("all")];
    assert_eq!(asked.map(wanted), [true, true, false, false, true, true]);
}

#[test]
fn another_range_takes_another_table() {
    const NAME: &str = "another_range_takes_another_table";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, false);
    }
    const FURTHER: u64 = BASE + 4 * LARGE;
    let system = |address: u64| at(address, |system, _| system);
    assert!(kept() && on(), "for everyone");
    assert_eq!((system(BASE), table().is_none()), (None, true), "no range yet");
    for (id, base) in [(1, BASE), (2, FURTHER), (3, BASE)] {
        open(base as usize, 2 * LARGE as usize);
        assert_eq!(system(base + 5), None, "a new range has no piece");
        let mut state = State::default();
        state.keep(base, piece(id, base, 1000));
        assert_eq!(system(base + 5), Some(0x7000_0000_0000 + id * 0x100_0000 + 5));
        assert_eq!([base - 1, BASE + 2 * LARGE, FURTHER + 2 * LARGE].map(system), [None; 3]);
        state.release(base);
        assert_eq!(system(base + 5), None);
    }
}

#[test]
fn the_table_by_place_says_what_the_pieces_say_whatever_comes_and_goes() {
    const NAME: &str = "the_table_by_place_says_what_the_pieces_say_whatever_comes_and_goes";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, false);
    }
    by_turns();
    open(BASE as usize, 2 * LARGE as usize);
    let (mut state, mut chance) = (State::default(), chance());
    let mut standing: Vec<(u64, u64)> = Vec::new();
    let (mut found, mut nothing) = (0, 0);
    for id in 1..30_000 {
        let len = match chance(8) {
            0 => (1 << 20) + chance(5 << 20),
            1 | 2 => 1 + chance(UNIT),
            _ => 1 + chance(150_000),
        };
        let beside = standing.get(chance(1 + standing.len() as u64) as usize).filter(|_| chance(2) == 0);
        let from = beside.map_or_else(|| BASE + chance(2 * LARGE - len), |&(from, len)| from + len);
        let free =
            from + len <= BASE + 2 * LARGE && standing.iter().all(|&(at, long)| from + len <= at || at + long <= from);
        if free && standing.len() < 400 && chance(5) < 3 {
            state.keep(from, piece(id, from, len));
            standing.push((from, len));
        } else if !standing.is_empty() {
            let (from, _) = standing.swap_remove(chance(standing.len() as u64) as usize);
            state.release(from);
        }
        let near = standing.get(chance(1 + standing.len() as u64) as usize).copied().unwrap_or((from, len));
        let edges = [
            near.0.max(BASE + 1) - 1,
            near.0,
            near.0 + near.1 / 2,
            near.0 + near.1 - 1,
            near.0 + near.1,
            near.0 + UNIT - 1,
        ];
        for address in edges.into_iter().chain([from, BASE + chance(2 * LARGE)]).filter(|&at| holds(at, 1)) {
            let said = state
                .at(address)
                .map(|(from, piece)| (piece.system as u64 + (address - from), &raw const *piece.marks));
            assert_eq!(at(address, |system, marks| (system, &raw const *marks)), said, "at {address:#x}, step {id}");
            *if said.is_some() { &mut found } else { &mut nothing } += 1;
        }
    }
    assert!(found > 50_000 && nothing > 20_000, "{found} found, {nothing} not");
    for (from, _) in standing {
        state.release(from);
    }
    let places = table().expect("a range").slots.iter().filter_map(OnceLock::get).flatten();
    let left: usize = places.map(|place| place.read().unwrap().len()).sum();
    assert_eq!(left, 0, "nothing stays behind");
}

fn while_held<T: Copy + Send>(
    turn: u32,
    patience: Duration,
    what: impl FnOnce() -> T + Send,
) -> (Option<T>, Option<T>) {
    turns::of_a_replay(turn);
    let (tells, told) = mpsc::channel();
    let loading = state();
    std::thread::scope(|scope| {
        scope.spawn(move || tells.send(what()).expect("the test goes on"));
        let at_once = told.recv_timeout(patience).ok();
        drop(loading);
        (at_once, at_once.or_else(|| told.recv().ok()))
    })
}

#[test]
fn a_piece_is_found_while_a_thread_that_loads_holds_them_all() {
    const NAME: &str = "a_piece_is_found_while_a_thread_that_loads_holds_them_all";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    by_turns();
    let system = title_memory();
    let address = make(OBJECT, 0, system, LEN, 1).expect("a piece");
    assert!(!held()[0].read);
    let while_held = |turn, patience| while_held(turn, patience, || readable(address + 100, 4, Reader::Header));
    let there = Some(system as u64 + 100);
    assert_eq!(while_held(APART, Duration::from_secs(20)), (there, there), "the image does not wait");
    assert!(held()[0].read);
    assert_eq!(count(), [1, 0, 0, 0]);
    let at_rest_now = || {
        let mut pieces = 0;
        at_rest(0, u64::MAX, 8, |_, _, aside| {
            pieces += usize::from(!aside);
            true
        });
        pieces
    };
    assert_eq!([at_rest_now(), at_rest_now()], [0, 1], "read lately, then no more");
    assert_eq!(while_held(TOGETHER, Duration::from_millis(300)), (None, there), "without it, the image waits");
    assert_eq!(count(), [1, 1, 0, 0]);

    let turned = |turn: u32| {
        turns::of_a_replay(turn);
        (readable(address + 8, 4, Reader::Header), readable_unwritten(address + 4, 4, Reader::Constants))
    };
    let system = system as u64;
    assert_eq!([APART, TOGETHER].map(turned), [(system + 8, Some(system + 4)); 2]);
    turns::of_a_replay(APART);
    gpu_written(address + 64, 16);
    assert_eq!([APART, TOGETHER].map(turned), [(system + 8, None); 2], "the card's bytes differ");
    ended(OBJECT, system as usize);
    assert_eq!([APART, TOGETHER].map(turned), [(address + 8, Some(address + 4)); 2], "no piece there any more");
    assert_eq!(count()[UNLIKE], 0);

    let again = make(OBJECT, 0, system as usize, LEN, 1).expect("a piece again");
    assert_eq!(
        [APART, TOGETHER].map(|turn| {
            turns::of_a_replay(turn);
            readable_unwritten(again, 4, Reader::Constants)
        }),
        [Some(system); 2],
        "nothing wrote this one"
    );
    leaves(again, LEN as u64);
    turns::of_a_replay(TOGETHER);
    assert_eq!(readable(again, 4, Reader::Header), system);
    assert_eq!(count()[UNLIKE], 1, "a table that forgets one is told");
}

#[test]
fn what_stays_is_found_at_every_moment_while_its_neighbours_come_and_go() {
    const NAME: &str = "what_stays_is_found_at_every_moment_while_its_neighbours_come_and_go";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, false);
    }
    by_turns();
    open(BASE as usize, 2 * LARGE as usize);
    const STEP: u64 = 4096;
    let keep = |id: u64| {
        let at = BASE + id * STEP;
        state().get_or_insert_with(State::default).keep(at, piece(id, at, STEP));
    };
    (0..64).step_by(2).for_each(keep);
    let done = AtomicBool::new(false);
    let reads = AtomicU64::new(0);
    std::thread::scope(|scope| {
        for reader in 0..3 {
            let (done, reads) = (&done, &reads);
            scope.spawn(move || {
                let (mut n, mut id) = (0, reader);
                while !done.load(Relaxed) || n < 10_000 {
                    id = (id + 1) % 64;
                    let at = BASE + id * STEP + 5;
                    let (there, nothing) = (0x7000_0000_0000 + id * 0x100_0000 + 5, at);
                    let read = readable(at, 4, Reader::Header);
                    assert!(read == there || id % 2 == 1 && read == nothing, "{read:#x} for {id}");
                    n += 1;
                }
                reads.fetch_add(n, Relaxed);
            });
        }
        for _ in 0..2_000 {
            (1..64).step_by(2).for_each(keep);
            for id in (1..64).step_by(2) {
                state().as_mut().expect("the pieces").release(BASE + id * STEP);
            }
        }
        done.store(true, Relaxed);
    });
    assert_eq!(count(), [reads.load(Relaxed), 0, 0, 0]);
}

#[test]
fn a_buffer_without_a_piece_is_made_and_ended_while_a_thread_that_loads_holds_them_all() {
    const NAME: &str = "a_buffer_without_a_piece_is_made_and_ended_while_a_thread_that_loads_holds_them_all";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    by_turns();
    const OTHER: usize = 0x2_4680;
    const OUTSIDE: usize = 0x1000;
    let system = title_memory();
    let address = make(OBJECT, 0, system, LEN, 1).expect("a piece");
    let live = || session_counts().expect("no other thread").0;
    let one_frame = || {
        let made = make(OTHER, 0, OUTSIDE, 64, 1);
        ended(OTHER, OUTSIDE);
        (made, alias_source(OTHER, 64), super::super::system(address + 5))
    };
    let answers = Some((None, None, Some(system as u64 + 5)));
    assert_eq!(while_held(APART, Duration::from_secs(20), one_frame), (answers, answers), "the image does not wait");
    assert_eq!((count(), live()), ([1, 0, 0, 3], 1));
    assert_eq!(while_held(TOGETHER, Duration::from_millis(300), one_frame), (None, answers), "without it, it waits");
    assert_eq!((count(), live()), ([1, 1, 0, 3], 1));

    let mut address = address;
    for turn in [APART, TOGETHER] {
        turns::of_a_replay(turn);
        assert_eq!(alias_source(OBJECT, 64), Some(address));
        assert_eq!(make(OBJECT, 0, OUTSIDE, 64, 1), None);
        assert_eq!((alias_source(OBJECT, 64), live()), (None, 0), "the same object with other memory: its piece goes");
        address = make(OBJECT, 0, system, LEN, 1).expect("a piece again");
        assert_eq!((alias_source(OBJECT, 64), live()), (Some(address), 1));
        ended(OBJECT, system);
        assert_eq!((alias_source(OBJECT, 64), live()), (None, 0));
        address = make(OBJECT, 0, system, LEN, 1).expect("a piece again");
    }
    assert_eq!(count()[UNLIKE], 0);
    objects::forgets(OBJECT);
    ended(OBJECT, system);
    assert_eq!((live(), count()[UNLIKE]), (0, 1), "a count that forgets one is told, and the piece goes all the same");
}

#[test]
fn a_piece_made_on_one_thread_goes_when_another_ends_its_buffer() {
    const NAME: &str = "a_piece_made_on_one_thread_goes_when_another_ends_its_buffer";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, false);
    }
    by_turns();
    open(BASE as usize, 2 * LARGE as usize);
    const STEP: u64 = 4096;
    const ROUNDS: u64 = 40_000;
    let done = AtomicBool::new(false);
    let (made, to_end) = mpsc::sync_channel::<u64>(32);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            for id in 1..=ROUNDS {
                let at = BASE + id % 1024 * STEP;
                state().get_or_insert_with(State::default).keep(at, piece(id, at, STEP));
                made.send(id).expect("the other thread goes on");
            }
        });
        let done = &done;
        scope.spawn(move || {
            for id in to_end {
                ended(id as usize, 0x1000);
            }
            done.store(true, Relaxed);
        });
        for other in 0..2 {
            scope.spawn(move || {
                let mut object = 0x5_0000_0000 + other * 0x1000_0000;
                loop {
                    object += 0x40;
                    assert_eq!(make(object, 0, 0x1000, 64, 1), None);
                    ended(object, 0x1000);
                    if done.load(Relaxed) {
                        break;
                    }
                }
            });
        }
    });
    let state = state();
    let left = state.as_ref().expect("the pieces");
    assert!(left.pieces.is_empty() && (1..=ROUNDS).all(|id| left.objects.piece_of(id as usize).is_none()));
    assert_eq!(left.resting.len(), ROUNDS as usize);
    assert!(count()[WITHOUT_ONE] > 0 && count()[UNLIKE] == 0, "{:?}", count());
}

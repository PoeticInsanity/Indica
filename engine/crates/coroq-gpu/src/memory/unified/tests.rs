// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicU32;

use windows_sys::Win32::System::Memory::{MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS};

use super::*;
use crate::host::Host;
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::host_pools::Pool;
use crate::memory::pager;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const ARENA: usize = 64 << 20;
const PAGE: usize = 4 << 10;
const BLOCKS: [usize; 5] = [GRAIN, 3 * GRAIN, 4 * GRAIN, 13 * GRAIN, 32 * GRAIN];

fn engaged_by_sections() -> Option<u64> {
    type Ask = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
    const PERFORMANCE: u32 = 2;
    const SHARED_PAGES: usize = 336 / 8;
    let ask = unsafe { crate::platform::proc_address("ntdll.dll", c"NtQuerySystemInformation") }?;
    let ask = unsafe { std::mem::transmute::<*const c_void, Ask>(ask) };
    let (mut told, mut len) = ([0u64; 128], 0);
    let status = unsafe { ask(PERFORMANCE, told.as_mut_ptr().cast(), size_of_val(&told) as u32, &mut len) };
    (status == 0 && len as usize >= (SHARED_PAGES + 1) * 8).then(|| told[SHARED_PAGES] * PAGE as u64)
}

pub(crate) fn opened_late(section: usize, len: usize) -> bool {
    slabs::View::of(section, len).is_some_and(|view| view.opened(len as u64).is_ok())
}

fn kept_engaged(times: usize, each: usize, mut opened_and_closed: impl FnMut()) -> Option<usize> {
    let mut kept = 0;
    for _ in 0..times {
        let before = engaged_by_sections()?;
        opened_and_closed();
        let given_back = (0..12).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            engaged_by_sections().is_some_and(|now| now < before + each as u64 / 2)
        });
        kept += usize::from(!given_back);
    }
    println!("{times} times {} MB opened and closed: kept {kept} times", each >> 20);
    Some(kept)
}

pub(crate) fn nothing_stays_engaged(times: usize, each: usize, opened_and_closed: impl FnMut()) {
    match kept_engaged(times, each, opened_and_closed) {
        Some(kept) => assert!(kept * 2 < times, "{kept} of {times} stay engaged once everything is closed"),
        None => println!("this Windows does not say what its sections hold"),
    }
}

#[test]
fn memory_that_stays_engaged_is_seen() {
    const LONG: usize = 16 << 20;
    let mut held = Vec::new();
    let kept = kept_engaged(8, LONG, || held.push(slabs::Section::new(LONG).expect("a section")));
    assert!(kept.is_none_or(|kept| kept * 2 >= 8), "{kept:?}");
}

pub(crate) fn an_arena_that_moves(len: usize, committed_ahead: bool) -> usize {
    if !committed_ahead {
        unsafe { std::env::set_var("COROQ_PAGER_WARM", "0") };
    }
    let (none, no_more) = (std::ptr::null_mut(), std::ptr::null_mut());
    let how = MEM_RESERVE | MEM_RESERVE_PLACEHOLDER;
    let at = unsafe { VirtualAlloc2(none, std::ptr::null(), len, how, PAGE_NOACCESS, no_more, 0) } as usize;
    assert!(at != 0 && reserved(at, len, 0));
    arena_moves(false);
    pager::open(at, len);
    at
}

fn word(at: usize) -> &'static AtomicU32 {
    unsafe { &*(at as *const AtomicU32) }
}

fn pattern(at: usize) -> u32 {
    (at as u32 >> 2).wrapping_mul(0x9E37_79B9) | 1
}

fn fill(at: usize, len: usize) {
    (at..at + len).step_by(4).for_each(|at| word(at).store(pattern(at), Relaxed));
}

fn seen_by_the_card(host: &Host, card: &Card, span: &Span) -> Vec<u32> {
    let (buffer, len) = (span.buffer().expect("a buffer"), span.len());
    let there = host.read_back_buffer(Pool::ReadBack, len as u64).expect("a buffer to read in");
    card.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, &buffer, 0, len as u64) });
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    unsafe { std::slice::from_raw_parts(seen.cast::<u32>(), len / 4) }.to_vec()
}

fn seen_by_the_title(at: usize, len: usize) -> Vec<u32> {
    unsafe { std::slice::from_raw_parts(at as *const u32, len / 4) }.to_vec()
}

fn there(at: usize, len: usize) -> [usize; 3] {
    let windows = windows();
    let meets: Vec<_> = over(&windows, at, len).collect();
    [HELD.load(Relaxed), meets.len(), meets.iter().filter(|(_, window)| window.span.is_some()).count()]
}

fn moves_under_way(host: &Host, rounds: u32) {
    an_arena_that_moves(ARENA, false);
    let card = Card::new(host);
    let (stop, lost, wrong, reads) = (AtomicBool::new(false), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let place: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
    let busy = AtomicUsize::new(0);
    let block = || {
        busy.fetch_add(1, Ordering::SeqCst);
        let len = place[1].load(Ordering::SeqCst);
        let at = place[0].load(Ordering::SeqCst);
        if len == 0 {
            busy.fetch_sub(1, Ordering::SeqCst);
            std::thread::yield_now();
        }
        (at, len)
    };
    let mut moved = [0u64; 2];
    std::thread::scope(|threads| {
        for writer in 0..4usize {
            let (block, stop, lost, busy) = (&block, &stop, &lost, &busy);
            threads.spawn(move || {
                let mut wrote = 0u32;
                while !stop.load(Relaxed) {
                    let (at, len) = block();
                    if len == 0 {
                        continue;
                    }
                    for _ in 0..4 {
                        for page in (at..at + len).step_by(PAGE) {
                            let mine = word(page + writer * 4);
                            wrote = wrote.wrapping_add(1);
                            mine.store(wrote, Relaxed);
                            std::hint::spin_loop();
                            if mine.load(Relaxed) != wrote {
                                lost.fetch_add(1, Relaxed);
                            }
                        }
                        let first = word(at + writer * 4).load(Relaxed);
                        for (n, page) in (at..at + len).step_by(PAGE).enumerate() {
                            if word(page + writer * 4).load(Relaxed) != first.wrapping_add(n as u32) {
                                lost.fetch_add(1, Relaxed);
                            }
                        }
                    }
                    busy.fetch_sub(1, Ordering::SeqCst);
                }
            });
        }
        for reader in 0..3usize {
            let (block, stop, wrong, reads, busy) = (&block, &stop, &wrong, &reads, &busy);
            threads.spawn(move || {
                let mut into = vec![0u8; 5 * PAGE];
                let mut from = reader * 7;
                while !stop.load(Relaxed) {
                    let (at, len) = block();
                    if len == 0 {
                        continue;
                    }
                    for _ in 0..16 {
                        from = (from + 13) % (len / PAGE - 5);
                        let source = at + from * PAGE + 64;
                        let n = into.len() - 64;
                        let whole = match reader {
                            0 => crate::host::read_title(source as *const u8, &mut into[..n]),
                            1 => {
                                crate::memory::safe_copy::copy_known(source as *const u8, into.as_mut_ptr(), n)
                                    || crate::host::read_title(source as *const u8, &mut into[..n])
                            }
                            _ => {
                                unsafe { std::ptr::copy_nonoverlapping(source as *const u8, into.as_mut_ptr(), n) };
                                true
                            }
                        };
                        let read = into[..n]
                            .chunks_exact(4)
                            .map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]]));
                        let good = read.enumerate().all(|(i, word)| {
                            let at = source + i * 4;
                            at % PAGE < 64 || word == pattern(at)
                        });
                        wrong.fetch_add(u64::from(!whole || !good), Relaxed);
                        reads.fetch_add(1, Relaxed);
                    }
                    busy.fetch_sub(1, Ordering::SeqCst);
                }
            });
        }
        for round in 0..rounds {
            let len = BLOCKS[1 + round as usize % 4];
            let at = pager::a_block(len as u64);
            fill(at, len);
            place[0].store(at, Ordering::SeqCst);
            place[1].store(len, Ordering::SeqCst);
            std::thread::sleep(Duration::from_micros(u64::from(round % 7) * 100));
            let span = share(at, len);
            moved[usize::from(span.is_some())] += 1;
            if let Some(span) = span.as_ref().filter(|_| round % 2 == 0) {
                span.leaves_the_card_and_returns(host);
            }
            std::thread::sleep(Duration::from_micros(300));
            place[1].store(0, Ordering::SeqCst);
            while busy.load(Ordering::SeqCst) != 0 {
                std::thread::yield_now();
            }
            if let Some(span) = &span {
                assert!(share(at, len).is_some_and(|again| Arc::ptr_eq(&again, span)), "the same place again");
                assert!(
                    seen_by_the_card(host, &card, span) == seen_by_the_title(at, len),
                    "round {round}: the card sees what was written"
                );
            }
            pager::a_block_back(at, len as u64);
            assert_eq!(there(at, len), [0; 3]);
        }
        stop.store(true, Relaxed);
    });
    println!("{moved:?} moved, {} reads, {} made again", reads.load(Relaxed), COUNT[AGAIN].load(Relaxed));
    assert_eq!([lost, wrong].map(|n| n.into_inner()), [0; 2], "writes lost, reads wrong");
    assert_eq!(moved, [0, u64::from(rounds)]);
}

#[test]
fn nothing_is_lost_or_misread_while_a_block_moves() {
    if !is_the_child() {
        in_a_process_of_its_own(module_path!(), "nothing_is_lost_or_misread_while_a_block_moves", true);
        return;
    }
    crate::host::install_warp();
    moves_under_way(crate::host::host().expect("the software card"), 400);
}

#[test]
#[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
fn nothing_is_lost_or_misread_while_a_block_moves_on_a_card_of_this_pc() {
    moves_under_way(crate::host::host().expect("a card"), 400);
}

#[test]
fn blocks_of_every_size_move_over_one_another() {
    if !is_the_child() {
        in_a_process_of_its_own(module_path!(), "blocks_of_every_size_move_over_one_another", true);
        return;
    }
    crate::host::install_warp();
    let (host, arena) = (crate::host::host().expect("the software card"), an_arena_that_moves(ARENA, false));
    let card = Card::new(host);
    let mut seed = 0x1234_5678u32;
    let mut any = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % below
    };
    let mut live: Vec<(usize, usize, Vec<Arc<Span>>)> = Vec::new();
    let mut most_parts = 0;
    for round in 0..600 {
        if live.len() < 12 {
            let len = (1 + any(if round % 5 == 0 { 70 } else { 20 })) * GRAIN;
            let at = pager::a_block(len as u64);
            assert_eq!(pager::block_of(at), Some((at, len)));
            fill(at, len);
            let windows = (0..len).step_by(32 * GRAIN).map(|from| (at + from, (len - from).min(32 * GRAIN)));
            let spans = windows.map(|(at, len)| {
                most_parts = most_parts.max(parts(at, len).count());
                share(at, len).unwrap_or_else(|| {
                    panic!("round {round}: {len:#x} at {at:#x} in {:x?}", parts(at, len).collect::<Vec<_>>())
                })
            });
            live.push((at, len, spans.collect()));
        } else {
            let (at, len, spans) = live.swap_remove(any(live.len()));
            assert!(
                seen_by_the_title(at, len).iter().enumerate().all(|(i, &word)| word == pattern(at + i * 4)),
                "round {round}"
            );
            if round % 4 == 0 {
                let seen: Vec<u32> = spans.iter().flat_map(|span| seen_by_the_card(host, &card, span)).collect();
                assert!(seen == seen_by_the_title(at, len), "round {round}: the card sees what the title does");
            }
            pager::a_block_back(at, len as u64);
        }
    }
    live.iter().for_each(|&(at, len, _)| pager::a_block_back(at, len as u64));
    drop(live);
    let figures = slabs::figures();
    println!("{} pieces opened, {} left; {most_parts} parts in one at most", figures.ever, figures.slabs);
    assert_eq!(
        (there(arena, ARENA), COUNT[NOT_MOVED].load(Relaxed), figures.free_mb),
        ([0; 3], 0, figures.slabs as u64 * 8)
    );
    assert!(most_parts > 2, "over what others left");
}

#[test]
fn what_a_read_fills_later_stays_where_it_is() {
    if !is_the_child() {
        in_a_process_of_its_own(module_path!(), "what_a_read_fills_later_stays_where_it_is", true);
        return;
    }
    crate::host::install_warp();
    an_arena_that_moves(ARENA, false);
    let at = pager::a_block(8 * GRAIN as u64);
    written_later(at + 3 * GRAIN - 1, 2);
    assert_eq!(
        [0, 1, 2, 3, 4].map(|grain| share(at + grain * GRAIN, GRAIN).is_some()),
        [true, true, false, false, true]
    );
    assert_eq!(there(at, 8 * GRAIN), [3; 3]);
    let _reading = held(at + 5 * GRAIN, GRAIN).expect("in the arena");
    std::thread::scope(|threads| {
        let moving = threads.spawn(|| share(at + 5 * GRAIN, GRAIN).is_some());
        while !changing(at + 5 * GRAIN, 1) {
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(20));
        assert!(!moving.is_finished(), "it waits for whoever is reading");
        written_later(at + 5 * GRAIN, 1);
        drop(_reading);
        assert!(!moving.join().expect("moved"), "told of it while it waited");
    });
    assert_eq!((there(at, 8 * GRAIN), COUNT[READ_MEANWHILE].load(Relaxed)), ([3; 3], 0));
    let long = held(at + 6 * GRAIN, GRAIN).expect("in the arena");
    assert!(share(at + 6 * GRAIN, GRAIN).is_none(), "it does not wait for a long one");
    drop(long);
    assert_eq!((there(at, 8 * GRAIN), COUNT[READ_MEANWHILE].load(Relaxed)), ([3; 3], 1));
    assert!(share(at + 6 * GRAIN, GRAIN).is_some());
}

#[test]
fn a_block_given_back_stays_readable_a_moment_and_goes_back_to_the_arena_after() {
    if !is_the_child() {
        in_a_process_of_its_own(
            module_path!(),
            "a_block_given_back_stays_readable_a_moment_and_goes_back_to_the_arena_after",
            true,
        );
        return;
    }
    crate::host::install_warp();
    an_arena_that_moves(ARENA, false);
    pager::keeps_blocks_warm();
    let len = 5 * GRAIN;
    let at = pager::a_block(len as u64);
    fill(at, len);
    let span = share(at, len).expect("moved");
    let bytes = seen_by_the_title(at, len);
    pager::a_block_back(at, len as u64);
    assert_eq!((there(at, len), seen_by_the_title(at, len) == bytes), ([1; 3], true));
    let others = [(); 3].map(|()| pager::a_block(len as u64));
    assert!(others.iter().all(|other| !(at..at + 8 * GRAIN).contains(other)), "no one is given it as it is");
    assert!(pager::drop_warm() >= len as u64);
    assert_eq!((there(at, len), Arc::strong_count(&span)), ([0; 3], 1));
    assert_eq!(pager::a_block(len as u64), at, "it is the title's again");
    assert!(seen_by_the_title(at, len).iter().all(|&word| word == 0));
}

#[test]
fn pages_given_back_to_windows_return_before_their_block_moves_and_stay_after() {
    if !is_the_child() {
        in_a_process_of_its_own(
            module_path!(),
            "pages_given_back_to_windows_return_before_their_block_moves_and_stay_after",
            true,
        );
        return;
    }
    crate::host::install_warp();
    let (host, len) = (crate::host::host().expect("the software card"), 8 * GRAIN);
    an_arena_that_moves(ARENA, false);
    let at = pager::a_block(len as u64);
    fill(at, len);
    let given = [(at + GRAIN + PAGE, at + 3 * GRAIN)];
    let bytes = (given[0].1 - given[0].0) as u64;
    assert_eq!((pager::give_up(&given), pager::given()[0]), ((bytes, Vec::new()), bytes));
    let span = share(at, len).expect("moved");
    let left = (at..at + len).step_by(4).map(|at| if (given[0].0..given[0].1).contains(&at) { 0 } else { pattern(at) });
    assert!(seen_by_the_title(at, len).into_iter().eq(left), "what was given back is empty, the rest as it was");
    assert!(seen_by_the_card(host, &Card::new(host), &span) == seen_by_the_title(at, len));
    assert_eq!((pager::give_up(&given), pager::given()[0]), ((0, given.to_vec()), 0), "the card may read them");
}

fn blocks_come_and_go(host: &Host) {
    let arena = an_arena_that_moves(ARENA, false);
    let card = Card::new(host);
    let mut read = Vec::new();
    for round in 0..3u32 {
        let blocks = BLOCKS.map(|len| (pager::a_block(len as u64), len));
        for (at, len) in blocks {
            fill(at, len);
            let span = share(at, len).expect("moved");
            assert_eq!(there(at, len), [1 + blocks.iter().position(|block| block.0 == at).unwrap(), 1, 1]);
            assert!(share(at, len / 2 + GRAIN).is_none() || len == GRAIN, "a part of one");
            read.push((span, seen_by_the_title(at, len), round));
        }
        blocks.iter().for_each(|&(at, len)| pager::a_block_back(at, len as u64));
        assert_eq!(there(arena, ARENA), [0; 3]);
        let whole = pager::a_block(8 << 20);
        assert!(blocks.iter().any(|&(at, _)| (whole..whole + (8 << 20)).contains(&at)), "over what moved");
        fill(whole, 8 << 20);
        for (span, bytes, made) in &read {
            assert!(
                seen_by_the_card(host, &card, span) == *bytes,
                "round {round}: what the card still reads of round {made}"
            );
        }
        assert!((whole..whole + (8 << 20)).step_by(PAGE).all(|at| word(at).load(Relaxed) == pattern(at)));
        let cut: Vec<usize> = parts(whole, 8 << 20).map(|(from, to)| to - from).collect();
        assert!(cut.len() > 5 && cut.iter().sum::<usize>() == 8 << 20, "{cut:?}");
        let pages = [(whole + PAGE, whole + (8 << 20) - PAGE)];
        assert_eq!(given_up(&pages).len(), cut.len());
        crate::memory::streamed::chunks::give_up(&pages);
        assert_eq!(
            [whole, whole + (8 << 20) - PAGE].map(|at| word(at).load(Relaxed)),
            [whole, whole + (8 << 20) - PAGE].map(pattern)
        );
        fill(whole, 8 << 20);
        pager::a_block_back(whole, 8 << 20);
    }
    let figures = slabs::figures();
    assert!(figures.slabs >= 3, "what the card still reads keeps its place");
    drop(read);
    let figures = slabs::figures();
    assert_eq!((figures.slabs <= 3, figures.free_mb), (true, figures.slabs as u64 * (slabs::SLAB as u64 >> 20)));
}

#[test]
fn a_block_that_moved_comes_back_to_the_arena() {
    if !is_the_child() {
        in_a_process_of_its_own(module_path!(), "a_block_that_moved_comes_back_to_the_arena", true);
        return;
    }
    crate::host::install_warp();
    blocks_come_and_go(crate::host::host().expect("the software card"));
}

#[test]
#[ignore = "opens a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
fn a_block_that_moved_comes_back_to_the_arena_on_a_card_of_this_pc() {
    blocks_come_and_go(crate::host::host().expect("a card"));
}

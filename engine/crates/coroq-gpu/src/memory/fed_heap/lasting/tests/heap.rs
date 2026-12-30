// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::RwLock;

use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};
use windows_sys::Win32::System::Memory::MEM_RESERVE;

use super::super::in_card::Items;
use super::super::taken_items::{self, Laid};
use super::*;
use crate::memory::fed_heap::{cards_own, fetched, hooked, written};
use crate::memory::{alias_pool::tiles::tests::Card as Reader, regions, shadow};
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const AT: usize = 0x3000_0000;
const BLOCK: usize = 14 << 20;
const FROM: usize = (2 << 20) + (64 << 10);
const LEN: usize = (9 << 20) + (36 << 10);
const OWN: usize = 5 * PAGE;
const BETWEEN_SENDS: usize = 6_000;
const POOLS: [(usize, usize, usize); 5] =
    [(64, 912, 3_200), (2_919_464, 8, 30_000), (3_559_464, 1580, 1_500), (5_929_476, 96, 1_400), (6_363_876, 256, 8_000)];
static LAID: OnceLock<Laid> = OnceLock::new();

fn laid_out(lasting: usize) {
    let items = POOLS.map(|(at, size, count)| Items { at: lasting + at, size, count });
    let used = items.map(|items| vec![1u8; items.count].leak().as_ptr() as usize);
    taken_items::laid_out(lasting, LEN, &items, &used);
    assert!(LAID.set(Laid::new((lasting, lasting + LEN), &items, &used).expect("laid out")).is_ok());
}

fn noted(at: usize, len: usize) {
    let Some(laid) = LAID.get() else { return };
    let mut next = at;
    while next < at + len {
        next = match laid.item(next) {
            Some((_, (item, end))) => {
                taken_items::taken(item);
                end
            }
            None => next + 4,
        };
    }
}

fn put(at: usize, len: usize, seed: u32) {
    noted(at, len);
    let words = unsafe { std::slice::from_raw_parts_mut(at as *mut u32, len / 4) };
    words.iter_mut().enumerate().for_each(|(k, word)| *word = seed ^ (k as u32).wrapping_mul(0x9E37_79B9));
}

fn bytes_at(at: usize, len: usize) -> &'static [u8] {
    unsafe { std::slice::from_raw_parts(at as *const u8, len) }
}

fn changed_and_put_back(at: usize, len: usize, seed: u32) {
    let before = bytes_at(at, len).to_vec();
    put(at, len, seed);
    written(at, len, Event::WriteBack);
    unsafe { std::ptr::copy_nonoverlapping(before.as_ptr(), at as *mut u8, len) };
}

#[test]
fn the_card_holds_the_lasting_data_whatever_goes_up_beside_it() {
    const NAME: &str = "the_card_holds_the_lasting_data_whatever_goes_up_beside_it";
    const BY_ITEMS: &str = "COROQ_LASTING_TAKEN_ITEMS";
    const ASKED: [&str; 5] = [SWITCH, "COROQ_SHARED_MEMORY_IN_PLACE", "COROQ_TURNS", "COROQ_HEAP_FETCHED", BY_ITEMS];
    if !is_the_child() {
        let both = format!("{SWITCH}:6f,{BY_ITEMS}:3f");
        for asked in [
            ["1", "1", "", "0", "0"],
            ["2", "1", "", "0", "0"],
            ["2", "0", "", "0", "0"],
            ["2", "1", "COROQ_LASTING_CHANGED_PAGES:3f", "0", "0"],
            ["0", "1", "", "0", "0"],
            ["1", "1", "", "all", "0"],
            ["2", "1", "", "all", "0"],
            ["1", "0", "", "all", "0"],
            ["1", "1", "COROQ_HEAP_FETCHED:3f", "all", "0"],
            ["0", "1", "COROQ_HEAP_FETCHED:3f", "all", "0"],
            ["2", "1", "", "0", "1"],
            ["2", "1", "", "0", "2"],
            ["1", "0", "", "0", "1"],
            ["1", "0", "", "all", "1"],
            ["1", "1", "", "all", "2"],
            ["1", "1", "COROQ_LASTING_TAKEN_ITEMS:3f", "0", "1"],
            ["1", "1", &both, "all", "1"],
        ] {
            let output = a_process_for(module_path!(), NAME, true).envs(ASKED.into_iter().zip(asked)).output();
            let output = output.expect("the test in a process of its own");
            let [said, wrong] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{asked:?}: {said}\n{wrong}");
            said.lines().filter(|line| line.contains("sent up")).for_each(|line| println!("{asked:?}: {line}"));
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a host");
    let view = View::of(crate::memory::unified::memory_for_both(BLOCK), BLOCK, AT);
    let title = view.at;
    put(title, BLOCK, 0x1111_1111);
    regions::reserved(title, BLOCK, MEM_RESERVE, regions::GRAPHICS_HEAP, 0x8404, false);
    hooked();
    crate::textures::views::title_pages::title_memory_view(title, BLOCK, view.section as usize, 0);
    shadow::register(title, title as u64, BLOCK as u64);
    let heap = shadow::find(title as u64, BLOCK as u64).expect("the fed heap");
    let mapped = crate::host::gpu_upload::fed_heap_direct();
    assert_eq!(heap.fed_mapping().is_some(), mapped);

    let there = host.read_back_buffer(crate::memory::host_pools::Pool::ReadBack, BLOCK as u64).expect("a buffer to read in");
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    let reader = Reader::new(host);
    let the_card_holds_the_same = |what: &str| {
        host.execute(&[]);
        assert!(crate::host::idle(), "{what}");
        let from = heap.offset(title as u64);
        reader.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, &heap.buffer, from, BLOCK as u64) });
        let (card, now) = (bytes_at(seen as usize, BLOCK), bytes_at(title, BLOCK));
        let apart: Vec<usize> = (0..BLOCK).step_by(4).filter(|&k| card[k..k + 4] != now[k..k + 4]).collect();
        assert!(apart.is_empty(), "{what}: {} words otherwise, {:#x} to {:#x}", apart.len(), apart[0], apart[apart.len() - 1]);
    };
    let (others, at) = host.upload_buffer(crate::memory::host_pools::Pool::Upload, OWN as u64).expect("upload memory");
    unsafe { std::ptr::write_bytes(at, 0xA7, OWN) };
    let lasting = title + FROM;
    laid_out(lasting);
    let announced = || written(lasting, LEN, Event::WriteBack);
    let mut seed = Seed(0x2545_F491);
    let mut by_the_card = false;
    announced();
    the_card_holds_the_same("at first");
    for round in 0..36u32 {
        crate::diag::turns::of_a_replay(round);
        for _ in 0..seed.next(24) {
            let len = 4 * (1 + seed.next(3 * PAGE / 4));
            put(lasting + 4 * seed.next((LEN - len) / 4), len, round << 20 | len as u32);
        }
        for _ in 0..seed.next(6) {
            let len = 4 * (1 + seed.next(300));
            changed_and_put_back(lasting + 4 * seed.next((LEN - len) / 4), len, !round);
            by_the_card |= fetched::queued();
        }
        let own = lasting + 4 * seed.next((LEN - OWN) / 4);
        if round % 6 == 2 {
            cards_own(&[(own, own + OWN)]);
            put(own + PAGE, 2 * PAGE, round);
            announced();
            host.execute(&[]);
            assert!(crate::host::idle(), "round {round}");
            let to = heap.offset(own as u64);
            reader.run(host, |list| unsafe { list.CopyBufferRegion(&heap.buffer, to, &others, 0, OWN as u64) });
            if round % 4 == 2 {
                announced();
            }
            cards_own(&[]);
        }
        announced();
        if round % 3 != 0 {
            the_card_holds_the_same(&format!("round {round}"));
        }
    }

    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let list = host.new_list().expect("a list");
    list.close();
    [3, 4, 700].into_iter().for_each(|page| put(lasting + page * PAGE, 64, 1));
    announced();
    unsafe { host.graphics().0.Wait(&gate, 1) }.expect("the card waits");
    assert_ne!(host.execute_own(&list).0, 0);
    [3, 9].into_iter().for_each(|page| put(lasting + page * PAGE + 16, 64, 2));
    announced();
    unsafe { gate.Signal(1) }.expect("the card goes on");
    the_card_holds_the_same("after a submission held back");

    let (stop, left, gate) = (AtomicBool::new(false), AtomicUsize::new(0), RwLock::new(()));
    let by_items = taken_items::wanted();
    for round in 0..6u32 {
        stop.store(false, SeqCst);
        std::thread::scope(|threads| {
            for k in 0..3usize {
                let (stop, left, gate) = (&stop, &left, &gate);
                threads.spawn(move || {
                    let mut seed = Seed(round * 5 + k as u32);
                    while !stop.load(SeqCst) {
                        if left.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_err() {
                            std::thread::yield_now();
                            continue;
                        }
                        let page = seed.next(40) * 3 + k;
                        let _written_before_the_next_announcement = by_items.then(|| gate.read().expect("no thread failed"));
                        changed_and_put_back(lasting + page * 5 * PAGE + 256 * k, 256, seed.0);
                    }
                });
            }
            for turn in 0..12 {
                left.store(BETWEEN_SENDS, SeqCst);
                put(lasting + (600 + turn) * PAGE, 128, round + turn as u32);
                announced();
                by_items.then(|| drop(gate.write().expect("no thread failed")));
                host.execute(&[]);
            }
            stop.store(true, SeqCst);
        });
        announced();
        the_card_holds_the_same(&format!("beside three threads, round {round}"));
    }

    let sums = SUMS.each_ref().map(|n| n.load(Relaxed));
    let [pages, later, otherwise] = LOOKED.each_ref().map(|n| n.load(Relaxed));
    println!(
        "sent up: compared {} times, {:.1} KB each, {} times whole; left alone {}; read back {pages} pages, {later} later",
        sums[COMPARED],
        sums[BYTES] as f64 / 1024.0 / sums[COMPARED].max(1) as f64,
        sums[WHOLE],
        sums[LEFT_ALONE]
    );
    assert_eq!(by_the_card, std::env::var("COROQ_HEAP_FETCHED").is_ok_and(|asked| asked == "all"));
    let turns = std::env::var("COROQ_TURNS").unwrap_or_default().contains(SWITCH);
    assert_eq!(sums[COMPARED] > 0, asked() != Asked::No);
    assert_eq!(sums[LEFT_ALONE] > 0, turns);
    assert_eq!((pages > 0, otherwise), (asked() == Asked::Checked && mapped, 0));
    let [compared, outside] = taken_items::since_the_start();
    println!("sent up by the items taken: {compared} times, {outside} bytes changed elsewhere");
    assert_eq!((compared > 0, outside), (by_items, 0));
    if sums[COMPARED] > 0 && !turns {
        assert_eq!(sums[WHOLE], 2);
        assert!(sums[BYTES] / sums[COMPARED] < LEN as u64 / 8, "{} bytes", sums[BYTES]);
    }
}

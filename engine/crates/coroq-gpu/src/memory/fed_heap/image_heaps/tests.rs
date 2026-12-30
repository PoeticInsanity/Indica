// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::*;

use crate::diag::turns;
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::fed_heap::{self, Event};
use crate::memory::host_pools::Pool;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

#[test]
fn it_is_off_unless_asked_for_where_the_processor_writes_the_card() {
    assert!(wanted(Some(" 1 "), true) && !wanted(Some("1"), false));
    assert!([None, Some(""), Some("0"), Some("auto")].iter().all(|asked| !wanted(*asked, true)));
}

#[test]
fn a_piece_knows_what_was_cut_before_it_was_taken() {
    let piece = Piece::new();
    assert_eq!(piece.cut_before(0, 16), None, "none is being filled");
    piece.taken(0x1_0000, 0x2_0080, 7);
    let within = [(0x1_0000, 0x2_0080), (0x1_0040, 0x1_0080), (0x2_0070, 0x2_0080)];
    assert_eq!(within.map(|(from, to)| piece.cut_before(from, to)), [Some(7); 3]);
    let across = [(0xfff0, 0x1_0010), (0x2_0070, 0x2_0090), (0x2_0080, 0x2_0090), (0, 0x3_0000)];
    assert_eq!(across.map(|(from, to)| piece.cut_before(from, to)), [None; 4]);
    piece.taken(0x2_0080, 0x3_0100, 9);
    assert_eq!([(0x1_0040, 0x1_0080), (0x2_0080, 0x2_0090)].map(|(a, b)| piece.cut_before(a, b)), [None, Some(9)]);
    piece.taken(1 << 32, (1 << 32) + 64, 10);
    assert_eq!(piece.cut_before(0, 64), None, "too far to be noted");
}

#[test]
fn the_pieces_of_the_last_three_images_are_known() {
    let around = Around::new();
    let (whole, end) = (0x3000..0x9_0000, u64::from(u32::MAX));
    assert!(around.in_turn(&whole).is_empty(), "none was taken yet");
    let piece = |image: usize| 0x3000 + (image % 3) * 0x1000;
    for image in 0..5 {
        around.takes(&[(0x10_0000 + image, 16), (piece(image), 0x1000), (usize::MAX - 8, 16)]);
        let known = around.in_turn(&whole);
        assert_eq!(known.len(), (image + 1).min(3));
        assert_eq!(known.last().map(|range| range.start), Some(piece(image) as u64), "the last one taken is told last");
    }
    assert_eq!(around.in_turn(&whole), [0x5000..0x6000, 0x3000..0x4000, 0x4000..0x5000]);
    assert_eq!(around.in_turn(&(0x10_0000..end)), [0x10_0002..0x10_0012, 0x10_0003..0x10_0013, 0x10_0004..0x10_0014]);
    around.takes(&[(0, 0), (0x4000, 0x1000), (0, 0)]);
    assert_eq!(around.in_turn(&whole), [0x3000..0x4000, 0x4000..0x5000]);
}

const AT: usize = 0x3400_0000;
const PIECE: usize = 0x5_0080;
const PIECES: usize = 2;
const BLOCK: usize = 0x20_0000;
const FILLINGS: usize = 24;
const THREADS: usize = 4;

fn block() -> &'static mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(AT as *mut u8, BLOCK) }
}

fn places(filling: usize) -> [(usize, usize); HEAPS] {
    std::array::from_fn(|heap| (AT + (PIECES * heap + filling % PIECES) * PIECE, PIECE))
}

struct Seen {
    card: Card,
    there: windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    heap: windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    bytes: *const u8,
}

impl Seen {
    fn new(host: &crate::host::Host, heap: windows::Win32::Graphics::Direct3D12::ID3D12Resource) -> Seen {
        let there = host.read_back_buffer(Pool::ReadBack, BLOCK as u64).expect("a buffer to read in");
        let mut bytes = std::ptr::null_mut();
        unsafe { there.Map(0, None, Some(&mut bytes)) }.expect("mapped");
        Seen { card: Card::new(host), there, heap, bytes: bytes.cast() }
    }

    fn otherwise(&self, host: &crate::host::Host) -> Option<(usize, u8, u8)> {
        self.card.run(host, |list| unsafe { list.CopyBufferRegion(&self.there, 0, &self.heap, 0, BLOCK as u64) });
        let seen = unsafe { std::slice::from_raw_parts(self.bytes, BLOCK) };
        let title = block();
        (0..BLOCK).find(|&at| seen[at] != title[at]).map(|at| (at, seen[at], title[at]))
    }
}

fn filled((base, len): (usize, usize), cursor: &AtomicUsize, dice: &mut impl FnMut(usize) -> usize, event: Event) -> bool {
    let most = [16, 92, 700, 9_000][dice(4)];
    let size = (1 + dice(most)).next_multiple_of(4);
    let at = cursor.fetch_add(size, SeqCst);
    if at + size > len / 2 {
        return false;
    }
    let from = if dice(2) == 0 { base + at } else { base + len - at - size };
    for byte in &mut block()[from - AT..from - AT + size] {
        *byte = dice(256) as u8;
    }
    fed_heap::written(from, size, event);
    true
}

fn card_holds_every_filling(host: &crate::host::Host, on: bool, turns_change: bool) {
    let shadow = crate::memory::shadow::find(AT as u64, BLOCK as u64).expect("the fed heap");
    let seen = Seen::new(host, shadow.buffer.clone());
    let mut held = [0usize; 2];
    for filling in 0..FILLINGS {
        if turns_change {
            turns::of_a_replay(filling as u32);
        }
        let now = places(filling);
        taken(now);
        let this_turn = on && TURNS.on();
        let cursors: [AtomicUsize; HEAPS] = [const { AtomicUsize::new(0) }; HEAPS];
        let (over, rounds) = (AtomicBool::new(false), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                let (cursors, over, rounds) = (&cursors, &over, &rounds);
                scope.spawn(move || {
                    let mut x = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul((filling * THREADS + thread + 1) as u64);
                    let mut dice = |most: usize| {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        ((x >> 11) % most as u64) as usize
                    };
                    let events = [Event::WriteBack, Event::TransientRelease, Event::TransientKick, Event::Flip];
                    let mut left = [true; HEAPS];
                    while left.contains(&true) {
                        let (heap, event) = (dice(HEAPS), events[dice(4)]);
                        left[heap] = left[heap] && filled(now[heap], &cursors[heap], &mut dice, event);
                        rounds.fetch_add(1, SeqCst);
                        if dice(16) == 0 {
                            std::thread::yield_now();
                        }
                    }
                    over.store(true, SeqCst);
                });
            }
            while !over.load(SeqCst) {
                host.execute(&[]);
                fed_heap::cut(crate::host::started() + 1);
                let since = rounds.load(SeqCst);
                while rounds.load(SeqCst) < since + 40 && !over.load(SeqCst) {
                    std::hint::spin_loop();
                }
                held[usize::from(fed_heap::queued())] += usize::from(this_turn == on);
            }
        });
        host.execute(&[]);
        fed_heap::cut(crate::host::started() + 1);
        assert!(fed_heap::direct::post_cut() && !fed_heap::queued());
        let (base, len) = now[filling % HEAPS];
        block()[base - AT + len / 2..][..64].fill(filling as u8);
        fed_heap::written(base + len / 2, 64, Event::WriteBack);
        assert_eq!(fed_heap::queued(), !this_turn, "filling {filling}: cut and not sent, this piece alone goes in place");
        let outside = AT + PIECES * HEAPS * PIECE + 256 * filling;
        block()[outside - AT..][..64].fill(!filling as u8);
        fed_heap::written(outside, 64, Event::WriteBack);
        assert!(fed_heap::queued(), "filling {filling}: what is in no piece waits as before");
        host.execute(&[]);
        assert!(crate::host::idle());
        assert_eq!(seen.otherwise(host), None, "filling {filling}: the first byte the card has otherwise");
    }
    println!("image heaps: submissions held with nothing queued, with something queued: {held:?}");
    match (on, turns_change) {
        (true, false) => assert!(held[0] > 0 && held[1] == 0, "all of it in place: {held:?}"),
        (true, true) => assert!(held[0] > 0, "in place one image in two: {held:?}"),
        (false, _) => assert!(held[1] > 0, "queued: {held:?}"),
    }
}

#[test]
fn the_card_holds_what_fills_a_piece_while_submissions_wait_to_be_sent() {
    const NAME: &str = "the_card_holds_what_fills_a_piece_while_submissions_wait_to_be_sent";
    if !is_the_child() {
        for (asked, in_place) in [("1", "1"), ("turns", "1"), ("0", "1"), ("1", "0")] {
            let mut test = a_process_for(module_path!(), NAME, true);
            test.env("COROQ_SHARED_MEMORY_IN_PLACE", in_place).env(SWITCH, if asked == "0" { "0" } else { "1" });
            if asked == "turns" {
                test.env("COROQ_TURNS", format!("{SWITCH}:1f"));
            }
            let output = test.output().expect("the test in a process of its own");
            let said = String::from_utf8_lossy(&output.stdout);
            let wrong = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success() && said.contains("1 passed"), "{asked} {in_place}: {said}\n{wrong}");
            for (_, line) in said.lines().filter_map(|line| line.split_once("image heaps: ")) {
                println!("image heaps, {asked} {in_place}: {line}");
            }
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a host");
    let title = unsafe { VirtualAlloc(AT as *const _, BLOCK, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    assert_eq!(title, AT);
    crate::memory::regions::reserved(AT, BLOCK, MEM_RESERVE, crate::memory::regions::GRAPHICS_HEAP, PAGE_READWRITE, false);
    fed_heap::hooked();
    crate::textures::views::title_pages::title_memory_view(AT, BLOCK, 1, 0);
    crate::memory::shadow::register(AT, AT as u64, BLOCK as u64);
    assert!(crate::memory::shadow::find(AT as u64, BLOCK as u64).is_some_and(|heap| heap.fed()));
    fed_heap::written(AT, BLOCK, Event::WriteBack);
    host.execute(&[]);
    if !crate::host::gpu_upload::fed_heap_direct() {
        assert!(!on(), "where the processor does not write the card, nothing changes");
        println!("image heaps: not written in place here");
        return;
    }
    let turns_change = std::env::var_os("COROQ_TURNS").is_some();
    assert_eq!(on(), std::env::var(SWITCH).is_ok_and(|asked| asked == "1"));
    card_holds_every_filling(host, on(), turns_change);
}

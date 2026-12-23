// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::super::costs::uploads::copied;
use super::*;
use crate::memory::host_pools::Pool;
use crate::memory::staging::{Piece, Staging};

const MB: u64 = 1 << 20;
const TARGET: u64 = 6_697;
const FLOOR: u64 = 512;

fn seen(used: u64, uploads: u64, free: u64) -> Look {
    let room = Room { available_mb: free, ..Room::UNKNOWN };
    Look::of([used * MB, TARGET * MB], false, uploads * MB, &room, free < FLOOR, Judge::Commit)
}

fn steps(watch: &mut Watch, from_s: u64, left: bool, looks: &[Look]) -> Vec<Step> {
    looks.iter().zip(from_s..).map(|(look, s)| watch.second(s * 1_000, left, look)).collect()
}

#[test]
fn the_card_has_to_be_full_five_seconds_in_a_row() {
    let (full, under) = (seen(TARGET, 760, 9_000), seen(TARGET - 1, 760, 9_000));
    let mut watch = Watch::new();
    let nearly = [full, full, full, full, under, full, full, full, full];
    assert!(steps(&mut watch, 0, false, &nearly).iter().all(|step| *step == Step::Stays));
    assert_eq!(steps(&mut watch, 9, false, &[full]), [Step::Turns(true)]);
    let lowered = Look { lowered: true, ..full };
    let said = steps(&mut Watch::new(), 0, false, &[lowered; 60]);
    assert!(said.iter().all(|step| *step == Step::Stays), "Windows' commit is short, not the card");
}

#[test]
fn a_pc_without_the_room_for_it_keeps_it_on_the_card() {
    let mut watch = Watch::new();
    let tight = [seen(TARGET, 378, 378 + FLOOR - 1); 60];
    let said = steps(&mut watch, 0, false, &tight);
    assert!(said[..4].iter().all(|step| *step == Step::Stays) && said[4..].iter().all(|step| *step == Step::Waits));
    let pressed = Look { short: true, ..seen(TARGET, 378, 30_000) };
    assert_eq!(steps(&mut watch, 60, false, &[pressed]), [Step::Waits], "RAM to spare and no commit left");
    assert_eq!(steps(&mut watch, 61, false, &[seen(TARGET, 378, 378 + FLOOR)]), [Step::Turns(true)]);
}

#[test]
fn it_leaves_the_card_on_the_pcs_that_do_well_and_on_none_that_is_short() {
    use crate::memory::commit::pcs::{CASES, Case};
    const IN_USE: u64 = 250;
    for Case { name, room, pressed, short, .. } in CASES {
        let small = small_pc(room.total_mb);
        assert_eq!(small, name.starts_with("16 GB"), "{name}");
        let needs = IN_USE + 4 * if small { 32 } else { 128 };
        let look = Look::of([TARGET * MB; 2], false, needs * MB, &room, short, Judge::Commit);
        assert_eq!(look.card_full() && look.pc_has_room(), !pressed && !short, "{name}");
    }
    assert!(!small_pc(0), "not known");
}

#[test]
fn it_goes_back_only_when_the_pc_is_short_and_the_card_has_the_room() {
    let turned = || {
        let mut watch = Watch::new();
        assert_eq!(steps(&mut watch, 0, false, &[seen(TARGET, 760, 9_000); 5]).last(), Some(&Step::Turns(true)));
        watch
    };
    let stays = |look: Look| steps(&mut turned(), 5, true, &[look; 300]).iter().all(|step| *step == Step::Stays);
    assert!(stays(seen(TARGET - 760, 760, 300)), "as many textures would go to the PC instead");
    assert!(stays(seen(4_000, 760, 600)), "the PC is not short");
    let back = steps(&mut turned(), 5, true, &[seen(TARGET - 761, 760, 300); 300]);
    assert_eq!(back.iter().position(|step| *step == Step::Turns(false)), Some(59), "a minute after the turn before");
}

struct Ride {
    turns: u64,
    out: u64,
    least_free: u64,
}

const IN_USE: u64 = 250;
const ON_CARD: u64 = 544;

fn ride(wanted: [u64; 4], spare: u64, small_pc: bool, rule: bool) -> Ride {
    let needs = IN_USE + if small_pc { 128 } else { 512 };
    let mut watch = Watch::new();
    let (mut left, mut behind) = (false, 0);
    let mut ride = Ride { turns: 0, out: 0, least_free: u64::MAX };
    for second in 0..1_200u64 {
        let here = wanted[(second / 300) as usize] + if left { behind } else { ON_CARD };
        ride.out = here.saturating_sub(TARGET);
        let free = spare.saturating_sub(ride.out + if left { needs } else { 0 });
        ride.least_free = ride.least_free.min(free);
        behind = behind * 2 / 3;
        let step = watch.second(second * 1_000, left, &seen((here + second * 37 % 100).min(TARGET + 190), needs, free));
        if let (true, Step::Turns(to_pc)) = (rule, step) {
            (left, behind) = (to_pc, if to_pc { ON_CARD } else { 0 });
        }
    }
    ride.turns = if rule { watch.turns } else { 0 };
    ride
}

#[test]
fn a_ride_turns_once_at_the_most_and_never_leaves_the_pc_short() {
    let (series_s, series_x) = ([3_900, 5_000, 4_800, 5_300], [5_500, 7_440, 7_100, 7_460]);
    for (small_pc, needs) in [(true, 378), (false, 762)] {
        let mut turned = Vec::new();
        for spare in (0..=12_000).step_by(50) {
            assert_eq!(ride(series_s, spare, small_pc, true).turns, 0, "the card is not full, {spare} MB");
            let (without, with) = (ride(series_x, spare, small_pc, false), ride(series_x, spare, small_pc, true));
            assert!(with.turns <= 1, "{spare} MB: {} turns", with.turns);
            if with.turns == 1 {
                turned.push(spare);
                assert!(with.least_free >= FLOOR, "{spare} MB: {} MB of RAM left", with.least_free);
                assert_eq!(without.out - with.out, ON_CARD, "{spare} MB: that much less leaves the card");
            }
        }
        let first = *turned.first().expect("a PC with the room");
        let out = 7_100 + ON_CARD - TARGET;
        assert!((out + needs + FLOOR..out + needs + FLOOR + 50).contains(&first), "from {first} MB");
        assert_eq!(turned.len() as u64, (12_000 - first) / 50 + 1, "every PC with more has it too");
    }
}

const CHILD: &str = "COROQ_TEST_FULL_CARD";

fn alone(name: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let filter = format!("{}::{name}", module_path!().split_once("::").expect("a module").1);
    let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", &filter, "--nocapture", "--test-threads=1"])
        .envs([(CHILD, "1"), ("COROQ_D3D12_WARP", "1"), ("COROQ_PC_HEAP_GRAIN", "1"), ("COROQ_GPU_UPLOAD_HEAPS", "none")])
        .env_remove("COROQ_CARD_AS")
        .output()
        .expect("the test in a process of its own");
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && said.contains("1 passed"),
        "{}\n{said}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

fn kind_of(buffer: &ID3D12Resource) -> D3D12_HEAP_TYPE {
    let mut heap = D3D12_HEAP_PROPERTIES::default();
    unsafe { buffer.GetHeapProperties(Some(&mut heap), None) }.expect("where it lies");
    heap.Type
}

fn piece(staging: &mut Staging) -> Piece {
    let mut made = None;
    loop {
        match staging.cut_from(64 << 10, &mut made) {
            Ok(piece) => return piece,
            Err(want) => made = Some(want.make().expect("an arena")),
        }
    }
}

#[test]
fn what_was_sent_before_the_turn_is_read_whole_after_it() {
    if !alone("what_was_sent_before_the_turn_is_read_whole_after_it") {
        return;
    }
    const BYTES: u64 = MB;
    const PLAIN: D3D12_HEAP_TYPE = D3D12_HEAP_TYPE_UPLOAD;
    const IN_PC: D3D12_HEAP_TYPE = D3D12_HEAP_TYPE_CUSTOM;
    crate::host::install_warp();
    gpu_upload::may_leave_for_a_test();
    let host = crate::host::host().expect("the software card");
    let filled = |seed: u8| {
        let (buffer, at) = host.upload_buffer(Pool::Upload, BYTES).expect("upload memory");
        for (i, b) in unsafe { std::slice::from_raw_parts_mut(at, BYTES as usize) }.iter_mut().enumerate() {
            *b = seed ^ (i / 7) as u8;
        }
        buffer
    };
    let behind = || pools()[Kind::Upload as usize].behind().0;
    let mut staging = Staging::new("a test's upload memory", |_, _| {});
    let first = piece(&mut staging);
    let before = filled(0x31);
    let (for_long, _) = host.upload_for_long(Pool::Upload, BYTES).expect("upload memory");
    let (table, _) = host.upload_buffer(Pool::Bind, BYTES).expect("upload memory");
    assert!(crate::memory::heaps::is_piece(&before.cast().expect("an object")));
    for apart in [&for_long, &table] {
        assert!(!crate::memory::heaps::is_piece(&apart.cast().expect("an object")), "it would keep a whole heap");
    }
    assert_eq!([&before, &for_long, &table, &first.buffer].map(kind_of), [PLAIN; 4]);

    turn(true);
    assert_eq!(behind(), 1, "only the heap with pieces in use stays");
    let after = filled(0x32);
    let second = piece(&mut staging);
    let (table, _) = host.upload_buffer(Pool::Bind, BYTES).expect("upload memory");
    assert_eq!([&after, &second.buffer, &table].map(kind_of), [IN_PC, IN_PC, PLAIN]);
    assert_eq!(staging.off_card(), [Some(false), Some(true)], "its piece was not sent yet");
    staging.taken(first.arena, 0);
    drop(first);
    let third = piece(&mut staging);
    assert_eq!((staging.off_card(), third.arena), (vec![None, Some(true)], second.arena));

    let device: ID3D12Device3 = host.device.cast().expect("ID3D12Device3");
    let back = host.read_back_buffer(Pool::ReadBack, 2 * BYTES).expect("a read-back buffer");
    let copies = [(&back, 0, &before, 0), (&back, BYTES, &after, 0)];
    copied(&device, D3D12_COMMAND_LIST_TYPE_COPY, 1, &copies, BYTES);
    let mut at = std::ptr::null_mut();
    unsafe { back.Map(0, None, Some(&mut at)) }.expect("mapped");
    let read = unsafe { std::slice::from_raw_parts(at.cast::<u8>(), 2 * BYTES as usize) };
    for (seed, read) in [0x31u8, 0x32].into_iter().zip(read.chunks(BYTES as usize)) {
        assert!(read.iter().enumerate().all(|(i, b)| *b == seed ^ (i / 7) as u8), "{seed:#x}");
    }

    drop(before);
    assert_eq!(behind(), 0, "it goes with its last piece");
    turn(false);
    assert_eq!(kind_of(&filled(0x33)), PLAIN);
}

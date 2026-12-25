// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};

use super::super::object_direct::taken_for_test as counted;
use super::super::{Shadow, find, let_go_taken, register, unregister};
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::host_pools::Pool;
use crate::memory::wc_heap::final_ranges::{self, Lock, Resource};
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const AT: usize = 0x3000_0000;
const LENGTHS: [usize; 4] = [768 << 10, 768 << 10, 16 << 10, 4 << 10];
const APART: usize = 1 << 20;
const BLOCK: usize = LENGTHS.len() * APART;
const GPU_WRITES: u16 = 0x88;
const OWN_MEMORY: u16 = 4;

fn member(of_a_ring: bool, n: usize) -> Resource {
    let (memory, len) = (AT + n * APART, LENGTHS[n]);
    let rings = |entering: bool| {
        if of_a_ring {
            final_ranges::ring_filling(entering);
            final_ranges::taken_rings_making(entering);
        }
    };
    rings(true);
    final_ranges::creating(GPU_WRITES, OWN_MEMORY, true, false);
    register(n + 1, memory as u64, len as u64);
    let resource = Resource { mem_flags: OWN_MEMORY, bind: GPU_WRITES, memory, len };
    final_ranges::created(resource, false);
    final_ranges::create_ended(true);
    rings(false);
    resource
}

fn put(at: usize, len: usize, seed: u32) {
    let words = unsafe { std::slice::from_raw_parts_mut(at as *mut u32, len / 4) };
    words.iter_mut().enumerate().for_each(|(n, word)| *word = seed ^ (n as u32).wrapping_mul(0x9E37_79B9));
}

fn rewritten(resource: Resource, parts: &[(usize, usize)], seed: u32) {
    let lock = Lock { ptr: resource.memory, size: resource.len, mode: 2, resource: Some(resource) };
    final_ranges::locked(lock);
    parts.iter().for_each(|&(from, len)| put(resource.memory + from, len, seed));
    final_ranges::unlocking(lock);
}

fn bytes_at(at: usize, len: usize) -> Vec<u8> {
    unsafe { std::slice::from_raw_parts(at as *const u8, len) }.to_vec()
}

fn copy_of(resource: Resource) -> std::sync::Arc<Shadow> {
    find(resource.memory as u64, resource.len as u64).expect("a copy")
}

#[test]
fn the_card_reads_what_the_title_writes_in_the_members_of_a_ring() {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    const NAME: &str = "the_card_reads_what_the_title_writes_in_the_members_of_a_ring";
    const MEM_WRITE_WATCH: u32 = 0x20_0000;
    const SWITCH: &str = "COROQ_TAKEN_DIRECT";
    const ASKED: [&str; 3] = [SWITCH, "COROQ_TAKEN_CHANGED_PAGES", "COROQ_SHARED_MEMORY_IN_PLACE"];
    if !is_the_child() {
        for asked in [["1", "0", "1"], ["1", "1", "1"], ["0", "0", "1"], ["0", "1", "1"], ["", "0", "1"], ["1", "1", "0"]] {
            let mut test = a_process_for(module_path!(), NAME, true);
            let output = test.envs(ASKED.into_iter().zip(asked)).output().expect("the test in a process of its own");
            let [said, wrong] = [&output.stdout, &output.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
            assert!(output.status.success() && said.contains("1 passed"), "{asked:?}: {said}\n{wrong}");
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a host");
    let kind = MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH;
    let title = unsafe { VirtualAlloc(AT as *const _, BLOCK, kind, PAGE_READWRITE) } as usize;
    assert_eq!(title, AT);
    crate::memory::regions::reserved(title, BLOCK, 0x2000_3000, 0x283, 0x2404, false);
    let members = [member(true, 0), member(true, 1), member(true, 2), member(false, 3)];
    assert!(members.iter().all(|one| crate::memory::regions::in_taken(one.memory, one.len)), "the GPU owns them all");
    members.iter().for_each(|&one| rewritten(one, &[(0, one.len)], one.memory as u32));

    let asked = |name: &str| std::env::var(name).unwrap_or_default();
    let in_card = asked(SWITCH) == "1" && crate::host::gpu_upload::card_mapped();
    assert_eq!(crate::host::gpu_upload::taken_direct(), in_card);
    assert_eq!(super::members(), members[..3].iter().map(|one| one.memory).collect::<Vec<_>>(), "a ring's members alone");
    let there = host.read_back_buffer(Pool::ReadBack, BLOCK as u64).expect("a buffer to read in");
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    let card = Card::new(host);
    let the_card_reads_the_same = |what: &str| {
        host.execute(&[]);
        assert!(crate::host::idle(), "{what}");
        let copies = members.map(copy_of);
        card.run(host, |list| {
            for (n, (copy, one)) in copies.iter().zip(&members).enumerate() {
                let from = copy.offset(one.memory as u64);
                unsafe { list.CopyBufferRegion(&there, (n * APART) as u64, &copy.buffer, from, one.len as u64) };
            }
        });
        for (n, one) in members.iter().enumerate() {
            let (read, written) = (bytes_at(seen as usize + n * APART, one.len), bytes_at(one.memory, one.len));
            let apart = (0..one.len).filter(|&at| read[at] != written[at]).collect::<Vec<_>>();
            assert!(apart.is_empty(), "{what}, member {n}: {} bytes otherwise, the first at {:#x}", apart.len(), apart[0]);
        }
    };
    drop(members.map(copy_of));
    the_card_reads_the_same("at their first use");
    for (n, &one) in members.iter().enumerate() {
        assert_eq!(copy_of(one).object_direct.is_some(), in_card && n < 3, "member {n}");
    }
    counted();
    for round in 0..12u32 {
        for (n, &one) in members.iter().enumerate() {
            let at = (round as usize * 0x1_1040 + n * 0x300) % (one.len - 0x200) & !3;
            let some = [(at, 0x200), (0, 64), (one.len - 64, 64)];
            let all = [(0, one.len)];
            let nothing: [(usize, usize); 0] = [];
            let parts: &[(usize, usize)] = match (round as usize + n) % 4 {
                0 => &all,
                3 => &nothing,
                _ => &some,
            };
            rewritten(one, parts, round << 20 | n as u32);
        }
        the_card_reads_the_same(&format!("round {round}"));
    }
    let [in_place, not_sent_yet, still_read, other_turn] = counted();
    assert_eq!((in_place > 0, not_sent_yet, still_read, other_turn), (in_card, 0, 0, 0));

    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let list = host.new_list().expect("a list");
    list.close();
    rewritten(members[2], &[(0, 256)], 1);
    unsafe { host.graphics().0.Wait(&gate, 1) }.expect("the card waits");
    let (held_back, _) = host.execute_own(&list);
    assert_ne!(held_back, 0);
    rewritten(members[2], &[(128, 256)], 2);
    let [in_place, _, still_read, _] = counted();
    unsafe { gate.Signal(1) }.expect("the card goes on");
    assert_eq!([in_place, still_read], [u64::from(in_card); 2], "not under a submission that may read the bytes before");
    the_card_reads_the_same("after a submission held back");

    let one = members[1];
    let old = copy_of(one);
    final_ranges::buffer_releasing(one);
    final_ranges::released(one.memory, 0);
    unregister(2, one.memory as u64);
    assert!(!let_go_taken(one.memory as u64), "let go already");
    assert_eq!(super::members().len(), 2);
    host.execute(&[]);
    assert!(crate::host::idle());
    drop(old);
}

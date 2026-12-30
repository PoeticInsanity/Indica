// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::*;
use crate::host::{HostList, transition};
use crate::memory::host_pools::Pool;
use crate::submission::barriers::{ACCESS_COMMON, GlobalBarrier, SYNC_ALL};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
use crate::submission::indirect::{clamp_into_parts, split_flags};

const EVERYTHING: GlobalBarrier = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] };
const PROGRAM: &str = "2561af9577c47289";
const MADE: [[u32; 3]; 4] = [[6, 1, 1], [200_000, 1, 1], [1 << 10, 1 << 10, 2], [7, 3, 1]];
const PART: u64 = 48;
const SPENT: u32 = u32::MAX;
const BYTES: u64 = 4096;
const COUNTERS: u64 = 1024;

fn fills(list: &HostList, card: &ID3D12Resource) {
    let card = card.clone();
    list.list.call(move |l| unsafe {
        let at = card.GetGPUVirtualAddress();
        let words: Vec<D3D12_WRITEBUFFERIMMEDIATE_PARAMETER> =
            (0..10).map(|word| D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: at + word * 4, Value: SPENT }).collect();
        l.ResourceBarrier(&[transition(&card, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST)]);
        l.WriteBufferImmediate(words.len() as u32, words.as_ptr(), None);
        l.ResourceBarrier(&[transition(&card, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON)]);
    });
}

#[test]
fn counters_nobody_reads_change_no_count_and_are_zeroed_for_the_first_that_does() {
    const NAME: &str = "counters_nobody_reads_change_no_count_and_are_zeroed_for_the_first_that_does";
    if !is_the_child() {
        for on in ["1", "0"] {
            let more = [(SWITCH, on), ("COROQ_D3D12_DEBUG", "1"), ("COROQ_CARD_TIMES", "0")];
            in_a_process_with(module_path!(), NAME, true, &more);
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::made().expect("the software card");
    let layer = host.device.cast::<ID3D12InfoQueue>().is_ok();
    let queue: ID3D12CommandQueue =
        unsafe { host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue");
    let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let (fed, words) = host.upload_buffer(Pool::Bind, BYTES).expect("the counts the title made");
    for (n, made) in MADE.iter().enumerate() {
        unsafe { words.cast::<[u32; 4]>().add(n).write([made[0], made[1], made[2], 0]) };
    }
    let back = host.read_back_buffer(Pool::Bind, BYTES).expect("a buffer to read");
    let mut seen = Vec::new();
    for (round, reads) in [false, true, false].into_iter().enumerate() {
        let list = host.new_list().expect("a list");
        list.list.begin(false);
        let card = list.card_budget.get_or_init(|| list.make_card_budget()).clone().expect("counters on the card");
        fills(&list, &card);
        list.list7.global_barrier(EVERYTHING);
        let launch = |n: usize| {
            let records = ((&fed, n as u64 * 16), 0x2_0000_0000 + n as u64 * 16);
            clamp_into_parts(&list, records, 4, (split_flags(PROGRAM), PROGRAM), None, &|_| {}).expect("bounded")
        };
        let mut slots: Vec<_> = [0, 1].map(launch).into();
        if reads {
            list.budget().expect("counters");
        }
        slots.extend([2, 3].map(launch));
        list.list7.global_barrier(EVERYTHING);
        for (n, (slot, at, _)) in slots.iter().enumerate() {
            let (from, at, to) = (slot.clone(), *at, back.clone());
            list.list.call(move |l| unsafe { l.CopyBufferRegion(&to, n as u64 * PART, &from, at, PART) });
        }
        let (from, to, zeroed) = (card.clone(), back.clone(), list.deferred().budget_zeroed);
        assert_eq!(zeroed, reads || !asked(), "round {round}");
        list.list.call(move |l| unsafe {
            let bound = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
            if zeroed {
                l.ResourceBarrier(&[transition(&from, bound, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            }
            l.CopyBufferRegion(&to, COUNTERS, &from, 0, 40);
            if zeroed {
                l.ResourceBarrier(&[transition(&from, D3D12_RESOURCE_STATE_COPY_SOURCE, bound)]);
            }
        });
        list.card_budget_out();
        let value = round as u64 + 1;
        unsafe {
            list.list.lifecycle().Close().expect("a list the card takes");
            queue.ExecuteCommandLists(&[Some(list.list.lifecycle().cast().expect("a list"))]);
            queue.Signal(&fence, value).expect("a signal");
            fence.SetEventOnCompletion(value, Default::default()).expect("done");
            host.device.GetDeviceRemovedReason().expect("the card goes on");
            let mut at = std::ptr::null_mut();
            back.Map(0, None, Some(&mut at)).expect("mapped");
            let counts = std::slice::from_raw_parts(at.cast::<[u32; 12]>(), MADE.len()).to_vec();
            let counters = at.cast::<u8>().add(COUNTERS as usize).cast::<[u32; 10]>().read();
            back.Unmap(0, None);
            let first = if reads || !asked() { 0 } else { SPENT };
            assert_eq!(counters[0], first, "round {round}: what a launch that reads them would find");
            seen.push(counts);
        }
        assert_eq!(host.log_messages(), None, "round {round}: what Direct3D says of the list");
    }
    let list = host.new_list().expect("a list");
    list.list.begin(false);
    list.budget_nobody_reads().expect("counters asked for, and no launch written");
    list.budget().expect("counters");
    list.card_budget_out();
    unsafe {
        list.list.lifecycle().Close().expect("a list the card takes");
        queue.ExecuteCommandLists(&[Some(list.list.lifecycle().cast().expect("a list"))]);
        queue.Signal(&fence, 4).expect("a signal");
        fence.SetEventOnCompletion(4, Default::default()).expect("done");
    }
    assert_eq!(host.log_messages(), None, "counters zeroed after a launch that was not written");
    let expected = |made: [u32; 3]| -> [u32; 12] {
        let kept = if made == MADE[2] { [0; 3] } else { made };
        std::array::from_fn(|at| match at % 3 {
            0 => kept[0].saturating_sub(at as u32 / 3 * 65_535).min(65_535),
            side => kept[side],
        })
    };
    assert_eq!(seen, vec![MADE.map(expected).to_vec(); 3]);
    println!("the debug layer listens: {layer}");
}

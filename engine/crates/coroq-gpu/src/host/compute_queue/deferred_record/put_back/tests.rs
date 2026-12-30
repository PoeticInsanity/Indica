// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::*;
use crate::host::compute_queue::copy_rows::Copied;
use crate::memory::host_pools::Pool;
use crate::submission::barriers::Wait;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const SIZE: u64 = 4096;

#[test]
fn a_buffer_is_given_back_apart_unless_the_next_wait_covers_it() {
    for (wait, enough) in [
        (Wait::CopyAfter.as_barrier(), true),
        (crate::submission::barriers::ORDER_ALL, true),
        (Wait::CopyBefore.as_barrier(), false),
        (Wait::ClampAfter.as_barrier(), false),
        (crate::submission::barriers::DISPATCH_TO_DISPATCH, false),
        (GlobalBarrier { sync: [SYNC_COPY, 0x80], access: [ACCESS_COPY_DEST, 0x80] }, false),
        (GlobalBarrier { sync: [SYNC_COPY, SYNC_ALL], access: [0x800, ACCESS_COMMON] }, false),
    ] {
        assert_eq!(covers(&wait), enough, "{wait:?}");
        let held = || Command::Barriers(Box::new(super::super::Held::new(&[wait], &[])));
        assert_eq!(covered(&[Command::Global(wait)]), enough);
        assert_eq!(covered(&[held()]), enough);
        assert!(!covered(&[Command::Dispatch(1, 1, 1), Command::Global(wait)]), "work before the wait");
    }
    assert!(!covered(&[]), "the wait is in the next part of the list, not seen from here");
}

#[test]
fn a_buffer_written_again_in_another_state_is_given_back_apart() {
    crate::host::install_warp();
    let host = crate::host::made().expect("the software card");
    let buffer = host.uav_buffer(Pool::Bind, SIZE).expect("a buffer");
    let wait = Command::Global(Wait::CopyAfter.as_barrier());
    let turned = |before, after| Command::Transition(buffer.clone(), before, after);
    let same = turned(D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON);
    let other = turned(D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST);
    assert!(covered(&[same, wait]));
    assert!(!covered(&[other, Command::Global(Wait::CopyAfter.as_barrier())]), "a state the wait knows nothing of");
}

#[test]
fn the_card_takes_a_copy_given_back_by_the_wait_behind_it() {
    const NAME: &str = "the_card_takes_a_copy_given_back_by_the_wait_behind_it";
    if !is_the_child() {
        for rows in ["0", "1"] {
            let more = [(SWITCH, "1"), ("COROQ_COPY_ROWS", rows), ("COROQ_D3D12_DEBUG", "1"), ("COROQ_CARD_TIMES", "0")];
            in_a_process_with(module_path!(), NAME, true, &more);
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::made().expect("the software card");
    let queue: ID3D12CommandQueue =
        unsafe { host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue");
    let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let (first, start) = host.upload_buffer(Pool::Bind, SIZE).expect("the first bytes");
    let bytes: Vec<u8> = (0..SIZE).map(|at| (at.wrapping_mul(31) ^ (at >> 5)) as u8).collect();
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len()) };
    let read = host.read_back_buffer(Pool::Bind, SIZE).expect("a buffer to read");
    let buffers: [ID3D12Resource; 3] = std::array::from_fn(|_| host.uav_buffer(Pool::Bind, SIZE).expect("a buffer"));
    for round in 1..=3u64 {
        let list = host.new_list().expect("a list");
        list.list.begin(false);
        let copied = |to: &ID3D12Resource, from: &ID3D12Resource, at: u64, title: [u64; 2]| {
            let copy = Copied { to: (to, at), from: (from, at), title: title.map(|a| a + at), bytes: SIZE / 2 };
            crate::submission::list::copied_at_once(&list, &copy);
        };
        let mut from = (&first, 0x10_0000);
        for (n, to) in buffers.iter().chain([&buffers[0]]).enumerate() {
            let title = 0x20_0000 + 0x10_0000 * n as u64;
            copied(to, from.0, 0, [title, from.1]);
            copied(to, from.0, SIZE / 2, [title, from.1]);
            from = (to, title);
        }
        crate::submission::barriers::wait(&list, Wait::CopyBefore);
        list.list.copy_buffer(&read, 0, &buffers[0], 0, SIZE);
        unsafe {
            list.list.lifecycle().Close().expect("a list the card takes");
            queue.ExecuteCommandLists(&[Some(list.list.lifecycle().cast().expect("a list"))]);
            queue.Signal(&fence, round).expect("a signal");
            fence.SetEventOnCompletion(round, Default::default()).expect("done");
            host.device.GetDeviceRemovedReason().expect("the card goes on");
            let mut at = std::ptr::null_mut();
            read.Map(0, None, Some(&mut at)).expect("the bytes");
            assert!(std::slice::from_raw_parts(at.cast::<u8>(), bytes.len()) == bytes, "round {round}: other bytes");
            read.Unmap(0, None);
        }
        assert_eq!(host.log_messages(), None, "round {round}: what Direct3D says of the list");
    }
    let counted = || KEPT.each_ref().map(|count| count.swap(0, Relaxed));
    let [apart, left] = counted();
    let layer = host.device.cast::<ID3D12InfoQueue>().is_ok();
    println!("given back by the wait {left}, apart {apart}, the layer listens: {layer}");
    assert!(left >= 12 && apart == 0, "{left} left to the wait, {apart} apart");
    for (value, fault) in [(4, false), (5, true)] {
        NEVER_APART.store(fault, Relaxed);
        let list = host.new_list().expect("a list");
        list.list.begin(false);
        list.list.copy_buffer(&buffers[0], 0, &first, 0, SIZE);
        list.list.transition_buffer(&buffers[0], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON);
        list.list.copy_buffer(&buffers[1], 0, &buffers[0], 0, SIZE);
        unsafe {
            list.list.lifecycle().Close().expect("a list the card takes");
            queue.ExecuteCommandLists(&[Some(list.list.lifecycle().cast().expect("a list"))]);
            queue.Signal(&fence, value).expect("a signal");
            fence.SetEventOnCompletion(value, Default::default()).expect("done");
        }
        let said = host.log_messages();
        println!("with no wait behind the copy, left out {fault}: {said:?}");
        assert_eq!(counted(), [u64::from(!fault), u64::from(fault)]);
        assert_eq!(said.is_some(), fault && layer, "a buffer given back by nobody is seen, and only that");
    }
}

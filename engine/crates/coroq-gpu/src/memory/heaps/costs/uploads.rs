// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::memory::host_pools::{Place, place_of};

struct Upload {
    _heap: ID3D12Heap,
    buffer: ID3D12Resource,
    at: *mut u8,
}

fn counted(device: &ID3D12Device3) -> [i64; 2] {
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter3 = factory.EnumAdapterByLuid(device.GetAdapterLuid()).expect("the adapter");
        [DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL].map(|group| {
            let mut memory = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            adapter.QueryVideoMemoryInfo(0, group, &mut memory).expect("the memory in use");
            (memory.CurrentUsage >> 20) as i64
        })
    }
}

fn upload(device: &ID3D12Device3, cached: bool, bytes: u64) -> Upload {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: bytes,
        Properties: crate::host::pc_upload_heap(cached),
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    assert_eq!(place_of(&desc.Properties), Place::Pc);
    let (mut heap, mut made): (Option<ID3D12Heap>, Option<ID3D12Resource>) = (None, None);
    let mut at = std::ptr::null_mut();
    unsafe {
        device.CreateHeap(&desc, &mut heap).expect("a heap");
        let heap = heap.expect("a heap");
        device
            .CreatePlacedResource(&heap, 0, &buffer_desc(bytes), D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut made)
            .expect("a buffer in it");
        let buffer = made.expect("a buffer in it");
        buffer.Map(0, None, Some(&mut at)).expect("mapped");
        Upload { _heap: heap, buffer, at: at.cast() }
    }
}

pub(in crate::memory::heaps) fn copied(device: &ID3D12Device3, kind: D3D12_COMMAND_LIST_TYPE, rounds: usize, copies: &[(&ID3D12Resource, u64, &ID3D12Resource, u64)], bytes: u64) -> f64 {
    unsafe {
        let queue: ID3D12CommandQueue =
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).expect("a queue");
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
        for _ in 0..rounds {
            for (to, to_at, from, from_at) in copies {
                list.CopyBufferRegion(*to, *to_at, *from, *from_at, bytes);
            }
        }
        list.Close().expect("a closed list");
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
        let started = Instant::now();
        queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
        queue.Signal(&fence, 1).expect("a signal");
        fence.SetEventOnCompletion(1, HANDLE::default()).expect("a wait");
        device.GetDeviceRemovedReason().expect("the device is there");
        started.elapsed().as_secs_f64()
    }
}

fn uploads(card: bool, count: usize, bytes: u64, rounds: usize) {
    let device = device(card);
    let whole = card_buffer(&device, bytes * count as u64);
    let source: Vec<u8> = (0..bytes as usize).map(|i| (i * 7 + i / 251) as u8).collect();
    let [_, beside, by_driver] = [false, true, false].map(|beside| {
        let there = crate::host::gpu_upload::on_card_by_driver(&device, beside).expect("where the driver puts upload memory");
        println!(
            "a small heap tried {}: the driver puts it {}",
            if beside { "beside a GPU upload heap" } else { "alone" },
            if there { "on the card" } else { "in the PC" }
        );
        there
    });
    let shares_memory = !card && crate::host::card_as::sheet().is_none_or(|sheet| sheet.offer.shared_memory);
    assert!(!shares_memory || !(beside || by_driver), "the software card shares the PC's memory");
    let speed = |rounds: usize, seconds: f64| (bytes * count as u64 * rounds as u64) as f64 / seconds / f64::from(1 << 30);
    for (name, cached) in [("as the driver likes", false), ("cached, in the PC", true)] {
        let before = counted(&device);
        let made: Vec<Upload> = (0..count).map(|_| upload(&device, cached, bytes)).collect();
        let after = counted(&device);
        if card {
            let on_card = after[0] - before[0] >= (bytes * count as u64 >> 21) as i64;
            assert_eq!(on_card, by_driver && !cached, "{name}: {before:?} then {after:?}");
        }
        let mut written = [0.0; 2];
        for seconds in &mut written {
            let started = Instant::now();
            for piece in &made {
                unsafe { std::ptr::copy_nonoverlapping(source.as_ptr(), piece.at, bytes as usize) };
            }
            *seconds = started.elapsed().as_secs_f64();
        }
        let copies: Vec<_> = made.iter().enumerate().map(|(i, u)| (&whole, bytes * i as u64, &u.buffer, 0)).collect();
        let sent = [D3D12_COMMAND_LIST_TYPE_COPY, D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COMPUTE]
            .map(|kind| copied(&device, kind, rounds, &copies, bytes));
        println!(
            "{name:<20} {count} heaps of {} MB: on the card {:+} MB, in the PC {:+} MB; written at {:.1} GB/s (the first \
             time {:.1}); copied by the copy queue at {:.1} GB/s, the graphics one {:.1}, a compute one {:.1}",
            bytes >> 20,
            after[0] - before[0],
            after[1] - before[1],
            speed(1, written[1]),
            speed(1, written[0]),
            speed(rounds, sent[0]),
            speed(rounds, sent[1]),
            speed(rounds, sent[2]),
        );
        let mut back: Option<ID3D12Resource> = None;
        let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let mut at = std::ptr::null_mut();
        unsafe {
            device
                .CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &buffer_desc(bytes), D3D12_RESOURCE_STATE_COPY_DEST, None, &mut back)
                .expect("a read-back buffer");
            let back = back.expect("a read-back buffer");
            back.Map(0, None, Some(&mut at)).expect("mapped");
            for i in 0..count {
                copied(&device, D3D12_COMMAND_LIST_TYPE_COPY, 1, &[(&back, 0, &whole, bytes * i as u64)], bytes);
                assert!(std::slice::from_raw_parts(at.cast::<u8>(), bytes as usize) == source.as_slice(), "{name}: heap {i}");
            }
        }
    }
}

#[test]
fn the_card_reads_what_the_processor_wrote_in_upload_memory_of_either_kind() {
    let _one = crate::host::software_device_alone();
    uploads(false, 3, 1 << 20, 1);
}

#[test]
#[ignore = "measures the card of this PC"]
fn where_upload_memory_goes_and_what_it_costs() {
    uploads(true, 16, 64 << 20, 4);
}

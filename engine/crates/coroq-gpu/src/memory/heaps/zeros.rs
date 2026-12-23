// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::Interface;

const PIECE: u64 = 64 << 10;

fn piece(device: &ID3D12Device) -> Option<ID3D12Resource> {
    let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: PIECE,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    let state = D3D12_RESOURCE_STATE_GENERIC_READ;
    unsafe {
        device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).ok()?;
        let made = made?;
        let mut at = std::ptr::null_mut();
        made.Map(0, None, Some(&mut at)).ok()?;
        std::ptr::write_bytes(at.cast::<u8>(), 0, PIECE as usize);
        made.Unmap(0, None);
        Some(made)
    }
}

pub(crate) fn zeroed(device: &ID3D12Device, buffer: ID3D12Resource, size: u64) -> Option<ID3D12Resource> {
    let copy = D3D12_COMMAND_LIST_TYPE_COPY;
    let piece = piece(device)?;
    unsafe {
        let queue: ID3D12CommandQueue =
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: copy, ..Default::default() }).ok()?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).ok()?;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(copy).ok()?;
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, copy, &allocator, None).ok()?;
        for at in (0..size).step_by(PIECE as usize) {
            list.CopyBufferRegion(&buffer, at, &piece, 0, PIECE.min(size - at));
        }
        list.Close().ok()?;
        queue.ExecuteCommandLists(&[Some(list.cast().ok()?)]);
        let done = queue.Signal(&fence, 1).is_ok()
            && fence.SetEventOnCompletion(1, HANDLE::default()).is_ok()
            && fence.GetCompletedValue() == 1;
        if done {
            return Some(buffer);
        }
        std::mem::forget((piece, queue, allocator, list, buffer));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::costs::{buffer_desc, device};
    use super::*;

    const SIZE: u64 = 3 * PIECE + 4096;

    fn committed(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, size: u64) -> ID3D12Resource {
        let props = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let state = match kind {
            D3D12_HEAP_TYPE_UPLOAD => D3D12_RESOURCE_STATE_GENERIC_READ,
            D3D12_HEAP_TYPE_READBACK => D3D12_RESOURCE_STATE_COPY_DEST,
            _ => D3D12_RESOURCE_STATE_COMMON,
        };
        let mut made: Option<ID3D12Resource> = None;
        unsafe {
            device
                .CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &buffer_desc(size), state, None, &mut made)
                .expect("a buffer");
        }
        made.expect("a buffer")
    }

    fn bytes(buffer: &ID3D12Resource, size: u64) -> &mut [u8] {
        let mut at = std::ptr::null_mut();
        unsafe {
            buffer.Map(0, None, Some(&mut at)).expect("mapped");
            std::slice::from_raw_parts_mut(at.cast::<u8>(), size as usize)
        }
    }

    fn a_used_buffer_is_zeros(card: bool, size: u64) {
        let device: ID3D12Device = device(card).cast().expect("a device");
        let copy = D3D12_COMMAND_LIST_TYPE_COPY;
        let from = committed(&device, D3D12_HEAP_TYPE_UPLOAD, size);
        let back = committed(&device, D3D12_HEAP_TYPE_READBACK, size);
        let buffer = committed(&device, D3D12_HEAP_TYPE_DEFAULT, size);
        bytes(&from, size).fill(0x6B);
        unsafe {
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: copy, ..Default::default() }).expect("a queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            let copied = |to: &ID3D12Resource, from: &ID3D12Resource, value: u64| {
                let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(copy).expect("an allocator");
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, copy, &allocator, None).expect("a list");
                list.CopyBufferRegion(to, 0, from, 0, size);
                list.Close().expect("a closed list");
                queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
                queue.Signal(&fence, value).expect("a signal");
                fence.SetEventOnCompletion(value, HANDLE::default()).expect("a wait");
            };
            copied(&buffer, &from, 1);
            copied(&back, &buffer, 2);
            assert!(bytes(&back, size).iter().all(|&b| b == 0x6B), "the buffer was used");
            let started = std::time::Instant::now();
            let buffer = zeroed(&device, buffer, size).expect("a buffer of zeros");
            println!("{size} bytes of zeros in {:?}", started.elapsed());
            copied(&back, &buffer, 3);
            assert!(bytes(&back, size).iter().all(|&b| b == 0), "every byte is zero");
        }
    }

    #[test]
    fn a_buffer_of_the_cards_memory_holds_zeros_whatever_it_held() {
        let _one = crate::host::software_device_alone();
        a_used_buffer_is_zeros(false, SIZE);
    }

    #[test]
    #[ignore = "runs on the card of this PC"]
    fn a_buffer_of_this_pcs_card_holds_zeros_whatever_it_held() {
        for size in [SIZE, 1 << 20, 8 << 20] {
            a_used_buffer_is_zeros(true, size);
        }
    }
}

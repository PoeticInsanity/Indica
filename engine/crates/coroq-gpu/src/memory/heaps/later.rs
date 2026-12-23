// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_HEAPS_READY_LATER").ok().as_deref());
        tracing::info!(
            on,
            "card heaps for buffers: a title's thread that needs one at once {} (COROQ_HEAPS_READY_LATER=1: the card's \
             queues wait for its memory instead)",
            if on {
                "does not wait for its memory, the card's queues do before the first work that can use it"
            } else {
                "waits for its memory"
            }
        );
        on
    })
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(super) struct Line {
    device: ID3D12Device3,
    fence: ID3D12Fence,
    sent: Mutex<u64>,
}

impl Line {
    pub(super) fn new(device: &ID3D12Device) -> Option<Self> {
        let fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.ok()?;
        crate::host::name(&fence, || "card heaps made ready later".into());
        Some(Self { device: device.cast().ok()?, fence, sent: Mutex::new(0) })
    }

    pub(super) fn make(
        &self,
        desc: &D3D12_HEAP_DESC,
        queues_wait: impl FnOnce(&ID3D12Fence, u64) -> bool,
    ) -> Option<ID3D12Heap> {
        let desc = D3D12_HEAP_DESC { Flags: desc.Flags | D3D12_HEAP_FLAG_CREATE_NOT_RESIDENT, ..*desc };
        let mut heap: Option<ID3D12Heap> = None;
        unsafe { self.device.CreateHeap(&desc, &mut heap) }.ok()?;
        let heap = heap?;
        let object = [Some(heap.cast::<ID3D12Pageable>().ok()?)];
        let mut sent = self.sent.lock().unwrap_or_else(|e| e.into_inner());
        let value = *sent + 1;
        unsafe { self.device.EnqueueMakeResident(D3D12_RESIDENCY_FLAG_NONE, &object, &self.fence, value) }.ok()?;
        *sent = value;
        let told = queues_wait(&self.fence, value);
        drop(sent);
        (told || unsafe { self.fence.SetEventOnCompletion(value, HANDLE::default()) }.is_ok()).then_some(heap)
    }

    pub(super) fn wait(&self, queue: &ID3D12CommandQueue) -> bool {
        let sent = *self.sent.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { self.fence.GetCompletedValue() >= sent || queue.Wait(&self.fence, sent).is_ok() }
    }
}

static LINE: OnceLock<Option<Line>> = OnceLock::new();
static MADE: AtomicU64 = AtomicU64::new(0);

pub(super) fn heap(device: &ID3D12Device, desc: &D3D12_HEAP_DESC) -> Option<ID3D12Heap> {
    let host = crate::host::made().filter(|h| h.device == *device)?;
    if !on() || !crate::host::create_times::waited_for() {
        return None;
    }
    let line = LINE.get_or_init(|| Line::new(device)).as_ref()?;
    let heap = line.make(desc, |fence, value| host.wait_for_memory(fence, value))?;
    MADE.fetch_add(1, Relaxed);
    Some(heap)
}

pub(super) fn wait(queue: &ID3D12CommandQueue) -> bool {
    LINE.get().and_then(Option::as_ref).is_none_or(|line| line.wait(queue))
}

pub(super) fn made_since() -> u64 {
    MADE.swap(0, Relaxed)
}

#[cfg(test)]
mod tests {
    use super::super::costs::{buffer_desc, device};
    use super::*;

    const HEAP: u64 = 256 << 10;
    const HALF: u64 = HEAP / 2;

    fn desc() -> D3D12_HEAP_DESC {
        D3D12_HEAP_DESC {
            SizeInBytes: HEAP,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: 0,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
        }
    }

    fn committed(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, bytes: u64) -> (ID3D12Resource, *mut u8) {
        let mut made: Option<ID3D12Resource> = None;
        let props = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let desc = buffer_desc(bytes);
        let mut at = std::ptr::null_mut();
        unsafe {
            device
                .CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
                .expect("a buffer");
            let made = made.expect("a buffer");
            made.Map(0, None, Some(&mut at)).expect("mapped");
            (made, at.cast())
        }
    }

    fn whole(device: &ID3D12Device, heap: &ID3D12Heap) -> ID3D12Resource {
        let mut made: Option<ID3D12Resource> = None;
        let desc = buffer_desc(HEAP);
        unsafe { device.CreatePlacedResource(heap, 0, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }
            .expect("a buffer in it");
        made.expect("a buffer in it")
    }

    fn heaps_hold_what_the_card_writes(card: bool, rounds: usize) {
        let device: ID3D12Device = device(card).cast().expect("a device");
        let line = Line::new(&device).expect("a line");
        let copy = D3D12_COMMAND_LIST_TYPE_COPY;
        let (from, words) = committed(&device, D3D12_HEAP_TYPE_UPLOAD, HALF);
        let (back, read) = committed(&device, D3D12_HEAP_TYPE_READBACK, HEAP * rounds as u64);
        unsafe { std::slice::from_raw_parts_mut(words, HALF as usize) }.fill(0x6B);
        unsafe {
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: copy, ..Default::default() }).expect("a queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            let make = || line.make(&desc(), |fence, value| queue.Wait(fence, value).is_ok());
            let mut kept = Vec::new();
            for _ in 0..rounds {
                let heap = make().expect("a heap made ready later");
                drop(make().expect("a heap let go at once"));
                let whole = whole(&device, &heap);
                let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(copy).expect("an allocator");
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, copy, &allocator, None).expect("a list");
                list.CopyBufferRegion(&whole, 0, &from, 0, HALF);
                list.Close().expect("a closed list");
                queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
                let after: ID3D12GraphicsCommandList = device.CreateCommandList(0, copy, &allocator, None).expect("a list");
                after.CopyBufferRegion(&back, HEAP * kept.len() as u64, &whole, 0, HEAP);
                after.Close().expect("a closed list");
                queue.ExecuteCommandLists(&[Some(after.cast().expect("a list"))]);
                kept.push((heap, whole, allocator, list, after));
            }
            assert!(line.wait(&queue));
            queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("a wait");
            device.GetDeviceRemovedReason().expect("the device is there");
            for (round, heap) in std::slice::from_raw_parts(read, HEAP as usize * rounds).chunks(HEAP as usize).enumerate() {
                let (written, rest) = heap.split_at(HALF as usize);
                assert!(written.iter().all(|&b| b == 0x6B), "round {round}: what the card wrote");
                assert!(rest.iter().all(|&b| b == 0), "round {round}: the rest reads as zeros");
            }
        }
    }

    #[test]
    fn a_heap_made_ready_later_holds_what_the_card_writes_in_it() {
        assert!(asked(Some(" 1 ")) && !asked(None) && !asked(Some("0")));
        let _one = crate::host::software_device_alone();
        heaps_hold_what_the_card_writes(false, 24);
    }

    #[test]
    #[ignore = "runs on the card of this PC"]
    fn a_heap_made_ready_later_holds_what_this_pcs_card_writes_in_it() {
        heaps_hold_what_the_card_writes(true, 400);
    }
}

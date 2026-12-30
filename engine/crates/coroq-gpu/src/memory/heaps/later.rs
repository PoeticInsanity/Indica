// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{E_NOTIMPL, HANDLE, S_OK};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{HRESULT, Interface};

use crate::diag::turns::Turns;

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

pub(super) const APART_SWITCH: &str = "COROQ_HEAPS_APART";
static APART_TURNS: Turns = Turns::of(APART_SWITCH);

pub(crate) fn apart_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = super::demand::switch_on(std::env::var(APART_SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "heaps: {} ({APART_SWITCH}: on unless 0)",
            if on {
                "the memory of a new one is asked for apart from the card's work, and only the thread that makes it waits"
            } else {
                "Windows gives the memory of a new one inside the call that makes it"
            }
        );
        on
    })
}

fn textures_too() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_TEXTURES_READY_LATER").ok().as_deref());
        tracing::info!(
            on,
            "upscaler: at a change of mode the threads that make the title's new targets {}, and NVIDIA's new parts wait for \
             theirs {} (COROQ_TEXTURES_READY_LATER: off unless 1)",
            if on {
                "do not wait for their memory, the card's queues do before the first work that can use it"
            } else {
                "wait for the memory of each"
            },
            if on { "once, at the end" } else { "piece by piece" }
        );
        on
    })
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
        self.ready(heap.cast().ok()?, queues_wait).then_some(heap)
    }

    fn ask(&self, object: ID3D12Pageable) -> Option<u64> {
        let mut sent = self.sent.lock().unwrap_or_else(|e| e.into_inner());
        let value = *sent + 1;
        unsafe { self.device.EnqueueMakeResident(D3D12_RESIDENCY_FLAG_NONE, &[Some(object)], &self.fence, value) }.ok()?;
        *sent = value;
        Some(value)
    }

    fn here(&self, value: u64) -> bool {
        unsafe { self.fence.SetEventOnCompletion(value, HANDLE::default()) }.is_ok()
    }

    fn ready(&self, object: ID3D12Pageable, queues_wait: impl FnOnce(&ID3D12Fence, u64) -> bool) -> bool {
        self.ask(object).is_some_and(|value| queues_wait(&self.fence, value) || self.here(value))
    }

    fn sent(&self) -> u64 {
        *self.sent.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn behind(&self) -> bool {
        unsafe { self.fence.GetCompletedValue() < self.sent() }
    }

    pub(super) fn wait(&self, queue: &ID3D12CommandQueue) -> bool {
        let sent = self.sent();
        unsafe { self.fence.GetCompletedValue() >= sent || queue.Wait(&self.fence, sent).is_ok() }
    }
}

static LINE: OnceLock<Option<Line>> = OnceLock::new();
static MADE: AtomicU64 = AtomicU64::new(0);
static APART: AtomicU64 = AtomicU64::new(0);
static TARGETS: AtomicU64 = AtomicU64::new(0);

fn line(device: &ID3D12Device) -> Option<&'static Line> {
    LINE.get_or_init(|| Line::new(device)).as_ref()
}

fn line_apart(device: &ID3D12Device) -> Option<&'static Line> {
    static APART_LINE: OnceLock<Option<Line>> = OnceLock::new();
    APART_LINE.get_or_init(|| Line::new(device)).as_ref()
}

pub(super) fn heap(device: &ID3D12Device, desc: &D3D12_HEAP_DESC) -> Option<ID3D12Heap> {
    let host = crate::host::made().filter(|h| h.device == *device)?;
    if !on() || !crate::host::create_times::waited_for() {
        return None;
    }
    let heap = line(device)?.make(desc, |fence, value| host.wait_for_memory(fence, value))?;
    MADE.fetch_add(1, Relaxed);
    Some(heap)
}

pub(super) fn made_apart(device: &ID3D12Device, desc: &D3D12_HEAP_DESC) -> Option<ID3D12Heap> {
    line_apart(device)?.make(desc, |_, _| false)
}

pub(crate) fn apart(device: &ID3D12Device, desc: &D3D12_HEAP_DESC) -> Option<ID3D12Heap> {
    if !apart_asked() || !APART_TURNS.on() {
        return None;
    }
    crate::host::made().filter(|h| h.device == *device)?;
    let heap = made_apart(device, desc)?;
    APART.fetch_add(1, Relaxed);
    Some(heap)
}

pub(crate) extern "C" fn for_the_allocator(
    device: *mut c_void,
    desc: *const D3D12_HEAP_DESC,
    heap: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        let asked = ID3D12Device::from_raw_borrowed(&device).zip(desc.as_ref());
        let Some(made) = asked.and_then(|(device, desc)| apart(device, desc)) else { return E_NOTIMPL };
        heap.write(made.into_raw());
    }
    S_OK
}

pub(crate) fn target(
    host: &crate::host::Host,
    make: impl FnOnce(D3D12_HEAP_FLAGS) -> Option<ID3D12Resource>,
) -> Option<ID3D12Resource> {
    if !crate::presentation::upscale::reset::making_anew() || !textures_too() {
        return None;
    }
    let line = line(&host.device)?;
    let made = make(D3D12_HEAP_FLAG_CREATE_NOT_RESIDENT)?;
    let ready = line.ready(made.cast().ok()?, |fence, value| host.wait_for_memory(fence, value));
    TARGETS.fetch_add(u64::from(ready), Relaxed);
    ready.then_some(made)
}

pub(crate) fn targets_since() -> u64 {
    TARGETS.swap(0, Relaxed)
}

pub(crate) fn still_asked() -> bool {
    LINE.get().and_then(Option::as_ref).is_some_and(Line::behind)
}

thread_local! {
    static PARTS: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(crate) fn part(
    host: &crate::host::Host,
    make: impl FnOnce(D3D12_HEAP_FLAGS) -> Option<ID3D12Resource>,
) -> Option<ID3D12Resource> {
    PARTS.get()?;
    let line = line(&host.device)?;
    let made = make(D3D12_HEAP_FLAG_CREATE_NOT_RESIDENT)?;
    PARTS.set(Some(line.ask(made.cast().ok()?)?));
    Some(made)
}

pub(crate) fn parts<T>(make: impl FnOnce() -> T) -> T {
    if !textures_too() {
        return make();
    }
    let around = PARTS.replace(Some(0));
    let made = make();
    if let Some(last @ 1..) = PARTS.replace(around)
        && let Some(line) = LINE.get().and_then(Option::as_ref)
    {
        line.here(last);
    }
    made
}

pub(super) fn wait(queue: &ID3D12CommandQueue) -> bool {
    LINE.get().and_then(Option::as_ref).is_none_or(|line| line.wait(queue))
}

pub(super) fn made_since() -> [u64; 2] {
    [&MADE, &APART].map(|n| n.swap(0, Relaxed))
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};

    use super::super::costs::{buffer_desc, device};
    use super::*;
    use crate::memory::alias_pool::tiles::tests::{Card, every_word};
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, in_a_process_with, is_the_child};
    use crate::submission::frame::begun_for_test;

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

    fn heaps_hold_what_the_card_writes(card: bool, rounds: usize, apart: bool) {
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
            let make = || line.make(&desc(), |fence, value| !apart && queue.Wait(fence, value).is_ok());
            let mut kept = Vec::new();
            for _ in 0..rounds {
                let heap = make().expect("a heap made ready later");
                assert!(!apart || !line.behind(), "its memory is there when it is given");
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
                assert!(heap[..HALF as usize].iter().all(|&b| b == 0x6B), "round {round}: what the card wrote");
            }
        }
    }

    const SIDE: u32 = 64;
    const PITCH: u32 = SIDE * 4;
    const IMAGE: u64 = (PITCH * SIDE) as u64;

    fn target(device: &ID3D12Device, flags: D3D12_HEAP_FLAGS) -> Option<ID3D12Resource> {
        let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(SIDE),
            Height: SIDE,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made = None;
        unsafe { device.CreateCommittedResource(&props, flags, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }.ok()?;
        made
    }

    fn whole_image(texture: &ID3D12Resource) -> D3D12_TEXTURE_COPY_LOCATION {
        D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        }
    }

    fn image_in(buffer: &ID3D12Resource, at: u64) -> D3D12_TEXTURE_COPY_LOCATION {
        let footprint = D3D12_SUBRESOURCE_FOOTPRINT {
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            Width: SIDE,
            Height: SIDE,
            Depth: 1,
            RowPitch: PITCH,
        };
        D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: at, Footprint: footprint },
            },
        }
    }

    fn targets_hold_what_the_card_writes(card: bool, rounds: usize) {
        let device: ID3D12Device = device(card).cast().expect("a device");
        let line = Line::new(&device).expect("a line");
        let copy = D3D12_COMMAND_LIST_TYPE_COPY;
        let (from, texels) = committed(&device, D3D12_HEAP_TYPE_UPLOAD, IMAGE);
        let (back, read) = committed(&device, D3D12_HEAP_TYPE_READBACK, IMAGE * rounds as u64);
        unsafe { std::slice::from_raw_parts_mut(texels, IMAGE as usize) }.fill(0x6B);
        unsafe {
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: copy, ..Default::default() }).expect("a queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            let make = || {
                let made = target(&device, D3D12_HEAP_FLAG_CREATE_NOT_RESIDENT).expect("a target not there yet");
                let ready = line.ready(made.cast().expect("pageable"), |fence, value| queue.Wait(fence, value).is_ok());
                assert!(ready, "its memory is asked for");
                made
            };
            let mut kept = Vec::new();
            for round in 0..rounds {
                let texture = make();
                drop(make());
                let send = |to: D3D12_TEXTURE_COPY_LOCATION, from: D3D12_TEXTURE_COPY_LOCATION| {
                    let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(copy).expect("an allocator");
                    let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, copy, &allocator, None).expect("a list");
                    list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                    list.Close().expect("a closed list");
                    queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
                    (allocator, list)
                };
                let written = send(whole_image(&texture), image_in(&from, 0));
                let taken = send(image_in(&back, IMAGE * round as u64), whole_image(&texture));
                kept.push((texture, written, taken));
            }
            queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("a wait");
            device.GetDeviceRemovedReason().expect("the device is there");
            let read = std::slice::from_raw_parts(read, IMAGE as usize * rounds);
            assert!(read.iter().all(|&b| b == 0x6B), "each target holds what the card wrote in it");
        }
    }

    #[test]
    fn a_target_made_ready_later_holds_what_the_card_writes_in_it() {
        let _one = crate::host::software_device_alone();
        targets_hold_what_the_card_writes(false, 24);
    }

    fn holds_what_the_card_writes(host: &crate::host::Host, card: &Card, made: &ID3D12Resource, word: u32) {
        let common = D3D12_RESOURCE_STATE_COMMON;
        card.filled_in(host, (made, 0), common, word);
        assert!(every_word(&card.read_in(host, (made, 0), common), word));
    }

    #[test]
    fn unless_asked_otherwise_who_makes_a_target_or_a_part_waits_for_its_memory() {
        if !is_the_child() {
            let name = "unless_asked_otherwise_who_makes_a_target_or_a_part_waits_for_its_memory";
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        unsafe { std::env::remove_var("COROQ_TEXTURES_READY_LATER") };
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        begun_for_test(9);
        crate::presentation::upscale::dlss::resetting();
        assert!(super::target(host, |flags| target(&host.device, flags)).is_none(), "no queue of the card waits for a target");
        assert!(parts(|| part(host, |flags| target(&host.device, flags))).is_none(), "nor is a part's memory left for the end");
        assert_eq!((targets_since(), still_asked()), (0, false));
    }

    #[test]
    fn the_hosts_queues_wait_for_the_targets_a_change_of_mode_makes() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_hosts_queues_wait_for_the_targets_a_change_of_mode_makes", true);
        }
        unsafe { std::env::set_var("COROQ_TEXTURES_READY_LATER", "1") };
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let card = Card::new(host);
        let made = || super::target(host, |flags| target(&host.device, flags));
        begun_for_test(9);
        assert!(made().is_none(), "in play its thread waits, and no queue does");
        crate::presentation::upscale::dlss::resetting();
        for word in 1..=8 {
            holds_what_the_card_writes(host, &card, &made().expect("a target ready later"), word);
        }
        assert!(!still_asked(), "the card used them all");
        begun_for_test(8);
        assert!(made().is_none(), "the change is over");
        assert_eq!([targets_since(), targets_since()], [8, 0]);
    }

    #[test]
    fn who_makes_a_part_waits_once_for_all_its_memory() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "who_makes_a_part_waits_once_for_all_its_memory", true);
        }
        unsafe { std::env::set_var("COROQ_TEXTURES_READY_LATER", "1") };
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let one = || part(host, |flags| target(&host.device, flags));
        assert!(one().is_none(), "its maker does not say when it ends");
        let made = parts(|| (1..=6).map(|asked| (asked, one().expect("a piece"), PARTS.get())).collect::<Vec<_>>());
        assert!(made.iter().all(|(asked, _, last)| *last == Some(*asked)) && one().is_none());
        assert!(line(&host.device).is_some_and(|line| line.sent() == 6) && !still_asked(), "all of it is there");
        let card = Card::new(host);
        made.iter().for_each(|(word, piece, _)| holds_what_the_card_writes(host, &card, piece, *word as u32));
    }

    #[test]
    fn a_heap_is_asked_for_apart_and_given_with_its_memory_unless_the_switch_says_no() {
        const NAME: &str = "a_heap_is_asked_for_apart_and_given_with_its_memory_unless_the_switch_says_no";
        if !is_the_child() {
            in_a_process_with(module_path!(), NAME, true, &[(APART_SWITCH, "0")]);
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        made_since();
        let on = apart_asked();
        assert_eq!(on, std::env::var(APART_SWITCH).is_err(), "on unless the switch says no");
        assert_eq!(apart(&host.device, &desc()).is_some(), on);
        let mut heap = std::ptr::null_mut();
        let told = for_the_allocator(host.device.as_raw(), &desc(), &mut heap);
        assert_eq!((told, heap.is_null()), if on { (S_OK, false) } else { (E_NOTIMPL, true) });
        drop((!heap.is_null()).then(|| unsafe { ID3D12Heap::from_raw(heap) }));
        assert!(!still_asked(), "its memory is there");
        assert_eq!(made_since(), [0, 2 * u64::from(on)]);
    }

    #[test]
    #[ignore = "runs on the card of this PC"]
    fn a_target_made_ready_later_holds_what_this_pcs_card_writes_in_it() {
        targets_hold_what_the_card_writes(true, 400);
    }

    #[test]
    fn a_heap_made_ready_later_holds_what_the_card_writes_in_it() {
        assert!(asked(Some(" 1 ")) && !asked(None) && !asked(Some("0")));
        let _one = crate::host::software_device_alone();
        for apart in [false, true] {
            heaps_hold_what_the_card_writes(false, 24, apart);
        }
    }

    #[test]
    #[ignore = "runs on the card of this PC"]
    fn a_heap_made_ready_later_holds_what_this_pcs_card_writes_in_it() {
        for apart in [false, true] {
            heaps_hold_what_the_card_writes(true, 400, apart);
        }
    }
}

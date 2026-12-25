// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

mod reads;
pub(crate) mod uploads;

const SIZES_KB: [u64; 6] = [256, 4 << 10, 16 << 10, 64 << 10, 128 << 10, 256 << 10];
const ROUNDS: u64 = 24;
const MOST_BYTES: u64 = 2 << 30;
const COPIED: u64 = 256 << 20;
const LIST_COPIES: usize = 4;
const BACKLOG: u64 = 10;
const HELD: u64 = 1 << 30;
const SECONDS: u64 = 3;

const NOT_RESIDENT: D3D12_HEAP_FLAGS = D3D12_HEAP_FLAG_CREATE_NOT_RESIDENT;
const NOT_ZEROED: D3D12_HEAP_FLAGS = D3D12_HEAP_FLAG_CREATE_NOT_ZEROED;

#[derive(Clone, Copy)]
struct Way {
    name: &'static str,
    flags: D3D12_HEAP_FLAGS,
    queued: bool,
}

pub(crate) fn device(card: bool) -> ID3D12Device3 {
    crate::diag::card_time::costs::watched();
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 = if card {
            let place = crate::diag::card_time::costs::chosen();
            let adapter: IDXGIAdapter1 =
                factory.EnumAdapterByGpuPreference(place, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).expect("a card");
            let told = adapter.GetDesc1().expect("its name");
            println!("the card: {}", String::from_utf16_lossy(&told.Description).trim_end_matches('\0'));
            adapter
        } else {
            factory.EnumWarpAdapter().expect("WARP")
        };
        if crate::host::runtime_for_test::named() {
            return crate::host::runtime_for_test::device(&adapter).cast().expect("ID3D12Device3");
        }
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
        device.expect("a device").cast().expect("ID3D12Device3")
    }
}

pub(crate) fn buffer_desc(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    }
}

fn heap(device: &ID3D12Device3, kind: D3D12_HEAP_TYPE, bytes: u64, flags: D3D12_HEAP_FLAGS) -> ID3D12Heap {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: bytes,
        Properties: D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS | flags,
    };
    let mut heap: Option<ID3D12Heap> = None;
    unsafe { device.CreateHeap(&desc, &mut heap) }.expect("a heap");
    heap.expect("a heap")
}

struct Taken {
    call: Vec<f64>,
    ready: Vec<f64>,
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

fn make(device: &ID3D12Device3, kind: D3D12_HEAP_TYPE, bytes: u64, rounds: u64, way: Way) -> Taken {
    let fence: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let mut taken = Taken { call: Vec::new(), ready: Vec::new() };
    let mut kept = Vec::new();
    for round in 1..=rounds {
        let started = Instant::now();
        let made = heap(device, kind, bytes, way.flags);
        if way.queued {
            let object = [Some(made.cast::<ID3D12Pageable>().expect("pageable"))];
            unsafe { device.EnqueueMakeResident(D3D12_RESIDENCY_FLAG_NONE, &object, &fence, round) }
                .expect("made resident");
        }
        taken.call.push(ms(started));
        if way.queued {
            unsafe { fence.SetEventOnCompletion(round, HANDLE::default()) }.expect("a wait");
        }
        taken.ready.push(ms(started));
        kept.push(made);
    }
    taken
}

fn middle_and_worst(times: &[f64]) -> (f64, f64) {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    (sorted[sorted.len() / 2], sorted[sorted.len() - 1])
}

fn ways() -> [Way; 6] {
    [
        Way { name: "as now", flags: D3D12_HEAP_FLAG_NONE, queued: false },
        Way { name: "not zeroed", flags: NOT_ZEROED, queued: false },
        Way { name: "not resident", flags: NOT_RESIDENT, queued: false },
        Way { name: "neither", flags: NOT_RESIDENT | NOT_ZEROED, queued: false },
        Way { name: "zeroed, resident later", flags: NOT_RESIDENT, queued: true },
        Way { name: "not zeroed, resident later", flags: NOT_RESIDENT | NOT_ZEROED, queued: true },
    ]
}

fn busy(device: &ID3D12Device3, stop: &AtomicBool) {
    let (from, to) = (card_buffer(device, COPIED), card_buffer(device, COPIED));
    unsafe {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let queue: ID3D12CommandQueue =
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).expect("a queue");
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
        for _ in 0..16 {
            list.CopyBufferRegion(&to, 0, &from, 0, COPIED);
        }
        list.Close().expect("a closed list");
        let list = [Some(list.cast::<ID3D12CommandList>().expect("a list"))];
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
        let mut sent = 0;
        while !stop.load(Relaxed) {
            queue.ExecuteCommandLists(&list);
            sent += 1;
            queue.Signal(&fence, sent).expect("a signal");
            if sent > 2 {
                fence.SetEventOnCompletion(sent - 2, HANDLE::default()).expect("a wait");
            }
        }
        fence.SetEventOnCompletion(sent, HANDLE::default()).expect("a wait");
    }
}

fn churn(device: &ID3D12Device3, stop: &AtomicBool, kind: D3D12_HEAP_TYPE, bytes: u64, pause: Duration) {
    let mut held = std::collections::VecDeque::new();
    while !stop.load(Relaxed) {
        held.push_back(heap(device, kind, bytes, D3D12_HEAP_FLAG_NONE));
        if held.len() > 3 {
            held.pop_front();
        }
        std::thread::sleep(pause);
    }
}

fn small_heaps(device: &ID3D12Device3, name: &str, bytes: u64, count: usize) {
    let queues: [ID3D12CommandQueue; 3] =
        [D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COMPUTE, D3D12_COMMAND_LIST_TYPE_COPY].map(|kind| {
            unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }) }.expect("a queue")
        });
    let fence: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let mut value = 0;
    for later in [false, true, false, true] {
        let (mut times, mut kept) = (Vec::new(), Vec::new());
        for _ in 0..count {
            let started = Instant::now();
            if later {
                let made = heap(device, D3D12_HEAP_TYPE_DEFAULT, bytes, NOT_RESIDENT);
                value += 1;
                let object = [Some(made.cast::<ID3D12Pageable>().expect("pageable"))];
                unsafe { device.EnqueueMakeResident(D3D12_RESIDENCY_FLAG_NONE, &object, &fence, value) }
                    .expect("made resident");
                for queue in &queues {
                    unsafe { queue.Wait(&fence, value) }.expect("a wait of the card's");
                }
                kept.push(made);
            } else {
                kept.push(heap(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_HEAP_FLAG_NONE));
            }
            times.push(ms(started));
            std::thread::sleep(Duration::from_millis(2));
        }
        if later {
            unsafe { fence.SetEventOnCompletion(value, HANDLE::default()) }.expect("a wait");
        }
        let (middle, worst) = middle_and_worst(&times);
        let sum: f64 = times.iter().sum();
        let slow = times.iter().filter(|&&t| t > 2.0).count();
        println!(
            "  {name}, {:>5} KB, {:<27} {middle:>7.3} {worst:>8.3}   {sum:>8.1} ms for {count}, {slow} over 2 ms",
            bytes >> 10,
            if later { "resident later, queues wait" } else { "as now" },
        );
    }
}

pub(crate) fn card_buffer(device: &ID3D12Device3, bytes: u64) -> ID3D12Resource {
    let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = buffer_desc(bytes);
    let mut made: Option<ID3D12Resource> = None;
    unsafe {
        device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
    }
    .expect("a buffer");
    made.expect("a buffer")
}

struct Card {
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    lists: Vec<ID3D12CommandList>,
    _kept: (ID3D12CommandAllocator, ID3D12Resource, ID3D12Resource),
}

impl Card {
    fn new(device: &ID3D12Device3) -> Self {
        let (from, to) = (card_buffer(device, COPIED), card_buffer(device, COPIED));
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let queue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).expect("a queue");
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
            let lists = (0..BACKLOG + 2).map(|_| {
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
                for _ in 0..LIST_COPIES {
                    list.CopyBufferRegion(&to, 0, &from, 0, COPIED);
                }
                list.Close().expect("a closed list");
                list.cast().expect("a list")
            });
            let lists = lists.collect();
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            Self { queue, fence, lists, _kept: (allocator, from, to) }
        }
    }

    fn steps(&self, stop: &AtomicBool) -> Vec<f64> {
        let (mut sent, mut times, mut last) = (unsafe { self.fence.GetCompletedValue() }, Vec::new(), None);
        let first = sent;
        while !stop.load(Relaxed) {
            unsafe {
                self.queue.ExecuteCommandLists(&[Some(self.lists[(sent % self.lists.len() as u64) as usize].clone())]);
                sent += 1;
                self.queue.Signal(&self.fence, sent).expect("a signal");
                if sent - first > BACKLOG {
                    self.fence.SetEventOnCompletion(sent - BACKLOG, HANDLE::default()).expect("a wait");
                    let now = Instant::now();
                    times.extend(last.replace(now).map(|last| (now - last).as_secs_f64() * 1e3));
                }
            }
        }
        unsafe { self.fence.SetEventOnCompletion(sent, HANDLE::default()) }.expect("a wait");
        times
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Heaps {
    None,
    AsNow,
    Later,
}

fn heaps_beside(
    device: &ID3D12Device3,
    card: &Card,
    how: Heaps,
    (bytes, every): (u64, Duration),
    stop: &AtomicBool,
) -> Vec<f64> {
    let fence: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let (mut times, mut kept, mut value) = (Vec::new(), std::collections::VecDeque::new(), 0);
    while how != Heaps::None && !stop.load(Relaxed) {
        let started = Instant::now();
        let later = how == Heaps::Later;
        let made = heap(device, D3D12_HEAP_TYPE_DEFAULT, bytes, if later { NOT_RESIDENT } else { D3D12_HEAP_FLAG_NONE });
        if later {
            value += 1;
            let object = [Some(made.cast::<ID3D12Pageable>().expect("pageable"))];
            unsafe { device.EnqueueMakeResident(D3D12_RESIDENCY_FLAG_NONE, &object, &fence, value) }.expect("made resident");
            unsafe { card.queue.Wait(&fence, value) }.expect("a wait of the card's");
        }
        times.push(ms(started));
        kept.push_back(made);
        if kept.len() as u64 * bytes > HELD {
            kept.pop_front();
        }
        std::thread::sleep(every);
    }
    times
}

fn table(device: &ID3D12Device3, name: &str, kind: D3D12_HEAP_TYPE, sizes_kb: &[u64], rounds: u64) {
    println!("{name}: ms of the calling thread, middle and worst; then ms until the card may use the heap");
    for &size in sizes_kb {
        let bytes = size << 10;
        let rounds = rounds.min(MOST_BYTES / bytes).max(2);
        for way in ways() {
            let taken = make(device, kind, bytes, rounds, way);
            let (call, longest) = middle_and_worst(&taken.call);
            let (ready, last) = middle_and_worst(&taken.ready);
            println!(
                "  {:>7} KB  {:<27} {call:>8.3} {longest:>8.3}   {ready:>8.3} {last:>8.3}   ({rounds} heaps)",
                size, way.name
            );
        }
    }
}

#[test]
fn a_heap_made_in_each_way_is_given() {
    table(&device(false), "WARP", D3D12_HEAP_TYPE_DEFAULT, &SIZES_KB[..1], 2);
}

#[test]
#[ignore = "measures the card of this PC"]
fn what_a_heap_costs_to_make() {
    let device = device(true);
    table(&device, "the card, idle", D3D12_HEAP_TYPE_DEFAULT, &SIZES_KB, ROUNDS);
    table(&device, "the PC's memory", D3D12_HEAP_TYPE_UPLOAD, &SIZES_KB[1..4], ROUNDS);
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| busy(&device, &stop));
        std::thread::sleep(Duration::from_millis(200));
        table(&device, "the card, busy", D3D12_HEAP_TYPE_DEFAULT, &SIZES_KB, ROUNDS);
        stop.store(true, Relaxed);
    });
}

#[test]
#[ignore = "measures the card of this PC"]
fn what_a_small_heap_costs_beside_others() {
    let device = device(true);
    println!("ms of the calling thread, middle and worst");
    small_heaps(&device, "alone", 256 << 10, 200);
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| busy(&device, &stop));
        s.spawn(|| churn(&device, &stop, D3D12_HEAP_TYPE_DEFAULT, 64 << 20, Duration::from_millis(5)));
        s.spawn(|| churn(&device, &stop, D3D12_HEAP_TYPE_UPLOAD, 128 << 20, Duration::from_millis(20)));
        std::thread::sleep(Duration::from_millis(300));
        for bytes in [256 << 10, 4 << 20] {
            small_heaps(&device, "beside others", bytes, 200);
        }
        stop.store(true, Relaxed);
    });
}

#[test]
#[ignore = "measures the card of this PC"]
fn what_the_card_loses_while_heaps_are_made() {
    let device = device(true);
    let card = Card::new(&device);
    println!("the card's steps in {SECONDS} s: count, ms of the middle one and of the worst, those over twice the middle");
    println!("then the heaps made: count, ms of the thread for the middle one and for the worst");
    for (bytes, every) in [(256u64 << 10, 2), (4 << 20, 5), (64 << 20, 20)] {
        for how in [Heaps::None, Heaps::AsNow, Heaps::Later, Heaps::AsNow, Heaps::Later] {
            let stop = AtomicBool::new(false);
            let (steps, made) = std::thread::scope(|s| {
                let steps = s.spawn(|| card.steps(&stop));
                let made = s.spawn(|| heaps_beside(&device, &card, how, (bytes, Duration::from_millis(every)), &stop));
                std::thread::sleep(Duration::from_secs(SECONDS));
                stop.store(true, Relaxed);
                (steps.join().expect("steps"), made.join().expect("heaps"))
            });
            let (middle, worst) = middle_and_worst(&steps);
            let late = steps.iter().filter(|&&t| t > 2.0 * middle).count();
            let name = match how {
                Heaps::None => "no heap made",
                Heaps::AsNow => "as now",
                Heaps::Later => "resident later, queue waits",
            };
            let thread = if made.is_empty() { (0.0, 0.0) } else { middle_and_worst(&made) };
            println!(
                "  {:>6} KB every {every:>2} ms, {name:<27} {:>5} steps {middle:>6.3} {worst:>7.3} {late:>3} late; {:>4} heaps, \
                 {:>7.3} {:>7.3}, {:>7.1} ms in all",
                bytes >> 10,
                steps.len(),
                made.len(),
                thread.0,
                thread.1,
                made.iter().sum::<f64>(),
            );
        }
    }
}

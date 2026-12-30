// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::{DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, HANDLE};
use windows::Win32::System::Threading::{CreateSemaphoreW, ReleaseSemaphore, THREAD_SYNCHRONIZE, WaitForSingleObject};
use windows::core::{GUID, HRESULT, IUnknown};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::*;

const SLOTS: usize = 64;
const TEARING: u32 = DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32;

type Create = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    HWND,
    *const DXGI_SWAP_CHAIN_DESC1,
    *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;
type Buffer = unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT;
type Current = unsafe extern "system" fn(*mut c_void) -> u32;
type Present = unsafe extern "system" fn(*mut c_void, u32, DXGI_PRESENT) -> HRESULT;
type Present1 = unsafe extern "system" fn(*mut c_void, u32, DXGI_PRESENT, *const DXGI_PRESENT_PARAMETERS) -> HRESULT;

struct Room {
    near: ID3D12Resource,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
}

struct Clocks {
    card: [f64; 2],
    here: [f64; 2],
}

struct Looked {
    called: i64,
    by: std::thread::ThreadId,
    held: u32,
    room: usize,
    value: u64,
}

pub(super) struct Kept {
    chain: IDXGISwapChain3,
    queue: ID3D12CommandQueue,
    device: ID3D12Device,
    fence: ID3D12Fence,
    ticks: ID3D12QueryHeap,
    ready: ID3D12Resource,
    buffer: Buffer,
    current: Current,
    present: Present,
    present1: Present1,
    rooms: Vec<Room>,
    looked: Mutex<(u64, Vec<Looked>)>,
    blind: AtomicBool,
    called: Mutex<Vec<i64>>,
}

unsafe impl Send for Kept {}
unsafe impl Sync for Kept {}

struct Slow {
    free: usize,
    let_in: AtomicU32,
    latency: AtomicU32,
    waiting: Mutex<Waiting>,
    changed: std::sync::Condvar,
}

#[derive(Default)]
struct Waiting {
    since: VecDeque<Instant>,
    taken: Vec<Duration>,
    lengths: Vec<u32>,
}

const SEMAPHORE_MOST: i32 = 1 << 20;

static SLOW: OnceLock<(Duration, Slow)> = OnceLock::new();
static KEPT: OnceLock<Kept> = OnceLock::new();
static CREATE: OnceLock<([usize; 2], Create)> = OnceLock::new();

pub(super) fn kept() -> &'static Kept {
    KEPT.get().expect("the swap chain Intel's runtime made")
}

fn now() -> i64 {
    let mut now = 0;
    assert!(unsafe { QueryPerformanceCounter(&mut now) } != 0, "no clock");
    now
}

pub(super) fn with_slots<I: Interface>(object: &I, change: impl FnOnce(&mut [usize; SLOTS])) {
    let place = object.as_raw().cast::<*const [usize; SLOTS]>();
    unsafe {
        let mut slots = Box::new(**place);
        change(&mut slots);
        place.write(Box::leak(slots));
    }
}

const CREATE_SLOT: usize = std::mem::offset_of!(IDXGIFactory2_Vtbl, CreateSwapChainForHwnd) / 8;
const BUFFER_SLOT: usize = std::mem::offset_of!(IDXGISwapChain_Vtbl, GetBuffer) / 8;
const CURRENT_SLOT: usize = std::mem::offset_of!(IDXGISwapChain3_Vtbl, GetCurrentBackBufferIndex) / 8;
const PRESENT_SLOT: usize = std::mem::offset_of!(IDXGISwapChain_Vtbl, Present) / 8;
const PRESENT1_SLOT: usize = std::mem::offset_of!(IDXGISwapChain1_Vtbl, Present1) / 8;

const WAIT_SLOT: usize = std::mem::offset_of!(IDXGISwapChain2_Vtbl, GetFrameLatencyWaitableObject) / 8;
const LATENCY_SLOT: usize = std::mem::offset_of!(IDXGISwapChain2_Vtbl, GetMaximumFrameLatency) / 8;
const LETS_IN_SLOT: usize = std::mem::offset_of!(IDXGISwapChain2_Vtbl, SetMaximumFrameLatency) / 8;

pub(super) fn is_slow(refresh: Duration) {
    let free = unsafe { CreateSemaphoreW(None, 1, SEMAPHORE_MOST, None) }.expect("a semaphore").0 as usize;
    let (let_in, latency) = (AtomicU32::new(1), AtomicU32::new(1));
    let slow = Slow { free, let_in, latency, waiting: Mutex::default(), changed: std::sync::Condvar::new() };
    assert!(SLOW.set((refresh, slow)).is_ok(), "one screen");
    std::thread::spawn(|| {
        let (refresh, slow) = SLOW.get().expect("the slow screen");
        loop {
            std::thread::sleep(*refresh);
            let mut waiting = held(&slow.waiting);
            if let Some(since) = waiting.since.pop_front() {
                waiting.taken.push(since.elapsed());
                slow.lets_in(1);
                slow.changed.notify_all();
            }
        }
    });
}

pub(super) fn slow_ones() -> [u32; 5] {
    let (refresh, slow) = SLOW.get().expect("the slow screen");
    let mut free = 0;
    let mut waiting = held(&slow.waiting);
    unsafe {
        let all = HANDLE(slow.free as *mut c_void);
        ReleaseSemaphore(all, 1, Some(&mut free)).expect("released");
        WaitForSingleObject(all, 0);
    }
    let waits = slow.let_in.swap(free as u32, Relaxed).saturating_sub(free as u32);
    let (taken, lengths) = (std::mem::take(&mut waiting.taken), std::mem::take(&mut waiting.lengths));
    let most = |lengths: &[u32]| lengths.iter().copied().max().unwrap_or_default();
    let each = taken.iter().sum::<Duration>().as_secs_f64() / taken.len().max(1) as f64;
    let tenths = (each / refresh.as_secs_f64() * 10.0).round() as u32;
    [lengths.len() as u32, waits, most(&lengths), most(&lengths[lengths.len() / 2..]), tenths]
}

impl Slow {
    fn lets_in(&self, more: u32) {
        self.let_in.fetch_add(more, Relaxed);
        unsafe { ReleaseSemaphore(HANDLE(self.free as *mut c_void), more as i32, None) }.expect("released");
    }

    fn takes(&self, buffers: u32) {
        let waiting = held(&self.waiting);
        let mut waiting =
            self.changed.wait_while(waiting, |waiting| waiting.since.len() as u32 >= buffers - 1).unwrap_or_else(|e| e.into_inner());
        waiting.since.push_back(Instant::now());
        let length = waiting.since.len() as u32;
        waiting.lengths.push(length);
    }
}

unsafe extern "system" fn slow_wait(_: *mut c_void) -> HANDLE {
    let mut given = HANDLE::default();
    let free = HANDLE(SLOW.get().expect("the slow screen").1.free as *mut c_void);
    unsafe {
        let here = GetCurrentProcess();
        DuplicateHandle(here, free, here, &mut given, THREAD_SYNCHRONIZE.0, false, DUPLICATE_HANDLE_OPTIONS(0)).expect("another handle");
    }
    given
}

unsafe extern "system" fn slow_latency(_: *mut c_void, to: *mut u32) -> HRESULT {
    unsafe { to.write(SLOW.get().expect("the slow screen").1.latency.load(Relaxed)) };
    HRESULT(0)
}

unsafe extern "system" fn lets_more_in(_: *mut c_void, latency: u32) -> HRESULT {
    let slow = &SLOW.get().expect("the slow screen").1;
    let before = slow.latency.swap(latency, Relaxed);
    println!("  {latency} may wait for the screen, {before} before");
    if latency > before {
        slow.lets_in(latency - before);
    }
    HRESULT(0)
}

pub(super) fn keeps_the_pictures(factory: &IDXGIFactory2, device: &ID3D12Device, queue: &ID3D12CommandQueue) {
    let device = std::mem::ManuallyDrop::new(device.clone()).as_raw() as usize;
    let given = [device, queue.as_raw() as usize];
    with_slots(factory, |slots| {
        let own = unsafe { std::mem::transmute::<usize, Create>(slots[CREATE_SLOT]) };
        assert!(CREATE.set((given, own)).is_ok(), "one factory");
        slots[CREATE_SLOT] = create as *const () as usize;
    });
}

unsafe extern "system" fn create(
    factory: *mut c_void,
    queue: *mut c_void,
    window: HWND,
    desc: *const DXGI_SWAP_CHAIN_DESC1,
    _: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    _: *mut c_void,
    to: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        let (made_by, given_to) = (factory, queue);
        let (factory, queue) = (IDXGIFactory2::from_raw_borrowed(&factory), IUnknown::from_raw_borrowed(&queue));
        let (Some(factory), Some(queue)) = (factory, queue) else { return windows::Win32::Foundation::E_POINTER };
        let ([device, title], own) = *CREATE.get().expect("the device");
        let asked = *desc;
        println!(
            "the runtime makes {} buffers of {}x{}, format {}, flags {:#x}, for the window {:?}, on {}",
            asked.BufferCount,
            asked.Width,
            asked.Height,
            asked.Format.0,
            asked.Flags,
            window.0,
            if given_to as usize == title { "the program's queue" } else { "a queue of its own" }
        );
        let desc = DXGI_SWAP_CHAIN_DESC1 { Flags: asked.Flags & !TEARING, Scaling: DXGI_SCALING_STRETCH, ..asked };
        let hidden = std::env::var("COROQ_TEST_XESS_WINDOW").is_ok_and(|v| v.trim() == "1");
        let made = if hidden {
            let mut made = std::ptr::null_mut();
            own(made_by, given_to, window, &desc, std::ptr::null(), std::ptr::null_mut(), &mut made)
                .ok()
                .map(|()| IDXGISwapChain1::from_raw(made))
        } else {
            factory.CreateSwapChainForComposition(queue, &desc, None)
        };
        let made = match made {
            Ok(made) => made,
            Err(e) => {
                println!("no swap chain: {e}");
                return e.code();
            }
        };
        let chain: IDXGISwapChain3 = made.cast().expect("a swap chain");
        assert_eq!(chain.as_raw(), made.as_raw());
        let device = ID3D12Device::from_raw_borrowed(&(device as *mut c_void)).expect("the device").clone();
        let queue: ID3D12CommandQueue = queue.cast().expect("a queue");
        let table = chain.as_raw().cast::<*const [usize; SLOTS]>().read().read();
        let kept = Kept {
            buffer: std::mem::transmute::<usize, Buffer>(table[BUFFER_SLOT]),
            current: std::mem::transmute::<usize, Current>(table[CURRENT_SLOT]),
            present: std::mem::transmute::<usize, Present>(table[PRESENT_SLOT]),
            present1: std::mem::transmute::<usize, Present1>(table[PRESENT1_SLOT]),
            fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
            ticks: ticks(&device, PICTURES as u32),
            ready: buffer(&device, D3D12_HEAP_TYPE_READBACK, PICTURES as u64 * 8),
            rooms: (0..PICTURES).map(|_| Room::new(&device)).collect(),
            looked: Mutex::default(),
            blind: AtomicBool::new(false),
            called: Mutex::default(),
            chain,
            queue,
            device,
        };
        assert!(KEPT.set(kept).is_ok(), "one swap chain");
        with_slots(&made, |slots| {
            slots[PRESENT_SLOT] = present as *const () as usize;
            slots[PRESENT1_SLOT] = present1 as *const () as usize;
            if SLOW.get().is_some() {
                slots[WAIT_SLOT] = slow_wait as *const () as usize;
                slots[LATENCY_SLOT] = slow_latency as *const () as usize;
                slots[LETS_IN_SLOT] = lets_more_in as *const () as usize;
            }
        });
        *to = made.into_raw();
        HRESULT(0)
    }
}

unsafe extern "system" fn present(chain: *mut c_void, sync: u32, flags: DXGI_PRESENT) -> HRESULT {
    let kept = kept();
    kept.looks(sync);
    unsafe { (kept.present)(chain, 0, DXGI_PRESENT(flags.0 & !DXGI_PRESENT_ALLOW_TEARING.0)) }
}

unsafe extern "system" fn present1(
    chain: *mut c_void,
    sync: u32,
    flags: DXGI_PRESENT,
    more: *const DXGI_PRESENT_PARAMETERS,
) -> HRESULT {
    let kept = kept();
    kept.looks(sync);
    unsafe { (kept.present1)(chain, 0, DXGI_PRESENT(flags.0 & !DXGI_PRESENT_ALLOW_TEARING.0), more) }
}

impl Room {
    fn new(device: &ID3D12Device) -> Room {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            list.Close().expect("closed");
            Room { near: buffer(device, D3D12_HEAP_TYPE_READBACK, u64::from(pitch(SIZE[0], 4) * SIZE[1])), allocator, list }
        }
    }
}

impl Kept {
    fn looks(&self, held_for: u32) {
        let called = now();
        if let Some((_, slow)) = SLOW.get() {
            slow.takes(self.buffers());
        }
        if self.blind.load(Relaxed) {
            held(&self.called).push(called);
            return;
        }
        let mut looked = held(&self.looked);
        let room = looked.1.len();
        let Some(Room { near, allocator, list }) = self.rooms.get(room) else { return };
        unsafe {
            let (chain, mut back) = (self.chain.as_raw(), std::ptr::null_mut());
            (self.buffer)(chain, (self.current)(chain), &ID3D12Resource::IID, &mut back).ok().expect("a back buffer");
            let back = ID3D12Resource::from_raw(back);
            allocator.Reset().expect("free");
            list.Reset(allocator, None).expect("open");
            let [rest, copied] = [D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_SOURCE];
            list.ResourceBarrier(&[crate::host::transition(&back, rest, copied)]);
            list.CopyTextureRegion(&rows_in(near, SIZE, DXGI_FORMAT_R8G8B8A8_UNORM), 0, 0, 0, &whole(&back), None);
            list.ResourceBarrier(&[crate::host::transition(&back, copied, rest)]);
            list.EndQuery(&self.ticks, D3D12_QUERY_TYPE_TIMESTAMP, room as u32);
            list.ResolveQueryData(&self.ticks, D3D12_QUERY_TYPE_TIMESTAMP, room as u32, 1, &self.ready, room as u64 * 8);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            looked.0 += 1;
            self.queue.Signal(&self.fence, looked.0).expect("signalled");
        }
        let value = looked.0;
        looked.1.push(Looked { called, by: std::thread::current().id(), held: held_for, room, value });
    }

    fn landed(&self) {
        let value = held(&self.looked).0;
        unsafe {
            self.fence.SetEventOnCompletion(value, Default::default()).expect("done");
            self.device.GetDeviceRemovedReason().expect("the card is still there");
        }
    }

    pub(super) fn buffers(&self) -> u32 {
        unsafe { self.chain.GetDesc1() }.expect("its form").BufferCount
    }

    pub(super) fn shown(&self) -> usize {
        held(&self.looked).1.len()
    }

    pub(super) fn begins(&self) {
        self.landed();
        held(&self.looked).1.clear();
    }

    pub(super) fn blind(&self, blind: bool) {
        self.blind.store(blind, Relaxed);
    }

    pub(super) fn gaps_ms(&self) -> Vec<f32> {
        let mut a_second = 0;
        assert!(unsafe { QueryPerformanceFrequency(&mut a_second) } != 0, "no clock");
        let called = std::mem::take(&mut *held(&self.called));
        called.windows(2).map(|pair| ((pair[1] - pair[0]) as f64 / a_second as f64 * 1e3) as f32).collect()
    }

    pub(super) fn ends(&self, announced: usize, last: Duration, read: bool) -> Vec<Seen> {
        let (mut count, mut since) = (held(&self.looked).1.len(), Instant::now());
        while since.elapsed() < if count < announced { last * 10 } else { last } {
            std::thread::sleep(Duration::from_millis(5));
            let now = held(&self.looked).1.len();
            if now != count {
                (count, since) = (now, Instant::now());
            }
        }
        self.landed();
        let clocks = self.clocks();
        let count = if read { PICTURES } else { 0 };
        held(&self.looked).1.iter().take(count).map(|looked| self.read(looked, &clocks)).collect()
    }

    fn clocks(&self) -> Clocks {
        let (mut card, mut here, mut a_second) = (0, 0, 0);
        unsafe {
            self.queue.GetClockCalibration(&mut card, &mut here).expect("both clocks");
            assert!(QueryPerformanceFrequency(&mut a_second) != 0, "no clock");
            Clocks {
                card: [card as f64, self.queue.GetTimestampFrequency().expect("a frequency") as f64 / 1e3],
                here: [here as f64, a_second as f64 / 1e3],
            }
        }
    }

    fn read(&self, looked: &Looked, clocks: &Clocks) -> Seen {
        assert!(looked.value > 0);
        let near = &self.rooms[looked.room].near;
        let [width, height] = SIZE.map(|v| v as usize);
        let pitch = pitch(SIZE[0], 4) as usize;
        let mut texels = vec![[0u8; 4]; width * height];
        unsafe {
            let mut from = std::ptr::null_mut();
            near.Map(0, None, Some(&mut from)).expect("mapped");
            for (y, row) in texels.chunks_exact_mut(width).enumerate() {
                std::ptr::copy_nonoverlapping(from.cast::<u8>().add(y * pitch), row.as_mut_ptr().cast::<u8>(), width * 4);
            }
            near.Unmap(0, None);
        }
        let ready = unsafe {
            let mut from = std::ptr::null_mut();
            self.ready.Map(0, None, Some(&mut from)).expect("mapped");
            let ready = from.cast::<u64>().add(looked.room).read();
            self.ready.Unmap(0, None);
            ready
        };
        let ms = |of: f64, [zero, a_ms]: [f64; 2]| (of - zero) / a_ms;
        Seen { called: ms(looked.called as f64, clocks.here), ready: ms(ready as f64, clocks.card), by: looked.by, held: looked.held, texels }
    }
}

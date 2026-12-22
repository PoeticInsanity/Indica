// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
use windows::core::w;

use super::{Calls, Kind, LatencyResult, Marker, SleepMode, make_version, nvapi};

const IN_FLIGHT: u64 = 2;
const RINGS: u64 = 4;
const BYTES: u64 = 64 << 20;
const WARM: u64 = 170;
const COUNTED: u64 = 60;

#[derive(Clone, Copy, Debug)]
struct Course {
    name: &'static str,
    sleeps: Option<bool>,
    update_ms: f64,
    early: [(f64, f64); 4],
    wave_ms: f64,
    bulk_ms: f64,
    kept: bool,
    marked_late: bool,
    varies: f64,
}

#[derive(Debug, Default)]
struct Seen {
    image_ms: f64,
    card_ms: f64,
    lag_ms: f64,
    slept_ms: f64,
    reports: u32,
}

struct Stage {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    fence: ID3D12Fence,
    swap_chain: IDXGISwapChain3,
    window: HWND,
    from: ID3D12Resource,
    to: ID3D12Resource,
    copies_a_ms: f64,
    calls: Calls,
}

struct Shared(usize);
unsafe impl Sync for Shared {}

fn spin_until(at: Instant) {
    while Instant::now() < at {
        std::hint::spin_loop();
    }
}

fn ms(value: f64) -> Duration {
    Duration::from_secs_f64(value.max(0.0) / 1e3)
}

fn varied(image: u64, by: f64) -> f64 {
    let mixed = (image + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let at = ((mixed ^ (mixed >> 29)) & 0xffff) as f64 / 65_535.0;
    1.0 + by * (2.0 * at - 1.0)
}

fn memory(device: &ID3D12Device) -> ID3D12Resource {
    let mut made: Option<ID3D12Resource> = None;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: BYTES,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }
        .expect("a buffer");
    made.expect("a buffer")
}

impl Stage {
    fn new() -> Self {
        unsafe {
            let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
            let adapter: IDXGIAdapter1 =
                factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).expect("a card");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
            let device = device.expect("a device");
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).expect("a queue");
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                320,
                180,
                None,
                None,
                None,
                None,
            )
            .expect("a hidden window");
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 320,
                Height: 180,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32,
                ..Default::default()
            };
            let swap_chain = factory.CreateSwapChainForHwnd(&queue, window, &desc, None, None).expect("a swap chain");
            let mut stage = Self {
                allocator: device.CreateCommandAllocator(kind).expect("an allocator"),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                swap_chain: windows::core::Interface::cast(&swap_chain).expect("a swap chain"),
                from: memory(&device),
                to: memory(&device),
                copies_a_ms: 10.0,
                calls: nvapi::calls().expect("NVAPI"),
                window,
                queue,
                device,
            };
            for _ in 0..3 {
                let list = [Some(stage.work(40.0))];
                let from = Instant::now();
                stage.queue.ExecuteCommandLists(&list);
                stage.land(1);
                let took = from.elapsed().as_secs_f64() * 1e3;
                stage.copies_a_ms *= 40.0 / took;
                stage.fence.Signal(0).expect("signalled");
            }
            stage
        }
    }

    fn work(&self, card_ms: f64) -> ID3D12CommandList {
        unsafe {
            let list: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &self.allocator, None).expect("a list");
            let whole = card_ms * self.copies_a_ms;
            for _ in 0..whole as u32 {
                list.CopyBufferRegion(&self.to, 0, &self.from, 0, BYTES);
            }
            let rest = ((whole.fract() * BYTES as f64) as u64) & !0xffff;
            if rest > 0 {
                list.CopyBufferRegion(&self.to, 0, &self.from, 0, rest);
            }
            list.Close().expect("closed");
            windows::core::Interface::cast(&list).expect("a list")
        }
    }

    fn land(&self, value: u64) {
        unsafe {
            self.queue.Signal(&self.fence, value).expect("signalled");
        }
        self.wait(value);
    }

    fn wait(&self, value: u64) {
        while unsafe { self.fence.GetCompletedValue() } < value {
            std::thread::yield_now();
        }
    }

    fn give(&self, every_list: Option<bool>) -> i32 {
        let Calls::Nvapi { set_sleep_mode, .. } = self.calls else { return -1 };
        let mut mode = SleepMode {
            version: make_version::<SleepMode>(),
            low_latency: u8::from(every_list.is_some()),
            boost: 0,
            minimum_interval_us: 0,
            use_markers: 1,
            use_min_queue_time: u8::from(every_list == Some(true)),
            reserved: [0; 30],
        };
        unsafe { set_sleep_mode(windows::core::Interface::as_raw(&self.device), &mut mode) }
    }

    fn play(&self, c: Course, first: u64) -> Seen {
        assert_eq!(self.give(c.sleeps), 0, "{}", c.name);
        let rings: Vec<Vec<(f64, [Option<ID3D12CommandList>; 1])>> = (0..RINGS)
            .map(|_| {
                let early = c.early.iter().map(|&(at, work)| (if c.kept { c.wave_ms } else { at }, [Some(self.work(work))]));
                early.chain([(c.wave_ms, [Some(self.work(c.bulk_ms))])]).collect()
            })
            .collect();
        let card = &Shared(windows::core::Interface::as_raw(&self.device) as usize);
        let Calls::Nvapi { sleep, marker, latency: Some(latency), .. } = self.calls else { panic!("no report") };
        let mark = |frame: u64, kind: Kind| {
            let mut m = Marker { version: make_version::<Marker>(), frame, kind: kind as u32, reserved0: 0, reserved: [0; 56] };
            unsafe { marker(card.0 as *mut _, &mut m) };
        };
        let (to_render, updates) = sync_channel::<u64>(0);
        let images = WARM + COUNTED;
        let slept = std::thread::scope(|s| {
            let updating = s.spawn(move || {
                let mut slept = Duration::ZERO;
                for i in 0..images {
                    let before = Instant::now();
                    if c.sleeps.is_some() {
                        unsafe { sleep(card.0 as *mut _) };
                    }
                    let now = Instant::now();
                    if i >= WARM {
                        slept += now - before;
                    }
                    mark(first + i, Kind::SimulationStart);
                    spin_until(now + ms(c.update_ms));
                    mark(first + i, Kind::SimulationEnd);
                    if to_render.send(i).is_err() {
                        break;
                    }
                }
                slept
            });
            for i in updates {
                let frame = first + i;
                if i >= IN_FLIGHT {
                    self.wait(frame - IN_FLIGHT);
                }
                let began = Instant::now();
                let pace = varied(i, c.varies);
                let mut marked = false;
                for (k, (at, list)) in rings[(i % RINGS) as usize].iter().enumerate() {
                    if !marked && (!c.marked_late || k == c.early.len()) {
                        mark(frame, Kind::SubmitStart);
                        marked = true;
                    }
                    spin_until(began + ms(*at * pace));
                    unsafe { self.queue.ExecuteCommandLists(list) };
                }
                spin_until(began + ms(c.wave_ms * pace + 0.5));
                mark(frame, Kind::SubmitEnd);
                mark(frame, Kind::PresentStart);
                let _ = unsafe { self.swap_chain.Present(0, DXGI_PRESENT_ALLOW_TEARING) };
                mark(frame, Kind::PresentEnd);
                unsafe { self.queue.Signal(&self.fence, frame).expect("signalled") };
            }
            updating.join().expect("the update's thread")
        });
        self.wait(first + images - 1);
        let mut result: Box<LatencyResult> = Box::new(LatencyResult::ZERO);
        result.version = make_version::<LatencyResult>();
        assert_eq!(unsafe { latency(windows::core::Interface::as_raw(&self.device), &mut *result) }, 0);
        let mut seen = Seen { slept_ms: slept.as_secs_f64() * 1e3 / COUNTED as f64, ..Seen::default() };
        for r in result.frames.iter().filter(|r| r.frame >= first + WARM && r.frame < first + images && r.gpu_frame_us != 0) {
            seen.reports += 1;
            seen.image_ms += f64::from(r.gpu_frame_us) / 1e3;
            seen.card_ms += f64::from(r.gpu_active_us) / 1e3;
            seen.lag_ms += r.gpu_end.saturating_sub(r.simulation_start) as f64 / 1e3;
        }
        let n = f64::from(seen.reports.max(1));
        (seen.image_ms, seen.card_ms, seen.lag_ms) = (seen.image_ms / n, seen.card_ms / n, seen.lag_ms / n);
        seen
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = self.give(None);
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

#[test]
#[ignore = "keeps this machine's NVIDIA card busy for a minute"]
fn what_the_driver_s_sleep_looks_at() {
    let stage = Stage::new();
    println!("{:.1} copies of {} MB a millisecond", stage.copies_a_ms, BYTES >> 20);
    let light = Course {
        name: "15 ms of card, no sleep",
        sleeps: None,
        update_ms: 8.0,
        early: [(1.0, 1.0), (3.0, 1.0), (5.0, 1.5), (7.0, 1.5)],
        wave_ms: 13.0,
        bulk_ms: 10.0,
        kept: false,
        marked_late: false,
        varies: 0.0,
    };
    let heavy = Course { name: "21 ms of card, no sleep", bulk_ms: 16.0, ..light };
    let late = Course { name: "15 ms, the last list after 22 ms, no sleep", wave_ms: 22.0, ..light };
    let uneven = Course { name: "15 ms, uneven by a fifth, no sleep", varies: 0.2, ..light };
    let courses = [
        light,
        Course { name: "15 ms, the sleep as asked today", sleeps: Some(false), ..light },
        Course { name: "15 ms, the sleep that counts every list", sleeps: Some(true), ..light },
        Course { name: "15 ms, the first lists kept for the last", sleeps: Some(false), kept: true, ..light },
        Course { name: "15 ms, the last list marked as the first", sleeps: Some(false), marked_late: true, ..light },
        heavy,
        Course { name: "21 ms, the sleep as asked today", sleeps: Some(false), ..heavy },
        Course { name: "21 ms, the sleep that counts every list", sleeps: Some(true), ..heavy },
        Course { name: "21 ms, the first lists kept for the last", sleeps: Some(false), kept: true, ..heavy },
        late,
        Course { name: "15 ms, after 22 ms, the sleep as asked today", sleeps: Some(false), ..late },
        Course { name: "15 ms, after 22 ms, that counts every list", sleeps: Some(true), ..late },
        uneven,
        Course { name: "15 ms, uneven, the sleep as asked today", sleeps: Some(false), ..uneven },
        Course { name: "15 ms, uneven, that counts every list", sleeps: Some(true), ..uneven },
    ];
    let mut first = 1;
    for c in courses {
        let seen = stage.play(c, first);
        first += WARM + COUNTED + 10;
        println!(
            "{:44} image {:5.2} ms, card {:5.2}, without work {:5.2}, from the update to the card's end {:5.2}, slept {:5.2} ({} reports)",
            c.name,
            seen.image_ms,
            seen.card_ms,
            seen.image_ms - seen.card_ms,
            seen.lag_ms,
            seen.slept_ms,
            seen.reports
        );
    }
}

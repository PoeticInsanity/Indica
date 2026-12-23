// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::mpsc::{channel, sync_channel};
use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
use windows::core::{Interface, w};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::rules::AMD;
use super::{cq_antilag_exit, cq_antilag_init, cq_antilag_input};
use crate::host::frame_time::{Call, Origin, Pace, pace};
use crate::presentation::lead::Law;

const IN_FLIGHT: u64 = 2;
const RINGS: u64 = 4;
const LISTS: usize = 5;
const STAMPS: u32 = 2 * LISTS as u32;
const BYTES: u64 = 64 << 20;
const WARM: u64 = 170;
const COUNTED: u64 = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sleep {
    None,
    Driver,
    Ours(i64),
}

#[derive(Clone, Copy, Debug)]
struct Course {
    name: &'static str,
    sleep: Sleep,
    update_ms: f64,
    early: [(f64, f64); LISTS - 1],
    wave_ms: f64,
    bulk_ms: f64,
    kept: bool,
    varies: f64,
}

#[derive(Debug, Default)]
struct Seen {
    image_ms: f64,
    card_ms: f64,
    lag_ms: f64,
    slept_ms: f64,
    waited_ms: [f64; LISTS],
    idle_ms: [f64; LISTS],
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
    stamps: ID3D12QueryHeap,
    read: ID3D12Resource,
    mapped: *const u64,
    copies_a_ms: f64,
    a_ms: f64,
    card_a_ms: f64,
}

unsafe impl Sync for Stage {}

fn counter() -> i64 {
    let mut ticks = 0;
    unsafe { QueryPerformanceCounter(&mut ticks) };
    ticks
}

fn varied(image: u64, by: f64) -> f64 {
    let mixed = (image + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let at = ((mixed ^ (mixed >> 29)) & 0xffff) as f64 / 65_535.0;
    1.0 + by * (2.0 * at - 1.0)
}

fn buffer(device: &ID3D12Device, bytes: u64, kind: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let mut made: Option<ID3D12Resource> = None;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
    made.expect("a buffer")
}

fn asked_card() -> (u32, Option<u32>) {
    let Ok(asked) = std::env::var("COROQ_TEST_CARD") else {
        return (AMD, None);
    };
    let mut ids = asked.split(':').map(|id| u32::from_str_radix(id.trim(), 16).expect("vendor:device, in hexadecimal"));
    (ids.next().expect("a vendor"), ids.next())
}

fn card(factory: &IDXGIFactory6) -> IDXGIAdapter1 {
    let (vendor, device) = asked_card();
    let is_it = |d: DXGI_ADAPTER_DESC1| d.VendorId == vendor && device.is_none_or(|device| d.DeviceId == device);
    (0..)
        .map_while(|n| unsafe { factory.EnumAdapters1(n) }.ok())
        .find(|card| unsafe { card.GetDesc1() }.is_ok_and(is_it))
        .expect("that card in this machine")
}

impl Stage {
    fn new() -> Self {
        crate::host::record_losses();
        unsafe {
            let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&card(&factory), D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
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
            let stamps = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: RINGS as u32 * STAMPS, NodeMask: 0 };
            let mut heap: Option<ID3D12QueryHeap> = None;
            device.CreateQueryHeap(&stamps, &mut heap).expect("timestamps");
            let read = buffer(&device, 8 * u64::from(stamps.Count), D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
            let mut mapped = std::ptr::null_mut();
            read.Map(0, None, Some(&mut mapped)).expect("mapped");
            let mut hz = 0;
            QueryPerformanceFrequency(&mut hz);
            let common = D3D12_RESOURCE_STATE_COMMON;
            let mut stage = Self {
                allocator: device.CreateCommandAllocator(kind).expect("an allocator"),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                swap_chain: swap_chain.cast().expect("a swap chain"),
                from: buffer(&device, BYTES, D3D12_HEAP_TYPE_DEFAULT, common),
                to: buffer(&device, BYTES, D3D12_HEAP_TYPE_DEFAULT, common),
                stamps: heap.expect("timestamps"),
                read,
                mapped: mapped.cast(),
                copies_a_ms: 0.5,
                a_ms: hz as f64 / 1e3,
                card_a_ms: queue.GetTimestampFrequency().expect("the card's clock") as f64 / 1e3,
                window,
                queue,
                device,
            };
            for value in 1..=4 {
                let list = [Some(stage.work(40.0, 0, 0))];
                let before = counter();
                stage.queue.ExecuteCommandLists(&list);
                stage.land(value);
                let here = (counter() - before) as f64 / stage.a_ms;
                let [from, to] = [0, 1].map(|at| stage.mapped.add(at).read_volatile());
                let card = (to - from) as f64 / stage.card_a_ms;
                println!("asked 40 ms of the card, it took {card:.1} by its clock, {here:.1} by ours");
                stage.copies_a_ms *= 40.0 / card;
            }
            stage.fence.Signal(0).expect("signalled");
            stage
        }
    }

    fn work(&self, card_ms: f64, ring: u32, at: u32) -> ID3D12CommandList {
        unsafe {
            let list: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &self.allocator, None).expect("a list");
            let first = ring * STAMPS;
            list.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, first + 2 * at);
            let whole = card_ms * self.copies_a_ms;
            for _ in 0..whole as u32 {
                list.CopyBufferRegion(&self.to, 0, &self.from, 0, BYTES);
            }
            let rest = ((whole.fract() * BYTES as f64) as u64) & !0xffff;
            if rest > 0 {
                list.CopyBufferRegion(&self.to, 0, &self.from, 0, rest);
            }
            list.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, first + 2 * at + 1);
            list.ResolveQueryData(
                &self.stamps,
                D3D12_QUERY_TYPE_TIMESTAMP,
                first + 2 * at,
                2,
                &self.read,
                8 * u64::from(first + 2 * at),
            );
            list.Close().expect("closed");
            list.cast().expect("a list")
        }
    }

    fn land(&self, value: u64) {
        unsafe { self.queue.Signal(&self.fence, value) }.expect("signalled");
        self.wait(value);
    }

    fn wait(&self, value: u64) {
        while unsafe { self.fence.GetCompletedValue() } < value {
            std::thread::yield_now();
        }
        if let Err(lost) = unsafe { self.device.GetDeviceRemovedReason() } {
            println!("the card is lost: {lost}");
            std::process::exit(77);
        }
    }

    fn ms(&self, value: f64) -> i64 {
        (value * self.a_ms) as i64
    }

    fn spin_until(&self, at: i64) {
        while counter() < at {
            std::hint::spin_loop();
        }
    }

    fn landed(&self, ring: u64) -> [(i64, i64); LISTS] {
        let (mut card, mut here) = (0, 0);
        unsafe { self.queue.GetClockCalibration(&mut card, &mut here) }.expect("the two clocks");
        let at = |stamp: usize| {
            let ticks = unsafe { self.mapped.add(ring as usize * STAMPS as usize + stamp).read_volatile() };
            here as i64 + ((ticks as f64 - card as f64) * self.a_ms / self.card_a_ms) as i64
        };
        std::array::from_fn(|k| (at(2 * k), at(2 * k + 1)))
    }

    fn play(&self, c: Course) -> Seen {
        let rings: Vec<Vec<(f64, [Option<ID3D12CommandList>; 1])>> = (0..RINGS as u32)
            .map(|ring| {
                let early = c.early.iter().enumerate().map(|(k, &(at, work))| {
                    (if c.kept { c.wave_ms } else { at }, [Some(self.work(work, ring, k as u32))])
                });
                early.chain([(c.wave_ms, [Some(self.work(c.bulk_ms, ring, LISTS as u32 - 1))])]).collect()
            })
            .collect();
        unsafe { self.fence.Signal(0) }.expect("signalled");
        let (to_render, updates) = sync_channel::<(u64, i64)>(0);
        let images = WARM + COUNTED;
        let (to_law, paces) = channel::<Pace>();
        let mut seen = Seen::default();
        let slept = std::thread::scope(|s| {
            let updating = s.spawn(move || {
                let mut slept = 0;
                let (mut law, mut last) = (Law::new(if let Sleep::Ours(idle) = c.sleep { idle } else { 0 }), None::<Instant>);
                for i in 0..images {
                    let before = counter();
                    match c.sleep {
                        Sleep::None => {}
                        Sleep::Driver => assert_eq!(unsafe { cq_antilag_input(true) }, 0, "{}", c.name),
                        Sleep::Ours(_) => {
                            let wait = law.wait(paces.try_iter(), last.map(|at| at.elapsed()));
                            if !wait.is_zero() {
                                std::thread::sleep(wait);
                            }
                            last = Some(Instant::now());
                        }
                    }
                    let now = counter();
                    if i >= WARM {
                        slept += now - before;
                    }
                    let ready = now + self.ms(c.update_ms);
                    self.spin_until(ready);
                    if to_render.send((i, now)).is_err() {
                        break;
                    }
                }
                slept
            });
            let mut sent = [[0; LISTS]; RINGS as usize];
            let mut began = [0; RINGS as usize];
            let mut last_end = 0;
            let mut first_end = 0;
            let mut look = |i: u64, sent: &[i64; LISTS], began: i64| {
                let lists = self.landed(i % RINGS);
                let calls: [Call; LISTS] = std::array::from_fn(|k| {
                    let (start, end) = (lists[k].0 as u64, lists[k].1 as u64);
                    Call { start, end, sent: Some(sent[k] as u64), origin: Origin::Title }
                });
                if i > 0
                    && let Some(known) = pace(&calls, last_end as u64)
                {
                    let _ = to_law.send(known.map(|ticks| (ticks as f64 * 1e3 / self.a_ms) as i64));
                }
                let mut idle_since = last_end;
                for (k, &(from, to)) in lists.iter().enumerate() {
                    if i >= WARM {
                        seen.card_ms += (to - from) as f64;
                        seen.waited_ms[k] += (from - sent[k]) as f64;
                        seen.idle_ms[k] += (from - idle_since).max(0) as f64;
                    }
                    idle_since = to;
                }
                last_end = idle_since;
                if i + 1 == WARM {
                    first_end = last_end;
                }
                if i >= WARM {
                    seen.lag_ms += (last_end - began) as f64;
                    seen.image_ms = (last_end - first_end) as f64;
                }
            };
            for (i, started) in updates {
                let ring = (i % RINGS) as usize;
                if i >= IN_FLIGHT {
                    self.wait(i + 1 - IN_FLIGHT);
                    let done = i - IN_FLIGHT;
                    look(done, &sent[(done % RINGS) as usize], began[(done % RINGS) as usize]);
                }
                began[ring] = started;
                let opened = counter();
                let pace = varied(i, c.varies);
                for (k, (at, list)) in rings[ring].iter().enumerate() {
                    self.spin_until(opened + self.ms(*at * pace));
                    sent[ring][k] = counter();
                    unsafe { self.queue.ExecuteCommandLists(list) };
                }
                self.spin_until(opened + self.ms(c.wave_ms * pace + 0.5));
                let _ = unsafe { self.swap_chain.Present(0, DXGI_PRESENT_ALLOW_TEARING) };
                unsafe { self.queue.Signal(&self.fence, i + 1) }.expect("signalled");
            }
            self.wait(images);
            for done in images - IN_FLIGHT..images {
                look(done, &sent[(done % RINGS) as usize], began[(done % RINGS) as usize]);
            }
            updating.join().expect("the update's thread")
        });
        if c.sleep == Sleep::Driver {
            assert_eq!(unsafe { cq_antilag_input(false) }, 0, "{}", c.name);
        }
        let mean = |sum: f64| sum / COUNTED as f64 / self.a_ms;
        Seen {
            image_ms: mean(seen.image_ms),
            card_ms: mean(seen.card_ms),
            lag_ms: mean(seen.lag_ms),
            slept_ms: mean(slept as f64),
            waited_ms: seen.waited_ms.map(mean),
            idle_ms: seen.idle_ms.map(mean),
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

#[test]
#[ignore = "keeps a card of this machine busy for a minute: its Radeon, or the one of COROQ_TEST_CARD=vendor:device"]
fn what_the_driver_s_wait_and_ours_do_on_a_card() {
    let stage = Stage::new();
    println!("{:.2} copies of {} MB a millisecond", stage.copies_a_ms, BYTES >> 20);
    let ready = if asked_card().0 == AMD { unsafe { cq_antilag_init(stage.device.as_raw()) } } else { -1 };
    println!("Anti-Lag 2: {ready:#x}");
    let light = Course {
        name: "15 ms of card, no sleep",
        sleep: Sleep::None,
        update_ms: 8.0,
        early: [(1.0, 1.0), (3.0, 1.0), (5.0, 1.5), (7.0, 1.5)],
        wave_ms: 13.0,
        bulk_ms: 10.0,
        kept: false,
        varies: 0.0,
    };
    let heavy = Course { name: "21 ms of card, no sleep", bulk_ms: 16.0, ..light };
    let late = Course { name: "15 ms, the last list after 22 ms, no sleep", wave_ms: 22.0, ..light };
    let uneven = Course { name: "15 ms, uneven by a fifth, no sleep", varies: 0.2, ..light };
    let courses = [
        light,
        Course { name: "15 ms, the driver's wait", sleep: Sleep::Driver, ..light },
        Course { name: "15 ms, its wait, the first lists kept", sleep: Sleep::Driver, kept: true, ..light },
        Course { name: "15 ms, our wait", sleep: Sleep::Ours(150), ..light },
        Course { name: "15 ms, our wait, 0.5 ms without work", sleep: Sleep::Ours(500), ..light },
        heavy,
        Course { name: "21 ms, the driver's wait", sleep: Sleep::Driver, ..heavy },
        Course { name: "21 ms, its wait, the first lists kept", sleep: Sleep::Driver, kept: true, ..heavy },
        Course { name: "21 ms, our wait", sleep: Sleep::Ours(150), ..heavy },
        Course { name: "21 ms, our wait, 0.5 ms without work", sleep: Sleep::Ours(500), ..heavy },
        late,
        Course { name: "15 ms, after 22 ms, the driver's wait", sleep: Sleep::Driver, ..late },
        Course { name: "15 ms, after 22 ms, our wait", sleep: Sleep::Ours(150), ..late },
        uneven,
        Course { name: "15 ms, uneven, the driver's wait", sleep: Sleep::Driver, ..uneven },
        Course { name: "15 ms, uneven, our wait", sleep: Sleep::Ours(150), ..uneven },
    ];
    let mut free_lag = 0.0;
    for c in courses.into_iter().filter(|c| ready == 0 || c.sleep != Sleep::Driver) {
        let seen = stage.play(c);
        match c.sleep {
            Sleep::None => free_lag = seen.lag_ms,
            Sleep::Ours(_) if seen.slept_ms > 1.0 => assert!(seen.lag_ms < free_lag, "{}: {seen:?} against {free_lag} ms", c.name),
            _ => {}
        }
        println!(
            "{:44} image {:5.2} ms, card {:5.2}, without work {:5.2}, from the update to the card's end {:5.2}, slept {:5.2}; \
             before each list: waited {:.1?}, card without work {:.1?}",
            c.name,
            seen.image_ms,
            seen.card_ms,
            seen.image_ms - seen.card_ms,
            seen.lag_ms,
            seen.slept_ms,
            seen.waited_ms,
            seen.idle_ms,
        );
    }
    if ready == 0 {
        unsafe { cq_antilag_exit() };
    }
}

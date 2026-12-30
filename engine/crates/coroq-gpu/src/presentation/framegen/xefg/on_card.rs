// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod amd;
mod chain;
mod waits;
mod world;

use std::mem::ManuallyDrop;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
use windows::core::w;

use super::behind::Place;
use super::*;
use crate::presentation::middle_image;
pub(crate) use amd::a_chain_of_amds;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
use world::{Drawn, FRAMES, SIZE, Scene, Seen};

const NAME: &str = "generated_pictures_stand_where_they_should";
const PICTURES: usize = FRAMES as usize * 4 + 16;
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

fn number<T: std::str::FromStr>(name: &str, usual: T) -> T {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(usual)
}

fn heap(kind: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() }
}

fn ticks(device: &ID3D12Device, count: u32) -> ID3D12QueryHeap {
    let mut ticks = None;
    let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 };
    unsafe { device.CreateQueryHeap(&desc, &mut ticks) }.expect("a query heap");
    ticks.expect("a query heap")
}

fn flat(size: [u32; 2], format: DXGI_FORMAT) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: size[0].into(),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    }
}

fn made(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap(kind), D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("a resource");
    made.expect("a resource")
}

fn buffer(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, bytes: u64) -> ID3D12Resource {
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
    let up = kind == D3D12_HEAP_TYPE_UPLOAD;
    made(device, kind, &desc, if up { D3D12_RESOURCE_STATE_GENERIC_READ } else { D3D12_RESOURCE_STATE_COPY_DEST })
}

fn pitch(width: u32, texel: u32) -> u32 {
    (width * texel).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT)
}

fn whole(texture: &ID3D12Resource) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    }
}

fn rows_in(buffer: &ID3D12Resource, size: [u32; 2], format: DXGI_FORMAT) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: format,
                    Width: size[0],
                    Height: size[1],
                    Depth: 1,
                    RowPitch: pitch(size[0], 4),
                },
            },
        },
    }
}

fn filled(device: &ID3D12Device, size: [u32; 2], texels: &[[u8; 4]]) -> ID3D12Resource {
    let pitch = pitch(size[0], 4) as usize;
    let buffer = buffer(device, D3D12_HEAP_TYPE_UPLOAD, (pitch * size[1] as usize) as u64);
    unsafe {
        let mut to = std::ptr::null_mut();
        buffer.Map(0, None, Some(&mut to)).expect("mapped");
        for (y, row) in texels.chunks_exact(size[0] as usize).enumerate() {
            std::ptr::copy_nonoverlapping(row.as_ptr().cast::<u8>(), to.cast::<u8>().add(y * pitch), row.len() * 4);
        }
        buffer.Unmap(0, None);
    }
    buffer
}

struct Given {
    color: ID3D12Resource,
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
    drawn: Drawn,
}

type Listed = (u64, ID3D12CommandAllocator, ID3D12GraphicsCommandList, Vec<ID3D12Resource>);

struct Title {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    ticks: ID3D12QueryHeap,
    near: ID3D12Resource,
    sent: u64,
    lists: Vec<Listed>,
    blocks: [ID3D12Resource; 2],
    a_copy_ms: f64,
}

const TICKS: u32 = FRAMES * 2;
const SENDS: u32 = 6;
const BLOCK: u64 = 64 << 20;

impl Title {
    fn new(device: &ID3D12Device) -> Title {
        unsafe {
            Title {
                ticks: ticks(device, TICKS),
                near: buffer(device, D3D12_HEAP_TYPE_READBACK, u64::from(TICKS) * 8),
                queue: device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue"),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                device: device.clone(),
                sent: 0,
                lists: Vec::new(),
                blocks: [(); 2].map(|()| buffer(device, D3D12_HEAP_TYPE_DEFAULT, BLOCK)),
                a_copy_ms: f64::INFINITY,
            }
        }
    }

    fn sends(&mut self, record: impl FnOnce(&ID3D12GraphicsCommandList) -> Vec<ID3D12Resource>) {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        unsafe {
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            let read = record(&list);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.sent += 1;
            self.queue.Signal(&self.fence, self.sent).expect("signalled");
            let done = self.fence.GetCompletedValue();
            self.lists.retain(|(value, ..)| *value > done);
            self.lists.push((self.sent, allocator, list, read));
        }
    }

    fn works(&mut self, copies: u32) {
        let [from, to] = self.blocks.clone();
        let sent = copies.clamp(1, SENDS);
        for n in 0..sent {
            self.sends(|list| {
                (n..copies).step_by(sent as usize).for_each(|_| unsafe { list.CopyBufferRegion(&to, 0, &from, 0, BLOCK) });
                Vec::new()
            });
        }
    }

    fn copies_for(&self, ms: f64) -> u32 {
        if ms > 0.0 { number("COROQ_TEST_XESS_COPIES", (ms / self.a_copy_ms).round().max(1.0) as u32) } else { 0 }
    }

    fn works_for(&mut self, ms: f64) {
        match self.copies_for(ms) {
            0 => {}
            copies => self.works(copies),
        }
    }

    fn alone_ms(&mut self, ms: f64) -> f64 {
        const TIMES: u32 = 24;
        self.landed();
        self.works_for(ms);
        self.landed();
        let began = Instant::now();
        (0..TIMES).for_each(|_| self.works_for(ms));
        self.landed();
        began.elapsed().as_secs_f64() * 1e3 / f64::from(TIMES)
    }

    fn weighed(&mut self) -> f64 {
        const COPIES: u32 = 6;
        for n in 0..FRAMES {
            self.notes(n * 2);
            self.works(COPIES);
            self.notes(n * 2 + 1);
        }
        self.a_copy_ms = self.took_ms().last().copied().unwrap_or_default().max(1e-3) / f64::from(COPIES);
        self.a_copy_ms
    }

    fn notes(&mut self, tick: u32) {
        let ticks = self.ticks.clone();
        self.sends(|list| {
            unsafe { list.EndQuery(&ticks, D3D12_QUERY_TYPE_TIMESTAMP, tick) };
            Vec::new()
        });
    }

    fn took_ms(&mut self) -> Vec<f64> {
        let (ticks, near) = (self.ticks.clone(), self.near.clone());
        self.sends(|list| {
            unsafe { list.ResolveQueryData(&ticks, D3D12_QUERY_TYPE_TIMESTAMP, 0, TICKS, &near, 0) };
            Vec::new()
        });
        self.landed();
        let mut read = vec![[0u64; 2]; FRAMES as usize];
        unsafe {
            let a_second = self.queue.GetTimestampFrequency().expect("a frequency") as f64;
            let mut from = std::ptr::null_mut();
            self.near.Map(0, None, Some(&mut from)).expect("mapped");
            std::ptr::copy_nonoverlapping(from.cast::<[u64; 2]>(), read.as_mut_ptr(), read.len());
            self.near.Unmap(0, None);
            read.iter().map(|[from, to]| to.saturating_sub(*from) as f64 / a_second * 1e3).collect()
        }
    }

    fn landed(&self) {
        unsafe {
            self.fence.SetEventOnCompletion(self.sent, Default::default()).expect("done");
            self.device.GetDeviceRemovedReason().expect("the card is still there");
        }
    }

    fn given(&mut self, drawn: Drawn) -> Given {
        let render = drawn.render;
        let color = filled(&self.device, SIZE, &drawn.color);
        let near = [&drawn.depth, &drawn.vectors].map(|texels| filled(&self.device, render, texels));
        let formats = [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT];
        let far = formats.map(|f| made(&self.device, D3D12_HEAP_TYPE_DEFAULT, &flat(render, f), D3D12_RESOURCE_STATE_COPY_DEST));
        self.sends(|list| {
            for ((near, far), format) in near.iter().zip(&far).zip(formats) {
                unsafe {
                    list.CopyTextureRegion(&whole(far), 0, 0, 0, &rows_in(near, render, format), None);
                    list.ResourceBarrier(&[crate::host::transition(far, D3D12_RESOURCE_STATE_COPY_DEST, REST)]);
                }
            }
            near.into_iter().chain(far.clone()).collect()
        });
        let [depth, vectors] = far;
        Given { color, depth, vectors, drawn }
    }
}

const LEGS: [(usize, u32); 6] = [(0, 2), (0, 1), (1, 2), (1, 1), (0, 3), (1, 3)];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Number {
    Whole,
    Later,
    Ahead,
    Unslept,
    OneInTwo,
    Gaps,
}

impl Number {
    fn of(word: &str) -> Option<Number> {
        match word.trim() {
            "whole" => Some(Number::Whole),
            "later" => Some(Number::Later),
            "ahead" => Some(Number::Ahead),
            "unslept" => Some(Number::Unslept),
            "half" => Some(Number::OneInTwo),
            "gaps" => Some(Number::Gaps),
            _ => None,
        }
    }

    fn takes(self, second: bool, first: bool, last: &mut u32, sleeps: &mut impl FnMut(u32)) -> u32 {
        let mut next = |last: &mut u32, slept: bool| {
            *last += 1;
            if slept {
                sleeps(*last);
            }
        };
        match self {
            Number::Whole => next(last, true),
            Number::Later | Number::Unslept if second => return *last + 1,
            Number::Later | Number::Unslept => {
                next(last, self == Number::Later);
                next(last, true);
            }
            Number::Ahead | Number::OneInTwo if second => return *last - 1,
            Number::Ahead | Number::OneInTwo | Number::Gaps => {
                if first {
                    next(last, true);
                }
                next(last, true);
                next(last, true);
                return *last - 2;
            }
        }
        *last
    }

    fn asked() -> Option<Number> {
        Number::of(&std::env::var("COROQ_TEST_XESS_MIDDLE").ok()?)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Pace {
    every: Option<Duration>,
    load_ms: f64,
}

impl Pace {
    fn of(word: &str) -> Option<Pace> {
        match word.strip_prefix("busy") {
            Some(ms) => Some(Pace { every: None, load_ms: ms.parse().ok()? }),
            None => Some(Pace { every: Some(Duration::from_secs_f64(word.parse::<f64>().ok()? / 1e3)), load_ms: 0.0 }),
        }
    }

    fn words(&self) -> String {
        match (self.every, self.load_ms > 0.0) {
            (Some(every), _) => format!("a frame every {every:.2?}"),
            (None, false) => "as fast as it goes".to_owned(),
            (None, true) => format!("as fast as it goes with {:.1} ms of work a frame", self.load_ms),
        }
    }
}

struct Leg {
    scene: &'static Scene,
    count: u32,
    pace: Pace,
    middle: Option<Number>,
}

impl Leg {
    fn name(&self) -> String {
        let middle = self.middle.map_or(String::new(), |number| format!("-numbers-{number:?}").to_lowercase());
        format!("{}-{}x{middle}", self.scene.name, self.count + 1)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Not,
    Pictures,
    Speed(usize),
}

struct Played {
    a_frame_ms: f64,
    seen: Vec<Seen>,
    statuses: Vec<String>,
    card_ms: Vec<f64>,
    held_ms: Vec<f64>,
    slept_ms: Vec<f64>,
    awake: u32,
}

fn play(
    rt: &Runtime,
    title: &mut Title,
    proxy: &IDXGISwapChain3,
    given: &[Given],
    leg: &Leg,
    last: &mut u32,
    look: Look,
) -> Played {
    let (fg, low) = (rt.fg_handle as abi::Handle, rt.xell_handle as abi::Handle);
    let mark = |id: u32, kind: u32| {
        unsafe { (rt.xell.marker)(low, id, kind) };
    };
    let mut statuses = Vec::new();
    let mut announced = 0;
    let (mut held_ms, mut slept_ms, mut awake) = (Vec::new(), Vec::new(), 0);
    let mut sleeps = |id: u32| {
        let asked = Instant::now();
        awake += u32::from(!abi::succeeded(unsafe { (rt.xell.sleep)(low, id) }));
        slept_ms.push(asked.elapsed().as_secs_f64() * 1e3);
    };
    let mut refused = Vec::new();
    let mut check = |what: &str, result: i32| {
        if !abi::succeeded(result) {
            refused.push(format!("{what}: {result} ({})", abi::fg_words(result)));
        }
    };
    let (frames, bare) = if let Look::Speed(frames) = look { (frames, true) } else { (given.len(), false) };
    chain::kept().begins();
    chain::kept().blind(bare);
    let mut began = Instant::now();
    let first = frames / 6;
    for (n, given) in given.iter().cycle().take(frames).enumerate() {
        if bare && n == first {
            title.landed();
            began = Instant::now();
        }
        let between = leg.middle.filter(|number| *number != Number::Gaps && n % 2 == 1);
        if between == Some(Number::OneInTwo) && n % 4 == 3 {
            continue;
        }
        if between.is_some() {
            title.landed();
        }
        let id = leg.middle.unwrap_or(Number::Whole).takes(between.is_some(), n == 0, last, &mut sleeps);
        if let Some(every) = leg.pace.every.filter(|_| between.is_none()) {
            while began.elapsed() < every * n as u32 {
                std::thread::yield_now();
            }
        }
        let marked = matches!(between, None | Some(Number::Whole));
        [0, 1, 2].iter().filter(|_| marked).for_each(|kind| mark(id, *kind));
        title.works_for(leg.pace.load_ms);
        let back: ID3D12Resource = unsafe { proxy.GetBuffer(proxy.GetCurrentBackBufferIndex()) }.expect("a back buffer");
        title.sends(|list| unsafe {
            let [rest, copied] = [D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_DEST];
            list.ResourceBarrier(&[crate::host::transition(&back, rest, copied)]);
            list.CopyTextureRegion(&whole(&back), 0, 0, 0, &rows_in(&given.color, SIZE, DXGI_FORMAT_R8G8B8A8_UNORM), None);
            list.ResourceBarrier(&[crate::host::transition(&back, copied, rest)]);
            vec![back.clone()]
        });
        let render = given.drawn.render;
        check("its number", unsafe { (rt.fg.present_id)(fg, id) });
        for (kind, [left, top, width, height]) in tags_of(render, render, [0, 0, SIZE[0], SIZE[1]], SIZE, false) {
            let resource = if kind == abi::RES_DEPTH { &given.depth } else { &given.vectors };
            let data = abi::ResourceData {
                kind,
                validity: abi::UNTIL_NEXT_PRESENT,
                base: abi::Size { x: left, y: top },
                size: abi::Size { x: width, y: height },
                resource: resource.as_raw(),
                state: REST.0 as u32,
            };
            check("a tag", unsafe { (rt.fg.tag)(fg, std::ptr::null_mut(), id, &data) });
        }
        let frame_ms = leg.pace.every.map_or(leg.pace.load_ms.max(8.0) as f32, |every| every.as_secs_f32() * 1e3);
        let camera = leg.scene.camera((n % FRAMES as usize) as f32);
        let fraction = render.map(|size| 1.0 / size as f32);
        let constants = frame_constants(&camera.view, &camera.projection, [0.0; 2], fraction, render, n == 0, frame_ms);
        check("its constants", unsafe { (rt.fg.constants)(fg, id, &constants) });
        if n == 0 {
            check("off", unsafe { (rt.fg.enabled)(fg, 0) });
            if leg.count > 0 {
                check("the count", unsafe { (rt.fg.interpolated)(fg, leg.count) });
                check("on", unsafe { (rt.fg.enabled)(fg, 1) });
            }
        }
        [3, 4].iter().filter(|_| marked).for_each(|kind| mark(id, *kind));
        if !bare {
            title.notes(n as u32 * 2);
        }
        let place = match (leg.middle, between) {
            (None | Some(Number::Gaps), _) => Place::Alone,
            (_, None) => Place::First,
            (_, Some(_)) => Place::Second,
        };
        behind::begins(leg.count, place);
        let asked = Instant::now();
        unsafe { proxy.Present(0, DXGI_PRESENT(0)) }.ok().expect("presented");
        held_ms.push(asked.elapsed().as_secs_f64() * 1e3);
        if !bare {
            title.notes(n as u32 * 2 + 1);
        }
        if marked {
            mark(id, 5);
        }
        let mut status = abi::PresentStatus::default();
        check("the status", unsafe { (rt.fg.status)(fg, &mut status) });
        announced += status.presented as usize;
        statuses.push(format!("{}/{}/{}", status.presented, status.result, status.enabled));
    }
    title.landed();
    if leg.middle.is_some() {
        *last += 1;
        sleeps(*last);
    }
    let a_frame_ms = began.elapsed().as_secs_f64() * 1e3 / (frames - if bare { first } else { 0 }) as f64;
    let last = Duration::from_secs_f64(number("COROQ_TEST_XESS_LAST", 2.0));
    let seen = if bare { Vec::new() } else { chain::kept().ends(announced, last, look == Look::Pictures) };
    check("off", unsafe { (rt.fg.enabled)(fg, 0) });
    refused.dedup();
    refused.iter().for_each(|refused| println!("  refused: {refused}"));
    Played { a_frame_ms, seen, statuses, card_ms: if bare { Vec::new() } else { title.took_ms() }, held_ms, slept_ms, awake }
}

fn takes_another_size(title: &mut Title, proxy: &IDXGISwapChain3, buffers: u32) {
    title.landed();
    title.lists.clear();
    let flags = DXGI_SWAP_CHAIN_FLAG(unsafe { proxy.GetDesc1() }.expect("its form").Flags as i32);
    for [width, height] in [SIZE.map(|v| v / 2), SIZE] {
        unsafe { proxy.ResizeBuffers(buffers, width, height, DXGI_FORMAT_UNKNOWN, flags) }.expect("another size");
    }
}

#[derive(Default)]
struct Told {
    generated: Vec<[f32; 3]>,
    turns: Vec<[f32; 2]>,
    gaps: Vec<f32>,
}

fn on_a_screen(queued: &[(f64, u32)], refresh_ms: f64) -> Vec<Option<f64>> {
    let mut at = vec![None; queued.len()];
    let (mut next, mut left) = (0, 0i64);
    let first = queued.first().map_or(0.0, |(ready, _)| *ready);
    for blank in 0.. {
        if next >= queued.len() {
            break;
        }
        let now = first + refresh_ms * f64::from(blank);
        let mut shows: Option<usize> = None;
        while let Some(&(ready, holds)) = queued.get(next)
            && ready <= now
            && shows.map_or(left <= 0 || holds == 0, |shown| queued[shown].1 == 0)
        {
            (shows, left, next) = (Some(next), i64::from(holds), next + 1);
        }
        if let Some(shows) = shows {
            at[shows] = Some(now);
        }
        left -= 1;
    }
    at
}

fn screen_ms() -> Option<f64> {
    std::env::var("COROQ_TEST_XESS_HZ").ok()?.trim().parse::<f64>().ok().map(|hz| 1e3 / hz)
}

fn told(leg: &Leg, given: &[Given], played: &Played, pictures: bool) -> Told {
    let name = leg.name();
    println!("== {name}, {}: {} frames given, {} pictures shown", leg.pace.words(), given.len(), played.seen.len());
    println!("  shown/result/on after each present: {}", played.statuses.join(" "));
    let words = |ms: &[f64]| ms.iter().map(|ms| format!("{ms:.2}")).collect::<Vec<_>>().join(" ");
    println!("  the card's ms for each present: {}", words(&played.card_ms));
    println!("  the program held for, ms: {}", words(&played.held_ms));
    println!("  each sleep, ms: {}; {} refused", words(&played.slept_ms), played.awake);
    let kept: Vec<usize> = (FRAMES as usize / 2..FRAMES as usize / 2 + 2).collect();
    let (mut before, mut frame, mut nth) = (None::<f64>, None::<usize>, 0);
    let mut generated = Vec::new();
    let mut batches: Vec<Vec<f64>> = Vec::new();
    let mut gaps = Vec::new();
    let queued: Vec<(f64, u32)> = played.seen.iter().map(|seen| (seen.ready, seen.held)).collect();
    let on_screen = screen_ms().map(|refresh_ms| on_a_screen(&queued, refresh_ms));
    if let Some(on_screen) = &on_screen {
        let never = on_screen.iter().filter(|at| at.is_none()).count();
        println!("  on a screen of {:.0} Hz: {never} of {} pictures never shown", 1e3 / screen_ms().unwrap_or(1.0), on_screen.len());
    }
    for (k, seen) in played.seen.iter().enumerate() {
        let at = on_screen.as_ref().and_then(|at| at[k]).unwrap_or(seen.ready);
        let gap = before.map_or(0.0, |before| at - before);
        before = Some(at);
        let own = given.iter().position(|given| seen.is(&given.drawn));
        if let Some(own) = own {
            (frame, nth) = (Some(own), 0);
        } else {
            nth += 1;
            if nth == 1 {
                batches.push(Vec::new());
            }
        }
        if let Some(batch) = batches.last_mut() {
            batch.push(at);
        }
        let read = leg.scene.read(seen);
        let words: Vec<String> = read.iter().map(|(name, r)| format!("{name} {:6.2} ({:4.1})", r.at, r.off)).collect();
        let what = own.map_or_else(|| format!("made {nth}"), |own| format!("own {own}"));
        let by = if seen.by == std::thread::current().id() { "us" } else { "them" };
        let took = seen.ready - seen.called;
        let held = if seen.held > 0 { format!("  held {}", seen.held) } else { String::new() };
        println!("  {k:3} {gap:7.2} ms, {took:5.2} after the call  {what:8} by {by:4}  {}{held}", words.join("  "));
        if let (None, Some(frame)) = (own, frame) {
            generated.extend(read.iter().map(|(_, r)| [nth as f32, r.at - frame as f32, r.off]));
        }
        if k > played.seen.len() / 3 {
            gaps.push(gap as f32);
        }
        if let Some(folder) = std::env::var_os("COROQ_TEST_OUT").filter(|_| pictures)
            && frame.is_some_and(|frame| kept.contains(&frame))
        {
            let file = format!("{name}-{k:03}-{}.ppm", what.replace(' ', "-"));
            std::fs::write(Path::new(&folder).join(file), seen.picture()).expect("the picture");
        }
    }
    let mean = gaps.iter().sum::<f32>() / gaps.len().max(1) as f32;
    let apart = (gaps.iter().map(|gap| (gap - mean).powi(2)).sum::<f32>() / gaps.len().max(1) as f32).sqrt();
    println!("  between two pictures, past the first third: {mean:.2} ms, {apart:.2} apart");
    if leg.middle.is_some() {
        let shown: Vec<(Option<usize>, f64)> =
            played.seen.iter().map(|seen| (given.iter().position(|given| seen.is(&given.drawn)), seen.ready)).collect();
        of_each_step(&shown, leg.count).iter().for_each(|step| println!("  a step's pictures, in parts of it: {step:.3?}"));
    }
    let whole = |batch: &&[Vec<f64>]| batch[0].len() == leg.count as usize + 1;
    let turns = batches.windows(2).skip(1).filter(whole).flat_map(|pair| {
        let [from, until] = [0, 1].map(|i| pair[i][0]);
        let share = move |(nth, at): (usize, &f64)| [nth as f32, ((at - from) / (until - from)) as f32];
        pair[0].iter().enumerate().skip(1).map(share).collect::<Vec<_>>()
    });
    Told { generated, turns: turns.collect(), gaps }
}

fn of_each_step(shown: &[(Option<usize>, f64)], count: u32) -> Vec<Vec<f64>> {
    let each = 2 * (count as usize + 1);
    let titles: Vec<usize> = shown.iter().enumerate().filter(|(_, (own, _))| own.is_some_and(|own| own % 2 == 0)).map(|(at, _)| at).collect();
    let steps = titles.windows(2).filter(|step| step[1] - step[0] == each);
    let parts = steps.map(|step| {
        let [from, until] = [step[0], step[1]].map(|at| shown[at].1);
        shown[step[0]..=step[1]].windows(2).map(|two| (two[1].1 - two[0].1) / (until - from)).collect()
    });
    parts.collect()
}

fn middle(mut of: Vec<f32>) -> [f32; 3] {
    of.sort_by(f32::total_cmp);
    of.get(of.len() / 2).map_or([f32::NAN; 3], |&middle| [middle, of[0], of[of.len() - 1]])
}

fn verdict(what: &str, of: Vec<f32>, wanted: f32) -> String {
    let (times, [middle, least, most]) = (of.len(), middle(of));
    let right = if (middle - wanted).abs() <= wanted / 10.0 { "YES" } else { "NO" };
    format!("{right} {what} at {middle:.3} of the way ({least:.2} to {most:.2}, read {times} times); {wanted:.3} wanted")
}

fn mean(of: &[f32]) -> f32 {
    of.iter().sum::<f32>() / of.len().max(1) as f32
}

fn on_screens(what: &str, gaps: &[f32], refresh_ms: f32) -> String {
    let wanted = mean(gaps);
    let near = gaps.iter().filter(|gap| (*gap - wanted).abs() <= refresh_ms * 1.05).count();
    let right = if near * 10 >= gaps.len() * 9 { "YES" } else { "NO" };
    format!("{right} {what}, one picture every {wanted:.2} ms on average, {near} of {} within a refresh of it", gaps.len())
}

fn steady(what: &str, mut gaps: Vec<f32>, wanted: Option<f32>) -> String {
    let wanted = wanted.unwrap_or_else(|| mean(&gaps));
    gaps.sort_by(f32::total_cmp);
    let at = |tenths: usize| gaps.get(gaps.len() * tenths / 10).copied().unwrap_or(f32::NAN);
    let right = if [1, 9].iter().all(|&tenths| (at(tenths) - wanted).abs() <= wanted / 5.0) { "YES" } else { "NO" };
    let [low, middle, high] = [1, 5, 9].map(at);
    format!("{right} {what}, one picture every {middle:.2} ms ({low:.2} to {high:.2}, 8 of 10 of {} times); {wanted:.2} wanted", gaps.len())
}

fn messages(device: &ID3D12Device) -> Vec<String> {
    let Ok(layer) = device.cast::<ID3D12InfoQueue>() else { return vec!["no debug layer".to_owned()] };
    let mut said: Vec<(String, u32)> = Vec::new();
    for at in 0..unsafe { layer.GetNumStoredMessages() } {
        let mut bytes = 0;
        if unsafe { layer.GetMessage(at, None, &mut bytes) }.is_err() {
            continue;
        }
        let mut room = vec![0u64; bytes.div_ceil(8)];
        let message = room.as_mut_ptr().cast::<D3D12_MESSAGE>();
        if unsafe { layer.GetMessage(at, Some(message), &mut bytes) }.is_err() {
            continue;
        }
        let message = unsafe { &*message };
        if message.Severity.0 > D3D12_MESSAGE_SEVERITY_WARNING.0 {
            continue;
        }
        let text = unsafe { std::ffi::CStr::from_ptr(message.pDescription.cast()) }.to_string_lossy().into_owned();
        let kind = format!("{:?} {:?}", message.Severity, message.ID);
        match said.iter_mut().find(|(known, _)| known.starts_with(&kind)) {
            Some((_, times)) => *times += 1,
            None => said.push((format!("{kind}: {text}"), 1)),
        }
    }
    said.into_iter().map(|(text, times)| format!("{times} times: {text}")).collect()
}

fn asked_for(device: &ID3D12Device, queue: &ID3D12CommandQueue) -> (IDXGIFactory2, HWND, DXGI_SWAP_CHAIN_DESC1) {
    let made = a_window_for();
    chain::keeps_the_pictures(&made.0, device, queue);
    made
}

fn a_window_for() -> (IDXGIFactory2, HWND, DXGI_SWAP_CHAIN_DESC1) {
    let window = unsafe {
        let hidden = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let [width, height] = SIZE.map(|v| v as i32);
        CreateWindowExW(hidden, w!("STATIC"), w!(""), WS_POPUP, 0, 0, width, height, None, None, None, None)
    };
    let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }.expect("DXGI");
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: SIZE[0],
        Height: SIZE[1],
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: crate::host::back_buffers(),
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        ..Default::default()
    };
    (factory, window.expect("a hidden window"), desc)
}

fn a_chain_for(device: &ID3D12Device, queue: &ID3D12CommandQueue) -> (Option<IDXGISwapChain3>, u32) {
    super::super::swap_maker::decide();
    assert!(asked(), "XeSS is the frame generator of this start");
    let (factory, window, desc) = asked_for(device, queue);
    let proxy = swap_chain(&factory, queue, window, &desc);
    println!("{}; {:?}", status(), version());
    println!("unlock: {}", super::super::xefg_mfg::report_line());
    (proxy, desc.BufferCount)
}

pub(crate) fn a_chain_of_the_engine(device: &ID3D12Device, queue: &ID3D12CommandQueue) -> (IDXGISwapChain3, u32) {
    let (proxy, buffers) = a_chain_for(device, queue);
    (proxy.expect("Intel's swap chain"), buffers)
}

const A_LATE_CARD: Duration = Duration::from_secs(60);

pub(crate) fn all_are_shown() {
    chain::kept().ends(0, Duration::from_secs(2), false);
    chain::kept().begins();
}

pub(crate) fn pictures(announced: usize) -> Vec<Vec<[u8; 4]>> {
    let since = Instant::now();
    while chain::kept().shown() < announced && since.elapsed() < A_LATE_CARD {
        std::thread::sleep(Duration::from_millis(5));
    }
    if since.elapsed() > Duration::from_secs(1) {
        println!("a late card: {} of {announced} pictures shown after {:.1} s", chain::kept().shown(), since.elapsed().as_secs_f64());
    }
    let seen = chain::kept().ends(announced, Duration::from_millis(400), true);
    chain::kept().begins();
    seen.into_iter().map(|seen| seen.texels).collect()
}

fn draw() {
    let began = Instant::now();
    let host = crate::host::host().expect("a Direct3D 12 device");
    let mut title = Title::new(&host.device);
    let (says, device) = (std::panic::take_hook(), host.device.clone());
    std::panic::set_hook(Box::new(move |info| {
        println!("the card: {:?}", unsafe { device.GetDeviceRemovedReason() });
        messages(&device).iter().for_each(|said| println!("the debug layer: {said}"));
        says(info);
    }));
    let (proxy, buffers) = a_chain_for(&host.device, &title.queue);
    let proxy = ManuallyDrop::new(proxy.expect("Intel's swap chain"));
    let rt = RUNTIME.get().and_then(|rt| rt.as_ref().ok()).expect("Intel's runtime");
    let most = MOST.load(Relaxed);
    let paces = std::env::var("COROQ_TEST_XESS_MS").unwrap_or_default();
    let mut paces: Vec<Pace> = paces.split_whitespace().filter_map(Pace::of).collect();
    if paces.is_empty() {
        paces.push(Pace { every: None, load_ms: 0.0 });
    }
    if paces.iter().any(|pace| pace.load_ms > 0.0) {
        println!("a copy of {} MB: {:.3} ms of the card", BLOCK >> 20, title.weighed());
    }
    let named = std::env::var("COROQ_TEST_LEGS").unwrap_or_default();
    let (seconds, laps) = (number("COROQ_TEST_XESS_S", f64::INFINITY), number("COROQ_TEST_XESS_LAPS", 1u32));
    let given = world::SCENES.each_ref().map(|scene| {
        let given: Vec<Given> = (0..FRAMES).map(|n| title.given(scene.drawn(n as f32))).collect();
        title.landed();
        given
    });
    println!("{} images drawn after {:.1} s", FRAMES as usize * given.len(), began.elapsed().as_secs_f64());
    let (mut last, mut a_picture) = (1 << 30, 0.0f64);
    let (mut verdicts, mut done) = (Vec::new(), Vec::new());
    let middle = Number::asked();
    for (which, count) in LEGS {
        let scene = &world::SCENES[which];
        let name = Leg { scene, count, pace: paces[0], middle: None }.name();
        if count > most || !(named.is_empty() || named.split_whitespace().any(|leg| leg == name)) {
            continue;
        }
        let pictures = f64::from(count * FRAMES * laps) * paces.len() as f64;
        if began.elapsed().as_secs_f64() + a_picture * pictures * 1.3 > seconds {
            println!("== {name}: left out, no time for it ({a_picture:.2} s a picture)");
            continue;
        }
        let started = Instant::now();
        let mut generated = Vec::new();
        for &pace in &paces {
            let leg = Leg { scene, count, pace, middle };
            let (mut turns, mut gaps) = (Vec::new(), Vec::new());
            play(rt, &mut title, &proxy, &given[which], &leg, &mut last, Look::Not);
            for lap in 0..laps {
                let played = play(rt, &mut title, &proxy, &given[which], &leg, &mut last, Look::Pictures);
                let told = told(&leg, &given[which], &played, lap == 0 && pace == paces[0]);
                generated.extend(told.generated);
                turns.extend(told.turns);
                gaps.extend(told.gaps);
            }
            let of = pace.words();
            for nth in 1..=count {
                let wanted = nth as f32 / (count + 1) as f32;
                let mut shares: Vec<f32> = turns.iter().filter(|t| t[0] == nth as f32).map(|t| t[1]).collect();
                if screen_ms().is_some() {
                    shares = vec![mean(&shares)];
                }
                verdicts.push(verdict(&format!("{name}, {of}, picture {} of {} shown", nth + 1, count + 1), shares, wanted));
            }
            let wanted = pace.every.map(|every| every.as_secs_f32() * 1e3 / (count + 1) as f32);
            verdicts.push(match screen_ms() {
                Some(refresh_ms) => on_screens(&format!("{name}, {of}"), &gaps, refresh_ms as f32),
                None => steady(&format!("{name}, {of}"), gaps, wanted),
            });
        }
        a_picture = a_picture.max(started.elapsed().as_secs_f64() / pictures);
        for nth in 1..=count {
            let of: Vec<f32> = generated.iter().filter(|g| g[0] == nth as f32 && g[2] < 12.0).map(|g| g[1]).collect();
            verdicts.push(verdict(&format!("{name}, generated {nth} of {count}"), of, nth as f32 / (count + 1) as f32));
        }
        done.push(name);
    }
    let frames = number("COROQ_TEST_XESS_SPEED", 0usize);
    for &pace in paces.iter().filter(|pace| frames > 0 && pace.load_ms > 0.0) {
        let copies = title.copies_for(pace.load_ms);
        println!("== the speed of the card full, {copies} copies a frame");
        for count in [0, 1, 2, 3, 0, 1, 2, 3].into_iter().filter(|&count| count <= most) {
            let leg = Leg { scene: &world::SCENES[0], count, pace, middle: None };
            let alone = title.alone_ms(pace.load_ms);
            let played = play(rt, &mut title, &proxy, &given[0], &leg, &mut last, Look::Speed(frames));
            std::thread::sleep(Duration::from_millis(100));
            let mut gaps = chain::kept().gaps_ms();
            gaps.sort_by(f32::total_cmp);
            let at = |tenths: usize| gaps.get(gaps.len() * tenths / 10).copied().unwrap_or(f32::NAN);
            println!(
                "SPEED {}x: {:.2} ms a frame, {:.2} ms for its work alone: {:.2} more; the program held {:.2} ms; presents {:.2} ms apart ({:.2} to {:.2}, 8 of 10 of {})",
                count + 1,
                played.a_frame_ms,
                alone,
                played.a_frame_ms - alone,
                played.held_ms.iter().sum::<f64>() / played.held_ms.len().max(1) as f64,
                at(5),
                at(1),
                at(9),
                gaps.len()
            );
        }
    }
    let leg = Leg { scene: &world::SCENES[0], count: most.min(2), pace: Pace { every: None, load_ms: 0.0 }, middle: None };
    takes_another_size(&mut title, &proxy, buffers);
    let played = play(rt, &mut title, &proxy, &given[0], &leg, &mut last, Look::Pictures);
    let there = chain::kept().buffers();
    println!("== another size, then its own again: {buffers} buffers asked for, {there} there, {} pictures seen", played.seen.len());
    assert!(played.seen.len() as u32 > there, "every buffer is used again");
    let told = told(&leg, &given[0], &played, false);
    for nth in 1..=leg.count {
        let of: Vec<f32> = told.generated.iter().filter(|g| g[0] == nth as f32 && g[2] < 12.0).map(|g| g[1]).collect();
        let what = format!("{} after another size, generated {nth} of {}", leg.name(), leg.count);
        verdicts.push(verdict(&what, of, nth as f32 / (leg.count + 1) as f32));
    }
    println!("==");
    println!("done: {}", done.join(" "));
    verdicts.iter().for_each(|verdict| println!("{verdict}"));
    messages(&host.device).iter().for_each(|said| println!("the debug layer: {said}"));
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
    println!("over");
}

#[test]
#[ignore = "runs Intel's frame generation of the package on the card named by COROQ_PREFERRED_PCI (COROQ_D3D12_WARP=1: the software card), a minute"]
fn generated_pictures_stand_where_they_should() {
    if is_the_child() {
        let _ = tracing::subscriber::set_global_default(world::Said);
        draw();
        let _ = std::io::Write::flush(&mut std::io::stdout());
        unsafe { TerminateProcess(GetCurrentProcess(), 0) }.expect("the end");
    }
    let more = [("COROQ_FRAME_GENERATOR", "xess"), ("COROQ_XESS_SWAPCHAIN", "1")];
    let of_the_middle = Number::asked().map(|_| ["COROQ_MIDDLE_IMAGE", middle_image::GENERATED, middle::SWITCH].map(|switch| (switch, "1")));
    let unlocked = std::env::var_os("COROQ_XEFG_MFG").is_none().then_some(("COROQ_XEFG_MFG", "1"));
    let mut test = a_process_for(module_path!(), NAME, std::env::var_os("COROQ_D3D12_WARP").is_some());
    test.envs(more).envs(of_the_middle.into_iter().flatten()).envs(unlocked);
    let ended = test.status().expect("the test in a process of its own");
    assert!(ended.success(), "{ended}");
}

#[test]
fn a_step_of_two_images_is_told_in_its_parts() {
    let shown = [(None, 0.0), (Some(0), 1.0), (None, 2.0), (Some(1), 4.0), (None, 5.0), (Some(2), 9.0), (Some(3), 10.0), (Some(4), 11.0)];
    assert_eq!(of_each_step(&shown, 1), [vec![0.125, 0.25, 0.125, 0.5]], "a step with a picture missing is left out");
}

#[test]
fn a_screen_holds_a_picture_as_long_as_it_is_told() {
    let burst = [(0.0, 2), (0.1, 1), (0.2, 1), (30.0, 1), (30.1, 0), (30.2, 1)];
    assert_eq!(on_a_screen(&burst, 10.0), [Some(0.0), Some(20.0), Some(30.0), Some(40.0), None, Some(50.0)]);
    assert_eq!(on_a_screen(&[(0.0, 0), (0.0, 0), (0.0, 0)], 10.0), [None, None, Some(0.0)], "with nothing to hold them, the last alone");
}

#[test]
fn pictures_in_a_burst_are_not_taken_for_even_ones() {
    let even = steady("even", [5.4, 5.6, 5.7, 5.5].repeat(5), Some(5.556));
    let burst = steady("burst", [0.6, 0.2, 15.9].repeat(6), Some(5.556));
    let of_its_own = steady("busy", [7.0, 7.4, 6.8].repeat(6), None);
    assert!(even.starts_with("YES") && burst.starts_with("NO") && of_its_own.starts_with("YES"), "{even}\n{burst}\n{of_its_own}");
    let [every, busy] = ["16.667", "busy12"].map(|word| Pace::of(word).expect("a pace"));
    assert!(every.every == Some(Duration::from_secs_f64(0.016_667)) && every.load_ms == 0.0);
    assert!(busy.every.is_none() && busy.load_ms == 12.0 && Pace::of("fast").is_none());
}

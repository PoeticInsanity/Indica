// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::path::PathBuf;

use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::{Follow, Step};
use super::*;
use crate::overlay::bench::run::Pass;

const OUTPUT: [u32; 2] = [90, 50];
const PICTURE: [u32; 4] = [7, 5, 70, 40];

struct Screen {
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    back: ID3D12Resource,
    presents: u64,
    generated: fn(u64) -> bool,
    held: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList, ID3D12Resource)>,
    device: crate::host::SoftwareDevice,
}

fn of_buffer(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..of_one([1, 1], DXGI_FORMAT_UNKNOWN)
    }
}

fn of_one(size: [u32; 2], format: DXGI_FORMAT) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    }
}

fn made(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let mut resource: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut resource) }.expect("resource");
    resource.expect("resource")
}

fn color(present: u64, x: u32, y: u32) -> [u8; 3] {
    [present as u8 * 9 + 3, x as u8, y as u8 ^ present as u8]
}

fn texel(format: DXGI_FORMAT, [r, g, b]: [u8; 3]) -> [u8; 4] {
    match format {
        DXGI_FORMAT_B8G8R8A8_UNORM => [b, g, r, 255],
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            let ten = |v: u8| (u32::from(v) * 1023 + 127) / 255;
            (ten(r) | ten(g) << 10 | ten(b) << 20 | 3 << 30).to_le_bytes()
        }
        _ => [r, g, b, 255],
    }
}

impl Screen {
    fn new(size: [u32; 2], format: DXGI_FORMAT) -> Screen {
        unsafe {
            let device = crate::host::software_device();
            Screen {
                queue: device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue"),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence"),
                back: made(&device, D3D12_HEAP_TYPE_DEFAULT, &of_one(size, format), D3D12_RESOURCE_STATE_COMMON),
                device,
                presents: 0,
                generated: |_| false,
                held: Vec::new(),
            }
        }
    }

    fn resize(&mut self, size: [u32; 2], format: DXGI_FORMAT) {
        self.finish();
        self.back = made(&self.device, D3D12_HEAP_TYPE_DEFAULT, &of_one(size, format), D3D12_RESOURCE_STATE_COMMON);
    }

    fn present(&mut self, bursts: &Bursts, picture: [u32; 4]) -> Option<Picture> {
        self.presents += 1;
        unsafe {
            let desc = self.back.GetDesc();
            let whole = Area::of(&self.back, [0, 0, desc.Width as u32, desc.Height]).expect("a format that is read");
            let drawn = made(&self.device, D3D12_HEAP_TYPE_UPLOAD, &of_buffer(whole.bytes()), D3D12_RESOURCE_STATE_GENERIC_READ);
            let pitch = whole.footprint(0).Footprint.RowPitch;
            let mut at = std::ptr::null_mut();
            drawn.Map(0, None, Some(&mut at)).expect("mapped");
            for (x, y) in (0..whole.height).flat_map(|y| (0..whole.width).map(move |x| (x, y))) {
                let pixel = texel(desc.Format, color(self.presents, x, y));
                at.byte_add((y * pitch + 4 * x) as usize).cast::<[u8; 4]>().write_unaligned(pixel);
            }
            drawn.Unmap(0, None);
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            let list: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&self.back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&drawn),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: whole.footprint(0) },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.ResourceBarrier(&[crate::host::transition(&self.back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let copied = bursts.copy(&self.device, &list, &self.back, picture, (self.presents, (self.generated)(self.presents)));
            list.ResourceBarrier(&[crate::host::transition(&self.back, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON)]);
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(windows::core::Interface::cast(&list).expect("a list"))]);
            self.queue.Signal(&self.fence, self.presents).expect("signalled");
            self.held.push((allocator, list, drawn));
            copied
        }
    }

    fn finish(&mut self) {
        while unsafe { self.fence.GetCompletedValue() } < self.presents {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.held.clear();
    }

    fn burst(&mut self, bursts: &Bursts, picture: [u32; 4]) -> Burst {
        loop {
            let copied = self.present(bursts, picture).expect("copied");
            if let Some(burst) = bursts.sent(&copied) {
                self.finish();
                return burst;
            }
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.finish();
    }
}

fn wanted() -> Wanted {
    Wanted { zone: 2, pass: 1, mark: 3, hour: 12, position: Some([1.5, -2.25, 3.0]), event_ns: 0 }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        Folder(std::env::temp_dir().join(format!("coroq-burst-{name}-{}", std::process::id())))
    }

    fn read(&self, file: &str) -> Vec<u8> {
        std::fs::read(self.0.join("burst").join("zone2-12h-q3").join(file)).expect(file)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pixels(png: &[u8]) -> ([u32; 2], Vec<[u8; 3]>) {
    let word = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().expect("four bytes"));
    let (mut at, mut size, mut packed) = (8, [0; 2], Vec::new());
    while at < png.len() {
        let data = &png[at + 8..][..word(at) as usize];
        match &png[at + 4..at + 8] {
            b"IHDR" => size = [word(at + 8), word(at + 12)],
            b"IDAT" => packed.extend_from_slice(data),
            _ => {}
        }
        at += data.len() + 12;
    }
    let row = size[0] as usize * 3 + 1;
    let mut raw = vec![0; row * size[1] as usize];
    let (_, code) = zlib_rs::decompress_slice(&mut raw, &packed, zlib_rs::InflateConfig::default());
    assert_eq!(code, zlib_rs::ReturnCode::Ok);
    let mut out = Vec::new();
    for line in raw.chunks_exact(row) {
        assert_eq!(line[0], 1);
        let mut left = [0u8; 3];
        for p in line[1..].chunks_exact(3) {
            left = std::array::from_fn(|c| left[c].wrapping_add(p[c]));
            out.push(left);
        }
    }
    (size, out)
}

fn shown(present: u64, [left, top, width, height]: [u32; 4]) -> Vec<[u8; 3]> {
    (top..top + height).flat_map(|y| (left..left + width).map(move |x| color(present, x, y))).collect()
}

#[test]
fn a_burst_holds_the_pictures_of_the_presents_that_follow_in_their_order() {
    for format in [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM] {
        let bursts = Bursts::new();
        let mut screen = Screen::new(OUTPUT, format);
        let folder = Folder::new(&format!("order-{}", format.0));
        assert!(screen.present(&bursts, PICTURE).is_none());
        bursts.begin(&wanted(), 5);
        assert!(bursts.running());
        let burst = screen.burst(&bursts, PICTURE);
        assert!(!bursts.running());
        assert_eq!(burst.taken.iter().map(|t| t.present).collect::<Vec<_>>(), [2, 3, 4, 5, 6]);
        assert!(burst.taken.windows(2).all(|w| w[0].ns < w[1].ns));
        assert!(screen.present(&bursts, PICTURE).is_none());
        bursts.write(burst, &folder.0);
        for (i, present) in (2..=6).enumerate() {
            let (size, seen) = pixels(&folder.read(&file(i)));
            assert_eq!(size, [PICTURE[2], PICTURE[3]]);
            assert!(seen == shown(present, PICTURE), "format {}: picture {i} is not present {present}", format.0);
        }
        let listing = String::from_utf8(folder.read("burst.json")).expect("text");
        assert!(listing.starts_with(
            "{\"format\":\"coroq-bench-burst\",\"version\":1,\"zone\":2,\"pass\":1,\"checkpoint\":\"three_quarters\",\"hour\":12,\
             \"position\":[1.50,-2.25,3.00],\"width\":70,\"height\":40,\"again\":0,\"pictures\":[{\"file\":\"00.png\",\"ns\":"
        ));
        assert!(listing.contains("\"present\":6}]}"));
        assert_eq!(held(&bursts.reels).len(), 1);
    }
}

#[test]
fn the_generated_pictures_of_a_burst_are_told_from_the_rendered_ones() {
    let bursts = Bursts::new();
    let mut screen = Screen::new(OUTPUT, DXGI_FORMAT_R8G8B8A8_UNORM);
    screen.generated = |present| present % 2 == 0;
    let folder = Folder::new("generated");
    bursts.begin(&wanted(), 4);
    let burst = screen.burst(&bursts, PICTURE);
    assert_eq!(burst.taken.iter().map(|t| (t.present, t.generated)).collect::<Vec<_>>(), [(1, false), (2, true), (3, false), (4, true)]);
    bursts.write(burst, &folder.0);
    let listing = String::from_utf8(folder.read("burst.json")).expect("text");
    for (told, times) in [("\"generated\":true}", 2), ("\"present\":1},", 1), ("\"present\":2,\"generated\":true},", 1)] {
        assert_eq!(listing.matches(told).count(), times, "{told}");
    }
    let (_, seen) = pixels(&folder.read(&file(1)));
    assert!(seen == shown(2, PICTURE), "the generated picture itself");
}

#[test]
fn a_picture_that_was_not_sent_begins_the_burst_again() {
    let bursts = Bursts::new();
    let mut screen = Screen::new(OUTPUT, DXGI_FORMAT_R8G8B8A8_UNORM);
    let folder = Folder::new("again");
    bursts.begin(&wanted(), 3);
    for _ in 0..3 {
        screen.present(&bursts, PICTURE).expect("copied");
    }
    assert!(!bursts.running());
    bursts.not_sent();
    assert!(bursts.running());
    let burst = screen.burst(&bursts, PICTURE);
    assert_eq!((burst.again, burst.taken.iter().map(|t| t.present).collect::<Vec<_>>()), (1, vec![4, 5, 6]));
    bursts.write(burst, &folder.0);
    assert!(pixels(&folder.read("00.png")).1 == shown(4, PICTURE));
}

#[test]
fn an_output_that_changes_begins_the_burst_again_at_its_new_size() {
    let bursts = Bursts::new();
    let mut screen = Screen::new(OUTPUT, DXGI_FORMAT_R8G8B8A8_UNORM);
    let folder = Folder::new("resized");
    bursts.begin(&wanted(), 3);
    screen.present(&bursts, PICTURE).expect("copied");
    screen.present(&bursts, PICTURE).expect("copied");
    screen.resize([120, 60], DXGI_FORMAT_R8G8B8A8_UNORM);
    let burst = screen.burst(&bursts, [0, 0, 120, 60]);
    assert_eq!((burst.again, burst.taken.len()), (1, 3));
    bursts.write(burst, &folder.0);
    let (size, seen) = pixels(&folder.read("02.png"));
    assert_eq!(size, [120, 60]);
    assert!(seen == shown(5, [0, 0, 120, 60]));
}

#[test]
fn a_burst_takes_a_buffer_made_ahead_and_gives_it_back() {
    let bursts = Bursts::new();
    let mut screen = Screen::new(OUTPUT, DXGI_FORMAT_R8G8B8A8_UNORM);
    let picture = Area::of(&screen.back, PICTURE).expect("read").bytes();
    bursts.prepare(&screen.device, picture, 4, 2);
    bursts.prepare(&screen.device, picture, 4, 2);
    let made: Vec<ID3D12Resource> = held(&bursts.reels).iter().map(|r| r.buffer.clone()).collect();
    assert_eq!(made.len(), 2);
    for _ in 0..3 {
        bursts.begin(&wanted(), 4);
        let burst = screen.burst(&bursts, PICTURE);
        assert!(made.contains(&burst.film.as_ref().expect("a film").reel.buffer));
        assert_eq!(held(&bursts.reels).len(), 1);
        bursts.leave(burst);
        assert_eq!(held(&bursts.reels).len(), 2);
    }
    bursts.begin(&wanted(), 4);
    screen.present(&bursts, PICTURE).expect("copied");
    bursts.begin(&wanted(), 4);
    assert_eq!(held(&bursts.reels).len(), 2);
    screen.finish();
    bursts.let_go();
    assert!(held(&bursts.reels).is_empty());
}

#[test]
fn a_format_that_is_not_read_ends_the_burst() {
    let bursts = Bursts::new();
    let mut screen = Screen::new(OUTPUT, DXGI_FORMAT_R8G8B8A8_UNORM);
    bursts.begin(&wanted(), 3);
    screen.present(&bursts, PICTURE).expect("copied");
    let other = made(&screen.device, D3D12_HEAP_TYPE_DEFAULT, &of_one(OUTPUT, DXGI_FORMAT_R32_FLOAT), D3D12_RESOURCE_STATE_COMMON);
    let back = std::mem::replace(&mut screen.back, other);
    unsafe {
        let allocator: ID3D12CommandAllocator = screen.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
        let list: ID3D12GraphicsCommandList =
            screen.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
        assert!(bursts.copy(&screen.device, &list, &screen.back, PICTURE, (9, false)).is_none());
        list.Close().expect("closed");
    }
    screen.back = back;
    assert!(!bursts.running());
    assert!(held(&bursts.now).is_none());
    assert_eq!(held(&bursts.reels).len(), 1);
}

#[test]
fn no_burst_runs_unless_one_is_asked_for() {
    let bursts = Bursts::new();
    bursts.begin(&wanted(), asked_of(None));
    assert!(!bursts.running());
    assert!(held(&bursts.now).is_none());
    let counts = [None, Some(""), Some("0"), Some(" 16 "), Some("3"), Some("32"), Some("2"), Some("33"), Some("-1"), Some("yes")];
    assert_eq!(counts.map(asked_of), [0, 0, 0, 16, 3, 32, 0, 0, 0, 0]);
}

#[test]
fn a_burst_stays_within_its_memory() {
    let stride = |width: u32, height: u32| stride_of(super::super::bytes_for(width, height, jpeg::Layout::Rgba8));
    assert_eq!(that_fit(16, stride(1920, 1080)), 16);
    assert_eq!(that_fit(32, stride(1920, 1080)), 32);
    assert_eq!(that_fit(32, stride(2560, 1440)), 32);
    assert_eq!(that_fit(16, stride(3840, 2160)), 16);
    assert_eq!(that_fit(32, stride(3840, 2160)), 16);
    assert!(that_fit(32, stride(1_000_000, 2160)) < FEWEST);
    assert!(stride(1918, 1079).is_multiple_of(u64::from(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT)));
}

#[test]
fn the_flight_says_how_many_buffers_to_make_and_when_to_write() {
    let pass = |zone, warmup| Pass { zone, warmup, round: 1, seconds: 60.0 };
    let mut follow = Follow::new(vec![pass(2, true), pass(2, false), pass(3, false)], [true, false, true]);
    let line = |event: &str, name: &str| format!("{{\"event\":\"{event}\",\"name\":\"{name}\",\"qpc_ticks\":10,\"qpc_hz\":10000000,\"hour\":12}}");
    let mut step = |event: &str, name: &str| {
        let step = follow.step(&line(event, name));
        (step, follow.to_take())
    };
    assert_eq!(step("pass", "1").0, Step::Nothing);
    assert_eq!(step("phase", "warmup").0, Step::Nothing);
    assert_eq!(step("checkpoint", "quarter").0, Step::Nothing);
    assert_eq!(step("finish", "flyover").0, Step::Landed);
    assert_eq!(step("pass", "2").0, Step::Nothing);
    assert_eq!(step("phase", "warmup"), (Step::Warmup, 2));
    assert_eq!(step("phase", "flight").0, Step::Flight);
    let (taken, left) = step("checkpoint", "quarter");
    assert!(matches!(taken, Step::Take(w) if (w.zone, w.pass, w.mark, w.hour) == (2, 2, 1, 12)));
    assert_eq!(left, 1);
    assert_eq!(step("checkpoint", "half"), (Step::Nothing, 1));
    assert_eq!(step("checkpoint", "three_quarters").1, 0);
    assert_eq!(step("finish", "flyover").0, Step::Landed);
    assert_eq!(step("pass", "3"), (Step::Nothing, 2));
    assert_eq!(step("phase", "warmup"), (Step::Warmup, 2));
    assert_eq!(step("finish", "session").0, Step::End);
    let names: HashSet<String> = [1, 3].map(|mark| Wanted { mark, ..wanted() }.name()).into();
    assert_eq!(names, ["zone2-12h-q1".to_owned(), "zone2-12h-q3".to_owned()].into());
}

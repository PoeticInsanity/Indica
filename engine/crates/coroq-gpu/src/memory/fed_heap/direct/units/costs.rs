// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::*;

use super::super::{Clock, Keeps, Lane, Marks};
use crate::diag::lock_waits::{Lock, waited_ns};

const THREADS: usize = 13;
const RECORDS: usize = 8_192;
const APART: usize = 768;
const RECORD: usize = 92;
const AT_ONCE: usize = 16;
const IMAGES: usize = 60;

struct Mapped {
    at: usize,
    _of: Option<(ID3D12Device, ID3D12Resource)>,
    _here: Vec<u8>,
}

fn mapped(card: bool, len: usize) -> Mapped {
    if !card {
        let here = vec![0u8; len + 4096];
        return Mapped { at: (here.as_ptr() as usize).next_multiple_of(4096), _of: None, _here: here };
    }
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 =
            factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).expect("a card");
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
        let device = device.expect("a device");
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: len as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let kind = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_GPU_UPLOAD, ..Default::default() };
        let mut buffer: Option<ID3D12Resource> = None;
        device
            .CreateCommittedResource(&kind, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer)
            .expect("card memory the CPU maps");
        let buffer = buffer.expect("card memory the CPU maps");
        let (unread, mut at) = (D3D12_RANGE::default(), std::ptr::null_mut());
        buffer.Map(0, Some(&raw const unread), Some(&mut at)).expect("mapped");
        Mapped { at: at as usize, _of: Some((device, buffer)), _here: Vec::new() }
    }
}

fn busy(work: Duration) {
    let since = Instant::now();
    while since.elapsed() < work {
        std::hint::spin_loop();
    }
}

struct Seen {
    image_ms: f64,
    waited_ms: f64,
    each_ns: [u64; 4],
}

fn images(marks: &Marks, title: &[u8], work: Duration) -> Seen {
    let (cut, executed, epoch) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let clock = Clock { cut: &cut, executed: &executed, epoch: &epoch, before: None };
    let lanes: Vec<Lane> = (0..THREADS).map(|_| Lane::new()).collect();
    let (next, open) = (AtomicUsize::new(0), std::sync::Barrier::new(THREADS));
    let before = waited_ns(Lock::FeedAnnounce);
    let mut all: Vec<u64> = Vec::new();
    let mut took = Duration::ZERO;
    std::thread::scope(|s| {
        let hands: Vec<_> = lanes
            .iter()
            .enumerate()
            .map(|(t, lane)| {
                let (clock, next, open) = (&clock, &next, &open);
                s.spawn(move || {
                    let mut each = Vec::with_capacity(IMAGES * RECORDS / THREADS * 2);
                    let mut took = Duration::ZERO;
                    for image in 0..IMAGES {
                        open.wait();
                        let started = Instant::now();
                        loop {
                            let first = next.fetch_add(AT_ONCE, SeqCst) - image * RECORDS;
                            if first >= RECORDS {
                                break;
                            }
                            for record in first..first + AT_ONCE {
                                busy(work);
                                let from = record * APART;
                                let called = Instant::now();
                                let placed = marks.place(lane, clock, || 0, (from, from + RECORD), || true, |to| {
                                    assert!(crate::memory::safe_copy::copy_known(title[from..].as_ptr(), to, RECORD));
                                });
                                each.push(called.elapsed().as_nanos() as u64);
                                assert!(placed);
                            }
                        }
                        open.wait();
                        took += started.elapsed();
                        if t == 0 {
                            next.store((image + 1) * RECORDS, SeqCst);
                        }
                    }
                    (took, each)
                })
            })
            .collect();
        for hand in hands {
            let (one, each) = hand.join().unwrap();
            took = took.max(one);
            all.extend(each);
        }
    });
    all.sort_unstable();
    let at = |share: f64| all[((all.len() - 1) as f64 * share) as usize];
    Seen {
        image_ms: took.as_secs_f64() * 1e3 / IMAGES as f64,
        waited_ms: (waited_ns(Lock::FeedAnnounce) - before) as f64 / 1e6 / IMAGES as f64,
        each_ns: [all.iter().sum::<u64>() / all.len() as u64, at(0.5), at(0.99), at(1.0)],
    }
}

#[test]
#[ignore = "a measure: thirteen threads, and the graphics card's own memory with COROQ_TEST_CARD=1"]
fn what_an_announcement_costs_beside_the_others() {
    let card = std::env::var("COROQ_TEST_CARD").as_deref() == Ok("1");
    let len = RECORDS * APART;
    let (title, mapped) = (vec![7u8; len], mapped(card, len));
    let ways: [(&str, fn() -> Keeps); 3] =
        [("64 KB", || Keeps::Stripes), ("own bytes", || Keeps::Units), ("both", || Keeps::Both)];
    println!("{THREADS} threads, {RECORDS} records of {RECORD} bytes {APART} apart an image, in {} memory", if card { "card" } else { "PC" });
    for work in [0, 500, 2_000, 5_000] {
        for round in 0..2 {
            for (name, keeps) in ways {
                let marks = Marks { keeps, ..Marks::new(len, mapped.at) };
                marks.sent([(0, len as u64)].into_iter(), 0);
                let seen = images(&marks, &title, Duration::from_nanos(work));
                let [mean, half, most, longest] = seen.each_ns;
                println!(
                    "work {work:>5} ns, round {round}, {name:>9}: image {:>7.3} ms, waited {:>7.3} ms; one announcement {mean:>5} ns, half under {half:>5}, 99 % under {most:>6}, the longest {longest:>8}",
                    seen.image_ms, seen.waited_ms
                );
            }
        }
    }
}

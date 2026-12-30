// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::{_mm_mfence, _mm_sfence, _rdtsc};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed, Ordering::SeqCst};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::*;

use super::super::{LINE, Tally, read_asked, read_card, read_lines};

const BYTES: usize = 32 << 20;
const APART: usize = 48 << 10;
const CLOSES: usize = 1500;

struct Card {
    at: usize,
    _of: (ID3D12Device, ID3D12Resource),
}

fn card() -> Card {
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 = if std::env::var("COROQ_TEST_CARD").as_deref() == Ok("1") {
            factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).expect("a card")
        } else {
            factory.EnumWarpAdapter().expect("the software card")
        };
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
        let device = device.expect("a device");
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: BYTES as u64,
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
        Card { at: at as usize, _of: (device, buffer) }
    }
}

fn ticks_a_us() -> f64 {
    let (from, began) = (unsafe { _rdtsc() }, Instant::now());
    std::thread::sleep(Duration::from_millis(50));
    (unsafe { _rdtsc() } - from) as f64 / (began.elapsed().as_secs_f64() * 1e6)
}

#[test]
#[ignore = "a measure: reads a graphics card's own memory, the first card's with COROQ_TEST_CARD=1, else the software card's"]
fn what_small_pieces_read_back_from_the_card_cost() {
    crate::platform::processors::cpu_as::pose().expect("COROQ_CPU_AS");
    let (card, a_us) = (card(), ticks_a_us());
    let half = BYTES / 2;
    for word in (0..half).step_by(8) {
        unsafe { ((card.at + word) as *mut u64).write((word as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)) };
    }
    unsafe { _mm_mfence() };
    let here: Vec<u8> = (0..half / 8).flat_map(|word| (8 * word as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).to_le_bytes()).collect();
    let ways = ["one by one, fenced", "together, now", "all asked first", "from ordinary memory"];
    println!("pieces bytes {}", ways.map(|way| format!("{way:>30}")).join(" "));
    let mut place = 1usize;
    for (pieces, len) in [(1, 84), (4, 84), (8, 84), (16, 84), (32, 84), (64, 84), (16, 32), (16, 256), (8, 1024)] {
        let mut took = ways.map(|_| Vec::with_capacity(CLOSES));
        for close in 0..CLOSES * ways.len() {
            let way = close % ways.len();
            let fills: Vec<(usize, usize, usize)> = (0..pieces)
                .map(|k| {
                    place = place.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    let src = (((place >> 33) % (half / APART)) * APART + ((place >> 20) & 0x7FF0)).min(half - len - LINE) & !15;
                    (card.at + half + (k * 1280 + close * 256) % (half - 65536) & !255, src, len)
                })
                .collect();
            let on_card: Vec<_> = fills.iter().map(|&(dst, src, len)| (dst, card.at + src, len)).collect();
            let began = unsafe {
                _mm_mfence();
                _rdtsc()
            };
            match way {
                0 => on_card.iter().for_each(|&(dst, src, len)| unsafe { read_card(src, dst as *mut u8, len) }),
                1 => on_card.iter().for_each(|&(dst, src, len)| unsafe { read_lines(src, dst as *mut u8, len) }),
                2 => unsafe { read_asked(&on_card, |at, _| Some(at)) },
                _ => fills.iter().for_each(|&(dst, src, len)| {
                    assert!(crate::memory::safe_copy::copy_known(here[src..].as_ptr(), dst as *mut u8, len));
                }),
            }
            let ended = unsafe {
                _mm_sfence();
                _mm_mfence();
                _rdtsc()
            };
            took[way].push((ended - began) as f64 / a_us);
            if close % 97 == way {
                for &(dst, src, len) in &fills {
                    let mut read = vec![0u8; len];
                    unsafe { read_card(dst, read.as_mut_ptr(), len) };
                    assert!(read == here[src..src + len], "way {way}, {len} bytes from {src:#x}");
                }
            }
        }
        let said = took.map(|mut took| {
            took.sort_by(f64::total_cmp);
            let of = |share: usize| took[(took.len() - 1) * share / 100];
            format!("{:.2} us ({:.2} to {:.2})", of(50), of(10), of(90))
        });
        println!("{pieces:>6} {len:>5} {}", said.map(|said| format!("{said:>30}")).join(" "));
    }
}

#[test]
#[ignore = "a measure: writes a graphics card's own memory, the first card's with COROQ_TEST_CARD=1, else the software card's"]
fn what_counts_cost_beside_what_the_title_writes_in_the_card() {
    crate::platform::processors::cpu_as::pose().expect("COROQ_CPU_AS");
    const THREADS: usize = 8;
    const TIMES: usize = 60;
    const DRAWS: usize = 1000;
    const WAYS: [&str; 5] = ["none", "shared by all", "its own, locked", "its own", "none, fenced"];
    #[repr(align(128))]
    struct Own([AtomicU64; 3]);
    static SHARED: Own = Own([const { AtomicU64::new(0) }; 3]);
    static LOCKED: [Own; THREADS] = [const { Own([const { AtomicU64::new(0) }; 3]) }; THREADS];
    static OWN: Tally<3> = Tally::new();
    let (card, a_us) = (card(), ticks_a_us());
    println!("work between two draws, ns a draw: {}", WAYS.map(|way| format!("{way:>18}")).join(" "));
    for work in [100u64, 400, 1600, 6400] {
        let (step, there) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let took: Vec<[Vec<f64>; WAYS.len()]> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..THREADS)
                .map(|thread| {
                    let (step, there, base) = (&step, &there, card.at + thread * (BYTES / THREADS));
                    scope.spawn(move || {
                        let mut took = WAYS.map(|_| Vec::with_capacity(TIMES));
                        let (mut at, mut word) = (0, thread as u64 | 1);
                        for time in 0..TIMES * WAYS.len() {
                            let way = time % WAYS.len();
                            if there.fetch_add(1, SeqCst) + 1 == THREADS {
                                there.store(0, SeqCst);
                                step.store(time + 1, SeqCst);
                            }
                            while step.load(SeqCst) <= time {
                                std::hint::spin_loop();
                            }
                            let began = unsafe { _rdtsc() };
                            for _ in 0..DRAWS {
                                for _ in 0..work {
                                    word = word.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                                }
                                for n in 0..32 {
                                    unsafe { ((base + at + 8 * n) as *mut u64).write_volatile(word) };
                                }
                                at = (at + 256) % (BYTES / THREADS);
                                for what in 0..3 {
                                    match way {
                                        1 => _ = SHARED.0[what].fetch_add(1, Relaxed),
                                        2 => _ = LOCKED[thread].0[what].fetch_add(1, Relaxed),
                                        3 => OWN.add(what, 1),
                                        _ => {}
                                    }
                                }
                                if way == 4 {
                                    unsafe { _mm_sfence() };
                                }
                            }
                            unsafe { _mm_sfence() };
                            took[way].push((unsafe { _rdtsc() } - began) as f64 / a_us * 1e3 / DRAWS as f64);
                        }
                        assert_ne!(word, 0);
                        took
                    })
                })
                .collect();
            threads.into_iter().map(|thread| thread.join().expect("a thread")).collect()
        });
        let said: [String; WAYS.len()] = std::array::from_fn(|way| {
            let mut all: Vec<f64> = took.iter().flat_map(|took| took[way].iter().copied()).collect();
            all.sort_by(f64::total_cmp);
            format!("{:>18}", format!("{:.0} ({:.0} to {:.0})", all[all.len() / 2], all[all.len() / 10], all[all.len() * 9 / 10]))
        });
        println!("{work:>32}: {}", said.join(" "));
    }
}

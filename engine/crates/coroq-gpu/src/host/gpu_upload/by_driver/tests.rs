// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::*;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::super::{Setting, UPLOAD_SWITCH, card_of, fed_heap_direct, heap_way, written_by_the_cpu};
use super::*;
use crate::diag::card_time::costs::last_words;
use crate::host::Host;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::heaps::costs;
use crate::memory::host_pools::Pool;
use crate::memory::shadow::{self, Shadow};
use crate::memory::{fed_heap, regions};
use crate::textures::views::title_pages;

pub(super) const MB: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Puts {
    OnTheCard,
    InThePc,
    WhileOthersMakeAsMuchInThePc(usize),
    OnTheCardOnce,
    Nowhere,
}

pub(super) struct Stand {
    puts: [Puts; 2],
    room: [AtomicU64; 2],
    counted: [AtomicU64; 2],
    made: AtomicUsize,
}

impl Stand {
    fn new(puts: [Puts; 2], room: [u64; 2]) -> Self {
        Self {
            puts,
            room: room.map(AtomicU64::new),
            counted: [3_000 * MB, 900 * MB].map(AtomicU64::new),
            made: AtomicUsize::new(0),
        }
    }
}

struct Of<'a> {
    device: &'a ID3D12Device,
    stand: &'a Stand,
}

impl Driver for Of<'_> {
    fn counted(&self) -> Option<[u64; 2]> {
        Some(self.stand.counted.each_ref().map(|bytes| bytes.load(Relaxed)))
    }

    fn window(&self) -> Result<[u64; 2], String> {
        match self.stand.room.each_ref().map(|bytes| bytes.load(Relaxed)) {
            [0, _] => Err("no call for it".to_owned()),
            room => Ok(room),
        }
    }

    fn make(&self, way: Way, desc: &D3D12_HEAP_DESC) -> Result<ID3D12Heap, String> {
        let nth = self.stand.made.fetch_add(1, Relaxed);
        let [card, pc] = match self.stand.puts[way as usize] {
            Puts::OnTheCard => [1, 0],
            Puts::InThePc => [0, 1],
            Puts::WhileOthersMakeAsMuchInThePc(times) => [1, u64::from(nth < times)],
            Puts::OnTheCardOnce => [u64::from(nth == 0), u64::from(nth > 0)],
            Puts::Nowhere => return Err("no heap".to_owned()),
        };
        self.stand.counted[0].fetch_add(card * desc.SizeInBytes, Relaxed);
        self.stand.counted[1].fetch_add(pc * desc.SizeInBytes, Relaxed);
        if way == Way::Window {
            self.stand.room[1].fetch_sub(card * desc.SizeInBytes, Relaxed);
        }
        let mut heap: Option<ID3D12Heap> = None;
        unsafe { self.device.CreateHeap(desc, &mut heap) }.expect("a heap");
        Ok(heap.expect("a heap"))
    }
}

static STAND: OnceLock<Stand> = OnceLock::new();

pub(super) fn stand_in(device: &ID3D12Device) -> Option<Box<dyn Driver + '_>> {
    if STAND.get().is_none() && std::env::var_os(TOLD).is_some() {
        stand_told_to_the_child();
    }
    Some(Box::new(Of { device, stand: STAND.get()? }))
}

#[test]
fn the_switch_says_which_ways_are_tried() {
    for no_large_bar in [false, true] {
        for off in [None, Some(""), Some("0"), Some("yes")] {
            assert!(ways(off, no_large_bar).is_empty(), "{off:?}");
        }
        assert_eq!(ways(Some(" ordinary "), no_large_bar), [Way::Ordinary]);
        assert_eq!(ways(Some("window"), no_large_bar), [Way::Window]);
    }
    assert_eq!(ways(Some("1"), false), [Way::Ordinary, Way::Window]);
    assert_eq!(ways(Some("1"), true), [Way::Window], "a simulated card whose own driver would keep it in the PC");
}

#[test]
fn a_heap_is_on_the_card_only_where_windows_counts_it_there() {
    let after = |card: u64, pc: u64| went(100, [1_000, 500], [card, pc]);
    assert_eq!([after(1_100, 500), after(1_075, 500), after(1_100, 524), after(1_300, 400)], [Went::OnTheCard; 4]);
    assert_eq!([after(1_000, 600), after(1_074, 600), after(900, 525)], [Went::InThePc; 3]);
    assert_eq!([after(1_000, 500), after(1_074, 500), after(1_100, 525), after(900, 400)], [Went::Unclear; 4]);
}

#[test]
fn a_heap_is_kept_only_where_it_went_on_the_card() {
    use Puts::*;
    let _one = crate::host::software_device_alone();
    let device: ID3D12Device = costs::device(false).into();
    let roomy = [214 * MB, 20 * MB];
    for (way, puts, room, kept, made) in [
        (Way::Ordinary, OnTheCard, [0; 2], true, 1),
        (Way::Ordinary, InThePc, [0; 2], false, 1),
        (Way::Ordinary, Nowhere, [0; 2], false, 1),
        (Way::Ordinary, WhileOthersMakeAsMuchInThePc(2), [0; 2], true, 3),
        (Way::Ordinary, WhileOthersMakeAsMuchInThePc(3), [0; 2], false, 3),
        (Way::Window, OnTheCard, roomy, true, 1),
        (Way::Window, InThePc, roomy, false, 1),
        (Way::Window, OnTheCard, [214 * MB, SPARED + MB], true, 1),
        (Way::Window, OnTheCard, [214 * MB, SPARED + MB - 1], false, 0),
        (Way::Window, OnTheCard, [0; 2], false, 0),
    ] {
        let stand = Stand::new([puts; 2], room);
        let told = on_the_card(&Of { device: &device, stand: &stand }, way, MB).map(|heap| unsafe { heap.GetDesc() });
        println!("{way:?}, {puts:?}, {room:?}: {:?}", told.as_ref().err());
        assert_eq!((told.is_ok(), stand.made.load(Relaxed)), (kept, made), "{way:?}, {puts:?}, {room:?}");
        if let Ok(desc) = told {
            let asked = written_by_the_cpu();
            assert_eq!((desc.SizeInBytes, desc.Properties.Type), (MB, asked.Type));
            assert_eq!(desc.Properties.CPUPageProperty, asked.CPUPageProperty);
        }
    }
}

pub(super) const TOLD: &str = "COROQ_TEST_HEAP_BY_DRIVER";
const ALONE: (&str, &str) = (tables::SWITCH, "0");
const START: usize = 0x31_0000_0000;
const LEN: usize = 10 << 20;

pub(super) fn stand_told_to_the_child() -> (Option<&'static Stand>, String) {
    let told = std::env::var(TOLD).expect("what the driver does");
    let told: Vec<&str> = told.split(' ').collect();
    let puts = |word: &str| match word {
        "card" => Puts::OnTheCard,
        "pc" => Puts::InThePc,
        "once" => Puts::OnTheCardOnce,
        _ => Puts::Nowhere,
    };
    let mb = |word: &str| word.parse::<u64>().expect("megabytes") * MB;
    let posed = told[0] != "itself";
    let stand = posed.then(|| Stand::new([puts(told[0]), puts(told[1])], [mb(told[2]), mb(told[3])]));
    (stand.map(|stand| STAND.get_or_init(|| stand)), told[4].to_owned())
}

fn the_titles_heap() -> Arc<Shadow> {
    let at = unsafe { VirtualAlloc(START as *const c_void, LEN, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
    assert_eq!(at as usize, START);
    title_pages::title_memory_view(START, LEN, 1, 0);
    regions::reserved(START, LEN, MEM_RESERVE, regions::GRAPHICS_HEAP, PAGE_READWRITE, false);
    fed_heap::hooked();
    shadow::register(1, START as u64, LEN as u64);
    shadow::find(START as u64, 256).expect("the heap's copy")
}

fn read_back(host: &Host, buffer: &ID3D12Resource, places: &[usize]) -> Vec<u32> {
    let there = host.read_back_buffer(Pool::ReadBack, 4 * places.len() as u64).expect("a buffer to read in");
    Card::new(host).run(host, |list| {
        for (&at, n) in places.iter().zip(0..) {
            unsafe { list.CopyBufferRegion(&there, 4 * n, buffer, at as u64, 4) };
        }
    });
    let mut seen = std::ptr::null_mut();
    unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
    unsafe { std::slice::from_raw_parts(seen.cast::<u32>(), places.len()) }.to_vec()
}

#[test]
fn the_graphics_heap_is_written_where_the_driver_put_it_on_the_card() {
    const NAME: &str = "the_graphics_heap_is_written_where_the_driver_put_it_on_the_card";
    if !is_the_child() {
        let (on, none) = ((SWITCH, "1"), (UPLOAD_SWITCH, "none"));
        let cases: [(&[&str], &str, &[(&str, &str)]); 10] = [
            (&["gtx1060", "gtx1660", "rtx2060"], "none card 214 210 window", &[on]),
            (&["rtx2060"], "none card 214 190 copies", &[on]),
            (&["rtx2060"], "none pc 214 210 copies", &[on]),
            (&["rtx4060", "rx6600", "a750"], "card none 0 0 ordinary", &[on, none]),
            (&["rtx4060", "rx6600", "a750"], "itself itself 0 0 ordinary", &[on, none]),
            (&["rtx4060"], "pc card 8188 7000 window", &[on, none]),
            (&["rx5700xt", "a380", "b580"], "pc none 0 0 copies", &[on, none]),
            (&["rtx2060", "rx6600"], "card card 214 210 copies", &[none]),
            (&["rtx4060", "rx6600", "b580"], "card card 214 210 offered", &[on]),
            (&["780m", "140v"], "card card 214 210 shared", &[on, none]),
        ];
        for (words, told, set) in cases {
            let cards = that_are(|card| words.contains(&card.word));
            assert_eq!(cards.len(), words.len());
            for (card, said) in of_cards(&cards, module_path!(), NAME, &[set, &[(TOLD, told), ALONE]].concat()) {
                let after = |word: &str| said.lines().find_map(|line| line.split_once(word)).expect("told").1;
                println!("{:<8} {told:<28} {}; {}", card.word, after("way taken: "), after("pages of constants: "));
            }
        }
        return;
    }
    let (stand, expected) = stand_told_to_the_child();
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let (way, why) = heap_way(card_of(&host.device), Setting::Auto);
    println!("way taken: {way}: {why}");
    assert_eq!(way, expected);
    let in_place = way != "copies";
    assert_eq!(
        [fed_heap_direct(), chosen(), kept().is_some()],
        [in_place, way == "ordinary" || way == "window", chosen()]
    );
    assert!(crate::platform::checks().contains(&("graphics_heap_in_place", in_place)), "what the launcher is told");
    let heap = the_titles_heap();
    assert_eq!([heap.fed(), heap.fed_mapping().is_some(), kept().is_some()], [true, in_place, false]);
    let places = [0, 4096 + 16, (4 << 20) - 8, (8 << 20) - 4, LEN - 64];
    for round in 1..=4u32 {
        if let Some(stand) = stand {
            stand.room[1].store(u64::from(4 - round) * 9 * MB, Relaxed);
        }
        REPORTS.store(0, Relaxed);
        line();
        for (at, n) in places.iter().zip(1..) {
            unsafe { ((START + at) as *mut u32).write_volatile(round << 8 | n) };
            fed_heap::written(START + at, 4, fed_heap::Event::WriteBack);
        }
        assert_eq!(fed_heap::queued(), !in_place);
        if in_place {
            assert_eq!(
                read_back(host, &heap.buffer, &places),
                [1, 2, 3, 4, 5].map(|n| round << 8 | n),
                "round {round}"
            );
        }
    }
    let another = super::heap(&host.device, MB);
    assert_eq!(another.is_some(), way == "ordinary", "the window is full by now");
    the_title_writes_its_constants_there(host, &heap, in_place && way != "shared");
}

fn the_title_writes_its_constants_there(host: &Host, heap: &Shadow, on_the_card: bool) {
    const PAGES: usize = 1 << 20;
    let sheet = crate::host::card_as::sheet().expect("a card");
    let handed = fed_heap::frame_pages::hand_over(START, PAGES);
    let by_default = on_the_card && sheet.own_mb >= 7 << 10;
    assert_eq!(handed.is_some(), by_default, "the pages of constants on {}", sheet.word);
    println!("pages of constants: {}", if by_default { "written by the title itself" } else { "copied" });
    let Some(card) = handed else { return };
    let places = [0, 4096 + 16, PAGES - 4];
    for round in 5..=6u32 {
        for (at, n) in places.iter().zip(1..) {
            unsafe { ((card + at) as *mut u32).write_volatile(round << 8 | n) };
        }
        assert_eq!(read_back(host, &heap.buffer, &places), [1, 2, 3].map(|n| round << 8 | n), "round {round}");
    }
    assert!(!fed_heap::queued(), "nothing goes by the copy queue");
}

#[test]
fn a_heap_the_title_does_not_need_is_given_back() {
    const NAME: &str = "a_heap_the_title_does_not_need_is_given_back";
    if !is_the_child() {
        let set = [(SWITCH, "1"), (UPLOAD_SWITCH, "none"), (TOLD, "card none 0 0 ordinary"), ALONE];
        of_cards(&that_are(|card| card.word == "rx6600"), module_path!(), NAME, &set);
        return;
    }
    stand_told_to_the_child();
    crate::host::install_warp();
    assert!(chosen() && kept().is_some());
    fed_heap::refused(START as u64, LEN as u64, "a test");
    assert!(kept().is_none());
}

#[test]
fn the_title_gets_a_heap_of_the_size_it_asks_for_or_the_first_one() {
    const NAME: &str = "the_title_gets_a_heap_of_the_size_it_asks_for_or_the_first_one";
    if !is_the_child() {
        let (on, none) = ((SWITCH, "1"), (UPLOAD_SWITCH, "none"));
        let cases: [(&str, &str, &[(&str, &str)]); 3] = [
            ("rtx4060", "card none 0 0 ordinary", &[on, none]),
            ("rtx4060", "once none 0 0 ordinary", &[on, none]),
            ("rtx2060", "none card 420 400 window", &[on]),
        ];
        for (word, told, set) in cases {
            of_cards(
                &that_are(|card| card.word == word),
                module_path!(),
                NAME,
                &[set, &[(TOLD, told), ALONE]].concat(),
            );
        }
        return;
    }
    let (stand, _) = stand_told_to_the_child();
    let stand = stand.expect("a driver");
    crate::host::install_warp();
    let device = &crate::host::host().expect("the software card").device;
    let [plain, with_more_pages] = [182 * MB, 195 * MB + MB / 2].map(|bytes| bytes + crate::memory::shadow::BELOW);
    let given = |bytes: u64| {
        let heap = super::heap(device, bytes).expect("a heap");
        assert!(kept().is_none());
        let bytes = unsafe { heap.GetDesc() }.SizeInBytes;
        *kept() = Some(Kept { heap, bytes });
        (bytes, stand.made.load(Relaxed))
    };
    assert_eq!(given(with_more_pages), (HEAP, 1), "the first one, nothing more is made");
    let (bytes, made) = match (way(), &stand.puts[0]) {
        (Some(Way::Ordinary), Puts::OnTheCard) => (plain, 2),
        (Some(Way::Ordinary), _) => (HEAP, 2),
        _ => (HEAP, 1),
    };
    assert_eq!(given(plain), (bytes, made));
}

struct Lent {
    _heap: ID3D12Heap,
    buffer: ID3D12Resource,
    at: *mut u8,
}

fn lent(device: &ID3D12Device, heap: ID3D12Heap, bytes: u64) -> Lent {
    let for_uploads = unsafe { heap.GetDesc() }.Properties.Type == D3D12_HEAP_TYPE_UPLOAD;
    let desc = D3D12_RESOURCE_DESC {
        Flags: if for_uploads { D3D12_RESOURCE_FLAG_NONE } else { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS },
        ..costs::buffer_desc(bytes)
    };
    let state = if for_uploads { D3D12_RESOURCE_STATE_GENERIC_READ } else { D3D12_RESOURCE_STATE_COMMON };
    let (mut buffer, mut at): (Option<ID3D12Resource>, _) = (None, std::ptr::null_mut());
    unsafe { device.CreatePlacedResource(&heap, 0, &desc, state, None, &mut buffer) }.expect("a buffer in it");
    let buffer = buffer.expect("a buffer in it");
    unsafe { buffer.Map(0, None, Some(&mut at)) }.expect("mapped");
    Lent { _heap: heap, buffer, at: at.cast() }
}

struct Watch<'a>(&'a ID3D12Device);

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        if let Err(why) = unsafe { self.0.GetDeviceRemovedReason() } {
            println!("the card is lost: {why}{}", last_words(self.0));
        }
    }
}

fn each_way(card: bool, bytes: u64) {
    let device = costs::device(card);
    let _watch = Watch(&device);
    let driver = driver_of(&device).expect("a driver");
    let copied = |kind, to: &ID3D12Resource, (from, at): (&ID3D12Resource, u64)| {
        let seconds = costs::uploads::copied(&device, kind, 1, &[(to, 0, from, at)], bytes - at);
        (bytes - at) as f64 / seconds / f64::from(1 << 30)
    };
    let [whole, turned] = [(); 2].map(|()| costs::card_buffer(&device, bytes));
    let source: Vec<u32> = (0..bytes as u32 / 4).map(|at| at.wrapping_mul(0x9E37_79B9) ^ at >> 7).collect();
    let read_back = |from: &ID3D12Resource, len: u64| {
        let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let (mut there, mut at): (Option<ID3D12Resource>, _) = (None, std::ptr::null_mut());
        let desc = costs::buffer_desc(len);
        let state = D3D12_RESOURCE_STATE_COPY_DEST;
        unsafe { device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut there) }
            .expect("read-back");
        let there = there.expect("read-back");
        costs::uploads::copied(&device, D3D12_COMMAND_LIST_TYPE_COPY, 1, &[(&there, 0, from, 0)], len);
        unsafe { there.Map(0, None, Some(&mut at)) }.expect("mapped");
        unsafe { std::slice::from_raw_parts(at.cast::<u32>(), len as usize / 4) }.to_vec()
    };
    let desc = |properties| D3D12_HEAP_DESC {
        SizeInBytes: bytes,
        Properties: properties,
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let of_type = |kind| D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    println!("{}", seen_by_the_processor(&*driver));
    let mut offered: Option<ID3D12Heap> = None;
    for beside in [false, true] {
        if beside {
            let small = D3D12_HEAP_DESC { SizeInBytes: 1 << 16, ..desc(of_type(D3D12_HEAP_TYPE_GPU_UPLOAD)) };
            let _ = unsafe { device.CreateHeap(&small, &mut offered) };
        }
        println!("{}", if offered.is_some() { "with a GPU upload heap made" } else { "without a GPU upload heap" });
        for (way, kind, properties) in [
            (Way::Ordinary, "written by both", written_by_the_cpu()),
            (Way::Ordinary, "for uploads", of_type(D3D12_HEAP_TYPE_UPLOAD)),
            (Way::Window, "written by both", written_by_the_cpu()),
            (Way::Window, "for uploads", of_type(D3D12_HEAP_TYPE_UPLOAD)),
        ] {
            std::thread::sleep(Duration::from_millis(50));
            let (before, started) = (driver.counted().expect("counted"), Instant::now());
            let made = driver.make(way, &desc(properties));
            let ms = started.elapsed().as_secs_f64() * 1e3;
            let after = driver.counted().expect("counted");
            let lent = match made {
                Ok(heap) => lent(&device, heap, bytes),
                Err(why) => {
                    println!("  {}, {kind}: {why}", way.name());
                    assert_eq!(way, Way::Window);
                    continue;
                }
            };
            let room = seen_by_the_processor(&*driver);
            let written = [(); 2].map(|()| {
                let started = Instant::now();
                unsafe { std::ptr::copy_nonoverlapping(source.as_ptr().cast::<u8>(), lent.at, bytes as usize) };
                bytes as f64 / started.elapsed().as_secs_f64() / f64::from(1 << 30)
            });
            let read = [D3D12_COMMAND_LIST_TYPE_COPY, D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COMPUTE]
                .map(|kind| copied(kind, &whole, (&lent.buffer, 0)));
            println!(
                "  {}, {kind}: {:?}, on the card {:+} MB, in the PC {:+} MB, made in {ms:.1} ms; {room}; the processor \
                 writes it at {:.1} then {:.1} GB/s, the copy queue reads it at {:.1}, the graphics one at {:.1}, a compute \
                 one at {:.1}",
                way.name(),
                went(bytes, before, after),
                (after[0] as i64 - before[0] as i64) >> 20,
                (after[1] as i64 - before[1] as i64) >> 20,
                written[0],
                written[1],
                read[0],
                read[1],
                read[2],
            );
            assert!(read_back(&whole, bytes) == source, "what the processor wrote is not what the card reads");
            if properties.Type == D3D12_HEAP_TYPE_CUSTOM {
                copied(D3D12_COMMAND_LIST_TYPE_COPY, &lent.buffer, (&whole, 4096));
                copied(D3D12_COMMAND_LIST_TYPE_DIRECT, &turned, (&lent.buffer, 0));
                let (seen, shifted) = (read_back(&turned, bytes - 4096), &source[1024..]);
                assert!(seen == shifted, "what the card wrote there is not what it reads");
            }
        }
        for way in [Way::Ordinary, Way::Window] {
            let kept = on_the_card(&*driver, way, bytes).map(|_| "kept");
            println!("  {}: {kept:?}", way.name());
        }
    }
    if let Ok([_, free]) = driver.window() {
        let more = on_the_card(&*driver, Way::Window, free + (1 << 30)).map(|_| "kept");
        println!("  1 GB more than the room: {more:?}");
        assert!(more.is_err());
    }
}

#[test]
fn a_heap_made_in_each_way_holds_what_the_processor_and_the_card_write() {
    let _one = crate::host::software_device_alone();
    each_way(false, 2 << 20);
}

#[test]
#[ignore = "measures the card of this PC, or the software card with COROQ_D3D12_WARP=1"]
fn where_the_driver_puts_a_heap_both_write_and_what_it_costs() {
    each_way(std::env::var("COROQ_D3D12_WARP").as_deref() != Ok("1"), HEAP);
}

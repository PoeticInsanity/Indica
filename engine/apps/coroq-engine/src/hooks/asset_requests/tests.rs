// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use super::super::title_image::{self, aims_at};
use super::full::{Keys, Refusals};
use super::*;
use coroq_game::hooks::{ObjectRecords, PatchedLoad};

const MAKES_THE_RESERVES: usize = 0x5B1_3A00;
const MAKES_A_REQUEST: usize = 0x3E4_29C0;
const FREES_ITS_NODES: usize = 0x558_F490;
const FIRST_KEY: usize = 0xF9_E200;
const NEXT_KEY: usize = 0x1_9ED0;
const ENTRY_OF_AN_ASSET: usize = 0x3E4_2300;
const SLOT_OF_AN_ENTRY: usize = 0x4DE_E900;
const TRACKER_OF_A_SLOT: usize = 0xE_9BE0;
const LOOKUP: usize = 0x50C_EF40;
const MAKES_A_HEAP: usize = 0x1D1_4170;
const TAKES_FROM_A_HEAP: usize = 0x6_9D80;
const GIVES_BACK_TO_A_HEAP: usize = 0x1_87B0;
const COUNTS_IN_A_HEAP: usize = 0x13_9780;
const READS_THE_SIZES: usize = 0x1E1_CED0;
const ASKS_FOR_A_RECORD: usize = 0x4B_DD74;
const MAKES_A_RECORD: usize = 0x515_5340;
const CODE: [(usize, usize); 44] = [
    (MAKES_THE_RESERVES, 0x204),
    (0x1D4_B840, 0x90),
    (0x5DC_1000, 0x7F),
    (0x5B5_5A90, 0x77),
    (0x554_0EF0, 0x120),
    (0x1D6_F320, 0xC3),
    (0x1D5_B6A0, 0x79),
    (0x3BD_DCA0, 0x691),
    (0x3BD_D9B0, 0x39),
    (LOOKUP, 0x32),
    (ENTRY_OF_AN_ASSET, 0xB77),
    (FREES_ITS_NODES, 0xD3),
    (0x7980, 0x1AB),
    (SLOT_OF_AN_ENTRY, 0x5C),
    (FIRST_KEY, 0xB4),
    (NEXT_KEY, 0x123),
    (0x55C_6F10, 0x11),
    (0x4E9_E0F0, 0xA),
    (0x4E3_AFD0, 0x6D),
    (0x564_7140, 0x4E),
    (0x96_3260, 0x14),
    (0x513_FE10, 0x12D),
    (TRACKER_OF_A_SLOT, 0xC5),
    (0x55C_C180, 0x9B),
    (0x5F4_3780, 0x80),
    (0x5FC_3CE0, 0x40),
    (0x615_9E28, 8),
    (0x617_7FC0, 0x20),
    (0x615_9588, 8),
    (0x655_8BC0, 0x28),
    (MAKES_A_HEAP, 0x77),
    (0x51_5970, 0x1B),
    (0x1F6_7770, 0xD3),
    (0x13_95D0, 7),
    (COUNTS_IN_A_HEAP, 7),
    (TAKES_FROM_A_HEAP, 0x33A),
    (GIVES_BACK_TO_A_HEAP, 0x1F7),
    (0x55A_A4A0, 0x14E),
    (0x4D9_F9D0, 0x20),
    (0x615_9E40, 0x20),
    (READS_THE_SIZES, 0x88),
    (ASKS_FOR_A_RECORD, 0x34),
    (MAKES_A_RECORD, 0x3DD),
    (0x618_6250, 0xA0),
];
const HEAP_OF: usize = 0x4FC_99C0;
const HEAP_GIVES: usize = 0x4FA_C3C0;
const NEW: usize = 0x4F9_7130;
const ALIGNED: usize = 0x4D9_C140;
const COPIES: [usize; 2] = [0x5F4_0560, 0x5F4_0570];
const SETS: usize = 0x5F4_0580;
const SORTS: usize = 0x1A4_2420;
const SLOT_OF_A_KEY: usize = 0x3E4_29B0;
const SAME: usize = 0x3BD_CF50;
const NOTHING: [usize; 9] =
    [0x4D9_C130, 0x4FD_9DD0, 0x4FD_9D80, 0x55D_B994, 0x4B40, 0x4D9_DAB0, 0x50E_2130, 0x501_F1A0, 0x221_03B0];
const IS_THE_SMALLER_CONSOLE: usize = 0x7_5140;

const CONFIGURATION: usize = 0xABB_EEF0;
const QUEUE_ROOM: usize = 0x98C_C268;
const LISTED: usize = 0x98C_C228;
const NEW_ENTRIES: usize = 0x98D_26A8;
const ASSET_KINDS: usize = 0x98D_4B40;
const SLOT_KINDS: usize = 0x929_CF20;
const TRACKERS: usize = 0x92A_7F4C;
const TRACKED: usize = 0x9C3_E118;
const STREAMER: usize = 0x9C3_E110;
const COUNTING_OF_HEAPS: usize = 0x618_7FF8;
const HEAP_BYTES: usize = 0x1298;
const SIZES: usize = 0x71B_F9B0;
const RECORDS: usize = 0x98F_1478;
const DATA: [usize; 12] = [
    LISTED,
    NEW_ENTRIES,
    ASSET_KINDS,
    SLOT_KINDS,
    TRACKERS,
    TRACKED,
    CONFIGURATION,
    0x6E0_8B2C,
    COUNTING_OF_HEAPS,
    SIZES,
    RECORDS,
    IS_THE_SMALLER_CONSOLE,
];

const REQUESTS: usize = 0;
const ASSETS: usize = 1;
const NODES: usize = 2;
const SLOTS: usize = 0x1_8000;
const SLOTS_OF_A_KIND: usize = 0x8000;
const TRACKERS_BESIDE: u32 = 0x1000;

thread_local! {
    static HERE: Cell<Option<&'static Placed>> = const { Cell::new(None) };
    static REFUSING: Cell<Option<&'static Refusals>> = const { Cell::new(None) };
    static FROM_THE_HEAP: Cell<usize> = const { Cell::new(0) };
    static SLOTS_HERE: Cell<usize> = const { Cell::new(0) };
    static HELD: RefCell<Vec<Box<[u128]>>> = const { RefCell::new(Vec::new()) };
}

fn room(bytes: usize) -> usize {
    let mut block = vec![0u128; bytes.div_ceil(16).max(1)].into_boxed_slice();
    let at = block.as_mut_ptr() as usize;
    HELD.with_borrow_mut(|held| held.push(block));
    at
}

extern "system" fn sized_here(table: usize, buckets: u32, hash: u32, default: u32) -> u32 {
    larger(HERE.get().expect("placed"), table, buckets, hash, default)
}

extern "system" fn request_here(keys: *const Keys, first: u32, second: u32, third: u8) -> usize {
    REFUSING.get().expect("placed").request(keys, first, second, third)
}

extern "system" fn record_here(of: usize, made: *mut u32) {
    REFUSING.get().expect("placed").record(of, made);
}

extern "system" fn heap_of(_: u32, heap: u8) -> usize {
    usize::from(heap)
}

extern "system" fn heap_gives(heap: usize, bytes: usize, _: usize) -> usize {
    assert_eq!(heap, 5);
    FROM_THE_HEAP.set(FROM_THE_HEAP.get() + bytes);
    room(bytes)
}

extern "system" fn new(bytes: usize) -> usize {
    room(bytes)
}

extern "system" fn aligned(_: usize, bytes: usize) -> usize {
    room(bytes)
}

extern "system" fn copies(to: *mut u8, from: *const u8, bytes: usize) -> *mut u8 {
    unsafe { std::ptr::copy(from, to, bytes) };
    to
}

extern "system" fn sets(to: *mut u8, value: u8, bytes: usize) -> *mut u8 {
    unsafe { std::ptr::write_bytes(to, value, bytes) };
    to
}

extern "system" fn sorts(first: *mut u64, end: *mut u64) {
    let count = (end as usize - first as usize) / 8;
    unsafe { std::slice::from_raw_parts_mut(first, count) }.sort_unstable();
}

extern "system" fn same(key: u64) -> u64 {
    key
}

extern "system" fn slot_of_a_key(key: u64) -> usize {
    let slot = key as usize - 1;
    if slot < SLOTS { SLOTS_HERE.get() + 8 * slot } else { 0 }
}

fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

fn write<T>(at: usize, value: T) {
    unsafe { (at as *mut T).write_unaligned(value) };
}

fn jump(at: usize, to: usize) {
    let mut code = [0x48, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xE0];
    code[2..10].copy_from_slice(&to.to_le_bytes());
    title_image::write(at, &code);
}

struct Title {
    base: usize,
    table: AssetRequests,
}

fn known() -> AssetRequests {
    coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.asset_requests).expect("a known build")
}

fn a_title(asked: [u32; 3], larger: bool) -> Option<Title> {
    let image = title_image::record(title_image::BUILD)?;
    let table = known();
    let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
    let code = CODE.iter().flat_map(|&(rva, len)| [page(rva), page(rva + len - 1)]);
    let stood_in = [HEAP_OF, HEAP_GIVES, NEW, ALIGNED, SETS, SORTS, SLOT_OF_A_KEY, SAME];
    let rows = table.heap.map(|(rva, _)| rva);
    let heaps = [table.heaps.main, table.heaps.pools].into_iter().flat_map(|heap| [heap, heap + HEAP_BYTES]);
    let others = stood_in.into_iter().chain(COPIES).chain(NOTHING).chain(DATA).chain(rows).chain(heaps);
    let pages: Vec<_> = code.chain(others.map(page)).collect();
    let base = title_image::with_pages(CONFIGURATION + 0x1000, &pages);
    for (rva, len) in CODE {
        title_image::write(base + rva, image.at(rva, len)?);
    }
    for (at, to) in [
        (HEAP_OF, heap_of as *const () as usize),
        (HEAP_GIVES, heap_gives as *const () as usize),
        (NEW, new as *const () as usize),
        (ALIGNED, aligned as *const () as usize),
        (COPIES[0], copies as *const () as usize),
        (COPIES[1], copies as *const () as usize),
        (SETS, sets as *const () as usize),
        (SORTS, sorts as *const () as usize),
        (SAME, same as *const () as usize),
        (SLOT_OF_A_KEY, slot_of_a_key as *const () as usize),
    ] {
        jump(base + at, to);
    }
    for nothing in NOTHING {
        title_image::write(base + nothing, &[0x31, 0xC0, 0xC3]);
    }
    let mut chain = 0usize;
    for (pool, asked) in table.pools.iter().zip(asked) {
        let sized = room(0x10);
        write(sized, pool.hash);
        write(sized + 4, asked);
        write(sized + 8, chain);
        chain = sized;
    }
    let (configuration, buckets) = (room(0x18), room(8));
    write(buckets, chain);
    write(configuration + 8, buckets);
    write(configuration + 0x10, 1u32);
    write(base + CONFIGURATION, configuration);
    write(base + STREAMER, 1usize);
    write(base + COUNTING_OF_HEAPS, base + COUNTS_IN_A_HEAP);
    let slots = room(8 * SLOTS);
    for slot in 0..SLOTS {
        write(slots + 8 * slot + 4, (slot / SLOTS_OF_A_KIND) as u8);
    }
    for kind in 0..SLOTS / SLOTS_OF_A_KIND {
        let first = slots + 8 * kind * SLOTS_OF_A_KIND;
        let of_kind = room(8);
        write(of_kind, first);
        write(base + SLOT_KINDS + 8 * kind, of_kind);
        write(base + ASSET_KINDS + 8 * (kind + 1), first);
    }
    SLOTS_HERE.set(slots);
    if larger {
        HERE.set(Some(Box::leak(Box::new(Placed { lookup: base + table.lookup, pools: table.pools }))));
        unsafe { place(base, &table, sized_here) }.expect("placed");
    }
    FROM_THE_HEAP.set(0);
    let makes: extern "system" fn() = unsafe { std::mem::transmute(base + MAKES_THE_RESERVES) };
    makes();
    Some(Title { base, table })
}

impl Title {
    fn refuses(&self) -> &'static Refusals {
        let refusals: &'static Refusals = Box::leak(Box::new(Refusals::of(self.base, &self.table)));
        REFUSING.set(Some(refusals));
        unsafe { full::place(self.base, &self.table, request_here, record_here, &refusals.original) }.expect("placed");
        refusals
    }

    fn header(&self, place: usize) -> usize {
        read(self.base + self.table.pools[place].global)
    }

    fn storage(&self, place: usize) -> usize {
        read(self.header(place))
    }

    fn fill(&self, place: usize) -> Fill {
        fill(self.base, &self.table, &self.table.pools[place]).expect("made")
    }

    fn free(&self, place: usize) -> HashSet<u32> {
        let (header, bytes) = (self.header(place), self.table.pools[place].bytes as usize);
        let link = |at: usize| if place == NODES { read::<u32>(at) } else { u32::from(read::<u16>(at)) };
        let end = if place == NODES { 0xFFFF_FFFE } else { 0xFFFE };
        let mut free = HashSet::new();
        let mut next = link(header + 0x20);
        while next != end {
            assert!(free.insert(next), "a place twice in the free list");
            next = link(self.storage(place) + bytes * next as usize);
        }
        free
    }

    fn request(&self, keys: &[u64]) -> usize {
        let make: extern "system" fn(&Keys, u32, u32, u8) -> usize =
            unsafe { std::mem::transmute(self.base + MAKES_A_REQUEST) };
        make(&Keys { first: keys.as_ptr(), count: keys.len() as u32 }, 1, 1, 0)
    }

    fn keys(&self, request: usize) -> Vec<u64> {
        let first: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(self.base + FIRST_KEY) };
        let next: extern "system" fn(usize) = unsafe { std::mem::transmute(self.base + NEXT_KEY) };
        let mut walk = [0u64; 10];
        let at = walk.as_mut_ptr() as usize;
        first(at, read::<u32>(request + 8) & 0x3_FFFF);
        let mut keys = Vec::new();
        while read::<u32>(at) != 0 || read::<u8>(at + 0x3D) != 0 {
            keys.push(read(read::<usize>(at + 0x40)));
            next(at);
        }
        keys
    }

    fn free_the_nodes(&self, request: usize) {
        let frees: extern "system" fn(usize) = unsafe { std::mem::transmute(self.base + FREES_ITS_NODES) };
        frees(request);
    }

    fn entry(&self, key: u64) -> usize {
        let entry_of: extern "system" fn(u64, u32) -> usize = unsafe { std::mem::transmute(self.base + ENTRY_OF_AN_ASSET) };
        entry_of(key, 4)
    }

    fn tracker(&self, slot: usize) -> u16 {
        let tracks: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(self.base + TRACKER_OF_A_SLOT) };
        tracks(slot, 1);
        read(slot + 6)
    }

    fn slot(&self, number: u16) -> usize {
        let slot_of: extern "system" fn(&u16) -> usize = unsafe { std::mem::transmute(self.base + SLOT_OF_AN_ENTRY) };
        slot_of(&number)
    }
}

const ASKED: [u32; 3] = [20_000, 20_000, 90_000];

#[test]
fn the_sizes_asked_for_reach_the_reserves_and_what_is_made_from_them() {
    for larger in [false, true] {
        let Some(title) = a_title(ASKED, larger) else { return };
        let room: [u32; 3] = std::array::from_fn(|place| title.fill(place).room);
        assert_eq!(room, if larger { [0xFFF0, 0xEFF0, 0x3_FFF0] } else { ASKED });
        for place in [REQUESTS, ASSETS, NODES] {
            assert_eq!(title.fill(place).used, 0);
            let free = title.free(place);
            assert_eq!(free.len(), room[place] as usize);
            assert!(free.iter().all(|&at| at < room[place]));
        }
        assert_eq!(read::<u32>(title.base + TRACKERS), TRACKERS_BESIDE + room[ASSETS]);
        assert_eq!(read::<u32>(title.base + LISTED), room[REQUESTS]);
        assert_eq!(u32::from(read::<u16>(title.base + QUEUE_ROOM + 0x18)), room[REQUESTS]);
        let bytes: usize = title.table.pools.iter().zip(room).map(|(pool, room)| pool.bytes as usize * room as usize).sum();
        let bits: usize = room.iter().map(|room| room.div_ceil(8) as usize).sum();
        assert_eq!(FROM_THE_HEAP.get(), bytes + bits);
        for (rva, size) in title.table.heap {
            assert_eq!(read::<u64>(title.base + rva), if larger { size + MORE_HEAP } else { size });
        }
    }
}

#[test]
fn the_title_takes_every_place_of_the_larger_reserve_of_requests() {
    let Some(title) = a_title(ASKED, true) else { return };
    let room = title.fill(REQUESTS).room;
    let requests: Vec<usize> = (0..u64::from(room)).map(|key| title.request(&[key + 1])).collect();
    assert_eq!(title.fill(REQUESTS), Fill { used: room, room });
    assert_eq!(requests.iter().collect::<HashSet<_>>().len(), room as usize);
    for (key, &request) in requests.iter().enumerate() {
        assert_eq!(title.keys(request), [key as u64 + 1]);
    }
}

#[test]
fn the_title_takes_every_node_reads_each_back_and_frees_them_all() {
    const KEYS: u64 = 20;
    const NODES_OF_20: u32 = 5;
    let Some(title) = a_title(ASKED, true) else { return };
    let room = title.fill(NODES).room;
    let keys_of = |request: u64| -> Vec<u64> { (0..KEYS).map(|k| 1 + (request * KEYS + (KEYS - 1 - k)) * 7).collect() };
    let mut made: Vec<(usize, Vec<u64>)> = Vec::new();
    for request in 0..u64::from(room / NODES_OF_20) {
        let keys = keys_of(request);
        made.push((title.request(&keys), keys));
    }
    for request in 0..u64::from(room % NODES_OF_20) {
        let keys = vec![u64::MAX - request];
        made.push((title.request(&keys), keys));
    }
    assert_eq!(title.fill(NODES), Fill { used: room, room });
    assert!(title.free(NODES).is_empty());
    for (request, keys) in &mut made {
        keys.sort_unstable();
        assert_eq!(title.keys(*request), *keys);
    }
    for (request, _) in &made {
        title.free_the_nodes(*request);
    }
    assert_eq!(title.fill(NODES).used, 0);
    assert_eq!(title.free(NODES).len(), room as usize);
}

#[test]
fn the_title_takes_every_entry_and_tracker_and_finds_the_asset_of_each() {
    let Some(title) = a_title(ASKED, true) else { return };
    let room = title.fill(ASSETS).room;
    let storage = title.storage(ASSETS);
    let entries: Vec<usize> = (0..u64::from(room)).map(|key| title.entry(key + 1)).collect();
    assert_eq!(title.fill(ASSETS), Fill { used: room, room });
    assert_eq!(read::<u32>(title.base + TRACKED), room);
    let mut trackers = HashSet::new();
    for (asset, &entry) in entries.iter().enumerate() {
        let slot = SLOTS_HERE.get() + 8 * asset;
        let number = u16::try_from((entry - storage) / 16 + 1).expect("the number of an entry has 16 bits");
        assert_eq!(title.slot(number), slot);
        assert_eq!(title.entry(asset as u64 + 1), entry);
        assert!(trackers.insert(read::<u16>(slot + 6)), "a tracker twice");
    }
    let beside = room as usize..(room + TRACKERS_BESIDE - 1) as usize;
    assert!(beside.end <= SLOTS);
    for asset in beside {
        assert!(trackers.insert(title.tracker(SLOTS_HERE.get() + 8 * asset)), "a tracker twice");
    }
    assert!(!trackers.contains(&0));
    let (mut listed, mut next) = (0, read::<u16>(title.base + NEW_ENTRIES));
    while next != 0 {
        listed += 1;
        next = read(storage + 16 * (usize::from(next) - 1) + 2);
    }
    assert_eq!(listed, room);
}

#[test]
fn a_reserve_takes_four_times_the_size_asked_below_what_its_numbers_and_its_memory_allow() {
    let [requests, assets, nodes] = known().pools;
    assert_eq!(grown(0, &nodes), 0);
    assert_eq!(grown(1_000, &requests), 4_000);
    assert_eq!(grown(10_000, &assets), 40_000);
    assert_eq!(grown(30_000, &nodes), 120_000);
    assert_eq!(grown(40_000, &requests), 0xFFF0);
    assert_eq!(grown(40_000, &assets), 0xEFF0);
    assert_eq!(grown(60_000, &nodes), 60_000 + MORE_BYTES / 0x30);
    assert_eq!(grown(200_000, &nodes), 0x3_FFF0);
    assert_eq!(grown(u32::MAX, &nodes), u32::MAX);
    assert_eq!(grown(0xF100, &assets), 0xF100);
    let most = known().pools.map(|pool| {
        (0..=pool.most).step_by(97).map(|asked| u64::from(grown(asked, &pool) - asked)).max().expect("some") * u64::from(pool.bytes)
    });
    let bits = known().pools.iter().map(|pool| u64::from(pool.most / 8 + 1)).sum::<u64>();
    assert!(most.iter().sum::<u64>() + bits <= MORE_HEAP, "{most:?}");
}

#[test]
fn a_reserve_is_said_nearly_full_once_and_full_once() {
    let mut watch = Watch::default();
    let fill = |used| Fill { used, room: 1_000 };
    let said: Vec<bool> =
        [0, 899, 900, 950, 100, 999, 1_000, 100, 1_000].map(|used| watch.worth_saying(ASSETS, fill(used))).into();
    assert_eq!(said, [false, false, true, false, false, false, true, false, false]);
    assert_eq!(watch.most, [0, 1_000, 0]);
    let said: Vec<bool> = [1_000, 1_000].map(|used| watch.worth_saying(NODES, fill(used))).into();
    assert_eq!(said, [true, false]);
    assert!(!watch.worth_saying(REQUESTS, Fill { used: 0, room: 0 }));
}

#[test]
fn the_title_s_heaps_say_what_they_hold_and_the_most_they_held() {
    const BYTES: usize = 16 << 20;
    const MB: usize = 1 << 20;
    let Some(title) = a_title([100, 200, 300], false) else { return };
    let heaps = title.table.heaps;
    let code = |rva: usize| title.base + rva;
    let makes: extern "system" fn(usize, usize, usize) -> usize = unsafe { std::mem::transmute(code(MAKES_A_HEAP)) };
    let takes: extern "system" fn(usize, usize, usize) -> usize = unsafe { std::mem::transmute(code(TAKES_FROM_A_HEAP)) };
    let gives_back: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(code(GIVES_BACK_TO_A_HEAP)) };
    for heap in [heaps.main, heaps.pools] {
        let at = title.base + heap;
        let fill = || heap_fill(title.base, &heaps, heap);
        assert_eq!(fill(), None);
        makes(at, room(BYTES), BYTES);
        let near = |bytes: u64, wanted: usize| (wanted..wanted + 0x100).contains(&(bytes as usize));
        let empty = fill().expect("made");
        assert!(near(empty.size, BYTES - 0x40) && near(empty.used, 0) && near(empty.most, 0), "{empty:?}");
        let blocks = [1, 2, 3].map(|_| takes(at, MB, 16));
        assert!(blocks.iter().all(|&block| block != 0));
        let three = fill().expect("made");
        assert!(near(three.used, 3 * MB) && three.most == three.used, "{three:?}");
        gives_back(at, blocks[1]);
        let two = fill().expect("made");
        assert!(near(two.used, 2 * MB) && two.most == three.most, "{two:?}");
        assert_eq!((two.percent(), two.text().as_str()), (18, "2/3/15 MB"));
        while takes(at, MB / 8, 16) != 0 {}
        assert!(fill().expect("made").percent() >= HEAP_SAID_AT[1]);
    }
}

#[test]
fn the_larger_size_reaches_the_main_heap_and_no_other_changes() {
    let Some(title) = a_title([100, 200, 300], false) else { return };
    let sizes = |smaller: u8| {
        title_image::write(title.base + IS_THE_SMALLER_CONSOLE, &[0xB0, smaller, 0xC3]);
        let reads: extern "system" fn() = unsafe { std::mem::transmute(title.base + READS_THE_SIZES) };
        reads();
        read::<[u64; 9]>(title.base + SIZES)
    };
    let before = [sizes(0), sizes(1)];
    unsafe { main_heap::place(title.base, &title.table.heaps) }.expect("placed");
    let after = [sizes(0), sizes(1)];
    for ((before, after), (_, own)) in before.into_iter().zip(after).zip(title.table.heaps.main_sizes) {
        assert_eq!(before[0], own);
        assert_eq!(after[0], own + main_heap::MORE);
        assert_eq!(before[1..], after[1..]);
    }
    assert!(unsafe { main_heap::place(title.base, &title.table.heaps) }.is_err());
}

#[test]
fn the_title_fills_its_larger_main_heap_to_the_end_and_gives_it_all_back() {
    const BLOCK: usize = 1 << 20;
    let Some(title) = a_title([100, 200, 300], false) else { return };
    let heaps = title.table.heaps;
    let code = |rva: usize| title.base + rva;
    let makes: extern "system" fn(usize, usize, usize) -> usize = unsafe { std::mem::transmute(code(MAKES_A_HEAP)) };
    let takes: extern "system" fn(usize, usize, usize) -> usize = unsafe { std::mem::transmute(code(TAKES_FROM_A_HEAP)) };
    let gives_back: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(code(GIVES_BACK_TO_A_HEAP)) };
    for (_, own) in heaps.main_sizes {
        let bytes = (own + main_heap::MORE) as usize;
        assert!(bytes < 1 << 31, "the title keeps places in this heap on 31 bits");
        let (at, memory) = (title.base + heaps.main, room(bytes));
        makes(at, memory, bytes);
        let fill = || heap_fill(title.base, &heaps, heaps.main).expect("made");
        let mut blocks = Vec::new();
        loop {
            match takes(at, BLOCK - 0x10, 16) {
                0 => break,
                block => blocks.push(block),
            }
        }
        assert!(blocks.len() * BLOCK > bytes - 2 * BLOCK, "{} blocks", blocks.len());
        assert!(blocks.windows(2).all(|two| two[1] - two[0] == BLOCK));
        assert!(blocks[0] >= memory && blocks[blocks.len() - 1] + BLOCK <= memory + bytes + 0x10);
        assert!(blocks[blocks.len() - 1] - memory > own as usize);
        assert_eq!(fill().percent(), 99);
        for block in blocks {
            gives_back(at, block);
        }
        assert!(fill().used < 0x100 && fill().percent() == 99);
        assert_ne!(takes(at, bytes - 0x100, 16), 0);
    }
}

#[test]
fn the_title_keeps_places_in_its_main_heap_on_31_bits() {
    let kept_at = 0x9FE_64F0;
    title_image::assert_holds(0x2_D4C2, &[0x49, 0x81, 0xE0, 0xFF, 0xFF, 0xFF, 0x7F]);
    let base_read = [0x48, 0x8B, 0x15, 0x17, 0x90, 0xFB, 0x09];
    title_image::assert_holds(0x2_D4D2, &base_read);
    assert_eq!(aims_at(0x2_D4D2, &base_read, 3, 0), kept_at);
    let base_written = [0x48, 0x89, 0x05, 0x50, 0xC0, 0x1D, 0x08];
    title_image::assert_holds(0x1E0_A499, &base_written);
    assert_eq!(aims_at(0x1E0_A499, &base_written, 3, 0), kept_at);
}

#[test]
fn the_main_heap_is_larger_with_a_farther_world_or_when_asked() {
    for (value, farther, larger) in [
        (None, false, false),
        (None, true, true),
        (Some("0"), true, false),
        (Some(" off "), true, false),
        (Some("1"), false, true),
        (Some("1"), true, true),
        (Some("yes"), true, true),
        (Some("yes"), false, false),
    ] {
        assert_eq!(main_heap::larger(value, farther), larger, "{value:?} {farther}");
    }
}

#[test]
fn a_heap_is_said_nearly_full_once_and_once_more_before_its_end() {
    let mut watch = Watch::default();
    let heap = |most| HeapFill { used: 0, most, size: 1_000 };
    let said: Vec<bool> = [0, 899, 900, 969, 970, 1_000].map(|most| watch.heap_worth_saying(heap(most))).into();
    assert_eq!(said, [false, false, true, false, true, false]);
}

#[test]
fn a_full_reserve_refuses_and_what_was_asked_before_stays() {
    let Some(title) = a_title([6, 4, 8], false) else { return };
    let refusals = title.refuses();
    let refused = || refusals.refused.load(Ordering::Relaxed);

    let twenty: Vec<u64> = (1..=20).collect();
    assert_eq!(title.request(&twenty), 0);
    assert_eq!((title.fill(NODES).used, title.fill(REQUESTS).used, refused()), (0, 0, 1));

    let mut made = vec![(title.request(&[4, 3, 2, 1]), vec![1, 2, 3, 4])];
    made.extend((5..10).map(|key| (title.request(&[key]), vec![key])));
    assert!(made.iter().all(|(request, _)| *request != 0));
    assert_eq!((title.fill(NODES).used, title.fill(REQUESTS).used, refused()), (6, 6, 1));
    for _ in 0..3 {
        assert_eq!(title.request(&[99]), 0);
    }
    assert_eq!((title.fill(NODES).used, title.fill(REQUESTS).used, refused()), (6, 6, 4));
    assert_eq!(title.request(&[]), 0);
    assert_eq!(refused(), 4);
    for (request, keys) in &made {
        assert_eq!(title.keys(*request), *keys);
    }

    let entries: Vec<usize> = (1..=4).map(|key| title.entry(key)).collect();
    assert!(entries.iter().all(|&entry| entry != 0));
    for _ in 0..3 {
        assert_eq!(title.entry(5), 0);
    }
    assert_eq!(title.fill(ASSETS), Fill { used: 4, room: 4 });
    assert_eq!(read::<u16>(SLOTS_HERE.get() + 8 * 4 + 6), 0);
    for (key, &entry) in entries.iter().enumerate() {
        assert_eq!(title.entry(key as u64 + 1), entry);
    }
}

#[test]
fn an_object_goes_without_a_record_once_their_reserve_is_full() {
    let Some(title) = a_title([6, 4, 8], false) else { return };
    let refusals = title.refuses();
    let reserve = room(0x38);
    [0xC, 0x10].into_iter().for_each(|at| write(reserve + at, 4_000u32));
    write(reserve + 0x20, 0x386C_0001_FFFEu64);
    write(title.base + RECORDS, reserve);
    for objects in 1..=3 {
        let mut made = [7u32; 6];
        refusals.record(0x1000, made.as_mut_ptr());
        assert_eq!((made[..3].to_vec(), made[4..].to_vec()), (vec![0, 0, 0x1_FFFE], vec![7; 2]));
        assert_eq!(refusals.unrecorded.load(Ordering::Relaxed), objects);
    }
    assert_eq!([0xC, 0x10].map(|at| read::<u32>(reserve + at)), [4_000; 2]);
    assert_eq!(read::<u64>(reserve + 0x20), 0x386C_0001_FFFE);
    let routed: [u8; 5] = read(title.base + ASKS_FOR_A_RECORD);
    assert!(routed[0] == 0xE8 && routed != title.table.records.make.bytes);
}

#[test]
fn a_record_numbered_nought_is_a_record_all_the_same() {
    extern "system" fn the_first_place(_: usize, made: *mut u32) {
        unsafe { made.cast::<[u32; 3]>().write([0; 3]) };
    }
    let mut refusals = Refusals::of(0, &known());
    refusals.record = the_first_place as *const () as usize;
    refusals.record(0x1000, [7u32; 4].as_mut_ptr());
    assert_eq!(refusals.unrecorded.load(Ordering::Relaxed), 0);
}

#[test]
fn nodes_given_back_are_asked_for_again() {
    let Some(title) = a_title([100, 100, 8], false) else { return };
    let refusals = title.refuses();
    let first = title.request(&[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_ne!(first, 0);
    let taken = title.fill(NODES).used;
    assert_eq!(title.request(&[1, 2, 3, 4, 5, 6, 7, 8]), 0);
    assert_eq!((title.fill(NODES).used, refusals.refused.load(Ordering::Relaxed)), (taken, 1));
    title.free_the_nodes(first);
    let again = title.request(&[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(title.keys(again), [1, 2, 3, 4, 5, 6, 7, 8]);
}

#[test]
fn requests_made_at_once_never_take_more_nodes_than_are_left() {
    static HEADER: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
    static MADE_AT: AtomicUsize = AtomicUsize::new(0);
    static MOST: AtomicU32 = AtomicU32::new(0);
    const ROOM: u32 = 100;
    extern "system" fn takes(keys: *const Keys, _: u32, _: u32, _: u8) -> usize {
        let count = unsafe { (*keys).count };
        for _ in 0..count {
            MOST.fetch_max(HEADER[4].fetch_add(1, Ordering::AcqRel) + 1, Ordering::AcqRel);
        }
        std::thread::yield_now();
        HEADER[4].fetch_sub(count, Ordering::AcqRel);
        1
    }
    let table = known();
    assert_eq!((table.room_at, table.in_use_at), (4 * 3, 4 * 4));
    HEADER[3].store(ROOM, Ordering::Release);
    MADE_AT.store(HEADER.as_ptr() as usize, Ordering::Release);
    let base = (MADE_AT.as_ptr() as usize).wrapping_sub(table.pools[NODES].global);
    let refusals = Refusals::of(base, &table);
    refusals.original.store(takes as *const () as usize, Ordering::Release);
    let ask = |count| refusals.request(&Keys { first: std::ptr::null(), count }, 1, 1, 0) != 0;
    std::thread::scope(|threads| {
        for _ in 0..8 {
            threads.spawn(|| (0..2_000).for_each(|_| { ask(30); }));
        }
    });
    let most = MOST.load(Ordering::Acquire);
    assert!((30..=ROOM).contains(&most), "{most}");
    assert!(ask(ROOM));
    assert!(!ask(ROOM + 1));
}

#[test]
fn the_title_stops_where_it_was_read_and_the_ways_out_are_its_own() {
    let table = known();
    title_image::assert_holds(table.request.rva, table.request.entry);
    let ([assets, requests], records) = (table.full, table.records.full);
    for trap in [assets, requests, records] {
        title_image::assert_holds(trap.rva, trap.old);
        assert_eq!((trap.old[0], trap.old.len()), (0xCC, trap.new.len()));
    }
    let taken_when_empty: [(usize, [u8; 6], PatchedLoad); 4] = [
        (0x3E4_2553, [0x0F, 0x84, 0x81, 0x00, 0x00, 0x00], assets),
        (0x3E4_29E7, [0x0F, 0x84, 0xA0, 0x00, 0x00, 0x00], requests),
        (0x515_5372, [0x0F, 0x84, 0xF3, 0x02, 0x00, 0x00], records),
        (0x515_53B2, [0x0F, 0x84, 0xB3, 0x02, 0x00, 0x00], records),
    ];
    for (rva, bytes, trap) in taken_when_empty {
        title_image::assert_holds(rva, &bytes);
        assert_eq!(aims_at(rva, &bytes, 2, 0), trap.rva);
    }
    let way_out = aims_at(assets.rva + 2, &assets.new[2..7], 1, 0);
    title_image::assert_holds(way_out, &[0xC5, 0xF8, 0x28, 0x74, 0x24, 0x30]);
    let way_out = (requests.rva + 2).wrapping_add_signed(requests.new[1] as i8 as isize);
    title_image::assert_holds(way_out, &[0x31, 0xF6, 0xE9, 0xC9, 0x00, 0x00, 0x00]);
    let way_out = (records.rva + 4).wrapping_add_signed(records.new[3] as i8 as isize);
    title_image::assert_holds(way_out, &[0x48, 0x89, 0x0E, 0x89, 0x46, 0x08, 0xC6, 0x46, 0x0C, 0x01, 0x48, 0x83, 0xC4, 0x38]);
}

#[test]
fn the_title_goes_on_without_a_record_where_it_was_read() {
    let ObjectRecords { reserve, make, makes, .. } = known().records;
    assert_eq!((make.rva, makes, reserve), (ASKS_FOR_A_RECORD, MAKES_A_RECORD, RECORDS));
    title_image::assert_holds(make.rva, &make.bytes);
    assert_eq!(aims_at(make.rva, &make.bytes, 1, 0), makes);
    let read_from = [0x48, 0x8B, 0x0D, 0x1C, 0xC1, 0x79, 0x04];
    title_image::assert_holds(0x515_5355, &read_from);
    assert_eq!(aims_at(0x515_5355, &read_from, 3, 0), reserve);
    let none = [0x8B, 0x17, 0x85, 0xD2, 0x0F, 0x84, 0x71, 0x01, 0x00, 0x00];
    title_image::assert_holds(make.rva + 5, &none);
    let without = aims_at(make.rva + 5, &none, 6, 0);
    title_image::assert_holds(without, &[0x31, 0xC9, 0xE8, 0x85, 0xB0, 0xB3, 0x04, 0x48, 0x85, 0xC0, 0x0F, 0x84]);
}

#[test]
fn reserves_that_are_not_made_or_are_gone_are_not_read() {
    let Some(title) = a_title([100, 200, 300], false) else { return };
    let pool = title.table.pools[NODES];
    assert_eq!(fill(title.base, &title.table, &pool), Some(Fill { used: 0, room: 300 }));
    for made in [0usize, 0x10, usize::MAX - 0x20] {
        write(title.base + pool.global, made);
        assert_eq!(fill(title.base, &title.table, &pool), None, "{made:#x}");
    }
}

#[test]
fn other_code_at_any_place_leaves_the_title_s_sizes() {
    let Some(title) = a_title([100, 200, 300], false) else { return };
    let (base, table) = (title.base, title.table);
    let mut places = vec![table.lookup];
    places.extend(table.pools.iter().flat_map(|pool| [pool.named_at + 2, pool.size_call.rva]));
    places.extend(table.heap.map(|(rva, _)| rva));
    for rva in places {
        let was: u8 = read(base + rva);
        write(base + rva, was ^ 1);
        assert!(unsafe { place(base, &table, sized_here) }.is_err(), "title+{rva:#x}");
        write(base + rva, was);
        for pool in &table.pools {
            assert_eq!(read::<[u8; 5]>(base + pool.size_call.rva), pool.size_call.bytes);
        }
        for (rva, size) in table.heap {
            assert_eq!(read::<u64>(base + rva), size);
        }
    }
    unsafe { place(base, &table, sized_here) }.expect("placed");
}

#[test]
fn the_title_holds_the_code_and_the_sizes_that_were_read() {
    let table = known();
    title_image::assert_holds(table.lookup, &table.lookup_entry);
    for pool in &table.pools {
        let mut named = vec![0x41, 0xB8];
        named.extend(pool.hash.to_le_bytes());
        title_image::assert_holds(pool.named_at, &named);
        title_image::assert_holds(pool.size_call.rva, &pool.size_call.bytes);
        assert_eq!(aims_at(pool.size_call.rva, &pool.size_call.bytes, 1, 0), table.lookup);
    }
    for (rva, size) in table.heap.into_iter().chain(table.heaps.main_sizes) {
        title_image::assert_holds(rva, &size.to_le_bytes());
    }
    assert_eq!(table.lookup, LOOKUP);
}

#[test]
fn the_switches_are_read_as_written() {
    assert!(on(None));
    assert!(on(Some("1")));
    for off in ["0", "off", " OFF ", "false", "no"] {
        assert!(!on(Some(off)), "{off}");
    }
    assert!(!logged(None));
    assert!(!logged(Some("0")));
    assert!(logged(Some("1")));
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{Interface, PCSTR};

use super::*;
use crate::memory::alias_pool::tiles::tests::{Card, HALF, colour_at, every_word, one_memory_at_two_addresses, target_at};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, in_a_process_with, is_the_child};
use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};
use crate::submission::queue::waits_given_to_the_card;
use crate::textures::resource;

mod behind;
mod beside;
pub(in crate::submission) mod driver_calls;
mod gone;
mod shown;
mod twins;

const GRAPHICS_KIND: u32 = 0;
const COMPUTE_KIND: u32 = 2;
const TARGET: u32 = 1;
const DEPTH: u32 = 2;
const UNORDERED: u32 = 4;
const R32_UINT: u32 = 42;
const R32_TYPELESS: u32 = 39;
const R32G8X24_TYPELESS: u32 = 19;
const R16_TYPELESS: u32 = 53;

const SYNC_ALL: u32 = 1;
const SYNC_COMPUTE: u32 = 0x80;
const SYNC_PIXEL: u32 = 0x10;
const SYNC_COPY: u32 = 0x200;
const ACCESS_COMMON: u32 = 0;
const ACCESS_UAV: u32 = 0x10;
const ACCESS_READ: u32 = 0x80;
const ACCESS_NONE: u32 = 0x8000_0000;
const UNDEFINED: u32 = u32::MAX;

#[repr(C)]
struct Desc {
    dimension: u32,
    alignment: u64,
    width: u64,
    height: u32,
    depth_or_array_size: u16,
    mip_levels: u16,
    format: u32,
    sample_count: u32,
    sample_quality: u32,
    layout: u32,
    flags: u32,
}

#[repr(C)]
struct Group {
    kind: u32,
    count: u32,
    records: *const TextureEntry,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TextureEntry {
    sync: [u32; 2],
    access: [u32; 2],
    layout: [u32; 2],
    resource: This,
    sub: [u32; 6],
    flags: u32,
    pad: u32,
}

const _: () = assert!(size_of::<Desc>() == size_of::<resource::ResourceDesc>());
const _: () = assert!(size_of::<TextureEntry>() == 64);

const ALWAYS: u32 = 8;
static MET: u64 = 1;

static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
const LISTS_OF_BARRIERS_ALONE: D3D12_MESSAGE_ID = D3D12_MESSAGE_ID(1356);
const ADVICE: [D3D12_MESSAGE_ID; 3] = [
    LISTS_OF_BARRIERS_ALONE,
    D3D12_MESSAGE_ID_CLEARRENDERTARGETVIEW_MISMATCHINGCLEARVALUE,
    D3D12_MESSAGE_ID_HEAP_ADDRESS_RANGE_INTERSECTS_MULTIPLE_BUFFERS,
];
static TILES_MOVE_BEHIND_WAITS: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn say(
    _: D3D12_MESSAGE_CATEGORY,
    severity: D3D12_MESSAGE_SEVERITY,
    id: D3D12_MESSAGE_ID,
    text: PCSTR,
    _: *mut core::ffi::c_void,
) {
    if severity.0 > D3D12_MESSAGE_SEVERITY_WARNING.0 || ADVICE.contains(&id) {
        return;
    }
    let text = unsafe { text.to_string() }.unwrap_or_default();
    let tiles_moved = ["UpdateTileMappings", "tilemapping"].iter().any(|tiles| text.contains(tiles));
    if id == D3D12_MESSAGE_ID_OBJECT_ACCESSED_WHILE_STILL_IN_USE && tiles_moved && TILES_MOVE_BEHIND_WAITS.load(Relaxed) {
        println!("set aside: {text}");
    } else {
        SAID.lock().unwrap_or_else(|e| e.into_inner()).push(format!("{} (severity {}): {text}", id.0, severity.0));
    }
}

fn texture(format: u32, flags: u32, state: u32) -> This {
    texture_of([256, 128, 1], format, flags, state)
}

fn texture_of([width, height, slices]: [u16; 3], format: u32, flags: u32, state: u32) -> This {
    let heap = [1u32, 0, 0, 1, 1];
    let desc = Desc {
        dimension: 3,
        alignment: 0,
        width: width.into(),
        height: height.into(),
        depth_or_array_size: slices,
        mip_levels: 1,
        format,
        sample_count: 1,
        sample_quality: 0,
        layout: 0,
        flags,
    };
    let mut out: This = std::ptr::null();
    let made = resource::create_committed(
        std::ptr::null(),
        heap.as_ptr().cast(),
        0,
        (&raw const desc).cast(),
        state,
        std::ptr::null(),
        &resource::PAGEABLE_IIDS[0],
        &mut out,
    );
    assert!(made == S_OK && !out.is_null(), "a title texture of format {format}, flags {flags}: {made:#x}");
    out
}

pub(crate) fn compute_list() -> This {
    list_of(COMPUTE_KIND)
}

pub(crate) fn list_of(kind: u32) -> This {
    let mut allocator: This = std::ptr::null();
    assert_eq!(create_allocator(std::ptr::null(), kind, &ALLOCATOR_IIDS[0], &mut allocator), S_OK);
    let mut list: This = std::ptr::null();
    let made = create_list(std::ptr::null(), 0, kind, allocator, std::ptr::null(), &LIST_IIDS[0], &mut list);
    assert!(made == S_OK && !list.is_null());
    list
}

pub(crate) fn moves_a_texture(list: This) {
    static SHARED: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let shared = *SHARED.get_or_init(|| texture(R32_UINT, UNORDERED, 0) as usize);
    moves(list, &[entry(shared as This, [3, 3], [ACCESS_UAV, ACCESS_UAV])]);
}

fn moves(list: This, entries: &[TextureEntry]) {
    let group = Group { kind: 1, count: entries.len() as u32, records: entries.as_ptr() };
    barrier_groups(list, 1, (&raw const group).cast());
}

fn entry(resource: This, layout: [u32; 2], access: [u32; 2]) -> TextureEntry {
    let sync = |side: usize| match (layout[side], access[side]) {
        (UNDEFINED, _) => 0,
        (7 | 8 | 28 | 29, _) => SYNC_COPY,
        (2, _) => 0x40,
        (4, _) => 0x20,
        (19, _) => SYNC_COMPUTE | SYNC_PIXEL,
        _ => SYNC_COMPUTE,
    };
    let flags = u32::from(layout[0] == UNDEFINED);
    TextureEntry { sync: [sync(0), sync(1)], access, layout, resource, sub: [u32::MAX, 0, 0, 0, 0, 0], flags, pad: 0 }
}

fn run(list: This, what: &str) {
    landed(sent(list, COMPUTE, what), what);
}

pub(crate) fn sent(list: This, queue: usize, what: &str) -> u64 {
    assert_eq!(close(list), S_OK);
    let host = crate::host::host().expect("the host");
    let before = crate::host::started();
    let (taken, order) = detach(&[list]);
    assert!(!order.is_empty(), "{what}");
    host.execute_late(taken, order, queue, [0; 2]);
    let sent = crate::host::started();
    assert!(sent > before);
    sent
}

pub(crate) fn landed(sent: u64, what: &str) {
    let said = said_of(sent, what);
    assert!(said.is_empty(), "{what}:\n{}", said.join("\n"));
}

pub(crate) fn set_aside(id: D3D12_MESSAGE_ID) {
    let warning = format!("{} (severity {}): ", id.0, D3D12_MESSAGE_SEVERITY_WARNING.0);
    SAID.lock().unwrap_or_else(|e| e.into_inner()).retain(|said| !said.starts_with(&warning));
}

fn said_of(sent: u64, what: &str) -> Vec<String> {
    let host = crate::host::host().expect("the host");
    let since = Instant::now();
    while crate::host::finished() < sent {
        assert!(since.elapsed() < Duration::from_secs(20), "{what}: not landed");
        std::thread::sleep(Duration::from_millis(2));
    }
    unsafe { host.device.GetDeviceRemovedReason() }.unwrap_or_else(|e| panic!("{what}: {e}"));
    std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()))
}

type Execute = extern "system" fn(This, u32, *const This);
type Point = extern "system" fn(This, This, u64) -> HRESULT;

struct TitleQueue(This);

impl TitleQueue {
    fn new(kind: u32) -> Self {
        let desc = [kind, 0, 0, 1];
        let mut out: This = std::ptr::null();
        let made = crate::submission::queue::create(std::ptr::null(), desc.as_ptr().cast(), &resource::PAGEABLE_IIDS[0], &mut out);
        assert!(made == S_OK && !out.is_null());
        Self(out)
    }

    fn method(&self, at: usize) -> *const () {
        unsafe { (*self.0).table().add(at).read() }
    }

    fn execute(&self, lists: &[This]) {
        let call: Execute = unsafe { std::mem::transmute(self.method(10)) };
        call(self.0, lists.len() as u32, lists.as_ptr());
    }

    fn signal(&self, fence: This, value: u64) {
        let call: Point = unsafe { std::mem::transmute(self.method(14)) };
        assert_eq!(call(self.0, fence, value), S_OK);
    }

    fn wait(&self, fence: This, value: u64) {
        let call: Point = unsafe { std::mem::transmute(self.method(15)) };
        assert_eq!(call(self.0, fence, value), S_OK);
    }
}

pub(crate) struct Frames {
    allocator: This,
    lists: Vec<This>,
    next: usize,
}

impl Frames {
    pub(crate) fn new(kind: u32, lists: usize) -> Self {
        let mut allocator: This = std::ptr::null();
        assert_eq!(create_allocator(std::ptr::null(), kind, &ALLOCATOR_IIDS[0], &mut allocator), S_OK);
        let lists = (0..lists)
            .map(|_| {
                let mut list: This = std::ptr::null();
                assert_eq!(create_list(std::ptr::null(), 0, kind, allocator, std::ptr::null(), &LIST_IIDS[0], &mut list), S_OK);
                assert_eq!(close(list), S_OK);
                list
            })
            .collect();
        Self { allocator, lists, next: 0 }
    }

    pub(crate) fn record(&mut self, record: impl FnOnce(This)) -> This {
        let list = self.lists[self.next];
        self.next = (self.next + 1) % self.lists.len();
        assert_eq!(reset(list, self.allocator, std::ptr::null()), S_OK);
        record(list);
        assert_eq!(close(list), S_OK);
        list
    }
}

fn reached(fence: This, value: u64, what: &str) {
    let since = Instant::now();
    while crate::device::fence::value(fence) < value {
        assert!(since.elapsed() < Duration::from_secs(20), "{what}: at {} of {value}", crate::device::fence::value(fence));
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn queues_that_wait_for_each_other() {
    const FRAMES: u64 = 60;
    const HELD: u64 = 2;
    static MARKS: [std::sync::atomic::AtomicU32; 2] = [const { std::sync::atomic::AtomicU32::new(0) }; 2];
    let (graphics, compute) = (TitleQueue::new(0), TitleQueue::new(COMPUTE_KIND));
    let [drawn, computed, ended] = std::array::from_fn(|_| {
        let mut fence: This = std::ptr::null();
        let made = crate::device::fence::create(std::ptr::null(), 0, 0, &crate::device::fence::FENCE_INTERFACES[0], &mut fence);
        assert!(made == S_OK && !fence.is_null());
        fence
    });
    let (mut draws, mut dispatches) = (Frames::new(0, 12), Frames::new(COMPUTE_KIND, 4));
    let shared = texture(R32_UINT, UNORDERED, 0);
    let target = texture(R32_UINT, UNORDERED | TARGET, 0);
    let host = crate::host::host().expect("the host");
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    let mut before = 0;
    for frame in 1..=FRAMES {
        let turn = (frame - 1) % (2 * HELD);
        if turn == 0 {
            before = waits_given_to_the_card();
            host.hold_queue(GRAPHICS, &gate, frame);
        }
        let first = draws.record(|list| {
            write32(list, MARKS[0].as_ptr() as u64, frame as u32, 0, 0);
            moves(list, &[entry(shared, [0, 3], [ACCESS_COMMON, ACCESS_UAV])]);
        });
        graphics.execute(&[first]);
        graphics.signal(drawn, frame);
        compute.wait(drawn, frame);
        let work = dispatches.record(|list| {
            moves(list, &[entry(shared, [3, 26], [ACCESS_UAV, ACCESS_UAV])]);
            moves(list, &[entry(shared, [26, 24], [ACCESS_UAV, ACCESS_COMMON])]);
            write32(list, MARKS[1].as_ptr() as u64, frame as u32, 0, 0);
        });
        compute.execute(&[work]);
        compute.signal(computed, frame);
        let beside = draws.record(|list| {
            moves(list, &[entry(target, [0, 2], [ACCESS_COMMON, 0x8])]);
            moves(list, &[entry(target, [2, 0], [0x8, ACCESS_COMMON])]);
        });
        graphics.execute(&[beside]);
        graphics.wait(computed, frame);
        let last = draws.record(|list| moves(list, &[entry(shared, [0, 1], [ACCESS_COMMON, ACCESS_READ]), entry(shared, [1, 0], [ACCESS_READ, ACCESS_COMMON])]));
        graphics.execute(&[last]);
        graphics.signal(ended, frame);
        if turn == HELD - 1 {
            let given = waits_given_to_the_card() - before;
            assert_eq!(given, 2 * HELD, "waits given to the card while nothing they wait for can end, up to frame {frame}");
            unsafe { gate.Signal(frame) }.expect("the gate opens");
        }
        reached(ended, frame.saturating_sub(2), "the frame two before");
    }
    reached(ended, FRAMES, "the last frame");
    let marks = MARKS.each_ref().map(|mark| mark.load(std::sync::atomic::Ordering::Acquire));
    assert_eq!(marks, [FRAMES as u32; 2], "what the lists write behind their work");
    let said = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    assert!(said.is_empty(), "queues that wait for each other:\n{}", said.join("\n"));
}

#[test]
fn the_card_is_known_to_be_done_when_the_title_hears_it() {
    const NAME: &str = "the_card_is_known_to_be_done_when_the_title_hears_it";
    const FRAMES: u64 = 2_000;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    crate::host::install_warp();
    let queue = TitleQueue::new(GRAPHICS_KIND);
    let mut ended: This = std::ptr::null();
    let made = crate::device::fence::create(std::ptr::null(), 0, 0, &crate::device::fence::FENCE_INTERFACES[0], &mut ended);
    assert!(made == S_OK && !ended.is_null());
    let target = texture(R32_UINT, UNORDERED | TARGET, 0);
    let mut lists = Frames::new(GRAPHICS_KIND, 12);
    let mut before_the_landing = 0;
    for frame in 1..=FRAMES {
        let list = lists.record(|list| {
            moves(list, &[entry(target, [0, 2], [ACCESS_COMMON, 0x8])]);
            moves(list, &[entry(target, [2, 0], [0x8, ACCESS_COMMON])]);
        });
        queue.execute(&[list]);
        queue.signal(ended, frame);
        let since = Instant::now();
        while crate::device::fence::value(ended) < frame {
            assert!(since.elapsed() < Duration::from_secs(20), "frame {frame}");
            std::hint::spin_loop();
        }
        let (done, landed, sent) = (crate::host::done_on_card(), crate::host::finished(), crate::host::started());
        assert!(done >= sent && sent >= frame, "frame {frame}: {done} known of {sent}");
        before_the_landing += u64::from(landed < sent);
    }
    println!("the title heard {before_the_landing} times of {FRAMES} before the landing was counted");
}

#[test]
fn the_parts_of_a_cut_list_are_one_recording() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_parts_of_a_cut_list_are_one_recording", true);
    }
    static MARK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    unsafe { std::env::set_var("COROQ_ARC_LIST_UNITS", "32") };
    crate::host::arc::commands::TEST_ON.set(Some(true));
    crate::host::arc::commands::TEST_BY_CALL.set(Some(false));
    crate::host::install_warp();
    let shared = texture(R32_UINT, UNORDERED, 0);
    let mut lists = Frames::new(0, 1);
    let mut recordings = Vec::new();
    for _ in 0..2 {
        let mut parts = Vec::new();
        lists.record(|list| {
            for units in [24, 24, 4, 24] {
                cut_when_long(list, units);
                let host = host_list(list).expect("a host list");
                parts.push((host.id(), host.recording()));
                write32(list, MARK.as_ptr() as u64, 1, 0, 0);
                moves(list, &[entry(shared, [3, 3], [ACCESS_UAV, ACCESS_UAV])]);
            }
        });
        let own: Vec<u64> = parts.iter().map(|part| part.0).collect();
        assert!(own[0] != own[1] && own[1] == own[2] && own[2] != own[3], "{own:?}");
        assert!(parts.iter().all(|part| part.1 == own[0]), "{parts:?}");
        recordings.push(own[0]);
    }
    assert_ne!(recordings[0], recordings[1], "a list begun again is another recording");
}

#[test]
fn mesh_draws_that_count_for_more_cut_a_list_whose_calls_are_counted() {
    const NAME: &str = "mesh_draws_that_count_for_more_cut_a_list_whose_calls_are_counted";
    const MOST: u64 = 1024;
    const EACH: u64 = 4 * crate::host::arc::commands::MESH;
    static MARK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::set_var("COROQ_ARC_LIST_UNITS", MOST.to_string()) };
    crate::host::arc::commands::TEST_ON.set(Some(true));
    crate::host::arc::commands::TEST_BY_CALL.set(Some(true));
    crate::host::install_warp();
    let mut lists = Frames::new(0, 1);
    lists.record(|list| {
        let mut parts = Vec::new();
        for _ in 0..64 {
            cut_when_long(list, EACH);
            parts.push(host_list(list).expect("a host list").id());
            write32(list, MARK.as_ptr() as u64, 1, 0, 0);
        }
        let longest = parts.chunk_by(|a, b| a == b).map(<[u64]>::len).max().expect("a part");
        assert!(longest <= 21, "{longest} mesh draws in one host list");
    });
}

#[test]
fn a_part_of_a_cut_list_knows_what_the_card_writes_in_the_parts_before() {
    const NAME: &str = "a_part_of_a_cut_list_knows_what_the_card_writes_in_the_parts_before";
    const PAGE: usize = 0x1_0000;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::set_var("COROQ_ARC_LIST_UNITS", "32") };
    crate::host::arc::commands::TEST_ON.set(Some(true));
    crate::host::arc::commands::TEST_BY_CALL.set(Some(false));
    crate::host::install_warp();
    let memory = Box::leak(vec![0u8; 3 * PAGE].into_boxed_slice());
    let start = (memory.as_ptr() as usize).next_multiple_of(PAGE);
    crate::memory::shadow::register(0, start as u64, PAGE as u64);
    let copy = crate::memory::shadow::find(start as u64, PAGE as u64).expect("a copy on the card");
    let [first, second, never] = [0, 0x400, 0x800].map(|offset| start + offset);
    let mut lists = Frames::new(0, 1);
    for _ in 0..2 {
        lists.record(|list| {
            let known = |expected: [bool; 3]| {
                let host = host_list(list).expect("a host list");
                assert_eq!([first, second, never].map(|at| host.defers_gpu_write(at, 256)), expected);
                host.id()
            };
            cut_when_long(list, 24);
            let mut parts = vec![known([false; 3])];
            copy.gpu_writes(host_list(list).expect("a host list"), first as u64, 256);
            known([true, false, false]);
            cut_when_long(list, 24);
            parts.push(known([true, false, false]));
            copy.gpu_writes(host_list(list).expect("a host list"), second as u64, 256);
            cut_when_long(list, 24);
            parts.push(known([true, true, false]));
            parts.dedup();
            assert_eq!(parts.len(), 3, "a host list for each part");
        });
    }
}

#[test]
fn a_list_of_barriers_alone_is_cut_once_they_fill_it() {
    use crate::host::late_open;
    const NAME: &str = "a_list_of_barriers_alone_is_cut_once_they_fill_it";
    const MOST: u64 = 32;
    static MARK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::set_var("COROQ_ARC_LIST_UNITS", MOST.to_string()) };
    crate::host::arc::commands::TEST_ON.set(Some(true));
    crate::host::install_warp();
    let shared = texture(R32_UINT, UNORDERED, 0);
    let queue = TitleQueue::new(0);
    let mut lists = Frames::new(0, 1);
    let forms = [(false, false), (true, false), (true, true)];
    let cut = [1, 2].into_iter().flat_map(|count| forms.map(|(late, parts_late)| (count, late, parts_late)));
    for (count, late, parts_late) in std::iter::once((0, false, false)).chain(cut) {
        let counted = count > 0;
        crate::host::arc::commands::TEST_BY_CALL.set(Some(count == 1));
        crate::host::arc::commands::TEST_BESIDES.set(Some(count == 2));
        crate::host::arc::commands::TEST_PARTS_LATE.set(Some(parts_late));
        late_open::FORCED.set(Some(late));
        let before = late_open::opened_for_test();
        let mut parts = Vec::new();
        let list = lists.record(|list| {
            for n in 1..=4 * MOST {
                moves(list, &[entry(shared, [3, 3], [ACCESS_UAV, ACCESS_UAV])]);
                write32(list, MARK.as_ptr() as u64, n as u32, 0, 0);
                let host = host_list(list).expect("a host list");
                parts.push((host.id(), host.recording(), host.list.spent().units()));
            }
        });
        assert!(parts.iter().all(|part| part.1 == parts[0].1), "one recording: {parts:?}");
        assert!(parts.iter().all(|part| part.2 <= MOST), "count {count}: {parts:?}");
        let mut own: Vec<u64> = parts.iter().map(|part| part.0).collect();
        own.dedup();
        queue.execute(&[list]);
        landed(crate::host::started(), "a list of barriers");
        assert_eq!(MARK.swap(0, std::sync::atomic::Ordering::AcqRel), 4 * MOST as u32, "every part ran, in order");
        let after = late_open::opened_for_test();
        let opened = (after[0] + after[1] - before[0] - before[1]) as usize;
        println!("count {count}: {} barriers in {} host lists, {opened} of them opened late", parts.len(), own.len());
        assert_eq!(own.len() >= 4, counted, "{own:?}");
        assert!(counted || own.len() == 1, "{own:?}");
        let expected = if parts_late { own.len() } else { usize::from(late) };
        assert_eq!(opened, expected, "opened late: the list the title begins, and its parts when asked");
    }
}

#[test]
fn a_list_opened_late_is_opened_once_and_sent_like_one_opened_at_its_reset() {
    use crate::host::late_open;
    const NAME: &str = "a_list_opened_late_is_opened_once_and_sent_like_one_opened_at_its_reset";
    const FRAMES: u32 = 150;
    const THREADS: usize = 4;
    const LISTS: usize = 9;
    static MARKS: [[std::sync::atomic::AtomicU32; LISTS]; THREADS] =
        [const { [const { std::sync::atomic::AtomicU32::new(0) }; LISTS] }; THREADS];
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe {
        std::env::remove_var("COROQ_CARD_TIMES");
        std::env::set_var("COROQ_ARC_ALLOCATOR_PER_LIST", "0");
    }
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        told(why);
        std::process::exit(101);
    }));
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    let queue = TitleQueue::new(0);
    let shared = texture(R32_UINT, UNORDERED, 0) as usize;
    let mut base = 0;
    for late in [false, true] {
        let before = late_open::opened_for_test();
        let step = std::sync::Barrier::new(THREADS + 1);
        let frames: [Mutex<Vec<usize>>; THREADS] = std::array::from_fn(|_| Mutex::default());
        std::thread::scope(|scope| {
            for (marks, frames) in MARKS.iter().zip(&frames) {
                let step = &step;
                scope.spawn(move || {
                    late_open::FORCED.set(Some(late));
                    let shared = shared as This;
                    let mut lists = Frames::new(0, 3 * (LISTS + 1));
                    for frame in base + 1..=base + FRAMES {
                        let mut recorded = vec![lists.record(|_| ()) as usize];
                        for (n, mark) in marks.iter().enumerate() {
                            let list = lists.record(|list| {
                                let marks = |value| write32(list, mark.as_ptr() as u64, value, 0, 0);
                                if n % 3 == 1 {
                                    let _in_place = host_list(list).expect("a host list").list.structure_native();
                                }
                                if n % 3 == 2 {
                                    (0..300).for_each(|_| marks(0));
                                }
                                marks(0);
                                moves(list, &[entry(shared, [0, 3], [ACCESS_COMMON, ACCESS_UAV])]);
                                moves(list, &[entry(shared, [3, 0], [ACCESS_UAV, ACCESS_COMMON])]);
                                marks(frame);
                            });
                            recorded.push(list as usize);
                        }
                        *frames.lock().unwrap() = recorded;
                        step.wait();
                        step.wait();
                    }
                });
            }
            for frame in base + 1..=base + FRAMES {
                step.wait();
                let lists: Vec<This> = frames.iter().flat_map(|frame| std::mem::take(&mut *frame.lock().unwrap())).map(|l| l as This).collect();
                assert_eq!(lists.len(), THREADS * (LISTS + 1));
                queue.execute(&lists);
                step.wait();
                if frame % 3 == 0 {
                    landed(crate::host::started(), "a frame of lists");
                    let marks = MARKS.each_ref().map(|marks| marks.each_ref().map(|mark| mark.load(std::sync::atomic::Ordering::Acquire)));
                    assert!(marks.iter().flatten().all(|&mark| mark >= frame), "frame {frame}, opened late {late}: {marks:?}");
                }
            }
        });
        base += FRAMES;
        let after = late_open::opened_for_test();
        let [by_worker, in_place, never] = [0, 1, 2].map(|n| after[n] - before[n]);
        let alive = crate::submission::allocators::alive_for_test();
        println!("late {late}: opened by the workers {by_worker}, in place {in_place}, never {never}; {alive} allocators alive");
        let empty = u64::from(FRAMES) * THREADS as u64;
        let written = if late { empty * LISTS as u64 } else { 0 };
        assert_eq!(by_worker + in_place, written, "each list that holds a command is opened once");
        assert!(in_place >= written / 3 && by_worker >= written / 2, "by the workers {by_worker}, in place {in_place}");
        assert!(never <= empty && (never > empty / 2) == late, "{never} of {empty} empty lists never opened");
        assert!(alive < 150, "{alive} allocators: they are taken again when their list closes");
    }
    late_open::FORCED.set(Some(true));
    let mut lists = Frames::new(0, 1);
    let empty = lists.record(|_| ());
    let before = late_open::opened_for_test();
    let own = host_list(empty).expect("a host list").list.lists_for_test()[0].expect("a list") as *mut core::ffi::c_void;
    assert_eq!(late_open::opened_for_test()[1] - before[1], 1, "an empty list asked for after all is opened, and closed");
    unsafe {
        let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
        let queue: ID3D12CommandQueue = host.device.CreateCommandQueue(&desc).expect("a queue");
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
        let own = ID3D12GraphicsCommandList7::from_raw_borrowed(&own).expect("a list");
        queue.ExecuteCommandLists(&[Some(own.cast().expect("a list"))]);
        queue.Signal(&fence, 1).expect("a signal");
        while fence.GetCompletedValue() < 1 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    landed(0, "an empty list sent after all");
}

pub(crate) fn host_that_says_what_is_wrong(switches: &[&str]) -> &'static crate::host::Host {
    for name in switches {
        unsafe { std::env::set_var(name, "1") };
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the host");
    match host.device.cast::<ID3D12InfoQueue1>() {
        Ok(messages) => unsafe {
            let mut cookie = 0;
            messages
                .RegisterMessageCallback(Some(say), D3D12_MESSAGE_CALLBACK_FLAG_NONE, std::ptr::null_mut(), &mut cookie)
                .expect("a callback");
        },
        Err(_) => println!("no debug layer on this PC: the commands of the lists are not checked"),
    }
    host
}

#[test]
fn a_compute_queue_takes_every_list_recorded_for_it() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_compute_queue_takes_every_list_recorded_for_it", true);
    }
    host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_QUEUE_WAIT_GPU"]);
    assert!(crate::host::compute_queue::asynchronous());
    let list = compute_list();
    assert!(on_compute(list));
    run(list, "an empty list");

    let (a, b) = (texture(R32_UINT, UNORDERED, 0), texture(R32_UINT, UNORDERED | TARGET, 0));
    let list = compute_list();
    moves(list, &[entry(a, [UNDEFINED, 26], [ACCESS_NONE, ACCESS_UAV]), entry(b, [UNDEFINED, 3], [ACCESS_NONE, ACCESS_UAV])]);
    moves(list, &[entry(a, [26, 28], [ACCESS_UAV, 0x800]), entry(b, [3, 29], [ACCESS_UAV, 0x400])]);
    copy_resource(list, b, a);
    moves(list, &[entry(a, [28, 27], [0x800, ACCESS_READ]), entry(b, [29, 25], [0x400, ACCESS_READ])]);
    assert!(on_compute(list), "nothing of it needs a graphics queue");
    run(list, "layouts of the compute queue and a copy");

    let list = compute_list();
    moves(list, &[entry(b, [1, 2], [ACCESS_READ, 0x8])]);
    assert!(!on_compute(list), "a target's layout needs a graphics queue");
    moves(list, &[entry(b, [2, 6], [0x8, ACCESS_READ])]);
    wait_value64(list, (&raw const MET) as u64, ALWAYS, 0, 0);
    assert!(cut_list(list) && on_compute(list), "the part after a wait is a compute list again");
    moves(list, &[entry(b, [6, 3], [ACCESS_READ, ACCESS_UAV])]);
    run(list, "a target's layout in the middle");

    for format in [R32_TYPELESS, R32G8X24_TYPELESS] {
        let depth = texture(format, DEPTH | UNORDERED, 0);
        let list = compute_list();
        moves(list, &[entry(depth, [0, 3], [ACCESS_COMMON, ACCESS_UAV])]);
        moves(list, &[entry(depth, [3, 0], [ACCESS_UAV, ACCESS_COMMON])]);
        run(list, "a depth texture written by a compute shader");
        let list = compute_list();
        moves(list, &[entry(depth, [0, 19], [ACCESS_COMMON, ACCESS_READ])]);
        assert!(!on_compute(list), "the graphics queue's read layout needs it");
        run(list, "a depth texture for the graphics queue");
        let list = compute_list();
        moves(list, &[entry(depth, [19, 3], [ACCESS_READ, ACCESS_UAV])]);
        moves(list, &[entry(depth, [3, 19], [ACCESS_UAV, ACCESS_READ])]);
        run(list, "a depth texture out of and back to the graphics queue");
    }

    let list = compute_list();
    let (view, rect) = ([0.0f32, 0.0, 64.0, 64.0, 0.0, 1.0], RECT { left: 0, top: 0, right: 64, bottom: 64 });
    state::topology(list, 4);
    state::viewports(list, 1, (&raw const view).cast());
    state::scissors(list, 1, &rect);
    state::blend_factor(list, &[1.0; 4]);
    state::stencil_ref(list, 1);
    state::depth_bounds(list, 0.0, 0.5);
    state::targets(list, 0, std::ptr::null(), 0, std::ptr::null());
    wait_value64(list, (&raw const MET) as u64, ALWAYS, 0, 0);
    moves(list, &[entry(b, [3, 2], [ACCESS_UAV, 0x8])]);
    moves(list, &[entry(b, [2, 6], [0x8, ACCESS_READ])]);
    run(list, "states of draws set on a compute list");

    let list = compute_list();
    let state = |resource: This, from: u64, to: u64| Barrier { kind: 0, flags: 0, first: resource, second: from << 32 | 0xFFFF_FFFF, last: to };
    barrier(list, 2, [state(a, 0xC0, 0x8), state(b, 0x40, 0x8)].as_ptr());
    barrier(list, 1, &UAV_BARRIER);
    assert!(on_compute(list));
    barrier(list, 1, &state(b, 0x8, 0x4));
    assert!(!on_compute(list));
    barrier(list, 1, &state(b, 0x4, 0x8));
    run(list, "barriers of states");

    let list = compute_list();
    sync_wait(list, 0, 0, 0, 0);
    dispatch_x(list, 0, 0, 0, 0);
    run(list, "a list that waits for earlier work");
    queues_that_wait_for_each_other();
}

const TWO_QUEUES: [&str; 3] = ["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_QUEUE_WAIT_GPU"];

fn lists_that_announce_a_layout_their_texture_is_not_in() -> Vec<(&'static str, Vec<String>)> {
    const ACCESS_DEPTH: u32 = 0x20;
    let depth = texture(R32G8X24_TYPELESS, DEPTH, 0);
    let colour = texture(R32_UINT, UNORDERED, 0);
    let slices = texture_of([64, 64, 2], R32_UINT, UNORDERED, 0);
    let second = |entry: TextureEntry| TextureEntry { sub: [0, 1, 1, 1, 0, 1], ..entry };
    let mut told = Vec::new();
    let mut send = |queue: usize, what: &'static str, calls: &[&[TextureEntry]]| {
        let list = list_of(if queue == COMPUTE { COMPUTE_KIND } else { GRAPHICS_KIND });
        calls.iter().for_each(|entries| moves(list, entries));
        told.push((what, said_of(sent(list, queue, what), what)));
    };
    let to_read = |resource: This| entry(resource, [3, 6], [ACCESS_UAV, ACCESS_READ]);
    let to_write = |resource: This| entry(resource, [6, 3], [ACCESS_READ, ACCESS_UAV]);
    let kept = entry(depth, [4, 19], [ACCESS_DEPTH, ACCESS_READ]);
    let lent = entry(depth, [19, 6], [ACCESS_READ, ACCESS_READ]);
    let [taken_back, drawn] = [6, 19].map(|from| entry(depth, [from, 4], [ACCESS_READ, ACCESS_DEPTH]));
    send(
        GRAPHICS,
        "right: the textures are made ready",
        &[
            &[entry(depth, [0, 4], [ACCESS_COMMON, ACCESS_DEPTH]), entry(colour, [0, 3], [ACCESS_COMMON, ACCESS_UAV])],
            &[kept, entry(slices, [0, 6], [ACCESS_COMMON, ACCESS_READ])],
        ],
    );
    send(COMPUTE, "right: the other queue writes a slice", &[&[second(to_write(slices))]]);
    send(GRAPHICS, "wrong: the depth taken back from the other queue, lent to it by no barrier", &[&[taken_back], &[kept]]);
    send(GRAPHICS, "right: the depth is lent by a barrier", &[&[lent]]);
    send(GRAPHICS, "wrong: the depth as before it was lent", &[&[drawn], &[kept]]);
    send(GRAPHICS, "wrong: a texture still written as one read", &[&[to_write(colour)]]);
    send(COMPUTE, "wrong: a texture still written as one read, on the other queue", &[&[to_write(colour)], &[to_read(colour)]]);
    send(GRAPHICS, "wrong: all slices as the one left alone", &[&[to_write(slices)], &[to_read(slices)]]);
    send(GRAPHICS, "wrong: the depth lent and drawn on in one list", &[&[lent], &[drawn], &[kept]]);
    send(GRAPHICS, "right: the depth goes on from there", &[&[drawn], &[kept]]);
    told
}

#[test]
fn a_texture_is_taken_to_the_layout_a_list_announces_ahead_of_the_list() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_texture_is_taken_to_the_layout_a_list_announces_ahead_of_the_list", true);
    }
    host_that_says_what_is_wrong(&TWO_QUEUES);
    for (what, said) in lists_that_announce_a_layout_their_texture_is_not_in() {
        assert!(said.is_empty(), "{what}:\n{}", said.join("\n"));
    }
}

#[test]
fn a_list_that_announces_a_layout_its_texture_is_not_in_is_wrong_without_it() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_list_that_announces_a_layout_its_texture_is_not_in_is_wrong_without_it", true);
    }
    unsafe { std::env::set_var("COROQ_ANNOUNCED_LAYOUTS", "0") };
    let host = host_that_says_what_is_wrong(&TWO_QUEUES);
    let checked = host.device.cast::<ID3D12InfoQueue1>().is_ok();
    for (what, said) in lists_that_announce_a_layout_their_texture_is_not_in() {
        let refused = said.iter().any(|line| line.starts_with("1334 "));
        println!("{what}: {}", if said.is_empty() { "nothing".to_owned() } else { said.join("\n") });
        assert_eq!(refused, checked && what.starts_with("wrong"), "{what}:\n{}", said.join("\n"));
        assert!(refused || said.is_empty(), "{what}:\n{}", said.join("\n"));
    }
}

#[test]
fn the_marks_of_two_queues_that_work_at_once_are_apart() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_marks_of_two_queues_that_work_at_once_are_apart", true);
    }
    let [debug, compute, card] = TWO_QUEUES;
    host_that_says_what_is_wrong(&[debug, compute, card, "COROQ_GPU_MARKERS"]);
    assert!(crate::diag::gpu_markers::on());
    let copies = [GRAPHICS, COMPUTE].map(|queue| {
        let [from, to] = [7, 8].map(|layout| {
            let made = texture_of([2048, 2048, 1], R32_UINT, 0, 0);
            let list = list_of(if queue == COMPUTE { COMPUTE_KIND } else { GRAPHICS_KIND });
            moves(list, &[entry(made, [0, layout], [ACCESS_COMMON, if layout == 7 { 0x800 } else { 0x400 }])]);
            landed(sent(list, queue, "a texture made ready"), "a texture made ready");
            made
        });
        (queue, from, to)
    });
    for round in 0..12 {
        let mut last = 0;
        for (queue, from, to) in copies {
            let list = list_of(if queue == COMPUTE { COMPUTE_KIND } else { GRAPHICS_KIND });
            copy_resource(list, to, from);
            last = sent(list, queue, "a copy");
        }
        landed(last, &format!("copies on both queues, round {round}"));
    }
    let told = crate::diag::gpu_markers::report().expect("the marks are on");
    assert!(told.contains("every pass the card entered also left") && !told.contains("never began"), "{told}");
}

#[test]
fn what_the_processor_reads_is_copied_into_one_buffer_once_a_change_of_mode_makes_it_again() {
    use crate::memory::copy_back::buffers::{Case, made_again, texture_buffer};
    const NAME: &str = "what_the_processor_reads_is_copied_into_one_buffer_once_a_change_of_mode_makes_it_again";
    const TEXELS: usize = 256 * 128;
    const BYTES: usize = size_of::<u32>() * TEXELS;
    const COMMON: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    let card = Card::new(host);
    let source = texture(R32_UINT, UNORDERED, 0);
    let from = resource::host_side(source).expect("a host texture").0;
    let let_go = |resource: This| {
        let release: extern "system" fn(This) -> u32 = unsafe { std::mem::transmute((*resource).table().add(2).read()) };
        assert_eq!(release(resource), 0);
    };
    let read_back = |textures: [This; 3], word: u32| {
        let at = textures.map(|resource| texture_buffer(resource as usize, Case::WaterTarget).expect("a buffer"));
        for (n, &resource) in textures.iter().enumerate() {
            card.filled_in(host, (&from.texture, 0), COMMON, word + n as u32);
            let list = list_of(0);
            moves(list, &[entry(source, [0, 7], [ACCESS_COMMON, 0x800]), entry(resource, [0, 8], [ACCESS_COMMON, 0x400])]);
            copy_resource(list, resource, source);
            moves(list, &[entry(source, [7, 0], [0x800, ACCESS_COMMON]), entry(resource, [8, 0], [0x400, ACCESS_COMMON])]);
            landed(sent(list, GRAPHICS, "a texture the processor reads"), "a texture the processor reads");
        }
        for (n, &at) in at.iter().enumerate() {
            let texels = unsafe { std::slice::from_raw_parts(at as *const u32, TEXELS) };
            assert!(texels.iter().all(|&texel| texel == word + n as u32), "texture {n} of {word:#x}");
        }
        at
    };
    let new = || [(); 3].map(|()| texture(R32_UINT, UNORDERED, 0));

    let former = new();
    read_back(former, 0x1111_1110);
    made_again();
    former.into_iter().for_each(let_go);
    let next = new();
    let at = read_back(next, 0x2222_2220);
    assert_eq!([at[1] - at[0], at[2] - at[1]], [BYTES; 2], "side by side");
    let one_more = texture_buffer(source as usize, Case::ReadMap).expect("one that was not there before");
    assert!(!(at[0]..at[0] + 3 * BYTES).contains(&one_more));
    made_again();
    next.into_iter().for_each(let_go);
    let again = read_back(new(), 0x3333_3330);
    assert_eq!([again[1] - again[0], again[2] - again[1]], [BYTES; 2], "at the next change too");
}

#[test]
fn a_twin_holds_pages_only_around_the_title_writing_through_it() {
    use crate::textures::resource::twin_pages::give_back;
    const LAMP: [u16; 3] = [512, 256, 6];
    const TILE: u64 = 64 << 10;
    const LAMPS: u64 = 24 * TILE;
    const OTHERS: u64 = 2 * TILE;
    const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_twin_holds_pages_only_around_the_title_writing_through_it", true);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_TWIN_PAGES"]);
    let card = Card::new(host);
    let held = || crate::memory::sparse::held(crate::memory::sparse::Class::DepthTwins)[0];
    let taken_in = |depth: This, side: u32, layout: [u32; 2], what: &str| {
        let list = compute_list();
        let access = layout.map(|layout| match layout {
            3 => ACCESS_UAV,
            UNDEFINED => ACCESS_NONE,
            _ => ACCESS_COMMON,
        });
        moves(list, &[TextureEntry { flags: 0, sub: [side, 0, 0, 0, 0, 0], ..entry(depth, layout, access) }]);
        run(list, what);
    };
    let taken = |depth: This, layout: [u32; 2], what: &str| taken_in(depth, u32::MAX, layout, what);
    let long_after = |what: &str| {
        give_back(u64::MAX);
        std::thread::sleep(Duration::from_millis(2_200));
        run(compute_list(), what);
    };
    let lamp = texture_of(LAMP, R16_TYPELESS, DEPTH | UNORDERED, 0);
    let other = texture(R32_TYPELESS, DEPTH | UNORDERED, 0);
    let sides = |depth: This| {
        let (copy, twin) = resource::host_side(depth).expect("a host texture");
        let twin = twin.expect("a twin");
        assert!(twin.pages().is_some() && twin.bytes() == 0, "no memory of its own");
        [copy.texture.clone(), twin.colour.texture.clone()]
    };
    let [[lamp_depth, lamp_twin], [other_depth, other_twin]] = [lamp, other].map(sides);
    assert_eq!(held(), 0, "nothing before the title writes through one");
    let side = |n: u32| 0x1111_1111 * (n + 1);
    let holds_the_sides = |texture: &ID3D12Resource, state| {
        (0..6).all(|n| every_word(&card.read_in(host, (texture, n), state), side(n)))
    };

    taken(lamp, [0, 3], "into unordered access");
    assert_eq!(held(), LAMPS);
    (0..6).for_each(|n| card.filled_in(host, (&lamp_twin, n), WRITTEN, side(n)));
    long_after("a texture left in unordered access");
    assert_eq!(held(), LAMPS, "for as long as the title may write");
    taken(other, [0, 3], "another into unordered access");
    assert_eq!(held(), LAMPS + OTHERS);
    card.filled_in(host, (&other_twin, 0), WRITTEN, 0x3f00_0000);
    assert!(holds_the_sides(&lamp_twin, WRITTEN), "pages of its own");

    taken(lamp, [3, 0], "out of unordered access");
    taken(other, [3, 0], "the other out of unordered access");
    assert_eq!(held(), LAMPS + OTHERS, "the title may go on with them");
    long_after("textures out of use");
    assert_eq!(held(), 0);
    assert!(holds_the_sides(&lamp_depth, D3D12_RESOURCE_STATE_COMMON));
    assert!(every_word(&card.read_in(host, (&other_depth, 0), D3D12_RESOURCE_STATE_COMMON), 0x3f00_0000));

    taken(other, [0, 3], "the other again, in the first one's place");
    taken(lamp, [0, 3], "the first again");
    assert_eq!(held(), LAMPS + OTHERS);
    assert!(holds_the_sides(&lamp_twin, WRITTEN), "brought back from the depth texture");
    assert!(every_word(&card.read_in(host, (&other_twin, 0), WRITTEN), 0x3f00_0000), "brought back from the depth texture");

    taken(lamp, [3, 0], "out of unordered access again");
    taken(other, [3, 0], "the other out of unordered access again");
    long_after("textures out of use again");
    assert_eq!(held(), 0);
    taken(other, [UNDEFINED, 3], "the other from UNDEFINED, in the first one's place");
    for n in [4, 0, 1, 2, 3, 5] {
        taken_in(lamp, n, [UNDEFINED, 3], "the first from UNDEFINED, side by side");
    }
    assert!(holds_the_sides(&lamp_twin, WRITTEN), "what the depth texture held, though the title says nothing of it");
    card.filled_in(host, (&lamp_twin, 2), WRITTEN, 0x7777_7777);
    taken(lamp, [3, 0], "out of unordered access with one side written");
    for n in 0..6 {
        let value = if n == 2 { 0x7777_7777 } else { side(n) };
        assert!(every_word(&card.read_in(host, (&lamp_depth, n), D3D12_RESOURCE_STATE_COMMON), value), "side {n}");
    }
    println!("{}", crate::textures::resource::twin_pages::text());
}

#[test]
fn twins_give_their_pages_back_a_few_at_each_submission() {
    use crate::memory::sparse::{Class, held};
    const NAME: &str = "twins_give_their_pages_back_a_few_at_each_submission";
    const LAMPS: u64 = 20;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_TWIN_PAGES"]);
    let lamps: Vec<This> = (0..LAMPS).map(|_| texture(R32_TYPELESS, DEPTH | UNORDERED, 0)).collect();
    let taken = |layout: [u32; 2], what: &str| {
        let access = layout.map(|layout| if layout == WRITTEN { ACCESS_UAV } else { ACCESS_COMMON });
        let list = compute_list();
        moves(list, &lamps.iter().map(|&lamp| entry(lamp, layout, access)).collect::<Vec<_>>());
        run(list, what);
    };
    taken([0, WRITTEN], "every lamp into unordered access");
    taken([WRITTEN, 0], "and out of it");
    let one = held(Class::DepthTwins)[0] / LAMPS;
    assert!(one > 0);
    crate::textures::resource::twin_pages::give_back(u64::MAX);
    std::thread::sleep(Duration::from_millis(2_200));
    let left = [(); 4].map(|()| {
        run(compute_list(), "a submission of its own");
        held(Class::DepthTwins)[0] / one
    });
    assert_eq!(left, [12, 4, 0, 0]);
}

const SHARED_PAGES: [&str; 6] = [
    "COROQ_D3D12_DEBUG",
    "COROQ_ASYNC_COMPUTE",
    "COROQ_ALIAS_SHARE",
    "COROQ_ALIAS_TILES",
    "COROQ_ALIAS_COMMON_BYTES",
    "COROQ_ALIAS_KEEPERS_SHARE",
];
const READ: u32 = 6;
const WRITTEN: u32 = 3;
const DRAWN: u32 = 2;

fn of_the_pool(resource: This, layout: [u32; 2], discarded: bool) -> TextureEntry {
    let access = layout.map(|layout| match layout {
        WRITTEN => ACCESS_UAV,
        DRAWN => 0x8,
        READ => ACCESS_READ,
        _ => ACCESS_NONE,
    });
    let mut entry = TextureEntry { flags: u32::from(discarded), ..entry(resource, layout, access) };
    for side in [0, 1].into_iter().filter(|&side| layout[side] == UNDEFINED) {
        entry.sync[side] = SYNC_ALL;
    }
    entry
}

fn at_the_ends(mut entry: TextureEntry, [first, last]: [bool; 2]) -> TextureEntry {
    for (side, _) in [first, last].into_iter().enumerate().filter(|&(side, end)| end && entry.layout[side] == UNDEFINED) {
        entry.sync[side] = 0;
    }
    entry
}

#[test]
fn a_texture_the_title_goes_on_with_keeps_its_contents_on_shared_pages_until_another_is_written_over_it() {
    const NAME: &str = "a_texture_the_title_goes_on_with_keeps_its_contents_on_shared_pages_until_another_is_written_over_it";
    const MB: usize = 1 << 20;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let host = host_that_says_what_is_wrong(&SHARED_PAGES);
    let card = Card::new(host);
    let base = one_memory_at_two_addresses();
    let kept = colour_at(base, 1024, 1024);
    let over = target_at(base + HALF, 2048, 1024);
    let beside = target_at(base + 8 * MB, 1024, 512);
    let torn = colour_at(base + 16 * MB, 1024, 1024);
    let across = colour_at(base + HALF + 18 * MB, 1024, 1024);
    let used = |resource: This| if [over, beside].contains(&resource) { DRAWN } else { WRITTEN };
    let from_undefined = |resource: This, layout: u32| of_the_pool(resource, [UNDEFINED, layout], false);
    let discarded = |resource: This| of_the_pool(resource, [UNDEFINED, used(resource)], true);
    let let_go = |resource: This| of_the_pool(resource, [used(resource), UNDEFINED], false);
    let said = |entries: &[TextureEntry], what: &str| {
        let drawn = entries.iter().any(|entry| entry.layout.contains(&DRAWN));
        let (kind, queue) = if drawn { (0, GRAPHICS) } else { (COMPUTE_KIND, COMPUTE) };
        let list = list_of(kind);
        for (at, entry) in entries.iter().enumerate() {
            let alone = |others: &[TextureEntry]| others.iter().all(|other| other.resource != entry.resource);
            moves(list, &[at_the_ends(*entry, [alone(&entries[..at]), alone(&entries[at + 1..])])]);
        }
        landed(sent(list, queue, what), what);
    };
    let copy = |resource: This| resource::host_side(resource).expect("a host texture").0;
    let layout = |resource: This| {
        if used(resource) == DRAWN { D3D12_BARRIER_LAYOUT_RENDER_TARGET } else { D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS }
    };
    let holds =
        |resource: This, word: u32| every_word(&card.read_in(host, (&copy(resource).texture, 0), layout(resource)), word);
    let filled = |resource: This, word: u32| card.filled_in(host, (&copy(resource).texture, 0), layout(resource), word);
    let lost = |resource: This| copy(resource).layouts() == [(crate::submission::barriers::WHOLE, UNDEFINED)];

    said(&[from_undefined(kept, READ), from_undefined(torn, READ)], "two textures read before they are written");
    said(&[discarded(over), discarded(beside), discarded(across)], "three others written");
    assert!([over, beside].map(copy).iter().all(|other| other.shared() && other.seat().is_some() && !other.keeper()));
    assert!(copy(kept).keeps_on_shared_pages() && copy(kept).shared());
    let of_their_own = |resource: This| copy(resource).keeper() && !copy(resource).shared();
    assert!([torn, across].into_iter().all(of_their_own), "two that lie over each other in part");

    said(&[let_go(over)], "the one over it let go of");
    said(&[of_the_pool(kept, [READ, WRITTEN], false), let_go(kept)], "let go of, though written over while in use");
    assert!(lost(kept));
    said(&[from_undefined(kept, WRITTEN)], "gone on with");
    filled(kept, 0x1111_1111);
    said(&[let_go(kept)], "let go of");
    filled(beside, 0x3333_3333);
    said(&[let_go(beside), discarded(beside)], "one beside it written again");
    assert!(!lost(kept));
    said(&[from_undefined(kept, WRITTEN)], "gone on with again");
    assert!(holds(kept, 0x1111_1111), "what it held");
    said(&[let_go(kept), discarded(kept)], "gone on with though discarded");
    assert!(holds(kept, 0x1111_1111), "what it held, as a texture with memory of its own");

    said(&[let_go(kept)], "let go of again");
    said(&[discarded(over)], "the one over it written");
    assert!(lost(kept));
    filled(over, 0x2222_2222);
    said(&[let_go(over)], "the one over it let go of again");
    said(&[from_undefined(kept, WRITTEN)], "gone on with once lost");
    assert!(!lost(kept) && holds(kept, 0x2222_2222), "the same pages");

    filled(kept, 0x1111_1111);
    said(&[let_go(kept), discarded(over), let_go(over), discarded(kept)], "lost and gone on with in one list");
    assert!(holds(kept, 0), "given zeros as the others that share are");
    let line = crate::memory::alias_pool::rules::line();
    let ours = line.split("; ").find(|part| part.contains("COROQ_ALIAS_KEEPERS_SHARE")).unwrap_or_else(|| panic!("{line}"));
    assert_eq!(
        ours,
        "1 more on the shared pages and not kept out (4 MB, COROQ_ALIAS_KEEPERS_SHARE), which the title took from UNDEFINED \
         2 times with what they held, 1 times once another was written over them in the same list and 3 times in an earlier \
         one (0 of these with the discard)"
    );
}

#[test]
fn a_texture_an_earlier_list_of_its_submission_used_is_taken_in_a_call_of_its_own() {
    use crate::host::compute_queue::tally::calls_and_signals;
    const NAME: &str = "a_texture_an_earlier_list_of_its_submission_used_is_taken_in_a_call_of_its_own";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::remove_var("COROQ_CARD_TIMES") };
    let host = host_that_says_what_is_wrong(&[&SHARED_PAGES[..], &["COROQ_KEEP_TITLE_SCOPE"]].concat());
    let base = one_memory_at_two_addresses();
    let [often, once] = [0, 4 << 20].map(|at| colour_at(base + at, 1024, 1024));
    let _over_both = target_at(base + HALF, 2048, 1024);
    let taken = |texture: This, layout: u32| {
        let used = [[UNDEFINED, layout], [layout, UNDEFINED]].map(|layout| of_the_pool(texture, layout, false));
        [at_the_ends(used[0], [true, false]), at_the_ends(used[1], [false, true])]
    };
    let list_with = |entries: &[TextureEntry]| {
        let list = compute_list();
        entries.iter().for_each(|entry| moves(list, &[*entry]));
        list
    };
    run(list_with(&[taken(often, READ), taken(once, READ)].concat()), "read before they are written");
    let kept = |texture: This| resource::host_side(texture).is_some_and(|(copy, _)| copy.keeps_on_shared_pages());
    assert!(kept(often) && kept(once));
    let mut calls = Vec::new();
    for round in 0..4 {
        let what = format!("round {round}");
        let first = if round == 2 { &[often, once][..] } else { &[often] };
        let first = list_with(&first.iter().flat_map(|&texture| taken(texture, WRITTEN)).collect::<Vec<_>>());
        let second = list_with(&[taken(often, WRITTEN), taken(once, WRITTEN)].concat());
        assert_eq!([first, second].map(|list| close(list)), [S_OK; 2]);
        let before = calls_and_signals(COMPUTE)[0];
        let (lists, order) = detach(&[first, second]);
        host.execute_late(lists, order, COMPUTE, [0; 2]);
        landed(crate::host::started(), &what);
        calls.push(calls_and_signals(COMPUTE)[0] - before);
    }
    assert_eq!(calls, [2, 1, 2, 1], "a call of its own the first time each is taken again, then the wait for all earlier work");
}

#[test]
fn a_pool_laid_out_again_for_another_size_takes_its_pages_again_with_nothing_wrong() {
    const NAME: &str = "a_pool_laid_out_again_for_another_size_takes_its_pages_again_with_nothing_wrong";
    const MB: usize = 1 << 20;
    const SIZES: [(u64, u32); 7] = [(1024, 1024), (1664, 896), (1712, 960), (1280, 640), (1280, 720), (896, 512), (1024, 1024)];
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let release = |object: This| {
        let methods = unsafe { *object.cast::<*const *const ()>() };
        let release = unsafe { std::mem::transmute::<*const (), extern "system" fn(This) -> u32>(*methods.add(2)) };
        release(object);
    };
    let host = host_that_says_what_is_wrong(&SHARED_PAGES);
    let card = Card::new(host);
    let base = one_memory_at_two_addresses();
    let mut ways = [0; 2];
    for (round, (width, height)) in SIZES.into_iter().enumerate() {
        if round > 0 {
            crate::memory::regions::reserved(base, 2 * HALF - (64 << 10), 0x2040_2000, 0x23, 0x2404, false);
        }
        let kept = colour_at(base, width, height);
        let over = target_at(base + HALF, 2 * width, height);
        let beside = target_at(base + 16 * MB, width, height);
        let used = |resource: This| if resource == kept { WRITTEN } else { DRAWN };
        let from_undefined = |resource: This, layout: u32| of_the_pool(resource, [UNDEFINED, layout], false);
        let discarded = |resource: This| of_the_pool(resource, [UNDEFINED, used(resource)], true);
        let let_go = |resource: This| of_the_pool(resource, [used(resource), UNDEFINED], false);
        let said = |entries: &[TextureEntry], what: &str| {
            let drawn = entries.iter().any(|entry| entry.layout.contains(&DRAWN));
            let (kind, queue) = if drawn { (0, GRAPHICS) } else { (COMPUTE_KIND, COMPUTE) };
            let list = list_of(kind);
            entries.iter().for_each(|entry| moves(list, &[at_the_ends(*entry, [true; 2])]));
            let what = format!("{width}x{height}, {what}");
            landed(sent(list, queue, &what), &what);
        };
        let copy = |resource: This| resource::host_side(resource).expect("a host texture").0;
        let layout = |resource: This| {
            if used(resource) == DRAWN { D3D12_BARRIER_LAYOUT_RENDER_TARGET } else { D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS }
        };
        said(&[from_undefined(kept, READ)], "read before it is written");
        said(&[discarded(over), discarded(beside)], "two others written");
        let mapped = |resource: This| {
            unsafe { copy(resource).texture.GetDesc() }.Layout == D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE
        };
        let placed = |resource: This| {
            let desc = D3D12_RESOURCE_DESC { Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN, ..unsafe { copy(resource).texture.GetDesc() } };
            unsafe { host.device.GetResourceAllocationInfo(0, &[desc]) }.SizeInBytes >> 16
        };
        let in_pages = |width: u64| width.div_ceil(128) * u64::from(height.div_ceil(128));
        let [least, pages] = [placed(over) + placed(beside), in_pages(2 * width) + in_pages(width)];
        let paged = mapped(kept);
        println!("{width}x{height}: {least} units of 64 KB in blocks at the least, {pages} in pages: in pages {paged}");
        assert_eq!([over, beside].map(mapped), [paged; 2], "{width}x{height}: all of them in pages, or none");
        assert!(paged || pages > least, "{width}x{height}: in blocks where pages take no more");
        assert_eq!([kept, over, beside].map(|one| copy(one).shared()), [paged, true, true], "{width}x{height}");
        ways[usize::from(paged)] += 1;
        for (resource, word) in [(over, 0x2222_2222), (beside, 0x3333_3333)] {
            card.filled_in(host, (&copy(resource).texture, 0), layout(resource), word);
        }
        said(&[let_go(over)], "the one over it let go of");
        said(&[of_the_pool(kept, [READ, UNDEFINED], false)], "let go of");
        said(&[from_undefined(kept, WRITTEN)], "gone on with");
        card.filled_in(host, (&copy(kept).texture, 0), layout(kept), 0x1111_1111);
        assert!(every_word(&card.read_in(host, (&copy(beside).texture, 0), layout(beside)), 0x3333_3333), "no other page");
        said(&[let_go(kept), let_go(beside)], "let go of at the end");
        [kept, over, beside].into_iter().for_each(release);
    }
    assert!(ways[0] > 0 && ways[1] > 1, "{ways:?} sizes in blocks and in pages");
    let said = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    assert!(said.is_empty(), "{}", said.join("\n"));
}

#[test]
fn the_pools_textures_and_the_twins_are_mapped_in_turn_ahead_of_the_lists_that_use_them() {
    const NAME: &str = "the_pools_textures_and_the_twins_are_mapped_in_turn_ahead_of_the_lists_that_use_them";
    const MB: usize = 1 << 20;
    const ROUNDS: usize = 8;
    const LAMPS: usize = 4;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::remove_var("COROQ_CARD_TIMES") };
    let host = host_that_says_what_is_wrong(&[&SHARED_PAGES[..], &["COROQ_TWIN_PAGES"]].concat());
    let card = Card::new(host);
    let base = one_memory_at_two_addresses();
    let members: Vec<usize> = (0..3 * ROUNDS).map(|n| colour_at(base + n * 2 * MB, 512, 1024) as usize).collect();
    let lamps: Vec<usize> =
        (0..ROUNDS * LAMPS).map(|_| texture(R32_TYPELESS, DEPTH | UNORDERED, 0) as usize).collect();
    let side = |object: usize| resource::host_side(object as This).expect("a host texture");
    let word = |n: usize| 0x0101_0101 * (n as u32 + 1);
    let unordered = D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS;
    host.makes_each_call_late(500);
    for round in 0..ROUNDS {
        let of_the_round = &members[3 * round..][..3];
        let lamps = &lamps[LAMPS * round..][..LAMPS];
        std::thread::scope(|threads| {
            threads.spawn(|| {
                let of_its_own = side(of_the_round[2]).0.texture.clone();
                Card::new(host).filled_in(host, (&of_its_own, 0), D3D12_RESOURCE_STATE_COMMON, word(3 * round + 2));
            });
            let list = list_of(GRAPHICS_KIND);
            moves(list, &lamps.iter().map(|&lamp| entry(lamp as This, [0, WRITTEN], [ACCESS_COMMON, ACCESS_UAV])).collect::<Vec<_>>());
            for &member in &of_the_round[..2] {
                moves(list, &[at_the_ends(of_the_pool(member as This, [UNDEFINED, WRITTEN], true), [true, false])]);
            }
            let what = format!("round {round}");
            landed(sent(list, GRAPHICS, &what), &what);
        });
        for n in [3 * round, 3 * round + 1] {
            card.filled_in(host, (&side(members[n]).0.texture, 0), unordered, word(n));
        }
        for &lamp in lamps {
            let twin = side(lamp).1.expect("a twin").colour.texture.clone();
            card.filled_in(host, (&twin, 0), D3D12_RESOURCE_STATE_UNORDERED_ACCESS, 0x3f00_0000);
        }
    }
    host.makes_each_call_late(0);
    for (n, &member) in members.iter().enumerate() {
        let (copy, _) = side(member);
        let mapped = unsafe { copy.texture.GetDesc() }.Layout == D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE;
        assert!(copy.shared() && mapped, "member {n}");
        let holds = if n % 3 == 2 {
            card.read_in(host, (&copy.texture, 0), D3D12_RESOURCE_STATE_COMMON)
        } else {
            card.read_in(host, (&copy.texture, 0), unordered)
        };
        assert!(every_word(&holds, word(n)), "member {n}");
    }
    let said = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    assert!(said.is_empty(), "{}", said.join("\n"));
    assert_eq!(host.mapped_from(), [Some("coroq-card-calls".to_owned())]);
    let told = crate::host::queue_trail::report().expect("the trail of the queues");
    let [twins, pool] = ["map on the graphics queue", "map the shared pool's textures on the graphics queue"]
        .map(|what| told.matches(what).count());
    assert!(twins >= ROUNDS && pool >= ROUNDS, "{told}");
}

#[test]
fn a_texture_the_title_goes_on_with_is_followed_in_the_order_the_lists_are_sent_in() {
    const NAME: &str = "a_texture_the_title_goes_on_with_is_followed_in_the_order_the_lists_are_sent_in";
    const MB: usize = 1 << 20;
    const ROUNDS: usize = 40;
    const COVERED: [&[usize]; 5] = [&[], &[], &[0, 1], &[4], &[3]];
    const KEPT: [usize; 4] = [0, 1, 3, 4];
    const TARGET_OVER_TWO: usize = 2;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    host_that_says_what_is_wrong(&SHARED_PAGES);
    let base = one_memory_at_two_addresses();
    let members = [
        colour_at(base, 1024, 1024),
        colour_at(base + 4 * MB, 1024, 1024),
        target_at(base + HALF, 2048, 1024),
        colour_at(base + 8 * MB, 1024, 1024),
        colour_at(base + HALF + 8 * MB, 1024, 1024),
    ];
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut roll = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 33) as usize % n
    };
    let mut alive = [false; 5];
    let mut replay = |said: &[(usize, bool, bool)]| {
        let mut took = [0u64; 2];
        for &(member, taken, written) in said {
            if taken && member != TARGET_OVER_TWO {
                took[usize::from(!alive[member])] += 1;
                alive[member] = true;
            }
            if written {
                COVERED[member].iter().for_each(|&under| alive[under] = false);
            }
        }
        took
    };
    let first = compute_list();
    for member in KEPT.map(|at| members[at]) {
        let both = [[UNDEFINED, READ], [READ, UNDEFINED]].map(|layout| at_the_ends(of_the_pool(member, layout, false), [true; 2]));
        moves(first, &both);
    }
    run(first, "the kept ones made");
    assert!(KEPT.iter().all(|&at| resource::host_side(members[at]).is_some_and(|(copy, _)| copy.keeps_on_shared_pages())));
    let mut wanted = replay(&KEPT.map(|at| (at, true, false)));
    for round in 0..ROUNDS {
        let mut lists: Vec<(This, usize, Vec<(usize, bool, bool)>, [u32; 5])> = (0..1 + roll(4))
            .map(|_| if roll(2) == 0 { (compute_list(), COMPUTE) } else { (list_of(0), GRAPHICS) })
            .map(|(list, queue)| (list, queue, Vec::new(), [UNDEFINED; 5]))
            .collect();
        for _ in 0..4 + roll(24) {
            let at = roll(lists.len());
            let (list, queue, said, now) = &mut lists[at];
            let member = if *queue == GRAPHICS { roll(5) } else { KEPT[roll(4)] };
            let before = now[member];
            let after = match (before, roll(3)) {
                (UNDEFINED, _) if member == TARGET_OVER_TWO => DRAWN,
                (UNDEFINED | WRITTEN, 0) => READ,
                (UNDEFINED | READ, _) => WRITTEN,
                _ => UNDEFINED,
            };
            let discarded = before == UNDEFINED && (after == DRAWN || (after == WRITTEN && roll(4) == 0));
            let first = said.iter().all(|other| other.0 != member);
            moves(*list, &[at_the_ends(of_the_pool(members[member], [before, after], discarded), [first, false])]);
            said.push((member, before == UNDEFINED, matches!(after, WRITTEN | DRAWN)));
            now[member] = after;
        }
        for (list, _, _, now) in &lists {
            for (member, &layout) in members.iter().zip(now).filter(|(_, layout)| **layout != UNDEFINED) {
                moves(*list, &[at_the_ends(of_the_pool(*member, [layout, UNDEFINED], false), [false, true])]);
            }
        }
        while !lists.is_empty() {
            let (list, queue, said, _) = lists.swap_remove(roll(lists.len()));
            let what = format!("round {round}");
            landed(sent(list, queue, &what), &what);
            let took = replay(&said);
            wanted = [0, 1].map(|n| wanted[n] + took[n]);
        }
        assert_eq!(crate::memory::alias_pool::seats::taken(), wanted, "round {round}: with what they held, and without");
    }
    assert!(wanted.iter().all(|&n| n > 50), "{wanted:?}");
}

#[test]
fn the_small_copies_a_title_asks_for_in_a_row_go_to_the_card_behind_one_wait() {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    const NAME: &str = "the_small_copies_a_title_asks_for_in_a_row_go_to_the_card_behind_one_wait";
    const BLOCK: usize = 64 << 10;
    const COPIES: usize = 35;
    const RECORD: usize = 240;
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[("COROQ_CARD_TIMES", "0")]);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    let title = unsafe { VirtualAlloc(std::ptr::null(), 4 * BLOCK, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    assert!(title != 0);
    let (numbers, records) = (title, title + 2 * BLOCK);
    let written: Vec<u64> = (1..=COPIES as u64).map(|n| n * 0x0101_0101_0101_0101).collect();
    unsafe { std::ptr::copy_nonoverlapping(written.as_ptr(), numbers as *mut u64, COPIES) };
    assert!(crate::memory::regions::take(records, BLOCK));

    let list = list_of(GRAPHICS_KIND);
    for n in 0..COPIES {
        copy_memory(list, (records + 16 + n * RECORD) as u64, (numbers + 8 * n) as u64, 8, 0);
    }
    landed(sent(list, GRAPHICS, "the title's copies"), "the title's copies");
    assert_eq!(copy_rows::answered(), [COPIES as u64 - 1, 1, 0], "all of them but the first join its row");

    let held = crate::memory::shadow::find(records as u64, BLOCK as u64).expect("the card's records");
    let read = host.read_back_buffer(crate::memory::host_pools::Pool::ReadBack, BLOCK as u64).expect("a read-back buffer");
    let from = held.offset(records as u64);
    Card::new(host).run(host, |list| unsafe { list.CopyBufferRegion(&read, 0, &held.buffer, from, BLOCK as u64) });
    let mut data = std::ptr::null_mut();
    unsafe { read.Map(0, None, Some(&mut data)) }.expect("the bytes read");
    let there = |n: usize| unsafe { data.cast::<u8>().add(16 + n * RECORD).cast::<u64>().read_unaligned() };
    assert_eq!((0..COPIES).map(there).collect::<Vec<_>>(), written, "each number in its own record");
}

#[test]
fn geometry_moves_behind_the_copies_sent_before_it_and_those_sent_after_wait_for_it() {
    use crate::host::{CopyClass, CopyUp};
    use crate::memory::host_pools::Pool;
    use crate::memory::sparse::{Class, Sparse, to_card::tests as back};
    use crate::memory::streamed::card_pieces;
    const NAME: &str = "geometry_moves_behind_the_copies_sent_before_it_and_those_sent_after_wait_for_it";
    const CHUNKS: u64 = 3;
    const HELD: Duration = Duration::from_millis(200);
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::set_var("COROQ_GEOMETRY_WHOLE", "0") };
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_PC_GEOMETRY_BACK"]);
    TILES_MOVE_BEHIND_WAITS.store(true, Relaxed);
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    let chunk = card_pieces::chunk_size();
    let sparse = Sparse::new(CHUNKS * chunk, chunk, D3D12_RESOURCE_STATE_COMMON, Class::Geometry).expect("a reserved buffer");
    let _spans: Vec<_> = (0..CHUNKS).map(|n| back::in_the_pc(&sparse, n * chunk, chunk)).collect();
    let goes_up = |word: u32| {
        let len = CHUNKS * chunk;
        let (from, data) = host.upload_buffer(Pool::Upload, len).expect("an upload buffer");
        unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), len as usize / 4) }.fill(word);
        card_pieces::goes_up(CopyUp { class: CopyClass::Pieces, to: sparse.resource().clone(), from, offset: 0, at: 0, len });
    };

    host.hold_copies(&gate, 1);
    goes_up(0x1111_1111);
    let first = sent(compute_list(), COMPUTE, "copies, then a move");
    let moved = back::brought_back()[0];
    assert!((1..CHUNKS).contains(&moved), "{moved} moved");
    std::thread::sleep(HELD);
    assert_eq!(host.copies_and_moves_done(), [false; 2], "the copy queue held: the move behind its copies waits");
    unsafe { gate.Signal(1) }.expect("the copy queue let go");
    landed(first, "copies, then a move");
    assert_eq!(host.copies_and_moves_done(), [true; 2]);

    host.hold_queue(GRAPHICS, &gate, 2);
    sent(compute_list(), COMPUTE, "a move");
    assert!(back::brought_back()[0] > moved, "the rest moves");
    let moving = host.last_move();
    assert!(host.move_the_copies_wait_for() < moving, "nothing was copied since");
    goes_up(0x2222_2222);
    let last = sent(compute_list(), COMPUTE, "a move, then copies");
    assert_eq!(host.move_the_copies_wait_for(), moving, "the copies wait for the signal behind the last move");
    std::thread::sleep(HELD);
    assert_eq!(host.copies_and_moves_done(), [false; 2], "the graphics queue held: the copies behind its move wait");
    unsafe { gate.Signal(2) }.expect("the graphics queue let go");
    landed(last, "a move, then copies");
    assert_eq!(host.copies_and_moves_done(), [true; 2]);

    let bytes = CHUNKS * chunk;
    let read = host.read_back_buffer(Pool::ReadBack, bytes).expect("a read-back buffer");
    Card::new(host).run(host, |list| unsafe { list.CopyBufferRegion(&read, 0, sparse.resource(), 0, bytes) });
    let mut data = std::ptr::null_mut();
    unsafe { read.Map(0, None, Some(&mut data)) }.expect("the bytes read");
    let read = unsafe { std::slice::from_raw_parts(data.cast::<u32>(), bytes as usize / 4) };
    assert!(read.iter().all(|&word| word == 0x2222_2222), "what was written last");
}

#[test]
fn the_two_queues_that_feed_the_heap_wait_for_one_another_where_the_turn_changes() {
    use crate::host::{CopyClass, CopyLent};
    use crate::memory::host_pools::Pool;
    const NAME: &str = "the_two_queues_that_feed_the_heap_wait_for_one_another_where_the_turn_changes";
    const BYTES: u64 = 1 << 16;
    const HELD: Duration = Duration::from_millis(100);
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE"]);
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    let heap = host.uav_buffer(Pool::Copies, BYTES).expect("a heap");
    let card = Card::new(host);
    let fed = |word: u32, scattered: bool| {
        let (from, data) = host.upload_buffer(Pool::Upload, BYTES).expect("an upload buffer");
        unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), BYTES as usize / 4) }.fill(word);
        host.feeds(&CopyLent { class: CopyClass::Heap, to: &heap, from: &from, offset: 0, at: 0, len: BYTES }, scattered);
        from
    };
    for (turn, scattered) in (1..).zip([true, false, true, false]) {
        let what = format!("turn {turn}, the first by the {} queue", if scattered { "compute" } else { "copy" });
        if scattered {
            host.hold_scatter(&gate, turn);
        } else {
            host.hold_copies(&gate, turn);
        }
        let last = 0x0101_0101 * turn as u32;
        let _sources = [fed(!last, scattered), fed(last, !scattered)];
        let behind_both = sent(compute_list(), COMPUTE, &what);
        std::thread::sleep(HELD);
        assert!(crate::host::finished() < behind_both, "{what}: the title's list went before what feeds it");
        unsafe { gate.Signal(turn) }.expect("the first goes on");
        landed(behind_both, &what);
        let read = host.read_back_buffer(Pool::ReadBack, BYTES).expect("a read-back buffer");
        card.run(host, |list| unsafe { list.CopyBufferRegion(&read, 0, &heap, 0, BYTES) });
        let mut data = std::ptr::null_mut();
        unsafe { read.Map(0, None, Some(&mut data)) }.expect("the bytes read");
        let read = unsafe { std::slice::from_raw_parts(data.cast::<u32>(), BYTES as usize / 4) };
        assert!(read.iter().all(|&word| word == last), "{what}: what was fed last is what stays");
    }
}

struct Written {
    host: &'static crate::host::Host,
    card: Card,
    sparse: std::sync::Arc<crate::memory::sparse::Sparse>,
    title: Vec<u32>,
    seed: u64,
    next: u32,
    moved_at: u64,
}

impl Written {
    fn new(host: &'static crate::host::Host, sparse: std::sync::Arc<crate::memory::sparse::Sparse>) -> Self {
        TILES_MOVE_BEHIND_WAITS.store(true, Relaxed);
        let title = vec![0; sparse.size() as usize / 4];
        Written { host, card: Card::new(host), sparse, title, seed: 0x9e37_79b9_7f4a_7c15, next: 0, moved_at: 0 }
    }

    fn roll(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 33) as usize % n
    }

    fn somewhere(&mut self) -> std::ops::Range<usize> {
        let len = 1 + self.roll(64 << 10);
        let at = self.roll(self.title.len() - len);
        at..at + len
    }

    fn words(&mut self, at: std::ops::Range<usize>) -> ID3D12Resource {
        let bytes = at.len() as u64 * 4;
        let (buffer, data) = self.host.upload_buffer(crate::memory::host_pools::Pool::Upload, bytes).expect("an upload buffer");
        let up = unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), at.len()) };
        for (up, title) in up.iter_mut().zip(&mut self.title[at]) {
            self.next = self.next.wrapping_add(0x9e37_79b9);
            (*up, *title) = (self.next, self.next);
        }
        buffer
    }

    fn goes_up(&mut self, at: std::ops::Range<usize>) {
        use crate::host::{CopyClass, CopyUp};
        let (from, to) = (self.words(at.clone()), self.sparse.resource().clone());
        let (at, len) = (at.start as u64 * 4, at.len() as u64 * 4);
        crate::memory::streamed::card_pieces::goes_up(CopyUp { class: CopyClass::Pieces, to, from, offset: 0, at, len });
    }

    fn round(&mut self, what: &str, moved: impl Fn() -> [u64; 2]) -> u64 {
        crate::submission::frame::pass_for_test(1);
        let ups = self.roll(4);
        for _ in 0..ups {
            let at = self.somewhere();
            self.goes_up(at);
        }
        let (kind, queue) = if self.roll(2) == 0 { (COMPUTE_KIND, COMPUTE) } else { (GRAPHICS_KIND, GRAPHICS) };
        let (before, moving) = (moved(), self.host.last_move());
        let last = sent(list_of(kind), queue, what);
        if moved() != before {
            assert!(self.host.waits_for_every_copy(GRAPHICS), "{what}");
            let (bytes, picture) = (moved()[1] - before[1], crate::submission::frame::current());
            assert!(bytes <= 8 << 20, "{what}: {bytes} bytes moved in one picture");
            let apart = picture - self.moved_at;
            let limited = crate::memory::sparse::gives_way::on() || crate::memory::sparse::by_use::sorts();
            assert!(!limited || apart >= 2, "{what}: {apart} pictures after the last move");
            self.moved_at = picture;
        }
        assert!(ups == 0 || self.host.move_the_copies_wait_for() == moving, "{what}: the copies wait for the last move's signal");
        if self.roll(3) == 0 {
            landed(last, what);
            let at = self.somewhere();
            let from = self.words(at.clone());
            self.card.run(self.host, |list| unsafe {
                list.CopyBufferRegion(self.sparse.resource(), at.start as u64 * 4, &from, 0, at.len() as u64 * 4);
            });
        }
        std::thread::sleep(Duration::from_millis(self.roll(25) as u64));
        last
    }

    fn rounds(&mut self, least: usize, moved: impl Fn() -> [u64; 2], all: u64) {
        let began = Instant::now();
        let mut last = 0;
        for round in 0.. {
            last = self.round(&format!("round {round}"), &moved);
            if round >= least && moved()[0] == all {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(60), "{:?} moved so far, of {all}", moved());
        }
        landed(last, "the last round");
    }

    fn holds_what_was_written(&self, bytes: u64) {
        let read = self.host.read_back_buffer(crate::memory::host_pools::Pool::ReadBack, bytes).expect("a read-back buffer");
        self.card.run(self.host, |list| unsafe { list.CopyBufferRegion(&read, 0, self.sparse.resource(), 0, bytes) });
        let mut data = std::ptr::null_mut();
        unsafe { read.Map(0, None, Some(&mut data)) }.expect("the bytes read");
        let read = unsafe { std::slice::from_raw_parts(data.cast::<u32>(), (bytes / 4) as usize) };
        let wrong = read.iter().zip(&self.title).position(|(read, title)| read != title);
        assert_eq!(wrong, None, "the first word that differs, of {}", read.len());
        let said = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
        assert!(said.is_empty(), "{}", said.join("\n"));
    }
}

#[test]
fn geometry_comes_back_to_the_card_with_its_bytes_while_the_title_goes_on_writing_it() {
    use crate::memory::host_pools::geometry_in_pc;
    use crate::memory::sparse::{Class, Sparse, to_card::tests as back};
    use crate::memory::streamed::card_pieces;
    const NAME: &str = "geometry_comes_back_to_the_card_with_its_bytes_while_the_title_goes_on_writing_it";
    const CHUNKS: u64 = 7;
    const ROUNDS: usize = 60;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::set_var("COROQ_GEOMETRY_WHOLE", "0") };
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_PC_GEOMETRY_BACK"]);
    let chunk = card_pieces::chunk_size();
    let sparse = Sparse::new(CHUNKS * chunk, chunk, D3D12_RESOURCE_STATE_COMMON, Class::Geometry).expect("a reserved buffer");
    let mut spans: Vec<_> = (0..CHUNKS).map(|n| back::in_the_pc(&sparse, n * chunk, chunk)).collect();
    assert_eq!(geometry_in_pc(), CHUNKS * chunk);
    assert_eq!(back::chunks_waiting(), [], "nothing is there before its first mapping");

    let mut written = Written::new(host, sparse.clone());
    written.goes_up(0..written.title.len());
    let first = sent(compute_list(), COMPUTE, "every chunk's first bytes");
    let at_once = back::brought_back()[0] as u32;
    assert!((1..3).contains(&at_once), "{at_once} in the submission their bytes go up in");
    assert!(host.waits_for_every_copy(GRAPHICS), "no chunk moves before the copy queue has written its bytes");
    assert_eq!(back::chunks_waiting()[0], (at_once, 1));
    let _more_used = sparse.span(3 * chunk, 16).expect("a second user of a chunk");
    assert_eq!(back::chunks_waiting()[0], (3, 2), "the most used first");
    drop(spans.pop());
    landed(first, "every chunk's first bytes");

    written.rounds(ROUNDS, back::brought_back, CHUNKS - 1);
    assert_eq!(back::brought_back(), [CHUNKS - 1, (CHUNKS - 1) * chunk], "all but the one nobody uses");
    assert_eq!(back::chunks_waiting(), []);
    written.holds_what_was_written((CHUNKS - 1) * chunk);
}

#[test]
fn geometry_gives_way_and_comes_back_with_its_bytes_while_the_title_goes_on_writing_it() {
    use crate::memory::host_pools::{geometry_in_pc, geometry_on_card};
    use crate::memory::sparse::{Class, Sparse, gives_way::tests as away, to_card::tests as back};
    use crate::memory::streamed::card_pieces;
    const NAME: &str = "geometry_gives_way_and_comes_back_with_its_bytes_while_the_title_goes_on_writing_it";
    const CHUNKS: u64 = 11;
    const ROUNDS: usize = 40;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::set_var("COROQ_GEOMETRY_WHOLE", "0") };
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_TEXTURES_FIRST"]);
    let chunk = card_pieces::chunk_size();
    let made = |chunks: u64| Sparse::new(chunks * chunk, chunk, D3D12_RESOURCE_STATE_COMMON, Class::Geometry).expect("a reserved buffer");
    let sparse = made(CHUNKS);
    let _spans: Vec<_> = (0..CHUNKS).map(|n| sparse.span(n * chunk, chunk).expect("memory of the card")).collect();
    let all = CHUNKS * chunk;
    assert_eq!([geometry_on_card(), geometry_in_pc()], [all, 0]);

    let mut written = Written::new(host, sparse.clone());
    written.goes_up(0..written.title.len());
    landed(sent(compute_list(), COMPUTE, "every chunk's first bytes"), "every chunk's first bytes");
    written.rounds(ROUNDS / 4, away::gone, 0);
    assert_eq!(geometry_on_card(), all, "nothing leaves while the textures have room");

    for time in 1..=2 {
        away::turned(true);
        away::tell(true, true);
        written.rounds(ROUNDS / 4, away::gone, (time - 1) * CHUNKS);
        assert_eq!(geometry_on_card(), all, "nothing leaves while the world loads");
        away::tell(true, false);
        let fresh = made(1).span(0, chunk).expect("memory of the PC");
        assert!(fresh.in_pc(), "new geometry goes to the PC's memory meanwhile");
        drop(fresh);
        written.rounds(ROUNDS, away::gone, time * CHUNKS);
        written.holds_what_was_written(all);
        assert_eq!([geometry_on_card(), geometry_in_pc()], [0, all]);
        assert_eq!(back::brought_back()[0], (time - 1) * CHUNKS, "nothing comes back meanwhile");

        away::turned(false);
        away::tell(false, true);
        written.rounds(ROUNDS / 4, back::brought_back, (time - 1) * CHUNKS);
        assert_eq!(geometry_in_pc(), all, "nor comes back");
        away::tell(false, false);
        written.rounds(ROUNDS, back::brought_back, time * CHUNKS);
        written.holds_what_was_written(all);
        assert_eq!([geometry_on_card(), geometry_in_pc()], [all, 0]);
        assert_eq!(away::gone(), [time * CHUNKS, time * all], "nothing leaves meanwhile");
    }
}

#[test]
fn what_the_titles_lists_name_is_counted_where_it_stands_one_picture_in_eight() {
    use crate::memory::sparse::by_use::tests::{a_range, counted_so_far};
    use crate::memory::sparse::{Class, Sparse, to_card::tests as back};
    use crate::memory::streamed::card_pieces;
    const NAME: &str = "what_the_titles_lists_name_is_counted_where_it_stands_one_picture_in_eight";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe {
        std::env::set_var("COROQ_GEOMETRY_WHOLE", "0");
        std::env::set_var("COROQ_GEOMETRY_BY_USE", "count");
    }
    host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    let base = a_range(card_pieces::LARGE as usize);
    let chunk = card_pieces::chunk_size();
    let sparse = Sparse::new(3 * chunk, chunk, D3D12_RESOURCE_STATE_COMMON, Class::Geometry).expect("a reserved buffer");
    sparse.named_from(base);
    let _spans = [sparse.span(0, chunk).expect("memory of the card"), back::in_the_pc(&sparse, chunk, chunk)];
    crate::device::root_size::hooked();
    let names = |at: u64, size: u64| {
        let list = compute_list();
        crate::device::root_size::learned(true, at, size);
        state::compute_srv(list, 2, at);
        list
    };
    let mut last = 0;
    for picture in 0..17 {
        crate::submission::frame::pass_for_test(1);
        for part in 0..3 {
            let list = if part == 1 { names(base + 256, 1 << 16) } else { names(base + chunk, 1 << 12) };
            last = sent(list, COMPUTE, &format!("picture {picture}, part {part}"));
        }
        let (pictures, named, sorted) = counted_so_far();
        let counted = (picture + 7) / 8;
        assert_eq!(pictures, counted, "picture {picture}");
        assert_eq!(named, [counted << 16, counted << 13], "picture {picture}: from its first submission to the next one's");
        assert_eq!(sorted, counted << 13, "nothing changes places before the world is drawn");
    }
    landed(last, "the last picture");
}

struct SortedByUse {
    base: u64,
    chunk: u64,
    here: u64,
    there: u64,
    views: Vec<(u64, u64)>,
    written: Written,
    _spans: Vec<crate::memory::sparse::Span>,
}

impl SortedByUse {
    const LOADING: u32 = 120;

    fn new(switches: &[&'static str], here: impl Fn(u64) -> u64, there: u64) -> Self {
        use crate::memory::heaps::{Kind, made_of};
        use crate::memory::sparse::{Class, Sparse, by_use::tests::a_range, to_card::tests::in_the_pc};
        use crate::memory::streamed::card_pieces;
        for (name, value) in [("COROQ_GEOMETRY_WHOLE", "0"), ("COROQ_GEOMETRY_CHUNK_MB", "2")] {
            unsafe { std::env::set_var(name, value) };
        }
        let host = host_that_says_what_is_wrong(&[&["COROQ_D3D12_DEBUG", "COROQ_ASYNC_COMPUTE", "COROQ_GEOMETRY_BY_USE"], switches].concat());
        let base = a_range(card_pieces::LARGE as usize);
        let chunk = card_pieces::chunk_size();
        let made = |chunks: u64| Sparse::new(chunks * chunk, chunk, D3D12_RESOURCE_STATE_COMMON, Class::Geometry).expect("a reserved buffer");
        let mut spans = vec![made(1).span(0, chunk).expect("memory of the card")];
        let here = here(made_of(Kind::CardGeometryTiles) / chunk) - 1;
        let sparse = made(here + there);
        sparse.named_from(base);
        spans.extend((0..here).map(|n| sparse.span(n * chunk, chunk).expect("memory of the card")));
        spans.extend((here..here + there).map(|n| in_the_pc(&sparse, n * chunk, chunk)));
        let room = made(4);
        drop((0..4).map(|n| in_the_pc(&room, n * chunk, chunk)).collect::<Vec<_>>());
        assert_eq!(made_of(Kind::CardGeometryTiles), (here + 1) * chunk, "no place left on the card");
        let mut written = Written::new(host, sparse);
        written.goes_up(0..written.title.len());
        landed(sent(compute_list(), COMPUTE, "every chunk's first bytes"), "every chunk's first bytes");
        SortedByUse { base, chunk, here, there, views: Vec::new(), written, _spans: spans }
    }

    fn draws_name(&mut self, chunks: impl IntoIterator<Item = u64>, bytes: u64) {
        self.views.extend(chunks.into_iter().map(|n| (self.base + n * self.chunk, bytes)));
    }

    fn a_picture_named(&self) {
        self.views.iter().for_each(|&(at, len)| crate::memory::streamed::card_pieces::named(at, len));
    }

    fn rounds(&mut self, what: &str, most: u32, done: impl Fn() -> bool) {
        use crate::memory::sparse::{by_use::tests::changed_places, gives_way::tests::gone};
        let chunk = self.chunk;
        let sorted = || changed_places().iter().sum::<u64>();
        let mut last = 0;
        for round in 0..most {
            self.a_picture_named();
            last = self.written.round(&format!("{what}, round {round}"), || [gone()[0] + sorted(), gone()[1] + sorted() * chunk]);
            if done() {
                break;
            }
        }
        landed(last, what);
    }

    fn holds_every_byte(&self) {
        self.written.holds_what_was_written((self.here + self.there) * self.chunk);
    }
}

#[test]
fn the_most_named_geometry_takes_the_places_of_the_least_named_with_its_bytes() {
    use crate::memory::host_pools::{geometry_in_pc, geometry_on_card};
    use crate::memory::sparse::by_use::tests::{changed_places, counted_so_far};
    use crate::memory::sparse::{Class, Sparse, gives_way::tests as away};
    const NAME: &str = "the_most_named_geometry_takes_the_places_of_the_least_named_with_its_bytes";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let mut blocks = SortedByUse::new(&[], |heap| heap.max(8), 7);
    let (here, chunk) = (blocks.here, blocks.chunk);
    let stand = [(here + 1) * chunk, blocks.there * chunk];
    assert_eq!([geometry_on_card(), geometry_in_pc()], stand);
    blocks.draws_name([0, 3], 400 << 10);
    blocks.draws_name([here + 1, here + 4, here + 6], 300 << 10);
    away::tell(true, true);
    blocks.rounds("the world loads", SortedByUse::LOADING, || false);
    assert_eq!((changed_places(), geometry_on_card()), ([0; 2], stand[0]), "nothing moves while the world loads");
    assert!(counted_so_far().0 >= 8, "though it is counted");

    away::tell(true, false);
    blocks.rounds("the world is there", 400, || changed_places() == [3, 3]);
    assert_eq!(changed_places(), [3, 3], "the three blocks wanted for three nobody names");
    let fresh = Sparse::new(chunk, chunk, D3D12_RESOURCE_STATE_COMMON, Class::Geometry).expect("a reserved buffer");
    assert!(fresh.whole().expect("memory of the PC").in_pc(), "a new block waits in the PC's memory until it is named enough");
    drop(fresh);
    let (pictures, before, _) = counted_so_far();
    blocks.rounds("once sorted", 80, || false);
    let (later, after, _) = counted_so_far();
    assert_eq!(changed_places(), [3, 3], "nothing moves once sorted");
    assert!(later > pictures + 5 && after[1] == before[1], "nothing named is left in the PC's memory");
    assert!(after[0] > before[0]);
    blocks.holds_every_byte();
    assert_eq!([geometry_on_card(), geometry_in_pc()], stand, "as much on the card as before");
}

#[test]
fn a_place_is_taken_only_once_the_card_no_longer_reads_what_left_it() {
    use crate::memory::sparse::by_use::tests::changed_places;
    use crate::memory::sparse::gives_way::tests as away;
    const NAME: &str = "a_place_is_taken_only_once_the_card_no_longer_reads_what_left_it";
    const HELD: Duration = Duration::from_millis(1_200);
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let mut blocks = SortedByUse::new(&[], |heap| heap.max(8), 7);
    let here = blocks.here;
    blocks.draws_name([0, 3], 400 << 10);
    blocks.draws_name([here + 1, here + 4, here + 6], 300 << 10);
    away::tell(true, true);
    blocks.rounds("the world loads", SortedByUse::LOADING, || false);
    assert_eq!(changed_places(), [0; 2]);

    let host = blocks.written.host;
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    host.hold_queue(GRAPHICS, &gate, 1);
    away::tell(true, false);
    let (since, mut last, mut left) = (Instant::now(), 0, 0);
    while since.elapsed() < HELD {
        blocks.a_picture_named();
        crate::submission::frame::pass_for_test(1);
        last = sent(list_of(GRAPHICS_KIND), GRAPHICS, "the card held");
        let [came, gone] = changed_places();
        assert_eq!(came, 0, "nothing takes a place the card may still read");
        left = if left == 0 { gone } else { left };
        assert_eq!(gone, left, "no more leaves for places not yet given back");
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!((1..=3).contains(&left), "{left} blocks left while the card was held");
    unsafe { gate.Signal(1) }.expect("the card let go");
    landed(last, "the card let go");
    blocks.rounds("the card works again", 400, || changed_places() == [3, 3]);
    assert_eq!(changed_places(), [3, 3]);
    blocks.holds_every_byte();
}

#[test]
fn geometry_worth_more_than_textures_is_gathered_in_the_heap_that_stays() {
    use crate::memory::host_pools::{geometry_in_pc, geometry_on_card};
    use crate::memory::sparse::by_use::tests::{changed_places, counted_so_far};
    use crate::memory::sparse::gives_way::{self, tests as away};
    const NAME: &str = "geometry_worth_more_than_textures_is_gathered_in_the_heap_that_stays";
    const HELD: Duration = Duration::from_millis(400);
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let mut blocks = SortedByUse::new(&["COROQ_TEXTURES_FIRST"], |heap| 3 * heap, 5);
    let (here, chunk) = (blocks.here, blocks.chunk);
    let heap = here.div_ceil(3);
    let few = heap / 8;
    for (first, count) in [(1, few), (heap, few), (2 * heap, few + 1), (here + 1, 1)] {
        blocks.draws_name(first..first + count, chunk);
    }
    away::tell(true, true);
    blocks.rounds("the world loads", SortedByUse::LOADING, || false);
    let moved = || (away::gone()[0], changed_places());
    assert_eq!(moved(), (0, [0; 2]), "nothing moves while the world loads");

    let host = blocks.written.host;
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    host.hold_queue(GRAPHICS, &gate, 1);
    away::turned(true);
    let (began, mut last, mut left_at) = (Instant::now(), 0, None);
    while left_at.is_none_or(|at: Instant| at.elapsed() < HELD) {
        assert!(began.elapsed() < Duration::from_secs(30), "the heaps leave: {:?}", moved());
        blocks.a_picture_named();
        crate::submission::frame::pass_for_test(1);
        last = sent(list_of(GRAPHICS_KIND), GRAPHICS, "the card held");
        assert_eq!(changed_places(), [0; 2], "nothing is sorted before the card gives back what left");
        left_at = left_at.or_else(|| (away::gone()[0] == 2 * heap).then(Instant::now));
        std::thread::sleep(Duration::from_millis(5));
    }
    unsafe { gate.Signal(1) }.expect("the card let go");
    landed(last, "the card let go");
    let sorted = [2 * few + 1; 2];
    blocks.rounds("the textures wait", 400, || changed_places() == sorted);
    assert_eq!(moved(), (2 * heap, sorted), "two heaps leave, and what is worth a place comes to the third");

    let ((_, before, _), taken) = (counted_so_far(), std::cell::Cell::new(0));
    blocks.rounds("once sorted", 80, || {
        taken.set(taken.get() + u32::from(!gives_way::may_copy()));
        false
    });
    let (_, after, _) = counted_so_far();
    assert!(after[0] > before[0] && after[1] == before[1], "all that is named stands on the card: {before:?} {after:?}");
    assert_eq!(moved(), (2 * heap, sorted), "nothing else moves");
    assert!(taken.get() <= 4, "{} pictures were taken from the textures' copies for nothing", taken.get());
    blocks.holds_every_byte();
    assert_eq!([geometry_on_card(), geometry_in_pc()], [heap * chunk, (2 * heap + blocks.there) * chunk]);
}

#[test]
fn uploads_go_in_the_call_of_their_submission_while_the_card_works() {
    use crate::host::compute_queue::tally::calls_and_signals;
    use crate::memory::host_pools::Pool;
    use crate::textures::{events, mips};
    const NAME: &str = "uploads_go_in_the_call_of_their_submission_while_the_card_works";
    const COUNTED: u32 = 12;
    const ROUNDS: u32 = 72;
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    unsafe { std::env::remove_var("COROQ_CARD_TIMES") };
    let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG", "COROQ_UPLOADS_IN_CALL"]);
    let card = Card::new(host);
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    let (object, seen) = (texture(R32_UINT, UNORDERED, 0), texture(R32_UINT, UNORDERED, 0));
    let [object_side, seen_side] = [object, seen].map(|t| resource::host_side(t).expect("a host texture").0);
    let shape = events::handle_shape(&[3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0], 0).expect("a shape");
    let streamed = events::Hosted::for_loaded(&shape).expect("a streamed texture");
    let level = streamed.texture(events::Maker::Drain).expect("its host texture").clone();
    let full_of = |texture: &ID3D12Resource, word: u32| {
        let (mut footprint, mut bytes) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0);
        let desc = crate::host::desc_of(texture);
        unsafe { host.device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut footprint), None, None, Some(&mut bytes)) };
        let bytes = bytes.next_multiple_of(4);
        let (buffer, data) = host.upload_buffer(Pool::Upload, bytes).expect("an upload buffer");
        unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), bytes as usize / 4) }.fill(word);
        (buffer, footprint)
    };
    let looks = || {
        let list = list_of(0);
        moves(list, &[entry(object, [0, 7], [ACCESS_COMMON, 0x800]), entry(seen, [0, 8], [ACCESS_COMMON, 0x400])]);
        copy_resource(list, seen, object);
        moves(list, &[entry(object, [7, 0], [0x800, ACCESS_COMMON]), entry(seen, [8, 0], [0x400, ACCESS_COMMON])]);
        list
    };
    for round in 1..=ROUNDS {
        let what = format!("round {round}");
        let (works, counted) = (round % 3 != 0, round <= COUNTED);
        let before = calls_and_signals(GRAPHICS);
        if works {
            host.hold_queue(GRAPHICS, &gate, round.into());
            sent(looks(), GRAPHICS, &what);
        }
        let word = 0x0101_0101 * round;
        let (buffer, footprint) = full_of(&object_side.texture, word);
        let copies = vec![(0, footprint)];
        events::object_goes_up(events::MirrorUpload { host: object_side.clone(), buffer, copies, on_card: Vec::new() });
        let (buffer, footprint) = full_of(&level, !word);
        mips::goes_up(&streamed, buffer, mips::UploadCopy { subresource: 0, z: 0, footprint });
        let last = std::thread::scope(|threads| {
            if works && !counted {
                threads.spawn(|| {
                    let (since, wait) = (Instant::now(), Duration::from_micros(u64::from(round * 37 % 400)));
                    while since.elapsed() < wait {
                        std::hint::spin_loop();
                    }
                    unsafe { gate.Signal(round.into()) }.expect("the gate opens");
                });
            }
            sent(looks(), GRAPHICS, &what)
        });
        if works && counted {
            unsafe { gate.Signal(round.into()) }.expect("the gate opens");
        }
        landed(last, &what);
        if counted {
            let after = calls_and_signals(GRAPHICS);
            let sent = [after[0] - before[0], after[1] - before[1]];
            let expected = if works { [2, 2] } else { [3, 2] };
            assert_eq!(sent, expected, "{what}: calls and signals, those of the submission ahead with them if the card works");
        }
        let at_rest = D3D12_RESOURCE_STATE_COMMON;
        assert!(every_word(&card.read_in(host, (&seen_side.texture, 0), at_rest), word), "{what}: what the title's list saw");
        assert!(every_word(&card.read_in(host, (&level, 0), streamed.rest()), !word), "{what}: the streamed level");
    }
}

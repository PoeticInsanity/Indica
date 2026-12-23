// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{Interface, PCSTR};

use super::*;
use crate::memory::alias_pool::tiles::tests::{Card, every_word};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};
use crate::submission::queue::waits_given_to_the_card;
use crate::textures::resource;

const COMPUTE_KIND: u32 = 2;
const TARGET: u32 = 1;
const DEPTH: u32 = 2;
const UNORDERED: u32 = 4;
const R32_UINT: u32 = 42;
const R32_TYPELESS: u32 = 39;
const R32G8X24_TYPELESS: u32 = 19;
const R16_TYPELESS: u32 = 53;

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
static TILES_MOVE_BEHIND_WAITS: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn say(
    _: D3D12_MESSAGE_CATEGORY,
    severity: D3D12_MESSAGE_SEVERITY,
    id: D3D12_MESSAGE_ID,
    text: PCSTR,
    _: *mut core::ffi::c_void,
) {
    if severity.0 > D3D12_MESSAGE_SEVERITY_WARNING.0 || id == LISTS_OF_BARRIERS_ALONE {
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

fn compute_list() -> This {
    list_of(COMPUTE_KIND)
}

fn list_of(kind: u32) -> This {
    let mut allocator: This = std::ptr::null();
    assert_eq!(create_allocator(std::ptr::null(), kind, &ALLOCATOR_IIDS[0], &mut allocator), S_OK);
    let mut list: This = std::ptr::null();
    let made = create_list(std::ptr::null(), 0, kind, allocator, std::ptr::null(), &LIST_IIDS[0], &mut list);
    assert!(made == S_OK && !list.is_null());
    list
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
        (19, _) => SYNC_COMPUTE | SYNC_PIXEL,
        _ => SYNC_COMPUTE,
    };
    let flags = u32::from(layout[0] == UNDEFINED);
    TextureEntry { sync: [sync(0), sync(1)], access, layout, resource, sub: [u32::MAX, 0, 0, 0, 0, 0], flags, pad: 0 }
}

fn run(list: This, what: &str) {
    landed(sent(list, COMPUTE, what), what);
}

fn sent(list: This, queue: usize, what: &str) -> u64 {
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

fn landed(sent: u64, what: &str) {
    let host = crate::host::host().expect("the host");
    let since = Instant::now();
    while crate::host::finished() < sent {
        assert!(since.elapsed() < Duration::from_secs(20), "{what}: not landed");
        std::thread::sleep(Duration::from_millis(2));
    }
    unsafe { host.device.GetDeviceRemovedReason() }.unwrap_or_else(|e| panic!("{what}: {e}"));
    let said = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    assert!(said.is_empty(), "{what}:\n{}", said.join("\n"));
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

struct Frames {
    allocator: This,
    lists: Vec<This>,
    next: usize,
}

impl Frames {
    fn new(kind: u32, lists: usize) -> Self {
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

    fn record(&mut self, record: impl FnOnce(This)) -> This {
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
fn the_parts_of_a_cut_list_are_one_recording() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_parts_of_a_cut_list_are_one_recording", true);
    }
    static MARK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    unsafe { std::env::set_var("COROQ_ARC_LIST_UNITS", "32") };
    crate::host::arc::commands::TEST_ON.set(Some(true));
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

fn host_that_says_what_is_wrong(switches: &[&str]) -> &'static crate::host::Host {
    for name in switches {
        unsafe { std::env::set_var(name, "1") };
    }
    unsafe { std::env::set_var("COROQ_GPU_MARKERS", "0") };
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
fn geometry_comes_back_to_the_card_with_its_bytes_while_the_title_goes_on_writing_it() {
    use crate::host::{CopyClass, CopyUp};
    use crate::memory::host_pools::{Pool, geometry_in_pc};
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
    TILES_MOVE_BEHIND_WAITS.store(true, Relaxed);
    let card = Card::new(host);
    let chunk = card_pieces::chunk_size();
    let sparse = Sparse::new(CHUNKS * chunk, chunk, D3D12_RESOURCE_STATE_COMMON, Class::Geometry).expect("a reserved buffer");
    let mut spans: Vec<_> = (0..CHUNKS).map(|n| back::in_the_pc(&sparse, n * chunk, chunk)).collect();
    assert_eq!(geometry_in_pc(), CHUNKS * chunk);
    assert_eq!(back::chunks_waiting(), [], "nothing is there before its first mapping");

    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut roll = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 33) as usize % n
    };
    let words = (CHUNKS * chunk / 4) as usize;
    let mut title = vec![0u32; words];
    let mut next = 0u32;
    let mut written = |at: usize, len: usize| {
        let (buffer, data) = host.upload_buffer(Pool::Upload, len as u64 * 4).expect("an upload buffer");
        let up = unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), len) };
        for (up, title) in up.iter_mut().zip(&mut title[at..at + len]) {
            next = next.wrapping_add(0x9e37_79b9);
            (*up, *title) = (next, next);
        }
        buffer
    };
    let goes_up = |from: ID3D12Resource, at: usize, len: usize| {
        let to = sparse.resource().clone();
        card_pieces::goes_up(CopyUp { class: CopyClass::Pieces, to, from, offset: 0, at: at as u64 * 4, len: len as u64 * 4 });
    };
    goes_up(written(0, words), 0, words);
    let first = sent(compute_list(), COMPUTE, "every chunk's first bytes");
    let at_once = back::brought_back()[0] as u32;
    assert!((1..3).contains(&at_once), "{at_once} in the submission their bytes go up in");
    assert!(host.waits_for_every_copy(GRAPHICS), "no chunk moves before the copy queue has written its bytes");
    assert_eq!(back::chunks_waiting()[0], (at_once, 1));
    let more_used = sparse.span(3 * chunk, 16).expect("a second user of a chunk");
    assert_eq!(back::chunks_waiting()[0], (3, 2), "the most used first");
    drop(spans.pop());
    landed(first, "every chunk's first bytes");

    let began = Instant::now();
    let mut last = first;
    for round in 0.. {
        let what = format!("round {round}");
        let ups = roll(4);
        for _ in 0..ups {
            let len = 1 + roll(64 << 10);
            let at = roll(words - len);
            goes_up(written(at, len), at, len);
        }
        let (kind, queue) = if roll(2) == 0 { (COMPUTE_KIND, COMPUTE) } else { (0, GRAPHICS) };
        let (before, moving) = (back::brought_back(), host.last_move());
        last = sent(list_of(kind), queue, &what);
        assert!(back::brought_back() == before || host.waits_for_every_copy(GRAPHICS), "{what}");
        assert!(ups == 0 || host.move_the_copies_wait_for() == moving, "{what}: the copies wait for the last move's signal");
        if roll(3) == 0 {
            landed(last, &what);
            let len = 1 + roll(64 << 10);
            let at = roll(words - len);
            let from = written(at, len);
            card.run(host, |list| unsafe {
                list.CopyBufferRegion(sparse.resource(), at as u64 * 4, &from, 0, len as u64 * 4);
            });
        }
        std::thread::sleep(Duration::from_millis(roll(25) as u64));
        if round >= ROUNDS && back::brought_back()[0] == CHUNKS - 1 {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "{:?} back so far", back::brought_back());
    }
    landed(last, "the last round");
    assert_eq!(back::brought_back(), [CHUNKS - 1, (CHUNKS - 1) * chunk], "all but the one nobody uses");
    assert_eq!(back::chunks_waiting(), []);

    let bytes = CHUNKS * chunk;
    let kept = (CHUNKS - 1) * chunk;
    let read = host.read_back_buffer(Pool::ReadBack, bytes).expect("a read-back buffer");
    card.run(host, |list| unsafe { list.CopyBufferRegion(&read, 0, sparse.resource(), 0, kept) });
    let mut data = std::ptr::null_mut();
    unsafe { read.Map(0, None, Some(&mut data)) }.expect("the bytes read");
    let read = unsafe { std::slice::from_raw_parts(data.cast::<u32>(), (kept / 4) as usize) };
    let wrong = read.iter().zip(&title).position(|(read, title)| read != title);
    assert_eq!(wrong, None, "the first word that differs, of {}", read.len());
    let said = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    assert!(said.is_empty(), "{}", said.join("\n"));
    drop(more_used);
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

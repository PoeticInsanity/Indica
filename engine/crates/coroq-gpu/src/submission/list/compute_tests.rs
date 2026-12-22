// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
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

unsafe extern "system" fn say(
    _: D3D12_MESSAGE_CATEGORY,
    severity: D3D12_MESSAGE_SEVERITY,
    id: D3D12_MESSAGE_ID,
    text: PCSTR,
    _: *mut core::ffi::c_void,
) {
    if severity.0 <= D3D12_MESSAGE_SEVERITY_WARNING.0 && id != LISTS_OF_BARRIERS_ALONE {
        let text = unsafe { text.to_string() }.unwrap_or_default();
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
    let mut allocator: This = std::ptr::null();
    assert_eq!(create_allocator(std::ptr::null(), COMPUTE_KIND, &ALLOCATOR_IIDS[0], &mut allocator), S_OK);
    let mut list: This = std::ptr::null();
    let made = create_list(std::ptr::null(), 0, COMPUTE_KIND, allocator, std::ptr::null(), &LIST_IIDS[0], &mut list);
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
    assert_eq!(close(list), S_OK);
    let host = crate::host::host().expect("the host");
    let before = crate::host::started();
    let (taken, order) = detach(&[list]);
    assert!(!order.is_empty(), "{what}");
    host.execute_late(taken, order, COMPUTE, [0; 2]);
    let sent = crate::host::started();
    assert!(sent > before);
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

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Barrier, Mutex};
use std::thread::Scope;
use std::time::Instant;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask, SetThreadPriority};
use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;

use super::super::title_for_test::{Dice, NOTHING, made};
use super::card;
use super::load::{Call, FAMILIES, Family, LAYOUTS, PASS, PASS_EVERY, PHASES, Phase, SCENE, THREADS, Table};
use super::update::Update;
use super::world::{
    BINDLESS, FED_BYTES, OWN, PASS_AT, ROOT_BLOCK, ROOT_READ, ROOT_STORE, Record, SAMPLER, SAMPLERS_AT, SCENE_AT, SLOTS, WIDE,
    WORDS, World,
};
use crate::device::object::This;
use crate::submission::list::notes;
use crate::submission::{descriptor as title, list, queue, tablefill};
use crate::textures::resource::PAGEABLE_IIDS;

const BEHIND: usize = 5;
const MAIN_PHASE_THREAD: usize = 0;
const FRAMES_AHEAD: u64 = 3;
const MOVES: u64 = 16;
const CHANGED_IN: u64 = 8;
const MIXED: u64 = 0x9E37_79B9_7F4A_7C15;
const BLOCKS_CHANGE_IN: u32 = 4;
const PLACE: u64 = 512;
const BLOCK: u64 = 256;
const SUBMISSIONS: usize = 8;
const TRIANGLES: u32 = 4;
const LINES_IN_A_MEGABYTE: usize = 1 << 14;

pub(super) mod slot {
    pub(in crate::submission::draw::city) const CLOSE: usize = 9;
    pub(in crate::submission::draw::city) const RESET: usize = 10;
    pub(in crate::submission::draw::city) const DRAW: usize = 12;
    pub(in crate::submission::draw::city) const DISPATCH: usize = 14;
    pub(in crate::submission::draw::city) const TOPOLOGY: usize = 20;
    pub(in crate::submission::draw::city) const VIEWPORTS: usize = 21;
    pub(in crate::submission::draw::city) const SCISSORS: usize = 22;
    pub(in crate::submission::draw::city) const PIPELINE: usize = 25;
    pub(in crate::submission::draw::city) const HEAPS: usize = 32;
    pub(in crate::submission::draw::city) const TABLE: [usize; 2] = [36, 35];
    pub(in crate::submission::draw::city) const CONSTANTS: [usize; 2] = [40, 39];
    pub(in crate::submission::draw::city) const BLOCK_VIEW: [usize; 2] = [42, 41];
    pub(in crate::submission::draw::city) const READ_VIEW: [usize; 2] = [44, 43];
    pub(in crate::submission::draw::city) const STORE_VIEW: [usize; 2] = [46, 45];
    pub(in crate::submission::draw::city) const INDIRECT: usize = 61;
    pub(in crate::submission::draw::city) const MESH: usize = 129;
    pub(in crate::submission::draw::city) const BARRIERS: usize = 146;
    pub(in crate::submission::draw::city) const EXECUTE: usize = 10;
}

macro_rules! call {
    ($this:expr, $slot:expr, $of:ty $(, $value:expr)*) => {{
        let this: This = $this;
        let method = unsafe { std::mem::transmute::<*const (), $of>((*this).table().add($slot).read()) };
        method(this $(, $value)*)
    }};
}
pub(super) use call;

#[derive(Clone, Copy)]
struct Step {
    family: u8,
    program: u16,
    again: bool,
    wide: bool,
    pass: bool,
}

#[derive(Clone, Copy, Default)]
struct Room {
    slots: u64,
    bytes: u64,
}

impl Room {
    fn take(&mut self, step: &Step) {
        let family = &FAMILIES[usize::from(step.family)];
        self.bytes += BLOCK * u64::from(step.pass);
        for (filled, table) in [(true, &family.own), (step.wide, &family.wide), (step.pass, &PASS), (step.pass, &SCENE)] {
            if filled {
                self.slots += u64::from(table.entries());
                self.bytes += u64::from(table.places) * PLACE;
            }
        }
    }
}

struct Work {
    phase: usize,
    list: usize,
    number: u64,
    window: usize,
    barriers: usize,
    steps: Vec<Step>,
}

pub(super) struct Script {
    threads: Vec<Vec<Work>>,
    rooms: Vec<[Room; 2]>,
    order: Vec<This>,
    pub(super) allocator: usize,
    pub(super) queue: usize,
    pub(super) signatures: [usize; 2],
    pub(super) commands: usize,
}

unsafe impl Send for Script {}
unsafe impl Sync for Script {}

#[repr(C)]
struct Signature {
    stride: u32,
    count: u32,
    arguments: *const [u32; 4],
    nodes: u32,
}

impl Script {
    pub(super) fn new(city: &[Phase]) -> Script {
        let iid = &PAGEABLE_IIDS[1];
        let allocator = made(|out| list::create_allocator(NOTHING, 0, iid, out));
        let queue = made(|out| queue::create(NOTHING, [0u32, 0, 0, 1].as_ptr().cast(), iid, out));
        let signatures = [10u32, 2].map(|kind| {
            let argument = [kind, 0, 0, 0];
            let desc = Signature { stride: 12, count: 1, arguments: &argument, nodes: 0 };
            made(|out| crate::device::signature::create(NOTHING, std::ptr::from_ref(&desc).cast(), NOTHING, iid, out)) as usize
        });
        let mut threads: Vec<Vec<Work>> = (0..THREADS).map(|_| Vec::new()).collect();
        let mut order = Vec::new();
        let mut commands = 0;
        let mut turns = [0usize; FAMILIES.len()];
        for (p, phase) in city.iter().enumerate() {
            let lists = phase.lists + phase.bare;
            for l in 0..lists {
                let n = l * phase.lists / lists;
                let works = n < (l + 1) * phase.lists / lists;
                let mut steps: Vec<Step> = Vec::new();
                for &(family, count) in phase.works.iter().filter(|_| works) {
                    let of = &FAMILIES[family];
                    let mine = count * (n + 1) / phase.lists - count * n / phase.lists;
                    for k in 0..mine {
                        if k % phase.run == 0 {
                            turns[family] += 1;
                        }
                        steps.push(Step {
                            family: family as u8,
                            program: (turns[family] * 7 % usize::from(of.programs)) as u16,
                            again: k % phase.run != 0,
                            wide: of.wide_in > 0 && k % usize::from(of.wide_in) == 0,
                            pass: k % PASS_EVERY == 0,
                        });
                    }
                }
                commands += steps.len();
                let list = made(|out| list::create_list(NOTHING, 0, 0, allocator, NOTHING, iid, out));
                call!(list, slot::CLOSE, extern "system" fn(This) -> i32);
                order.push(list);
                threads[phase.thread].push(Work {
                    phase: p,
                    list: list as usize,
                    number: order.len() as u64,
                    window: p * 211 + n * 37,
                    barriers: phase.barriers * (l + 1) / lists - phase.barriers * l / lists,
                    steps,
                });
            }
        }
        let mut whole = Room::default();
        let rooms = threads
            .iter()
            .map(|works| {
                let from = whole;
                works.iter().flat_map(|w| &w.steps).for_each(|step| whole.take(step));
                whole.slots += MOVES;
                whole.bytes = (whole.bytes + MOVES * BLOCK).next_multiple_of(4096);
                [from, whole]
            })
            .collect();
        assert!(FRAMES_AHEAD * whole.slots <= u64::from(SLOTS - BINDLESS), "{} slots a frame", whole.slots);
        assert!(FRAMES_AHEAD * whole.bytes <= FED_BYTES as u64, "{} bytes a frame", whole.bytes);
        Script { threads, rooms, order, allocator: allocator as usize, queue: queue as usize, signatures, commands }
    }

    fn submit(&self) {
        let each = self.order.len().div_ceil(SUBMISSIONS);
        for lists in self.order.chunks(each) {
            call!(
                self.queue as This,
                slot::EXECUTE,
                extern "system" fn(This, u32, *const This),
                lists.len() as u32,
                lists.as_ptr()
            );
        }
    }
}

const COMPUTE: u32 = 0x80;
const INDIRECT: u32 = 0x800;
const SHADING: u32 = 0x1000;
const STORED: u32 = 0x10;
const READ: u32 = 0x80;
const ARGUMENTS: u32 = 0x200;

#[repr(C)]
struct Group {
    kind: u32,
    count: u32,
    records: *const u8,
}

#[repr(C)]
struct BufferBarrier {
    sync: [u32; 2],
    access: [u32; 2],
    resource: usize,
    offset: u64,
    size: u64,
}

#[repr(C)]
struct TextureBarrier {
    sync: [u32; 2],
    access: [u32; 2],
    layout: [u32; 2],
    resource: usize,
    sub: [u32; 6],
    flags: u32,
    _pad: u32,
}

pub(super) struct Title {
    own: Vec<[u64; 8]>,
    at: usize,
    lines: usize,
    spent: u64,
}

impl Title {
    pub(super) fn new() -> Title {
        let lines = super::number("COROQ_TEST_CITY_TITLE", 0);
        let room = super::number("COROQ_TEST_CITY_TITLE_ROOM", 2) * LINES_IN_A_MEGABYTE;
        Title { own: vec![[1; 8]; if lines == 0 { 0 } else { room }], at: 0, lines, spent: 0 }
    }

    fn works(&mut self) {
        if self.lines == 0 {
            return;
        }
        let from = unsafe { std::arch::x86_64::_rdtsc() };
        let mut sum = 0;
        for _ in 0..self.lines {
            sum ^= self.own[self.at][0];
            self.at = (self.at + 1) % self.own.len();
        }
        std::hint::black_box(sum);
        self.spent += unsafe { std::arch::x86_64::_rdtsc() } - from;
    }
}

pub(super) struct Hand<'a> {
    world: &'a World,
    script: &'a Script,
    title: &'a mut Title,
    pub(super) dice: Dice,
    frame: u64,
    table: u64,
    memory: u64,
    ends: [u64; 2],
    picked: [usize; 8],
    view: Box<Record>,
}

impl Hand<'_> {
    pub(super) fn new<'a>(world: &'a World, script: &'a Script, title: &'a mut Title, thread: usize, frame: u64) -> Hand<'a> {
        let (turn, moved) = (frame % FRAMES_AHEAD, frame * 7 % MOVES);
        let whole = script.rooms.last().map_or(Room::default(), |r| r[1]);
        let [from, to] = script.rooms[thread];
        let shown = world.shown + (u64::from(BINDLESS) + turn * whole.slots) * 32;
        let fed = world.fed + turn * whole.bytes;
        Hand {
            world,
            script,
            title,
            dice: Dice(1),
            frame,
            table: shown + (from.slots + moved) * 32,
            memory: fed + from.bytes + moved * BLOCK,
            ends: [shown + to.slots * 32, fed + to.bytes],
            picked: [0; 8],
            view: Box::default(),
        }
    }

    fn slots(&mut self, count: u8) -> u64 {
        let at = self.table;
        self.table += u64::from(count) * 32;
        assert!(self.table <= self.ends[0], "the thread's part of the view heap is too small");
        at
    }

    pub(super) fn bytes(&mut self, count: u64) -> u64 {
        let at = self.memory;
        self.memory += count;
        assert!(self.memory <= self.ends[1], "the thread's part of the frame's memory is too small");
        at
    }

    fn put(to: &mut u64, record: &Record) {
        unsafe { (*to as *mut Record).write(*record) };
        *to += 32;
    }

    pub(super) fn fill(&mut self, table: &Table, layout: u64, window: usize, again: bool) -> u64 {
        let world = self.world;
        let near = u32::from(table.near);
        let at = self.slots(table.entries());
        let mut to = at;
        let made = self.view.as_mut_ptr() as u64;
        for _ in 0..table.places {
            let from = self.bytes(PLACE);
            let (resource, desc) = &world.places[self.dice.below(world.places.len() as u32) as usize];
            let mut desc = *desc;
            (desc[10], desc[11]) = (from as u32, (from >> 32) as u32);
            title::create_placed_srv(NOTHING, resource, &desc, made);
            Self::put(&mut to, unsafe { &*(made as *const Record) });
        }
        for _ in 0..table.spots {
            let k = self.dice.below(world.spots.len() as u32) as usize;
            Self::put(&mut to, &world.spots[k]);
        }
        for k in 0..usize::from(table.fixed) {
            Self::put(&mut to, &world.spots[(window * 13 + k) % world.spots.len()]);
        }
        for _ in 0..table.views {
            let k = if self.dice.one_in(14) { 0 } else { window + self.dice.below(near) as usize };
            Self::put(&mut to, &world.views[k % world.views.len()]);
        }
        for _ in 0..table.buffers {
            let k = window + self.dice.below(near) as usize;
            Self::put(&mut to, &world.buffers[k % world.buffers.len()]);
        }
        for k in 0..usize::from(table.kept) {
            let k = window + k;
            if k % 3 == 0 {
                Self::put(&mut to, &world.buffers[k % world.buffers.len()]);
            } else {
                Self::put(&mut to, &world.views[k % world.views.len()]);
            }
        }
        for k in 0..usize::from(table.stores) {
            let k = (window + self.dice.below(12) as usize) * 2 + k % 2;
            Self::put(&mut to, &world.stores[k % world.stores.len()]);
        }
        for k in 0..usize::from(table.blocks) {
            if k % 2 == 1 {
                self.picked[k] = window * 61 + k;
            } else if !again || self.dice.one_in(BLOCKS_CHANGE_IN) {
                self.picked[k] = self.dice.below(world.blocks.len() as u32) as usize;
            }
            Self::put(&mut to, &world.blocks[self.picked[k] % world.blocks.len()]);
        }
        tablefill::filled(at, layout);
        at
    }

    fn barrier(&mut self, this: This, turn: usize) {
        let world = self.world;
        let buffers: [BufferBarrier; 2] = std::array::from_fn(|k| BufferBarrier {
            sync: [COMPUTE, SHADING | INDIRECT],
            access: [STORED, READ | ARGUMENTS],
            resource: world.owned[(turn + k) % world.owned.len()].0,
            offset: 0,
            size: u64::MAX,
        });
        let textures: [TextureBarrier; 3] = std::array::from_fn(|k| {
            let back = turn % 2 == 1;
            let (from, to) = if back { (1, 0) } else { (0, 1) };
            TextureBarrier {
                sync: [[COMPUTE, SHADING][from], [COMPUTE, SHADING][to]],
                access: [[STORED, READ][from], [STORED, READ][to]],
                layout: [[3, 6][from], [3, 6][to]],
                resource: world.written[(turn / 2 * 3 + k) % world.written.len()],
                sub: [u32::MAX, 0, 0, 0, 0, 0],
                flags: 0,
                _pad: 0,
            }
        });
        let groups = [
            Group { kind: 2, count: 2, records: buffers.as_ptr().cast() },
            Group { kind: 1, count: 2 + turn as u32 % 2, records: textures.as_ptr().cast() },
        ];
        call!(this, slot::BARRIERS, extern "system" fn(This, u32, *const Group), 2, groups.as_ptr());
    }

    fn record(&mut self, work: &Work) {
        let this = work.list as This;
        let world = self.world;
        let changed = if (work.number + self.frame) % CHANGED_IN == 0 { self.frame } else { 0 };
        self.dice = Dice((work.number + 1 + (changed << 16)).wrapping_mul(MIXED));
        call!(this, slot::RESET, extern "system" fn(This, This, This) -> i32, self.script.allocator as This, NOTHING);
        let heaps = [world.heap as This, world.samplers as This];
        call!(this, slot::HEAPS, extern "system" fn(This, u32, *const This), 2, heaps.as_ptr());
        let view = D3D12_VIEWPORT { Width: 64.0, Height: 64.0, MaxDepth: 1.0, ..Default::default() };
        let cut = RECT { left: 0, top: 0, right: 64, bottom: 64 };
        call!(this, slot::VIEWPORTS, extern "system" fn(This, u32, *const D3D12_VIEWPORT), 1, &view);
        call!(this, slot::SCISSORS, extern "system" fn(This, u32, *const RECT), 1, &cut);
        call!(this, slot::TOPOLOGY, extern "system" fn(This, u32), TRIANGLES);
        if work.steps.is_empty() {
            (0..work.barriers).for_each(|k| self.barrier(this, work.window + k));
        }
        let mut before = (u8::MAX, u16::MAX);
        for (n, step) in work.steps.iter().enumerate() {
            self.title.works();
            let k = usize::from(step.family);
            let family: &Family = &FAMILIES[k];
            let compute = usize::from(family.call.compute());
            let layouts = &world.layouts[k];
            if n * work.barriers % work.steps.len() < work.barriers {
                self.barrier(this, work.window + n * work.barriers / work.steps.len());
            }
            if step.pass {
                for (at, table, layout) in [(PASS_AT, &PASS, world.pass), (SCENE_AT, &SCENE, world.scene)] {
                    let table = self.fill(table, layout, work.window, false);
                    call!(this, slot::TABLE[compute], extern "system" fn(This, u32, u64), u32::from(at), table);
                }
                for (k, at) in SAMPLERS_AT.into_iter().enumerate() {
                    let table = world.sampled + ((work.window * 2 + k) % 64) as u64 * 4 * SAMPLER;
                    call!(this, slot::TABLE[compute], extern "system" fn(This, u32, u64), u32::from(at), table);
                }
                let block = self.bytes(BLOCK);
                call!(this, slot::BLOCK_VIEW[compute], extern "system" fn(This, u32, u64), u32::from(ROOT_BLOCK), block);
                let (_, start, _) = world.owned[work.window % world.owned.len()];
                call!(this, slot::STORE_VIEW[compute], extern "system" fn(This, u32, u64), u32::from(ROOT_STORE), start);
            }
            if before != (step.family, step.program) {
                let program = &world.programs[k][usize::from(step.program)];
                call!(this, slot::PIPELINE, extern "system" fn(This, This), program.this as This);
            }
            let layout = layouts.own[usize::from(step.program) % LAYOUTS];
            let table = self.fill(&family.own, layout, work.window, step.again);
            call!(this, slot::TABLE[compute], extern "system" fn(This, u32, u64), u32::from(OWN), table);
            if step.wide {
                let table = self.fill(&family.wide, layouts.wide, work.window, step.again);
                call!(this, slot::TABLE[compute], extern "system" fn(This, u32, u64), u32::from(WIDE), table);
            }
            before = (step.family, step.program);
            let words = [n as u32, step.program.into(), 3, 4, 5, 6];
            call!(
                this,
                slot::CONSTANTS[compute],
                extern "system" fn(This, u32, u32, *const u32, u32),
                u32::from(WORDS),
                words.len() as u32,
                words.as_ptr(),
                0
            );
            let (_, start, len) = world.owned[(work.window + n % 8) % world.owned.len()];
            let read = start + (n as u64 * PLACE) % (len - PLACE);
            call!(this, slot::READ_VIEW[compute], extern "system" fn(This, u32, u64), u32::from(ROOT_READ), read);
            let (arguments, _, len) = world.owned[(work.window + n / 48) % world.owned.len()];
            let offset = ((n - usize::from(n % 3 == 1)) as u64 * 12) % (len - 64);
            match family.call {
                Call::Dispatch => call!(this, slot::DISPATCH, extern "system" fn(This, u32, u32, u32), 8, 8, 1),
                Call::Mesh => call!(this, slot::MESH, extern "system" fn(This, u32, u32, u32), 4, 1, 1),
                Call::Vertices => call!(this, slot::DRAW, extern "system" fn(This, u32, u32, u32, u32), 36, 1, 0, 0),
                Call::MeshIndirect | Call::DispatchIndirect => call!(
                    this,
                    slot::INDIRECT,
                    extern "system" fn(This, This, u32, This, u64, This, u64),
                    self.script.signatures[compute] as This,
                    1,
                    arguments as This,
                    offset / 4 * 4,
                    NOTHING,
                    0
                ),
            }
        }
        call!(this, slot::CLOSE, extern "system" fn(This) -> i32);
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Marks {
    pub(super) wall: [f64; THREADS],
    pub(super) spent: [f64; THREADS],
    pub(super) phases: [f64; PHASES],
}

pub(super) struct Frame {
    pub(super) marks: Marks,
    pub(super) wave: f64,
    pub(super) sent: f64,
    pub(super) update: f64,
    pub(super) whole: f64,
}

pub(super) fn cycles() -> u64 {
    let mut cycles = 0;
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
    cycles
}

pub(super) fn cycles_per_ms() -> f64 {
    let (at, from) = (Instant::now(), unsafe { std::arch::x86_64::_rdtsc() });
    while at.elapsed().as_millis() < 40 {
        std::hint::spin_loop();
    }
    (unsafe { std::arch::x86_64::_rdtsc() } - from) as f64 / (at.elapsed().as_secs_f64() * 1e3)
}

fn settle(processor: usize) {
    if std::env::var_os("COROQ_TEST_CITY_LOOSE").is_none() {
        unsafe { SetThreadAffinityMask(GetCurrentThread(), 1 << processor) };
    } else {
        settle_beside();
    }
}

fn processors_of(switch: &str) -> Option<usize> {
    let word = std::env::var(switch).ok()?;
    word.trim().strip_prefix("0x").and_then(|hex| usize::from_str_radix(hex, 16).ok())
}

pub(super) fn kept_on() -> Option<usize> {
    processors_of("COROQ_TEST_CITY_ON")
}

pub(super) fn runs_at(switch: &str) {
    if let Some(priority) = std::env::var(switch).ok().and_then(|value| value.trim().parse().ok()) {
        unsafe { SetThreadPriority(GetCurrentThread(), priority) };
    }
}

pub(super) fn settle_beside() {
    if let Some(mask) = kept_on() {
        unsafe { SetThreadAffinityMask(GetCurrentThread(), mask) };
    }
}

pub(super) struct Bench<'a> {
    world: &'a World,
    script: &'a Script,
    rate: f64,
    doors: [Barrier; 2],
    over: AtomicBool,
    frame: AtomicU64,
    marks: Mutex<Marks>,
    update: Update,
}

impl<'a> Bench<'a> {
    pub(super) fn new(world: &'a World, script: &'a Script) -> Bench<'a> {
        Bench {
            world,
            script,
            rate: cycles_per_ms(),
            doors: [Barrier::new(THREADS + 1), Barrier::new(THREADS + 1)],
            over: AtomicBool::new(false),
            frame: AtomicU64::new(0),
            marks: Mutex::default(),
            update: Update::new(),
        }
    }

    pub(super) fn rate(&self) -> f64 {
        self.rate
    }

    fn records(&self, thread: usize) {
        settle(2 * thread);
        if let Some(mask) = processors_of("COROQ_TEST_CITY_RECORDERS_ON").filter(|_| thread != MAIN_PHASE_THREAD) {
            unsafe { SetThreadAffinityMask(GetCurrentThread(), mask) };
        }
        runs_at("COROQ_TEST_CITY_RECORDERS_AT");
        let mut title = Title::new();
        loop {
            self.doors[0].wait();
            if self.over.load(Relaxed) {
                break;
            }
            let (at, from) = (Instant::now(), cycles());
            title.spent = 0;
            let mut hand = Hand::new(self.world, self.script, &mut title, thread, self.frame.load(Relaxed));
            let mut phases = [0.0; PHASES];
            let mut last = from;
            for work in &self.script.threads[thread] {
                let phase = [1, 11].get(work.phase).copied().unwrap_or(0);
                let noted = notes::phase(phase);
                hand.record(work);
                drop(noted);
                let now = cycles().wrapping_sub(hand.title.spent);
                phases[work.phase] += now.wrapping_sub(last) as i64 as f64 / self.rate;
                last = now;
            }
            let wall = at.elapsed().as_secs_f64() * 1e3;
            let mut marks = self.marks.lock().unwrap();
            marks.wall[thread] = wall;
            marks.spent[thread] = last.wrapping_sub(from) as i64 as f64 / self.rate;
            for work in &self.script.threads[thread] {
                marks.phases[work.phase] = phases[work.phase];
            }
            drop(marks);
            self.doors[1].wait();
        }
    }

    pub(super) fn begin<'s>(&'s self, scope: &'s Scope<'s, '_>) {
        for thread in 0..THREADS {
            std::thread::Builder::new()
                .name(format!("title: records {}", thread + 1))
                .spawn_scoped(scope, move || self.records(thread))
                .expect("a recording thread");
        }
        self.update.begin(scope);
    }

    pub(super) fn run(&self, frames: usize) -> Vec<Frame> {
        let mut kept = Vec::with_capacity(frames);
        card::stays_behind(super::number("COROQ_TEST_CITY_BEHIND", BEHIND));
        for _ in 0..frames {
            crate::submission::frame::begun_for_test(1);
            crate::host::tick();
            crate::textures::resource::reap_evicted_held();
            let n = self.frame.fetch_add(1, Relaxed) + 1;
            self.world.begun(n);
            let at = Instant::now();
            self.update.starts();
            self.doors[0].wait();
            self.doors[1].wait();
            let wave = at.elapsed().as_secs_f64() * 1e3;
            self.script.submit();
            let sent = at.elapsed().as_secs_f64() * 1e3 - wave;
            let update = self.update.ends();
            let whole = at.elapsed().as_secs_f64() * 1e3;
            let marks = *self.marks.lock().unwrap();
            kept.push(Frame { marks, wave, sent, update, whole });
        }
        kept
    }

    pub(super) fn end(&self) {
        card::stays_behind(0);
        self.over.store(true, Relaxed);
        self.update.end();
        self.doors[0].wait();
    }
}

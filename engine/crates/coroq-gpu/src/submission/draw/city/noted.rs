// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use coroq_shader::RootType;
use coroq_shader::emit::{SLOT_TABLES, TABLE_SLOT_MASK};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;
use windows_sys::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE};

use super::super::promoted::GIVEN_AT_ONCE;
use super::super::tables::{IN_ONE_PASS, MADE_IN_ONE_PASS};
use super::super::title_for_test::ledger::{self, Written};
use super::super::title_for_test::{
    BUFFER_BYTES, Dice, Differences, NOTHING, PLANE, buffer, in_a_process_of_its_own, is_the_child, made, object, release, texture, words,
};
use super::heard::{self, Arg, Call as Heard, Seen};
use super::load::{CITY, Call, FAMILIES, KINDS, LAYOUTS, PASS, SCENE};
use super::record::{Hand, Script, Title, call, slot};
use super::world::{
    OWN, PASS_AT, ROOT_BLOCK, ROOT_READ, ROOT_STORE, SAMPLER, SAMPLERS_AT, SCENE_AT, WIDE, WORDS, World, buffer_at, flat, object_at, taken_as,
};
use crate::device::object::This;
use crate::device::root_size;
use crate::diag::card_time::name_guest_phase;
use crate::host::arc::overlap::in_skinning;
use crate::submission::descriptor::{self as title};
use crate::submission::list::notes::for_test as notes;
use crate::submission::{list, query};
use crate::textures::resource::PAGEABLE_IIDS;

const ROUNDS: usize = 150;
const LISTS: usize = 3;
const TARGETS: u32 = 16;
const VIEW_STEP: u64 = 128;
const MARKS: usize = 64;
const QUERIES: u32 = 64;
const HAIR: usize = 5;
const PLACES_AT: usize = 0x34_0000_0000;
const PLACES: u64 = 8192;
const BRIEF: usize = 7;
const PHASE_NAMES: [&str; 3] = ["a phase", "another phase", "a third one"];

static MET: [u64; 2] = [7; 2];

const fn newer(slot: usize) -> usize {
    slot + 2
}

fn lent<T: Copy, R>(items: &[T], then: impl FnOnce(*const T) -> R) -> R {
    let mut items = items.to_vec();
    let said = then(items.as_ptr());
    unsafe { std::ptr::write_bytes(items.as_mut_ptr(), 0xD5, items.len()) };
    std::hint::black_box(&items);
    said
}

struct Extra {
    pictures: Vec<This>,
    depths: Vec<This>,
    buffers: Vec<This>,
    targets: u64,
    depth_views: u64,
    queries: This,
    marks: Box<[u64; MARKS]>,
    places: u64,
    placed: Cell<u64>,
    brief: Cell<u32>,
    asked: [Cell<usize>; KINDS],
}

fn picture() -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..texture(PLANE, 64, 1, 1)
    }
}

fn target_heap(kind: u32) -> u64 {
    let words = [kind, TARGETS, 0, 0, 0, 0, 0, 0];
    let heap = made(|out| title::create_heap(NOTHING, words.as_ptr().cast(), &PAGEABLE_IIDS[0], out));
    title::heap(heap).end() - u64::from(TARGETS) * VIEW_STEP
}

impl Extra {
    fn new() -> Extra {
        let depth = D3D12_RESOURCE_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            ..texture(PLANE, 64, 1, 1)
        };
        Extra {
            pictures: (0..6).map(|_| object(&picture())).collect(),
            depths: (0..2).map(|_| object(&depth)).collect(),
            buffers: (0..4).map(|_| object(&buffer(64 << 10))).collect(),
            targets: target_heap(2),
            depth_views: target_heap(3),
            queries: made(|out| query::create(NOTHING, [0u32, QUERIES, 0].as_ptr().cast(), &PAGEABLE_IIDS[0], out)),
            marks: Box::new([0; MARKS]),
            places: taken_as(PLACES_AT, (PLACES * BUFFER_BYTES) as usize, MEM_RESERVE),
            placed: Cell::new(0),
            brief: Cell::new(0),
            asked: Default::default(),
        }
    }

    fn place(&self) -> u64 {
        let place = self.placed.replace(self.placed.get() + 1);
        assert!(place < PLACES, "no place left");
        taken_as((self.places + place * BUFFER_BYTES) as usize, BUFFER_BYTES as usize, MEM_COMMIT)
    }

    fn let_go(&self, made: This, place: u64) {
        release(made);
        assert!(crate::textures::resource::object_at(place).is_none(), "an object that outlives its release");
    }

    fn shown_for_a_while(&self, entry: u64) -> (This, u64) {
        let place = self.place();
        let made = object_at(place, &picture());
        let mut view: [u32; 10] = words(&flat(&picture(), 0));
        self.brief.set(self.brief.get() + 1);
        view[BRIEF] = (self.brief.get() as f32 / 4096.0).to_bits();
        title::create_srv(NOTHING, made, &view, entry);
        (made, place)
    }

    #[allow(clippy::mut_from_ref)]
    fn rows(&self) -> &mut [[u32; 64]; 64] {
        let (start, _) = crate::textures::resource::buffer_bytes(self.buffers[0]).expect("a buffer's bytes");
        unsafe { &mut *(start as *mut [[u32; 64]; 64]) }
    }

    fn target(&self, at: u32, picture: usize) -> u64 {
        let handle = self.targets + u64::from(at) * VIEW_STEP;
        title::create_rtv(NOTHING, self.pictures[picture], std::ptr::null(), handle);
        handle
    }

    fn depth(&self, at: u32, picture: usize) -> u64 {
        let handle = self.depth_views + u64::from(at) * VIEW_STEP;
        let desc = [DXGI_FORMAT_D32_FLOAT.0 as u32, D3D12_DSV_DIMENSION_TEXTURE2D.0 as u32, 0, 0, 0, 0];
        title::create_dsv(NOTHING, self.depths[picture], &desc, handle);
        handle
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Location {
    resource: usize,
    kind: u32,
    footprint: [u32; 9],
}

impl Location {
    fn whole(resource: This) -> Location {
        Location { resource: resource as usize, kind: 0, footprint: [0; 9] }
    }

    fn rows(resource: This, offset: u32) -> Location {
        let format = DXGI_FORMAT_R8G8B8A8_UNORM.0 as u32;
        Location { resource: resource as usize, kind: 1, footprint: [0, offset, 0, format, 64, 64, 1, 256, 0] }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Group {
    kind: u32,
    count: u32,
    records: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TextureMove {
    sync: [u32; 2],
    access: [u32; 2],
    layout: [u32; 2],
    resource: usize,
    sub: [u32; 6],
    flags: [u32; 2],
}

struct Actor<'a> {
    world: &'a World,
    script: &'a Script,
    extra: &'a Extra,
    hand: Hand<'a>,
    window: usize,
    waits: bool,
}

impl Actor<'_> {
    fn below(&mut self, n: usize) -> usize {
        self.hand.dice.below(n as u32) as usize
    }

    fn word(&mut self) -> u32 {
        self.hand.dice.roll() as u32
    }

    fn work(&mut self, this: This) {
        let (world, window) = (self.world, self.window);
        let k = self.below(FAMILIES.len());
        let family = &FAMILIES[k];
        let compute = usize::from(family.call.compute());
        let program = self.below(family.programs.into());
        type Set = extern "system" fn(This, u32, u64);
        for (at, table, layout) in [(PASS_AT, &PASS, world.pass), (SCENE_AT, &SCENE, world.scene)] {
            let table = self.hand.fill(table, layout, window, false);
            call!(this, slot::TABLE[compute], Set, u32::from(at), table);
        }
        for (k, at) in SAMPLERS_AT.into_iter().enumerate() {
            let table = world.sampled + ((window * 2 + k) % 64) as u64 * 4 * SAMPLER;
            call!(this, slot::TABLE[compute], Set, u32::from(at), table);
        }
        call!(this, slot::PIPELINE, extern "system" fn(This, This), world.programs[k][program].this as This);
        if family.wide_in > 0 {
            let wide = self.hand.fill(&family.wide, world.layouts[k].wide, window, false);
            call!(this, slot::TABLE[compute], Set, u32::from(WIDE), wide);
        }
        let own = self.hand.fill(&family.own, world.layouts[k].own[program % LAYOUTS], window, false);
        let brief = (family.own.views > 0 && self.below(12) == 0)
            .then(|| self.extra.shown_for_a_while(own + u64::from(family.own.bytes()) * 32));
        call!(this, slot::TABLE[compute], Set, u32::from(OWN), own);
        let words: [u32; 6] = std::array::from_fn(|_| self.word());
        type Words = extern "system" fn(This, u32, u32, *const u32, u32);
        lent(&words, |at| call!(this, slot::CONSTANTS[compute], Words, u32::from(WORDS), 6, at, 0));
        let (_, start, _) = world.owned[self.below(world.owned.len())];
        call!(this, slot::STORE_VIEW[compute], Set, u32::from(ROOT_STORE), start);
        let (_, start, len) = world.owned[self.below(world.owned.len())];
        let brief_buffer = (self.below(16) == 0).then(|| {
            let start = self.extra.place();
            unsafe { std::slice::from_raw_parts_mut(start as *mut u32, BUFFER_BYTES as usize / 4) }.fill(self.word());
            (buffer_at(start, BUFFER_BYTES), start)
        });
        let (start, len) = brief_buffer.map_or((start, len), |(_, start)| (start, BUFFER_BYTES));
        let read = start + self.below(len as usize / 512) as u64 * 256;
        if self.below(3) > 0 {
            root_size::learned(compute == 1, read, 64 * (1 + self.below(16) as u64));
        }
        call!(this, slot::READ_VIEW[compute], Set, u32::from(ROOT_READ), read);
        self.block(this, compute);
        for _ in 0..1 + self.below(2) {
            self.extra.asked[k].set(self.extra.asked[k].get() + 1);
            self.runs(this, family.call, compute);
        }
        if let Some((made, place)) = brief {
            self.extra.let_go(made, place);
        }
        if let Some((made, _)) = brief_buffer {
            release(made);
        }
    }

    fn block(&mut self, this: This, compute: usize) {
        type Allocate = extern "system" fn(This, u32, u32) -> *mut u8;
        let values: [u32; 64] = std::array::from_fn(|_| self.word());
        let block = if self.below(3) == 0 {
            call!(this, 148, Allocate, 256, 256)
        } else {
            self.hand.bytes(256) as *mut u8
        };
        unsafe { block.cast::<[u32; 64]>().write(values) };
        call!(this, slot::BLOCK_VIEW[compute], extern "system" fn(This, u32, u64), u32::from(ROOT_BLOCK), block as u64);
    }

    fn runs(&mut self, this: This, how: Call, compute: usize) {
        let (arguments, _, len) = self.world.owned[self.below(self.world.owned.len())];
        let offset = self.below(len as usize / 16 - 8) as u64 * 4;
        let counted = self.below(4) == 0;
        let [x, y, z] = std::array::from_fn(|_| 1 + self.below(9) as u32);
        match how {
            Call::Dispatch if self.below(3) == 0 => {
                call!(this, newer(78), extern "system" fn(This, u32, u32, u32, u32), x, y, z, 0)
            }
            Call::Dispatch => call!(this, slot::DISPATCH, extern "system" fn(This, u32, u32, u32), x, y, z),
            Call::Mesh => call!(this, slot::MESH, extern "system" fn(This, u32, u32, u32), x, y, z),
            Call::Vertices if self.below(3) == 0 => {
                call!(this, 13, extern "system" fn(This, u32, u32, u32, i32, u32), 3 * x, y, z, 5, 6)
            }
            Call::Vertices => call!(this, slot::DRAW, extern "system" fn(This, u32, u32, u32, u32), 3 * x, y, z, 1),
            Call::MeshIndirect | Call::DispatchIndirect => call!(
                this,
                slot::INDIRECT,
                extern "system" fn(This, This, u32, This, u64, This, u64),
                self.script.signatures[compute] as This,
                if counted { 3 } else { 1 },
                arguments as This,
                offset,
                if counted { self.world.owned[x as usize].0 as This } else { NOTHING },
                if counted { u64::from(y) * 4 } else { 0 }
            ),
        }
    }

    fn moves(&mut self, this: This) {
        let turn = self.below(1000);
        let count = 1 + self.below(3);
        let back = turn % 2;
        let sides = |a: [u32; 2]| [a[back], a[1 - back]];
        let textures: Vec<TextureMove> = (0..count)
            .map(|k| TextureMove {
                sync: sides([0x80, 0x1000]),
                access: sides([0x10, 0x80]),
                layout: sides([3, 6]),
                resource: self.world.written[(turn / 2 * 3 + k) % self.world.written.len()],
                sub: [u32::MAX, 0, 0, 0, 0, 0],
                flags: [0; 2],
            })
            .collect();
        let owned = self.world.owned[turn % self.world.owned.len()].0 as u64;
        let buffers = [[0x80 | 0x1000 << 32, 0x10 | 0x80 << 32, owned, 0, u64::MAX]];
        let whole = [[0x80u32, 0x1000, 0x10, 0x80]];
        type Groups = extern "system" fn(This, u32, *const Group);
        lent(&textures, |textures| {
            lent(&buffers, |buffers| {
                lent(&whole, |whole| {
                    let groups = [
                        Group { kind: 1, count: count as u32, records: textures as usize },
                        Group { kind: 2, count: 1, records: buffers as usize },
                        Group { kind: 0, count: 1, records: whole as usize },
                        Group { kind: 1, count: 1, records: 0 },
                    ];
                    lent(&groups, |groups| call!(this, slot::BARRIERS, Groups, 1 + turn as u32 % 4, groups))
                })
            })
        });
    }

    fn older_moves(&mut self, this: This) {
        let every = u32::MAX as usize;
        let of: Vec<[usize; 4]> = (0..1 + self.below(3))
            .map(|_| {
                let picture = self.extra.pictures[self.below(self.extra.pictures.len())] as usize;
                match self.below(4) {
                    0 => [2, picture, 0, 0],
                    1 => [2, 0, 0, 0],
                    2 => [0, picture, every | 8 << 32, 4],
                    _ => [0, picture, every | 4 << 32, 8],
                }
            })
            .collect();
        let said = lent(&of, |at| call!(this, 26, extern "system" fn(This, u32, *const [usize; 4]) -> u32, of.len() as u32, at));
        assert_eq!(said, 0);
    }

    fn sets_targets(&mut self, this: This) {
        let (count, one_range) = (self.below(5) as u32, self.below(2) as i32);
        let first = self.below(8) as u32;
        let step = if one_range != 0 { 1 } else { 2 };
        let handles: Vec<u64> = (0..count).map(|k| self.extra.target(first + k * step, (self.window + k as usize) % 5)).collect();
        let depth = (self.below(2) == 0).then(|| self.extra.depth(first, 0));
        type Targets = extern "system" fn(This, u32, *const u64, i32, *const u64);
        lent(&handles, |handles| {
            lent(depth.as_slice(), |at| {
                let at = if depth.is_some() { at } else { std::ptr::null() };
                call!(this, 50, Targets, count, handles, one_range, at)
            })
        });
        for k in 0..count {
            self.extra.target(first + k * step, HAIR);
        }
        self.extra.depth(first, 1);
    }

    fn clears(&mut self, this: This) {
        let rects: Vec<[i32; 4]> = (0..self.below(3) as i32).map(|k| [k, k, 16 + k, 32]).collect();
        let picture = self.below(5);
        let colour = [0.25, 0.5, self.below(9) as f32, 1.0];
        type Colour = extern "system" fn(This, u64, *const [f32; 4], u32, *const [i32; 4]);
        type Depth = extern "system" fn(This, u64, u32, f32, u8, u32, *const [i32; 4]);
        lent(&rects, |at| {
            if picture < 3 {
                let handle = self.extra.target(15, picture);
                lent(&[colour], |colour| call!(this, 52, Colour, handle, colour, rects.len() as u32, at));
                self.extra.target(15, HAIR);
            } else {
                let handle = self.extra.depth(15, 0);
                call!(this, 51, Depth, handle, 1, 0.75, 3, rects.len() as u32, at);
                self.extra.depth(15, 1);
            }
        });
    }

    fn copies(&mut self, this: This) {
        let extra = self.extra;
        let [a, b] = [0, 1].map(|k| (self.below(2) + 2 * k) % 4);
        type Buffer = extern "system" fn(This, This, u64, This, u64, u64);
        type Region = extern "system" fn(This, *const Location, u32, u32, u32, *const Location, *const [u32; 6]);
        type Whole = extern "system" fn(This, This, This);
        let at = self.below(64) as u64 * 256;
        match self.below(8) {
            0 => call!(this, 15, Buffer, extra.buffers[a], at, extra.buffers[b], 512, 256),
            1 => call!(this, 17, Whole, extra.pictures[a], extra.pictures[b]),
            2 => call!(this, newer(84), extern "system" fn(This, This, This, u32), extra.pictures[a], extra.pictures[b], 0),
            3 => {
                let (_, to, _) = self.world.owned[self.below(self.world.owned.len())];
                let (_, from, _) = self.world.owned[self.below(self.world.owned.len())];
                call!(this, newer(60), extern "system" fn(This, u64, u64, u64, u32), to, from + 1024, 256, 0);
            }
            4 => {
                let cut = [4, 4, 0, 20, 36, 1];
                let both = [Location::whole(extra.pictures[a]), Location::whole(extra.pictures[b])];
                lent(&both, |both| lent(&[cut], |cut| call!(this, 16, Region, both, 8, 8, 0, both.wrapping_add(1), cut)));
            }
            5 => {
                let rows = extra.rows();
                let value = self.word();
                rows.iter_mut().zip(value..).for_each(|(row, value)| *row = [value; 64]);
                let both = [Location::whole(extra.pictures[HAIR]), Location::rows(extra.buffers[0], 0)];
                lent(&both, |both| call!(this, 16, Region, both, 0, 0, 0, both.wrapping_add(1), std::ptr::null()));
                rows.fill([!value; 64]);
            }
            6 => {
                let made = buffer_at(extra.place(), BUFFER_BYTES);
                call!(this, 15, Buffer, made, 0, extra.buffers[b], at, 512);
                let both = [Location::whole(extra.pictures[a]), Location::rows(made, 256)];
                lent(&both, |both| call!(this, 16, Region, both, 0, 0, 0, both.wrapping_add(1), std::ptr::null()));
                release(made);
            }
            _ => {
                let place = extra.place();
                let made = object_at(place, &picture());
                call!(this, 17, Whole, made, extra.pictures[a]);
                call!(this, 17, Whole, extra.pictures[b], made);
                extra.let_go(made, place);
            }
        }
    }

    fn asks(&mut self, this: This) {
        let at = self.below(8) as u32 * 8;
        type Query = extern "system" fn(This, This, u32, u32);
        call!(this, 28, Query, self.extra.queries, 1, at);
        self.work(this);
        call!(this, 29, Query, self.extra.queries, 1, at);
        type Resolve = extern "system" fn(This, This, u32, u32, u32, This, u64);
        call!(this, 30, Resolve, self.extra.queries, 1, at, 1, self.extra.buffers[0], u64::from(at) * 8);
    }

    fn writes(&mut self, this: This) {
        let at = self.extra.marks.as_ptr() as u64 + self.below(MARKS) as u64 * 8;
        let value = self.word();
        if self.below(2) == 0 {
            call!(this, newer(69), extern "system" fn(This, u64, u32, u32, u32), at, value, 0, 0);
        } else {
            call!(this, newer(70), extern "system" fn(This, u64, u64, u32, u32), at, u64::from(value) << 20, 0, 0);
        }
        if self.waits && self.below(3) == 0 {
            const ALWAYS: u32 = 8;
            let met = (&raw const MET) as u64;
            if value % 2 == 0 {
                call!(this, newer(71), extern "system" fn(This, u64, u32, u32, u32, u32), met, ALWAYS, 7, u32::MAX, 0);
            } else {
                call!(this, newer(72), extern "system" fn(This, u64, u32, u64, u32), met + 8, ALWAYS, 7, 0);
            }
        }
    }

    fn states(&mut self, this: This) {
        type Many<T> = extern "system" fn(This, u32, *const T);
        let count = 1 + self.below(4);
        let (vertices, memory) = (self.world.owned[self.below(self.world.owned.len())], self.hand.bytes(256));
        match self.below(11) {
            0 => {
                let all: Vec<[f32; 6]> = (0..count).map(|k| [k as f32, 0.0, 64.0, 32.0 + self.below(9) as f32, 0.0, 1.0]).collect();
                lent(&all, |at| call!(this, slot::VIEWPORTS, Many<[f32; 6]>, count as u32, at));
            }
            1 => {
                let all: Vec<[i32; 4]> = (0..count).map(|k| [k as i32, 0, 64, 32 + self.below(9) as i32]).collect();
                lent(&all, |at| call!(this, slot::SCISSORS, Many<[i32; 4]>, count as u32, at));
            }
            2 => {
                let factor = [self.below(9) as f32, 0.5, 0.25, 1.0];
                lent(&[factor], |at| call!(this, 23, extern "system" fn(This, *const [f32; 4]), at));
            }
            3 => call!(this, 24, extern "system" fn(This, u32), count as u32),
            4 => call!(this, newer(68), extern "system" fn(This, f32, f32), 0.0, 0.25 * count as f32),
            5 => call!(this, slot::TOPOLOGY, extern "system" fn(This, u32), [1, 3, 4, 5][count - 1]),
            6 => {
                let view = [(vertices.1, 1024u32, DXGI_FORMAT_R16_UINT.0 as u32)].map(|(at, len, form)| [at, u64::from(len) | u64::from(form) << 32]);
                lent(&view, |at| {
                    let at = if count == 4 { std::ptr::null() } else { at };
                    call!(this, 47, extern "system" fn(This, *const [u64; 2]), at)
                });
            }
            7 => {
                let all: Vec<[u64; 2]> = (0..count as u64).map(|k| [memory + 64 * k, 64 | (16 << 32)]).collect();
                lent(&all, |at| {
                    let at = if self.below(4) == 0 { std::ptr::null() } else { at };
                    call!(this, 48, extern "system" fn(This, u32, u32, *const [u64; 2]), count as u32 - 1, count as u32, at)
                });
            }
            8 => {
                let both = [self.below(3) as u32, 1];
                lent(&[both], |at| {
                    let at = if count == 1 { std::ptr::null() } else { at };
                    call!(this, newer(124), extern "system" fn(This, u32, *const [u32; 2]), 0, at)
                });
            }
            9 => call!(this, 142, extern "system" fn(This, u64), 0),
            _ => {
                let compute = self.below(2);
                let value = self.word();
                call!(this, [38, 37][compute], extern "system" fn(This, u32, u32, u32), u32::from(WORDS), value, count as u32);
            }
        }
    }

    fn step(&mut self, this: This) {
        match self.below(30) {
            0..=9 => self.work(this),
            10..=12 => self.moves(this),
            13 => self.older_moves(this),
            14..=18 => self.states(this),
            19 | 20 => self.sets_targets(this),
            21 => self.clears(this),
            22..=24 => self.copies(this),
            25 => self.asks(this),
            26 => self.writes(this),
            27 => {
                let name = PHASE_NAMES.get(self.below(4)).copied();
                name_guest_phase(name);
            }
            28 => {
                in_skinning(self.below(2) == 0);
            }
            _ => {
                type Sync = extern "system" fn(This, u32, u32, u64, u64);
                call!(this, newer(129 + self.below(2)), Sync, 0, 0, 0, 0);
            }
        }
        notes::pause(&mut self.hand.dice.0);
    }

    fn record(&mut self, this: This, steps: usize) {
        type Reset = extern "system" fn(This, This, This) -> i32;
        notes::here(self.below(4) > 0);
        assert_eq!(call!(this, slot::RESET, Reset, self.script.allocator as This, NOTHING), 0);
        let heaps = [self.world.heap as This, self.world.samplers as This];
        lent(&heaps, |heaps| call!(this, slot::HEAPS, extern "system" fn(This, u32, *const This), 2, heaps));
        (0..steps).for_each(|k| {
            at(4, k);
            self.step(this);
        });
        assert_eq!(call!(this, slot::CLOSE, extern "system" fn(This) -> i32), 0);
    }
}

fn rewrites_what_it_showed(actor: &mut Actor, this: This) {
    type Reset = extern "system" fn(This, This, This) -> i32;
    notes::here(true);
    assert_eq!(call!(this, slot::RESET, Reset, actor.script.allocator as This, NOTHING), 0);
    for k in 0..400 {
        let table = actor.hand.fill(&PASS, actor.world.pass, 0, false);
        call!(this, slot::TABLE[0], extern "system" fn(This, u32, u64), u32::from(PASS_AT), table);
        if k % 2 == 0 {
            unsafe { (table as *mut [u64; 4]).write([0; 4]) };
        } else {
            let last = title::read_record(table + 32 * (u64::from(PASS.entries()) - 1));
            if let Some((block, _)) = title::constants_in(&last).filter(|(at, _)| *at != 0) {
                unsafe { *(block as *mut u32) ^= 1 };
            }
        }
    }
    assert_eq!(call!(this, slot::CLOSE, extern "system" fn(This) -> i32), 0);
    list::all_done();
}

fn programs(world: &World) -> HashMap<usize, heard::Program> {
    let told = |program: This| {
        let made = crate::pipeline::host_pipeline(program).expect("a host pipeline");
        let mut told = heard::Program { compute: made.compute, lists: Vec::new(), views: HashMap::new() };
        for stage in &made.stages {
            let through = stage.root_srvs.iter().find(|&&(slot, _)| slot == SLOT_TABLES).map(|&(_, param)| param);
            let offsets = stage.translated().host.user_data.iter().filter(|word| word.root == RootType::Table);
            told.lists.extend(offsets.map(|word| {
                let table = stage.plan.tables.iter().find(|table| table.slot == word.slot).expect("a table of the program");
                let (words, _) = stage.user_data.expect("the words of the program");
                let through = through.expect("the view its lists are read through");
                let read = match stage.translated().lists_read() {
                    Some(reads) => reads.entries().into_iter().filter(|(slot, _)| *slot == word.slot).map(|(_, k)| k).collect(),
                    None => (0..table.named.len() as u32).collect(),
                };
                heard::List { through, word: (words, word.index), read }
            }));
            let alone = stage.promoted_table_srvs.iter().chain(&stage.promoted_table_uavs).map(|single| (single.4, 1));
            let together = stage.promoted_bundle.iter().chain(&stage.promoted_uav_bundle).map(|run| (run.param, run.count.into()));
            let roots = stage.root_srvs.iter().chain(&stage.root_uavs).map(|&(_, param)| (param, 1));
            told.views.extend(alone.chain(together).chain(roots));
        }
        (made.pso.as_raw() as usize, told)
    };
    let mut all = HashMap::new();
    for program in world.programs.iter().flatten() {
        let (made, told) = told(program.this as This);
        assert!(all.get(&made).is_none_or(|other| *other == told), "two programs share a pipeline and read other entries");
        all.insert(made, told);
    }
    all
}

fn brief(view: Option<Written>) -> Option<[u32; 10]> {
    match view {
        Some(Written::Read(_, Some(desc))) if desc[1] == D3D12_SRV_DIMENSION_TEXTURE2D.0 as u32 && desc[BRIEF] != 0 => Some(desc),
        _ => None,
    }
}

fn the_same_view(a: Option<Written>, b: Option<Written>) -> bool {
    a == b || brief(a).is_some() && brief(a) == brief(b)
}

fn families(world: &World) -> HashMap<usize, usize> {
    let made = |this: usize| crate::pipeline::host_pipeline(this as This).expect("a host pipeline").pso.as_raw() as usize;
    world.programs.iter().enumerate().flat_map(|(k, of)| of.iter().map(move |program| (made(program.this), k))).collect()
}

fn family_of(call: &Heard, families: &HashMap<usize, usize>) -> Option<usize> {
    let at = call.args.iter().position(|arg| matches!(arg, Arg::Of("pipeline", _)))?;
    if let Arg::Object(made) = &call.args[at + 1] { families.get(made).copied() } else { None }
}

fn alike<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> u64 {
    let part = a.len().max(b.len()).div_ceil(u64::BITS as usize).max(1);
    let parts = a.chunks(part).zip(b.chunks(part)).enumerate();
    let equal = parts.filter(|(_, (a, b))| a.len() == b.len() && a.iter().zip(*b).all(|(a, b)| same(a, b)));
    equal.fold(0, |all, (k, _)| all | 1 << k)
}

#[derive(Default)]
struct Relation {
    there: HashMap<(usize, u64), (usize, u64)>,
    back: HashMap<(usize, u64), (usize, u64)>,
}

impl Relation {
    fn go_together(&mut self, a: (usize, u64), b: (usize, u64)) -> bool {
        *self.there.entry(a).or_insert(b) == b && *self.back.entry(b).or_insert(a) == a
    }

    fn resources(&mut self, a: (usize, &Seen), b: (usize, &Seen)) -> bool {
        a.0 == b.0 || a.0 != 0 && b.0 != 0 && a.1 == b.1 && self.go_together((a.0, u64::MAX), (b.0, u64::MAX))
    }

    fn contents(a: &Seen, b: &Seen, needed: u64) -> Option<u64> {
        let same = match (a, b) {
            (Seen::Bytes(a), Seen::Bytes(b)) => alike(a, b, |(a, seen), (b, shown)| {
                a == b || (a ^ b) & !TABLE_SLOT_MASK == 0 && seen.is_some() && the_same_view(*seen, *shown)
            }),
            (Seen::Views(a), Seen::Views(b)) => alike(a, b, |&a, &b| the_same_view(a, b)),
            _ => return None,
        };
        (needed & !same == 0).then_some(same)
    }

    fn same(&mut self, a: (&Arg, &Seen), b: (&Arg, &Seen), known: u64) -> Option<u64> {
        const FIRST_WORDS: u64 = 0xF;
        let same = match (a.0, b.0) {
            (Arg::Resource(of), Arg::Resource(other)) => self.resources((*of, a.1), (*other, b.1)),
            (Arg::Memory(at), Arg::Memory(other)) => match (a.1, b.1) {
                (Seen::Nothing, Seen::Nothing) => at == other,
                (Seen::Held(of, at), Seen::Held(other, bt)) => {
                    at == bt && (of == other || self.go_together((*of, u64::MAX), (*other, u64::MAX)))
                }
                (a, b) => return Self::contents(a, b, known & FIRST_WORDS),
            },
            (Arg::From(of, at, bytes), Arg::From(other, bt, others)) => match (a.1, b.1) {
                _ if bytes != others => false,
                (Seen::Bytes(_), _) => return Self::contents(a.1, b.1, known),
                _ => at == bt && self.resources((*of, a.1), (*other, b.1)),
            },
            (Arg::Into(a, at), Arg::Into(b, bt)) => (a, at) == (b, bt) || self.go_together((*a, *at), (*b, *bt)),
            (Arg::Landing(a), Arg::Landing(b)) => a == b || self.go_together((0, *a), (0, *b)),
            (Arg::Query(a, at), Arg::Query(b, bt)) => (a, at) == (b, bt) || self.go_together((*a, (*at).into()), (*b, (*bt).into())),
            (Arg::Table(at), Arg::Table(other)) => match (a.1, b.1) {
                (Seen::Nothing, Seen::Nothing) => at == other,
                (a, b) => return Self::contents(a, b, known),
            },
            (Arg::Target(Some((of, desc))), Arg::Target(Some((other, others)))) => {
                desc == others && self.resources((*of, a.1), (*other, b.1))
            }
            (a, b) => a == b,
        };
        same.then_some(0)
    }

    fn compare(one: &[Heard], other: &[Heard], known: Option<&[Vec<u64>]>, differences: &mut Differences) -> Vec<Vec<u64>> {
        let mut relation = Relation::default();
        let mut found = Vec::new();
        for (k, (a, b)) in one.iter().zip(other).enumerate() {
            let near = || {
                let some = |calls: &[Heard]| {
                    let near = &calls[k.saturating_sub(4)..(k + 6).min(calls.len())];
                    near.iter().map(|call| format!("\n    {}", call.short())).collect::<String>()
                };
                format!("call {k} of {} and {}:{}\n  and{}", one.len(), other.len(), some(one), some(other))
            };
            let (set, others) = (a.set(), b.set());
            if a.name == b.name && set != others {
                let alone = |these: &[&Arg], those: &[&Arg]| these.iter().filter(|of| !those.contains(of)).map(|of| format!("{of:?}")).collect();
                let [here, there]: [Vec<String>; 2] = [alone(&set, &others), alone(&others, &set)];
                differences.note(format!("{}, {here:?} against {there:?}", a.name), near);
                found.push(vec![0; a.args.len()]);
                continue;
            }
            if a.name != b.name || a.args.len() != b.args.len() {
                differences.note(format!("{} of {} in place of {} of {}", b.name, b.args.len(), a.name, a.args.len()), near);
                return found;
            }
            let lengths = (0..a.args.len()).map(|n| {
                let known = known.map_or(0, |known| known.get(k).map_or(0, |of| of[n]));
                let same = relation.same((&a.args[n], &a.seen[n]), (&b.args[n], &b.seen[n]), known);
                same.unwrap_or_else(|| {
                    differences.note(a.what(n), || format!("{}\n  the values: {}\n  and {}", near(), a.told(n), b.told(n)));
                    0
                })
            });
            found.push(lengths.collect());
        }
        if one.len() != other.len() {
            differences.note("the number of calls".into(), || format!("{} and {}", one.len(), other.len()));
        }
        found
    }
}

fn each_in_memory_of_its_own(calls: &[Heard]) {
    let (mut list, mut whose) = (0, HashMap::new());
    for call in calls {
        list += u32::from(call.name == "list");
        for arg in call.args.iter().filter(|_| call.name == heard::LISTS) {
            let &Arg::From(chunk, ..) = arg else { panic!("{arg:?}") };
            assert_eq!(*whose.entry(chunk).or_insert(list), list, "two lists write those of their tables in one place");
        }
    }
}

static AT: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn at(which: usize, now: usize) {
    AT[which].store(now as u64, Relaxed);
}

unsafe extern "system" fn fell(info: *const EXCEPTION_POINTERS) -> i32 {
    let record = unsafe { &*(*info).ExceptionRecord };
    let [doing, round, way, list, step] = AT.each_ref().map(|at| at.load(Relaxed));
    eprintln!(
        "{:?} fell, code {:#x}, at {:?} on {:#x}; doing {doing}, round {round}, way {way}, list {list}, step {step}\n{}",
        std::thread::current().name(),
        record.ExceptionCode,
        record.ExceptionAddress,
        record.ExceptionInformation[1],
        std::backtrace::Backtrace::force_capture()
    );
    1
}

fn one_thread_more(asks: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut dice = 0x510E_527F_ADE6_82D1;
        loop {
            if asks.load(Relaxed) {
                list::all_done();
            }
            notes::pause(&mut dice);
        }
    });
}

fn landed() {
    let sent = crate::host::started();
    let since = Instant::now();
    while crate::host::finished() < sent {
        assert!(since.elapsed() < Duration::from_secs(20), "a submission that does not land");
        std::thread::yield_now();
    }
}

#[test]
fn lists_whose_calls_are_noted_ask_the_card_for_the_same() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "lists_whose_calls_are_noted_ask_the_card_for_the_same", false);
    }
    ask_the_card_for_the_same(Compared::Noted);
}

#[test]
fn noted_lists_recorded_by_the_stream_threads_ask_the_card_for_the_same() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "noted_lists_recorded_by_the_stream_threads_ask_the_card_for_the_same", false);
    }
    ask_the_card_for_the_same(Compared::NotedByTheStreams);
}

#[test]
fn draws_whose_tables_lists_are_made_in_one_pass_ask_the_card_for_the_same() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "draws_whose_tables_lists_are_made_in_one_pass_ask_the_card_for_the_same",
            false,
        );
    }
    ask_the_card_for_the_same(Compared::InOnePass);
    println!("{} programs' lists made in one pass", MADE_IN_ONE_PASS.get());
    assert!(MADE_IN_ONE_PASS.get() > 20 * ROUNDS as u64);
}

#[test]
fn draws_given_their_constants_and_bytes_at_once_ask_the_card_for_the_same() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "draws_given_their_constants_and_bytes_at_once_ask_the_card_for_the_same",
            false,
        );
    }
    ask_the_card_for_the_same(Compared::GivenAtOnce);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Compared {
    Noted,
    NotedByTheStreams,
    InOnePass,
    GivenAtOnce,
}

fn ask_the_card_for_the_same(compared: Compared) {
    let (by_the_streams, in_one_pass) = (compared == Compared::NotedByTheStreams, compared == Compared::InOnePass);
    let given_at_once = compared == Compared::GivenAtOnce;
    let none_noted = in_one_pass || given_at_once;
    let settings = [
        ("COROQ_D3D12_WARP", "1"),
        ("COROQ_GPU_UPLOAD_HEAPS", "1"),
        ("COROQ_DEFERRED_RECORD", if by_the_streams { "1" } else { "0" }),
        ("COROQ_GPU_MARKERS", "0"),
        ("COROQ_GPU_TIMING", "0"),
    ];
    for (name, value) in settings {
        unsafe { std::env::set_var(name, value) };
    }
    unsafe { std::env::remove_var("COROQ_CARD_TIMES") };
    if std::env::var_os("COROQ_LIST_TRANSLATORS").is_none() {
        unsafe { std::env::set_var("COROQ_LIST_TRANSLATORS", "3") };
    }
    super::card::empty_of(&heard::HEARD, false);
    crate::host::install_warp();
    ledger::keep();
    super::newer_device();
    root_size::hooked();
    unsafe { SetUnhandledExceptionFilter(Some(fell)) };
    let world = World::new();
    let script = Script::new(&CITY);
    let extra = Extra::new();
    crate::textures::hair_tables::named_for_test(extra.pictures[HAIR] as usize);
    let views = title::heap(world.heap as This).host().expect("the title's view heap");
    let every = unsafe { views.heap.GetDesc() }.NumDescriptors;
    let [first, next, end] = [0, 1, every].map(|k| views.gpu_handle(k).ptr);
    let slot = move |at: u64| (first..end).contains(&at).then(|| (at - first) / (next - first));
    let count = (end - first) / (next - first);
    let view = move |slot: u64| {
        let views = title::heap(world.heap as This).host().expect("the title's view heap");
        (slot < count).then(|| ledger::written(views.slot_for_test(slot as u32).0)).flatten()
    };
    heard::keep(Box::new(slot), Box::new(view), programs(&world));
    let ways: Vec<(bool, Vec<This>)> = [false, false, true, false]
        .into_iter()
        .map(|other| {
            let noted = other && !none_noted;
            let lists = (0..LISTS).map(|_| {
                let list = notes::made_as(noted, || {
                    made(|out| list::create_list(NOTHING, 0, 0, script.allocator as This, NOTHING, &PAGEABLE_IIDS[1], out))
                });
                call!(list, slot::CLOSE, extern "system" fn(This) -> i32);
                list
            });
            (noted, lists.collect())
        })
        .collect();
    let mut dice = Dice(0x6A09_E667_F3BC_C909);
    let mut own = Title::new();
    let (mut calls, mut contents, mut lists_read, mut sized, mut shown_a_while) = (0, [0u64; 3], [0u64; 3], 0, 0);
    let (families, mut asked, mut reached) = (families(&world), [0; KINDS], [0; KINDS]);
    let [mut control, mut noted_ones] = [(); 2].map(|()| Differences::default());
    let asks = Arc::new(AtomicBool::new(false));
    one_thread_more(Arc::clone(&asks));
    heard::taken();
    for round in 0..ROUNDS {
        crate::submission::frame::begun_for_test(1);
        crate::host::tick();
        world.begun(round as u64 + 1);
        let seed = dice.roll() | 1;
        let count = 1 + dice.below(LISTS as u32) as usize;
        let steps: Vec<usize> = (0..count).map(|_| dice.below(60) as usize).collect();
        let order = [[1, 2, 3], [2, 1, 3], [1, 3, 2]][round % 3];
        let mut heard_of: [Vec<Heard>; 4] = Default::default();
        let mut sizes_of: [Vec<Vec<(u32, u64)>>; 4] = Default::default();
        for way in std::iter::once(0).chain(order) {
            let (noted, lists) = &ways[way];
            IN_ONE_PASS.set(in_one_pass && way == 2);
            GIVEN_AT_ONCE.set(given_at_once && way == 2);
            let mut hand = Hand::new(&world, &script, &mut own, 0, round as u64);
            hand.dice = Dice(seed);
            let mut actor = Actor { world: &world, script: &script, extra: &extra, hand, window: round * 37, waits: round % 4 == 3 };
            name_guest_phase(None);
            in_skinning(false);
            extra.brief.set(0);
            extra.asked.iter().for_each(|of| of.set(0));
            asks.store(round % 2 == 1, Relaxed);
            [(0, 0), (1, round), (2, way)].into_iter().for_each(|(which, now)| at(which, now));
            for (k, (list, steps)) in lists.iter().zip(&steps).enumerate() {
                at(3, k);
                actor.record(*list, *steps);
            }
            asks.store(false, Relaxed);
            at(0, 1);
            if round % 3 == 0 {
                list::all_done();
                assert!(lists.iter().all(|&list| !notes::owes(list)), "a list still owes calls made before");
            }
            assert!(*noted || !notes::owes(lists[0]));
            let queue = script.queue as This;
            call!(queue, slot::EXECUTE, extern "system" fn(This, u32, *const This), count as u32, lists.as_ptr());
            landed();
            heard_of[way] = heard::taken();
            each_in_memory_of_its_own(&heard_of[way]);
            sizes_of[way] = notes::sizes(&lists[..count]);
        }
        at(0, 2);
        assert!(sizes_of[2..].iter().all(|sizes| *sizes == sizes_of[1]), "the views of round {round} are of other sizes: {sizes_of:?}");
        sized += sizes_of[2].iter().flatten().filter(|(_, size)| *size > 0).count();
        let [_, first, noted, last] = &heard_of;
        let known = Relation::compare(first, last, None, &mut control);
        let found = Relation::compare(first, noted, Some(&known), &mut noted_ones);
        calls += noted.len();
        for (known, found) in known.iter().flatten().zip(found.iter().flatten()).filter(|(known, _)| **known > 0) {
            contents[0] += 1;
            contents[1] += u64::from(known.count_ones());
            contents[2] += u64::from((found & known).count_ones());
        }
        asked.iter_mut().zip(&extra.asked).for_each(|(all, of)| *all += of.get());
        noted.iter().filter(|call| call.name == heard::IN_EFFECT).filter_map(|call| family_of(call, &families)).for_each(|k| reached[k] += 1);
        shown_a_while += noted.iter().flat_map(|call| &call.seen).map(|seen| match seen {
            Seen::Bytes(words) => words.iter().filter(|(_, view)| brief(*view).is_some()).count(),
            Seen::Views(views) => views.iter().filter(|view| brief(**view).is_some()).count(),
            _ => 0,
        }).sum::<usize>();
        for (k, call) in first.iter().enumerate().filter(|(_, call)| call.name == heard::LISTS) {
            let entries = call.seen.iter().map(|seen| if let Seen::Bytes(words) = seen { words.len().min(64) as u64 } else { 0 });
            lists_read[0] += entries.sum::<u64>();
            for (counted, of) in lists_read[1..].iter_mut().zip([&known, &found]) {
                *counted += of.get(k).map_or(0, |of| of.iter().map(|same| u64::from(same.count_ones())).sum::<u64>());
            }
        }
    }
    if !none_noted {
        let changed = notes::changed();
        let hand = Hand::new(&world, &script, &mut own, 0, ROUNDS as u64);
        rewrites_what_it_showed(&mut Actor { world: &world, script: &script, extra: &extra, hand, window: 0, waits: false }, ways[2].1[0]);
        let told = notes::changed();
        println!("{changed:?} tables, and constants, changed before the end of their list, {told:?} once they are changed on purpose");
        assert!(changed == [0; 2] && told.iter().all(|&told| told > 0), "what changes is not told, or what does not is");
    }
    println!("{calls} calls of the other lists as those of lists recorded at once; {contents:?} contents read, their length, the same");
    println!("{lists_read:?} entries of the tables' lists read by the draws, the same in two lists recorded at once, in the other one");
    println!("{sized} root views of a size the title gave, the same");
    let each = (0..KINDS).map(|k| format!("{} {} of {}", FAMILIES[k].name, reached[k], asked[k])).collect::<Vec<_>>();
    println!("draws and dispatches of the other lists that reached the card: {}", each.join("; "));
    let [waited, later] = notes::ends();
    let ends = waited + later;
    println!(
        "{shown_a_while} views, read by the draws, of a texture let go right after them; {waited} ends that waited for noted \
         calls, {later} that came after them without a wait"
    );
    assert_eq!(notes::looked_for_late(), 0, "a call noted before an object ended looked for it at its address after");
    println!("noted: {}", notes::counts(ROUNDS as f64));
    let streams = heard::by_the_streams();
    println!("{streams} calls to the card made by the threads that record the lists later");
    assert_eq!(streams > calls as u64, by_the_streams, "the lists were not recorded by the threads they should be");
    control.told("two lists recorded at once");
    noted_ones.told("the other list");
    assert!(control.none() && noted_ones.none(), "the lists did not ask for the same");
    assert!(calls > 50 * ROUNDS && sized > ROUNDS && contents[0] > 10 * ROUNDS as u64 && contents[2] * 10 > contents[1] * 9);
    let tenths = |k: usize| if matches!(FAMILIES[k].call, Call::Vertices) { 6 } else { 9 };
    let few: Vec<_> = (0..KINDS).filter(|&k| reached[k] < ROUNDS || reached[k] * 10 < asked[k] * tenths(k)).map(|k| FAMILIES[k].name).collect();
    assert!(few.is_empty(), "draws of these kinds are left out before they reach the card: {few:?}");
    assert!(
        shown_a_while > ROUNDS && (none_noted || ends > ROUNDS as u64),
        "no object ends while calls that use it are still to be carried out"
    );
    assert!(lists_read[0] > 100 * ROUNDS as u64 && lists_read[1] * 100 > lists_read[0] * 95 && lists_read[2] * 100 > lists_read[0] * 95);
}

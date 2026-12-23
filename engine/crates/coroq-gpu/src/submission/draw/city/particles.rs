// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::_rdtsc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use coroq_shader::emit::{HostShader, SLOT_SHIFTS, SLOT_TABLES, USER_GROUP_BASE, USER_PROMOTED_SRV_SHIFTS, UserData};
use coroq_shader::{HwStage, ResourceType, RootType, UsedResource};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::title_for_test::{Dice, NOTHING, PLANE, Streamed, made, object, stream, texture, view_heap, words};
use super::record::{Script, call, cycles_per_ms, slot};
use super::stacks::{self, Stacks};
use super::world::{self, BINDLESS, Record, World};
use super::{Said, card, middle, newer_device, number};
use crate::device::object::This;
use crate::pipeline::Shader;
use crate::submission::list::notes;
use crate::submission::tablefill::{self, persistent_tables};
use crate::submission::{descriptor as title, list};
use crate::textures::resource::PAGEABLE_IIDS;

const STANDING: u8 = 0;
const OWN: u8 = 1;
const WORDS: u8 = 2;

const STANDING_ENTRIES: u32 = 258;
const STANDING_AT: u64 = 70_000;
const FRAMES_AHEAD: u64 = 3;
const PICTURES: usize = 8;
const PICTURES_AT: usize = 0x34_0000_0000;
const PICTURE_BYTES: usize = 4 << 20;
const RING_BYTES: u64 = 16 << 20;
const ROWS_AT: u64 = 12 << 20;
const RECORD: u64 = 32;
const SAME_FOR: u32 = 6;

const FLAT: u8 = 2;
const DEEP: u8 = 4;
const NUMBERS: u8 = 10;
const BYTES: u8 = 11;

const TABLE: RootType = RootType::Table;
const GROUP: RootType = RootType::Other(USER_GROUP_BASE);
const SHIFTS: RootType = RootType::Other(USER_PROMOTED_SRV_SHIFTS);

#[derive(Clone, Copy)]
enum Is {
    Object(u16),
    Lasting(u16),
    Ring(u16),
    Any(u16),
    Picture,
    Deep,
    Layers,
    Numbers,
    Stored(u16),
    StoredNumbers,
    OnStack(u32),
    Shared(u32),
    New(u32),
    Row(u32),
    Rule(u32),
}

impl Is {
    fn kind(self) -> ResourceType {
        match self {
            Is::Stored(_) | Is::StoredNumbers => ResourceType::Uav,
            Is::OnStack(_) | Is::Shared(_) | Is::New(_) | Is::Row(_) | Is::Rule(_) => ResourceType::Cbv,
            _ => ResourceType::Srv,
        }
    }
}

struct Program {
    name: &'static str,
    number: u64,
    own: &'static [Is],
    given: bool,
    user: &'static [(u32, RootType, u8)],
    blocks: &'static [(u8, u8, u32)],
    raw: &'static [(u8, u8, u32, u32)],
    views: &'static [(u8, u8, u32, u8)],
    bytes: u8,
    stores: &'static [(u8, u8, u32, u8)],
    roots: &'static [u8],
    picked: &'static [(u8, u32)],
    listed: &'static [u32],
    packed: bool,
}

const PROGRAMS: [Program; 4] = [
    Program {
        name: "moved",
        number: 0x6000_0000_0000_0001,
        own: &[
            Is::Object(0),
            Is::Object(3),
            Is::Object(5),
            Is::Lasting(9),
            Is::Deep,
            Is::Picture,
            Is::Picture,
            Is::Stored(1),
            Is::Stored(3),
            Is::Stored(5),
            Is::Stored(7),
            Is::OnStack(128),
        ],
        given: true,
        user: &[
            (4, TABLE, STANDING),
            (5, TABLE, OWN),
            (6, RootType::Constants, WORDS),
            (10, GROUP, 0),
            (11, SHIFTS, 0),
        ],
        blocks: &[(128, OWN, 11)],
        raw: &[(128, STANDING, 28, 448)],
        views: &[
            (0, OWN, 3, BYTES),
            (1, OWN, 1, BYTES),
            (2, STANDING, 83, BYTES),
            (3, STANDING, 32, BYTES),
            (4, OWN, 2, BYTES),
            (5, OWN, 5, FLAT),
            (6, OWN, 6, FLAT),
            (7, STANDING, 181, FLAT),
            (8, OWN, 4, DEEP),
            (9, STANDING, 123, DEEP),
            (10, STANDING, 153, FLAT),
            (11, STANDING, 155, DEEP),
            (12, STANDING, 183, FLAT),
            (13, OWN, 0, NUMBERS),
        ],
        bytes: 5,
        stores: &[(0, OWN, 9, BYTES), (1, OWN, 7, BYTES), (2, OWN, 8, BYTES), (3, OWN, 10, BYTES)],
        roots: &[128, SLOT_TABLES],
        picked: &[(STANDING, 147)],
        listed: &[147],
        packed: true,
    },
    Program {
        name: "drawn",
        number: 0x6000_0000_0000_0002,
        own: &[
            Is::Object(0),
            Is::Object(3),
            Is::Object(5),
            Is::Numbers,
            Is::Ring(6),
            Is::Object(7),
            Is::Lasting(9),
            Is::Picture,
            Is::Picture,
            Is::Stored(1),
            Is::Stored(3),
            Is::Stored(5),
            Is::Stored(7),
            Is::OnStack(128),
        ],
        given: true,
        user: &[(5, TABLE, OWN), (6, RootType::Constants, WORDS), (8, GROUP, 0), (9, SHIFTS, 0)],
        blocks: &[(128, OWN, 13)],
        raw: &[(128, OWN, 4, 16)],
        views: &[
            (0, OWN, 6, BYTES),
            (1, OWN, 1, BYTES),
            (2, OWN, 5, BYTES),
            (3, STANDING, 47, BYTES),
            (4, OWN, 0, BYTES),
            (5, OWN, 2, BYTES),
            (6, OWN, 7, FLAT),
            (7, OWN, 8, FLAT),
            (8, OWN, 3, NUMBERS),
        ],
        bytes: 6,
        stores: &[(0, OWN, 10, BYTES), (1, OWN, 9, BYTES), (2, OWN, 12, BYTES), (3, OWN, 11, BYTES)],
        roots: &[128],
        picked: &[],
        listed: &[],
        packed: false,
    },
    Program {
        name: "prepared",
        number: 0x6000_0000_0000_0003,
        own: &[
            Is::Object(0),
            Is::Object(3),
            Is::Ring(0),
            Is::Ring(6),
            Is::Ring(4),
            Is::Ring(5),
            Is::Picture,
            Is::Stored(1),
            Is::Stored(3),
            Is::Stored(5),
            Is::Stored(7),
            Is::Stored(9),
            Is::New(384),
            Is::Shared(480),
            Is::Row(736),
            Is::Rule(112),
            Is::New(16),
        ],
        given: false,
        user: &[(5, TABLE, OWN), (6, GROUP, 0), (7, SHIFTS, 0)],
        blocks: &[(128, OWN, 12), (129, OWN, 13), (130, OWN, 15), (131, OWN, 16)],
        raw: &[(128, OWN, 5, 64), (129, OWN, 3, 16), (130, OWN, 4, 76)],
        views: &[
            (0, STANDING, 48, BYTES),
            (1, OWN, 2, BYTES),
            (2, OWN, 1, BYTES),
            (3, STANDING, 44, BYTES),
            (4, OWN, 0, BYTES),
            (5, OWN, 6, FLAT),
        ],
        bytes: 5,
        stores: &[
            (0, OWN, 9, BYTES),
            (1, OWN, 10, BYTES),
            (2, OWN, 7, BYTES),
            (3, OWN, 8, BYTES),
            (4, OWN, 11, BYTES),
            (5, STANDING, 238, NUMBERS),
        ],
        roots: &[SLOT_TABLES, 128, 130, 129],
        picked: &[],
        listed: &[],
        packed: true,
    },
    Program {
        name: "lit, guarded",
        number: 0x2561_af95_77c4_7289,
        own: &[
            Is::Ring(1),
            Is::Numbers,
            Is::Numbers,
            Is::Object(3),
            Is::Object(5),
            Is::Ring(2),
            Is::Object(7),
            Is::Object(9),
            Is::Ring(3),
            Is::Lasting(9),
            Is::Ring(4),
            Is::Picture,
            Is::Stored(0),
            Is::Stored(2),
            Is::Shared(384),
            Is::Shared(576),
            Is::New(416),
            Is::Row(736),
            Is::Rule(112),
            Is::New(64),
            Is::New(16),
        ],
        given: false,
        user: &[(4, TABLE, STANDING), (5, TABLE, OWN), (8, GROUP, 0)],
        blocks: &[],
        raw: &[],
        views: &[],
        bytes: 0,
        stores: &[],
        roots: &[SLOT_TABLES, SLOT_SHIFTS],
        picked: &[],
        listed: &[
            0, 15, 18, 38, 48, 53, 60, 61, 63, 78, 100, 108, 109, 119, 129, 157, 162, 171, 172, 186, 197, 212, 217,
            253, 257,
        ],
        packed: false,
    },
];

fn standing(entry: u32) -> Is {
    match entry {
        0 | 15 | 28 | 32 | 38 | 44 | 47 | 48 | 53 | 60 | 61 | 63 | 83 => Is::Object(2 * entry as u16),
        18 | 78 => Is::Numbers,
        100 | 123 | 155 | 197 => Is::Deep,
        129 | 147 => Is::Layers,
        238 => Is::StoredNumbers,
        253 | 257 => Is::Shared(256),
        _ => Is::Any(entry as u16),
    }
}

fn layout(all: &[Is]) -> u64 {
    let of = |kind: ResourceType| -> Vec<u32> {
        (0..).zip(all).filter(|(_, is)| is.kind() == kind).map(|(k, _): (u32, _)| k << 16).collect()
    };
    let [reads, stores, blocks] = [ResourceType::Srv, ResourceType::Uav, ResourceType::Cbv].map(of);
    let count = |of: &Vec<u32>| u32::from(u8::try_from(of.len()).expect("few enough"));
    let mut words =
        vec![0, 0, all.len() as u32 | count(&reads) << 24, count(&stores) << 8 | count(&blocks) << 24, 0, 0];
    words.extend(reads.iter().chain(&stores).chain(&blocks));
    words.leak().as_ptr() as u64
}

fn stage(of: &Program) -> (HostShader, Vec<UsedResource>) {
    let named = of.blocks.iter().map(|b| (b.1, b.2)).chain(of.raw.iter().map(|r| (r.1, r.2)));
    let named = named.chain(of.views.iter().chain(of.stores).map(|v| (v.1, v.2)));
    let mut used: Vec<(u8, u32, ResourceType)> = (0..).zip(of.own).map(|(k, is)| (OWN, k, is.kind())).collect();
    let wide = named.filter(|n| n.0 == STANDING).map(|n| n.1).chain(of.listed.iter().copied());
    used.extend(wide.map(|entry| (STANDING, entry, standing(entry).kind())));
    used.sort_unstable_by_key(|u| (u.0, u.1));
    used.dedup();
    let used = (0..).zip(used).map(|(k, (slot, entry, kind))| UsedResource {
        kind,
        root: TABLE,
        table_offset_dwords: entry * 8,
        lower_bound: k,
        stride: 0,
        dwords: 8,
        user_data: 0,
        slot,
    });
    let host = HostShader {
        stage: HwStage::Cs,
        dxil: b"a program of the bench".to_vec(),
        user_data: of.user.iter().map(|&(index, root, slot)| UserData { index, slot, root, dword: 0 }).collect(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: of.blocks.iter().map(|b| b.0).collect(),
        root_srvs: of.roots.to_vec(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads: Vec::new(),
        slot_views: of.picked.to_vec(),
        direct_cbvs: Vec::new(),
        promoted_cbvs: of.blocks.to_vec(),
        promoted_srvs: of.raw.to_vec(),
        promoted_table_srvs: of.views.to_vec(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: of.stores.to_vec(),
        raw_uav_shift_base: of.bytes,
        packed_shifts: of.packed,
    };
    (host, used.collect())
}

struct Made {
    this: usize,
    layout: u64,
}

struct Particles<'a> {
    world: &'a World,
    script: &'a Script,
    programs: Vec<Made>,
    pictures: Vec<Record>,
    deep: Record,
    layers: Record,
    numbers: Record,
    stored_numbers: Record,
    plain: u64,
    list: usize,
}

unsafe impl Sync for Particles<'_> {}

struct Ring {
    slots: u64,
    bytes: u64,
    rows: u64,
    dice: Dice,
    picture: usize,
}

impl Ring {
    fn taken(at: &mut u64, bytes: u64, to: u64) -> u64 {
        let from = *at;
        *at += bytes.next_multiple_of(to);
        from
    }
}

fn block(at: u64, bytes: u32) -> Record {
    let mut record = Record::default();
    title::create_cbv(NOTHING, &[at as u32, (at >> 32) as u32, bytes, 0], std::ptr::from_mut(&mut record) as u64);
    record
}

impl<'a> Particles<'a> {
    fn new(world: &'a World, script: &'a Script) -> Particles<'a> {
        let mut dice = Dice(0x2545_F491_4F6C_DD1D);
        let texels = world::reserve(PICTURES_AT, PICTURE_BYTES);
        let heap = view_heap(PICTURES as u32 + 8, false);
        let mut free = title::heap(heap).end() - (PICTURES as u64 + 8) * RECORD;
        let mut view = |make: &dyn Fn(u64)| -> Record {
            make(free);
            free += RECORD;
            unsafe { ((free - RECORD) as *const Record).read() }
        };
        let streamed: Vec<Streamed> = (0..PICTURES).map(|_| stream(&mut dice, texels)).collect();
        let pictures = streamed
            .iter()
            .map(|(handle, of)| {
                let mut desc = [0; 16];
                desc[..10].copy_from_slice(&words::<_, 10>(&world::flat(of, 0)));
                (desc[10], desc[11]) = (*handle as u32, (handle >> 32) as u32);
                view(&|at| title::create_placed_srv(NOTHING, &words(of), &desc, at))
            })
            .collect();
        let shown = |dimension, anonymous| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            ViewDimension: dimension,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: anonymous,
        };
        let whole = object(&texture(D3D12_RESOURCE_DIMENSION_TEXTURE3D, 32, 8, 1));
        let texture_3d = D3D12_TEX3D_SRV { MipLevels: 1, ..Default::default() };
        let desc = shown(D3D12_SRV_DIMENSION_TEXTURE3D, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture3D: texture_3d });
        let deep = view(&|at| title::create_srv(NOTHING, whole, &words(&desc), at));
        let whole = object(&texture(PLANE, 64, 4, 1));
        let array = D3D12_TEX2D_ARRAY_SRV { MipLevels: 1, ArraySize: 4, ..Default::default() };
        let desc =
            shown(D3D12_SRV_DIMENSION_TEXTURE2DARRAY, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DArray: array });
        let layers = view(&|at| title::create_srv(NOTHING, whole, &words(&desc), at));
        let (whole, _, _) = world.owned[11];
        let buffer = D3D12_BUFFER_SRV { NumElements: 1024, ..Default::default() };
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ..shown(D3D12_SRV_DIMENSION_BUFFER, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Buffer: buffer })
        };
        let numbers = view(&|at| title::create_srv(NOTHING, whole as This, &words(&desc), at));
        let (whole, _, _) = world.owned[13];
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV { NumElements: 1024, ..Default::default() },
            },
        };
        let stored_numbers = view(&|at| title::create_uav(NOTHING, whole as This, NOTHING, &words(&desc), at));

        let programs = PROGRAMS
            .iter()
            .map(|of| {
                let (host, used) = stage(of);
                let shader = Shader::of_host_for_test("compute", of.number, host, used, true);
                let this =
                    Shader::pipeline_for_test(vec![shader], None).unwrap_or_else(|| panic!("no pipeline: {}", of.name));
                Made { this: this as usize, layout: layout(of.own) }
            })
            .collect();
        let list =
            made(|out| list::create_list(NOTHING, 0, 0, script.allocator as This, NOTHING, &PAGEABLE_IIDS[1], out));
        call!(list, slot::CLOSE, extern "system" fn(This) -> i32);
        let plain = vec![0u8; 64 << 10].leak().as_ptr() as u64;
        let all = Particles {
            world,
            script,
            programs,
            pictures,
            deep,
            layers,
            numbers,
            stored_numbers,
            plain: plain.next_multiple_of(256),
            list: list as usize,
        };
        let entries: Vec<Is> = (0..STANDING_ENTRIES).map(standing).collect();
        let mut ring = all.ring(0, 1);
        (0..).zip(&entries).for_each(|(k, &is)| all.shows(&mut ring, is, all.standing() + k * RECORD));
        let table = Box::leak(Box::new([layout(&entries), all.standing()]));
        let objects = vec![table.as_ptr() as usize].leak();
        let ready = Box::leak(Box::new(1u8));
        persistent_tables(objects.as_ptr() as usize, 1, std::ptr::from_ref(ready) as usize, 0, 8);
        all
    }

    fn standing(&self) -> u64 {
        self.world.shown + STANDING_AT * RECORD
    }

    fn ring(&self, frame: u64, effects: usize) -> Ring {
        let turn = frame % FRAMES_AHEAD;
        let whole = (effects as u64 + 1) * 32;
        let bytes = self.world.fed + turn * RING_BYTES;
        Ring {
            slots: self.world.shown + (u64::from(BINDLESS) + turn * whole) * RECORD,
            bytes: bytes + (1 << 20),
            rows: bytes + ROWS_AT,
            dice: Dice(frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            picture: 0,
        }
    }

    fn shows(&self, ring: &mut Ring, is: Is, to: u64) {
        let world = self.world;
        let put = |record: &Record| unsafe { (to as *mut Record).write(*record) };
        match is {
            Is::Object(k) => put(&world.buffers[usize::from(k) % world.buffers.len()]),
            Is::Lasting(k) => put(&world.spots[usize::from(k)]),
            Is::Any(k) => put(&world.views[usize::from(k) % world.views.len()]),
            Is::Picture => {
                if !ring.dice.one_in(SAME_FOR) {
                    ring.picture = ring.dice.below(PICTURES as u32) as usize;
                }
                put(&self.pictures[ring.picture]);
            }
            Is::Deep => put(&self.deep),
            Is::Layers => put(&self.layers),
            Is::Numbers => put(&self.numbers),
            Is::Stored(k) => put(&world.stores[usize::from(k)]),
            Is::StoredNumbers => put(&self.stored_numbers),
            Is::Ring(k) => {
                let (resource, mut desc) = world.places[usize::from(k)];
                let from = ring.bytes - (1 + u64::from(k)) * 4096;
                (desc[10], desc[11]) = (from as u32, (from >> 32) as u32);
                title::create_placed_srv(NOTHING, &resource, &desc, to);
            }
            Is::OnStack(bytes) => put(&block(self.plain + 0xf0, bytes)),
            Is::Rule(bytes) => put(&block(self.plain + 256 * u64::from(4 + ring.dice.below(8)), bytes)),
            Is::Shared(bytes) => put(&block(ring.rows - 4096, bytes)),
            Is::New(bytes) => put(&block(Ring::taken(&mut ring.bytes, bytes.into(), 256), bytes)),
            Is::Row(bytes) => put(&block(Ring::taken(&mut ring.rows, bytes.into(), 16), bytes)),
        }
    }

    fn effects(&self, which: usize, frame: u64, effects: usize, spent: &mut [u64; 4]) {
        let (world, this) = (self.world, self.list as This);
        let (of, made) = (&PROGRAMS[which], &self.programs[which]);
        let mut ring = self.ring(frame, effects);
        let base = ring.bytes;
        call!(this, slot::RESET, extern "system" fn(This, This, This) -> i32, self.script.allocator as This, NOTHING);
        let heaps = [world.heap as This, world.samplers as This];
        call!(this, slot::HEAPS, extern "system" fn(This, u32, *const This), 2, heaps.as_ptr());
        call!(this, slot::PIPELINE, extern "system" fn(This, This), made.this as This);
        call!(this, slot::TABLE[1], extern "system" fn(This, u32, u64), u32::from(STANDING), self.standing());
        let mut shared: Vec<(u64, Record)> = Vec::with_capacity(of.own.len());
        let first = ring.slots;
        for (k, &is) in (0..).zip(of.own) {
            if matches!(is, Is::Ring(_) | Is::Shared(_) | Is::OnStack(_)) {
                self.shows(&mut ring, is, first);
                shared.push((k, unsafe { (first as *const Record).read() }));
            }
        }
        ring.bytes = base;
        ring.slots += 32 * RECORD;
        let (arguments, _, len) = world.owned[3];
        for k in 0..effects {
            let from = unsafe { _rdtsc() };
            let table = Ring::taken(&mut ring.slots, of.own.len() as u64 * RECORD, RECORD);
            let mut same = shared.iter().peekable();
            for (entry, &is) in (0..).zip(of.own) {
                let to = table + entry * RECORD;
                match same.next_if(|s| s.0 == entry) {
                    Some((_, record)) => unsafe { (to as *mut Record).write(*record) },
                    None => self.shows(&mut ring, is, to),
                }
            }
            let shown = unsafe { _rdtsc() };
            tablefill::filled(table, made.layout);
            call!(this, slot::TABLE[1], extern "system" fn(This, u32, u64), u32::from(OWN), table);
            if of.given {
                let given = [k as u32, 0];
                call!(
                    this,
                    slot::CONSTANTS[1],
                    extern "system" fn(This, u32, u32, *const u32, u32),
                    u32::from(WORDS),
                    2,
                    given.as_ptr(),
                    0
                );
            }
            let set = unsafe { _rdtsc() };
            call!(
                this,
                slot::INDIRECT,
                extern "system" fn(This, This, u32, This, u64, This, u64),
                self.script.signatures[1] as This,
                1,
                arguments as This,
                (k as u64 * RECORD) % (len - 64),
                NOTHING,
                0
            );
            let over = unsafe { _rdtsc() };
            for (spent, took) in spent.iter_mut().zip([shown - from, set - shown, over - set]) {
                *spent += took;
            }
        }
        let from = unsafe { _rdtsc() };
        call!(this, slot::CLOSE, extern "system" fn(This) -> i32);
        spent[3] += unsafe { _rdtsc() } - from;
    }

    fn frame(&self, which: usize, frame: u64, effects: usize) -> [u64; 4] {
        crate::submission::frame::begun_for_test(1);
        crate::host::tick();
        crate::textures::resource::reap_evicted_held();
        self.world.begun(frame);
        let mut spent = [0; 4];
        let noted = notes::phase(1);
        self.effects(which, frame, effects, &mut spent);
        drop(noted);
        let lists = [self.list as This];
        let from = unsafe { _rdtsc() };
        call!(self.script.queue as This, slot::EXECUTE, extern "system" fn(This, u32, *const This), 1, lists.as_ptr());
        spent[3] += unsafe { _rdtsc() } - from;
        spent
    }
}

#[test]
#[ignore = "a bench: run by itself"]
fn what_an_effect_costs() {
    let said = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        said(why);
        std::process::exit(101);
    }));
    stacks::tell_falls();
    Said::aloud();
    for (name, value) in [("COROQ_D3D12_WARP", "1"), ("COROQ_GPU_UPLOAD_HEAPS", "1")] {
        if std::env::var_os(name).is_none() {
            unsafe { std::env::set_var(name, value) };
        }
    }
    let counting = crate::diag::card_time::times();
    card::empty(counting);
    crate::host::install_warp();
    newer_device();
    let world = World::new();
    let script = Script::new(&[]);
    let particles = Particles::new(&world, &script);
    let (warm, kept) = (number("COROQ_TEST_CITY_WARM", 60), number("COROQ_TEST_CITY_FRAMES", 400));
    let effects = number("COROQ_TEST_CITY_EFFECTS", 60);
    let only = std::env::var("COROQ_TEST_CITY_ONLY").ok();
    let stacks = std::env::var_os("COROQ_TEST_CITY_STACKS");
    let rate = cycles_per_ms() / 1e3;
    let over = AtomicBool::new(false);
    card::stays_behind(5);
    std::thread::scope(|scope| {
        let mut frame = 0;
        let mut taker = None;
        for which in (0..PROGRAMS.len()).filter(|&k| only.as_deref().is_none_or(|only| only == PROGRAMS[k].name)) {
            let warned = Said::warnings();
            let run = |from: u64, count: usize| {
                let frames =
                    || (from..from + count as u64).map(|n| particles.frame(which, n, effects)).collect::<Vec<_>>();
                std::thread::scope(|own| {
                    let thread = std::thread::Builder::new().name(format!("title: {}", PROGRAMS[which].name));
                    thread.spawn_scoped(own, frames).expect("a thread").join().expect("the frames")
                })
            };
            run(frame, warm);
            if counting {
                card::counts(1.0);
            }
            if stacks.is_some() && taker.is_none() {
                taker = Some(scope.spawn(|| Stacks::taken(&over)));
            }
            let all = run(frame + warm as u64, kept);
            frame += (warm + kept) as u64;
            let of = |part: &dyn Fn(&[u64; 4]) -> u64| {
                middle(all.iter().map(|spent| part(spent) as f64 / rate / effects as f64).collect())
            };
            println!(
                "particles: {}: {:.2} us an effect: its views {:.2}, its table {:.2}, its call {:.2}; the end of its \
                 list, for each, {:.2}; {} warnings",
                PROGRAMS[which].name,
                of(&|spent| spent[..3].iter().sum()),
                of(&|spent| spent[0]),
                of(&|spent| spent[1]),
                of(&|spent| spent[2]),
                of(&|spent| spent[3]),
                Said::warnings() - warned
            );
            if counting {
                let hundreds = (kept * effects) as f64 / 100.0;
                println!("particles: the card was asked, for a hundred effects: {}", card::counts(hundreds));
            }
        }
        over.store(true, Relaxed);
        if let (Some(taker), Some(path)) = (taker, &stacks) {
            let taken = taker.join().expect("the stacks");
            std::fs::write(path, taken.text(rate * 1e6, kept)).expect("the file of the stacks");
        }
    });
    card::stays_behind(0);
}

#[test]
fn every_effect_reaches_the_card() {
    let own = module_path!().split_once("::").expect("a module").1;
    let run = std::process::Command::new(std::env::current_exe().expect("the tests' program"))
        .args([
            "--exact",
            &format!("{own}::what_an_effect_costs"),
            "--nocapture",
            "--test-threads=1",
            "--include-ignored",
        ])
        .envs([("COROQ_TEST_CITY_WARM", "4"), ("COROQ_TEST_CITY_FRAMES", "4"), ("COROQ_CARD_TIMES", "1")])
        .output()
        .expect("the bench");
    let said = String::from_utf8_lossy(&run.stdout);
    let asked: Vec<&str> =
        said.lines().filter_map(|line| line.split_once("indirect draws ")?.1.split(',').next()).collect();
    let whole = run.status.success() && asked == ["100", "100", "100", "400"];
    assert!(whole, "{said}{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(said.matches("; 0 warnings").count(), PROGRAMS.len(), "{said}");
}

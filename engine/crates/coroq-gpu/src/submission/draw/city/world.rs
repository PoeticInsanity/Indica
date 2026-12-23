// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use coroq_shader::emit::{
    HostShader, PROMOTED_CBV_BASE, PROMOTED_SRV_BASE, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES, SLOT_VIEW_ADDRESSES, UserData,
};
use coroq_shader::{HwStage, ResourceType, RootType, UsedResource};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::super::title_for_test::{
    Dice, NOTHING, PLANE, Streamed, buffer, made, object, stream, texture, texture_uav, view_heap, words,
};
use super::load::{Call, FAMILIES, Family, LAYOUTS, Listed, PASS, ROOTS, Reads, SCENE, Table};
use crate::device::object::This;
use crate::memory::buffer_objects::{Heap, Object};
use crate::memory::{fed_heap, regions, shadow};
use crate::pipeline::Shader;
use crate::pipeline::host::GraphicsState;
use crate::pipeline::host::emulated::tests::groups_are_vertices;
use crate::submission::descriptor::host::promoted::RAW_BUFFER;
use crate::submission::descriptor::{self as title};
use crate::textures::resource::PAGEABLE_IIDS;

pub(super) const WORDS: u8 = 0;
pub(super) const OWN: u8 = 1;
pub(super) const WIDE: u8 = 2;
pub(super) const PASS_AT: u8 = 3;
pub(super) const ROOT_BLOCK: u8 = 4;
pub(super) const ROOT_READ: u8 = 5;
pub(super) const ROOT_STORE: u8 = 6;
pub(super) const SCENE_AT: u8 = 7;
pub(super) const SAMPLERS_AT: [u8; 4] = [8, 9, 10, 11];

pub(super) const SLOTS: u32 = 560_000;
pub(super) const BINDLESS: u32 = 80_000;
const FED_AT: usize = 0x30_0000_0000;
pub(super) const FED_BYTES: usize = 256 << 20;
const CARD_AT: usize = FED_AT + FED_BYTES;
const CARD_BLOCKS: u32 = 4096;
const CARD_BYTES: usize = CARD_BLOCKS as usize * 256;
const LASTING_AT: usize = CARD_AT + CARD_BYTES;
const LASTING_BYTES: usize = 16 << 20;
const SPOTS: usize = 2048;
const BLOCKS_AT: usize = LASTING_AT + LASTING_BYTES;
const BLOCKS: usize = 6000;
const BLOCK_BYTES: usize = 768;
const SAMPLERS: u32 = 1024;
pub(super) const SAMPLER: u64 = 16;
const TEXELS_AT: usize = 0x31_0000_0000;
const HELD_AT: usize = 0x32_0000_0000;
const OWNED_AT: usize = 0x33_0000_0000;
const OWNED_BYTES: usize = 256 << 10;
const HELD_BYTES: usize = 16 << 10;
const OBJECTS: usize = 2700;
const HELD: usize = 6000;
const LOOKS: usize = 4;
pub(super) const CHANGED: usize = 290;
const TEXELS: usize = 4 << 20;
const STREAMED: usize = 130;
const TEXTURES: usize = 160;
const WRITABLE: usize = 60;
const BUFFERS: usize = 300;
const READ_BUFFERS: usize = 60;
const BUFFER_VIEWS: usize = 600;
const VIEWS: usize = 1200;
const FLAT: u8 = 2;
const SINGLES_AT: u8 = 40;
const RAW_READ: u32 = 128;
const CORNERS: u32 = 3 * 128;

pub(super) type Record = [u64; 4];

pub(super) struct Program {
    pub(super) this: usize,
}

pub(super) struct Layouts {
    pub(super) own: [u64; LAYOUTS],
    pub(super) wide: u64,
}

pub(super) struct World {
    pub(super) heap: usize,
    pub(super) samplers: usize,
    pub(super) sampled: u64,
    pub(super) shown: u64,
    pub(super) fed: u64,
    pub(super) views: Vec<Record>,
    pub(super) buffers: Vec<Record>,
    pub(super) stores: Vec<Record>,
    pub(super) spots: Vec<Record>,
    pub(super) blocks: Vec<Record>,
    pub(super) places: Vec<([u32; 14], [u32; 16])>,
    pub(super) owned: Vec<(usize, u64, u64)>,
    pub(super) written: Vec<usize>,
    pub(super) held: u64,
    pub(super) programs: Vec<Vec<Program>>,
    pub(super) layouts: Vec<Layouts>,
    pub(super) pass: u64,
    pub(super) scene: u64,
}

pub(super) fn taken_as(at: usize, bytes: usize, how: u32) -> u64 {
    let start = unsafe { VirtualAlloc(at as *const _, bytes, how, PAGE_READWRITE) as u64 };
    assert_eq!(start, at as u64);
    start
}

pub(super) fn reserve(at: usize, bytes: usize) -> u64 {
    taken_as(at, bytes, MEM_RESERVE | MEM_COMMIT)
}

pub(super) fn buffer_at(at: u64, bytes: u64) -> This {
    object_at(at, &buffer(bytes))
}

pub(super) fn object_at(at: u64, desc: &D3D12_RESOURCE_DESC) -> This {
    made(|out| {
        crate::textures::resource::create_at_address(
            NOTHING,
            at,
            std::ptr::from_ref(desc).cast(),
            0,
            std::ptr::null(),
            &PAGEABLE_IIDS[0],
            out,
        )
    })
}

fn structured(first: u64, bytes: u64, stride: u32) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    let raw = stride == 0;
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: if raw { DXGI_FORMAT_R32_TYPELESS } else { DXGI_FORMAT_UNKNOWN },
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV {
                FirstElement: first,
                NumElements: (bytes / u64::from(stride.max(4))) as u32,
                StructureByteStride: stride,
                Flags: if raw { D3D12_BUFFER_SRV_FLAG_RAW } else { D3D12_BUFFER_SRV_FLAG_NONE },
            },
        },
    }
}

fn writes(bytes: u64) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R32_TYPELESS,
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_UAV { NumElements: (bytes / 4) as u32, Flags: D3D12_BUFFER_UAV_FLAG_RAW, ..Default::default() },
        },
    }
}

pub(super) fn flat(of: &D3D12_RESOURCE_DESC, first: u32) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    let mips = u32::from(of.MipLevels);
    let first = first % mips;
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: if of.Format == DXGI_FORMAT_R32_TYPELESS { DXGI_FORMAT_R32_FLOAT } else { of.Format },
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: first, MipLevels: mips - first, ..Default::default() },
        },
    }
}

fn sampler_heap() -> This {
    let words = [1u32, SAMPLERS, 1, 0, 0, 0, 0, 0];
    let heap = made(|out| title::create_heap(NOTHING, words.as_ptr().cast(), &PAGEABLE_IIDS[0], out));
    let first = title::heap(heap).end() - u64::from(SAMPLERS) * SAMPLER;
    let mut desc = [0u32; 13];
    (desc[0], desc[5], desc[12]) = (0x15, 1, 1000f32.to_bits());
    for k in 0..SAMPLERS {
        (desc[1], desc[2], desc[3]) = (1 + k % 3, 1 + k / 3 % 3, 1);
        title::create_sampler(NOTHING, &desc, first + u64::from(k) * SAMPLER);
    }
    heap
}

struct Spare {
    at: u64,
    left: u32,
}

impl Spare {
    fn new(count: u32) -> Spare {
        let heap = view_heap(count, false);
        Spare { at: title::heap(heap).end() - u64::from(count) * 32, left: count }
    }

    fn made(&mut self, make: impl FnOnce(u64)) -> Record {
        assert!(self.left > 0);
        let at = self.at;
        make(at);
        self.at += 32;
        self.left -= 1;
        unsafe { (at as *const Record).read() }
    }
}

impl World {
    pub(super) fn new() -> World {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let heap = view_heap(SLOTS, true);
        let shown = title::heap(heap).end() - u64::from(SLOTS) * 32;
        let whole = FED_BYTES + CARD_BYTES + LASTING_BYTES + (BLOCKS * BLOCK_BYTES).next_multiple_of(1 << 20);
        let fed = reserve(FED_AT, whole);
        fed_heap::hooked();
        crate::textures::views::title_pages::title_memory_view(fed as usize, whole, 1, 0);
        regions::reserved(fed as usize, whole, MEM_RESERVE, regions::GRAPHICS_HEAP, PAGE_READWRITE, false);
        shadow::register(1, fed, whole as u64);
        assert!(shadow::find(fed, 256).is_some_and(|copy| copy.fed()));

        let texels = reserve(TEXELS_AT, TEXELS);
        let streamed: Vec<Streamed> = (0..STREAMED).map(|_| stream(&mut dice, texels)).collect();
        let textures: Vec<(usize, D3D12_RESOURCE_DESC)> = (0..TEXTURES)
            .map(|k| {
                let mut desc = texture(PLANE, 64, 1, 1 + dice.below(4) as u16);
                if k % 5 == 0 {
                    desc = D3D12_RESOURCE_DESC {
                        Format: DXGI_FORMAT_R32_TYPELESS,
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
                        ..texture(PLANE, 64, 1, 1)
                    };
                }
                (object(&desc) as usize, desc)
            })
            .collect();
        let writable: Vec<(usize, D3D12_RESOURCE_DESC)> = (0..WRITABLE)
            .map(|_| {
                let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..texture(PLANE, 64, 1, 1) };
                (object(&desc) as usize, desc)
            })
            .collect();
        let lent = reserve(OWNED_AT, BUFFERS * OWNED_BYTES);
        let owned: Vec<(usize, u64, u64)> = (0..BUFFERS)
            .map(|k| {
                let (at, bytes) = (lent + (k * OWNED_BYTES) as u64, OWNED_BYTES as u64 >> dice.below(3));
                let made = buffer_at(at, bytes);
                assert!(regions::take(at as usize, bytes as usize));
                (made as usize, at, bytes)
            })
            .collect();

        let held = reserve(HELD_AT, HELD * HELD_BYTES);
        for k in 0..HELD {
            let start = held as usize + k * HELD_BYTES;
            if k < OBJECTS {
                let made = Object::new(start, HELD_BYTES, 0, 0, Heap::WcHeap, false, false);
                assert!(crate::memory::buffer_objects::created(&made).is_empty());
                shadow::register_object(made);
            } else {
                assert!(regions::take(start, HELD_BYTES));
                shadow::register(2 + k, start as u64, HELD_BYTES as u64);
            }
        }
        (0..HELD * LOOKS).for_each(|slot| look(shown, held, slot, 0));

        let mut spare = Spare::new((VIEWS + BUFFER_VIEWS + SPOTS + BLOCKS + 2 * WRITABLE) as u32);
        let views = (0..VIEWS)
            .map(|k| {
                let first = dice.below(4);
                spare.made(|at| match dice.below(20) {
                    0..=7 => {
                        let (handle, of) = streamed[if k % 14 == 0 { 0 } else { dice.below(STREAMED as u32) as usize }];
                        let mut desc = [0; 16];
                        desc[..10].copy_from_slice(&words::<_, 10>(&flat(&of, first)));
                        (desc[10], desc[11]) = (handle as u32, (handle >> 32) as u32);
                        title::create_placed_srv(NOTHING, &words(&of), &desc, at);
                    }
                    8..=17 => {
                        let (made, of) = dice.of(&textures);
                        title::create_srv(NOTHING, made as This, &words(&flat(&of, first)), at);
                    }
                    _ => {
                        let (made, of) = dice.of(&writable);
                        title::create_srv(NOTHING, made as This, &words(&flat(&of, first)), at);
                    }
                })
            })
            .collect();
        let buffers = (0..BUFFER_VIEWS)
            .map(|k| {
                let each = BUFFER_VIEWS / READ_BUFFERS;
                let (made, _, len) = owned[k / each];
                let stride = if k % 2 == 0 { 0 } else { dice.of(&[4, 16, 32, 64]) };
                let view = structured(64 * (k % each) as u64, len / 4, stride);
                spare.made(|at| title::create_srv(NOTHING, made as This, &words(&view), at))
            })
            .collect();
        let stores = (0..2 * WRITABLE)
            .map(|k| {
                if k % 2 == 0 {
                    let (made, _) = writable[k / 2];
                    spare.made(|at| title::create_uav(NOTHING, made as This, NOTHING, &words(&texture_uav()), at))
                } else {
                    let (made, _, len) = owned[k];
                    spare.made(|at| title::create_uav(NOTHING, made as This, NOTHING, &words(&writes(len)), at))
                }
            })
            .collect();
        let places: Vec<([u32; 14], [u32; 16])> =
            [(0, 1024), (16, 2048), (32, 2048), (64, 4096), (0, 512), (48, 3072), (4, 256), (0, 2048)]
                .into_iter()
                .map(|(stride, bytes)| {
                    let mut desc = [0; 16];
                    desc[..10].copy_from_slice(&words::<_, 10>(&structured(0, bytes, stride)));
                    (words(&buffer(bytes)), desc)
                })
                .collect();
        let spots = (0..SPOTS)
            .map(|k| {
                let (resource, mut desc) = places[k % places.len()];
                let from = (LASTING_AT + k * (LASTING_BYTES / SPOTS)) as u64;
                (desc[10], desc[11]) = (from as u32, (from >> 32) as u32);
                spare.made(|at| title::create_placed_srv(NOTHING, &resource, &desc, at))
            })
            .collect();
        let blocks = (0..BLOCKS)
            .map(|k| {
                let at = (BLOCKS_AT + k * BLOCK_BYTES) as u64;
                let (at, bytes) = match dice.below(100) {
                    0..=10 => (0, 0),
                    11..=15 => (CARD_AT as u64 + u64::from(dice.below(CARD_BLOCKS)) * 256, 256),
                    16..=33 => (at + 16, 240),
                    _ => (at, 256),
                };
                spare.made(|slot| title::create_cbv(NOTHING, &[at as u32, (at >> 32) as u32, bytes, 0], slot))
            })
            .collect();
        let samplers = sampler_heap();

        let state = Arc::new(GraphicsState::default());
        let mut number = 0x5000_0000_0000_0000u64;
        let programs = FAMILIES
            .iter()
            .map(|family| {
                (0..family.programs)
                    .map(|k| {
                        number += 0x0001_0001_0001;
                        program(family, number, (k % u16::from(ROOTS)) as u8, &state)
                    })
                    .collect()
            })
            .collect();
        World {
            heap: heap as usize,
            samplers: samplers as usize,
            sampled: title::heap(samplers).end() - u64::from(SAMPLERS) * SAMPLER,
            shown,
            fed,
            views,
            buffers,
            stores,
            spots,
            blocks,
            places,
            owned,
            written: writable.iter().map(|w| w.0).collect(),
            held,
            programs,
            layouts: FAMILIES
                .iter()
                .map(|f| Layouts { own: [(); LAYOUTS].map(|()| layout(&f.own)), wide: layout(&f.wide) })
                .collect(),
            pass: layout(&PASS),
            scene: layout(&SCENE),
        }
    }
}

fn look(shown: u64, held: u64, slot: usize, turn: u64) {
    let from = held + (slot % HELD * HELD_BYTES) as u64 + (slot / HELD) as u64 * 1024 + turn % 4 * 256;
    let mut desc = [0; 16];
    desc[..10].copy_from_slice(&words::<_, 10>(&structured(0, 2048, 0)));
    (desc[10], desc[11]) = (from as u32, (from >> 32) as u32);
    title::create_placed_srv(NOTHING, &words(&buffer(2048)), &desc, shown + slot as u64 * 32);
}

impl World {
    pub(super) fn begun(&self, frame: u64) {
        fed_heap::cards_own(&[(CARD_AT, CARD_AT + CARD_BYTES)]);
        for k in 0..CHANGED {
            let n = frame as usize * CHANGED + k;
            look(self.shown, self.held, n * 101 % (HELD * LOOKS), (n / (HELD * LOOKS)) as u64 + 1);
        }
    }
}

fn layout(table: &Table) -> u64 {
    let count = table.entries();
    let mut words = vec![0u32; 6 + usize::from(count)];
    words[2] = u32::from(count) | u32::from(table.reads()) << 24;
    words[3] = u32::from(table.stores) << 8 | u32::from(table.blocks) << 24;
    for k in 0..count {
        words[6 + usize::from(k)] = u32::from(k) << 16;
    }
    words.leak().as_ptr() as u64
}

fn listed(table: &Table, what: Listed, slot: u8, promoted: &[(u8, u32)], used: &mut Vec<UsedResource>) {
    let whole = matches!(what, Listed::Whole);
    let runs = [
        (table.bytes(), true, ResourceType::Srv),
        (table.views, whole, ResourceType::Srv),
        (table.buffers, true, ResourceType::Srv),
        (table.kept, whole, ResourceType::Srv),
        (table.stores, true, ResourceType::Uav),
        (table.blocks, true, ResourceType::Cbv),
    ];
    let mut k = 0u32;
    for (count, read, kind) in runs {
        for _ in 0..count {
            if read && !promoted.contains(&(slot, k)) {
                used.push(UsedResource {
                    kind,
                    root: RootType::Table,
                    table_offset_dwords: k * 8,
                    lower_bound: used.len() as u32,
                    stride: 0,
                    dwords: 8,
                    user_data: 0,
                    slot,
                });
            }
            k += 1;
        }
    }
}

fn stage(kind: HwStage, family: &Family, reads: &Reads, root: u8) -> (HostShader, Vec<UsedResource>) {
    let (own, wide) = (&family.own, &family.wide);
    let pixel = kind == HwStage::Ps;
    let first_block = |table: &Table| u32::from(table.reads() + table.stores);
    let promoted_cbvs: Vec<(u8, u8, u32)> = (0..reads.blocks)
        .map(|k| match k.checked_sub(own.blocks) {
            None if pixel => (PROMOTED_CBV_BASE + k, OWN, first_block(own) + u32::from(own.blocks - 1 - k)),
            None => (PROMOTED_CBV_BASE + k, OWN, first_block(own) + u32::from(k)),
            Some(past) => (PROMOTED_CBV_BASE + k, PASS_AT, first_block(&PASS) + u32::from(past % PASS.blocks)),
        })
        .collect();
    let promoted_srvs: Vec<(u8, u8, u32, u32)> = (0..reads.raw)
        .map(|k| (PROMOTED_SRV_BASE + k, OWN, u32::from(if pixel { own.bytes() - 1 - k } else { k }), RAW_READ))
        .collect();
    let mut promoted_table_srvs: Vec<(u8, u8, u32, u8)> = (0..reads.singles)
        .map(|k| match k.checked_sub(own.views) {
            None => (SINGLES_AT + k, OWN, u32::from(own.bytes() + k), FLAT),
            Some(past) => (SINGLES_AT + k, PASS_AT, u32::from(PASS.bytes() + past % PASS.views), FLAT),
        })
        .collect();
    if reads.bundled {
        let bytes = wide.bytes();
        let raw = (0..bytes).chain(bytes + wide.views..wide.reads()).enumerate();
        promoted_table_srvs.extend(raw.map(|(register, k)| (register as u8, WIDE, u32::from(k), RAW_BUFFER)));
        let past = bytes + wide.buffers;
        promoted_table_srvs.extend((0..wide.views).map(|k| {
            let gap = u32::from(k) * u32::from(family.gaps) / u32::from(wide.views - 1).max(1);
            (past + k + gap as u8, WIDE, u32::from(bytes + k), FLAT)
        }));
    }
    let bundle = promoted_table_srvs.len() as u8 - reads.singles;
    let promoted_table_uavs: Vec<(u8, u8, u32, u8)> = (0..reads.stores)
        .map(|k| (k, OWN, u32::from(own.reads() + k % own.stores), if k % 2 == 0 { FLAT } else { RAW_BUFFER }))
        .collect();
    let promoted_samplers: Vec<(u8, u8, u32, u8)> =
        SAMPLERS_AT.iter().take(reads.samplers.into()).enumerate().map(|(k, &slot)| (4 * k as u8 + root, slot, 0, 4)).collect();
    let promoted: Vec<(u8, u32)> = promoted_cbvs
        .iter()
        .map(|p| (p.1, p.2))
        .chain(promoted_srvs.iter().map(|p| (p.1, p.2)))
        .chain(promoted_table_srvs.iter().map(|p| (p.1, p.2)))
        .collect();

    let mut used = Vec::new();
    let mut user_data: Vec<UserData> =
        (0..u32::from(reads.words)).map(|index| UserData { index, slot: WORDS, root: RootType::Constants, dword: index }).collect();
    for (what, table, slot) in [(reads.own, own, OWN), (reads.pass, &PASS, PASS_AT), (reads.scene, &SCENE, SCENE_AT)] {
        if let Some(what) = what {
            listed(table, what, slot, &promoted, &mut used);
            user_data.push(UserData { index: user_data.len() as u32, slot, root: RootType::Table, dword: 0 });
        }
    }
    let mut root_srvs: Vec<u8> = Vec::new();
    if !used.is_empty() {
        root_srvs.extend([SLOT_TABLES, SLOT_SHIFTS, SLOT_VIEW_ADDRESSES]);
    }
    if reads.heap {
        root_srvs.push(SLOT_STRIDES);
    }
    root_srvs.extend((0..reads.root_reads).map(|k| ROOT_READ + k));
    root_srvs.extend(promoted_srvs.iter().map(|p| p.0));
    let mut root_cbvs: Vec<u8> = (0..reads.root_blocks).map(|_| ROOT_BLOCK).collect();
    root_cbvs.extend(promoted_cbvs.iter().map(|p| p.0));
    let host = HostShader {
        stage: kind,
        dxil: b"a program of the bench".to_vec(),
        user_data,
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs,
        root_srvs,
        root_uavs: (0..reads.root_stores).map(|_| ROOT_STORE).collect(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        direct_cbvs: Vec::new(),
        promoted_cbvs,
        promoted_srvs,
        promoted_table_srvs,
        promoted_bundle: bundle,
        promoted_samplers,
        promoted_table_uavs,
        raw_uav_shift_base: 0,
        packed_shifts: false,
    };
    (host, used)
}

fn read_there(used: &[UsedResource], (family, root, stage): (&Family, u8, usize)) -> Vec<(u8, u32)> {
    let of = family.name.bytes().chain([root, stage as u8]);
    let mut dice = Dice(of.fold(0xCBF2_9CE4_8422_2325, |all, byte| (all ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3)) | 1);
    let nothing = [(); 16].map(|()| dice.one_in(3));
    let read = used.iter().filter(|u| !nothing[usize::from(u.slot)] && dice.one_in(2));
    read.map(|u| (u.slot, u.table_offset_dwords / 8)).collect()
}

fn program(family: &Family, number: u64, root: u8, state: &Arc<GraphicsState>) -> Program {
    let compute = family.call.compute();
    let as_vertices = matches!(family.call, Call::Mesh | Call::MeshIndirect) && groups_are_vertices();
    let names: [(&'static str, HwStage); 2] = match family.call {
        Call::Dispatch | Call::DispatchIndirect => [("compute", HwStage::Cs); 2],
        Call::Mesh | Call::MeshIndirect if !as_vertices => [("mesh", HwStage::Ms), ("pixel", HwStage::Ps)],
        _ => [("vertex", HwStage::Vs), ("pixel", HwStage::Ps)],
    };
    let shaders: Vec<Arc<Shader>> = family
        .stages
        .iter()
        .zip(names)
        .enumerate()
        .filter_map(|(k, (reads, (name, kind)))| {
            let reads = reads.as_ref()?;
            let (host, used) = stage(kind, family, reads, root);
            let read = read_there(&used, (family, root, k));
            Some(Shader::of_host_for_test(name, number + k as u64, host, used, compute).that_reads_for_test(read))
        })
        .collect();
    let made = if as_vertices {
        Shader::groups_as_vertices_for_test(shaders, state.clone(), CORNERS)
    } else {
        Shader::pipeline_for_test(shaders, (!compute).then(|| state.clone()))
    };
    Program { this: made.unwrap_or_else(|| panic!("no pipeline for {}", family.name)) as usize }
}

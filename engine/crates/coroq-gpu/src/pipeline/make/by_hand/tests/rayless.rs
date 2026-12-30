// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicU32;

use coroq_shader::ResourceType;
use coroq_shader::emit::{SLOT_FAULTS, SLOT_MEMORY, USER_GROUP_BASE, USER_MEMORY_BASE, USER_PROMOTED_SRV_SHIFTS};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::rayless::{IN_A_ROOM, LOT, ROOMS, chosen, makes_the_one_for_rooms, rooms_go_without, rooms_unasked, wanted};
use super::*;
use crate::host::transition;
use crate::pipeline::translator;
use crate::presentation::upscale::rr::bench::Bench;
use crate::raytracing::bvh::skip_binning;
use crate::raytracing::{absent, structures};

const WIDE: [u32; 2] = [64, 32];
const POINTS: u32 = WIDE[0] * WIDE[1];
const SURFACE: u32 = 2;
const FIRST_GROUP: u32 = 3;
const GROUPS: u32 = 64;
const LANES: u32 = 32;
const ONE_RAY: u32 = 1;
const BIN: u32 = 0x4001;
const COUNTERS: u32 = 0x4400;
const NUDGE: u32 = 2;

const NO_POINT: u32 = u32::MAX;
const LEFT_OUT: u32 = 1 << 29;
const TRACED: u32 = 1 << 31;

const SURFACE_WORD: usize = 6;
const GROUP_WORD: usize = 12;
const ENTRY: u32 = 32;
const OWN: u32 = 0x4000;
const BLOCK: u32 = 0x1020;
const TILES: u32 = 0x40;
const RAYS: u32 = 0x60;
const MATERIALS: u32 = 0x1c0;
const COUNTED: u32 = 0x1e0;
const HITS: u32 = 0x200;
const LIGHT: u32 = 0x220;
const LENGTHS: u32 = 0x240;
const BINS: u32 = 0x260;
const POINT: u32 = 0x280;
const BYTES_OF_THE_TITLE: [u32; 2] = [0x160, 0x1a0];
const WORDS_OF_THE_TITLE: u32 = 0x180;
const PICTURES_READ: [(u8, u32); 7] = [(0, 0x840), (0, 0x980), (0, 0xbc0), (0, 0xfa0), (1, 0x100), (1, 0x120), (1, 0x140)];

const UNTOUCHED: u32 = 0x5a5a_5a5a;
const NO_HIT: [u32; 3] = [0xf800_3c00, 0xfffe_03ff, 0x0fff_f800];
const PAST_THE_NEAR_SCENE: u32 = 1 << 15;
const MISSED: u16 = 0xbc00;

const BUNDLE: u32 = 2 * OWN / ENTRY + 1;
const LAST_VIEW: u32 = BUNDLE + 16;
const ZEROS: u32 = 16 << 20;

const WORD: DXGI_FORMAT = DXGI_FORMAT_R32_UINT;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

struct Scene {
    points: Vec<u32>,
    tiles: Vec<u32>,
    rays: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Answers {
    points: Vec<u32>,
    lengths: Vec<[u16; 2]>,
    bins: Vec<u32>,
    hits: Vec<u32>,
    materials: Vec<u32>,
    counted: Vec<u32>,
    of_the_title: Vec<u32>,
}

fn waits(point: u32) -> bool {
    point != NO_POINT && point & LEFT_OUT == 0 && point & TRACED != 0
}

fn length_before(at: u32) -> [u16; 2] {
    [0x3800, 0x3400 + at as u16]
}

fn scene(fewest: u32) -> Scene {
    let kind = |at: u32| match at % 7 {
        0 => NO_POINT,
        1 => TRACED | LEFT_OUT,
        2 => 1 << 30,
        3 => 0,
        4 => TRACED | 1 << 30,
        _ => TRACED,
    };
    let points = (0..POINTS).map(|at| kind(at) | (at & 0x1f)).collect();
    let rays = (0..POINTS).map(|at| (at * 1237 + 11) % POINTS).map(|at| (at % WIDE[0]) | ((at / WIDE[0]) << 16)).collect();
    let mut first = 0;
    let of_a_group = |group: u32| {
        let lanes = fewest + (group * 7) % (LANES + 1 - fewest);
        first += lanes;
        assert!(first <= POINTS, "more rays than points");
        (first - lanes) | ((lanes % LANES) << 27)
    };
    let before = (0..FIRST_GROUP).map(|group| (POINTS - 1 - group) | (1 << 27));
    let tiles = before.chain((0..GROUPS).map(of_a_group)).collect();
    Scene { points, tiles, rays }
}

impl Scene {
    fn untouched(&self) -> Answers {
        Answers {
            points: self.points.clone(),
            lengths: (0..POINTS).map(length_before).collect(),
            bins: vec![UNTOUCHED; POINTS as usize],
            hits: vec![UNTOUCHED; 3 * POINTS as usize],
            materials: vec![UNTOUCHED; POINTS as usize],
            counted: vec![UNTOUCHED; COUNTERS as usize],
            of_the_title: vec![UNTOUCHED; 4 * POINTS as usize],
        }
    }

    fn waiting(&self) -> impl Iterator<Item = usize> {
        let of_a_group = |&tile: &u32| {
            let lanes = (tile >> 27).wrapping_sub(1).min(LANES - 1) + 1;
            &self.rays[(tile & 0x7ff_ffff) as usize..][..lanes as usize]
        };
        let rays = self.tiles[FIRST_GROUP as usize..].iter().flat_map(of_a_group);
        rays.map(|&ray| ((ray >> 16) * WIDE[0] + (ray & 0xffff)) as usize).filter(|&at| waits(self.points[at]))
    }

    fn nothing_hit(&self) -> Answers {
        let mut answers = self.untouched();
        for at in self.waiting() {
            answers.lengths[at][0] = MISSED;
            answers.bins[at] = BIN;
            answers.hits[3 * at..][..3].copy_from_slice(&NO_HIT);
            answers.materials[at] = 0;
            answers.counted[(BIN + NUDGE) as usize] += 1;
        }
        answers
    }

    fn without_rays(&self) -> Answers {
        let mut answers = self.untouched();
        self.waiting().for_each(|at| answers.points[at] = NO_POINT);
        answers
    }
}

struct Room {
    bench: Bench,
    views: ID3D12DescriptorHeap,
    step: usize,
    held: Vec<ID3D12Resource>,
}

impl Room {
    fn on(device: &ID3D12Device) -> Room {
        let views = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: LAST_VIEW,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        Room {
            views: unsafe { device.CreateDescriptorHeap(&views) }.expect("a heap"),
            step: unsafe { device.GetDescriptorHandleIncrementSize(views.Type) } as usize,
            bench: Bench::on(device.clone()),
            held: Vec::new(),
        }
    }

    fn given(&mut self, bytes: u32, words: &[(u32, u32)]) -> ID3D12Resource {
        let (made, at) = self.bench.upload(bytes.into());
        unsafe { at.write_bytes(0, bytes as usize) };
        words.iter().for_each(|&(offset, word)| unsafe { at.add(offset as usize).cast::<u32>().write(word) });
        self.held.push(made.clone());
        made
    }

    fn list_of(&mut self, words: &[u32]) -> ID3D12Resource {
        let placed: Vec<_> = (0..).step_by(4).zip(words.iter().copied()).collect();
        self.given(4 * words.len() as u32, &placed)
    }

    fn untouched(&mut self, count: u32) -> ID3D12Resource {
        let (made, from) = (self.bench.room(4 * u64::from(count)), self.list_of(&vec![UNTOUCHED; count as usize]));
        self.held.push(made.clone());
        unsafe {
            self.bench.list.CopyBufferRegion(&made, 0, &from, 0, 4 * u64::from(count));
            self.bench.list.ResourceBarrier(&[transition(&made, D3D12_RESOURCE_STATE_COPY_DEST, WRITTEN)]);
        }
        made
    }

    fn taken_back(&mut self, buffer: &ID3D12Resource) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..unsafe { buffer.GetDesc() } };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let (device, copied) = (&self.bench.device, D3D12_RESOURCE_STATE_COPY_DEST);
        let mut copy: Option<ID3D12Resource> = None;
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, copied, None, &mut copy).expect("a buffer");
            self.bench.list.ResourceBarrier(&[transition(buffer, WRITTEN, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            self.bench.list.CopyBufferRegion(copy.as_ref().expect("a buffer"), 0, buffer, 0, desc.Width);
        }
        copy.expect("a buffer")
    }

    fn slot(&self, at: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        let first = unsafe { self.views.GetCPUDescriptorHandleForHeapStart() };
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first.ptr + at as usize * self.step }
    }

    fn shown(&self, at: u32) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        let first = unsafe { self.views.GetGPUDescriptorHandleForHeapStart() };
        D3D12_GPU_DESCRIPTOR_HANDLE { ptr: first.ptr + u64::from(at) * self.step as u64 }
    }

    fn read(&self, at: u32, seen: Seen) {
        let (resource, format, raw) = match seen {
            Seen::Picture(picture) => {
                unsafe { self.bench.device.CreateShaderResourceView(picture, None, self.slot(at)) };
                return;
            }
            Seen::Words(buffer) => (buffer, WORD, D3D12_BUFFER_SRV_FLAG_NONE),
            Seen::Bytes(buffer) => (buffer, DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_SRV_FLAG_RAW),
        };
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    NumElements: (unsafe { resource.GetDesc() }.Width / 4) as u32,
                    Flags: raw,
                    ..Default::default()
                },
            },
        };
        unsafe { self.bench.device.CreateShaderResourceView(resource, Some(&desc), self.slot(at)) };
    }

    fn write(&self, at: u32, seen: Seen) {
        let (resource, format, raw) = match seen {
            Seen::Picture(picture) => {
                unsafe { self.bench.device.CreateUnorderedAccessView(picture, None, None, self.slot(at)) };
                return;
            }
            Seen::Words(buffer) => (buffer, WORD, D3D12_BUFFER_UAV_FLAG_NONE),
            Seen::Bytes(buffer) => (buffer, DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_UAV_FLAG_RAW),
        };
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV {
                    NumElements: (unsafe { resource.GetDesc() }.Width / 4) as u32,
                    Flags: raw,
                    ..Default::default()
                },
            },
        };
        unsafe { self.bench.device.CreateUnorderedAccessView(resource, None, Some(&desc), self.slot(at)) };
    }
}

#[derive(Clone, Copy)]
enum Seen<'a> {
    Picture(&'a ID3D12Resource),
    Words(&'a ID3D12Resource),
    Bytes(&'a ID3D12Resource),
}

fn place(table: u8, offset: u32) -> u32 {
    (u32::from(table) * OWN + offset) / ENTRY
}

fn words(bytes: &[u8]) -> Vec<u32> {
    bytes.chunks_exact(4).map(|word| u32::from_le_bytes(word.try_into().expect("four bytes"))).collect()
}

fn mapped(copy: &ID3D12Resource) -> Vec<u32> {
    let count = unsafe { copy.GetDesc() }.Width as usize / 4;
    let mut at = std::ptr::null_mut();
    unsafe {
        copy.Map(0, None, Some(&mut at)).expect("mapped");
        std::slice::from_raw_parts(at.cast::<u32>(), count).to_vec()
    }
}

fn answered(made: &HostPipeline, scene: &Scene) -> Answers {
    let device = &crate::host::made().expect("a card").device;
    let mut room = Room::on(device);
    let zeros = room.given(ZEROS, &[]);
    let shifts = room.given(4 * LAST_VIEW, &[(4 * place(1, COUNTED), 4 * NUDGE)]);
    let surfaces = [0, 1, 2].map(|row| (16 * row, if row == SURFACE { WIDE[0] as f32 } else { 999.0 }.to_bits()));
    let rest = [(0x1ac, 65_535), (0x268, 0x8000_0007), (0x26c, 7), (0x270, BIN), (0x2f0, 0x4000), (0x300, 0.4f32.to_bits())];
    let block = room.given(4096, &[&surfaces[..], &rest].concat());
    let [tiles, rays] = [&scene.tiles, &scene.rays].map(|list| room.list_of(list));
    let [hits, materials, counted, of_the_title] = [3 * POINTS, POINTS, COUNTERS, 4 * POINTS].map(|count| room.untouched(count));
    let at = |x: u32, y: u32| y * WIDE[0] + x;
    let points = room.bench.picture(WORD, WIDE, |x, y| scene.points[at(x, y) as usize]);
    let lengths = room.bench.picture(DXGI_FORMAT_R16G16_FLOAT, WIDE, |x, y| length_before(at(x, y)));
    let bins = room.bench.picture(WORD, WIDE, |_, _| UNTOUCHED);
    let light = room.bench.picture(WORD, WIDE, |_, _| UNTOUCHED);
    let nothing = room.bench.picture(DXGI_FORMAT_R32_FLOAT, [1, 1], |_, _| 0f32);

    let views = |table: u8, offset: u32, slot: u32| match (table, offset) {
        (0, BLOCK) => room.read(slot, Seen::Bytes(&block)),
        (1, TILES) => room.read(slot, Seen::Words(&tiles)),
        (1, RAYS) => room.read(slot, Seen::Words(&rays)),
        (1, MATERIALS) => room.write(slot, Seen::Words(&materials)),
        (1, HITS) => room.write(slot, Seen::Words(&hits)),
        (1, COUNTED) => room.write(slot, Seen::Bytes(&counted)),
        (1, LENGTHS) => room.write(slot, Seen::Picture(&lengths)),
        (1, BINS) => room.write(slot, Seen::Picture(&bins)),
        (1, POINT) => room.write(slot, Seen::Picture(&points)),
        (1, LIGHT) => room.write(slot, Seen::Picture(&light)),
        (1, WORDS_OF_THE_TITLE) => room.write(slot, Seen::Words(&of_the_title)),
        (1, offset) if BYTES_OF_THE_TITLE.contains(&offset) => room.write(slot, Seen::Bytes(&of_the_title)),
        at if PICTURES_READ.contains(&at) => room.read(slot, Seen::Picture(&nothing)),
        _ => room.read(slot, Seen::Bytes(&zeros)),
    };
    for at in 0..2 * OWN / ENTRY {
        let (table, offset) = ((at * ENTRY / OWN) as u8, at * ENTRY % OWN);
        views(table, offset, place(table, offset));
    }
    let [stage] = made.stages.as_slice() else { panic!("one stage") };
    let bundled = stage.promoted_uav_bundle.as_ref();
    for &(k, _, table, entry, _) in bundled.into_iter().flat_map(|bundle| &bundle.entries) {
        views(table, entry * ENTRY, BUNDLE + u32::from(k));
    }
    let places: Vec<u32> = (0..2 * OWN / ENTRY).collect();
    let (tables, places) = (place(2, 0), room.list_of(&places));
    room.read(tables, Seen::Bytes(&places));

    let (param, count) = stage.user_data.expect("the title's words");
    let mut given = vec![0u32; count as usize];
    for word in &stage.translated().host.user_data {
        given[word.index as usize] = match word.root {
            RootType::Table => u32::from(word.slot) * OWN,
            RootType::Other(USER_PROMOTED_SRV_SHIFTS) => NUDGE << 30,
            _ => 0,
        };
    }
    (given[SURFACE_WORD], given[GROUP_WORD]) = (SURFACE, FIRST_GROUP);
    let list = room.bench.list.clone();
    let pictures = [&points, &lengths, &bins, &light];
    let go = |from, to| unsafe { list.ResourceBarrier(&pictures.map(|picture| transition(picture, from, to))) };
    go(READ, WRITTEN);
    unsafe {
        list.SetDescriptorHeaps(&[Some(room.views.clone())]);
        list.SetComputeRootSignature(&made.root);
        list.SetPipelineState(&made.pso);
        list.SetComputeRoot32BitConstants(param, count, given.as_ptr().cast(), 0);
        for &(slot, param) in &stage.root_srvs {
            match slot {
                SLOT_TABLES => list.SetComputeRootDescriptorTable(param, room.shown(tables)),
                SLOT_SHIFTS => list.SetComputeRootShaderResourceView(param, shifts.GetGPUVirtualAddress()),
                _ => list.SetComputeRootShaderResourceView(param, zeros.GetGPUVirtualAddress()),
            }
        }
        for &(_, param) in &stage.root_uavs {
            list.SetComputeRootUnorderedAccessView(param, of_the_title.GetGPUVirtualAddress());
        }
        for &(table, entry, param) in &stage.promoted_cbvs {
            assert_eq!((table, entry * ENTRY), (0, BLOCK));
            list.SetComputeRootConstantBufferView(param, block.GetGPUVirtualAddress());
        }
        for &(_, table, entry, _, param) in &stage.promoted_table_srvs {
            list.SetComputeRootDescriptorTable(param, room.shown(place(table, entry * ENTRY)));
        }
        if let Some(bundle) = bundled {
            list.SetComputeRootDescriptorTable(bundle.param, room.shown(BUNDLE));
        }
        list.Dispatch(GROUPS, 1, 1);
    }
    go(WRITTEN, READ);
    let copies = [&hits, &materials, &counted, &of_the_title].map(|buffer| room.taken_back(buffer));
    let pictures = room.bench.read_bytes(&pictures.map(|picture| (picture, 4)));
    let [points, lengths, bins, light] = [0, 1, 2, 3].map(|at| words(&pictures[at]));
    assert!(light.iter().all(|&texel| texel == UNTOUCHED), "the light of a hit");
    let [hits, materials, counted, of_the_title] = copies.each_ref().map(mapped);
    let lengths = lengths.iter().map(|&texel| [texel as u16, (texel >> 16) as u16]).collect();
    Answers { points, lengths, bins, hits, materials, counted, of_the_title }
}

fn with_the_titles_memory(mut host: HostShader) -> HostShader {
    host.root_srvs.push(SLOT_MEMORY);
    host.root_uavs.push(SLOT_FAULTS);
    host.user_data.push(UserData { index: 13, slot: 0, root: RootType::Other(USER_MEMORY_BASE), dword: 0 });
    host
}

fn held_back(made: &HostPipeline) -> bool {
    let [stage] = made.stages.as_slice() else { panic!("one stage") };
    let (memory, structures) = (stage.plan.memory, stage.plan.structures);
    memory && !structures && skip_binning(&stage.shader.hash, made.compute, memory, structures, stage.heap_structures, true)
}

fn ours_of(program: &Program) -> HostPipeline {
    let form = with_the_titles_memory(lists_form());
    let ours = written(&of_the_title(program), program, as_translated(form)).expect("ours");
    made_of(&[Arc::new(ours)], program.hash)
}

#[test]
fn a_program_of_ours_answers_where_the_titles_is_held_back_and_nowhere_else_unless_asked() {
    let asked = [None, Some("0"), Some(" 0 "), Some("1"), Some("x")];
    for (rays_off, held_back, answers) in [
        (true, true, [true, false, false, true, true]),
        (true, false, [false, false, false, true, false]),
        (false, true, [false; 5]),
        (false, false, [false; 5]),
    ] {
        let seen = asked.map(|asked| chosen(asked, rays_off, held_back));
        assert_eq!(seen, answers, "rays off {rays_off}, held back {held_back}");
    }
}

#[test]
fn rooms_reflect_no_sky_unasked_but_after_a_lost_card_or_where_nothing_answers() {
    let seen = [(false, false), (false, true), (true, false), (true, true)].map(|(held_back, lost)| rooms_unasked(held_back, lost));
    assert_eq!(seen, [true, false, false, false]);
}

#[test]
fn the_guard_of_the_radeon_cards_holds_the_titles_program_back_and_not_ours() {
    let name = "rayless::the_guard_of_the_radeon_cards_holds_the_titles_program_back_and_not_ours";
    if !alone(name, &[(LOT.switch, "1"), ("COROQ_TURNS", &format!("{}:1f", LOT.switch))]) {
        return;
    }
    structures::configure(false);
    assert!(wanted());
    let its = OnceLock::from(Some(as_translated(with_the_titles_memory(bound(&NOTHING_HIT)))));
    let title = Arc::new(title(NOTHING_HIT.hash.to_owned(), "compute", b"no console program", its));
    let titles = made_of(std::slice::from_ref(&title), NOTHING_HIT.hash);
    assert!(held_back(&titles) && !runs(&titles), "nothing answered for the rays");
    let ours = written(&title, &NOTHING_HIT, as_translated(with_the_titles_memory(lists_form()))).expect("ours");
    let pending = Pending::holding(made_of(&[Arc::new(ours)], NOTHING_HIT.hash));
    let made = pending.made.get().and_then(Option::as_ref).expect("made");
    assert!(runs(made) && !held_back(made));
    let turns = [0, 1, 2, 3].map(|turn| {
        crate::diag::turns::of_a_replay(turn);
        let now = of_this_turn(&pending, made);
        (runs(now), held_back(now))
    });
    assert_eq!(turns, [(true, false), (false, true), (true, false), (false, true)]);
}

#[test]
fn a_ray_that_hits_nothing_is_written_as_such_and_no_other_point_is_touched() {
    let name = "rayless::a_ray_that_hits_nothing_is_written_as_such_and_no_other_point_is_touched";
    if !alone(name, &[]) {
        return;
    }
    let scene = scene(ONE_RAY);
    let wanted = scene.nothing_hit();
    let missed = wanted.materials.iter().filter(|&&material| material == 0).count();
    assert!((300..1200).contains(&missed), "{missed} rays that hit nothing");
    assert_eq!(wanted.counted[(BIN + NUDGE) as usize], UNTOUCHED + missed as u32);
    let answers = answered(&ours_of(&NOTHING_HIT), &scene);
    let (vendor, device) = crate::host::profile_card();
    println!("played on {vendor:04x}:{device:04x}, {missed} rays that hit nothing");
    assert_same(&answers, &wanted);
}

#[test]
fn in_a_room_a_point_whose_reflection_is_not_on_the_screen_is_left_without_a_ray() {
    let name = "rayless::in_a_room_a_point_whose_reflection_is_not_on_the_screen_is_left_without_a_ray";
    if !alone(name, &[]) {
        return;
    }
    let scene = scene(ONE_RAY);
    let wanted = scene.without_rays();
    let changed = wanted.points.iter().zip(&scene.points).filter(|(after, before)| after != before).count();
    assert!((300..1200).contains(&changed), "{changed} points left without a ray");
    assert_same(&answered(&ours_of(&NO_RAY), &scene), &wanted);
}

#[test]
fn the_sky_goes_in_a_room_and_is_back_outdoors() {
    static INDOORS: AtomicU32 = AtomicU32::new(0);
    for asked in ["1", "0"] {
        if is_the_child() && std::env::var(ROOMS.switch).ok().as_deref() != Some(asked) {
            continue;
        }
        if !alone("rayless::the_sky_goes_in_a_room_and_is_back_outdoors", &[(LOT.switch, "1"), (ROOMS.switch, asked)]) {
            continue;
        }
        structures::configure(false);
        absent::set_indoors_source(|| f32::from_bits(INDOORS.load(Relaxed)));
        assert_eq!([wanted(), rooms_go_without()], [true, asked == "1"]);
        let room = IN_A_ROOM.get_or_init(|| ours_of(&NO_RAY));
        let pending = Pending::holding(ours_of(&NOTHING_HIT));
        let made = pending.made.get().and_then(Option::as_ref).expect("made");
        for (indoors, in_a_room) in [(0.0f32, false), (0.3, false), (0.5, true), (1.0, true), (0.0, false)] {
            INDOORS.store(indoors.to_bits(), Relaxed);
            let taken = of_this_turn(&pending, made);
            let wanted = if in_a_room && asked == "1" { room } else { made };
            assert!(std::ptr::eq(taken, wanted), "{}={asked}, {indoors} in a room", ROOMS.switch);
        }
        return;
    }
}

fn assert_same(seen: &Answers, wanted: &Answers) {
    let first = |a: &[u32], b: &[u32]| a.iter().zip(b).position(|(a, b)| a != b).map(|at| format!("{at}: {:x} {:x}", a[at], b[at]));
    let pairs = |all: &[[u16; 2]]| all.iter().map(|&[x, y]| u32::from(x) | u32::from(y) << 16).collect::<Vec<_>>();
    for (what, seen, wanted) in [
        ("points", &seen.points, &wanted.points),
        ("lengths", &pairs(&seen.lengths), &pairs(&wanted.lengths)),
        ("bins", &seen.bins, &wanted.bins),
        ("hits", &seen.hits, &wanted.hits),
        ("materials", &seen.materials, &wanted.materials),
        ("counters", &seen.counted, &wanted.counted),
        ("the title's own", &seen.of_the_title, &wanted.of_the_title),
    ] {
        assert_eq!(first(seen, wanted), None, "{what}");
    }
}

#[test]
fn a_program_that_sends_no_ray_asks_nothing_a_radeon_lacks() {
    let cards = that_are(|sheet| sheet.vendor == AMD);
    assert!(cards.len() >= 6);
    for sheet in cards {
        assert_eq!([&NOTHING_HIT, &NO_RAY].map(|program| missing(sheet, program.code)), [None, None], "{}", sheet.word);
    }
    for sheet in that_are(|_| true) {
        assert_eq!(missing(sheet, NO_RAY.code), None, "{}", sheet.word);
    }
}

#[test]
fn each_card_without_ray_tracing_has_its_rays_answered() {
    if !simulated::is_the_child() {
        of_each_card(module_path!(), "each_card_without_ray_tracing_has_its_rays_answered");
        return;
    }
    structures::configure(false);
    crate::host::install_warp_or_say_why();
    let card = sheet().expect("a card");
    let made = crate::host::made().is_some();
    let radeon = made && card.vendor == AMD;
    assert_eq!(crate::pipeline::amd::skip_walk(), radeon, "{}", card.word);
    assert_eq!([wanted(), rooms_go_without()], [radeon, made], "{}", card.word);
    assert_eq!(replaced_by(&of_the_title(&NOTHING_HIT)).is_some(), radeon, "{}", card.word);
    if radeon {
        let scene = scene(ONE_RAY);
        for (program, wanted) in [(&NOTHING_HIT, scene.nothing_hit()), (&NO_RAY, scene.without_rays())] {
            let made = ours_of(program);
            assert!(runs(&made) && !held_back(&made), "{}", card.word);
            assert_same(&answered(&made, &scene), &wanted);
        }
    } else if made {
        assert!(!in_use().contains(&NO_RAY.hash), "{}", card.word);
        let room = IN_A_ROOM.get_or_init(|| ours_of(&NO_RAY));
        assert!(in_use().contains(&NO_RAY.hash), "a loss is laid to it too, {}", card.word);
        let scene = scene(ONE_RAY);
        assert_same(&answered(room, &scene), &scene.without_rays());
    }
}

#[test]
fn switched_off_the_form_for_rooms_is_neither_made_nor_laid_a_loss_to() {
    if !simulated::is_the_child() {
        let geforce = that_are(|sheet| sheet.vendor == NVIDIA);
        assert!(!geforce.is_empty());
        let name = "switched_off_the_form_for_rooms_is_neither_made_nor_laid_a_loss_to";
        simulated::of_cards(&geforce, module_path!(), name, &[(ROOMS.switch, "0")]);
        return;
    }
    structures::configure(false);
    crate::host::install_warp_or_say_why();
    let card = sheet().expect("a card");
    assert_eq!([wanted(), rooms_go_without()], [false; 2], "{}", card.word);
    makes_the_one_for_rooms(&of_the_title(&NOTHING_HIT));
    assert!(IN_A_ROOM.get().is_none() && !in_use().contains(&NO_RAY.hash), "{}", card.word);
}

const AFTER_A_LOSS: &str = "COROQ_TEST_ROOMS_AFTER_A_LOSS";

fn a_session_with_rooms() {
    coroq_base::logging::init_session().expect("a log");
    structures::configure(false);
    crate::host::install_warp_or_say_why();
    let lost = std::env::var_os(AFTER_A_LOSS).is_some();
    assert_eq!(crate::host::our_shaders_rest(), lost);
    let asked = std::env::var(ROOMS.switch).ok();
    let on = asked.as_deref().map_or(!lost, |asked| asked == "1");
    assert_eq!([wanted(), rooms_go_without()], [false, on]);
    if lost && asked.is_none() {
        assert!(crate::host::gave_way_to_a_loss().1, "what F9 says of the session");
    }
    crate::diag::unclean_end::clean_exit();
    coroq_base::logging::shutdown();
    coroq_base::logging::flush();
}

#[test]
fn after_a_lost_card_rooms_have_their_sky_back_unasked_and_the_log_says_so() {
    const NAME: &str = "after_a_lost_card_rooms_have_their_sky_back_unasked_and_the_log_says_so";
    if simulated::is_the_child() {
        return a_session_with_rooms();
    }
    let folder = std::env::temp_dir().join(format!("coroq-rooms-after-a-loss-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    let geforce = that_are(|sheet| sheet.word == "rtx5080");
    for (lost, asked, on) in [(false, None, true), (true, None, false), (true, Some("1"), true), (true, Some("0"), false)] {
        if lost {
            let mark = "unix time 1, coroq 1.6.0, lost after 60 s, traced 0\nours: shaders\n";
            std::fs::write(folder.join("dred-next-session.txt"), mark).expect("what a lost card leaves");
        }
        let mut set = vec![("COROQ_LOG_DIR", folder.to_str().expect("a path"))];
        set.extend(lost.then_some((AFTER_A_LOSS, "1")));
        set.extend(asked.map(|asked| (ROOMS.switch, asked)));
        simulated::of_cards(&geforce, module_path!(), NAME, &set);
        let log = std::fs::read_to_string(folder.join("engine.log")).expect("the session's log");
        let said = log.lines().find(|line| line.contains("reflections without ray tracing: in a room, a point")).expect("said");
        let sky = if on { "so it reflects no sky" } else { "reflects the sky, as outdoors" };
        for part in [sky, &format!("on={on}"), &format!("lost={lost}"), "not in the session after a card lost"] {
            assert!(said.contains(part), "lost {lost}, asked {asked:?}, {part}: {said}");
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
#[ignore = "compares ours with the title's own program, from the file of COROQ_TEST_PROGRAMS, translated without ray tracing. \
            Its counts are compared with whole groups of 32 rays: with fewer, the software card's sum over a wave is wrong now and then"]
fn ours_writes_what_the_titles_own_program_writes_without_ray_tracing() {
    let name = "rayless::ours_writes_what_the_titles_own_program_writes_without_ray_tracing";
    if !alone(name, &[(ROOMS.switch, "1")]) {
        return;
    }
    structures::configure(false);
    assert!(!structures::queries() && !translator::chosen().host_queries());
    let mut file = File::open(std::env::var_os(cards::PROGRAMS).expect("COROQ_TEST_PROGRAMS")).expect("the programs");
    let container = std::iter::from_fn(|| next_container(&mut file))
        .find(|container| short_hash(blake3::hash(container)) == NOTHING_HIT.hash)
        .expect("the title's program");
    let of_the_file = |translated| title(NOTHING_HIT.hash.to_owned(), "compute", &container, translated);
    let form = || translate(&container, false, None, 0, true).expect("the lists' form");
    let words = form().host.user_data;
    let root_of = |index: usize| words.iter().find(|word| word.index as usize == index).map(|word| (word.root, word.slot));
    assert_eq!([4, 5].map(root_of), [Some((RootType::Table, 0)), Some((RootType::Table, 1))]);
    assert_eq!(root_of(GROUP_WORD), Some((RootType::Other(USER_GROUP_BASE), 0)));
    assert!(matches!(root_of(SURFACE_WORD), Some((RootType::Constants, _))));
    let used = form().used;
    let kind = |offset: u32| used.iter().find(|used| (used.slot, used.table_offset_dwords) == (1, offset / 4)).map(|used| used.kind);
    for offset in [MATERIALS, COUNTED, HITS, LENGTHS, BINS, POINT] {
        assert_eq!(kind(offset), Some(ResourceType::Uav), "{offset:#x}");
    }
    let title = Arc::new(of_the_file(OnceLock::new()));
    makes_the_one_for_rooms(&title);
    let room = IN_A_ROOM.get().expect("the form for rooms");
    assert_same(&answered(room, &scene(LANES)), &scene(LANES).without_rays());
    let ours = written(&title, &NOTHING_HIT, form()).expect("ours");
    let titles = of_the_file(OnceLock::from(Some(form())));
    let [ours, titles] = [ours, titles].map(|shader| made_of(&[Arc::new(shader)], NOTHING_HIT.hash));
    assert!(runs(&ours) && !runs(&titles) && !held_back(&ours) && held_back(&titles));
    for fewest in [ONE_RAY, LANES] {
        let scene = scene(fewest);
        let [seen, mut its] = [&ours, &titles].map(|made| answered(made, &scene));
        let near = its.hits.iter().step_by(3).filter(|&&hit| hit == NO_HIT[0] | PAST_THE_NEAR_SCENE).count();
        println!("the title's marks {near} rays as past the near scene");
        its.hits.iter_mut().step_by(3).filter(|hit| **hit == NO_HIT[0] | PAST_THE_NEAR_SCENE).for_each(|hit| *hit = NO_HIT[0]);
        if fewest < LANES {
            its.counted.clone_from(&seen.counted);
        }
        assert_same(&its, &scene.nothing_hit());
        assert_same(&seen, &its);
    }
}

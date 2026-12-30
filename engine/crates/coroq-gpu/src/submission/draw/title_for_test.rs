// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use coroq_shader::ResourceType;
use coroq_shader::emit::HostShader;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::State;
use crate::device::object::This;
use crate::pipeline::host::BundlePlan;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::descriptor::host::promoted::{RAW_BUFFER, TYPED_BUFFER, view_shape};
use crate::submission::descriptor::{self as title, View, stage};
use crate::textures::resource::{PAGEABLE_IIDS, placed_desc_key};
use crate::textures::{events, mips};

pub(super) mod calls;
pub(super) mod ledger;
pub(super) mod rooms;

pub(crate) const CHILD: &str = "COROQ_TEST_FROM_STAGED_CHILD";
const COPY_FOR: &str = "COROQ_TEST_COPY_FOR";
const COPIES_AT_MOST: usize = 2;

pub(super) fn on_warp() {
    crate::host::install_warp();
    ledger::keep();
}

pub(crate) fn is_the_child() -> bool {
    std::env::var_os(CHILD).is_some()
}

pub(crate) fn a_copy_for(module: &str, name: &str) -> std::process::Command {
    let test = format!("{}::{name}", module.split_once("::").expect("a module").1);
    let mut copies: Vec<String> = std::env::var(COPY_FOR).iter().flat_map(|of| of.split(' ')).map(str::to_owned).collect();
    if copies.contains(&test) || copies.len() >= COPIES_AT_MOST {
        panic!(
            "this process is already a copy of the test program, for {copies:?}, and would start another one, for {test}: \
             a test asks is_the_child() of the same module as what starts it"
        );
    }
    copies.push(test.clone());
    let mut copy = std::process::Command::new(std::env::current_exe().expect("test executable"));
    copy.args(["--exact", &test, "--nocapture", "--test-threads=1", "--include-ignored"]).env(COPY_FOR, copies.join(" "));
    copy
}

pub(crate) fn a_process_for(module: &str, name: &str, warp: bool) -> std::process::Command {
    let mut test = a_copy_for(module, name);
    test.env(CHILD, "1");
    if warp {
        test.env("COROQ_D3D12_WARP", "1").env("COROQ_CARD_TIMES", "1");
    }
    test
}

pub(crate) fn in_a_process_of_its_own(module: &str, name: &str, warp: bool) {
    in_a_process_with(module, name, warp, &[]);
}

pub(crate) fn in_a_process_with(module: &str, name: &str, warp: bool, more: &[(&str, &str)]) {
    let mut test = a_process_for(module, name, warp);
    let output = test.envs(more.iter().copied()).output().expect("run the test in a process of its own");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{}\n{stdout}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{stdout}");
}

#[test]
fn a_copy_of_the_test_program_never_starts_its_own_test_again() {
    const NAME: &str = "a_copy_of_the_test_program_never_starts_its_own_test_again";
    if std::env::var_os(COPY_FOR).is_none() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    let starts = |name: &str| std::panic::catch_unwind(|| a_copy_for(module_path!(), name)).ok();
    assert!(starts(NAME).is_none(), "itself, without end");
    let another = starts("another").expect("a test may need the process of another one");
    let copies = another.get_envs().find(|(name, _)| *name == COPY_FOR).and_then(|(_, of)| of?.to_str()).expect("its mark");
    unsafe { std::env::set_var(COPY_FOR, copies) };
    assert!([NAME, "another", "a third"].iter().all(|name| starts(name).is_none()), "one inside another, and no more");
}

#[derive(Default)]
pub(super) struct Differences(BTreeMap<String, (u64, String)>);

impl Differences {
    pub(super) fn note(&mut self, what: String, example: impl FnOnce() -> String) {
        self.0.entry(what).or_insert_with(|| (0, example())).0 += 1;
    }

    pub(super) fn none(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn told(&self, of: &str) {
        self.0.iter().for_each(|(what, (count, example))| println!("{of}: {what}, {count} times, first {example}\n"));
    }
}

pub(super) fn empty_shader(packed_shifts: bool) -> HostShader {
    HostShader {
        stage: coroq_shader::HwStage::Ps,
        dxil: Vec::new(),
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        direct_cbvs: Vec::new(),
        promoted_cbvs: Vec::new(),
        promoted_srvs: Vec::new(),
        promoted_table_srvs: Vec::new(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: Vec::new(),
        raw_uav_shift_base: 0,
        packed_shifts,
    }
}

pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(super) fn below(&mut self, n: u32) -> u32 {
        (self.roll() >> 32) as u32 % n
    }

    pub(super) fn one_in(&mut self, n: u32) -> bool {
        self.below(n) == 0
    }

    pub(super) fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len() as u32) as usize]
    }
}

pub(super) fn words<T, const COUNT: usize>(value: &T) -> [u32; COUNT] {
    assert!(size_of::<T>() == COUNT * 4);
    unsafe { std::ptr::from_ref(value).cast::<[u32; COUNT]>().read_unaligned() }
}

pub(super) fn made(make: impl FnOnce(*mut This) -> i32) -> This {
    let mut out = std::ptr::null();
    assert_eq!(make(&mut out), 0);
    out
}

pub(super) fn release(object: This) {
    unsafe {
        let release = (*object).table().add(2).read();
        std::mem::transmute::<*const (), extern "system" fn(This) -> u32>(release)(object);
    }
}

pub(super) fn view_heap(count: u32, visible: bool) -> This {
    let words = [0, count, u32::from(visible), 0, 0, 0, 0, 0];
    made(|out| title::create_heap(std::ptr::null(), words.as_ptr().cast(), &PAGEABLE_IIDS[0], out))
}

pub(super) fn sampler_heap(count: u32) -> This {
    let words = [D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER.0 as u32, count, 1, 0, 0, 0, 0, 0];
    made(|out| title::create_heap(std::ptr::null(), words.as_ptr().cast(), &PAGEABLE_IIDS[0], out))
}

pub(super) fn object(desc: &D3D12_RESOURCE_DESC) -> This {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    made(|out| {
        crate::textures::resource::create_committed(
            std::ptr::null(),
            std::ptr::from_ref(&heap).cast(),
            0,
            std::ptr::from_ref(desc).cast(),
            0,
            std::ptr::null(),
            &PAGEABLE_IIDS[0],
            out,
        )
    })
}

pub(super) fn texture(dimension: D3D12_RESOURCE_DIMENSION, size: u32, depth: u16, mips: u16) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: dimension,
        Width: size.into(),
        Height: size,
        DepthOrArraySize: depth,
        MipLevels: mips,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    }
}

pub(super) fn buffer(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    }
}

pub(super) const BUFFER_BYTES: u64 = 64 << 10;
pub(super) const PLANE: D3D12_RESOURCE_DIMENSION = D3D12_RESOURCE_DIMENSION_TEXTURE2D;

pub(super) fn some_object(dice: &mut Dice) -> D3D12_RESOURCE_DESC {
    match dice.below(10) {
        0 | 1 => texture(PLANE, 64, 1, 1 + dice.below(4) as u16),
        2 => texture(PLANE, 64, 4, 1),
        3 => texture(D3D12_RESOURCE_DIMENSION_TEXTURE3D, 32, 8, 1),
        4 => texture(PLANE, 64, 6, 2),
        5 => D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..texture(PLANE, 32, 1, 1) },
        6 => D3D12_RESOURCE_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            ..texture(PLANE, 64, 1, 1)
        },
        _ => buffer(BUFFER_BYTES),
    }
}

pub(super) fn buffer_srv(dice: &mut Dice, bytes: u64) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    let (format, element, stride, flags) = dice.of(&[
        (DXGI_FORMAT_R32_FLOAT, 4, 0, D3D12_BUFFER_SRV_FLAG_NONE),
        (DXGI_FORMAT_R32G32B32A32_FLOAT, 16, 0, D3D12_BUFFER_SRV_FLAG_NONE),
        (DXGI_FORMAT_UNKNOWN, 16, 16, D3D12_BUFFER_SRV_FLAG_NONE),
        (DXGI_FORMAT_UNKNOWN, 12, 12, D3D12_BUFFER_SRV_FLAG_NONE),
        (DXGI_FORMAT_R32_TYPELESS, 4, 0, D3D12_BUFFER_SRV_FLAG_RAW),
    ]);
    let all = (bytes / element) as u32;
    let first = dice.below(all / 2);
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV {
                FirstElement: first.into(),
                NumElements: 1 + dice.below(all - first),
                StructureByteStride: stride,
                Flags: flags,
            },
        },
    }
}

pub(super) fn buffer_uav(dice: &mut Dice, bytes: u64) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    let (format, element, stride, flags) = dice.of(&[
        (DXGI_FORMAT_R32_FLOAT, 4, 0, D3D12_BUFFER_UAV_FLAG_NONE),
        (DXGI_FORMAT_UNKNOWN, 16, 16, D3D12_BUFFER_UAV_FLAG_NONE),
        (DXGI_FORMAT_R32_TYPELESS, 4, 0, D3D12_BUFFER_UAV_FLAG_RAW),
    ]);
    let all = (bytes / element) as u32;
    let first = dice.below(all / 2);
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_UAV {
                FirstElement: first.into(),
                NumElements: 1 + dice.below(all - first),
                StructureByteStride: stride,
                CounterOffsetInBytes: 0,
                Flags: flags,
            },
        },
    }
}

pub(super) fn texture_srv(dice: &mut Dice, of: &D3D12_RESOURCE_DESC) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    let mips = u32::from(of.MipLevels);
    let slices = u32::from(of.DepthOrArraySize);
    let (dimension, anonymous) = if of.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D {
        (
            D3D12_SRV_DIMENSION_TEXTURE3D,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture3D: D3D12_TEX3D_SRV { MipLevels: mips, ..Default::default() } },
        )
    } else if slices == 6 && dice.one_in(2) {
        (
            D3D12_SRV_DIMENSION_TEXTURECUBE,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 { TextureCube: D3D12_TEXCUBE_SRV { MipLevels: mips, ..Default::default() } },
        )
    } else if slices > 1 && dice.one_in(2) {
        let first = dice.below(slices);
        (
            D3D12_SRV_DIMENSION_TEXTURE2DARRAY,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2DArray: D3D12_TEX2D_ARRAY_SRV {
                    MipLevels: mips,
                    FirstArraySlice: first,
                    ArraySize: slices - first,
                    ..Default::default()
                },
            },
        )
    } else {
        let first = dice.below(mips);
        (
            D3D12_SRV_DIMENSION_TEXTURE2D,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: first, MipLevels: mips - first, ..Default::default() },
            },
        )
    };
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: match of.Format {
            DXGI_FORMAT_R32_TYPELESS => DXGI_FORMAT_R32_FLOAT,
            _ => dice.of(&[DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB]),
        },
        ViewDimension: dimension,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: anonymous,
    }
}

pub(super) fn texture_uav() -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV::default() },
    }
}

pub(super) fn placed_buffer(dice: &mut Dice, from: u64, bytes: u64, at: u64) {
    if dice.one_in(3) {
        let desc = placed(from, &words(&buffer_uav(dice, bytes)));
        title::create_placed_uav(NOTHING, &words(&buffer(bytes)), &desc, at);
    } else {
        placed_buffer_read(dice, from, bytes, at);
    }
}

pub(super) fn placed_buffer_read(dice: &mut Dice, from: u64, bytes: u64, at: u64) {
    let desc = placed(from, &words(&buffer_srv(dice, bytes)));
    title::create_placed_srv(NOTHING, &words(&buffer(bytes)), &desc, at);
}

fn placed(from: u64, view: &[u32; 10]) -> [u32; 16] {
    let mut desc = [0; 16];
    desc[..10].copy_from_slice(view);
    (desc[10], desc[11]) = (from as u32, (from >> 32) as u32);
    desc
}

fn fed_buffer(dice: &mut Dice, memory: u64, at: u64) {
    const MOST: u32 = 32;
    let bytes = 256 * u64::from(1 + dice.below(MOST));
    let from = memory + 256 * u64::from(dice.below(GRAPHICS_BYTES as u32 / 256 - MOST));
    let stride = dice.of(&[0, 12, 16]);
    let (format, flags) = match stride {
        0 => (DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_SRV_FLAG_RAW),
        _ => (DXGI_FORMAT_UNKNOWN, D3D12_BUFFER_SRV_FLAG_NONE),
    };
    let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV {
                FirstElement: 0,
                NumElements: bytes as u32 / stride.max(4),
                StructureByteStride: stride,
                Flags: flags,
            },
        },
    };
    let mut desc = [0; 16];
    desc[..10].copy_from_slice(&words::<_, 10>(&view));
    (desc[10], desc[11]) = (from as u32, (from >> 32) as u32);
    title::create_placed_srv(NOTHING, &words(&buffer(bytes)), &desc, at);
}

fn constants(dice: &mut Dice, memory: u64, bytes: usize, at: u64) {
    let from = memory + 256 * u64::from(dice.below(bytes as u32 / 256 - 4));
    title::create_cbv(NOTHING, &[from as u32, (from >> 32) as u32, 256 * (1 + dice.below(4)), 0], at);
}

pub(super) type Streamed = (u64, D3D12_RESOURCE_DESC);

pub(super) fn stream(dice: &mut Dice, memory: u64) -> Streamed {
    let desc = texture(PLANE, 64, 1, 1 + dice.below(4) as u16);
    let handle = mips::hand_out_loaded(&mips::Loaded {
        texture: memory as usize,
        desc: words(&desc),
        memory: memory as usize,
        size: MEMORY / 2,
        row_prefix_len: 0,
    });
    assert!(mips::is_loaded(handle));
    (handle, desc)
}

fn show(dice: &mut Dice, (from, of): Streamed, at: u64) {
    let mut desc = [0; 16];
    desc[..10].copy_from_slice(&words::<_, 10>(&texture_srv(dice, &of)));
    (desc[10], desc[11]) = (from as u32, (from >> 32) as u32);
    title::create_placed_srv(NOTHING, &words(&of), &desc, at);
}

static SHOWN_BY: Mutex<BTreeMap<u64, Vec<u64>>> = Mutex::new(BTreeMap::new());

fn handle_of(desc: &[u32; 16]) -> u64 {
    u64::from(desc[10]) | u64::from(desc[11]) << 32
}

fn note_shown(handle: u64, texture: &ID3D12Resource) {
    let number = ledger::number(texture.as_raw());
    let mut shown = SHOWN_BY.lock().unwrap();
    let textures = shown.entry(handle).or_default();
    if !textures.contains(&number) {
        textures.push(number);
    }
}

pub(super) fn stream_again((handle, desc): Streamed) -> Arc<events::Hosted> {
    let key = placed_desc_key(&words(&desc));
    let shape = events::handle_shape(&key, 0).expect("a layout");
    let hosted = events::Hosted::for_loaded(&shape).expect("a texture");
    events::handle_shows(handle, key, 0, shape, hosted.clone());
    events::handles_sent(&[(handle, None, hosted.clone())]);
    hosted
}

pub(super) const TABLES: u32 = 8;
pub(super) const MEMORY: u64 = 4 << 20;
pub(super) const MEMORY_AT: usize = 0x30_0000_0000;
const GRAPHICS_BYTES: usize = 128 << 10;
pub(super) const NOTHING: This = std::ptr::null();

pub(super) struct Objects {
    pub(super) dice: Dice,
    pub(super) all: Vec<(usize, D3D12_RESOURCE_DESC)>,
    streamed: Vec<Streamed>,
}

#[derive(Clone, Copy)]
pub(super) struct Title {
    pub(super) slots: u32,
    pub(super) heap: usize,
    shown: u64,
    spare: u64,
    pub(super) memory: u64,
}

impl State {
    pub(super) fn names_its_own_for_test(&self, host: &HostHeap, slot: u32) -> bool {
        !host.in_the_ring_for_test(slot) || self.dynamic.iter().any(|run| run.has_for_test(slot))
    }
}

pub(super) fn shown_as(view: Option<&View>) -> ResourceType {
    match view {
        Some(View::Unordered(..) | View::Placed(true, ..)) => ResourceType::Uav,
        _ => ResourceType::Srv,
    }
}

pub(super) fn is_streamed(view: Option<&View>) -> bool {
    view.is_some_and(events::shows_handle)
}

impl Title {
    pub(super) fn new(seed: u64, slots: u32, objects: usize) -> (Self, Objects) {
        Self::with(seed, slots, objects, false)
    }

    pub(super) fn fed(seed: u64, slots: u32, objects: usize) -> (Self, Objects) {
        Self::with(seed, slots, objects, true)
    }

    fn with(seed: u64, slots: u32, objects: usize, fed: bool) -> (Self, Objects) {
        let mut dice = Dice(seed | 1);
        let (heap, spare) = (view_heap(slots, true), view_heap(slots, false));
        let start = |heap: This| title::heap(heap).end() - u64::from(slots) * 32;
        let memory = if fed {
            crate::memory::fed_heap::title_memory::tests::shown_to_the_layer(MEMORY_AT, MEMORY as usize)
        } else {
            unsafe { VirtualAlloc(MEMORY_AT as *const _, MEMORY as usize, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) as u64 }
        };
        assert_ne!(memory, 0);
        let heap_of_graphics = crate::memory::regions::GRAPHICS_HEAP;
        crate::memory::regions::reserved(memory as usize, GRAPHICS_BYTES, MEM_RESERVE, heap_of_graphics, PAGE_READWRITE, false);
        if fed {
            use crate::memory::shadow;
            crate::memory::fed_heap::hooked();
            shadow::register(memory as usize, memory, GRAPHICS_BYTES as u64);
            assert!(shadow::find(memory, GRAPHICS_BYTES as u64).is_some_and(|copy| copy.fed()));
        }
        let all = (0..objects)
            .map(|_| {
                let desc = some_object(&mut dice);
                (object(&desc) as usize, desc)
            })
            .collect();
        let streamed = (0..objects / 2).map(|_| stream(&mut dice, memory)).collect();
        let title = Title { slots, heap: heap as usize, shown: start(heap), spare: start(spare), memory };
        let mut objects = Objects { dice, all, streamed };
        (0..slots).for_each(|slot| title.describe(&mut objects, title.at(slot)));
        (title, objects)
    }

    pub(super) fn at(&self, slot: u32) -> u64 {
        self.shown + u64::from(slot) * 32
    }

    pub(super) fn view(&self, slot: u32) -> Option<View> {
        title::view(self.at(slot))
    }

    pub(super) fn describe(&self, objects: &mut Objects, at: u64) {
        let Objects { dice, all, streamed } = objects;
        let null = std::ptr::null();
        match dice.below(20) {
            0 => title::create_srv(NOTHING, null, &words(&texture_srv(dice, &texture(PLANE, 64, 1, 1))), at),
            1 => title::create_uav(NOTHING, null, null, &words(&texture_uav()), at),
            2 => {
                let from = self.memory + u64::from(dice.below(1024)) * 256;
                title::create_cbv(NOTHING, &[from as u32, (from >> 32) as u32, 256 * (1 + dice.below(4)), 0], at);
            }
            3..=6 => {
                let bytes = 256 * u64::from(1 + dice.below(64));
                let from = self.memory + u64::from(dice.below(1024)) * 256;
                placed_buffer(dice, from, bytes, at);
            }
            7..=11 => {
                let texture = match dice.below(5) {
                    0 => (self.memory + (MEMORY / 2) + u64::from(dice.below(16)) * (64 << 10), texture(PLANE, 64, 1, 1)),
                    _ => dice.of(streamed),
                };
                show(dice, texture, at);
            }
            _ => {
                let (object, desc) = dice.of(all);
                let object = object as This;
                let of_buffer = desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
                let writable = desc.Flags == D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
                match (of_buffer, writable && dice.one_in(2)) {
                    (true, true) => title::create_uav(NOTHING, object, null, &words(&buffer_uav(dice, BUFFER_BYTES)), at),
                    (true, false) => title::create_srv(NOTHING, object, &words(&buffer_srv(dice, BUFFER_BYTES)), at),
                    (false, true) => title::create_uav(NOTHING, object, null, &words(&texture_uav()), at),
                    (false, false) if dice.one_in(6) && desc.Format != DXGI_FORMAT_R32_TYPELESS => {
                        title::create_srv(NOTHING, object, std::ptr::null(), at)
                    }
                    (false, false) => title::create_srv(NOTHING, object, &words(&texture_srv(dice, &desc)), at),
                }
            }
        }
    }

    pub(super) fn describe_as_a_town(&self, objects: &mut Objects, lists: u32, textures: u32) {
        assert!(lists * textures <= self.slots);
        let shown = |k: u32| self.spare + u64::from(k) * 32;
        for k in 0..lists * textures {
            loop {
                self.describe(objects, shown(k));
                match title::view(shown(k)) {
                    None | Some(View::Constant(..)) => {}
                    Some(View::Placed(_, resource, _)) if resource[0] == D3D12_RESOURCE_DIMENSION_BUFFER.0 as u32 => {}
                    Some(_) => break,
                }
            }
        }
        for slot in 0..self.slots {
            let (dice, at) = (&mut objects.dice, self.at(slot));
            let list = (slot / (self.slots / lists)).min(lists - 1);
            match dice.below(100) {
                0..=39 => fed_buffer(dice, self.memory, at),
                40..=57 => constants(dice, self.memory, GRAPHICS_BYTES, at),
                58..=60 => constants(dice, self.memory + GRAPHICS_BYTES as u64, GRAPHICS_BYTES, at),
                _ => title::copy_simple(NOTHING, 1, at, shown(list * textures + dice.below(textures)), 0),
            }
        }
    }

    pub(super) fn describe_some(&self, objects: &mut Objects) {
        let n = 1 + objects.dice.below(6);
        let to = objects.dice.below(self.slots - n);
        if objects.dice.one_in(2) {
            (0..n).for_each(|k| self.describe(objects, self.at(to + k)));
        } else {
            let from = self.spare + u64::from(objects.dice.below(self.slots - n)) * 32;
            (0..u64::from(n)).for_each(|k| self.describe(objects, from + k * 32));
            title::copy_simple(NOTHING, n, self.at(to), from, 0);
        }
    }

    pub(super) fn show_some_elsewhere(&self, dice: &mut Dice) {
        let n = 1 + dice.below(4);
        let [from, to] = [0; 2].map(|_: u32| dice.below(self.slots / 2 - n));
        let (from, to) = if dice.one_in(2) { (from, to + self.slots / 2) } else { (from + self.slots / 2, to) };
        title::copy_simple(NOTHING, n, self.at(to), self.at(from), 0);
    }

    pub(super) fn describe_placed_again(&self) {
        for slot in 0..self.slots {
            match self.view(slot) {
                Some(View::Placed(true, resource, desc)) => title::create_placed_uav(NOTHING, &resource, &desc, self.at(slot)),
                Some(View::Placed(false, resource, desc)) => title::create_placed_srv(NOTHING, &resource, &desc, self.at(slot)),
                _ => {}
            }
        }
    }

    pub(super) fn replace_object(&self, objects: &mut Objects) {
        let k = objects.dice.below(objects.all.len() as u32) as usize;
        release(objects.all[k].0 as This);
        let desc = some_object(&mut objects.dice);
        objects.all[k] = (object(&desc) as usize, desc);
    }

    pub(super) fn stream_some(&self, objects: &mut Objects) {
        let Objects { dice, streamed, .. } = objects;
        let k = dice.below(streamed.len() as u32) as usize;
        if dice.one_in(4) {
            mips::field_names(streamed[k].0, false);
            streamed[k] = stream(dice, self.memory);
        } else {
            drop(stream_again(streamed[k]));
        }
    }

    pub(super) fn all_wait_for_a_draw(&self, objects: &Objects, change: u64, replaced: bool) {
        for &streamed in &objects.streamed {
            mips::timing::requested(streamed.0, change, 1, None, 0);
            if replaced {
                drop(stream_again(streamed));
            }
            mips::timing::resident(streamed.0, change, change, 0, || false);
        }
    }

    pub(super) fn waits_for_a_draw(&self, slot: u32) -> Option<bool> {
        let Some(View::Placed(false, _, desc)) = self.view(slot).filter(|view| is_streamed(Some(view))) else { return None };
        Some(mips::timing::awaits_a_draw(handle_of(&desc)))
    }

    pub(super) fn stream_some_then_show_it(&self, objects: &mut Objects) -> bool {
        let Objects { dice, streamed, .. } = objects;
        let k = dice.below(streamed.len() as u32) as usize;
        if !dice.one_in(4) {
            let (handle, desc) = streamed[k];
            let mut view = [0; 16];
            (view[10], view[11]) = (handle as u32, (handle >> 32) as u32);
            let until_now = events::lookup(&View::Placed(false, words(&desc), view)).ok();
            if let Some(texture) = until_now.as_ref().and_then(|(hosted, _)| hosted.made()) {
                note_shown(handle, texture);
            }
            note_shown(handle, stream_again(streamed[k]).texture(events::Maker::Thread).expect("a texture"));
            return false;
        }
        let old = std::mem::replace(&mut streamed[k], stream(dice, self.memory)).0;
        for slot in 0..self.slots {
            if let Some(View::Placed(false, _, desc)) = self.view(slot)
                && handle_of(&desc) == old
            {
                show(dice, streamed[k], self.at(slot));
            }
        }
        mips::field_names(old, false);
        true
    }

    pub(super) fn tell_a_change(&self, objects: &mut Objects) {
        let Objects { dice, all, .. } = objects;
        let from = self.memory + u64::from(dice.below(1024)) * 256;
        let (object, desc) = dice.of(all);
        match crate::textures::resource::buffer_bytes(object as This) {
            Some((data, len)) if dice.one_in(2) => stage::changed(data as u64, data as u64 + len),
            _ if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER && dice.one_in(3) => stage::changed(from, from + (64 << 10)),
            _ => stage::changed(from, from + 256),
        }
    }

    pub(super) fn entry_for(&self, dice: &mut Dice, table: u32, kind: ResourceType) -> u32 {
        let mut entry = dice.below(self.slots - TABLES);
        for _ in 0..8 {
            let view = self.view(table + entry);
            let constant = matches!(view, Some(View::Constant(..)));
            if dice.one_in(16) || view.is_some() && !constant && shown_as(view.as_ref()) == kind {
                break;
            }
            entry = dice.below(self.slots - TABLES);
        }
        entry
    }

    pub(super) fn asked_shape(&self, dice: &mut Dice, slot: u32, kind: ResourceType) -> u8 {
        let shape = match self.view(slot).map_or(0, |view| view_shape(&view) & 0x3F) {
            0 => 2,
            _ if dice.one_in(12) => dice.of(&[2, 4, 5, 7, TYPED_BUFFER, RAW_BUFFER]),
            TYPED_BUFFER if dice.one_in(3) => RAW_BUFFER,
            shape => shape,
        };
        shape | if kind == ResourceType::Srv && dice.one_in(8) { 0x80 } else { 0 }
    }

    pub(super) fn plan(&self, dice: &mut Dice, tables: [u32; 2], kind: ResourceType) -> Rc<BundlePlan> {
        let count = 1 + dice.below(40) as u8;
        let mut entries = Vec::new();
        let mut raw = 0;
        for at in 0..count {
            if dice.one_in(5) {
                continue;
            }
            let table = dice.below(2) as u8;
            let first = tables[usize::from(table)];
            let entry = self.entry_for(dice, first, kind);
            let shape = self.asked_shape(dice, first + entry, kind);
            let shift = if shape & 0x3F == RAW_BUFFER && raw < 16 { raw } else { 0xFF };
            raw += u8::from(shift != 0xFF);
            entries.push((at, shift, table, entry, shape));
        }
        Rc::new(BundlePlan::new(0, count, entries))
    }

    pub(super) fn copied_as_they_are(&self, tables: [u32; 2]) -> Vec<(u8, u32, u8)> {
        let shown = |slot: u32| {
            let view = self.view(slot).filter(|view| !matches!(view, View::Constant(..)))?;
            let shape = view_shape(&view);
            (shown_as(Some(&view)) == ResourceType::Srv && shape != 0 && shape != RAW_BUFFER).then_some(shape)
        };
        (0u8..)
            .zip(tables)
            .flat_map(|(table, first)| (0..self.slots - TABLES).map(move |entry| (table, first, entry)))
            .filter_map(|(table, first, entry)| Some((table, entry, shown(first + entry)?)))
            .collect()
    }

    pub(super) fn streamed_now(&self, slot: u32) -> Option<(ledger::Written, u32, u64)> {
        let record = title::staged_record(self.at(slot)).filter(|_| is_streamed(self.view(slot).as_ref()))?;
        let host = title::heap(self.heap as This).host()?;
        let (at, shift, address) = host.slot_for_test(stage::quick(&record)?.index);
        Some((ledger::written(at)?, shift, address))
    }

    pub(super) fn shown_by_one(&self, slot: u32, one: u64, other: u64) -> bool {
        let Some(View::Placed(false, _, desc)) = self.view(slot) else { return false };
        let shown = SHOWN_BY.lock().unwrap();
        let Some(textures) = shown.get(&handle_of(&desc)) else { return false };
        textures.contains(&one) && textures.contains(&other)
    }

    pub(super) fn carries_a_slot(&self, slot: u32) -> bool {
        title::staged_record(self.at(slot)).and_then(|r| stage::quick(&r)).is_some_and(|q| q.carried)
    }

    pub(super) fn makes_its_own(&self, slot: u32, shape: u8) -> bool {
        shape & 0x3F == RAW_BUFFER && matches!(self.view(slot), Some(View::Constant(..)))
    }
}

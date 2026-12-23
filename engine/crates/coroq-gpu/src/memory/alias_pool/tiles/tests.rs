// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_formats::texture::{Swizzle, TextureDesc};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::*;
use crate::device::object::This;
use crate::host::card_as::tests::{is_the_child, of_each_card};

const MB: u64 = 1 << 20;
const TARGET: D3D12_RESOURCE_FLAGS = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
const UNORDERED: D3D12_RESOURCE_FLAGS = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
const DEPTH: D3D12_RESOURCE_FLAGS = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
const RENDERED: Swizzle = Swizzle::SW_64KB_R_X;

fn picture(width: u64, height: u32, levels: u16, format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width,
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: levels,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    }
}

fn warp() -> ID3D12Device10 {
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
        device.expect("WARP device").cast().expect("reserved resources with a layout")
    }
}

fn title_texture(desc: &D3D12_RESOURCE_DESC, swizzle: Swizzle) -> Texture {
    Texture::new(&TextureDesc {
        dimension: Dimension::Tex2d,
        width: desc.Width as u32,
        height: desc.Height,
        depth_or_array: u32::from(desc.DepthOrArraySize),
        mips: u32::from(desc.MipLevels),
        format: desc.Format.0 as u32,
        samples: 1,
        swizzle,
    })
    .expect("a layout")
}

#[test]
fn the_pool_is_mapped_in_pages_only_where_they_are_asked_for() {
    for (setting, tier, on) in [
        (None, 3, false),
        (Some("1"), 3, true),
        (Some(" 1 "), 2, true),
        (Some("1"), 1, false),
        (Some("0"), 3, false),
        (Some("words"), 3, false),
    ] {
        assert_eq!(on_from(setting, tier), on, "{setting:?} {tier}");
    }
}

#[test]
fn tiles_side_by_side_are_mapped_in_one_run() {
    let at = |heap, tile| layout::Spot { heap, tile };
    let spots = [at(0, 4), at(0, 5), at(0, 6), at(1, 7), at(1, 8), at(1, 3), at(0, 7)];
    let run = |heap, at, count| Run { heap, at, count };
    assert_eq!(runs(&spots), [run(0, 4, 3), run(1, 7, 2), run(1, 3, 1), run(0, 7, 1)]);
    assert_eq!(runs(&[]), []);
}

fn elements_agree(tiling: &Tiling, title: &Texture, blocks: &[Option<u32>]) -> usize {
    let there = &title.planes[0].layout;
    let side = there.desc.block;
    let mips = (tiling.levels.len() as u32) / there.slices;
    let mut seen = HashSet::new();
    for slice in 0..there.slices {
        for mip in 0..mips {
            let level = &there.mips[mip as usize];
            let host = &tiling.levels[(slice * mips + mip) as usize];
            for (x, y) in (0..level.height).step_by(3).flat_map(|y| (0..level.width).step_by(3).map(move |x| (x, y))) {
                let tile = if host.StartTileIndexInOverallResource == PACKED_TILE {
                    if tiling.packed.NumTilesForPackedMips != 1 {
                        continue;
                    }
                    tiling.packed.StartTileIndexInOverallResource
                } else {
                    let (column, row) = (x * side / tiling.shape[0], y * side / tiling.shape[1]);
                    host.StartTileIndexInOverallResource + row * host.WidthInTiles + column
                };
                if let Some(block) = blocks[tile as usize] {
                    let at = there.locate_element(mip, x, y, slice).expect("an address");
                    assert_eq!(at / TILE, u64::from(block), "slice {slice} level {mip} element {x},{y}");
                    seen.insert(tile);
                }
            }
        }
    }
    let used: Vec<u32> = blocks.iter().flatten().copied().collect();
    assert_eq!(used.iter().collect::<HashSet<_>>().len(), used.len(), "one tile for one block");
    assert_eq!(seen.len(), used.len(), "every tile read");
    used.len()
}

#[test]
fn each_tile_stands_for_the_block_the_console_keeps_the_same_texels_in() {
    let device = warp();
    let shape = |width, height, levels, format| picture(width, height, levels, format, UNORDERED);
    let slices = |slices, desc: D3D12_RESOURCE_DESC| D3D12_RESOURCE_DESC { DepthOrArraySize: slices, ..desc };
    for desc in [
        shape(1712, 960, 1, DXGI_FORMAT_R11G11B10_FLOAT),
        shape(1920, 1080, 1, DXGI_FORMAT_R16G16B16A16_FLOAT),
        shape(1920, 1080, 1, DXGI_FORMAT_R8_UNORM),
        shape(961, 541, 1, DXGI_FORMAT_R8G8_UNORM),
        shape(130, 70, 1, DXGI_FORMAT_R32G32B32A32_FLOAT),
        shape(1024, 1024, 11, DXGI_FORMAT_R8G8B8A8_UNORM),
        shape(1712, 960, 6, DXGI_FORMAT_R11G11B10_FLOAT),
        slices(4, shape(512, 512, 1, DXGI_FORMAT_R16_FLOAT)),
        picture(2048, 1024, 1, DXGI_FORMAT_BC7_UNORM, D3D12_RESOURCE_FLAG_NONE),
        picture(2048, 2048, 12, DXGI_FORMAT_BC1_UNORM, D3D12_RESOURCE_FLAG_NONE),
    ] {
        let what = format!("{}x{} {:?}", desc.Width, desc.Height, desc.Format);
        let tiling = tiling_of(&device, &desc, &[]).expect("a tiling");
        let title = title_texture(&desc, Swizzle::SW_64KB_S);
        let blocks = blocks_of(&tiling, &title).expect("the console's blocks are tiles");
        assert_eq!(blocks.len(), tiling.tiles as usize);
        let there = &title.planes[0].layout;
        let small = there.mips.iter().filter(|level| level.tail.is_some()).count();
        let own = if tiling.packed.NumTilesForPackedMips == 0 { small.saturating_sub(1) * there.slices as usize } else { 0 };
        assert_eq!(
            blocks.len() - elements_agree(&tiling, &title, &blocks),
            own,
            "{what}: of {} tiles, those of the small levels the console packs in one block",
            tiling.tiles
        );
        if desc.Flags == UNORDERED {
            let rendered = blocks_of(&tiling, &title_texture(&desc, RENDERED));
            assert_eq!(rendered, Some(blocks), "{what}: another order of the texels inside the blocks");
        }
    }
}

#[test]
fn a_layout_whose_blocks_are_not_tiles_is_mapped_page_after_page() {
    let device = warp();
    let desc = picture(1024, 1024, 1, DXGI_FORMAT_R8G8B8A8_UNORM, UNORDERED);
    let tiling = tiling_of(&device, &desc, &[]).expect("a tiling");
    for swizzle in [Swizzle::SW_4KB_S, Swizzle::LINEAR] {
        assert_eq!(blocks_of(&tiling, &title_texture(&desc, swizzle)), None);
    }
    let other = picture(1024, 1024, 1, DXGI_FORMAT_R16G16B16A16_FLOAT, UNORDERED);
    assert_eq!(blocks_of(&tiling, &title_texture(&other, RENDERED)), None);
}

fn on_page(k: usize) -> ([usize; 2], usize, usize) {
    ([7, k], 0, PAGE)
}

fn member(desc: D3D12_RESOURCE_DESC, size: u64, pages: usize) -> (One, Console) {
    let one = One { address: 0, desc, size, alignment: TILE, heap: super::super::kind(&desc), start: None };
    (one, Console { on_pages: (0..pages).map(on_page).collect(), bytes: (pages * PAGE) as u64 })
}

#[test]
fn a_member_is_mapped_only_where_its_tiles_cost_little_more_than_its_bytes() {
    let device = warp();
    let desc = picture(1024, 1024, 1, DXGI_FORMAT_R8G8B8A8_UNORM, UNORDERED);
    let tiling = tiling_of(&device, &desc, &[]).expect("a tiling");
    let under = |title| Under { blocks: (0..64).collect(), title, casts: Box::default() };
    let known = || under(Some(Arc::new(title_texture(&desc, RENDERED))));
    let (one, console) = member(desc, 4 * MB, 64);
    let page = |part: &Option<Part>| part.map(|part| part.page[1]);

    let (asked, kind) = ask(&one, &console, &known(), Some(&tiling));
    assert!(kind == Kind::Exact && asked.whole.is_none() && asked.parts.len() == 64);
    let mut pages: Vec<_> = asked.parts.iter().map(page).collect();
    pages.sort_unstable();
    assert_eq!(pages, (0..64).map(Some).collect::<Vec<_>>());

    let (asked, kind) = ask(&one, &console, &under(None), Some(&tiling));
    assert!(kind == Kind::Paged && asked.whole.is_none());
    assert!(asked.parts.iter().map(page).eq((0..64).map(Some)));

    let few = Under { blocks: (32..64).collect(), ..known() };
    let (_, half) = member(desc, 4 * MB, 32);
    let (asked, kind) = ask(&one, &half, &few, Some(&tiling));
    assert!(kind == Kind::Exact);
    assert_eq!(asked.parts.iter().filter(|part| part.is_none()).count(), 32);

    let off_the_page = One { address: 4096, ..one.clone() };
    assert!(ask(&off_the_page, &console, &known(), Some(&tiling)).1 == Kind::Paged);

    let small = One { size: MB, ..one.clone() };
    let (_, little) = member(desc, MB, 16);
    let (asked, kind) = ask(&small, &little, &known(), Some(&tiling));
    assert!(kind == Kind::Whole && asked.whole == Some(1) && asked.parts.len() == 16);

    let depth = One { alignment: 4 * MB, ..one };
    let (asked, kind) = ask(&depth, &console, &known(), None);
    assert!(kind == Kind::Whole && asked.whole == Some(64) && asked.parts.len() == 64);

    let (buffer, console) = member(super::super::buffer_desc(3 * TILE), 3 * TILE, 3);
    let (asked, _) = ask(&buffer, &console, &under(None), None);
    assert_eq!((asked.class, asked.parts.len()), (BUFFERS, 3));
}

#[test]
fn what_never_shared_well_in_blocks_does_not_share_in_tiles() {
    let float = |width, format| picture(width, 512, 1, format, TARGET | UNORDERED);
    let over = |from: usize, pages: usize| Console {
        on_pages: (from..from + pages).map(on_page).collect(),
        bytes: (pages * PAGE) as u64,
    };
    let ones: Vec<One> = [
        float(1024, DXGI_FORMAT_R16G16B16A16_FLOAT),
        float(1024, DXGI_FORMAT_R32G32B32A32_FLOAT),
        float(2048, DXGI_FORMAT_R16G16B16A16_FLOAT),
        float(1024, DXGI_FORMAT_R8G8B8A8_UNORM),
        float(1024, DXGI_FORMAT_R11G11B10_FLOAT),
        picture(512, 256, 1, DXGI_FORMAT_R11G11B10_FLOAT, TARGET | UNORDERED),
    ]
    .map(|desc| member(desc, 4 * MB, 0).0)
    .into();
    let console = [over(0, 64), over(32, 64), over(0, 64), over(0, 64), over(0, 64), over(0, 64)];
    let mut shares: Vec<Vec<bool>> = (0..6).map(|i| (0..6).map(|j| i != j).collect()).collect();
    let [half, torn] = keep_apart(&ones, &console, &mut shares);
    assert_eq!(half, 1);
    assert!(shares[5].iter().all(|&share| !share) && shares.iter().all(|row| !row[5]));
    let together: Vec<(usize, usize)> =
        (0..5).flat_map(|i| (i + 1..5).map(move |j| (i, j))).filter(|&(i, j)| shares[i][j]).collect();
    assert_eq!(together, [(0, 2), (0, 3), (0, 4), (1, 3), (2, 3), (2, 4), (3, 4)]);
    assert_eq!(torn, 3);
}

pub(crate) const HALF: usize = 64 << 20;

fn physical(from: usize, to: usize, out: &mut Vec<(usize, [usize; 2])>) -> bool {
    let first = from & !(PAGE - 1);
    out.extend((first..to).step_by(PAGE).map(|at| (at, [1, at % HALF / PAGE])));
    true
}

pub(crate) fn one_memory_at_two_addresses() -> usize {
    let base = unsafe { VirtualAlloc(std::ptr::null(), 2 * HALF, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    assert_ne!(base, 0);
    let base = base.next_multiple_of(PAGE);
    crate::memory::regions::mapped_pages_from(physical);
    crate::memory::regions::reserved(base, 2 * HALF - PAGE, 0x2040_2000, 0x23, 0x2404, false);
    assert_eq!(crate::memory::regions::pool_ranges().len(), 1);
    base
}

pub(crate) fn colour_at(at: usize, width: u64, height: u32) -> This {
    title_object(at, &picture(width, height, 1, DXGI_FORMAT_R8G8B8A8_UNORM, TARGET | UNORDERED), RENDERED)
}

pub(crate) fn target_at(at: usize, width: u64, height: u32) -> This {
    title_object(at, &picture(width, height, 1, DXGI_FORMAT_R8G8B8A8_UNORM, TARGET), RENDERED)
}

fn title_object(at: usize, desc: &D3D12_RESOURCE_DESC, swizzle: Swizzle) -> This {
    let desc = D3D12_RESOURCE_DESC { Layout: D3D12_TEXTURE_LAYOUT(0x100 | swizzle.0 as i32), ..*desc };
    let mut out: This = std::ptr::null();
    let made = crate::textures::resource::create_at_address(
        std::ptr::dangling(),
        at as u64,
        std::ptr::from_ref(&desc).cast(),
        0,
        std::ptr::null(),
        &crate::textures::resource::PAGEABLE_IIDS[0],
        &mut out,
    );
    assert_eq!(made, 0);
    out
}

fn host_texture(object: This) -> ID3D12Resource {
    let drawn_first = super::super::rules::Touch::Target;
    super::super::rules::touching(drawn_first, || crate::textures::resource::host_side(object))
        .expect("a host texture")
        .0
        .texture
        .clone()
}

fn turned(texture: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(texture) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
        ..Default::default()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum LeftIn {
    State(D3D12_RESOURCE_STATES),
    Layout(D3D12_BARRIER_LAYOUT),
}

impl From<D3D12_RESOURCE_STATES> for LeftIn {
    fn from(state: D3D12_RESOURCE_STATES) -> Self {
        Self::State(state)
    }
}

impl From<D3D12_BARRIER_LAYOUT> for LeftIn {
    fn from(layout: D3D12_BARRIER_LAYOUT) -> Self {
        Self::Layout(layout)
    }
}

type Laid = (D3D12_BARRIER_LAYOUT, D3D12_BARRIER_ACCESS);

fn laid_out(list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, before: Laid, after: Laid) {
    let barrier = D3D12_TEXTURE_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_ALL,
        SyncAfter: D3D12_BARRIER_SYNC_ALL,
        AccessBefore: before.1,
        AccessAfter: after.1,
        LayoutBefore: before.0,
        LayoutAfter: after.0,
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    };
    let group = D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: &barrier },
    };
    unsafe { list.cast::<ID3D12GraphicsCommandList7>().expect("a list with layouts").Barrier(&[group]) };
}

impl LeftIn {
    fn around(self, list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, read: bool, copy: impl FnOnce()) {
        let (state, laid) = if read {
            (D3D12_RESOURCE_STATE_COPY_SOURCE, (D3D12_BARRIER_LAYOUT_COPY_SOURCE, D3D12_BARRIER_ACCESS_COPY_SOURCE))
        } else {
            (D3D12_RESOURCE_STATE_COPY_DEST, (D3D12_BARRIER_LAYOUT_COPY_DEST, D3D12_BARRIER_ACCESS_COPY_DEST))
        };
        match self {
            Self::State(own) => unsafe {
                list.ResourceBarrier(&[turned(texture, own, state)]);
                copy();
                list.ResourceBarrier(&[turned(texture, state, own)]);
            },
            Self::Layout(own) => {
                let own = (own, D3D12_BARRIER_ACCESS_COMMON);
                laid_out(list, texture, own, laid);
                copy();
                laid_out(list, texture, laid, own);
            }
        }
    }
}

pub(crate) struct Card {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    sent: std::cell::Cell<u64>,
}

impl Card {
    pub(crate) fn new(host: &crate::host::Host) -> Self {
        unsafe {
            let allocator: ID3D12CommandAllocator =
                host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list: ID3D12GraphicsCommandList =
                host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
            list.Close().expect("closed");
            let fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            Self { allocator, list, fence, sent: std::cell::Cell::new(0) }
        }
    }

    pub(crate) fn run(&self, host: &crate::host::Host, record: impl FnOnce(&ID3D12GraphicsCommandList)) {
        let value = self.sent.get() + 1;
        self.sent.set(value);
        unsafe {
            self.allocator.Reset().expect("reset");
            self.list.Reset(&self.allocator, None).expect("reset");
            record(&self.list);
            self.list.Close().expect("closed");
            host.run_own(&self.list, &self.fence, value).expect("sent");
            self.fence.SetEventOnCompletion(value, windows::Win32::Foundation::HANDLE::default()).expect("done");
        }
        assert_eq!(unsafe { self.fence.GetCompletedValue() }, value);
    }

    fn cleared(&self, host: &crate::host::Host, texture: &ID3D12Resource, colour: [f32; 4]) {
        self.run(host, |list| unsafe {
            let target = host.rtv(0, Some(texture), None);
            list.ResourceBarrier(&[turned(texture, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            list.ClearRenderTargetView(target, &colour, None);
            list.ResourceBarrier(&[turned(texture, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COMMON)]);
        });
    }

    fn read(&self, host: &crate::host::Host, texture: &ID3D12Resource) -> Vec<Vec<u32>> {
        self.read_in(host, (texture, 0), D3D12_RESOURCE_STATE_COMMON)
    }

    pub(crate) fn read_in(
        &self,
        host: &crate::host::Host,
        (texture, part): (&ID3D12Resource, u32),
        left_in: impl Into<LeftIn>,
    ) -> Vec<Vec<u32>> {
        let picture = Beside::new(host, (texture, part), D3D12_HEAP_TYPE_READBACK);
        self.run(host, |list| {
            left_in.into().around(list, texture, true, || unsafe {
                list.CopyTextureRegion(&picture.in_the_buffer(), 0, 0, 0, &part_of(texture, part), None);
            });
        });
        picture.rows().map(|row| row.to_vec()).collect()
    }

    pub(crate) fn filled_in(
        &self,
        host: &crate::host::Host,
        (texture, part): (&ID3D12Resource, u32),
        left_in: impl Into<LeftIn>,
        word: u32,
    ) {
        let picture = Beside::new(host, (texture, part), D3D12_HEAP_TYPE_UPLOAD);
        picture.rows().for_each(|row| row.fill(word));
        self.run(host, |list| {
            left_in.into().around(list, texture, false, || unsafe {
                list.CopyTextureRegion(&part_of(texture, part), 0, 0, 0, &picture.in_the_buffer(), None);
            });
        });
    }
}

fn part_of(texture: &ID3D12Resource, part: u32) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: part },
    }
}

struct Beside {
    buffer: ID3D12Resource,
    place: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    rows: usize,
    words: usize,
}

impl Beside {
    fn new(host: &crate::host::Host, (texture, part): (&ID3D12Resource, u32), heap: D3D12_HEAP_TYPE) -> Self {
        let desc = crate::host::desc_of(texture);
        let mut place = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let (mut rows, mut row, mut bytes) = (0, 0, 0);
        let mut made: Option<ID3D12Resource> = None;
        let state = if heap == D3D12_HEAP_TYPE_UPLOAD { D3D12_RESOURCE_STATE_GENERIC_READ } else { D3D12_RESOURCE_STATE_COPY_DEST };
        unsafe {
            host.device.GetCopyableFootprints(
                &desc, part, 1, 0, Some(&mut place), Some(&mut rows), Some(&mut row), Some(&mut bytes),
            );
            let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..super::super::buffer_desc(bytes) };
            let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)
                .expect("a buffer beside the texture");
        }
        Self { buffer: made.expect("a buffer beside the texture"), place, rows: rows as usize, words: row as usize / 4 }
    }

    fn in_the_buffer(&self) -> D3D12_TEXTURE_COPY_LOCATION {
        D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(&self.buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: self.place },
        }
    }

    fn rows(&self) -> impl Iterator<Item = &mut [u32]> {
        let mut data = std::ptr::null_mut();
        unsafe { self.buffer.Map(0, None, Some(&mut data)) }.expect("the buffer's bytes");
        let first = unsafe { data.cast::<u8>().add(self.place.Offset as usize) };
        (0..self.rows).map(move |y| {
            let start = unsafe { first.add(y * self.place.Footprint.RowPitch as usize) };
            unsafe { std::slice::from_raw_parts_mut(start.cast::<u32>(), self.words) }
        })
    }
}

pub(crate) fn every_word(rows: &[Vec<u32>], word: u32) -> bool {
    !rows.is_empty() && rows.iter().flatten().all(|&read| read == word)
}

#[test]
fn every_card_shares_the_pool_page_for_page() {
    if !is_the_child() {
        for (sheet, said) in of_each_card(module_path!(), "every_card_shares_the_pool_page_for_page") {
            println!("{}: {}", sheet.word, said.lines().filter_map(|line| line.strip_prefix("card| ")).collect::<String>());
        }
        return;
    }
    unsafe {
        std::env::set_var("COROQ_ALIAS_TILES", "1");
        std::env::set_var("COROQ_ALIAS_SHARE", "1");
    }
    crate::host::install_warp_or_say_why();
    let sheet = crate::host::card_as::sheet().expect("the card asked for");
    let Some(host) = crate::host::host() else {
        assert_eq!(sheet.word, "rx580", "the one card without the barriers the engine needs");
        println!("card| cannot start");
        return;
    };
    let (textures, depth, left_out) = in_one_pool();
    let mapped = |texture: &ID3D12Resource| {
        unsafe { texture.GetDesc() }.Layout == D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE
    };
    let tier = crate::memory::sparse::host_tier();
    assert_eq!(on(), tier >= 2);
    assert!(textures.iter().all(|texture| mapped(texture) == on()));
    assert!(!mapped(&depth));
    if !on() {
        println!("card| tiled resources of tier {tier}: blocks");
        return;
    }
    assert_eq!(pictures_kept(host, &textures), [true; 4], "{KEPT:?}");

    {
        let state = super::super::state();
        let layout = &state.as_ref().expect("a pool").layouts[0];
        let one_heap = sheet.offer.resource_heaps >= 2;
        for place in layout.places.values() {
            let used: Vec<usize> = match &place.spot {
                Spot::At { heap, .. } => vec![*heap],
                Spot::Tiles(runs) => runs.0.iter().map(|run| run.heap as usize).collect(),
            };
            let flags = if one_heap { [D3D12_HEAP_FLAG_NONE; 3] } else { heap_flags(false) };
            for heap in used {
                assert_eq!(super::super::heap_shape(&layout.heaps[heap]).flags, flags[super::super::kind(&place.desc)].0);
            }
        }
        let held: u64 = layout.heaps.iter().map(|heap| super::super::heap_shape(heap).bytes).sum();
        assert_eq!(held, (8 + 8 + 4 + 1 + 1) * MB, "one tile for one page of the title");
        assert_eq!(layout.heaps.len(), if one_heap { 2 } else { 3 });
        println!("card| tiles of tier {tier}, heaps of tier {}, {} MB", 1 + i32::from(one_heap), held >> 20);
    }
    assert!(super::super::buffer(left_out, MB).is_some());
    super::super::unwritten::keep_apart(left_out as u64, MB);
    assert!(super::super::buffer(left_out, MB).is_none(), "a buffer a program left out would write is not shared");
    let [textures_mapped, tiles] = [&MAPPED[0], &MAPPED[1]].map(|n| n.load(Ordering::Relaxed));
    assert_eq!((textures_mapped, tiles), (6, 128 + 128 + 128 + 32 + 64 + 16));
    ahead_of(host, true);
    assert!(!HELD.load(Ordering::Relaxed) && lock(&UNDER_WAY).is_empty(), "nothing held once the card has passed");
    assert_eq!(WAITED.load(Ordering::Relaxed), SENT.load(Ordering::Relaxed));
}

#[test]
#[ignore = "runs on the card of this PC, with COROQ_ALIAS_SHARE=1, and COROQ_ALIAS_TILES=1 for pages, 0 for blocks"]
fn this_pcs_card_keeps_the_pictures_of_textures_that_share_the_pool() {
    let host = crate::host::host().expect("a Direct3D 12 device");
    let (textures, ..) = in_one_pool();
    let kept = pictures_kept(host, &textures);
    println!("{}: {}", if on() { "pages" } else { "blocks" }, std::array::from_fn::<_, 4, _>(|i| format!("{} {}", KEPT[i], kept[i])).join(", "));
    assert!(kept[0] && kept[3]);
}

const KEPT: [&str; 4] =
    ["its own picture", "the same pages under two addresses", "the pages of a texture of another format", "no other page"];

fn pictures_kept(host: &crate::host::Host, [first, again, wide, small, ..]: &[ID3D12Resource; 6]) -> [bool; 4] {
    let card = Card::new(host);
    card.cleared(host, first, [0.2, 0.4, 0.6, 1.0]);
    let [own, same] = [first, again].map(|texture| every_word(&card.read(host, texture), 0xff99_6633));
    card.cleared(host, wide, [1.0; 4]);
    let other_format = every_word(&card.read(host, small), 0x3c00_3c00);
    [own, same, other_format, every_word(&card.read(host, first), 0xff99_6633)]
}

fn in_one_pool() -> ([ID3D12Resource; 6], ID3D12Resource, usize) {
    let base = one_memory_at_two_addresses();

    let colour = picture(2048, 1024, 1, DXGI_FORMAT_R8G8B8A8_UNORM, TARGET | UNORDERED);
    let wide = picture(1024, 1024, 1, DXGI_FORMAT_R16G16B16A16_FLOAT, TARGET);
    let small = picture(1024, 512, 1, DXGI_FORMAT_R8G8B8A8_UNORM, TARGET);
    let depth = picture(1024, 1024, 1, DXGI_FORMAT_D32_FLOAT, DEPTH);
    let over_depth = picture(2048, 512, 1, DXGI_FORMAT_R8G8B8A8_UNORM, TARGET);
    let sampled = picture(512, 512, 1, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_NONE);
    let buffer = super::super::buffer_desc(MB);
    let (second, eight, sixteen, last) = (base + HALF, 8 << 20, 16 << 20, 24 << 20);
    let [first, again, wide, small, depth, over_depth, sampled, _] = [
        (base, &colour, RENDERED),
        (second, &colour, RENDERED),
        (second + eight, &wide, RENDERED),
        (base + eight, &small, RENDERED),
        (base + sixteen, &depth, Swizzle::SW_64KB_Z_X),
        (second + sixteen, &over_depth, RENDERED),
        (base + last, &sampled, Swizzle::SW_64KB_S),
        (second + last + MB as usize, &buffer, Swizzle::LINEAR),
    ]
    .map(|(at, desc, swizzle)| title_object(at, desc, swizzle));
    let textures = [first, again, wide, small, over_depth, sampled].map(host_texture);
    (textures, host_texture(depth), second + last + MB as usize)
}

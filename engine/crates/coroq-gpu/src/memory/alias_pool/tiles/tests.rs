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
use crate::host::card_as::tests::{is_the_child, of_cards, of_each_card, that_are};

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
    for (setting, tier, fits, on) in [
        (None, 3, true, false),
        (None, 3, false, false),
        (Some("auto"), 3, true, true),
        (Some(" auto "), 2, true, true),
        (Some("auto"), 3, false, false),
        (Some("auto"), 1, true, false),
        (Some("1"), 3, false, true),
        (Some(" 1 "), 2, false, true),
        (Some("1"), 1, true, false),
        (Some("0"), 3, true, false),
        (Some("words"), 3, true, false),
    ] {
        let for_this_card = left_to_the_card(setting) && fits;
        assert_eq!(on_from(setting, tier, for_this_card), on, "{setting:?} {tier} {fits}");
    }
}

#[test]
fn pages_left_to_the_card_serve_a_small_nvidia_card_that_traces_rays() {
    use crate::host::vendor_profile::{AMD, INTEL};
    for (vendor, up_to_ten_gb, rays_off, pages) in [
        (NVIDIA, true, false, true),
        (NVIDIA, true, true, false),
        (NVIDIA, false, false, false),
        (AMD, true, false, false),
        (INTEL, true, false, false),
    ] {
        assert_eq!(small_and_traces(vendor, up_to_ten_gb, rays_off), pages, "{vendor:#x} {up_to_ten_gb} {rays_off}");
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

    let (asked, kind) = ask(&one, &console, &known(), Some(&tiling), Buffers::Apart);
    assert!(kind == Kind::Exact && asked.whole.is_none() && asked.parts.len() == 64);
    let mut pages: Vec<_> = asked.parts.iter().map(page).collect();
    pages.sort_unstable();
    assert_eq!(pages, (0..64).map(Some).collect::<Vec<_>>());

    let (asked, kind) = ask(&one, &console, &under(None), Some(&tiling), Buffers::Apart);
    assert!(kind == Kind::Paged && asked.whole.is_none());
    assert!(asked.parts.iter().map(page).eq((0..64).map(Some)));

    let few = Under { blocks: (32..64).collect(), ..known() };
    let (_, half) = member(desc, 4 * MB, 32);
    let (asked, kind) = ask(&one, &half, &few, Some(&tiling), Buffers::Apart);
    assert!(kind == Kind::Exact);
    assert_eq!(asked.parts.iter().filter(|part| part.is_none()).count(), 32);

    let off_the_page = One { address: 4096, ..one.clone() };
    assert!(ask(&off_the_page, &console, &known(), Some(&tiling), Buffers::Apart).1 == Kind::Paged);

    let small = One { size: MB, ..one.clone() };
    let (_, little) = member(desc, MB, 16);
    let (asked, kind) = ask(&small, &little, &known(), Some(&tiling), Buffers::Apart);
    assert!(kind == Kind::Whole && asked.whole == Some(1) && asked.parts.len() == 16);

    let depth = One { alignment: 4 * MB, ..one };
    let (asked, kind) = ask(&depth, &console, &known(), None, Buffers::Apart);
    assert!(kind == Kind::Whole && asked.whole == Some(64) && asked.parts.len() == 64);

    let (buffer, console) = member(super::super::buffer_desc(3 * TILE), 3 * TILE, 3);
    let buffer = One { heap: 0, ..buffer };
    for (buffers, class) in [(Buffers::Apart, BUFFERS), (Buffers::WhereNoneGoesOn, 0), (Buffers::Everywhere, 0)] {
        let (asked, _) = ask(&buffer, &console, &under(None), None, buffers);
        assert_eq!((asked.class, asked.parts.len()), (class, 3));
    }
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

struct Words {
    buffer: ID3D12Resource,
    count: usize,
}

impl Words {
    fn placed(host: &crate::host::Host, (at, bytes): (usize, u64)) -> Self {
        let (heap, offset) = super::super::buffer(at, bytes).expect("a place in the pool");
        let buffer = host.uav_buffer_from(&heap, offset, bytes).expect("a buffer in the pool");
        Self { buffer, count: bytes as usize / 4 }
    }

    fn copied(&self, host: &crate::host::Host, card: &Card, heap: D3D12_HEAP_TYPE, with: impl FnOnce(&mut [u32])) {
        let bytes = self.count as u64 * 4;
        let beside = in_the_pc(host, bytes, heap);
        let copy = |to: &ID3D12Resource, from: &ID3D12Resource| {
            card.run(host, |list| unsafe { list.CopyBufferRegion(to, 0, from, 0, bytes) });
        };
        if heap == D3D12_HEAP_TYPE_READBACK {
            copy(&beside, &self.buffer);
        }
        let mut data = std::ptr::null_mut();
        unsafe { beside.Map(0, None, Some(&mut data)) }.expect("the buffer's bytes");
        with(unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), self.count) });
        unsafe { beside.Unmap(0, None) };
        if heap == D3D12_HEAP_TYPE_UPLOAD {
            copy(&self.buffer, &beside);
        }
    }

    fn filled(&self, host: &crate::host::Host, card: &Card, word: u32) {
        self.copied(host, card, D3D12_HEAP_TYPE_UPLOAD, |words| words.fill(word));
    }

    fn all(&self, host: &crate::host::Host, card: &Card, word: u32) -> bool {
        let mut all = false;
        self.copied(host, card, D3D12_HEAP_TYPE_READBACK, |words| all = words.iter().all(|&read| read == word));
        all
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

fn in_the_pc(host: &crate::host::Host, bytes: u64, heap: D3D12_HEAP_TYPE) -> ID3D12Resource {
    let state = if heap == D3D12_HEAP_TYPE_UPLOAD { D3D12_RESOURCE_STATE_GENERIC_READ } else { D3D12_RESOURCE_STATE_COPY_DEST };
    let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..super::super::buffer_desc(bytes) };
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }
        .expect("a buffer in the PC's memory");
    made.expect("a buffer in the PC's memory")
}

impl Beside {
    fn new(host: &crate::host::Host, (texture, part): (&ID3D12Resource, u32), heap: D3D12_HEAP_TYPE) -> Self {
        let desc = crate::host::desc_of(texture);
        let mut place = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let (mut rows, mut row, mut bytes) = (0, 0, 0);
        unsafe {
            host.device.GetCopyableFootprints(
                &desc, part, 1, 0, Some(&mut place), Some(&mut rows), Some(&mut row), Some(&mut bytes),
            );
        }
        Self { buffer: in_the_pc(host, bytes, heap), place, rows: rows as usize, words: row as usize / 4 }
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
    let layer = host.device.cast::<ID3D12InfoQueue>().ok();
    let told = || -> Vec<(i32, String)> {
        let Some(queue) = &layer else { return Vec::new() };
        let one = |i: u64| unsafe {
            let mut size = 0;
            queue.GetMessage(i, None, &mut size).ok()?;
            let mut buffer = vec![0u64; size.div_ceil(8)];
            let message = buffer.as_mut_ptr().cast::<D3D12_MESSAGE>();
            queue.GetMessage(i, Some(message), &mut size).ok()?;
            let text = std::slice::from_raw_parts((*message).pDescription.cast::<u8>(), (*message).DescriptionByteLength.saturating_sub(1));
            ((*message).Severity.0 <= D3D12_MESSAGE_SEVERITY_WARNING.0).then(|| ((*message).ID.0, String::from_utf8_lossy(text).into_owned()))
        };
        let told = (0..unsafe { queue.GetNumStoredMessages() }).filter_map(one).collect();
        unsafe { queue.ClearStoredMessages() };
        told
    };
    assert_eq!(told(), [], "the textures made and mapped");
    assert_eq!(pictures_kept(host, &textures), [true; 4], "{KEPT:?}");
    let of_the_test = told();
    if layer.is_some() {
        const CLEARED_IN_ANOTHER_COLOUR: i32 = 820;
        const READ_AND_NEVER_WRITTEN: i32 = 1422;
        assert_eq!(
            of_the_test.iter().map(|one| one.0).collect::<Vec<_>>(),
            [CLEARED_IN_ANOTHER_COLOUR, READ_AND_NEVER_WRITTEN, CLEARED_IN_ANOTHER_COLOUR, READ_AND_NEVER_WRITTEN],
            "the two others read at the same place, and nothing else: {of_the_test:?}"
        );
    }
    println!("card| the debug layer is {}", if layer.is_some() { "on" } else { "off" });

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
    assert_eq!(told(), []);
}

#[test]
fn a_buffer_lies_on_the_very_pages_of_the_textures_over_it() {
    if !is_the_child() {
        let cards = that_are(|card| ["gtx1060", "rtx2060", "rtx4060"].contains(&card.word));
        for buffers in ["0", "1", "2"] {
            let set = [("COROQ_ALIAS_SHARE", "1"), ("COROQ_ALIAS_TILES", "1"), ("COROQ_ALIAS_KEEPERS_SHARE", "1")];
            let set = [set.as_slice(), &[("COROQ_ALIAS_TILES_BUFFERS", buffers)]].concat();
            of_cards(&cards, module_path!(), "a_buffer_lies_on_the_very_pages_of_the_textures_over_it", &set);
        }
        return;
    }
    crate::host::install_warp_or_say_why();
    let host = crate::host::host().expect("the software card");
    let one_heap = crate::host::card_as::sheet().expect("the card asked for").offer.resource_heaps >= 2;
    let shared = one_heap && buffers() != Buffers::Apart;
    let base = one_memory_at_two_addresses();
    let (second, mb, flags) = (base + HALF, MB as usize, TARGET | UNORDERED);
    let [over_a_part, over_the_whole] = [(second + mb, MB), (base + 4 * mb, 3 * MB)];
    for (at, bytes) in [over_a_part, over_the_whole] {
        title_object(at, &super::super::buffer_desc(bytes), Swizzle::LINEAR);
    }
    let [large, wide] = [
        (base, picture(1024, 1024, 1, DXGI_FORMAT_R8G8B8A8_UNORM, flags)),
        (second + 4 * mb, picture(512, 512, 1, DXGI_FORMAT_R16G16B16A16_FLOAT, flags)),
    ]
    .map(|(at, desc)| (at, title_object(at, &desc, RENDERED)));
    let textures = [large.1, wide.1].map(host_texture);
    assert!(textures.iter().all(|texture| unsafe { texture.GetDesc() }.Layout == D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE));
    let [part, whole] = [over_a_part, over_the_whole].map(|place| Words::placed(host, place));
    let held: u64 = {
        let state = super::super::state();
        let layout = &state.as_ref().expect("a pool").layouts[0];
        layout.heaps.iter().map(|heap| super::super::heap_shape(heap).bytes).sum()
    };
    assert_eq!(held / MB, if shared { 4 + 3 } else { 4 + 2 + 1 + 3 }, "one tile for one page of the title");

    let card = Card::new(host);
    let common = D3D12_RESOURCE_STATE_COMMON;
    let [drawn, other, written, over, again] = [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444, 0x5555_5555];
    card.filled_in(host, (&textures[0], 0), common, drawn);
    card.filled_in(host, (&textures[1], 0), common, other);
    part.filled(host, &card, written);
    let rows = card.read_in(host, (&textures[0], 0), common);
    assert_eq!(rows.len(), 1024);
    for (y, row) in rows.iter().enumerate() {
        let expected = if shared && (256..512).contains(&y) { written } else { drawn };
        assert!(row.iter().all(|&word| word == expected), "row {y}: the buffer lies on tiles 16 to 31 and on no other");
    }
    assert!(every_word(&card.read_in(host, (&textures[1], 0), common), other));
    whole.filled(host, &card, over);
    assert!(every_word(&card.read_in(host, (&textures[1], 0), common), if shared { over } else { other }));
    card.filled_in(host, (&textures[0], 0), common, again);
    assert!(part.all(host, &card, if shared { again } else { written }));
    assert!(whole.all(host, &card, over));

    let goes_on = [large.0, wide.0].map(|at| super::super::seats::lets_a_keeper_in(at, flags.0 as u32));
    assert_eq!(goes_on, if shared { [false, buffers() == Buffers::Everywhere] } else { [true, true] });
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

const PICTURES: usize = 160;
const TILES_OF_ONE: u32 = 32;

struct Mapped {
    heap: ID3D12Heap,
    pictures: Vec<ID3D12Resource>,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    back: ID3D12Resource,
}

unsafe impl Sync for Mapped {}

impl Mapped {
    fn new(host: &crate::host::Host) -> Self {
        let device = &host.device;
        let picture = reserved(&picture(512, 1024, 1, DXGI_FORMAT_R8G8B8A8_UNORM, TARGET | UNORDERED));
        let made = || {
            let mut made: Option<ID3D12Resource> = None;
            unsafe { device.CreateReservedResource(&picture, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }.expect("a picture");
            made.expect("a picture")
        };
        let pool = D3D12_HEAP_DESC {
            SizeInBytes: PICTURES as u64 * u64::from(TILES_OF_ONE) * TILE,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            ..Default::default()
        };
        let back = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let (mut heap, mut rows): (Option<ID3D12Heap>, Option<ID3D12Resource>) = (None, None);
        unsafe {
            device.CreateHeap(&pool, &mut heap).expect("a heap");
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: (PICTURES * 8 * 2048) as u64,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            device
                .CreateCommittedResource(&back, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut rows)
                .expect("a buffer to read");
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
            list.Close().expect("closed");
            Self {
                heap: heap.expect("a heap"),
                pictures: (0..PICTURES).map(|_| made()).collect(),
                allocator,
                list,
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                back: rows.expect("a buffer to read"),
            }
        }
    }

    fn colour(n: usize, round: u32) -> [f32; 4] {
        [n as f32 / 255.0, (round % 256) as f32 / 255.0, 0.2, 1.0]
    }

    fn turned(&self, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> Vec<D3D12_RESOURCE_BARRIER> {
        self.pictures.iter().map(|picture| turned(picture, before, after)).collect()
    }

    fn mapped(&self, queue: &ID3D12CommandQueue, round: u32) -> std::time::Duration {
        let start = D3D12_TILED_RESOURCE_COORDINATE::default();
        let every = D3D12_TILE_REGION_SIZE { NumTiles: TILES_OF_ONE, UseBox: false.into(), ..Default::default() };
        let began = std::time::Instant::now();
        for (n, picture) in self.pictures.iter().enumerate() {
            let at = ((n + round as usize * 7) % PICTURES) as u32 * TILES_OF_ONE;
            unsafe {
                queue.UpdateTileMappings(
                    picture,
                    1,
                    Some(&start),
                    Some(&every),
                    &self.heap,
                    1,
                    Some(&D3D12_TILE_RANGE_FLAG_NONE),
                    Some(&at),
                    Some(&TILES_OF_ONE),
                    D3D12_TILE_MAPPING_FLAG_NONE,
                );
            }
        }
        began.elapsed()
    }

    fn drawn(&self, host: &crate::host::Host, queue: &ID3D12CommandQueue, round: u32) {
        let (common, target, read) =
            (D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        unsafe {
            self.allocator.Reset().expect("reset");
            self.list.Reset(&self.allocator, None).expect("reset");
            let other_pages = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING, ..Default::default() };
            self.list.ResourceBarrier(&[other_pages]);
            self.list.ResourceBarrier(&self.turned(common, target));
            for (n, picture) in self.pictures.iter().enumerate() {
                self.list.ClearRenderTargetView(host.rtv(0, Some(picture), None), &Self::colour(n, round), None);
            }
            self.list.ResourceBarrier(&self.turned(target, read));
            for (n, picture) in self.pictures.iter().enumerate() {
                for row in 0..8u32 {
                    let to = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&self.back),
                        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                                Offset: ((n * 8 + row as usize) * 2048) as u64,
                                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                                    Width: 512,
                                    Height: 1,
                                    Depth: 1,
                                    RowPitch: 2048,
                                },
                            },
                        },
                    };
                    let part = D3D12_BOX { left: 0, top: row * 128 + 64, front: 0, right: 512, bottom: row * 128 + 65, back: 1 };
                    self.list.CopyTextureRegion(&to, 0, 0, 0, &part_of(picture, 0), Some(&part));
                }
            }
            self.list.ResourceBarrier(&self.turned(read, common));
            self.list.Close().expect("closed");
            queue.ExecuteCommandLists(&[Some(self.list.cast().expect("a list"))]);
            queue.Signal(&self.fence, u64::from(round) + 1).expect("a signal");
        }
    }

    fn wrong(&self, round: u32) -> usize {
        unsafe {
            self.fence
                .SetEventOnCompletion(u64::from(round) + 1, windows::Win32::Foundation::HANDLE::default())
                .expect("the card's work ended");
            let mut data = std::ptr::null_mut();
            self.back.Map(0, None, Some(&mut data)).expect("mapped");
            let rows = std::slice::from_raw_parts(data.cast::<[u8; 4]>(), PICTURES * 8 * 512);
            let wrong = rows
                .chunks_exact(8 * 512)
                .enumerate()
                .map(|(n, rows)| rows.iter().filter(|&&texel| texel != [n as u8, (round % 256) as u8, 51, 255]).count())
                .sum();
            self.back.Unmap(0, None);
            wrong
        }
    }
}

#[test]
#[ignore = "maps pages from two threads: on the software card first, then on this PC's card with COROQ_D3D12_DRED=1 (IN_TURN=1: never both at once, ROUNDS)"]
fn two_threads_map_pages_on_the_graphics_queue() {
    let asked = |name: &str| std::env::var(name).ok().and_then(|value| value.trim().parse::<u32>().ok());
    let (in_turn, rounds) = (asked("IN_TURN") == Some(1), asked("ROUNDS").unwrap_or(40));
    let host = crate::host::host().expect("a Direct3D 12 device");
    let queue = host.graphics().0;
    let sides = [Mapped::new(host), Mapped::new(host)];
    let turn = Mutex::new(());
    let (mut wrong, mut longest, mut together) = (0, [std::time::Duration::ZERO; 2], 0);
    for round in 0..rounds {
        let start = std::sync::Barrier::new(2);
        let times = std::thread::scope(|threads| {
            let one = |side: &'static str, of: &Mapped| {
                start.wait();
                let began = std::time::Instant::now();
                let turned = in_turn.then(|| lock(&turn));
                let took = of.mapped(queue, round);
                drop(turned);
                let ended = std::time::Instant::now();
                of.drawn(host, queue, round);
                println!("round {round}, {side}: {:.2} ms", took.as_secs_f64() * 1e3);
                (began, ended, took)
            };
            let [first, second] = &sides;
            let other = threads.spawn(move || one("beside", second));
            [one("the pool", first), other.join().expect("the other thread")]
        });
        together += u32::from(times[0].0 < times[1].1 && times[1].0 < times[0].1);
        for (longest, &(_, _, took)) in longest.iter_mut().zip(&times) {
            *longest = took.max(*longest);
        }
        wrong += sides.iter().map(|side| side.wrong(round)).sum::<usize>();
        unsafe { host.device.GetDeviceRemovedReason() }.unwrap_or_else(|e| panic!("round {round}: the card is lost ({e})"));
    }
    println!(
        "{rounds} rounds, {} at once, {wrong} wrong texels, the longest {:.2} and {:.2} ms",
        if in_turn { 0 } else { together },
        longest[0].as_secs_f64() * 1e3,
        longest[1].as_secs_f64() * 1e3
    );
    assert_eq!(wrong, 0);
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

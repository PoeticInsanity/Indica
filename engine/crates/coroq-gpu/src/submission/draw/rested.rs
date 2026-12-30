// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::slice::from_ref;
use std::sync::{Arc, Mutex, MutexGuard};

use coroq_shader::{ResourceType, RootType};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_BOX, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, D3D12_SUBRESOURCE_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION, D3D12_TEXTURE_COPY_LOCATION_0,
    D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_DATA_PITCH_ALIGNMENT,
    ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16B16A16_TYPELESS};

use crate::device::object::This;
use crate::host::middle::hashed;
use crate::host::{HostList, retire};
use crate::memory::host_pools::Pool;
use crate::memory::shadow::{self, Shadow};
use crate::pipeline::host::{HostPipeline, Stage};
use crate::pipeline::zones::Lease;
use crate::raytracing::rested::{self, BUFFERS, HITS, Pass, Place, Role, TEXTURES, TRACED_AT, WHOLE_AT};
use crate::submission::barriers::{
    ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, ACCESS_SHADER_RESOURCE, LAYOUT_GENERIC_READ, LAYOUT_UNORDERED_ACCESS, TextureBarrier,
    around, layout_permits, unordered_layout,
};
use crate::submission::descriptor::{self, View};
use crate::submission::descriptor::host::{buffer_range, placed_texture};
use crate::submission::indirect::{counted, whole};
use crate::submission::list::{copied_on_the_card, uses};
use crate::textures::host_copies::host_written;
use crate::textures::resource::{HostTexture, buffer_bytes, host_copy_made};

mod hits;

pub(super) use hits::Hits;

use super::{Root, State};

const COPY_DEST: u32 = 0x400;
const COPY_SOURCE: u32 = 0x800;
const HIT_BYTES: u32 = 8;
const WIDEST: u32 = 16_384;
const SIDE_OF_A_GROUP: u32 = 8;

pub(super) enum Rest {
    LeftOut,
    With(Lease<'static>),
    Over(Lease<'static>, [u32; 3]),
    FirstGroupOnly,
}

type Bytes = (Arc<Shadow>, u64);

fn bytes((at, len): (u64, u64)) -> Range<u64> {
    at..at.saturating_add(len)
}

fn is_a_texture(view: &View) -> bool {
    match view {
        View::Unordered(object, ..) => buffer_bytes(*object as This).is_none(),
        View::Placed(true, resource, _) => resource[0] != 1,
        _ => false,
    }
}

struct Texture {
    title: This,
    copy: Arc<HostTexture>,
    layout: u32,
}

struct Kept {
    buffers: Vec<([Bytes; 2], u64)>,
    textures: Vec<[Texture; 2]>,
}

struct Shown {
    buffer: ID3D12Resource,
    traced: [u32; 2],
}

unsafe impl Send for Shown {}

fn hits_of_the_last_whole_picture() -> MutexGuard<'static, Option<Shown>> {
    static LAST: Mutex<Option<Shown>> = Mutex::new(None);
    LAST.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    pub(super) fn at_rest(&mut self, list: &HostList, p: &HostPipeline, launch: Option<u64>) -> Option<Rest> {
        let [stage] = p.stages.as_slice() else { return None };
        if launch.is_some_and(|at| self.hits.leaves_out(at)) {
            rested::SHADES.left_out();
            self.leaves_unwritten(stage);
            return Some(Rest::LeftOut);
        }
        let program = hashed(&stage.shader.hash)?;
        let pass = rested::followed(program);
        let rest = pass.and_then(|pass| self.rest_of(list, pass));
        if matches!(rest, Some(Rest::LeftOut)) {
            self.leaves_unwritten(stage);
        }
        if rested::SHADES.asked() {
            self.follows_the_hits(program, pass, launch, rest.is_some());
        }
        rest
    }

    fn rest_of(&self, list: &HostList, pass: &'static Pass) -> Option<Rest> {
        let chain = pass.chain();
        if !chain.asked() {
            return None;
        }
        let count = self.words_of(pass, chain.count_at()).map(|[count]| count);
        let rests = count.is_some_and(|count| chain.at_rest(count));
        let rest = match pass.role {
            Role::CarriedOn => {
                let kept = self.kept(list);
                let can = kept.as_ref().map(|_| true).map_err(|&why| why);
                chain.can_be_carried(chain.is_the_newest(count).and(can));
                if !rests {
                    return None;
                }
                if let Err(why) = kept.and_then(|kept| kept.carried_on(list)) {
                    chain.stops(why);
                    return None;
                }
                Rest::LeftOut
            }
            Role::ShownAgain => {
                let traced = self.size_of(pass, TRACED_AT).ok_or("how many points the mirrors trace is not known");
                if !rests {
                    let kept = || chain.is_the_newest(count).and(traced).and_then(|traced| self.hits_kept(list, traced));
                    let kept = if chain.may_rest() { kept() } else { Ok(false) };
                    chain.can_be_carried(kept);
                    return None;
                }
                let over = self.size_of(pass, WHOLE_AT)?.map(|side| side.div_ceil(SIDE_OF_A_GROUP));
                let ours = chain.program()?;
                if let Err(why) = traced.and_then(|traced| self.hits_back(list, traced)) {
                    chain.stops(why);
                }
                Rest::Over(Lease::Own(ours), [over[0], over[1], 1])
            }
            _ if !rests => return None,
            Role::LeftOut => Rest::LeftOut,
            Role::LitAgain => Rest::With(Lease::Own(chain.program()?)),
            Role::FirstGroupOnly => Rest::FirstGroupOnly,
        };
        chain.done(pass.role);
        Some(rest)
    }

    pub(super) fn counts_for_launches(&self, p: &HostPipeline) {
        if whole::asks_who_counts()
            && let [stage] = p.stages.as_slice()
            && let Some(program) = hashed(&stage.shader.hash)
        {
            counted::ran(program, |at| self.view_read(at).and_then(|view| buffer_range(&view)).map(bytes));
        }
    }

    fn leaves_unwritten(&self, stage: &Stage) {
        whole::rests();
        if !whole::asks_who_counts() {
            return;
        }
        if stage.plan.memory {
            return counted::left_unwritten(None);
        }
        let roots = self.roots_ref(true);
        for &(slot, _) in &stage.root_uavs {
            if let Some(&Root::View(at, len)) = roots.get(usize::from(slot)) {
                counted::left_unwritten(Some(bytes((at, len.max(4)))));
            }
        }
        let used = &stage.translated().used;
        for written in used.iter().filter(|used| used.root == RootType::Table && used.kind == ResourceType::Uav) {
            let Some(&Root::Table(table)) = roots.get(usize::from(written.slot)) else {
                counted::left_unwritten(None);
                continue;
            };
            let view = descriptor::view(table + u64::from(written.table_offset_dwords) * 4);
            let range = view.as_ref().and_then(buffer_range);
            if range.is_some() || !view.is_some_and(|view| is_a_texture(&view)) {
                counted::left_unwritten(range.map(bytes));
            }
        }
    }

    pub(super) fn runs_over(&mut self, list: &HostList, ours: &Lease<'_>, groups: [u32; 3]) -> bool {
        if !self.bind(list, ours, true) {
            super::indirect::left_unbound(ours);
            return super::drops::because(super::drops::Why::Reads);
        }
        #[cfg(feature = "diagnostics")]
        list.note_op(|| self.describe_command(format!("dispatch {}x{}x{}", groups[0], groups[1], groups[2]), true));
        #[cfg(not(feature = "diagnostics"))]
        list.note_program(|| self.summarize_program("dispatch"));
        crate::host::arc::overlap::dispatch(list, groups);
        super::count_dispatched();
        true
    }

    fn words_of<const N: usize>(&self, pass: &Pass, first: u64) -> Option<[u32; N]> {
        let Some(View::Constant(at, len)) = self.view_read(pass.constants) else { return None };
        let mut words = [[0; 4]; N];
        let bytes = words.as_flattened_mut();
        let there = u64::from(len) >= first + bytes.len() as u64 && pass.chain().reads(at, first, bytes);
        there.then(|| words.map(u32::from_le_bytes))
    }

    fn size_of(&self, pass: &Pass, at: u64) -> Option<[u32; 2]> {
        let size = self.words_of::<2>(pass, at)?.map(|side| f32::from_bits(side) as u32);
        size.iter().all(|side| (1..=WIDEST).contains(side)).then_some(size)
    }

    fn hits(&self, list: &HostList, traced: [u32; 2]) -> Result<Texture, &'static str> {
        let hits = self.texture_of(list, HITS).ok_or("how far the mirrors show is not there")?;
        let as_read = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16B16A16_TYPELESS].iter().any(|made| made.0 == format(&hits));
        if !as_read || hits.copy.rest().is_some() || hits.copy.size().iter().zip(traced).any(|(&side, traced)| side < traced) {
            return Err("how far the mirrors show is not kept as it was read");
        }
        Ok(hits)
    }

    fn hits_kept(&self, list: &HostList, traced: [u32; 2]) -> Result<bool, &'static str> {
        let hits = self.hits(list, traced)?;
        let host = crate::host::host().ok_or("there is no card")?;
        let mut last = hits_of_the_last_whole_picture();
        if last.as_ref().is_none_or(|last| last.traced != traced) {
            let rows = rows_of(traced).Footprint;
            let made = host.uav_buffer(Pool::Copies, u64::from(rows.RowPitch) * u64::from(rows.Height));
            let made = Shown { buffer: made.ok_or("there is no room for how far the mirrors show")?, traced };
            last.replace(made).into_iter().for_each(|old| retire(old.buffer));
        }
        let buffer = last.as_ref().map(|last| last.buffer.clone()).ok_or("there is no room for how far the mirrors show")?;
        drop(last);
        uses(list, hits.title, COPY_SOURCE);
        copies_the_hits(list, &hits, (&buffer, traced), false);
        Ok(true)
    }

    fn hits_back(&self, list: &HostList, traced: [u32; 2]) -> Result<(), &'static str> {
        let hits = self.hits(list, traced)?;
        let last = hits_of_the_last_whole_picture();
        let buffer = last.as_ref().filter(|last| last.traced == traced).map(|last| last.buffer.clone());
        drop(last);
        let buffer = buffer.ok_or("how far the mirrors showed was not kept at this size")?;
        uses(list, hits.title, COPY_DEST);
        host_written(hits.title);
        copies_the_hits(list, &hits, (&buffer, traced), true);
        Ok(())
    }

    fn kept(&self, list: &HostList) -> Result<Kept, &'static str> {
        Ok(Kept {
            buffers: BUFFERS.iter().map(|&places| self.bytes_kept(places)).collect::<Result<_, _>>()?,
            textures: TEXTURES.iter().map(|&places| self.texture_kept(list, places)).collect::<Result<_, _>>()?,
        })
    }

    fn bytes_kept(&self, places: [Place; 2]) -> Result<([Bytes; 2], u64), &'static str> {
        let [from, to] = places.map(|at| self.view_read(at).and_then(|view| buffer_range(&view)));
        let ((from, len), (to, room)) = from.zip(to).ok_or("a buffer it keeps is not there")?;
        if len == 0 || len != room {
            return Err("a buffer it keeps is not as long from a picture to the next");
        }
        if from == to {
            return Err("a buffer it keeps is the same from a picture to the next");
        }
        let found = |at: u64| shadow::find(at, len).filter(|copy| copy.left(at) >= len).map(|copy| (copy, at));
        let (from, to) = found(from).zip(found(to)).ok_or("a buffer it keeps has no copy on the card")?;
        Ok(([from, to], len))
    }

    fn texture_kept(&self, list: &HostList, places: [Place; 2]) -> Result<[Texture; 2], &'static str> {
        let [from, to] = places.map(|at| self.texture_of(list, at));
        let (from, to) = from.zip(to).ok_or("a texture it keeps is not there")?;
        if from.copy.shape() != to.copy.shape() || from.copy.whole_size() != to.copy.whole_size() || format(&from) != format(&to) {
            return Err("a texture it keeps is not alike from a picture to the next");
        }
        if Arc::ptr_eq(&from.copy, &to.copy) {
            return Err("a texture it keeps is the same from a picture to the next");
        }
        if from.copy.rest().is_some() || to.copy.rest().is_some() {
            return Err("a texture it keeps does not follow the title's layouts");
        }
        Ok([from, to])
    }

    fn texture_of(&self, list: &HostList, at: Place) -> Option<Texture> {
        let view = self.view_read(at)?;
        let (texture, written) = match placed_texture(&view).unwrap_or(view) {
            View::Shader(texture, _) => (texture, false),
            View::Unordered(texture, ..) => (texture, true),
            _ => return None,
        };
        let title = texture as This;
        let copy = host_copy_made(title)?;
        let noted = list.layout_here(&copy, 0);
        let (fits, used) = if written {
            (unordered_layout(noted), LAYOUT_UNORDERED_ACCESS)
        } else {
            (layout_permits(noted, ACCESS_SHADER_RESOURCE), LAYOUT_GENERIC_READ)
        };
        Some(Texture { title, copy, layout: if fits { noted } else { used } })
    }
}

fn format(texture: &Texture) -> i32 {
    unsafe { texture.copy.texture.GetDesc() }.Format.0
}

fn rows_of([wide, high]: [u32; 2]) -> D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
    let row = (HIT_BYTES * wide).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
    let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
    let rows = D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: wide, Height: high, Depth: 1, RowPitch: row };
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: 0, Footprint: rows }
}

fn copies_the_hits(list: &HostList, hits: &Texture, (buffer, traced): (&ID3D12Resource, [u32; 2]), back: bool) {
    let access = if back { ACCESS_COPY_DEST } else { ACCESS_COPY_SOURCE };
    let [there, after] = around(&hits.copy.texture, [0; 6], hits.layout, access);
    let rows = D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: rows_of(traced) },
    };
    let (texture, [right, bottom]) = (first_level(&hits.copy.texture), traced);
    list.keep(&hits.copy.texture);
    list.keep(buffer);
    crate::diag::card_time::own(list, "how far the mirrors show, kept for the pictures at rest");
    list.list.barriers(&[], from_ref(&there));
    if back {
        unsafe { list.list.copy_texture(&texture, [0; 3], &rows, None) };
    } else {
        let area = D3D12_BOX { left: 0, top: 0, front: 0, right, bottom, back: 1 };
        unsafe { list.list.copy_texture(&rows, [0; 3], &texture, Some(&raw const area)) };
    }
    list.list.barriers(&[], from_ref(&after));
}

fn first_level(texture: &ID3D12Resource) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    }
}

impl Kept {
    fn carried_on(self, list: &HostList) -> Result<(), &'static str> {
        let host = crate::host::host().ok_or("there is no card")?;
        for ([from, to], len) in &self.buffers {
            for (copy, _) in [from, to] {
                list.hold_copy(copy);
            }
            if !copied_on_the_card(list, host, [(&to.0, to.1), (&from.0, from.1)], *len) {
                return Err("a buffer it keeps could not be copied");
            }
        }
        for [from, to] in &self.textures {
            uses(list, from.title, COPY_SOURCE);
            uses(list, to.title, COPY_DEST);
            host_written(to.title);
        }
        let around = |from: &Texture, to: &Texture| {
            let read = (!layout_permits(from.layout, ACCESS_COPY_SOURCE))
                .then(|| around(&from.copy.texture, [0; 6], from.layout, ACCESS_COPY_SOURCE));
            read.into_iter().chain([around(&to.copy.texture, [0; 6], to.layout, ACCESS_COPY_DEST)])
        };
        let (there, back): (Vec<TextureBarrier>, Vec<TextureBarrier>) =
            self.textures.iter().flat_map(|[from, to]| around(from, to)).map(|[there, back]| (there, back)).unzip();
        list.list.barriers(&[], &there);
        for [from, to] in &self.textures {
            for texture in [from, to] {
                list.keep(&texture.copy.texture);
            }
            crate::diag::card_time::title_work(list, crate::diag::card_time::TITLE_TEXTURE_COPIES);
            let [from, to] = [from, to].map(|texture| first_level(&texture.copy.texture));
            unsafe { list.list.copy_texture(&to, [0; 3], &from, None) };
        }
        list.list.barriers(&[], &back);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use coroq_shader::UsedResource;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::core::Interface;

    use super::super::title_for_test::calls::{self, Call};
    use super::super::title_for_test::*;
    use super::*;
    use crate::host::Host;
    use crate::memory::alias_pool::tiles::tests::{Card, every_word};
    use crate::memory::fed_heap::title_memory::tests::read_back;
    use crate::pipeline::Shader;
    use crate::raytracing::rested::PASSES;
    use crate::submission::barriers::{
        ACCESS_COMMON, ACCESS_NO_ACCESS, LAYOUT_COPY_DEST, LAYOUT_COPY_SOURCE, LAYOUT_UNDEFINED, SYNC_ALL, SYNC_NONE, WHOLE,
        record_textures,
    };
    use crate::submission::indirect::whole::CARD_FOR_TEST;
    use crate::submission::list::compute_tests::{host_that_says_what_is_wrong, landed, list_of, sent};
    use crate::submission::list::missing_tests::{program, program_that_uses};
    use crate::submission::list::parts_tests::pipeline;
    use crate::submission::queue::host_queues::GRAPHICS;

    mod hits;

    const FIRST: u32 = 144;
    const EACH: u32 = 32;
    const OTHERS: u32 = 4;
    const ROOM: u64 = 4096;
    const KEPT: [u64; 4] = [1920, 3840, 960, 3328];
    const GROUPS: [u32; 3] = [7, 6, 2];
    const WIDE: [u32; 2] = [2048, 32];
    const READ_AND_WRITTEN: [u32; 2] = [LAYOUT_GENERIC_READ, LAYOUT_UNORDERED_ACCESS];
    const USED: [[u32; 2]; 2] = [READ_AND_WRITTEN, [LAYOUT_GENERIC_READ; 2]];
    const READ_ONLY: usize = 3;
    const TRACED: [u32; 2] = [250, 30];
    const SHOWN: [u32; 2] = [500, 60];
    const OVER: [u32; 3] = [63, 8, 1];

    fn picture(size: [u32; 2], format: DXGI_FORMAT, layout: u32) -> This {
        let made = object(&D3D12_RESOURCE_DESC {
            Width: size[0].into(),
            Height: size[1],
            Format: format,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..texture(PLANE, 64, 1, 1)
        });
        crate::textures::resource::host_copy(made).expect("a texture of the card").stated(WHOLE, layout);
        made
    }

    fn raw(bytes: u64, first: u64) -> [u32; 10] {
        words(&D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    FirstElement: first / 4,
                    NumElements: bytes as u32 / 4,
                    StructureByteStride: 0,
                    Flags: D3D12_BUFFER_SRV_FLAG_RAW,
                },
            },
        })
    }

    fn raw_written(bytes: u64, first: u64) -> [u32; 10] {
        words(&D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV {
                    FirstElement: first / 4,
                    NumElements: bytes as u32 / 4,
                    Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                    ..Default::default()
                },
            },
        })
    }

    fn sampled(format: DXGI_FORMAT) -> [u32; 10] {
        words(&D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        })
    }

    fn stored(format: DXGI_FORMAT) -> [u32; 10] {
        words(&D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ..texture_uav() })
    }

    struct Chain {
        heap: This,
        constants: u64,
        written: u64,
        kept: Vec<[This; 2]>,
        textures: Vec<[This; 2]>,
        hits: This,
        passes: Vec<(&'static Pass, This)>,
    }

    impl Chain {
        fn made() -> Chain {
            unsafe { std::env::set_var("COROQ_DEFERRED_RECORD", "0") };
            on_warp();
            calls::keep();
            let chain = Chain::described();
            [Role::CarriedOn, Role::ShownAgain].into_iter().for_each(|role| assert_eq!(ran(&chain.runs(chain.of(role), 0)).len(), 1));
            chain
        }

        fn described() -> Chain {
            [&rested::LIGHT, &rested::MIRRORS].into_iter().for_each(rested::Chain::asks);
            HostPipeline::at_rest_for_test();
            let heap = view_heap(FIRST + EACH * (PASSES.len() as u32 + OTHERS), true);
            let [constants, written] = [(); 2].map(|_| {
                let made = crate::textures::resource::buffer_bytes(object(&buffer(BUFFER_BYTES))).expect("a buffer's bytes");
                assert!(made.1 >= ROOM);
                made.0
            });
            unsafe { constants.write_bytes(0xFF, ROOM as usize) };
            let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16_FLOAT];
            let chain = Chain {
                heap,
                constants: constants as u64,
                written: written as u64,
                kept: KEPT.iter().map(|_| [(); 2].map(|_| object(&buffer(BUFFER_BYTES)))).collect(),
                textures: formats.iter().zip(USED).map(|(&format, used)| used.map(|at| picture(WIDE, format, at))).collect(),
                hits: picture(WIDE, DXGI_FORMAT_R16G16B16A16_FLOAT, LAYOUT_GENERIC_READ),
                passes: PASSES
                    .iter()
                    .map(|pass| (pass, Shader::pipeline_for_test(vec![program(pass.program)], None).expect("a pipeline")))
                    .collect(),
            };
            chain.describes(&formats);
            chain.traces(TRACED);
            (0..2).for_each(|n| chain.says(WHOLE_AT + 4 * n, (SHOWN[n as usize] as f32).to_bits()));
            chain
        }

        fn says(&self, at: u64, word: u32) {
            unsafe { ((self.written + at) as *mut u32).write_volatile(word) };
        }

        fn traces(&self, traced: [u32; 2]) {
            (0..2).for_each(|n| self.says(TRACED_AT + 4 * n, (traced[n as usize] as f32).to_bits()));
        }

        fn of(&self, role: Role) -> usize {
            self.passes.iter().position(|(pass, _)| pass.role == role).expect("a pass")
        }

        fn of_the_light(&self) -> impl Iterator<Item = (usize, &'static Pass)> + Clone + '_ {
            let passes = self.passes.iter().map(|&(pass, _)| pass).enumerate();
            passes.filter(|(_, pass)| std::ptr::eq(pass.chain(), &rested::LIGHT))
        }

        fn place(&self, pass: usize, (slot, entry): Place) -> u64 {
            let first = if slot == 0 { 0 } else { FIRST + EACH * pass as u32 };
            descriptor::heap(self.heap).handle(first + entry as u32).expect("a place of the heap")
        }

        fn describes(&self, formats: &[DXGI_FORMAT; 2]) {
            let nothing = std::ptr::null();
            let words = [self.constants as u32, (self.constants >> 32) as u32, ROOM as u32, 0];
            let constants = |at: u64| descriptor::create_cbv(nothing, &words, at);
            for (n, (pass, _)) in self.passes.iter().enumerate() {
                match pass.role {
                    Role::LeftOut | Role::FirstGroupOnly => {}
                    Role::ShownAgain => {
                        constants(self.place(n, (1, 19)));
                        for at in [(0, 22), (1, 1), (0, 34)] {
                            descriptor::create_srv(nothing, self.kept[0][0], &raw(1024, 0), self.place(n, at));
                        }
                        let read = sampled(DXGI_FORMAT_R16G16B16A16_FLOAT);
                        descriptor::create_srv(nothing, self.hits, &read, self.place(n, HITS));
                    }
                    Role::CarriedOn => {
                        for (k, ((places, buffers), bytes)) in BUFFERS.iter().zip(&self.kept).zip(KEPT).enumerate() {
                            let [from, to] = places.map(|at| self.place(n, at));
                            descriptor::create_srv(nothing, buffers[0], &raw(bytes, 256), from);
                            if k == READ_ONLY {
                                descriptor::create_srv(nothing, buffers[1], &raw(bytes, 512), to);
                            } else {
                                descriptor::create_uav(nothing, buffers[1], nothing, &raw_written(bytes, 512), to);
                            }
                        }
                        for (((places, textures), &format), used) in TEXTURES.iter().zip(&self.textures).zip(formats).zip(USED) {
                            for ((&at, &texture), used) in places.iter().zip(textures).zip(used) {
                                let at = self.place(n, at);
                                if used == LAYOUT_UNORDERED_ACCESS {
                                    descriptor::create_uav(nothing, texture, nothing, &stored(format), at);
                                } else {
                                    descriptor::create_srv(nothing, texture, &sampled(format), at);
                                }
                            }
                        }
                    }
                    Role::LitAgain => {
                        [(0, 120), (0, 123), (1, 27)].into_iter().for_each(|at| constants(self.place(n, at)));
                        for at in [(1, 0), (0, 38), (0, 23)] {
                            descriptor::create_srv(nothing, self.kept[0][0], &raw(1024, 0), self.place(n, at));
                        }
                    }
                }
                constants(self.place(n, pass.constants));
            }
        }

        fn runs(&self, n: usize, count: u32) -> Vec<Call> {
            self.runs_and_turns(n, count).0
        }

        fn runs_and_turns(&self, n: usize, count: u32) -> (Vec<Call>, Vec<[u64; 3]>) {
            self.launched(n, count, |state, list| {
                let [x, y, z] = GROUPS;
                state.dispatch(list, x, y, z, false);
            })
        }

        fn launched(&self, n: usize, count: u32, launch: impl FnOnce(&mut State, &HostList)) -> (Vec<Call>, Vec<[u64; 3]>) {
            let chain = self.passes[n].0.chain();
            self.says(chain.count_at(), count);
            chain.picture(count, chain.at_rest(count));
            let new_list = || crate::host::made().expect("WARP").new_list().expect("a list");
            let noted = |list: HostList| {
                drop(list.list.native_section());
                let list = list.list.lists_for_test()[0].expect("a list");
                (calls::taken_of(list), calls::turned_in(list))
            };
            let (before, list) = (new_list(), new_list());
            crate::submission::list::copied(&before, self.constants as *mut u8, self.written as *mut u8, ROOM);
            noted(before);
            launch(&mut self.bound(n), &list);
            noted(list)
        }

        fn bound(&self, n: usize) -> State {
            let mut state = State::default();
            state.set_heaps(&[self.heap]);
            (0..2).for_each(|slot| state.set_table(true, slot as u32, self.place(n, (slot, 0))));
            state.set_pipeline(self.passes[n].1);
            state
        }

        fn works(&self, role: Role, count: u32, rests: bool) {
            let n = self.of(role);
            let chain = self.passes[n].0.chain();
            self.says(chain.count_at(), count);
            chain.picture(count, rests);
            let title_s = list_of(0);
            let list = crate::submission::list::host_list(title_s).expect("a list");
            crate::submission::list::copied(list, self.constants as *mut u8, self.written as *mut u8, ROOM);
            let [x, y, z] = GROUPS;
            let mut state = self.bound(n);
            state.set_heaps(&[self.heap, sampler_heap()]);
            state.dispatch(list, x, y, z, false);
            let what = format!("{role:?}, picture {count}");
            landed(sent(title_s, GRAPHICS, &what), &what);
        }

        fn copies(&self) -> Vec<Call> {
            let of = |buffer: This, first: u64, bytes: u64| {
                let at = crate::textures::resource::buffer_bytes(buffer).expect("bytes").0 as u64 + first;
                let copy = shadow::find(at, bytes).expect("a copy on the card");
                [copy.buffer.as_raw() as u64, copy.offset(at)]
            };
            let buffers = self.kept.iter().zip(KEPT).map(|(&[from, to], bytes)| {
                let ([from, first], [to, at]) = (of(from, 256, bytes), of(to, 512, bytes));
                Call::Ran("copy", [to, at, from, first, bytes, 0])
            });
            let textures = self.textures.iter().map(|&[from, to]| Call::Ran("copy of a texture", [card(to), 0, card(from), 0, 0, 0]));
            buffers.chain(textures).collect()
        }
    }

    fn card(texture: This) -> u64 {
        on_the_card(texture).as_raw() as u64
    }

    fn sampler_heap() -> This {
        static MADE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        *MADE.get_or_init(|| {
            let words = [D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER.0 as u32, 16, 1, 0, 0, 0, 0, 0];
            let iid = &crate::textures::resource::PAGEABLE_IIDS[0];
            made(|out| descriptor::create_heap(std::ptr::null(), words.as_ptr().cast(), iid, out)) as usize
        }) as This
    }

    fn on_the_card(texture: This) -> ID3D12Resource {
        host_copy_made(texture).expect("a texture of the card").texture.clone()
    }

    struct Filled<'a> {
        host: &'a Host,
        card: Card,
    }

    impl Filled<'_> {
        fn laid_out(&self, texture: This, layout: u32) {
            let texture = on_the_card(texture);
            let taken = TextureBarrier {
                sync: [SYNC_NONE, SYNC_ALL],
                access: [ACCESS_NO_ACCESS, ACCESS_COMMON],
                layout: [LAYOUT_UNDEFINED, layout],
                resource: texture.as_raw(),
                sub: WHOLE,
                flags: 0,
            };
            self.card.run(self.host, |list| record_textures(list, &[taken]));
        }

        fn with(&self, texture: This, layout: u32, word: u32) {
            self.card.filled_in(self.host, (&on_the_card(texture), 0), D3D12_BARRIER_LAYOUT(layout as i32), word);
        }

        fn rows(&self, texture: This, layout: u32) -> Vec<Vec<u32>> {
            self.card.read_in(self.host, (&on_the_card(texture), 0), D3D12_BARRIER_LAYOUT(layout as i32))
        }

        fn words(&self, buffer: This, first: u64, bytes: u64) -> Vec<u32> {
            let at = crate::textures::resource::buffer_bytes(buffer).expect("bytes").0 as u64 + first;
            let copy = shadow::find(at, bytes).expect("a copy on the card");
            read_back(self.host, &self.card, &copy.buffer, copy.offset(at), bytes as usize / 4)
        }
    }

    fn ran(calls: &[Call]) -> Vec<Call> {
        calls.iter().filter(|call| matches!(call, Call::Ran(..))).cloned().collect()
    }

    fn pipelines(calls: &[Call]) -> Vec<usize> {
        calls.iter().filter_map(|call| if let Call::Pipeline(made) = call { Some(*made) } else { None }).collect()
    }

    #[test]
    fn at_rest_what_the_rays_gathered_is_carried_on_and_the_picture_lit_again_from_it() {
        if !is_the_child() {
            return in_a_process_of_its_own(
                module_path!(),
                "at_rest_what_the_rays_gathered_is_carried_on_and_the_picture_lit_again_from_it",
                true,
            );
        }
        let chain = Chain::made();
        let (whole, rests) = (5, 21);
        rested::LIGHT.picture(whole, false);
        rested::LIGHT.picture(rests, true);
        let [x, y, z] = GROUPS.map(u64::from);
        let dispatched = [Call::Ran("dispatch", [x, y, z, 0, 0, 0])];
        let ours = HostPipeline::at_rest_for_test()[0].bound_pso().as_raw() as usize;
        assert!(!rested::LIGHT.ready(), "before a whole picture has shown that it can be carried on");
        for (n, pass) in chain.of_the_light() {
            let calls = chain.runs(n, whole);
            assert_eq!(ran(&calls), dispatched, "{pass:?}, a whole picture");
            assert!(!pipelines(&calls).contains(&ours), "{pass:?}, a whole picture");
        }
        assert!(rested::LIGHT.ready(), "once a whole picture has shown it");
        assert!(!whole::light_rests(), "in a whole picture");
        for (n, pass) in chain.of_the_light() {
            let calls = chain.runs(n, rests);
            match pass.role {
                Role::LeftOut => assert_eq!(ran(&calls), [], "{pass:?}, at rest"),
                Role::CarriedOn => assert_eq!(ran(&calls), chain.copies(), "{pass:?}, at rest"),
                _ => assert_eq!((ran(&calls), pipelines(&calls)), (dispatched.to_vec(), vec![ours]), "{pass:?}, at rest"),
            }
        }
        assert!(rested::LIGHT.ready());
        assert!(whole::light_rests(), "at rest: a launch that may read what they write is bounded");
        assert!(!whole::one_was_left_out(), "at rest: the others are not");
        for (n, pass) in chain.of_the_light() {
            assert_eq!(ran(&chain.runs(n, whole + 32)), dispatched, "{pass:?}, the whole picture after");
        }
        let carried = chain.of(Role::CarriedOn);
        let (calls, _) = chain.launched(carried, rests, |state, list| {
            rested::LIGHT.picture(rests + 1, false);
            let [x, y, z] = GROUPS;
            state.dispatch(list, x, y, z, false);
        });
        assert_eq!(ran(&calls), chain.copies(), "a picture at rest is finished, even once the title has the next number");
        assert!(!rested::LIGHT.ready(), "it rests no more until a whole picture has the newest number");
        assert_eq!(ran(&chain.runs(carried, whole)), dispatched);
        assert!(rested::LIGHT.ready());
    }

    #[test]
    fn at_rest_a_launch_goes_whole_only_where_known_passes_counted_and_none_left_out_would_have_written() {
        const LISTS: u64 = 0x400;
        const BYTES: u64 = 0x80;
        const WRITTEN: Place = (1, 20);
        const TILES: [(u64, Place); 2] = [(0x3932_709b_61f0_74d0, (1, 2)), (0x5e7c_d6d3_557a_6c35, (1, 4))];
        const GLASS: u64 = 0x3499_2f2b_65a7_89a5;
        const PROBES: u64 = 0x3592_426e_3e91_42d8;
        if !is_the_child() {
            return in_a_process_of_its_own(
                module_path!(),
                "at_rest_a_launch_goes_whole_only_where_known_passes_counted_and_none_left_out_would_have_written",
                true,
            );
        }
        CARD_FOR_TEST.set(u32::MAX).expect("set once");
        let mut chain = Chain::made();
        let (n, whole_one, rests) = (chain.of(Role::LeftOut), 5, 21);
        rested::LIGHT.picture(whole_one, false);
        rested::LIGHT.picture(rests, true);
        let numbers = object(&buffer(BUFFER_BYTES));
        let record = buffer_bytes(numbers).expect("a buffer's bytes").0 as u64 + LISTS;
        let shows = |first: u64, bytes: u64, at: u64| {
            descriptor::create_uav(std::ptr::null(), numbers, std::ptr::null(), &raw_written(bytes, first), at);
        };
        let used = UsedResource {
            kind: ResourceType::Uav,
            root: RootType::Table,
            table_offset_dwords: WRITTEN.1 as u32 * 8,
            lower_bound: 0,
            stride: 0,
            dwords: 8,
            user_data: 0,
            slot: WRITTEN.0 as u8,
        };
        let written = program_that_uses(PASSES[n].program, "[numthreads(1, 1, 1)] void main() {}", Vec::new(), vec![used]);
        chain.passes[n].1 = Shader::pipeline_for_test(vec![written], None).expect("a pipeline");
        let left_out = |first: u64| {
            shows(first, BYTES, chain.place(n, WRITTEN));
            assert_eq!(ran(&chain.runs(n, rests)), []);
        };

        let heap = view_heap(2 * EACH, true);
        let place = |(slot, entry): Place| descriptor::heap(heap).handle(EACH * slot as u32 + entry as u32).expect("a place");
        let list = crate::host::made().expect("WARP").new_list().expect("a list");
        let counts = || {
            for (number, lists) in TILES {
                shows(LISTS, BYTES, place(lists));
                let mut state = State::default();
                state.set_heaps(&[heap]);
                (0..2).for_each(|slot| state.set_table(true, slot, place((slot as usize, 0))));
                state.set_pipeline(Shader::pipeline_for_test(vec![program(number)], None).expect("a pipeline"));
                state.dispatch(&list, 1, 1, 1, false);
            }
        };
        let whole = || {
            [GLASS, PROBES].map(|number| {
                let mut state = State::default();
                state.set_pipeline(pipeline(number));
                !state.clamps_in_parts(2, 1, false, record)
            })
        };
        assert_eq!(whole(), [true; 2], "in a whole picture");
        left_out(LISTS + BYTES);
        assert_eq!(whole(), [false; 2], "at rest, before anything counted for them");
        counts();
        assert_eq!(whole(), [true, false], "what the probes ask for may come from what was left out");
        left_out(LISTS + BYTES);
        assert_eq!(whole(), [true, false], "a pass left out that writes beside the record");
        left_out(LISTS + 4 - BYTES);
        assert_eq!(whole(), [false; 2], "a pass left out that writes over the record, in memory they share");
        counts();
        assert_eq!(whole(), [true, false], "counted for again since");
        let nothing = std::ptr::null();
        descriptor::create_uav(nothing, nothing, nothing, &raw_written(BYTES, LISTS), chain.place(n, WRITTEN));
        assert_eq!(ran(&chain.runs(n, rests)), []);
        assert_eq!(whole(), [true, false], "a pass left out that writes nowhere");
    }

    #[test]
    fn a_texture_is_carried_on_from_where_the_title_reads_it_to_where_it_fills_it_whatever_was_noted_before() {
        if !is_the_child() {
            return in_a_process_of_its_own(
                module_path!(),
                "a_texture_is_carried_on_from_where_the_title_reads_it_to_where_it_fills_it_whatever_was_noted_before",
                true,
            );
        }
        let chain = Chain::made();
        let carried = chain.of(Role::CarriedOn);
        rested::LIGHT.picture(1, false);
        rested::LIGHT.picture(17, true);
        let used = || chain.textures.iter().flatten().zip(USED.into_iter().flatten());
        let filled = chain.textures.iter().zip(USED);
        let there: Vec<[u64; 3]> = filled.map(|(&[_, to], [_, used])| [card(to), used.into(), LAYOUT_COPY_DEST.into()]).collect();
        let back = there.iter().map(|&[texture, used, copied]| [texture, copied, used]);
        let expected: Vec<_> = there.iter().copied().chain(back).collect();
        let as_used: fn(u32) -> u32 = |used| used;
        let otherwise: fn(u32) -> u32 = |used| LAYOUT_GENERIC_READ + LAYOUT_UNORDERED_ACCESS - used;
        for noted in [as_used, otherwise] {
            for (&texture, used) in used() {
                host_copy_made(texture).expect("a texture of the card").stated(WHOLE, noted(used));
            }
            let noted = USED.map(|used| used.map(noted));
            assert_eq!(ran(&chain.runs(carried, 1)).len(), 1, "a whole picture, noted in {noted:?}");
            assert!(rested::LIGHT.ready(), "noted in {noted:?}");
            let (calls, turns) = chain.runs_and_turns(carried, 17);
            assert_eq!((ran(&calls), turns), (chain.copies(), expected.clone()), "at rest, noted in {noted:?}");
        }
    }

    #[test]
    fn what_cannot_be_carried_on_never_rests_and_the_titles_program_runs() {
        if !is_the_child() {
            return in_a_process_of_its_own(
                module_path!(),
                "what_cannot_be_carried_on_never_rests_and_the_titles_program_runs",
                true,
            );
        }
        let mut chain = Chain::made();
        let carried = chain.of(Role::CarriedOn);
        let smaller = picture([1024, 32], DXGI_FORMAT_R16G16B16A16_FLOAT, LAYOUT_UNORDERED_ACCESS);
        let there = std::mem::replace(&mut chain.textures[0][1], smaller);
        chain.describes(&[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16_FLOAT]);
        rested::LIGHT.picture(1, false);
        rested::LIGHT.picture(17, true);
        assert_eq!(ran(&chain.runs(carried, 1)).len(), 1);
        assert!(!rested::LIGHT.ready(), "a texture of another size");
        chain.textures[0][1] = there;
        chain.describes(&[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16_FLOAT]);
        assert_eq!(ran(&chain.runs(carried, 1)).len(), 1);
        assert!(rested::LIGHT.ready(), "of the same size again");
        chain.textures[0][1] = smaller;
        chain.describes(&[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16_FLOAT]);
        let calls = ran(&chain.runs(carried, 17));
        assert!(matches!(calls[..], [Call::Ran("dispatch", _)]), "the title's program, not copies: {calls:?}");
        chain.textures[0][1] = there;
        chain.describes(&[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16_FLOAT]);
        assert_eq!(ran(&chain.runs(carried, 1)).len(), 1);
        assert!(!rested::LIGHT.ready(), "it rests no more");
    }

    fn moved(to: [u64; 2], from: [u64; 2]) -> Call {
        Call::Ran("copy of a texture", [to[0], to[1], from[0], from[1], 0, 0])
    }

    fn dispatched(groups: [u32; 3]) -> Call {
        let [x, y, z] = groups.map(u64::from);
        Call::Ran("dispatch", [x, y, z, 0, 0, 0])
    }

    #[test]
    fn at_rest_the_mirrors_show_again_what_they_showed_and_one_corner_is_traced() {
        if !is_the_child() {
            return in_a_process_of_its_own(
                module_path!(),
                "at_rest_the_mirrors_show_again_what_they_showed_and_one_corner_is_traced",
                true,
            );
        }
        let chain = Chain::made();
        let (whole, rests) = (9, 41);
        rested::MIRRORS.picture(whole, false);
        rested::MIRRORS.picture(rests, true);
        let [first, shown] = [Role::FirstGroupOnly, Role::ShownAgain].map(|role| chain.of(role));
        let ours = HostPipeline::at_rest_for_test()[1].bound_pso().as_raw() as usize;
        assert!(!rested::MIRRORS.ready(), "before a whole picture has kept how far the mirrors show");
        assert_eq!(ran(&chain.runs(first, whole)), [dispatched(GROUPS)]);
        let (calls, turned) = chain.runs_and_turns(shown, whole);
        let kept = hits_of_the_last_whole_picture().as_ref().map(|hits| hits.buffer.as_raw() as u64).expect("kept");
        let (hits, kept) = ([card(chain.hits), 0], [kept, u32::MAX.into()]);
        let around = |there: u32| {
            let turn = |from: u32, to: u32| [hits[0], from.into(), to.into()];
            vec![turn(LAYOUT_GENERIC_READ, there), turn(there, LAYOUT_GENERIC_READ)]
        };
        let whole_picture = (vec![moved(kept, hits), dispatched(GROUPS)], around(LAYOUT_COPY_SOURCE));
        assert_eq!((ran(&calls), turned), whole_picture, "a whole picture");
        assert!(!pipelines(&calls).contains(&ours), "a whole picture");
        assert!(rested::MIRRORS.ready(), "once a whole picture has kept it");

        assert_eq!(ran(&chain.runs(first, rests)), [dispatched([1; 3])]);
        let direct = chain.runs_and_turns(shown, rests);
        let indirect = chain.launched(shown, rests, |state, list| assert!(state.execute_indirect(list, (2, 12, 1), 0, None, 0)));
        for (calls, turned) in [direct, indirect] {
            assert_eq!(ran(&calls), [moved(hits, kept), dispatched(OVER)], "at rest");
            assert_eq!((pipelines(&calls), turned), (vec![ours], around(LAYOUT_COPY_DEST)), "at rest");
        }
        assert!(rested::MIRRORS.ready());
        assert_eq!(ran(&chain.runs(shown, whole + 64)), [moved(kept, hits), dispatched(GROUPS)], "the whole picture after");
        assert!(!whole::one_was_left_out() && !whole::light_rests(), "every pass of theirs ran");
    }

    #[test]
    fn mirrors_of_another_size_than_what_was_kept_rest_no_more() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "mirrors_of_another_size_than_what_was_kept_rest_no_more", true);
        }
        let chain = Chain::made();
        let shown = chain.of(Role::ShownAgain);
        rested::MIRRORS.picture(1, false);
        rested::MIRRORS.picture(33, true);
        assert_eq!(ran(&chain.runs(shown, 1)).len(), 2);
        assert!(rested::MIRRORS.ready());
        chain.traces([TRACED[0] / 2, TRACED[1]]);
        assert_eq!(ran(&chain.runs(shown, 33)), [dispatched(OVER)], "shown again, with what the title's own copy still holds");
        assert!(!rested::MIRRORS.ready(), "it rests no more");
        chain.traces([WIDE[0] + 1, TRACED[1]]);
        assert_eq!(ran(&chain.runs(shown, 1)), [dispatched(GROUPS)], "nothing to keep at that size");
    }

    #[test]
    fn once_the_card_has_worked_what_was_kept_is_where_the_title_looks_for_it() {
        if !is_the_child() {
            return in_a_process_of_its_own(
                module_path!(),
                "once_the_card_has_worked_what_was_kept_is_where_the_title_looks_for_it",
                true,
            );
        }
        const BEFORE: u32 = 0x3555_3C00;
        const NOW: u32 = 0x2E66_3800;
        let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
        let filled = Filled { host, card: Card::new(host) };
        let chain = Chain::described();
        let used = || chain.textures.iter().zip(USED);
        used().for_each(|(textures, used)| textures.iter().zip(used).for_each(|(&texture, used)| filled.laid_out(texture, used)));
        filled.laid_out(chain.hits, LAYOUT_GENERIC_READ);
        for (n, buffers) in (1..).zip(&chain.kept) {
            for (&buffer, of) in buffers.iter().zip([n << 8, n << 16]) {
                let bytes = crate::textures::resource::buffer_bytes(buffer).expect("bytes").0;
                (0..BUFFER_BYTES as usize / 4).for_each(|word| unsafe { bytes.cast::<u32>().add(word).write(of | word as u32) });
            }
        }
        [Role::CarriedOn, Role::ShownAgain].into_iter().for_each(|role| chain.works(role, 0, false));
        chain.works(Role::CarriedOn, 1, false);
        assert!(rested::LIGHT.ready());
        for (&[from, to], [read, written]) in used() {
            filled.with(from, read, BEFORE);
            filled.with(to, written, NOW);
        }
        chain.works(Role::CarriedOn, 17, true);
        assert!(rested::LIGHT.ready());
        for (&[from, to], [read, written]) in used() {
            assert!(every_word(&filled.rows(from, read), BEFORE) && every_word(&filled.rows(to, written), BEFORE));
        }
        for (&[from, to], bytes) in chain.kept.iter().zip(KEPT) {
            let there = filled.words(from, 256, bytes);
            assert_eq!((there[1], filled.words(to, 512, bytes)), (there[0] + 1, there));
        }

        filled.with(chain.hits, LAYOUT_GENERIC_READ, BEFORE);
        chain.works(Role::ShownAgain, 1, false);
        assert!(rested::MIRRORS.ready());
        filled.with(chain.hits, LAYOUT_GENERIC_READ, NOW);
        chain.works(Role::ShownAgain, 33, true);
        assert!(rested::MIRRORS.ready());
        let [across, down] = TRACED.map(|side| side as usize);
        for (y, row) in filled.rows(chain.hits, LAYOUT_GENERIC_READ).iter().enumerate() {
            let traced = if y < down { HIT_BYTES as usize / 4 * across } else { 0 };
            let (kept, after) = row.split_at(traced);
            assert!(kept.iter().all(|&word| word == BEFORE) && after.iter().all(|&word| word == NOW), "row {y}");
        }
        chain.works(Role::LitAgain, 17, true);
    }
}

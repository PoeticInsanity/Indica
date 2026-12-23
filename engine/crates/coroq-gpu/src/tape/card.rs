// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) mod stand_ins;

use std::any::Any;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Result;

use super::pack::{Kind, workers};
use super::pages;
use crate::host::Host;
use crate::memory::host_pools::Pool;
use crate::memory::shadow::recorded::MIRRORED;
use crate::submission::barriers::{self, ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, LAYOUT_COPY_DEST, LAYOUT_UNDEFINED};
use crate::textures::resource::{HostTexture, Made};

pub(super) const ROOM: u64 = 32 << 20;
const ROOMS: usize = 3;
const HEAD_WORDS: usize = 12;
const HEAD: usize = HEAD_WORDS * 4;

pub(super) const OBJECT: u32 = 0;
const PICTURE: u32 = 1;
pub(super) const TWIN: u32 = 2;
pub(super) const TWIN_PLANE: u32 = 3;
pub(super) const STREAMED: u32 = 4;
const FIRST_COPY: u32 = 16;
const FIRST_PIECE: u32 = 24;
const FIRST_STRUCTURE: u32 = 32;

const PIECE: u64 = 4 << 20;
const GRAIN: usize = 64 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) class: u32,
    pub(super) sub: u32,
    pub(super) layout: u32,
    pub(super) format: u32,
    pub(super) size: [u32; 3],
    pub(super) row: u32,
    pub(super) rows: u32,
    pub(super) owner: u32,
}

impl Part {
    pub(super) fn kind(&self) -> Kind {
        match self.class {
            ..FIRST_COPY => Kind::Card,
            FIRST_COPY..FIRST_PIECE => Kind::Held,
            FIRST_PIECE..FIRST_STRUCTURE => Kind::Pieces,
            _ => Kind::Positions,
        }
    }

    pub(super) fn key(&self, frame: u64) -> u64 {
        let which = if self.class < FIRST_COPY { self.sub } else { self.owner };
        frame | u64::from(which) << 16 | u64::from(self.class) << CLASS_FROM
    }

    fn words(&self) -> [u32; HEAD_WORDS] {
        let [width, height, depth] = self.size;
        [self.class, self.sub, self.layout, self.format, width, height, depth, self.row, self.rows, self.owner, 0, 0]
    }

    pub(super) fn read(bytes: &[u8]) -> Option<(Part, &[u8])> {
        let (head, data) = bytes.split_at_checked(HEAD)?;
        let word = |n: usize| u32::from_le_bytes(head[n * 4..n * 4 + 4].try_into().unwrap_or_default());
        let part = Part {
            class: word(0),
            sub: word(1),
            layout: word(2),
            format: word(3),
            size: [word(4), word(5), word(6)],
            row: word(7),
            rows: word(8),
            owner: word(9),
        };
        (data.len() == part.len()).then_some((part, data))
    }

    fn len(&self) -> usize {
        self.row as usize * self.rows as usize * self.size[2] as usize
    }

    fn head(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEAD + self.len());
        bytes.extend(self.words().into_iter().flat_map(u32::to_le_bytes));
        bytes
    }

    pub(super) fn written(&self, data: &[u8]) -> Vec<u8> {
        let mut bytes = self.head();
        bytes.extend_from_slice(data);
        bytes
    }
}

const CLASS_FROM: u32 = 48;

pub(super) fn of_a_texture(key: u64) -> bool {
    key >> CLASS_FROM < u64::from(FIRST_COPY)
}

struct Placed {
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    row: u32,
    rows: u32,
    bytes: u64,
}

fn placed(device: &ID3D12Device, texture: &ID3D12Resource, sub: u32, at: u64) -> Placed {
    let mut found = Placed { footprint: Default::default(), row: 0, rows: 0, bytes: 0 };
    let mut row = 0u64;
    unsafe {
        device.GetCopyableFootprints(
            &crate::host::desc_of(texture),
            sub,
            1,
            at,
            Some(&mut found.footprint),
            Some(&mut found.rows),
            Some(&mut row),
            Some(&mut found.bytes),
        );
    }
    found.row = row as u32;
    found
}

fn layouts(texture: &HostTexture) -> Vec<u32> {
    let [mips, slices, planes] = texture.shape();
    let mut each = vec![LAYOUT_UNDEFINED; (mips * slices * planes) as usize];
    for (sub, layout) in texture.layouts() {
        if sub[0] == u32::MAX {
            each.fill(layout);
        } else if let Some(one) = each.get_mut(sub[0] as usize) {
            *one = layout;
        }
    }
    each
}

pub(super) fn left_by_the_card(texture: &HostTexture) -> bool {
    let written = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
        | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL
        | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    let sent = texture.rest().is_some() || texture.named_in() != 0;
    sent && crate::host::desc_of(&texture.texture).Flags.0 & written.0 != 0
}

fn subresource(texture: &ID3D12Resource, sub: u32) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: sub },
    }
}

fn in_buffer(buffer: &ID3D12Resource, footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
    }
}

const COPY_ALIGNMENT: u64 = D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as u64;

struct Copy {
    name: u64,
    part: Part,
    at: usize,
    pitch: usize,
    unlike: bool,
}

pub(crate) type Kept = Arc<dyn Any + Send + Sync>;

pub(crate) struct Run {
    pub(crate) owner: u32,
    pub(crate) class: u32,
    pub(crate) flags: u32,
    pub(crate) at: u64,
    pub(crate) len: u64,
    pub(crate) buffer: ID3D12Resource,
    pub(crate) offset: u64,
    pub(crate) unlike: bool,
    pub(crate) kept: Kept,
}

impl Run {
    pub(super) fn more_than_a_copy(&self) -> bool {
        self.class != MIRRORED || self.flags != 0
    }
}

struct Room {
    buffer: ID3D12Resource,
    mapped: *mut u8,
    size: u64,
    used: u64,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    open: bool,
    sent: u64,
    copies: Vec<Copy>,
    held: Vec<Kept>,
}

unsafe impl Send for Room {}
unsafe impl Sync for Room {}

impl Room {
    fn new(host: &Host, size: u64, reads: bool) -> Option<Room> {
        let (buffer, mapped) = if reads {
            let buffer = host.read_back_buffer(Pool::Diagnostics, size)?;
            let mut mapped = std::ptr::null_mut();
            unsafe { buffer.Map(0, None, Some(&mut mapped)) }.ok()?;
            (buffer, mapped.cast())
        } else {
            host.upload_buffer(Pool::Diagnostics, size)?
        };
        let allocator: ID3D12CommandAllocator = unsafe { host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT) }.ok()?;
        let list: ID3D12GraphicsCommandList =
            unsafe { host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None) }.ok()?;
        Some(Room { buffer, mapped, size, used: 0, allocator, list, open: true, sent: 0, copies: Vec::new(), held: Vec::new() })
    }

    fn fits(&self, bytes: u64) -> bool {
        self.used.next_multiple_of(COPY_ALIGNMENT) + bytes <= self.size
    }

    fn reopened(&mut self) -> Result<()> {
        if !self.open {
            unsafe {
                self.allocator.Reset()?;
                self.list.Reset(&self.allocator, None)?;
            }
            self.open = true;
        }
        Ok(())
    }
}

struct Rooms<'a> {
    host: &'a Host,
    fence: ID3D12Fence,
    value: u64,
    reads: bool,
    least: u64,
    rooms: Vec<Room>,
    current: usize,
}

impl<'a> Rooms<'a> {
    fn new(host: &'a Host, reads: bool, least: u64) -> Option<Rooms<'a>> {
        let fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.ok()?;
        Some(Rooms { host, fence, value: 0, reads, least, rooms: Vec::new(), current: 0 })
    }

    fn sent(&mut self) -> Result<()> {
        let Some(room) = self.rooms.get_mut(self.current).filter(|room| room.used > 0 && room.open) else { return Ok(()) };
        unsafe { room.list.Close()? };
        room.open = false;
        self.host.run_own(&room.list, &self.fence, self.value + 1)?;
        self.value += 1;
        room.sent = self.value;
        Ok(())
    }

    fn waited(&mut self, at: usize) -> Result<()> {
        let value = self.rooms[at].sent;
        if value != 0 {
            unsafe { self.fence.SetEventOnCompletion(value, HANDLE::default())? };
        }
        Ok(())
    }

    fn room(&mut self, bytes: u64, mut done: impl FnMut(&mut Room)) -> Result<usize> {
        let fits = self.rooms.get(self.current).is_some_and(|room| room.open && room.fits(bytes));
        if fits {
            return Ok(self.current);
        }
        self.sent()?;
        let next = if self.rooms.is_empty() { 0 } else { (self.current + 1) % ROOMS };
        if next < self.rooms.len() {
            self.waited(next)?;
            done(&mut self.rooms[next]);
            self.rooms[next].used = 0;
            self.rooms[next].held.clear();
        }
        if self.rooms.get(next).is_none_or(|room| room.size < bytes) {
            let made = Room::new(self.host, bytes.max(self.least), self.reads);
            let made = made.ok_or_else(windows::core::Error::from_thread)?;
            if next < self.rooms.len() {
                self.rooms[next] = made;
            } else {
                self.rooms.push(made);
            }
        }
        self.rooms[next].reopened()?;
        self.current = next;
        Ok(next)
    }
}

impl Drop for Rooms<'_> {
    fn drop(&mut self) {
        if self.value != 0 {
            let _ = unsafe { self.fence.SetEventOnCompletion(self.value, HANDLE::default()) };
        }
    }
}

fn turn(
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
    sub: u32,
    from: D3D12_RESOURCE_STATES,
    to: D3D12_RESOURCE_STATES,
) {
    let barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(texture) },
                Subresource: sub,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    };
    unsafe { list.ResourceBarrier(&[barrier]) };
}

fn copied(list: &ID3D12GraphicsCommandList, to: D3D12_TEXTURE_COPY_LOCATION, from: D3D12_TEXTURE_COPY_LOCATION) {
    let (to, from) = (ManuallyDrop::new(to), ManuallyDrop::new(from));
    unsafe { list.CopyTextureRegion(&*to, 0, 0, 0, &*from, None) };
}

pub(super) type Put<'a> = &'a (dyn Fn(&Part, u64, &[u8]) + Sync);

pub(super) struct Taker<'a> {
    rooms: Rooms<'a>,
    put: Put<'a>,
    pub(super) bytes: u64,
    pub(super) parts: u64,
    pub(super) left_out: u64,
}

impl<'a> Taker<'a> {
    pub(super) fn new(host: &'a Host, least: u64, put: Put<'a>) -> Option<Taker<'a>> {
        Some(Taker { rooms: Rooms::new(host, true, least)?, put, bytes: 0, parts: 0, left_out: 0 })
    }

    pub(super) fn made(&mut self, name: u64, (texture, twin): &Made) -> Result<()> {
        self.texture(OBJECT, name, texture)?;
        if let Some(twin) = twin.as_ref().filter(|twin| twin.pages().is_none_or(|pages| pages.open())) {
            self.texture(TWIN, name, &twin.colour)?;
            if let Some(plane) = twin.plane_if_made() {
                self.texture(TWIN_PLANE, name, plane)?;
            }
        }
        Ok(())
    }

    pub(super) fn texture(&mut self, class: u32, name: u64, texture: &Arc<HostTexture>) -> Result<()> {
        if let Some(rest) = texture.rest() {
            return self.resting(class, name, &texture.texture, D3D12_RESOURCE_STATES(rest as i32), texture.clone());
        }
        let desc = crate::host::desc_of(&texture.texture);
        if desc.SampleDesc.Count > 1 {
            self.left_out += 1;
            return Ok(());
        }
        for (sub, layout) in layouts(texture).into_iter().enumerate() {
            if layout == LAYOUT_UNDEFINED {
                continue;
            }
            let sub = sub as u32;
            let bytes = placed(&self.rooms.host.device, &texture.texture, sub, 0).bytes;
            let put = self.put;
            let at = self.rooms.room(bytes, |room| written(room, put))?;
            let room = &mut self.rooms.rooms[at];
            let start = room.used.next_multiple_of(COPY_ALIGNMENT);
            let place = placed(&self.rooms.host.device, &texture.texture, sub, start);
            let turns = barriers::around(&texture.texture, [sub, 0, 0, 0, 0, 0], layout, ACCESS_COPY_SOURCE);
            let turns = (!barriers::layout_permits(layout, ACCESS_COPY_SOURCE)).then_some(turns);
            if let Some([there, _]) = turns {
                barriers::record_textures(&room.list, &[there]);
            }
            copied(&room.list, in_buffer(&room.buffer, place.footprint), subresource(&texture.texture, sub));
            if let Some([_, back]) = turns {
                barriers::record_textures(&room.list, &[back]);
            }
            let shape = place.footprint.Footprint;
            let part = Part {
                class,
                sub,
                layout,
                format: shape.Format.0 as u32,
                size: [shape.Width, shape.Height, shape.Depth],
                row: place.row,
                rows: place.rows,
                owner: 0,
            };
            room.copies.push(Copy { name, part, at: start as usize, pitch: shape.RowPitch as usize, unlike: false });
            room.held.push(texture.clone());
            room.used = start + place.bytes;
            self.bytes += part.len() as u64;
            self.parts += 1;
        }
        Ok(())
    }

    pub(super) fn resting(
        &mut self,
        class: u32,
        name: u64,
        texture: &ID3D12Resource,
        rest: D3D12_RESOURCE_STATES,
        kept: Kept,
    ) -> Result<()> {
        let desc = crate::host::desc_of(texture);
        let slices = if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { desc.DepthOrArraySize };
        let turned = rest.0 & D3D12_RESOURCE_STATE_COPY_SOURCE.0 == 0;
        for sub in 0..u32::from(desc.MipLevels) * u32::from(slices) {
            let bytes = placed(&self.rooms.host.device, texture, sub, 0).bytes;
            let put = self.put;
            let at = self.rooms.room(bytes, |room| written(room, put))?;
            let room = &mut self.rooms.rooms[at];
            let start = room.used.next_multiple_of(COPY_ALIGNMENT);
            let place = placed(&self.rooms.host.device, texture, sub, start);
            if turned {
                turn(&room.list, texture, sub, rest, D3D12_RESOURCE_STATE_COPY_SOURCE);
            }
            copied(&room.list, in_buffer(&room.buffer, place.footprint), subresource(texture, sub));
            if turned {
                turn(&room.list, texture, sub, D3D12_RESOURCE_STATE_COPY_SOURCE, rest);
            }
            let shape = place.footprint.Footprint;
            let part = Part {
                class,
                sub,
                layout: rest.0 as u32,
                format: shape.Format.0 as u32,
                size: [shape.Width, shape.Height, shape.Depth],
                row: place.row,
                rows: place.rows,
                owner: 0,
            };
            room.copies.push(Copy { name, part, at: start as usize, pitch: shape.RowPitch as usize, unlike: false });
            room.held.push(kept.clone());
            room.used = start + place.bytes;
            self.bytes += part.len() as u64;
            self.parts += 1;
        }
        Ok(())
    }

    pub(super) fn run(&mut self, run: &Run) -> Result<()> {
        let mut done = 0;
        while done < run.len {
            let len = (run.len - done).min(PIECE);
            let put = self.put;
            let at = self.rooms.room(len, |room| written(room, put))?;
            let room = &mut self.rooms.rooms[at];
            let start = room.used.next_multiple_of(COPY_ALIGNMENT);
            unsafe { room.list.CopyBufferRegion(&room.buffer, start, &run.buffer, run.offset + done, len) };
            let part = Part {
                class: run.class,
                sub: run.flags,
                layout: 0,
                format: 0,
                size: [len as u32, 1, 1],
                row: len as u32,
                rows: 1,
                owner: run.owner,
            };
            room.copies.push(Copy { name: run.at + done, part, at: start as usize, pitch: len as usize, unlike: run.unlike });
            room.held.push(run.kept.clone());
            room.used = start + len;
            self.bytes += len;
            self.parts += 1;
            done += len;
        }
        Ok(())
    }

    pub(super) fn pictures<'b>(mut self, planes: impl Iterator<Item = &'b Arc<HostTexture>>) -> Result<[u64; 3]> {
        for (n, plane) in planes.enumerate() {
            self.texture(PICTURE, n as u64, plane)?;
        }
        self.finished()
    }

    pub(super) fn finished(mut self) -> Result<[u64; 3]> {
        self.rooms.sent()?;
        for n in 0..self.rooms.rooms.len() {
            self.rooms.waited(n)?;
            written(&mut self.rooms.rooms[n], self.put);
        }
        Ok([self.bytes, self.parts, self.left_out])
    }
}

fn written(room: &mut Room, put: Put) {
    let copies = std::mem::take(&mut room.copies);
    let next = AtomicUsize::new(0);
    let room = &*room;
    std::thread::scope(|scope| {
        for _ in 0..workers().min(copies.len()) {
            scope.spawn(|| {
                while let Some(copy) = copies.get(next.fetch_add(1, Relaxed)) {
                    if copy.unlike {
                        unlike_parts(room, copy, put);
                        continue;
                    }
                    let mut bytes = copy.part.head();
                    for row in 0..(copy.part.rows * copy.part.size[2]) as usize {
                        let from = unsafe { room.mapped.add(copy.at + row * copy.pitch) };
                        bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(from, copy.part.row as usize) });
                    }
                    put(&copy.part, copy.name, &bytes);
                }
            });
        }
    });
}

fn unlike_parts(room: &Room, copy: &Copy, put: Put) {
    let len = copy.part.row as usize;
    let card = unsafe { std::slice::from_raw_parts(room.mapped.add(copy.at), len) };
    let mut title = vec![0; GRAIN];
    let mut from = None;
    let mut at = 0;
    let give = |from: usize, to: usize| {
        let part = Part { size: [(to - from) as u32, 1, 1], row: (to - from) as u32, ..copy.part };
        put(&part, copy.name + from as u64, &part.written(&card[from..to]));
    };
    while at < len {
        let end = (at + GRAIN).min(len);
        let same = pages::read(copy.name as usize + at, &mut title[..end - at]) && title[..end - at] == card[at..end];
        match (same, from) {
            (false, None) => from = Some(at),
            (true, Some(start)) => {
                give(start, at);
                from = None;
            }
            _ => {}
        }
        at = end;
    }
    if let Some(start) = from {
        give(start, len);
    }
}

pub(super) struct Giver<'a> {
    rooms: Rooms<'a>,
    pub(super) bytes: u64,
    pub(super) refused: u64,
}

impl<'a> Giver<'a> {
    pub(super) fn new(host: &'a Host) -> Option<Giver<'a>> {
        Some(Giver { rooms: Rooms::new(host, false, ROOM)?, bytes: 0, refused: 0 })
    }

    pub(super) fn texture(&mut self, texture: &Arc<HostTexture>, part: &Part, data: &[u8]) -> Result<()> {
        if let Some(rest) = texture.rest() {
            let rest = D3D12_RESOURCE_STATES(rest as i32);
            return self.resting(&texture.texture, [rest; 2], part, data, texture.clone());
        }
        let now = layouts(texture);
        let Some(&layout) = now.get(part.sub as usize) else {
            self.refused += 1;
            return Ok(());
        };
        let device = &self.rooms.host.device;
        let asked = placed(device, &texture.texture, part.sub, 0);
        let shape = asked.footprint.Footprint;
        let turned = stand_ins::turned([part.format, shape.Format.0 as u32], data);
        let data = turned.as_deref().unwrap_or(data);
        let len = u64::from(asked.row) * u64::from(asked.rows) * u64::from(shape.Depth);
        if (asked.rows, shape.Depth, len) != (part.rows, part.size[2], data.len() as u64) {
            self.refused += 1;
            return Ok(());
        }
        let at = self.rooms.room(asked.bytes, |room| room.copies.clear())?;
        let room = &mut self.rooms.rooms[at];
        let start = room.used.next_multiple_of(COPY_ALIGNMENT);
        let place = placed(&self.rooms.host.device, &texture.texture, part.sub, start);
        let pitch = place.footprint.Footprint.RowPitch as usize;
        for (row, bytes) in data.chunks_exact(asked.row as usize).enumerate() {
            unsafe { room.mapped.add(start as usize + row * pitch).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        }
        let whole = [part.sub, 0, 0, 0, 0, 0];
        let [there, _] = barriers::around(&texture.texture, whole, layout, ACCESS_COPY_DEST);
        let [_, back] = barriers::around(&texture.texture, whole, part.layout, ACCESS_COPY_DEST);
        if layout != LAYOUT_COPY_DEST {
            barriers::record_textures(&room.list, &[there]);
        }
        copied(&room.list, subresource(&texture.texture, part.sub), in_buffer(&room.buffer, place.footprint));
        if part.layout != LAYOUT_COPY_DEST {
            barriers::record_textures(&room.list, &[back]);
        }
        texture.stated(whole, part.layout);
        room.held.push(texture.clone());
        room.used = start + place.bytes;
        self.bytes += data.len() as u64;
        Ok(())
    }

    pub(super) fn resting(
        &mut self,
        texture: &ID3D12Resource,
        [from, to]: [D3D12_RESOURCE_STATES; 2],
        part: &Part,
        data: &[u8],
        kept: Kept,
    ) -> Result<()> {
        let asked = placed(&self.rooms.host.device, texture, part.sub, 0);
        if (asked.row, asked.rows, asked.footprint.Footprint.Depth) != (part.row, part.rows, part.size[2]) {
            self.refused += 1;
            return Ok(());
        }
        let at = self.rooms.room(asked.bytes, |room| room.copies.clear())?;
        let room = &mut self.rooms.rooms[at];
        let start = room.used.next_multiple_of(COPY_ALIGNMENT);
        let place = placed(&self.rooms.host.device, texture, part.sub, start);
        let pitch = place.footprint.Footprint.RowPitch as usize;
        for (row, bytes) in data.chunks_exact(part.row as usize).enumerate() {
            unsafe { room.mapped.add(start as usize + row * pitch).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        }
        if from != D3D12_RESOURCE_STATE_COPY_DEST {
            turn(&room.list, texture, part.sub, from, D3D12_RESOURCE_STATE_COPY_DEST);
        }
        copied(&room.list, subresource(texture, part.sub), in_buffer(&room.buffer, place.footprint));
        turn(&room.list, texture, part.sub, D3D12_RESOURCE_STATE_COPY_DEST, to);
        room.held.push(kept);
        room.used = start + place.bytes;
        self.bytes += data.len() as u64;
        Ok(())
    }

    pub(super) fn finished(mut self) -> Result<[u64; 2]> {
        self.rooms.sent()?;
        for n in 0..self.rooms.rooms.len() {
            self.rooms.waited(n)?;
        }
        Ok([self.bytes, self.refused])
    }
}

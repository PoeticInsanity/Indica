// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::calls::Calls;
use super::mesh;
use super::title::{Corners, RGBA8, SIDE, TARGET, address, at, at_address, bytes, call, device, heap, placed, plane, released, shown_view, write};
use crate::device::object::This;
use crate::device::root_size;
use crate::memory::finals::{self, Class, Ended};
use crate::memory::streamed::{card_pieces, chunks::Windows};
use crate::memory::wc_heap::final_ranges::{self, Lock, Resource};
use crate::memory::{fed_heap, pager, regions, shadow};
use crate::submission::descriptor;
use crate::textures::views::title_pages;
use crate::textures::{events, mips, resource};

const HEAP: u64 = 1 << 20;
const ARENA: u64 = 1 << 18;
const PIECES: usize = 0x2800_0000_0000;
const PIECE_LEN: usize = 0x1000;
const IN_PIECE: u64 = 0x400;
const MESHLETS: u64 = 0x500;
const TEXELS: u64 = 0x1_0000;
const SUMS_LEN: u64 = SIDE as u64 * SIDE as u64 * 16;
const CORNERS: u64 = 0x4_0000;
const CORNERS_LEN: u64 = 0x4_0000;
const ELSEWHERE: u64 = 0x8_0000;

const RESERVED: u32 = 0x2000_3000;
pub(super) const WRITE_COMBINED: u64 = 0x283;
const PROTECTION: u32 = 0x2404;

pub(super) const STORED: u16 = 0x80;
pub(super) const VERTICES: u16 = 1;
const OWN_MEMORY: u16 = 4;
const WRITTEN_WHOLE: u8 = 2;

const TEXTURE: [u32; 14] = [3, 0, 0, 0, SIDE, 0, SIDE, 1 | 1 << 16, RGBA8, 1, 0, 0, 0, 0];

#[derive(Clone, Copy, PartialEq)]
enum Use {
    No,
    AsItIs,
    Written,
    MadeAgain,
}
use Use::*;

const TURNS: usize = 8;
const FILM: usize = 2;
const SHEET: usize = 4;
const PLACED: [Use; TURNS] = [No, Written, No, No, No, AsItIs, No, AsItIs];
const HANDLE: [Use; TURNS] = [AsItIs, No, No, MadeAgain, No, No, AsItIs, No];
const PIECE: [Use; TURNS] = [No, AsItIs, No, No, MadeAgain, No, No, AsItIs];
const OBJECT: [Use; TURNS] = [AsItIs, No, Written, No, No, MadeAgain, No, No];
const TAKEN: [Use; TURNS] = [No, AsItIs, No, Written, No, MadeAgain, No, AsItIs];

fn turn(frame: u64) -> usize {
    frame as usize % TURNS
}

fn view_of(memory: u64) -> [u32; 16] {
    let (texture_2d, as_they_are) = (4, 0x1688);
    [RGBA8, texture_2d, as_they_are, 0, 0, 1, 0, 0, 0, 0, memory as u32, (memory >> 32) as u32, 0, 0, 0, 0]
}

fn texels(seed: u64) -> Vec<[u8; 4]> {
    (0..SIDE * SIDE).map(|n| [n as u8, (n >> 7) as u8, (n as u64 * 3 + seed * 40) as u8, 255]).collect()
}

fn sums(seed: u64) -> Vec<[f32; 4]> {
    let part = |n: u32, by: u64| ((u64::from(n) * by + seed * 29) % 251) as f32 / 251.0;
    (0..SIDE * SIDE).map(|n| [part(n, 3), part(n, 5), part(n, 7), 1.0]).collect()
}

fn start_of(heap: This) -> u64 {
    let first = placed(heap, 0, &bytes(TEXELS));
    let start = address(first);
    released(first);
    start
}

pub(super) fn reserved(bytes: u64, flags: u64) -> (This, u64) {
    let heap = heap(bytes);
    let start = start_of(heap);
    regions::reserved(start as usize, bytes as usize, RESERVED, flags, PROTECTION, false);
    (heap, start)
}

#[derive(Clone, Copy)]
pub(super) struct Buffer {
    object: This,
    resource: Resource,
}

impl Buffer {
    pub(super) fn made(heap: This, offset: u64, len: u64, bind: u16, filled: bool) -> Buffer {
        final_ranges::creating(bind, OWN_MEMORY, true, filled);
        let object = placed(heap, offset, &bytes(len));
        let resource = Resource { mem_flags: OWN_MEMORY, bind, memory: address(object) as usize, len: len as usize };
        final_ranges::created(resource, filled);
        final_ranges::create_ended(true);
        Buffer { object, resource }
    }

    pub(super) fn at(&self) -> u64 {
        self.resource.memory as u64
    }

    pub(super) fn object(&self) -> This {
        self.object
    }

    pub(super) fn written<T: Copy>(&self, values: &[T]) {
        let Resource { memory: ptr, len: size, .. } = self.resource;
        let lock = Lock { ptr, size, mode: WRITTEN_WHOLE, resource: Some(self.resource) };
        final_ranges::locked(lock);
        write(self.at(), values);
        shadow::object_bytes_changed(ptr, size_of_val(values));
        final_ranges::unlocking(lock);
    }

    fn gone(self) {
        final_ranges::buffer_releasing(self.resource);
        final_ranges::released(self.resource.memory, 0);
        released(self.object);
    }
}

pub(super) struct Stock {
    heap: This,
    memory: u64,
    arena: u64,
    spare: [u64; 3],
    graphics: u64,
    owned: (usize, usize),
    sums: Cell<Buffer>,
    corners: Cell<Buffer>,
    piece: Cell<(u64, usize)>,
    handle: Cell<u64>,
    film: This,
    sheet: This,
}

impl Stock {
    pub(super) fn new(graphics: u64, owned: (usize, usize), spare: [u64; 3]) -> Stock {
        let (own, memory) = reserved(HEAP, WRITE_COMBINED);
        let heaps = [heap(ARENA), heap(ARENA)];
        let [arena, pictures] = heaps.map(start_of);
        title_pages::title_memory_view(graphics as usize, HEAP as usize, 1, 0);
        regions::reserved(graphics as usize, HEAP as usize, RESERVED, regions::GRAPHICS_HEAP, PROTECTION, false);
        fed_heap::hooked();
        fed_heap::cards_own(&[owned, Calls::by_the_card(graphics)]);
        root_size::hooked();
        pager::ranged([arena, ARENA, 0]);
        card_pieces::open(PIECES, 2 * card_pieces::LARGE as usize);
        write(memory, &sums(0));
        let stock = Stock {
            heap: own,
            memory,
            arena,
            spare,
            graphics,
            owned,
            sums: Cell::new(Buffer::made(own, 0, SUMS_LEN, STORED, true)),
            corners: Cell::new(Buffer::made(own, CORNERS, CORNERS_LEN, VERTICES, false)),
            piece: Cell::new((0, 0)),
            handle: Cell::new(0),
            film: at_address(pictures, &plane(SIDE, SIDE, 0)),
            sheet: placed(heaps[1], TEXELS, &plane(SIDE, SIDE, TARGET)),
        };
        stock.piece_made(0, &[[-1.0, -1.0, 0.1, 0.2], [3.0, -1.0, 0.9, 0.3], [-1.0, 3.0, 0.4, 1.0]]);
        stock
    }

    pub(super) fn wrote(&self, frame: u64, at: u64, len: usize) {
        use fed_heap::Event::*;
        fed_heap::written(at as usize, len, [WriteBack, TransientKick, Material, Flip][frame as usize % 4]);
    }

    pub(super) fn given_back(&self, at: u64, len: usize) {
        fed_heap::written(at as usize, len, fed_heap::Event::TransientRelease);
    }

    pub(super) fn sent(&self, frame: u64) {
        let beside = self.graphics as usize + 0xc_0000;
        let more = [self.owned, Calls::by_the_card(self.graphics), (beside, beside + 0x1_0000)];
        fed_heap::cards_own(if turn(frame) == 6 { &more } else { &more[..2] });
    }

    pub(super) fn told(&self, frame: u64) {
        let start = self.arena as usize;
        match turn(frame) {
            1 => assert_eq!(crate::raytracing::absent::sky_share(crate::raytracing::absent::Sky::Slowly), 1.0, "no clock of the title here"),
            2 => {
                call(device(), 24, [1, self.spare[2], self.spare[0], 0]);
            }
            3 => {
                descriptor::view_slot_freeing(self.spare[2]);
                descriptor::view_slot_freed(self.spare[2]);
            }
            6 => finals::end_origin(Class::Streamed, start, Ended::Released),
            7 => {
                finals::make(Class::Streamed, start, start + PIECE_LEN, start);
            }
            _ => {}
        }
    }

    pub(super) fn texture(&self, frame: u64, slot: u64) -> Option<This> {
        let (placed, handle) = (PLACED[turn(frame)], HANDLE[turn(frame)]);
        if placed == Written {
            self.texels_placed(frame);
        }
        if handle == MadeAgain {
            self.streamed_in(frame);
        }
        let from = match (placed, handle) {
            (No, No) => return Some(self.picture(frame, slot)),
            (No, _) => self.spare[1],
            _ => self.spare[0],
        };
        call(device(), 24, [1, slot, from, 0]);
        None
    }

    fn picture(&self, frame: u64, slot: u64) -> This {
        let picture = if turn(frame) == FILM { self.film } else { self.sheet };
        shown_view(picture, slot);
        match turn(frame) {
            FILM => {
                let memory = address(self.film);
                write(memory, &texels(frame + 11));
                let all = Windows { cpu: 0, size: 0, gpu: 0 };
                events::video_written(all, 1, frame as u32, &[(0, memory as usize)]);
            }
            SHEET => {
                let mut memory = 0u64;
                assert_eq!(call(self.sheet, 8, [0, 0, &raw mut memory as u64]) as i32, 0);
                write(memory, &texels(frame + 17));
                events::unlocking(Some(WRITTEN_WHOLE));
                call(self.sheet, 9, [0, 0]);
                events::unlocking(None);
            }
            other => unreachable!("turn {other} has a streamed texture"),
        }
        picture
    }

    pub(super) fn vertices(&self, frame: u64, corners: &Corners) -> Option<u64> {
        let (piece, object) = (PIECE[turn(frame)], OBJECT[turn(frame)]);
        if piece == MadeAgain {
            self.piece_made(frame, corners);
        }
        if object == MadeAgain {
            self.corners.set(self.elsewhere(self.corners.get(), &[], false));
        }
        if matches!(object, Written | MadeAgain) {
            self.corners.get().written(corners);
        }
        match (piece, object) {
            (No, No) => None,
            (No, _) => Some(self.corners.get().at()),
            _ => Some(self.piece.get().0 + IN_PIECE),
        }
    }

    pub(super) fn meshlets(&self, frame: u64) -> Option<u64> {
        let kept_until_drawn = PIECE[turn(frame + 1)] != MadeAgain;
        kept_until_drawn.then(|| self.piece.get().0 + MESHLETS)
    }

    pub(super) fn sums(&self, frame: u64) -> Option<u64> {
        match TAKEN[turn(frame)] {
            No => return None,
            AsItIs => {}
            Written => self.sums.get().written(&sums(frame)),
            MadeAgain => self.sums.set(self.elsewhere(self.sums.get(), &sums(frame), true)),
        }
        Some(self.sums.get().at())
    }

    fn elsewhere(&self, old: Buffer, values: &[[f32; 4]], filled: bool) -> Buffer {
        let offset = (old.at() - self.memory) ^ ELSEWHERE;
        let Resource { len, bind, .. } = old.resource;
        old.gone();
        write(self.memory + offset, values);
        Buffer::made(self.heap, offset, len as u64, bind, filled)
    }

    fn piece_made(&self, frame: u64, corners: &Corners) {
        let start = self.arena as usize;
        let (before, now) = (self.piece.get(), start + 0x100 + frame as usize);
        if before.0 != 0 {
            finals::end(start, start + PIECE_LEN, Ended::Released);
            card_pieces::ended(before.1, start);
        }
        write(self.arena + IN_PIECE, corners);
        write(self.arena + MESHLETS, &mesh::meshlets(frame));
        finals::make(Class::Streamed, start, start + PIECE_LEN, start);
        let made = card_pieces::make(now, 0, start, PIECE_LEN, VERTICES).expect("a piece of streamed geometry");
        self.piece.set((made, now));
    }

    fn texels_placed(&self, frame: u64) {
        let memory = self.arena + TEXELS;
        write(memory, &texels(frame));
        call(device(), 70, [at(&TEXTURE), at(&view_of(memory)), self.spare[0]]);
    }

    fn streamed_in(&self, frame: u64) {
        if self.handle.get() != 0 {
            mips::release(self.handle.get());
        }
        let key = resource::placed_desc_key(&TEXTURE);
        let size = events::handle_shape(&key, 0).expect("a layout").layout().size;
        let handle = mips::hand_out(&mips::Range {
            kind: mips::Kind::Whole,
            texinfo: 0x100,
            class: 0,
            desc: TEXTURE,
            first: 0,
            size,
            cpu_read: false,
            shifted: false,
            content: None,
        });
        let read = mips::read_into(handle, 0, size).expect("memory for the read");
        write(read as u64, &texels(frame + 3)[..size as usize / 4]);
        mips::issued(handle);
        mips::landed(mips::destination(read as usize, size as usize), Ok(()), None);
        unsafe { mips::view(&TEXTURE, &view_of(handle), self.spare[1]) };
        self.handle.set(handle);
    }
}

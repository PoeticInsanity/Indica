// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::event::{Blob, WORDS};
use crate::device::object::{
    ALLOCATOR, COMMAND_SIGNATURE, DESCRIPTOR_HEAP, DEVICE, FENCE, HEAP, LIST, PIPELINE, QUERY_HEAP, QUEUE, RESOURCE,
    ROOT_SIGNATURE, This,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arg {
    Word,
    Object,
    Made(usize),
    Answer,
    Bytes(u32),
    Records(u8, u32),
    Handles(u8, u8),
    Objects(u8),
    Location,
    Barriers(u8),
    Groups(u8),
    Planes(u8),
    Signature,
    Compute,
    Stages,
    Stream,
}
use Arg::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kept {
    Always,
    InFrames,
    Present,
}

pub(super) struct Method {
    pub(super) table: usize,
    pub(super) slot: usize,
    pub(super) name: &'static str,
    pub(super) kept: Kept,
    pub(super) args: &'static [Arg],
}

impl Method {
    pub(super) fn id(&self) -> u16 {
        (self.table << 8 | self.slot) as u16
    }

    pub(super) fn made(&self) -> Option<(usize, usize)> {
        self.args.iter().enumerate().find_map(|(at, arg)| match arg {
            Made(table) => Some((at + 1, *table)),
            _ => None,
        })
    }

    pub(super) fn view_at(&self) -> Option<usize> {
        (self.table == DEVICE && matches!(self.slot, 17..=19 | 22 | 61 | 70 | 71)).then_some(self.args.len())
    }
}

const fn made(slot: usize, name: &'static str, args: &'static [Arg]) -> Method {
    Method { table: DEVICE, slot, name, kept: Kept::Always, args }
}

const fn view(slot: usize, name: &'static str, args: &'static [Arg]) -> Method {
    Method { table: DEVICE, slot, name, kept: Kept::InFrames, args }
}

const fn listed(slot: usize, name: &'static str, args: &'static [Arg]) -> Method {
    Method { table: LIST, slot, name, kept: Kept::InFrames, args }
}

const fn queued(slot: usize, name: &'static str, args: &'static [Arg]) -> Method {
    Method { table: QUEUE, slot, name, kept: Kept::InFrames, args }
}

const IID: Arg = Bytes(16);
const DESC: Arg = Bytes(56);
const CLEAR: Arg = Bytes(20);
const PLACE: Arg = Bytes(20);

pub(super) const PLACED_VIEW: usize = 70;
pub(super) const FRAME_WAIT: usize = 80;
pub(super) const FENCE_WAIT: usize = 9;
pub(super) const EXECUTE: usize = 10;
pub(super) const PRESENT: usize = 30;
pub(super) const EXECUTE_X: usize = 33;
pub(super) const CLOSE: usize = 9;
pub(super) const RESET: usize = 10;
pub(super) const RESET_X: usize = 137;
pub(super) const CLEAR_DEPTH: usize = 51;
pub(super) const DEPTH_BOUNDS: usize = 68;
pub(super) const ALLOCATE_UPLOAD: usize = 148;

pub(super) static METHODS: &[Method] = &[
    made(8, "create queue", &[Bytes(16), IID, Made(QUEUE)]),
    made(9, "create allocator", &[Word, IID, Made(ALLOCATOR)]),
    made(10, "create graphics pipeline", &[Stages, IID, Made(PIPELINE)]),
    made(11, "create compute pipeline", &[Compute, IID, Made(PIPELINE)]),
    made(12, "create list", &[Word, Word, Object, Object, IID, Made(LIST)]),
    made(14, "create descriptor heap", &[Bytes(32), IID, Made(DESCRIPTOR_HEAP)]),
    made(16, "create root signature", &[Word, Records(3, 1), Word, IID, Made(ROOT_SIGNATURE)]),
    made(27, "create committed resource", &[PLACE, Word, DESC, Word, CLEAR, IID, Made(RESOURCE)]),
    made(28, "create heap", &[Bytes(48), IID, Made(HEAP)]),
    made(29, "create placed resource", &[Object, Word, DESC, Word, CLEAR, IID, Made(RESOURCE)]),
    made(36, "create fence", &[Word, Word, IID, Made(FENCE)]),
    made(39, "create query heap", &[Bytes(12), IID, Made(QUERY_HEAP)]),
    made(41, "create command signature", &[Signature, Object, IID, Made(COMMAND_SIGNATURE)]),
    made(48, "create queue x", &[Bytes(16), IID, Made(QUEUE)]),
    made(62, "create compute pipeline x", &[Compute, Word, Answer, IID, Made(PIPELINE)]),
    made(73, "create list x", &[Bytes(16), Object, Object, IID, Made(LIST)]),
    made(76, "create committed resource 1", &[PLACE, Word, DESC, Word, CLEAR, IID, Made(RESOURCE)]),
    made(86, "create pipeline from a stream", &[Stream, IID, Made(PIPELINE)]),
    made(
        127,
        "create committed resource 3",
        &[PLACE, Word, DESC, Word, CLEAR, Answer, Word, Records(7, 4), IID, Made(RESOURCE)],
    ),
    made(133, "create resource at an address", &[Word, DESC, Word, CLEAR, IID, Made(RESOURCE)]),
    Method {
        table: DEVICE,
        slot: FRAME_WAIT,
        name: "frame event",
        kept: Kept::InFrames,
        args: &[Word, Word, Answer, Word, Answer],
    },
    view(17, "constant buffer view", &[Bytes(16), Word]),
    view(18, "shader resource view", &[Object, Bytes(40), Word]),
    view(19, "unordered access view", &[Object, Object, Bytes(40), Word]),
    view(20, "render target view", &[Object, Bytes(24), Word]),
    view(21, "depth view", &[Object, Bytes(24), Word]),
    view(22, "sampler", &[Bytes(52), Word]),
    view(23, "copy descriptors", &[Word, Records(1, 8), Records(1, 4), Word, Records(4, 8), Records(4, 4), Word]),
    view(24, "copy descriptors simple", &[Word, Word, Word, Word]),
    view(61, "sampler x", &[Bytes(108), Word]),
    view(PLACED_VIEW, "placed shader resource view", &[DESC, Bytes(64), Word]),
    view(71, "placed unordered access view", &[DESC, Bytes(64), Word]),
    Method { table: RESOURCE, slot: 8, name: "map", kept: Kept::InFrames, args: &[Word, Bytes(16), Answer] },
    Method { table: RESOURCE, slot: 9, name: "unmap", kept: Kept::InFrames, args: &[Word, Bytes(16)] },
    Method { table: FENCE, slot: FENCE_WAIT, name: "fence wait", kept: Kept::InFrames, args: &[Word, Answer] },
    Method { table: FENCE, slot: 10, name: "fence signal", kept: Kept::InFrames, args: &[Word] },
    queued(EXECUTE, "execute", &[Word, Objects(1)]),
    queued(14, "signal", &[Object, Word]),
    queued(15, "wait", &[Object, Word]),
    Method { table: QUEUE, slot: PRESENT, name: "present", kept: Kept::Present, args: &[Word, Planes(1), Answer] },
    queued(32, "signal x", &[Object, Word, Word, Word]),
    queued(EXECUTE_X, "execute x", &[Word, Objects(1), Word, Word]),
    listed(CLOSE, "close", &[]),
    listed(RESET, "reset", &[Object, Object]),
    listed(RESET_X, "reset x", &[Object, Object, Word]),
    listed(12, "draw", &[Word, Word, Word, Word]),
    listed(13, "draw indexed", &[Word, Word, Word, Word, Word]),
    listed(14, "dispatch", &[Word, Word, Word]),
    listed(15, "copy buffer region", &[Object, Word, Object, Word, Word]),
    listed(16, "copy texture region", &[Location, Word, Word, Word, Location, Bytes(24)]),
    listed(17, "copy resource", &[Object, Object]),
    listed(19, "resolve", &[Object, Word, Object, Word, Word]),
    listed(20, "topology", &[Word]),
    listed(21, "viewports", &[Word, Records(1, 24)]),
    listed(22, "scissors", &[Word, Records(1, 16)]),
    listed(23, "blend factor", &[Bytes(16)]),
    listed(24, "stencil reference", &[Word]),
    listed(25, "set pipeline", &[Object]),
    listed(26, "barriers", &[Word, Barriers(1)]),
    listed(28, "begin query", &[Object, Word, Word]),
    listed(29, "end query", &[Object, Word, Word]),
    listed(30, "resolve queries", &[Object, Word, Word, Word, Object, Word]),
    listed(32, "set descriptor heaps", &[Word, Objects(1)]),
    listed(35, "compute table", &[Word, Word]),
    listed(36, "graphics table", &[Word, Word]),
    listed(37, "compute constant", &[Word, Word, Word]),
    listed(38, "graphics constant", &[Word, Word, Word]),
    listed(39, "compute constants", &[Word, Word, Records(2, 4), Word]),
    listed(40, "graphics constants", &[Word, Word, Records(2, 4), Word]),
    listed(41, "compute constant buffer", &[Word, Word]),
    listed(42, "graphics constant buffer", &[Word, Word]),
    listed(43, "compute shader resource", &[Word, Word]),
    listed(44, "graphics shader resource", &[Word, Word]),
    listed(45, "compute unordered access", &[Word, Word]),
    listed(46, "graphics unordered access", &[Word, Word]),
    listed(47, "index buffer", &[Bytes(16)]),
    listed(48, "vertex buffers", &[Word, Word, Records(2, 16)]),
    listed(50, "render targets", &[Word, Handles(1, 3), Word, Bytes(8)]),
    listed(CLEAR_DEPTH, "clear depth", &[Word, Word, Word, Word, Word, Records(5, 16)]),
    listed(52, "clear render target", &[Word, Bytes(16), Word, Records(3, 16)]),
    listed(59, "execute indirect", &[Object, Word, Object, Word, Object, Word]),
    listed(60, "copy memory", &[Word, Word, Word, Word]),
    listed(DEPTH_BOUNDS, "depth bounds", &[Word, Word]),
    listed(69, "write 32 bits", &[Word, Word, Word, Word]),
    listed(70, "write 64 bits", &[Word, Word, Word, Word]),
    listed(71, "wait for 32 bits", &[Word, Word, Word, Word, Word]),
    listed(72, "wait for 64 bits", &[Word, Word, Word, Word]),
    listed(78, "dispatch x", &[Word, Word, Word, Word]),
    listed(83, "copy texture region x", &[Location, Word, Word, Word, Location, Bytes(24), Word]),
    listed(84, "copy resource x", &[Object, Object, Word]),
    listed(98, "dispatch mesh x", &[Word, Word, Word, Word]),
    listed(124, "shading rate", &[Word, Bytes(8)]),
    listed(127, "dispatch mesh", &[Word, Word, Word]),
    listed(129, "sync cache", &[Word, Word, Word, Word]),
    listed(130, "sync wait", &[Word, Word, Word, Word]),
    listed(142, "quad mask", &[Word]),
    listed(146, "barrier groups", &[Word, Groups(1)]),
    listed(ALLOCATE_UPLOAD, "allocate upload", &[Word, Word]),
];

pub(super) fn of(id: u16) -> Option<&'static Method> {
    static BY_ID: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
        let mut by_id = vec![u8::MAX; 16 << 8];
        for (at, method) in METHODS.iter().enumerate() {
            by_id[usize::from(method.id())] = at as u8;
        }
        by_id
    });
    METHODS.get(usize::from(*BY_ID.get(usize::from(id))?))
}

const NEWER_ONLY: [usize; 3] = [142, 146, ALLOCATE_UPLOAD];

pub(super) fn slot_of(method: &Method, newer: bool) -> Option<usize> {
    let slot = method.slot;
    match method.table {
        LIST if NEWER_ONLY.contains(&slot) => newer.then_some(slot),
        LIST if newer && slot >= 59 => Some(slot + 2),
        QUEUE if newer && slot >= 14 => Some(slot + 2),
        _ => Some(slot),
    }
}

pub(super) const IN_WORDS: u16 = u16::MAX;
pub(super) const ROOMS: u16 = u16::MAX - 1;

struct Copies<'a> {
    words: &'a [u64; WORDS],
    blobs: Vec<Blob>,
}

unsafe fn bytes_at(address: u64, len: usize) -> Vec<u8> {
    unsafe { std::slice::from_raw_parts(address as *const u8, len) }.to_vec()
}

pub(super) fn word(bytes: &[u8], at: usize) -> u64 {
    bytes.get(at..at + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap_or_default()))
}

fn half(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap_or_default()))
}

fn group_record(kind: u32) -> usize {
    match kind {
        1 => 64,
        2 => 40,
        _ => 16,
    }
}

fn stream_parts(stream: &[u8]) -> Vec<(u32, usize)> {
    let mut parts = Vec::new();
    let mut at = 0;
    while at + 8 <= stream.len() {
        let kind = half(stream, at);
        let size = match kind {
            1..=6 | 12 | 19 | 23 | 24 => 24,
            0 | 17 => 16,
            7 | 15 => 40,
            8 => 336,
            10 => 48,
            11 => 56,
            21 => 64,
            22 => 32,
            9 | 13 | 14 | 16 | 18 | 20 => 8,
            _ => break,
        };
        if at + size > stream.len() {
            break;
        }
        parts.push((kind, at));
        at += size;
    }
    parts
}

impl Copies<'_> {
    unsafe fn take(&mut self, owner: u16, offset: usize, address: u64, len: usize) -> Option<usize> {
        if address == 0 {
            return None;
        }
        let bytes = unsafe { bytes_at(address, len) };
        self.blobs.push(Blob { owner, offset: offset as u32, bytes });
        Some(self.blobs.len() - 1)
    }

    unsafe fn within(&mut self, blob: usize, offset: usize, len: usize) -> Option<usize> {
        let address = word(&self.blobs[blob].bytes, offset);
        unsafe { self.take(blob as u16, offset, address, len) }
    }

    unsafe fn code(&mut self, blob: usize, offset: usize) {
        let len = word(&self.blobs[blob].bytes, offset + 8) as usize;
        if len > 0 {
            unsafe { self.within(blob, offset, len) };
        }
    }

    unsafe fn inputs(&mut self, blob: usize, offset: usize) {
        const ELEMENT: usize = 32;
        let count = half(&self.blobs[blob].bytes, offset + 8) as usize;
        let Some(elements) = (unsafe { self.within(blob, offset, count * ELEMENT) }) else { return };
        for at in (0..count).map(|n| n * ELEMENT) {
            let name = word(&self.blobs[elements].bytes, at);
            if name != 0 {
                let len = unsafe { std::ffi::CStr::from_ptr(name as *const i8) }.to_bytes_with_nul().len();
                unsafe { self.within(elements, at, len) };
            }
        }
    }

    unsafe fn argument(&mut self, at: usize, arg: Arg) {
        let address = self.words[at];
        let count = |index: u8| self.words[usize::from(index)] as u32 as usize;
        unsafe {
            match arg {
                Word | Object | Made(_) | Answer => {}
                Bytes(len) => {
                    self.take(IN_WORDS, at, address, len as usize);
                }
                Records(index, len) => {
                    self.take(IN_WORDS, at, address, count(index) * len as usize);
                }
                Handles(index, one_range) => {
                    let handles = if count(one_range) != 0 { count(index).min(1) } else { count(index) };
                    self.take(IN_WORDS, at, address, handles * 8);
                }
                Objects(index) => {
                    self.take(IN_WORDS, at, address, count(index) * 8);
                }
                Location => {
                    self.take(IN_WORDS, at, address, 48);
                }
                Barriers(index) => {
                    self.take(IN_WORDS, at, address, count(index) * 32);
                }
                Groups(index) => {
                    let count = count(index);
                    let Some(groups) = self.take(IN_WORDS, at, address, count * 16) else { return };
                    for group in (0..count).map(|n| n * 16) {
                        let bytes = &self.blobs[groups].bytes;
                        let len = half(bytes, group + 4) as usize * group_record(half(bytes, group));
                        self.within(groups, group + 8, len);
                    }
                }
                Planes(index) => {
                    let count = count(index);
                    let Some(planes) = self.take(IN_WORDS, at, address, count * 72) else { return };
                    for plane in (0..count).map(|n| n * 72) {
                        let len = half(&self.blobs[planes].bytes, plane + 8) as usize * 8;
                        self.within(planes, plane + 16, len);
                    }
                }
                Signature => {
                    let Some(desc) = self.take(IN_WORDS, at, address, 24) else { return };
                    let len = half(&self.blobs[desc].bytes, 4) as usize * 16;
                    self.within(desc, 8, len);
                }
                Compute => {
                    let Some(desc) = self.take(IN_WORDS, at, address, 24) else { return };
                    self.code(desc, 8);
                }
                Stages => {
                    let Some(desc) = self.take(IN_WORDS, at, address, 88) else { return };
                    for stage in 0..5 {
                        self.code(desc, 8 + 16 * stage);
                    }
                }
                Stream => {
                    let Some(desc) = self.take(IN_WORDS, at, address, 16) else { return };
                    let size = word(&self.blobs[desc].bytes, 0) as usize;
                    let Some(stream) = self.within(desc, 8, size) else { return };
                    for (kind, part) in stream_parts(&self.blobs[stream].bytes) {
                        match kind {
                            1..=6 | 23 | 24 => self.code(stream, part + 8),
                            12 => self.inputs(stream, part + 8),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

pub(super) unsafe fn copied(method: &Method, words: &[u64; WORDS]) -> Vec<Blob> {
    let mut copies = Copies { words, blobs: Vec::new() };
    for (at, &arg) in method.args.iter().enumerate() {
        unsafe { copies.argument(at + 1, arg) };
    }
    copies.blobs
}

pub(super) fn objects(method: &Method, words: &[u64], blobs: &[Blob]) -> Vec<(u16, u32)> {
    let mut found = Vec::new();
    if method.table != DEVICE {
        found.push((IN_WORDS, 0));
    }
    for (at, arg) in method.args.iter().enumerate() {
        let at = at + 1;
        if *arg == Object && words.get(at).is_some_and(|&w| w != 0) {
            found.push((IN_WORDS, at as u32));
        }
        let Some(n) = blobs.iter().position(|b| b.owner == IN_WORDS && b.offset as usize == at) else { continue };
        let bytes = &blobs[n].bytes;
        let mut put = |blob: usize, offset: usize| {
            if word(&blobs[blob].bytes, offset) != 0 {
                found.push((blob as u16, offset as u32));
            }
        };
        let inner = |offset: usize| blobs.iter().position(|b| usize::from(b.owner) == n && b.offset as usize == offset);
        match arg {
            Location => put(n, 0),
            Objects(_) => (0..bytes.len() / 8).for_each(|i| put(n, i * 8)),
            Barriers(_) => {
                for barrier in (0..bytes.len() / 32).map(|i| i * 32) {
                    put(n, barrier + 8);
                    if half(bytes, barrier) == 1 {
                        put(n, barrier + 16);
                    }
                }
            }
            Groups(_) => {
                for group in (0..bytes.len() / 16).map(|i| i * 16) {
                    let kind = half(bytes, group);
                    let at = match kind {
                        1 => 24,
                        2 => 16,
                        _ => continue,
                    };
                    let Some(records) = inner(group + 8) else { continue };
                    let step = group_record(kind);
                    (0..blobs[records].bytes.len() / step).for_each(|i| put(records, i * step + at));
                }
            }
            Planes(_) => {
                for plane in (0..bytes.len() / 72).map(|i| i * 72) {
                    let Some(resources) = inner(plane + 16) else { continue };
                    (0..blobs[resources].bytes.len() / 8).for_each(|i| put(resources, i * 8));
                }
            }
            _ => {}
        }
    }
    found
}

pub(super) fn table_of(object: This) -> *const *const () {
    unsafe { &*object }.table()
}

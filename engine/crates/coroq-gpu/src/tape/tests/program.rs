// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) const VERTEX: usize = 0x28;
pub(super) const PIXEL: usize = 0x30;
pub(super) const MESH: usize = 0x48;
pub(super) const COMPUTE: usize = 0x60;

const SLOTS: [usize; 8] = [0x08, 0x10, 0x18, 0x20, VERTEX, PIXEL, MESH, COMPUTE];
const PAYLOAD_HEADER: usize = 0x68;
const RECORD_BYTES: usize = 0x54;
const STAGE_BYTES: usize = 0x14c + 8 * (4 + 10 * 10 * 4);

pub(super) const SRV: u8 = 0;
pub(super) const CBV: u8 = 2;
pub(super) const UAV: u8 = 3;

pub(super) const WORDS: u8 = 0;
pub(super) const DESCRIPTOR: u8 = 1;
pub(super) const TABLE: u8 = 3;

#[derive(Clone, Copy)]
pub(super) struct Parameter {
    pub(super) kind: u8,
    pub(super) registers: u32,
    pub(super) at: u8,
    pub(super) slot: u8,
}

#[derive(Clone, Copy)]
pub(super) struct Used {
    pub(super) resource: u8,
    pub(super) root: u8,
    pub(super) offset: u32,
    pub(super) stride: u32,
    pub(super) words: u8,
    pub(super) at: u8,
    pub(super) slot: u8,
}

pub(super) struct Stage<'a> {
    pub(super) at: usize,
    pub(super) parameters: &'a [Parameter],
    pub(super) used: &'a [Used],
    pub(super) data: &'a [(usize, &'a [u8])],
    pub(super) code: &'a [u32],
}

fn put(out: &mut [u8], at: usize, bytes: &[u8]) {
    out[at..at + bytes.len()].copy_from_slice(bytes);
}

fn payload(stages: &[Stage]) -> Vec<u8> {
    let mut out = vec![0; PAYLOAD_HEADER];
    put(&mut out, 0, &6u64.to_le_bytes());
    for slot in SLOTS {
        put(&mut out, slot, &0xDEAD_BEEF_DEAD_BEEFu64.to_le_bytes());
    }
    for stage in stages {
        let record = out.len();
        put(&mut out, stage.at, &(record as u64).to_le_bytes());
        let code: Vec<u8> = stage.code.iter().flat_map(|word| word.to_le_bytes()).collect();
        out.resize(record + RECORD_BYTES + STAGE_BYTES, 0);
        let code_at = out.len();
        out.extend_from_slice(&code);
        let layout_at = out.len();
        for p in stage.parameters {
            for word in [u32::from(p.kind), 0, p.registers, 0] {
                out.extend_from_slice(&word.to_le_bytes());
            }
            out.extend_from_slice(&[p.at, p.slot, 0, 0]);
        }
        let used_at = out.len();
        for u in stage.used {
            out.extend_from_slice(&[u.resource, u.root, 0, 0]);
            for word in [u.offset, 0, u.stride] {
                out.extend_from_slice(&word.to_le_bytes());
            }
            out.extend_from_slice(&[u.words, u.at, u.slot, 0]);
        }
        for (at, value) in [(0, code_at), (8, code.len()), (0x28, layout_at), (0x30, used_at)] {
            put(&mut out, record + at, &(value as u64).to_le_bytes());
        }
        let words = [
            (0x14, 1 << 5),
            (0x38, stage.parameters.len() as u32),
            (0x3c, stage.used.len() as u32),
            (0x44, 0xc0),
            (0x50, 64 | 63 << 20),
        ];
        for (at, value) in words {
            put(&mut out, record + at, &value.to_le_bytes());
        }
        let data = record + RECORD_BYTES;
        for target in 0..8 {
            put(&mut out, data + 0x14c + target * (4 + 10 * 10 * 4), &u32::MAX.to_le_bytes());
        }
        for &(at, bytes) in stage.data {
            put(&mut out, data + at, bytes);
        }
    }
    out
}

pub(super) struct Element {
    pub(super) name: &'static str,
    pub(super) value: u32,
    pub(super) row: u32,
}

pub(super) const POSITION_ELEMENT: Element = Element { name: "SV_Position", value: 1, row: 0 };
pub(super) const TARGET_ELEMENT: Element = Element { name: "SV_Target", value: 64, row: 0 };

fn signature(elements: &[Element]) -> Vec<u8> {
    const FLOATS: u32 = 3;
    let names_at = 8 + 32 * elements.len();
    let mut names = Vec::new();
    let mut words = vec![elements.len() as u32, 8];
    for element in elements {
        words.extend_from_slice(&[0, (names_at + names.len()) as u32, 0, element.value, FLOATS, element.row, 0xf, 0]);
        names.extend_from_slice(element.name.as_bytes());
        names.push(0);
    }
    let mut out: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    out.extend_from_slice(&names);
    out
}

pub(super) fn container(stages: &[Stage], inputs: &[Element], outputs: &[Element]) -> Vec<u8> {
    let payload = payload(stages);
    let mut native = b"FSSM".to_vec();
    native.extend_from_slice(&0x101u32.to_le_bytes());
    native.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    native.extend_from_slice(&payload);
    let mut room = vec![0; zlib_rs::compress_bound(native.len())];
    let (packed, code) = zlib_rs::compress_slice(&mut room, &native, zlib_rs::DeflateConfig::new(6));
    assert_eq!(code, zlib_rs::ReturnCode::Ok);
    let mut part = vec![0; 0x18];
    part.extend_from_slice(b"XDAT");
    for word in [1, 0x24, 0x0d, 0x30, 0x18 + packed.len() as u32] {
        part.extend_from_slice(&u32::to_le_bytes(word));
    }
    part.extend_from_slice(b"XBCH");
    part.extend_from_slice(&3u32.to_le_bytes());
    part.extend_from_slice(&(packed.len() as u64).to_le_bytes());
    part.extend_from_slice(&(native.len() as u64).to_le_bytes());
    part.extend_from_slice(packed);
    let parts = [(b"ISG1", signature(inputs)), (b"OSG1", signature(outputs)), (b"DXIL", part)];
    let table = 0x20 + 4 * parts.len();
    let whole = table + parts.iter().map(|(_, bytes)| 8 + bytes.len()).sum::<usize>();
    let mut out = b"DXBC".to_vec();
    out.extend_from_slice(&[0; 16]);
    for word in [1, whole as u32, parts.len() as u32] {
        out.extend_from_slice(&u32::to_le_bytes(word));
    }
    let mut at = table;
    for (_, bytes) in &parts {
        out.extend_from_slice(&(at as u32).to_le_bytes());
        at += 8 + bytes.len();
    }
    for (name, bytes) in &parts {
        out.extend_from_slice(*name);
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

pub(super) mod code {
    pub(in crate::tape::tests) const END: u32 = 0xBF81_0000;
    pub(in crate::tape::tests) const HALF: u32 = 240;
    pub(in crate::tape::tests) const ONE: u32 = 242;
    pub(in crate::tape::tests) const MINUS_TWO: u32 = 245;
    pub(in crate::tape::tests) const MINUS_ONE: u32 = 193;
    pub(in crate::tape::tests) const M0: u32 = 124;
    pub(in crate::tape::tests) const ROOM_FOR_THEM: u32 = 0xBF90_0009;
    const LITERAL: u32 = 255;

    pub(in crate::tape::tests) fn v(register: u32) -> u32 {
        256 + register
    }

    pub(in crate::tape::tests) fn number(n: u32) -> u32 {
        128 + n
    }

    pub(in crate::tape::tests) fn s_mov(to: u32, from: u32) -> Vec<u32> {
        vec![0xBE80_0300 | to << 16 | from]
    }

    pub(in crate::tape::tests) fn s_mov_word(to: u32, word: u32) -> Vec<u32> {
        vec![0xBE80_0300 | to << 16 | LITERAL, word]
    }

    pub(in crate::tape::tests) fn s_or_word(to: u32, from: u32, word: u32) -> Vec<u32> {
        vec![0x8800_0000 | to << 16 | LITERAL << 8 | from, word]
    }

    pub(in crate::tape::tests) fn s_shift_left(to: u32, from: u32, by: u32) -> Vec<u32> {
        vec![0x8F00_0000 | to << 16 | number(by) << 8 | from]
    }

    pub(in crate::tape::tests) fn s_shift_right(to: u32, from: u32, by: u32) -> Vec<u32> {
        vec![0x9000_0000 | to << 16 | number(by) << 8 | from]
    }

    pub(in crate::tape::tests) fn s_or(to: u32, a: u32, b: u32) -> Vec<u32> {
        vec![0x8800_0000 | to << 16 | b << 8 | a]
    }

    pub(in crate::tape::tests) fn s_bits(to: u32, from: u32, first: u32, count: u32) -> Vec<u32> {
        vec![0x9380_0000 | to << 16 | LITERAL << 8 | from, count << 16 | first]
    }

    pub(in crate::tape::tests) fn s_is(a: u32, b: u32) -> Vec<u32> {
        vec![0xBF06_0000 | b << 8 | a]
    }

    pub(in crate::tape::tests) fn s_skip_unless(words: u32) -> Vec<u32> {
        vec![0xBF84_0000 | words]
    }

    pub(in crate::tape::tests) fn s_load4(to: u32, base: u32, offset: u32) -> Vec<u32> {
        vec![0xF408_0000 | to << 6 | base >> 1, 0xFA00_0000 | offset]
    }

    pub(in crate::tape::tests) fn s_load8(to: u32, base: u32, offset: u32) -> Vec<u32> {
        vec![0xF40C_0000 | to << 6 | base >> 1, 0xFA00_0000 | offset]
    }

    pub(in crate::tape::tests) fn s_buffer_load4(to: u32, view: u32, offset: u32) -> Vec<u32> {
        vec![0xF428_0000 | to << 6 | view >> 1, 0xFA00_0000 | offset]
    }

    pub(in crate::tape::tests) fn raw_view(to: u32, address: u32) -> Vec<u32> {
        [s_mov(to, address), s_or_word(to + 1, address + 1, 0x10_0000), s_mov(to + 2, MINUS_ONE), s_mov_word(to + 3, 0x1101_4FAC)]
            .concat()
    }

    fn vop1(op: u32, to: u32, from: u32) -> Vec<u32> {
        vec![0x7E00_0000 | to << 17 | op << 9 | from]
    }

    fn vop2(op: u32, to: u32, a: u32, b: u32) -> Vec<u32> {
        vec![op << 25 | to << 17 | b << 9 | a]
    }

    pub(in crate::tape::tests) fn v_mov(to: u32, from: u32) -> Vec<u32> {
        vop1(1, to, from)
    }

    pub(in crate::tape::tests) fn v_first_lane(to: u32, from: u32) -> Vec<u32> {
        vop1(2, to, v(from))
    }

    pub(in crate::tape::tests) fn v_lane(to: u32) -> Vec<u32> {
        vec![0xD765_0000 | to, number(0) << 9 | MINUS_ONE, 0xD766_0000 | to, v(to) << 9 | MINUS_ONE]
    }

    pub(in crate::tape::tests) fn v_is_below(value: u32, limit: u32) -> Vec<u32> {
        vec![0x7D88_0000 | value << 9 | limit]
    }

    pub(in crate::tape::tests) fn v_where_it_is(to: u32, there: u32, elsewhere: u32) -> Vec<u32> {
        vop2(1, to, elsewhere, there)
    }

    pub(in crate::tape::tests) fn v_to_float(to: u32, from: u32) -> Vec<u32> {
        vop1(6, to, v(from))
    }

    pub(in crate::tape::tests) fn v_to_integer(to: u32, from: u32) -> Vec<u32> {
        vop1(7, to, v(from))
    }

    pub(in crate::tape::tests) fn v_to_half(to: u32, from: u32) -> Vec<u32> {
        vop1(0xa, to, v(from))
    }

    pub(in crate::tape::tests) fn v_from_half(to: u32, from: u32) -> Vec<u32> {
        vop1(0xb, to, v(from))
    }

    pub(in crate::tape::tests) fn v_add(to: u32, a: u32, b: u32) -> Vec<u32> {
        vop2(3, to, a, b)
    }

    pub(in crate::tape::tests) fn v_less(to: u32, a: u32, b: u32) -> Vec<u32> {
        vop2(4, to, a, b)
    }

    pub(in crate::tape::tests) fn v_mul(to: u32, a: u32, b: u32) -> Vec<u32> {
        vop2(8, to, a, b)
    }

    pub(in crate::tape::tests) fn v_add_integer(to: u32, a: u32, b: u32) -> Vec<u32> {
        vop2(0x25, to, a, b)
    }

    pub(in crate::tape::tests) fn v_fract(to: u32, from: u32) -> Vec<u32> {
        vop1(0x20, to, v(from))
    }

    pub(in crate::tape::tests) fn v_only_above(value: u32, least: u32) -> Vec<u32> {
        vec![0x7C22_0000 | value << 9 | least]
    }

    pub(in crate::tape::tests) fn v_shift_left(to: u32, from: u32, by: u32) -> Vec<u32> {
        vop2(0x1a, to, number(by), from)
    }

    pub(in crate::tape::tests) fn v_shift_right(to: u32, from: u32, by: u32) -> Vec<u32> {
        vop2(0x16, to, number(by), from)
    }

    pub(in crate::tape::tests) fn v_times(to: u32, by: f32, from: u32) -> Vec<u32> {
        [vop2(8, to, LITERAL, from), vec![by.to_bits()]].concat()
    }

    pub(in crate::tape::tests) fn buffer_load4(to: u32, view: u32, index: u32) -> Vec<u32> {
        vec![0xE038_2000, 128 << 24 | view >> 2 << 16 | to << 8 | index]
    }

    pub(in crate::tape::tests) fn buffer_store4(from: u32, view: u32, index: u32) -> Vec<u32> {
        vec![0xE078_2000, 128 << 24 | view >> 2 << 16 | from << 8 | index]
    }

    pub(in crate::tape::tests) fn buffer_atomic_add(from: u32, view: u32, index: u32) -> Vec<u32> {
        vec![0xE0C8_2000, 128 << 24 | view >> 2 << 16 | from << 8 | index]
    }

    pub(in crate::tape::tests) fn image_load(to: u32, view: u32, at: u32) -> Vec<u32> {
        vec![0xF000_0F08, view >> 2 << 16 | to << 8 | at]
    }

    pub(in crate::tape::tests) fn image_store(from: u32, view: u32, at: u32) -> Vec<u32> {
        vec![0xF020_0F08, view >> 2 << 16 | from << 8 | at]
    }

    pub(in crate::tape::tests) fn interpolate(to: u32, attribute: u32, channel: u32) -> Vec<u32> {
        let word = |op: u32, from: u32| 0xC800_0000 | to << 18 | op << 16 | attribute << 10 | channel << 8 | from;
        vec![word(0, 0), word(1, 1)]
    }

    pub(in crate::tape::tests) const COLOUR: u32 = 0xF800_180F;
    pub(in crate::tape::tests) const POSITION: u32 = 0xF800_08CF;
    pub(in crate::tape::tests) const PARAMETER: u32 = 0xF800_020F;
    pub(in crate::tape::tests) const TRIANGLE: u32 = 0xF800_0941;

    pub(in crate::tape::tests) fn export(target: u32, from: [u32; 4]) -> Vec<u32> {
        vec![target, from[3] << 24 | from[2] << 16 | from[1] << 8 | from[0]]
    }
}

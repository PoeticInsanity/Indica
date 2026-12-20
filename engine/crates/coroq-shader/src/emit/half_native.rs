// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::bitcode::{Attr, Bin, Cast, Term, V};
use super::shader::{Shader, flags};

pub(super) fn narrow(shader: &mut Shader, block: usize, f: V, toward_zero: bool) -> V {
    let (i32t, f32t) = (shader.t.i32, shader.t.f32);
    let bits_in = shader.m.type_of(f) == i32t;
    if toward_zero {
        let x = if bits_in { shader.m.cast(block, Cast::Bitcast, f, f32t) } else { f };
        return shader.op(block, "legacyF32ToF16", Attr::ReadNone, i32t, 130, &[x]);
    }
    shader.flags |= flags::NATIVE_LOW_PRECISION;
    let half = shader.m.half();
    let word = shader.m.int(16);
    let raw = if bits_in { f } else { shader.m.cast(block, Cast::Bitcast, f, i32t) };
    let magnitude_mask = shader.m.i32(0x7fff_ffff);
    let magnitude = shader.m.bin(block, Bin::And, raw, magnitude_mask);
    let positive = shader.m.cast(block, Cast::Bitcast, magnitude, f32t);
    let rounded = shader.m.cast(block, Cast::FpTrunc, positive, half);
    let bits = shader.m.cast(block, Cast::Bitcast, rounded, word);
    let bits = shader.m.cast(block, Cast::ZExt, bits, i32t);
    let shift = shader.m.i32(16);
    let sign = shader.m.bin(block, Bin::LShr, raw, shift);
    let sign_mask = shader.m.i32(0x8000);
    let sign = shader.m.bin(block, Bin::And, sign, sign_mask);
    shader.m.bin(block, Bin::Or, bits, sign)
}

pub(super) const CASES: &[(u32, u16, u16)] = &[
    (0x00000000, 0x0000, 0x0000),
    (0x00000001, 0x0000, 0x0000),
    (0x007fffff, 0x0000, 0x0000),
    (0x00800000, 0x0000, 0x0000),
    (0x32ffffff, 0x0000, 0x0000),
    (0x33000000, 0x0000, 0x0000),
    (0x33000001, 0x0001, 0x0000),
    (0x337fffff, 0x0001, 0x0000),
    (0x33800000, 0x0001, 0x0001),
    (0x33c00000, 0x0002, 0x0001),
    (0x33c00001, 0x0002, 0x0001),
    (0x387fbfff, 0x03ff, 0x03fe),
    (0x387fc000, 0x03ff, 0x03ff),
    (0x387fdfff, 0x03ff, 0x03ff),
    (0x387fe000, 0x0400, 0x03ff),
    (0x387fffff, 0x0400, 0x03ff),
    (0x38800000, 0x0400, 0x0400),
    (0x38801000, 0x0400, 0x0400),
    (0x3f800fff, 0x3c00, 0x3c00),
    (0x3f801000, 0x3c00, 0x3c00),
    (0x3f801001, 0x3c01, 0x3c00),
    (0x3f802000, 0x3c01, 0x3c01),
    (0x3f803000, 0x3c02, 0x3c01),
    (0x477fdfff, 0x7bff, 0x7bfe),
    (0x477fe000, 0x7bff, 0x7bff),
    (0x477fefff, 0x7bff, 0x7bff),
    (0x477ff000, 0x7c00, 0x7bff),
    (0x477fffff, 0x7c00, 0x7bff),
    (0x47800000, 0x7c00, 0x7bff),
    (0x7f7fffff, 0x7c00, 0x7bff),
    (0x7f800000, 0x7c00, 0x7c00),
    (0x7f800001, 0x7e00, 0x7e00),
    (0x7f802001, 0x7e01, 0x7e01),
    (0x7fa02001, 0x7f01, 0x7f01),
    (0x7fc00000, 0x7e00, 0x7e00),
    (0x7fc02000, 0x7e01, 0x7e01),
    (0x7fffffff, 0x7fff, 0x7fff),
];

const ROUND_TRIPS: &[(u32, u32)] = &[
    (0x767c, 0x3c01_3bfd),
    (0x8de0, 0x3bff_3bff),
    (0x0001, 0x7c00_1bff),
    (0x7bff, 0x3bff_3bff),
    (0xfbff, 0x3bff_3bff),
    (0x3555, 0x3c00_3bff),
    (0xb555, 0x3c00_3bff),
    (0x3c00, 0x3c00_3c00),
];

pub fn probe() -> (Vec<u8>, Vec<[u32; 2]>) {
    let mut shader = Shader::new(false);
    shader.threads = Some([1, 1, 1]);
    let c = shader.entry;
    let (i32t, f32t, void) = (shader.t.i32, shader.t.f32, shader.t.void);
    let mut inputs = Vec::with_capacity(2 * CASES.len());
    let mut round_trips = Vec::with_capacity(2 * CASES.len());
    let mut expected = Vec::with_capacity(2 * CASES.len());
    for &(bits, nearest, trunc) in CASES {
        for sign in [0u32, 0x8000_0000] {
            inputs.push(shader.m.i32(bits | sign));
            let (x, product) = ROUND_TRIPS[expected.len() % ROUND_TRIPS.len()];
            round_trips.push(shader.m.i32(x));
            let converted = ((u32::from(nearest) << 16) | u32::from(trunc)) | sign | (sign >> 16);
            expected.push([converted, product]);
        }
    }
    let table = shader.m.array(inputs.len() as u32, i32t);
    let data = shader.m.aggregate(table, &inputs);
    let sources = shader.m.constant_global("source_bits", data);
    let data = shader.m.aggregate(table, &round_trips);
    let trips = shader.m.constant_global("round_trip_inputs", data);

    let zero = shader.m.i32(0);
    let lane = shader.op(c, "threadId.i32", Attr::ReadNone, i32t, 93, &[zero]);
    let at = shader.m.element(c, sources, lane);
    let bits = shader.m.load(c, at);
    let f = shader.m.cast(c, Cast::Bitcast, bits, f32t);
    let nearest = narrow(&mut shader, c, f, false);
    let trunc = narrow(&mut shader, c, f, true);
    let sixteen = shader.m.i32(16);
    let nearest = shader.m.bin(c, Bin::Shl, nearest, sixteen);
    let converted = shader.m.bin(c, Bin::Or, nearest, trunc);

    let at = shader.m.element(c, trips, lane);
    let x = shader.m.load(c, at);
    let x = shader.op(c, "legacyF16ToF32", Attr::ReadNone, f32t, 131, &[x]);
    let one = shader.m.f32(1.0_f32.to_bits());
    let reciprocal = shader.m.bin(c, Bin::SDiv, one, x);
    let mut round_trip = |toward_zero| {
        let h = narrow(&mut shader, c, reciprocal, toward_zero);
        let widened = shader.op(c, "legacyF16ToF32", Attr::ReadNone, f32t, 131, &[h]);
        let product = shader.m.bin(c, Bin::Mul, x, widened);
        narrow(&mut shader, c, product, toward_zero)
    };
    let nearest = round_trip(false);
    let trunc = round_trip(true);
    let nearest = shader.m.bin(c, Bin::Shl, nearest, sixteen);
    let product = shader.m.bin(c, Bin::Or, nearest, trunc);

    let target = shader.root_uav_handle(0);
    let three = shader.m.i32(3);
    let offset = shader.m.bin(c, Bin::Shl, lane, three);
    let undef = shader.m.undef(i32t);
    let (mask, align) = (shader.m.i8(3), shader.m.i32(4));
    shader.op(
        c,
        "rawBufferStore.i32",
        Attr::NoUnwind,
        void,
        140,
        &[target, offset, undef, converted, product, undef, undef, mask, align],
    );
    shader.m.terminate(c, Term::Ret);
    (shader.finish(), expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Container, FourCC};

    const NATIVE_LOW_PRECISION_FEATURE: u64 = 0x4_0000;

    fn features(dxil: &[u8]) -> u64 {
        let c = Container::parse(dxil).unwrap();
        let data = c.part(FourCC::SFI0).unwrap().data;
        u64::from_le_bytes(data.try_into().unwrap())
    }

    #[test]
    fn the_probe_declares_native_low_precision() {
        let (dxil, expected) = probe();
        assert_eq!(expected.len(), 2 * CASES.len());
        assert_ne!(features(&dxil) & NATIVE_LOW_PRECISION_FEATURE, 0);
        if let Ok(mut v) = super::super::validator::Validator::load(
            super::super::validator::Validator::default_path().as_deref(),
        ) {
            v.validate(&mut dxil.clone()).unwrap();
        }
    }

    #[test]
    fn a_dropped_native_half_leaves_no_feature() {
        if super::super::shader_opt() & super::super::bitcode::opt::DEAD == 0 {
            return;
        }
        let mut s = Shader::new(false);
        s.threads = Some([1, 1, 1]);
        let c = s.entry;
        let (i32t, f32t) = (s.t.i32, s.t.f32);
        let zero = s.m.i32(0);
        let id = s.op(c, "threadId.i32", Attr::ReadNone, i32t, 93, &[zero]);
        let f = s.m.cast(c, Cast::Bitcast, id, f32t);
        narrow(&mut s, c, f, false);
        s.m.terminate(c, Term::Ret);
        assert_eq!(features(&s.finish()) & NATIVE_LOW_PRECISION_FEATURE, 0);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::scalar_memory::RawOrder;
use super::super::{Lower, Why};
use crate::emit::bitcode::{Attr, Bin, Cast, V, pred};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Numeric {
    Unorm,
    Snorm,
    Uscaled,
    Sscaled,
    Uint,
    Sint,
    Float,
}

use Numeric::{Float, Sint, Snorm, Sscaled, Uint, Unorm, Uscaled};

const WITHOUT_FLOAT: &[Numeric] = &[Unorm, Snorm, Uscaled, Sscaled, Uint, Sint];
const EVERY_NUMERIC: &[Numeric] = &[Unorm, Snorm, Uscaled, Sscaled, Uint, Sint, Float];
const WHOLE_DWORDS: &[Numeric] = &[Uint, Sint, Float];

struct Family {
    widths: [u32; 4],
    channels: usize,
    numerics: &'static [Numeric],
}

const fn family(name: &str, numerics: &'static [Numeric]) -> Family {
    let name = name.as_bytes();
    let mut named = [0; 4];
    let mut channels = 0;
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'_' {
            channels += 1;
        } else {
            named[channels] = named[channels] * 10 + (name[i] - b'0') as u32;
        }
        i += 1;
    }
    channels += 1;
    let mut widths = [0; 4];
    let mut k = 0;
    while k < channels {
        widths[k] = named[channels - 1 - k];
        k += 1;
    }
    Family {
        widths,
        channels,
        numerics,
    }
}

static FAMILIES: [Family; 14] = [
    family("8", WITHOUT_FLOAT),
    family("16", EVERY_NUMERIC),
    family("8_8", WITHOUT_FLOAT),
    family("32", WHOLE_DWORDS),
    family("16_16", EVERY_NUMERIC),
    family("10_11_11", EVERY_NUMERIC),
    family("11_11_10", EVERY_NUMERIC),
    family("10_10_10_2", WITHOUT_FLOAT),
    family("2_10_10_10", WITHOUT_FLOAT),
    family("8_8_8_8", WITHOUT_FLOAT),
    family("32_32", WHOLE_DWORDS),
    family("16_16_16_16", EVERY_NUMERIC),
    family("32_32_32", WHOLE_DWORDS),
    family("32_32_32_32", WHOLE_DWORDS),
];

pub(super) fn buffer_format(code: u8) -> Option<(&'static [u32], Numeric)> {
    let mut rest = usize::from(code).checked_sub(1)?;
    for f in &FAMILIES {
        match f.numerics.get(rest) {
            Some(&numeric) => return Some((&f.widths[..f.channels], numeric)),
            None => rest -= f.numerics.len(),
        }
    }
    None
}

pub(super) const HALF_MANTISSA: u32 = 10;

pub(super) fn float_mantissa(width: u32) -> u32 {
    debug_assert!(
        matches!(width, 10 | 11 | 16),
        "a float channel of {width} bits"
    );
    match width {
        16 => HALF_MANTISSA,
        unsigned => unsigned - 5,
    }
}

impl Lower<'_> {
    pub(super) fn decode_buffer_format(
        &mut self,
        h: V,
        byte: V,
        format: u8,
        channels: u32,
    ) -> Result<Vec<V>, Why> {
        let (widths, numeric) = buffer_format(format).ok_or("a buffer format")?;
        let total: u32 = widths.iter().sum();
        let i32t = self.s.t.i32;
        let undef = self.s.m.undef(i32t);
        let align = self.s.m.i32(4);
        let words = if total < 32 {
            let word = self.buffer_word_at_byte(byte, |l, at| {
                Ok(l.raw_view_dword(h, at, RawOrder::MaskFirst))
            })?;
            vec![word]
        } else {
            let count = total / 32;
            let mask = self.s.m.i8((1 << count) - 1);
            let c = self.cur;
            let res_ret = self.s.t.res_ret;
            let args = [h, byte, undef, mask, align];
            let line = self
                .s
                .op(c, "rawBufferLoad.f32", Attr::ReadOnly, res_ret, 139, &args);
            let mut words = Vec::with_capacity(count as usize);
            for j in 0..count {
                let word = self.s.m.extract(c, line, j);
                words.push(self.as_int(word));
            }
            words
        };
        let c = self.cur;
        let mut values = Vec::with_capacity(4);
        let mut bit = 0;
        for &width in widths {
            let word = words[(bit / 32) as usize];
            let field = if width == 32 {
                word
            } else {
                let at = self.s.m.i32(bit % 32);
                let moved = self.s.m.bin(c, Bin::LShr, word, at);
                let ones = self.s.m.i32((1 << width) - 1);
                self.s.m.bin(c, Bin::And, moved, ones)
            };
            values.push(self.format_channel_value(field, width, numeric));
            bit += width;
        }
        for k in values.len() as u32..channels {
            let fill = match (k, numeric) {
                (3, Uint | Sint) => 1,
                (3, _) => 1.0f32.to_bits(),
                _ => 0,
            };
            values.push(self.s.m.i32(fill));
        }
        values.truncate(channels as usize);
        Ok(values)
    }

    fn format_channel_value(&mut self, field: V, width: u32, numeric: Numeric) -> V {
        let c = self.cur;
        let f32t = self.s.t.f32;
        match numeric {
            Uint => field,
            Float if width == 32 => field,
            Sint => self.sign_extend_field(field, width),
            Uscaled => {
                let f = self.s.m.cast(c, Cast::UiToFp, field, f32t);
                self.as_int(f)
            }
            Sscaled => {
                let signed = self.sign_extend_field(field, width);
                let f = self.s.m.cast(c, Cast::SiToFp, signed, f32t);
                self.as_int(f)
            }
            Unorm => {
                let top = (1u64 << width) - 1;
                let f = self.s.m.cast(c, Cast::UiToFp, field, f32t);
                let q = if width <= 16 {
                    self.norm_quotient_f32(f, width)
                } else {
                    let most = self.s.m.f32((top as f32).to_bits());
                    self.s.m.bin(c, Bin::SDiv, f, most)
                };
                let (high, one) = (self.s.m.i32(top as u32), self.s.m.f32(1.0f32.to_bits()));
                let at_top = self.s.m.cmp(c, pred::EQ, field, high);
                let q = self.s.m.select(c, at_top, one, q);
                self.as_int(q)
            }
            Snorm => {
                let signed = self.sign_extend_field(field, width);
                let top = (1u32 << (width - 1)) - 1;
                let f = self.s.m.cast(c, Cast::SiToFp, signed, f32t);
                let q = if width <= 17 {
                    self.norm_quotient_f32(f, width - 1)
                } else {
                    let most = self.s.m.f32((top as f32).to_bits());
                    self.s.m.bin(c, Bin::SDiv, f, most)
                };
                let (high, one) = (self.s.m.i32(top), self.s.m.f32(1.0f32.to_bits()));
                let at_top = self.s.m.cmp(c, pred::SGE, signed, high);
                let q = self.s.m.select(c, at_top, one, q);
                let low = self.s.m.i32(top.wrapping_neg());
                let minus_one = self.s.m.f32((-1.0f32).to_bits());
                let at_bottom = self.s.m.cmp(c, pred::SLE, signed, low);
                let q = self.s.m.select(c, at_bottom, minus_one, q);
                self.as_int(q)
            }
            Float => {
                let shift = HALF_MANTISSA - float_mantissa(width);
                let half = if shift == 0 {
                    field
                } else {
                    let shift = self.s.m.i32(shift);
                    self.s.m.bin(c, Bin::Shl, field, shift)
                };
                self.widened_half_bits(half)
            }
        }
    }

    fn norm_quotient_f32(&mut self, fa: V, w: u32) -> V {
        if w <= 1 {
            return fa;
        }
        let c = self.cur;
        let (hi_bits, lo_bits) = norm_quotient_consts(w);
        let hi = self.s.m.f32(hi_bits);
        let lo = self.s.m.f32(lo_bits);
        let corr = self.s.m.bin(c, Bin::Mul, fa, lo);
        self.fmad(fa, hi, corr)
    }

    fn sign_extend_field(&mut self, field: V, width: u32) -> V {
        if width == 32 {
            return field;
        }
        let c = self.cur;
        let rest = self.s.m.i32(32 - width);
        let up = self.s.m.bin(c, Bin::Shl, field, rest);
        self.s.m.bin(c, Bin::AShr, up, rest)
    }
}

fn norm_quotient_consts(w: u32) -> (u32, u32) {
    debug_assert!((2..=16).contains(&w));
    let d = (1u64 << w) - 1;
    let inv = 1.0_f64 / (d as f64);
    let hi_bits = (inv as f32).to_bits() & !((1u32 << w) - 1);
    let hi_f = f32::from_bits(hi_bits);
    let lo_f = (inv - f64::from(hi_f)) as f32;
    (hi_bits, lo_f.to_bits())
}

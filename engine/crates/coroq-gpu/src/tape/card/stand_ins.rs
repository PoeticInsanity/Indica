// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::Part;
use crate::device::primitive::{decode_half, encode_half};

const RGBA8: u32 = 28;
const BGRA4: u32 = 115;
const BGR5A1: u32 = 86;
const RGB9E5: u32 = 67;
const RGBA16F: u32 = 10;

type Fields = [(u32, u32); 4];

const FOURS: Fields = [(8, 4), (4, 4), (0, 4), (12, 4)];
const FIVES: Fields = [(10, 5), (5, 5), (0, 5), (15, 1)];

const fn rounded(value: u32, most: u32, goal: u32) -> u32 {
    (value * goal * 2 + most) / (most * 2)
}

fn packed(texel: [u8; 4], fields: Fields) -> [u8; 2] {
    let parts = texel.into_iter().zip(fields);
    let word = parts.fold(0, |word, (value, (at, bits))| word | rounded(value.into(), 255, (1 << bits) - 1) << at);
    (word as u16).to_le_bytes()
}

fn unpacked(texel: [u8; 2], fields: Fields) -> [u8; 4] {
    let word = u32::from(u16::from_le_bytes(texel));
    fields.map(|(at, bits)| {
        let most = (1 << bits) - 1;
        rounded(word >> at & most, most, 255) as u8
    })
}

const MANTISSA: i32 = 9;
const BIAS: i32 = 15;
const HIGHEST: f32 = 65408.0;

fn shared(texel: [u8; 8]) -> [u8; 4] {
    let part = |n: usize| decode_half(u16::from_le_bytes([texel[n * 2], texel[n * 2 + 1]])).max(0.0).min(HIGHEST);
    let parts = [part(0), part(1), part(2)];
    let most = parts.into_iter().fold(0.0, f32::max);
    let steps = |exponent: i32| 2f32.powi(exponent - BIAS - MANTISSA);
    let mut exponent = ((most.to_bits() >> 23) as i32 - 127).max(-BIAS - 1) + 1 + BIAS;
    if (most / steps(exponent)).round() >= f32::from(1u16 << MANTISSA) {
        exponent += 1;
    }
    let [r, g, b] = parts.map(|part| (part / steps(exponent)).round() as u32);
    (r | g << 9 | b << 18 | (exponent as u32) << 27).to_le_bytes()
}

fn spread(texel: [u8; 4]) -> [u8; 8] {
    let word = u32::from_le_bytes(texel);
    let step = 2f32.powi((word >> 27) as i32 - BIAS - MANTISSA);
    let part = |at: u32| encode_half((word >> at & 511) as f32 * step).to_le_bytes();
    let ([r0, r1], [g0, g1], [b0, b1], [a0, a1]) = (part(0), part(9), part(18), encode_half(1.0).to_le_bytes());
    [r0, r1, g0, g1, b0, b1, a0, a1]
}

fn each<const FROM: usize, const TO: usize>(data: &[u8], turn: impl Fn([u8; FROM]) -> [u8; TO]) -> Vec<u8> {
    data.as_chunks::<FROM>().0.iter().flat_map(|&texel| turn(texel)).collect()
}

pub(in crate::tape) fn turned(formats: [u32; 2], data: &[u8]) -> Option<Vec<u8>> {
    Some(match formats {
        [RGBA8, BGRA4] => each(data, |texel| packed(texel, FOURS)),
        [BGRA4, RGBA8] => each(data, |texel| unpacked(texel, FOURS)),
        [RGBA8, BGR5A1] => each(data, |texel| packed(texel, FIVES)),
        [BGR5A1, RGBA8] => each(data, |texel| unpacked(texel, FIVES)),
        [RGBA16F, RGB9E5] => each(data, shared),
        [RGB9E5, RGBA16F] => each(data, spread),
        _ => return None,
    })
}

pub(in crate::tape) fn as_held(then: Vec<u8>, now: &Part) -> Vec<u8> {
    let turned = Part::read(&then).and_then(|(part, data)| Some((part, turned([part.format, now.format], data)?)));
    turned.map_or(then, |(part, data)| Part { format: now.format, row: now.row, ..part }.written(&data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::textures::resource::STAND_INS;

    #[test]
    fn every_format_another_stands_in_for_is_turned_both_ways() {
        for (own, stand_in) in STAND_INS {
            assert!(turned([own, stand_in], &[]).is_some() && turned([stand_in, own], &[]).is_some());
            assert_eq!(turned([own, own], &[]), None);
        }
    }

    #[test]
    fn what_a_narrow_format_holds_comes_back_whole_from_its_stand_in() {
        let all: Vec<u8> = (0..=u16::MAX).flat_map(u16::to_le_bytes).collect();
        for narrow in [BGRA4, BGR5A1] {
            let wide = turned([narrow, RGBA8], &all).unwrap();
            assert_eq!(turned([RGBA8, narrow], &wide).unwrap(), all);
        }
        assert_eq!(turned([BGRA4, RGBA8], &0x1f80u16.to_le_bytes()).unwrap(), [255, 136, 0, 17]);
        assert_eq!(turned([BGR5A1, RGBA8], &0xfc01u16.to_le_bytes()).unwrap(), [255, 0, 8, 255]);
        assert_eq!(turned([RGBA8, BGRA4], &[8, 9, 247, 246]).unwrap(), 0xe01fu16.to_le_bytes());
    }

    #[test]
    fn a_content_is_compared_in_the_format_the_card_holds() {
        let part = |format: u32, row: u32| Part { class: 1, sub: 0, layout: 7, format, size: [1; 3], row, rows: 1, owner: 0 };
        let (then, now) = (part(RGBA8, 4).written(&[255, 136, 0, 17]), part(BGRA4, 2));
        assert_eq!(as_held(then.clone(), &now), now.written(&0x1f80u16.to_le_bytes()));
        assert_eq!(as_held(then.clone(), &part(RGBA8, 4)), then);
    }

    #[test]
    fn a_shared_exponent_comes_back_whole_from_its_stand_in() {
        let parts = |r: f32, g: f32, b: f32| [r, g, b, 1.0].into_iter().flat_map(|v| encode_half(v).to_le_bytes()).collect::<Vec<u8>>();
        for texel in [[0.0; 3], [1.0, 0.5, 0.25], [65408.0, 128.0, 0.0], [0.001_953_125; 3], [2f32.powi(-24), 0.0, 0.0]] {
            let [r, g, b] = texel;
            let wide = parts(r, g, b);
            let own = turned([RGBA16F, RGB9E5], &wide).unwrap();
            assert_eq!(turned([RGB9E5, RGBA16F], &own).unwrap(), wide, "{texel:?}");
        }
        let turned_up = turned([RGBA16F, RGB9E5], &parts(0.999_511_7, f32::NAN, -4.0)).unwrap();
        assert_eq!(turned([RGB9E5, RGBA16F], &turned_up).unwrap(), parts(1.0, 0.0, 0.0));
    }
}

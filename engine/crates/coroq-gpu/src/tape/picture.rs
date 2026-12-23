// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::card::{Part, stand_ins};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Difference {
    pub pixels: u64,
    pub different: u64,
    pub most: u32,
}

const NEAR: u8 = 2;
const BLOCK: usize = 16;
const BLOCK_APART: f64 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Likeness {
    pub near: f64,
    pub apart: f64,
    pub blocks: usize,
    pub blocks_apart: usize,
    pub worst: f64,
    pub worst_at: [usize; 2],
}

impl std::fmt::Display for Likeness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Likeness { near, apart, blocks, blocks_apart, worst, worst_at: [x, y] } = self;
        write!(
            f,
            "{:.2} % of the pixels within {NEAR} of 255, {apart:.2} apart on average; {blocks_apart} of {blocks} blocks of \
             {BLOCK} pixels apart by {BLOCK_APART} or more, the most {worst:.1} at {x},{y}",
            near * 100.0
        )
    }
}

#[derive(Clone)]
pub struct Picture {
    part: Part,
    data: Vec<u8>,
}

fn small(bits: u32, fraction: u32) -> f32 {
    let (exponent, whole) = ((bits >> fraction & 31) as i32, (1u32 << fraction) as f32);
    let part = (bits & ((1 << fraction) - 1)) as f32 / whole;
    match exponent {
        0 => part * 2f32.powi(-14),
        31 if part == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + part) * 2f32.powi(exponent - 15),
    }
}

fn half(bits: u16) -> f32 {
    let size = small(u32::from(bits & 0x7fff), 10);
    if bits >> 15 != 0 { -size } else { size }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Far {
    pub(super) texels: u64,
    pub(super) far: u64,
    pub(super) lost: u64,
}

impl Far {
    pub(super) fn share(&self) -> f64 {
        self.far as f64 / self.texels.max(1) as f64
    }

    pub(super) fn and(&self, other: Far) -> Far {
        Far { texels: self.texels + other.texels, far: self.far + other.far, lost: self.lost + other.lost }
    }
}

struct Numbers {
    of: [f32; 4],
    channels: usize,
    loose: [f32; 2],
}

const WHOLE: [f32; 2] = [0.02, 1e-6];
const SMALL: [f32; 2] = [0.06, 1e-3];
const SHARE: [f32; 2] = [0.0, 2.5 / 255.0];

fn numbers(format: u32, texel: &[u8]) -> Option<Numbers> {
    fn all(numbers: impl Iterator<Item = f32>, loose: [f32; 2]) -> Option<Numbers> {
        let (mut of, mut channels) = ([0.0; 4], 0);
        for (of, number) in of.iter_mut().zip(numbers) {
            *of = number;
            channels += 1;
        }
        Some(Numbers { of, channels, loose })
    }
    let halves = || texel.as_chunks::<2>().0.iter().map(|bytes| u16::from_le_bytes(*bytes));
    let packed = |parts: fn(u32) -> [f32; 3], loose| all(parts(u32::from_le_bytes(*texel.first_chunk()?)).into_iter(), loose);
    match format {
        1 | 2 | 5 | 6 | 15 | 16 | 19..=21 | 39..=41 => {
            all(texel.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)), WHOLE)
        }
        9 | 10 | 33 | 34 | 53 | 54 => all(halves().map(half), SMALL),
        11 | 35 | 55 | 56 => all(halves().map(|word| f32::from(word) / 65535.0), SHARE),
        13 | 37 | 58 => all(halves().map(|word| f32::from(word as i16) / 32767.0), SHARE),
        23 | 24 => packed(|bits| [0, 10, 20].map(|at| (bits >> at & 1023) as f32 / 1023.0), SHARE),
        26 => packed(|bits| [small(bits & 2047, 6), small(bits >> 11 & 2047, 6), small(bits >> 22, 5)], SMALL),
        27..=29 | 48 | 49 | 60 | 61 | 65 => all(texel.iter().map(|&byte| f32::from(byte) / 255.0), SHARE),
        31 | 51 | 63 => all(texel.iter().map(|&byte| f32::from(byte as i8) / 127.0), SHARE),
        87..=93 => all([2, 1, 0, 3].into_iter().filter_map(|at| texel.get(at)).map(|&byte| f32::from(byte) / 255.0), SHARE),
        67 | 86 | 115 => {
            let (wide, loose) = match format {
                67 => (10, SMALL),
                86 => (28, [0.0, 1.5 / 31.0]),
                _ => (28, [0.0, 1.5 / 15.0]),
            };
            Some(Numbers { loose, ..numbers(wide, &stand_ins::turned([format, wide], texel)?)? })
        }
        _ => None,
    }
}

fn near([then, now]: [f32; 2], [part, whole]: [f32; 2]) -> bool {
    let numbers = then.is_finite() && now.is_finite();
    then == now || then.is_nan() && now.is_nan() || numbers && (then - now).abs() <= part * then.abs().max(now.abs()) + whole
}

fn colour(format: u32, texel: &[u8]) -> [u8; 3] {
    let word = |at: usize| u16::from_le_bytes([texel[at], texel[at + 1]]);
    match (format, texel.len()) {
        (87..=93, 4) => [texel[2], texel[1], texel[0]],
        (23..=25, 4) => {
            let bits = u32::from_le_bytes([texel[0], texel[1], texel[2], texel[3]]);
            [0, 10, 20].map(|at| (bits >> (at + 2)) as u8)
        }
        (9..=10, 8) => [0, 2, 4].map(|at| (half(word(at)).clamp(0.0, 1.0) * 255.0 + 0.5) as u8),
        (_, 3..) => [texel[0], texel[1], texel[2]],
        _ => [texel.first().copied().unwrap_or(0); 3],
    }
}

impl Picture {
    pub(super) fn read(bytes: &[u8]) -> Option<Picture> {
        let (part, data) = Part::read(bytes)?;
        (part.size[0] > 0 && part.row >= part.size[0]).then(|| Picture { part, data: data.to_vec() })
    }

    pub fn from_file(path: &std::path::Path) -> std::io::Result<Option<Picture>> {
        let bytes = std::fs::read(path)?;
        let Some((len, packed)) = bytes.split_first_chunk::<8>() else { return Ok(None) };
        let mut whole = vec![0; u64::from_le_bytes(*len) as usize];
        let (_, code) = zlib_rs::decompress_slice(&mut whole, packed, zlib_rs::InflateConfig::default());
        Ok(Picture::read(&whole).filter(|_| code == zlib_rs::ReturnCode::Ok))
    }

    pub fn to_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        let whole = self.part.written(&self.data);
        let mut packed = vec![0; zlib_rs::compress_bound(whole.len())];
        let (packed, _) = zlib_rs::compress_slice(&mut packed, &whole, zlib_rs::DeflateConfig::new(1));
        std::fs::write(path, [&(whole.len() as u64).to_le_bytes()[..], packed].concat())
    }

    fn texel(&self) -> usize {
        (self.part.row / self.part.size[0]) as usize
    }

    fn alike(&self, other: &Picture) -> bool {
        let shape = |part: &Part| (part.size, part.row, part.format);
        shape(&self.part) == shape(&other.part)
    }

    fn pixels(&self) -> u64 {
        u64::from(self.part.size[0]) * u64::from(self.part.size[1])
    }

    pub fn against(&self, other: Option<&Picture>) -> Difference {
        let mut found = Difference { pixels: self.pixels(), ..Default::default() };
        let Some(other) = other.filter(|other| self.alike(other)) else {
            return Difference { different: found.pixels, most: u32::MAX, ..found };
        };
        for (a, b) in self.data.chunks_exact(self.texel()).zip(other.data.chunks_exact(self.texel())) {
            if a != b {
                found.different += 1;
                let most = colour(self.part.format, a).into_iter().zip(colour(self.part.format, b)).map(|(a, b)| a.abs_diff(b)).max();
                found.most = found.most.max(most.map_or(0, u32::from));
            }
        }
        found
    }

    pub(super) fn far(&self, other: &Picture) -> Option<Far> {
        let (step, format) = (self.texel(), self.part.format);
        let mut found = self.alike(other).then(Far::default)?;
        for (then, now) in self.data.chunks_exact(step).zip(other.data.chunks_exact(step)) {
            found.texels += 1;
            if then == now {
                continue;
            }
            let Some((then, now)) = numbers(format, then).zip(numbers(format, now)) else {
                found.far += 1;
                continue;
            };
            let finite = |numbers: &Numbers| numbers.of.iter().all(|number| number.is_finite());
            found.far += u64::from(!then.of.into_iter().zip(now.of).all(|(a, b)| near([a, b], then.loose)));
            found.lost += u64::from(finite(&then) && !finite(&now));
        }
        Some(found)
    }

    fn range(&self) -> [f32; 2] {
        const LOOKED_AT: usize = 1 << 16;
        let step = self.texel();
        let every = (self.data.len() / step / LOOKED_AT).max(1);
        let known = self.data.chunks_exact(step).step_by(every).filter_map(|texel| numbers(self.part.format, texel));
        let mut known: Vec<f32> = known.flat_map(|found| found.of.into_iter().take(found.channels.min(3))).filter(|n| n.is_finite()).collect();
        known.sort_unstable_by(f32::total_cmp);
        let at = |part: usize| known.get(known.len().saturating_sub(1) * part / 100).copied().unwrap_or_default();
        [at(1), at(99)]
    }

    pub(super) fn beside_png(&self, other: &Picture) -> Option<Vec<u8>> {
        const MOST: usize = 640;
        const LOST: [u8; 3] = [255, 0, 255];
        let [width, height, _] = self.part.size.map(|size| size as usize);
        let (texel, every) = (self.texel(), width.max(height).div_ceil(MOST));
        let whole = self.data.len() >= width * height * texel;
        let [low, high] = (whole && self.alike(other)).then(|| self.range())?;
        let seen = |texel: &[u8]| match numbers(self.part.format, texel) {
            Some(found) if found.of.iter().any(|number| number.is_nan()) => LOST,
            Some(found) => {
                let of = found.of.map(|number| ((number - low) / (high - low).max(f32::MIN_POSITIVE) * 255.0) as u8);
                if found.channels == 1 { [of[0]; 3] } else { [of[0], of[1], of[2]] }
            }
            None => colour(self.part.format, texel),
        };
        let (across, down) = (width.div_ceil(every), height.div_ceil(every));
        let mut rows = Vec::with_capacity((across * 6 + 1) * down);
        for y in (0..height).step_by(every) {
            rows.push(0);
            for data in [&self.data, &other.data] {
                rows.extend((0..width).step_by(every).flat_map(|x| seen(&data[(y * width + x) * texel..][..texel])));
            }
        }
        Some(crate::diag::capture::png(across as u32 * 2, down as u32, &rows))
    }

    pub fn likeness(&self, other: &Picture) -> Option<Likeness> {
        if !self.alike(other) {
            return None;
        }
        let (width, height) = (self.part.size[0] as usize, self.part.size[1] as usize);
        let across = width.div_ceil(BLOCK);
        let mut blocks = vec![(0u64, 0u32); across * height.div_ceil(BLOCK)];
        let (mut near, mut sum) = (0u64, 0u64);
        let texels = self.data.chunks_exact(self.texel()).zip(other.data.chunks_exact(self.texel()));
        for (n, (a, b)) in texels.enumerate() {
            let [a, b] = [a, b].map(|texel| colour(self.part.format, texel));
            let gap = a.into_iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0);
            near += u64::from(gap <= NEAR);
            sum += u64::from(gap);
            let block = &mut blocks[n / width / BLOCK * across + n % width / BLOCK];
            *block = (block.0 + u64::from(gap), block.1 + 1);
        }
        let mut found = Likeness { blocks: blocks.len(), ..Likeness::default() };
        for (n, (gap, pixels)) in blocks.into_iter().enumerate() {
            let apart = gap as f64 / f64::from(pixels.max(1));
            found.blocks_apart += usize::from(apart >= BLOCK_APART);
            if apart > found.worst {
                (found.worst, found.worst_at) = (apart, [n % across * BLOCK, n / across * BLOCK]);
            }
        }
        let pixels = (width * height) as f64;
        (found.near, found.apart) = (near as f64 / pixels, sum as f64 / pixels);
        Some(found)
    }

    fn drawn(&self, colour: impl Fn(usize, &[u8]) -> [u8; 3]) -> Vec<u8> {
        let [width, height, _] = self.part.size;
        let mut rows = Vec::with_capacity((width as usize * 3 + 1) * height as usize);
        for (n, texel) in self.data.chunks_exact(self.texel()).enumerate() {
            if n.is_multiple_of(width as usize) {
                rows.push(0);
            }
            rows.extend(colour(n, texel));
        }
        crate::diag::capture::png(width, height, &rows)
    }

    pub fn png(&self) -> Vec<u8> {
        self.drawn(|_, texel| colour(self.part.format, texel))
    }

    pub fn difference_png(&self, other: &Picture) -> Option<Vec<u8>> {
        const GAIN: u8 = 8;
        let (step, format) = (self.texel(), self.part.format);
        self.alike(other).then(|| {
            self.drawn(|n, texel| {
                let (a, b) = (colour(format, texel), colour(format, &other.data[n * step..][..step]));
                let gap: [u8; 3] = std::array::from_fn(|at| a[at].abs_diff(b[at]).saturating_mul(GAIN));
                if gap == [0; 3] && texel != &other.data[n * step..][..step] { [1; 3] } else { gap }
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(format: u32, texels: &[[u8; 4]]) -> Picture {
        let part = Part {
            class: 1,
            sub: 0,
            layout: 0,
            format,
            size: [texels.len() as u32 / 2, 2, 1],
            row: texels.len() as u32 * 2,
            rows: 2,
            owner: 0,
        };
        Picture { part, data: texels.concat() }
    }

    #[test]
    fn pictures_are_told_apart_to_the_bit() {
        let a = picture(28, &[[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12], [13, 14, 15, 16]]);
        let mut b = a.clone();
        assert_eq!(a.against(Some(&b)), Difference { pixels: 4, different: 0, most: 0 });
        b.data[5] = 9;
        b.data[15] = 0;
        assert_eq!(a.against(Some(&b)), Difference { pixels: 4, different: 2, most: 3 });
        assert_eq!(a.against(None).different, 4);
        assert_eq!(a.against(Some(&picture(87, &[[0; 4]; 4]))).most, u32::MAX);
        assert!(a.difference_png(&b).is_some_and(|png| png.starts_with(b"\x89PNG")));
        let path = std::env::temp_dir().join(format!("coroq-picture-{}", std::process::id()));
        a.to_file(&path).expect("written");
        let again = Picture::from_file(&path).expect("read").expect("a picture");
        std::fs::remove_file(&path).expect("taken away");
        assert_eq!(a.against(Some(&again)).different, 0);
    }

    #[test]
    fn a_texture_of_another_card_is_far_only_where_its_numbers_are() {
        let of = |format: u32, texels: [u32; 4]| picture(format, &texels.map(u32::to_le_bytes));
        let far = |format: u32, then: [u32; 4], now: [u32; 4]| of(format, then).far(&of(format, now)).expect("the same shape");
        let bits = |numbers: [f32; 4]| numbers.map(f32::to_bits);
        let told = far(41, bits([1.0, 2.0, 3.0, 0.0]), bits([1.01, 2.5, f32::NAN, 0.0]));
        assert_eq!((told, told.share()), (Far { texels: 4, far: 2, lost: 1 }, 0.5));
        assert_eq!(told.and(told), Far { texels: 8, far: 4, lost: 2 });
        assert_eq!(far(41, bits([f32::INFINITY; 4]), bits([f32::INFINITY, 1.0, f32::NAN, f32::MAX])).far, 3);
        assert_eq!(far(42, [1, 2, 3, 4], [1, 2, 3, 5]).far, 1);
        assert_eq!(far(28, [0x0101_0101; 4], [0x0101_0101, 0x0303_0303, 0x0901_0101, 0]).far, 1);
        assert_eq!(far(26, [0x3c0; 4], [0x3c0, 0x3c1, 0x3d0, 0x3c0 | 1 << 31]).far, 2);
        assert_eq!(far(34, [0x3c00; 4], [0x3c10, 0xbc00, 0x3c00, 0x0001_3c00]).far, 1);
        assert_eq!(of(41, [0; 4]).far(&of(40, [0; 4])), None);
        let png = of(26, [0x3c0, 0x380, 0x7ff, 0]).beside_png(&of(26, [0; 4])).expect("the same shape");
        assert!(png.starts_with(b"\x89PNG") && png[16..24] == [0, 0, 0, 4, 0, 0, 0, 2]);
    }

    #[test]
    fn a_narrow_texture_is_far_by_more_than_one_of_its_steps() {
        let far = |format: u32, then: u16, now: u16| {
            let of = |texel: u16| {
                let part = Part { class: 1, sub: 0, layout: 0, format, size: [1; 3], row: 2, rows: 1, owner: 0 };
                Picture { part, data: texel.to_le_bytes().to_vec() }
            };
            of(then).far(&of(now)).expect("the same shape").far
        };
        assert_eq!([far(115, 0x1234, 0x1235), far(115, 0x1234, 0x1236)], [0, 1]);
        assert_eq!([far(86, 0x1234, 0x1233), far(86, 0x1234, 0x9234)], [0, 1]);
    }

    #[test]
    fn a_missing_block_is_told_from_the_noise_of_another_card() {
        let [width, height] = [40usize, 20];
        let whole = |colour: &dyn Fn(usize, usize) -> u8| {
            let texels: Vec<u8> = (0..width * height).flat_map(|n| [colour(n % width, n / width), 100, 100, 255]).collect();
            let part = Part {
                class: 1,
                sub: 0,
                layout: 0,
                format: 28,
                size: [width as u32, height as u32, 1],
                row: width as u32 * 4,
                rows: height as u32,
                owner: 0,
            };
            Picture { part, data: texels }
        };
        let plain = whole(&|_, _| 100);
        let noisy = plain.likeness(&whole(&|x, _| 100 + (x % 3) as u8)).expect("the same shape");
        assert_eq!((noisy.near, noisy.blocks, noisy.blocks_apart), (1.0, 6, 0));
        assert!((0.9..1.1).contains(&noisy.apart), "{noisy:?}");
        let holed = plain.likeness(&whole(&|x, y| if (16..32).contains(&x) && y < 16 { 0 } else { 100 })).expect("the same shape");
        assert_eq!((holed.blocks_apart, holed.worst, holed.worst_at), (1, 100.0, [16, 0]));
        assert_eq!(holed.near, 544.0 / 800.0);
        assert_eq!(plain.likeness(&picture(28, &[[0; 4]; 4])), None);
        assert_eq!(
            holed.to_string(),
            "68.00 % of the pixels within 2 of 255, 32.00 apart on average; 1 of 6 blocks of 16 pixels apart by 6 or more, \
             the most 100.0 at 16,0"
        );
    }

    #[test]
    fn a_texel_has_the_colour_its_format_gives() {
        assert_eq!(colour(28, &[1, 2, 3, 4]), [1, 2, 3]);
        assert_eq!(colour(87, &[1, 2, 3, 4]), [3, 2, 1]);
        assert_eq!(colour(24, &(1023u32 | 512 << 10 | 3 << 20).to_le_bytes()), [255, 128, 0]);
        let halves: Vec<u8> = [0x3c00u16, 0x3800, 0xbc00, 0].into_iter().flat_map(u16::to_le_bytes).collect();
        assert_eq!(colour(10, &halves), [255, 128, 0]);
    }
}

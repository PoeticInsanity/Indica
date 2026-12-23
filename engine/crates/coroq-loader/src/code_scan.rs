// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::{
    __m256i, _mm256_add_epi32, _mm256_and_si256, _mm256_cmpeq_epi32, _mm256_loadu_si256, _mm256_min_epu32,
    _mm256_movemask_epi8, _mm256_or_si256, _mm256_set1_epi32, _mm256_setr_epi32, _mm256_setzero_si256, _mm256_sub_epi32,
};
use std::ops::Range;

const FIELD: usize = size_of::<u32>();
const LARGEST_IMMEDIATE: u32 = 4;
const BLOCK: usize = size_of::<__m256i>();
const GRAIN: u32 = 64;

pub struct Targets {
    from: u32,
    len: u32,
    grains: Vec<u32>,
}

impl Targets {
    pub fn new(ranges: impl IntoIterator<Item = Range<u32>>) -> Targets {
        let ranges: Vec<Range<u32>> = ranges.into_iter().filter(|r| !r.is_empty()).collect();
        let lowest = ranges.iter().map(|r| r.start).min().unwrap_or(0);
        let highest = ranges.iter().map(|r| r.end).max().unwrap_or(0);
        let from = lowest.wrapping_sub(LARGEST_IMMEDIATE);
        let len = if ranges.is_empty() { 0 } else { (highest - lowest).saturating_add(LARGEST_IMMEDIATE) };
        let mut grains = vec![0u32; (len / GRAIN / u32::BITS) as usize + 1];
        for range in ranges {
            for grain in (range.start - lowest) / GRAIN..=(range.end - 1).wrapping_sub(from) / GRAIN {
                grains[(grain / u32::BITS) as usize] |= 1 << (grain % u32::BITS);
            }
        }
        Targets { from, len, grains }
    }

    fn holds(&self, rva: u32) -> bool {
        let at = rva.wrapping_sub(self.from);
        at < self.len && {
            let grain = at / GRAIN;
            self.grains[(grain / u32::BITS) as usize] & (1 << (grain % u32::BITS)) != 0
        }
    }

    fn may_be_named(&self, field_at: u32, value: u32) -> bool {
        self.holds(value) || self.holds(field_at.wrapping_add(FIELD as u32).wrapping_add(value))
    }
}

pub const SEARCHED_BY_A_THREAD: usize = 4 << 20;

pub fn possible_references_in<E>(
    code: &[u8],
    part: Range<usize>,
    start: u32,
    targets: &Targets,
    mut each: impl FnMut(usize, u32) -> Result<(), E>,
) -> Result<(), E> {
    let end = (part.end + FIELD - 1).min(code.len());
    possible_references(&code[part.start..end], start.wrapping_add(part.start as u32), targets, |offset, value| {
        each(part.start + offset, value)
    })
}

pub fn possible_references<E>(
    code: &[u8],
    start: u32,
    targets: &Targets,
    mut each: impl FnMut(usize, u32) -> Result<(), E>,
) -> Result<(), E> {
    if targets.len == 0 {
        return Ok(());
    }
    let mut look = |offset: usize| {
        let value = u32::from_le_bytes(std::array::from_fn(|k| code[offset + k]));
        match targets.may_be_named(start.wrapping_add(offset as u32), value) {
            true => each(offset, value),
            false => Ok(()),
        }
    };
    let searched = match std::arch::is_x86_feature_detected!("avx2") {
        true => unsafe { search_blocks(code, start, targets, &mut look) }?,
        false => 0,
    };
    (searched..(code.len() + 1).saturating_sub(FIELD)).try_for_each(look)
}

#[target_feature(enable = "avx2")]
fn search_blocks<E>(
    code: &[u8],
    start: u32,
    targets: &Targets,
    look: &mut impl FnMut(usize) -> Result<(), E>,
) -> Result<usize, E> {
    let all = |value: u32| _mm256_set1_epi32(value as i32);
    let from = all(targets.from);
    let most = all(targets.len - 1);
    let fields = _mm256_setr_epi32(0, 4, 8, 12, 16, 20, 24, 28);
    let own_byte: [__m256i; FIELD] = [all(0xFF), all(0xFF00), all(0xFF_0000), all(0xFF00_0000)];
    let mut ends = [_mm256_setzero_si256(); FIELD];
    for (k, end) in ends.iter_mut().enumerate() {
        *end = _mm256_add_epi32(fields, all(start.wrapping_add((k + FIELD) as u32).wrapping_sub(targets.from)));
    }
    let mut offset = 0;
    while offset + BLOCK + FIELD - 1 <= code.len() {
        let mut found = _mm256_setzero_si256();
        for k in 0..FIELD {
            let values = unsafe { _mm256_loadu_si256(code.as_ptr().add(offset + k).cast()) };
            let absolute = _mm256_sub_epi32(values, from);
            let relative = _mm256_add_epi32(values, ends[k]);
            let near = _mm256_or_si256(
                _mm256_cmpeq_epi32(_mm256_min_epu32(absolute, most), absolute),
                _mm256_cmpeq_epi32(_mm256_min_epu32(relative, most), relative),
            );
            found = _mm256_or_si256(found, _mm256_and_si256(near, own_byte[k]));
            ends[k] = _mm256_add_epi32(ends[k], all(BLOCK as u32));
        }
        let mut hits = _mm256_movemask_epi8(found) as u32;
        while hits != 0 {
            look(offset + hits.trailing_zeros() as usize)?;
            hits &= hits - 1;
        }
        offset += BLOCK;
    }
    Ok(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u32 = 0x1000;

    fn noise(len: usize) -> Vec<u8> {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        (0..len).map(|_| if next() % 3 == 0 { 0 } else { next() as u8 }).collect()
    }

    fn found(code: &[u8], start: u32, ranges: &[Range<u32>]) -> Vec<usize> {
        let mut at = Vec::new();
        possible_references(code, start, &Targets::new(ranges.iter().cloned()), |offset, value| {
            assert_eq!(value.to_le_bytes(), code[offset..offset + 4]);
            at.push(offset);
            Ok::<(), ()>(())
        })
        .unwrap();
        at
    }

    fn named(code: &[u8], start: u32, ranges: &[Range<u32>], slack: i64) -> Vec<usize> {
        let held = |rva: i64| ranges.iter().any(|r| i64::from(r.start) - slack <= rva && rva < i64::from(r.end) + slack);
        (0..(code.len() + 1).saturating_sub(4))
            .filter(|&offset| {
                let value = u32::from_le_bytes(code[offset..offset + 4].try_into().unwrap());
                let end = i64::from(start) + offset as i64 + 4 + i64::from(value as i32);
                held(i64::from(value)) || (0..=4).any(|immediate| held(end + immediate))
            })
            .collect()
    }

    #[test]
    fn a_block_at_a_time_misses_nothing_a_byte_at_a_time_finds() {
        let code = noise(40_000);
        let cases: [&[Range<u32>]; 8] = [
            &[0x2000..0x2040],
            &[0..0x1100],
            &[0x1000..0xB000],
            &[0x40_0000..0x90_0000],
            &[2..3],
            &[0x8000_0000..0xF000_0000],
            &[0x3000..0x3004, 0x9000..0x9010, 0x20_0000..0x20_0100],
            &[0x7F00..0x7F01, 0x5000..0x5000, 0x4FFF..0x5000],
        ];
        for ranges in cases {
            for len in [0, 3, 4, 34, 35, 36, 67, 4097, code.len()] {
                let found = found(&code[..len], START, ranges);
                assert!(found.is_sorted_by(|a, b| a < b));
                let (named, near) = (named(&code[..len], START, ranges, 0), named(&code[..len], START, ranges, 72));
                assert!(named.iter().all(|at| found.binary_search(at).is_ok()), "{ranges:x?} in {len} bytes");
                assert!(found.iter().all(|at| near.binary_search(at).is_ok()), "{ranges:x?} in {len} bytes");
            }
            assert!(!named(&code, START, ranges, 0).is_empty(), "{ranges:x?}");
        }
    }

    #[test]
    fn a_target_is_found_from_every_place_of_a_block() {
        for offset in 0..80 {
            for immediate in 0..=4 {
                let mut code = vec![0xCC; 120];
                let value = 0x5_0000_i32 - (START as i32 + offset as i32 + 4 + immediate);
                code[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
                assert_eq!(found(&code, START, &[0x5_0000..0x5_0001]), [offset], "from {offset} past {immediate} bytes");
            }
        }
    }

    #[test]
    fn no_target_means_nothing_and_every_target_means_every_place() {
        let code = noise(300);
        assert!(found(&code, START, &[]).is_empty());
        assert!(found(&code, START, &[5..5]).is_empty());
        assert_eq!(found(&code, START, &[0..0xFFFF_FFF0]).len(), 297);
    }

    #[test]
    fn the_parts_of_a_search_give_what_the_whole_gives() {
        let code = noise(5_000);
        let ranges = [0x3000..0x3004, 0x9000..0x9010, 0x20_0000..0x24_0000];
        let whole = found(&code, START, &ranges);
        assert!(whole.len() > 9);
        for shares in 1..=9 {
            let parts = crate::in_shares(code.len(), shares, |part| {
                let (targets, mut at) = (Targets::new(ranges.iter().cloned()), Vec::new());
                possible_references_in(&code, part, START, &targets, |offset, value| {
                    assert_eq!(value.to_le_bytes(), code[offset..offset + 4]);
                    at.push(offset);
                    Ok::<(), ()>(())
                })
                .unwrap();
                at
            });
            assert_eq!(parts.concat(), whole, "{shares} shares");
        }
        let ends = [(0..0, 0), (0..1, 1), (97..100, 0), (96..100, 1), (90..100, 7), (100..100, 0)];
        for (part, expected) in ends {
            let mut seen = 0;
            let every = Targets::new([0..0xFFFF_FFF0]);
            let _ = possible_references_in(&code[..100], part.clone(), START, &every, |_, _| {
                seen += 1;
                Ok::<(), ()>(())
            });
            assert_eq!(seen, expected, "{part:?}");
        }
    }

    #[test]
    fn the_first_error_ends_the_search() {
        let code = [0; 100];
        let mut seen = 0;
        let ended = possible_references(&code, START, &Targets::new([0..1]), |offset, _| {
            seen += 1;
            if offset == 40 { Err(offset) } else { Ok(()) }
        });
        assert_eq!((ended, seen), (Err(40), 41));
    }
}

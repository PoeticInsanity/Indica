// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;

use iced_x86::{Decoder, DecoderOptions, Instruction, OpKind, Register};

use super::MoveError;
use super::image::{Mapped, Section};
use crate::code_scan::{SEARCHED_BY_A_THREAD, Targets, possible_references_in};
use crate::shares::{in_shares, shares};

pub(super) struct Ranges {
    sorted: Vec<(u32, u32, usize)>,
    lowest: i64,
    highest: i64,
}

impl Ranges {
    pub fn new(ranges: impl Iterator<Item = (u32, u32)>) -> Ranges {
        let mut sorted: Vec<(u32, u32, usize)> =
            ranges.enumerate().map(|(index, (rva, len))| (rva, rva.saturating_add(len), index)).collect();
        sorted.sort_by_key(|r| r.0);
        let lowest = sorted.first().map_or(0, |r| i64::from(r.0));
        let highest = sorted.iter().map(|r| i64::from(r.1)).max().unwrap_or(0);
        Ranges { sorted, lowest, highest }
    }

    fn targets(&self) -> Targets {
        Targets::new(self.sorted.iter().map(|&(start, end, _)| start..end))
    }

    pub fn holding(&self, rva: i64) -> Option<usize> {
        if rva < self.lowest || rva >= self.highest {
            return None;
        }
        let after = self.sorted.partition_point(|r| i64::from(r.0) <= rva);
        let (_, end, index) = self.sorted[after.checked_sub(1)?];
        (rva < i64::from(end)).then_some(index)
    }
}

fn candidate(ranges: &Ranges, at: u32, value: i32) -> bool {
    let value = i64::from(value);
    let end = i64::from(at) + 4 + value;
    ranges.holding(i64::from(value as u32)).is_some()
        || [0, 1, 2, 4].iter().any(|immediate| ranges.holding(end + immediate).is_some())
}

pub(super) fn find(image: &Mapped, ranges: &Ranges, count: usize) -> Result<Vec<Vec<u32>>, MoveError> {
    find_in_shares(image, ranges, count, |size| shares(size, SEARCHED_BY_A_THREAD))
}

fn find_in_shares(
    image: &Mapped,
    ranges: &Ranges,
    count: usize,
    shares: impl Fn(usize) -> usize,
) -> Result<Vec<Vec<u32>>, MoveError> {
    let mut sites = vec![Vec::new(); count];
    let targets = ranges.targets();
    for &section in &image.sections {
        let size = section.end.saturating_sub(section.start) as usize;
        let edge = |at: usize| match at {
            0 => 0,
            _ if at == size => size,
            _ => (image.region_of(section.start + at as u32, section).0 - section.start) as usize,
        };
        let found = in_shares(size, shares(size), |part| {
            find_in(image, section, edge(part.start)..edge(part.end), ranges, &targets, count)
        });
        for part in found {
            for (all, some) in sites.iter_mut().zip(part?) {
                all.extend(some);
            }
        }
    }
    Ok(sites)
}

fn find_in(
    image: &Mapped,
    section: Section,
    part: Range<usize>,
    ranges: &Ranges,
    targets: &Targets,
    count: usize,
) -> Result<Vec<Vec<u32>>, MoveError> {
    let mut sites = vec![Vec::new(); count];
    let mut walked = None;
    let code = image.bytes(section.start, section.end);
    possible_references_in(code, part, section.start, targets, |offset, value| {
        let at = section.start + offset as u32;
        if !candidate(ranges, at, value as i32) {
            return Ok(());
        }
        let region = image.region_of(at, section);
        if walked == Some(region) {
            return Ok(());
        }
        walked = Some(region);
        walk(image, ranges, region, &mut sites)
    })?;
    Ok(sites)
}

fn walk(image: &Mapped, ranges: &Ranges, (start, end): (u32, u32), sites: &mut [Vec<u32>]) -> Result<(), MoveError> {
    let code = image.bytes(start, end);
    let base = image.base as u64;
    let mut decoder = Decoder::with_ip(64, code, base + u64::from(start), DecoderOptions::NONE);
    let mut image_relative = None;
    let mut position = 0;
    while position < code.len() {
        if code[position] == 0xCC {
            position += 1;
            continue;
        }
        decoder.set_ip(base + u64::from(start) + position as u64);
        let _ = decoder.set_position(position);
        let mut resume = position + 1;
        let mut instruction = Instruction::default();
        loop {
            decoder.decode_out(&mut instruction);
            if instruction.is_invalid() {
                break;
            }
            resume = decoder.position();
            let rva = (instruction.ip() - base) as u32;
            if !(0..instruction.op_count()).any(|k| instruction.op_kind(k) == OpKind::Memory) {
                continue;
            }
            let offsets = decoder.get_constant_offsets(&instruction);
            if offsets.displacement_size() != 4 {
                continue;
            }
            if instruction.is_ip_rel_memory_operand() {
                let target = instruction.ip_rel_memory_address().wrapping_sub(base) as i64;
                if let Some(range) = ranges.holding(target) {
                    sites[range].push(rva + offsets.displacement_offset() as u32);
                }
            } else if image_relative.is_none()
                && (instruction.memory_base() != Register::None || instruction.memory_index() != Register::None)
                && let Some(range) = ranges.holding(i64::from(instruction.memory_displacement32()))
            {
                image_relative = Some((rva, range));
            }
        }
        position = resume;
    }
    match image_relative {
        Some((at, range)) => Err(MoveError::ImageRelative(at, range)),
        None => Ok(()),
    }
}

pub(super) fn displacement_of(image: &Mapped, at: u32) -> Option<(u32, i64)> {
    let code = image.bytes(at, at.saturating_add(15));
    let base = image.base as u64;
    let mut decoder = Decoder::with_ip(64, code, base + u64::from(at), DecoderOptions::NONE);
    let instruction = decoder.decode();
    let offsets = decoder.get_constant_offsets(&instruction);
    let rip_relative =
        !instruction.is_invalid() && instruction.is_ip_rel_memory_operand() && offsets.displacement_size() == 4;
    let target = || instruction.ip_rel_memory_address().wrapping_sub(base) as i64;
    rip_relative.then(|| (at + offsets.displacement_offset() as u32, target()))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

    use super::*;

    const HEADER: usize = 0x80;
    const OPTIONAL: usize = HEADER + 24;
    const SECTION: usize = OPTIONAL + 0xF0;
    const CODE: u32 = 0x1000;
    const FUNCTIONS: u32 = 400;
    const FUNCTION: u32 = 0x100;
    const UNWIND: u32 = CODE + FUNCTIONS * FUNCTION;
    const DATA: u32 = UNWIND + 0x2000;
    const SIZE: u32 = DATA + 0x4000;

    fn a_byte_at_a_time(image: &Mapped, ranges: &Ranges, count: usize) -> Result<Vec<Vec<u32>>, MoveError> {
        let mut sites = vec![Vec::new(); count];
        let mut walked = None;
        for &section in &image.sections {
            let code = image.bytes(section.start, section.end);
            for (offset, word) in code.windows(4).enumerate() {
                let at = section.start + offset as u32;
                if !candidate(ranges, at, i32::from_le_bytes([word[0], word[1], word[2], word[3]])) {
                    continue;
                }
                let region = image.region_of(at, section);
                if walked == Some(region) {
                    continue;
                }
                walked = Some(region);
                walk(image, ranges, region, &mut sites)?;
            }
        }
        Ok(sites)
    }

    fn memory(size: usize) -> &'static mut [u8] {
        let base = unsafe { VirtualAlloc(std::ptr::null(), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        assert!(!base.is_null());
        unsafe { std::slice::from_raw_parts_mut(base.cast(), size) }
    }

    fn made_up(relative_to_the_base: Option<u32>) -> Mapped {
        let image = memory(SIZE as usize);
        let base = image.as_ptr() as usize;
        image[CODE as usize..UNWIND as usize].fill(0xCC);
        let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, b"MZ");
        put(0x3C, &(HEADER as u32).to_le_bytes());
        put(HEADER, b"PE\0\0");
        put(HEADER + 6, &1u16.to_le_bytes());
        put(HEADER + 20, &0xF0u16.to_le_bytes());
        put(OPTIONAL, &0x20Bu16.to_le_bytes());
        put(OPTIONAL + 56, &SIZE.to_le_bytes());
        put(OPTIONAL + 108, &16u32.to_le_bytes());
        put(OPTIONAL + 112 + 8 * 3, &UNWIND.to_le_bytes());
        put(OPTIONAL + 116 + 8 * 3, &(12 * FUNCTIONS).to_le_bytes());
        put(SECTION + 8, &(FUNCTIONS * FUNCTION).to_le_bytes());
        put(SECTION + 12, &CODE.to_le_bytes());
        put(SECTION + 36, &0x6000_0020u32.to_le_bytes());
        for k in 0..FUNCTIONS {
            let start = CODE + k * FUNCTION;
            let row = (UNWIND + 12 * k) as usize;
            put(row, &start.to_le_bytes());
            put(row + 4, &(start + FUNCTION - k % 17).to_le_bytes());
            let mut at = start;
            for step in 0..14 {
                let target = DATA + (k * 131 + step * 977) % 0x4000;
                let (opcode, immediate): (&[u8], &[u8]) = match (k + step) % 4 {
                    0 => (&[0x48, 0x8D, 0x0D], &[]),
                    1 => (&[0x80, 0x3D], &[7]),
                    2 => (&[0xC7, 0x05], &[1, 0, 0, 0]),
                    _ => (&[0x48, 0x8B, 0x05], &[]),
                };
                let length = (opcode.len() + 4 + immediate.len()) as u32;
                put(at as usize, opcode);
                put(at as usize + opcode.len(), &(target as i32 - (at + length) as i32).to_le_bytes());
                put(at as usize + opcode.len() + 4, immediate);
                at += length;
            }
            if relative_to_the_base == Some(k) {
                put(at as usize, &[0x8B, 0x84, 0x11]);
                put(at as usize + 3, &(DATA + 0x20).to_le_bytes());
                at += 7;
            }
            put(at as usize, &[0xC3]);
        }
        unsafe { Mapped::read(base) }.unwrap()
    }

    fn both_ways(image: &Mapped, held: &[(u32, u32)]) -> String {
        let ranges = Ranges::new(held.iter().copied());
        let found = format!("{:?}", a_byte_at_a_time(image, &ranges, held.len()));
        for shares in 1..=9 {
            assert_eq!(format!("{:?}", find_in_shares(image, &ranges, held.len(), |_| shares)), found, "{held:x?} in {shares} shares");
        }
        found
    }

    #[test]
    fn the_search_by_blocks_finds_the_sites_of_the_search_by_bytes() {
        let image = made_up(None);
        assert_eq!((image.sections.len(), image.functions.len()), (1, FUNCTIONS as usize));
        let all = [(DATA, 0x4000)];
        let sites = find(&image, &Ranges::new(all.iter().copied()), 1).unwrap();
        assert_eq!(sites[0].len(), 14 * FUNCTIONS as usize);
        for held in [&all[..], &[(DATA + 0x20, 0x40), (DATA + 0x3000, 1), (DATA + 0x900, 0x80)], &[(DATA + 5, 0)], &[(CODE, 0x300)]] {
            both_ways(&image, held);
        }
    }

    #[test]
    fn an_operand_from_the_base_is_refused_the_same_way() {
        let image = made_up(Some(211));
        assert!(both_ways(&image, &[(DATA + 0x20, 0x40), (DATA + 0x3000, 1)]).contains("ImageRelative"));
        assert!(both_ways(&image, &[(DATA + 0x60, 0x40)]).starts_with("Ok"));
    }

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE pointing at the retail image"]
    fn the_retail_image_is_searched_alike() {
        let file = std::fs::read(std::env::var_os("COROQ_NATIVE_JOBS_TEST_IMAGE").expect("retail image path")).unwrap();
        let info = coroq_image::Image::parse(&file).unwrap();
        let whole = memory(info.size_of_image as usize);
        whole[..0x1000].copy_from_slice(&file[..0x1000]);
        for s in &info.sections {
            let len = s.file_size.min(s.virtual_size) as usize;
            whole[s.rva as usize..][..len].copy_from_slice(&file[s.file_offset as usize..][..len]);
        }
        let image = unsafe { Mapped::read(whole.as_ptr() as usize) }.unwrap();
        let data: Vec<_> = info.sections.iter().filter(|s| s.characteristics & 0x2000_0000 == 0).collect();
        for (each, len) in [(3, 0x100), (5, 0x2000)] {
            let held: Vec<(u32, u32)> =
                data.iter().flat_map(|s| (0..each).map(|k| (s.rva + s.virtual_size / each * k, len.min(s.virtual_size)))).collect();
            let ranges = Ranges::new(held.iter().copied());
            let started = Instant::now();
            let blocks = format!("{:?}", find(&image, &ranges, held.len()));
            let by_blocks = started.elapsed();
            let started = Instant::now();
            let bytes = format!("{:?}", a_byte_at_a_time(&image, &ranges, held.len()));
            println!("{} ranges: by blocks {by_blocks:.1?}, by bytes {:.1?}, {}", held.len(), started.elapsed(), &blocks[..blocks.len().min(80)]);
            assert_eq!(blocks, bytes);
        }
    }
}

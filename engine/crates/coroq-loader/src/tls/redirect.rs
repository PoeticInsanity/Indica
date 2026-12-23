// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;

use anyhow::{Context as _, anyhow};

use crate::callhook::emit::Asm;
use crate::code_scan::SEARCHED_BY_A_THREAD;
use crate::shares::{in_shares, shares};

const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const TLS_RAW_START: usize = 0;
const TLS_RAW_END: usize = 8;
const TLS_INDEX_ADDRESS: usize = 16;
const TLS_ZERO_FILL: usize = 32;
const THUNK_SLOT: usize = 32;
const PAGE: usize = 0x1000;
const STACK_POINTER: u8 = 4;
const READ_LEN: usize = 9;
const BLOCK: usize = 32;
const NOP4: [u8; 4] = [0x0F, 0x1F, 0x40, 0x00];

pub(crate) unsafe fn redirect(base: usize, info: &coroq_image::Image) -> anyhow::Result<usize> {
    let Some(tls) = &info.tls else {
        return Ok(0);
    };
    let directory = base + tls.directory_rva as usize;
    let (index_at, index, block_len) = unsafe {
        let field = |at: usize| ((directory + at) as *const u64).read_unaligned();
        let index_at = field(TLS_INDEX_ADDRESS) as usize;
        let raw = field(TLS_RAW_END).saturating_sub(field(TLS_RAW_START));
        let zero_fill = ((directory + TLS_ZERO_FILL) as *const u32).read_unaligned();
        let index = (index_at as *const u32).read_unaligned();
        (index_at, index, raw as usize + zero_fill as usize)
    };
    super::remember(index, block_len);
    if index == 0 {
        return Ok(0);
    }

    let page = super::alloc_near_page(base, info.size_of_image as usize)? as usize;
    let thunks = thunk_page(index);
    unsafe {
        std::ptr::copy_nonoverlapping(thunks.as_ptr(), page as *mut u8, thunks.len());
        super::seal(page, PAGE)
    }
    .map_err(|e| anyhow!("VirtualProtect(TLS thunks) failed: {e}"))?;

    let mut patched = 0;
    for section in info.sections.iter().filter(|s| s.characteristics & SCN_MEM_EXECUTE != 0) {
        let start = base + section.rva as usize;
        let len = section.virtual_size as usize;
        patched += unsafe { rewrite_section(start, len, |reg| page + THUNK_SLOT * usize::from(reg)) }?;
    }
    unsafe { (index_at as *mut u32).write_volatile(0) };
    tracing::debug!(target: "coroq_loader::tls", index, patched, "static TLS: redirected");
    Ok(patched)
}

fn thunk_page(index: u32) -> Vec<u8> {
    let offset = i32::try_from(u64::from(index) * 8).unwrap_or(i32::MAX);
    let mut page = vec![0xCC; 16 * THUNK_SLOT];
    for reg in 0..16u8 {
        let mut thunk = Asm::default();
        thunk.load_tls_array(reg).add_keeping_flags(reg, offset).ret();
        let at = usize::from(reg) * THUNK_SLOT;
        page[at..at + thunk.code().len()].copy_from_slice(thunk.code());
    }
    page
}

fn tls_read_register(code: &[u8]) -> Option<u8> {
    let [0x65, rex @ (0x48 | 0x4C), 0x8B, modrm, 0x25, 0x58, 0, 0, 0, ..] = *code else {
        return None;
    };
    if modrm & 0xC7 != 0x04 {
        return None;
    }
    let reg = ((modrm >> 3) & 7) | if rex == 0x4C { 8 } else { 0 };
    (reg != STACK_POINTER).then_some(reg)
}

unsafe fn rewrite_section(start: usize, len: usize, thunk: impl Fn(u8) -> usize) -> anyhow::Result<usize> {
    let rewrite = || calls_for_reads(unsafe { std::slice::from_raw_parts_mut(start as *mut u8, len) }, start, &thunk);
    unsafe { super::while_writable(start, len, rewrite) }.map_err(|e| anyhow!("VirtualProtect(code) failed: {e}"))?
}

fn calls_for_reads(code: &mut [u8], start: usize, thunk: &impl Fn(u8) -> usize) -> anyhow::Result<usize> {
    let reads = reads(code);
    for &(at, reg) in &reads {
        let after_call = (start + at + 5) as i64;
        let rel = i32::try_from(thunk(reg) as i64 - after_call).context("TLS thunk out of rel32 reach")?;
        let read = &mut code[at..at + READ_LEN];
        read[0] = 0xE8;
        read[1..5].copy_from_slice(&rel.to_le_bytes());
        read[5..].copy_from_slice(&NOP4);
    }
    Ok(reads.len())
}

fn reads(code: &[u8]) -> Vec<(usize, u8)> {
    let places = (code.len() + 1).saturating_sub(READ_LEN);
    in_shares(places, shares(places, SEARCHED_BY_A_THREAD), |part| reads_in(code, part)).concat()
}

fn reads_in(code: &[u8], places: Range<usize>) -> Vec<(usize, u8)> {
    let mut found = Vec::new();
    for at in places.clone().step_by(BLOCK) {
        if code[at..].first_chunk().is_none_or(may_begin_a_read) {
            let block = at..places.end.min(at + BLOCK);
            found.extend(block.filter_map(|at| Some((at, tls_read_register(&code[at..])?))));
        }
    }
    found
}

fn may_begin_a_read(bytes: &[u8; BLOCK + 2]) -> bool {
    (0..BLOCK).fold(false, |may, k| may | ((bytes[k] == 0x65) & (bytes[k + 2] == 0x8B)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: usize = 0x1_4000_1000;

    fn page(reg: u8) -> usize {
        0x1_3FFF_0000 + THUNK_SLOT * usize::from(reg)
    }

    fn a_byte_at_a_time(code: &[u8]) -> Vec<(usize, u8)> {
        let mut found = Vec::new();
        let mut at = 0;
        while at + READ_LEN <= code.len() {
            match tls_read_register(&code[at..]) {
                Some(reg) => {
                    found.push((at, reg));
                    at += READ_LEN;
                }
                None => at += 1,
            }
        }
        found
    }

    fn drawn(len: usize) -> Vec<u8> {
        let bytes = [0x65, 0x65, 0x48, 0x4C, 0x8B, 0x8B, 0x04, 0x25, 0x58, 0x00, 0x00, 0x90];
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let next = |_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            bytes[(state >> 32) as usize % bytes.len()]
        };
        (0..len).map(next).collect()
    }

    fn read_into(reg: u8) -> [u8; READ_LEN] {
        [0x65, if reg < 8 { 0x48 } else { 0x4C }, 0x8B, 0x04 | (reg & 7) << 3, 0x25, 0x58, 0, 0, 0]
    }

    fn with_reads(len: usize) -> (Vec<u8>, usize) {
        let mut code = drawn(len);
        let mut written = 0;
        for at in (0..len - READ_LEN).step_by(37) {
            code[at..at + READ_LEN].copy_from_slice(&read_into((written % 16) as u8));
            written += 1;
        }
        code[len - READ_LEN..].copy_from_slice(&read_into(9));
        (code, written + 1)
    }

    #[test]
    fn the_reads_are_those_of_a_walk_whatever_the_shares() {
        let (code, written) = with_reads(20_000);
        let walked = a_byte_at_a_time(&code);
        assert!(walked.len() > written * 9 / 10 && walked.iter().all(|&(_, reg)| reg != STACK_POINTER));
        assert_eq!(reads(&code), walked);
        let places = code.len() + 1 - READ_LEN;
        for shares in 1..=9 {
            assert_eq!(in_shares(places, shares, |part| reads_in(&code, part)).concat(), walked, "{shares} shares");
        }
        for len in 0..90 {
            assert_eq!(reads(&code[..len]), a_byte_at_a_time(&code[..len]), "{len} bytes");
            let end = &code[code.len() - len..];
            assert_eq!(reads(end), a_byte_at_a_time(end), "the last {len} bytes");
        }
    }

    #[test]
    fn each_read_becomes_a_call_to_the_thunk_of_its_register() {
        let (before, _) = with_reads(2_000);
        let mut code = before.clone();
        let walked = a_byte_at_a_time(&before);
        assert_eq!(calls_for_reads(&mut code, START, &page).unwrap(), walked.len());
        for &(at, reg) in &walked {
            let rel = i32::from_le_bytes(code[at + 1..at + 5].try_into().unwrap());
            assert_eq!((START + at + 5).wrapping_add_signed(rel as isize), page(reg));
            assert_eq!((code[at], &code[at + 5..at + READ_LEN]), (0xE8, NOP4.as_slice()));
            code[at..at + READ_LEN].copy_from_slice(&before[at..at + READ_LEN]);
        }
        assert_eq!(code, before);
        assert!(calls_for_reads(&mut code, START, &|_| START + (3 << 30)).is_err());
    }

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE pointing at the retail image"]
    fn the_retail_image_is_searched_alike() {
        let file = std::fs::read(std::env::var_os("COROQ_NATIVE_JOBS_TEST_IMAGE").expect("retail image path")).unwrap();
        let info = coroq_image::Image::parse(&file).unwrap();
        for s in info.sections.iter().filter(|s| s.characteristics & SCN_MEM_EXECUTE != 0) {
            let code = &file[s.file_offset as usize..][..s.file_size as usize];
            let timed = |search: fn(&[u8]) -> Vec<(usize, u8)>| {
                let started = std::time::Instant::now();
                (search(code), started.elapsed())
            };
            let (found, by_blocks) = timed(reads);
            let (walked, by_bytes) = timed(a_byte_at_a_time);
            println!("{} thread-local reads in {} bytes: by blocks {by_blocks:.1?}, by bytes {by_bytes:.1?}", found.len(), code.len());
            assert_eq!(found, walked);
        }
    }
}

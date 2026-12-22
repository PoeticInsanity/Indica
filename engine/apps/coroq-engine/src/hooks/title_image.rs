// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) struct Record(Vec<u8>);

pub(super) fn record(blake3_hex: &str) -> Option<Record> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let path = coroq_base::names::cached_image(std::path::Path::new(&local), "series-x", &blake3_hex[..16])?;
    std::fs::read(path).ok().map(Record)
}

impl Record {
    pub(super) fn at(&self, rva: usize, len: usize) -> Option<&[u8]> {
        let image = &self.0;
        let u16_at = |o: usize| image.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at = |o: usize| image.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let pe = u32_at(0x3C)? as usize;
        let sections = usize::from(u16_at(pe + 6)?);
        let optional = usize::from(u16_at(pe + 20)?);
        (0..sections).find_map(|k| {
            let at = pe + 24 + optional + 40 * k;
            let (size, va, raw) = (u32_at(at + 8)? as usize, u32_at(at + 12)? as usize, u32_at(at + 20)? as usize);
            if !(va..va + size).contains(&rva) {
                return None;
            }
            image.get(raw + rva - va..raw + rva - va + len)
        })
    }
}

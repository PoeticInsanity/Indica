// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const HEADER: usize = 0x40;
const OPTIONAL: usize = HEADER + 24;
const DIRECTORIES: usize = OPTIONAL + 112;
const SECTIONS: usize = OPTIONAL + 240;
const HEADERS: u32 = 0x400;
const PAGE: u32 = 0x1000;
const THUNK: u32 = 8;
const EXECUTABLE: u16 = 0x22;
const LIBRARY: u16 = 0x2000;
const PLACED_ANYWHERE: u16 = 0x160;
const READ: u32 = 0x4000_0000;
const WRITE: u32 = 0x8000_0000;
const EXECUTE: u32 = 0x2000_0000;
const CODE: u32 = 0x20;
const DATA: u32 = 0x40;

pub(super) struct Made<'a> {
    pub library: bool,
    pub stamp: u32,
    pub size: u32,
    pub name: &'a str,
    pub imports: &'a [(&'a str, &'a [&'a str])],
    pub exports: &'a [(&'a str, &'a str)],
    pub entry: &'a str,
    pub text: &'a str,
}

fn little(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

struct Part {
    rva: u32,
    bytes: Vec<u8>,
}

impl Part {
    fn at(rva: u32) -> Part {
        Part { rva, bytes: Vec::new() }
    }

    fn put(&mut self, bytes: &[u8]) -> u32 {
        let at = self.rva + self.bytes.len() as u32;
        self.bytes.extend_from_slice(bytes);
        self.bytes.resize(self.bytes.len().next_multiple_of(8), 0);
        at
    }

    fn text(&mut self, text: &str) -> u32 {
        self.put(&[text.as_bytes(), &[0]].concat())
    }

    fn words(&mut self, words: &[u32]) -> u32 {
        self.put(&little(words))
    }
}

impl Made<'_> {
    pub fn file(&self) -> Vec<u8> {
        let [mut code, mut read, mut moved, mut data] = [1, 2, 3, 4].map(|page| Part::at(page * PAGE));
        let mut thunks = Vec::new();
        let mut descriptors = Vec::new();
        for (dll, functions) in self.imports {
            let names: Vec<u64> = functions.iter().map(|name| u64::from(read.text(&format!("\0\0{name}")))).collect();
            let table: Vec<u8> = names.iter().chain([&0]).flat_map(|name| name.to_le_bytes()).collect();
            let (lookup, bound, dll) = (read.put(&table), data.put(&table), read.text(dll));
            descriptors.extend([lookup, 0, 0, dll, bound]);
            for (name, slot) in functions.iter().zip((bound..).step_by(8)) {
                let from = code.rva + code.bytes.len() as u32 + 6;
                let jump = [&[0xFF, 0x25][..], &slot.wrapping_sub(from).to_le_bytes(), &[0xCC; 2]].concat();
                assert_eq!(jump.len(), THUNK as usize);
                thunks.push((*name, code.put(&jump)));
            }
        }
        descriptors.extend([0; 5]);
        let imports = (read.words(&descriptors), 4 * descriptors.len() as u32);
        let thunk = |name: &str| thunks.iter().find(|(own, _)| *own == name).map_or(0, |&(_, at)| at);
        let exports = self.export_table(&mut read, thunk);
        read.text(self.text);
        let relocations = (moved.words(&[PAGE, 12, 0]), 12);
        let end = self.size.max(data.rva + PAGE).next_multiple_of(PAGE);
        let parts = [
            (code, None, CODE | EXECUTE | READ),
            (read, None, DATA | READ),
            (moved, None, DATA | READ),
            (data, Some(end), DATA | READ | WRITE),
        ];
        self.written(parts, end, thunk(self.entry), [exports, imports, relocations])
    }

    fn export_table(&self, read: &mut Part, thunk: impl Fn(&str) -> u32) -> (u32, u32) {
        let mut exports = self.exports.to_vec();
        exports.sort_unstable();
        let count = exports.len() as u32;
        if count == 0 {
            return (0, 0);
        }
        let table = read.words(&[0; 10]);
        let names: Vec<u32> = exports.iter().map(|(name, _)| read.text(name)).collect();
        let places: Vec<u32> = exports.iter().map(|(_, to)| thunk(to)).collect();
        let order: Vec<u8> = (0..count as u16).flat_map(u16::to_le_bytes).collect();
        let (names, places, order) = (read.words(&names), read.words(&places), read.put(&order));
        let name = read.text(self.name);
        let words = little(&[0, self.stamp, 0, name, 1, count, count, places, names, order]);
        let at = (table - read.rva) as usize;
        read.bytes[at..at + words.len()].copy_from_slice(&words);
        (table, read.rva + read.bytes.len() as u32 - table)
    }

    fn written(&self, parts: [(Part, Option<u32>, u32); 4], end: u32, entry: u32, tables: [(u32, u32); 3]) -> Vec<u8> {
        let mut file = vec![0; HEADERS as usize];
        let mut put = |at: usize, bytes: &[u8]| file[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, b"MZ");
        put(0x3C, &(HEADER as u32).to_le_bytes());
        put(HEADER, b"PE\0\0");
        let kind = EXECUTABLE | if self.library { LIBRARY } else { 0 };
        let shorts = [
            (HEADER + 4, 0x8664),
            (HEADER + 6, parts.len() as u16),
            (HEADER + 20, 240),
            (HEADER + 22, kind),
            (OPTIONAL, 0x20B),
            (OPTIONAL + 40, 6),
            (OPTIONAL + 48, 6),
            (OPTIONAL + 68, 2),
            (OPTIONAL + 70, PLACED_ANYWHERE),
        ];
        for (at, value) in shorts {
            put(at, &value.to_le_bytes());
        }
        let words = [
            (HEADER + 8, self.stamp),
            (OPTIONAL + 16, entry),
            (OPTIONAL + 20, PAGE),
            (OPTIONAL + 32, PAGE),
            (OPTIONAL + 36, 0x200),
            (OPTIONAL + 56, end),
            (OPTIONAL + 60, HEADERS),
            (OPTIONAL + 72, 0x10_0000),
            (OPTIONAL + 80, PAGE),
            (OPTIONAL + 88, 0x10_0000),
            (OPTIONAL + 96, PAGE),
            (OPTIONAL + 108, 16),
        ];
        for (at, value) in words {
            put(at, &value.to_le_bytes());
        }
        put(OPTIONAL + 24, &0x1_8000_0000_u64.to_le_bytes());
        for ((rva, size), index) in tables.into_iter().zip([0, 1, 5]) {
            put(DIRECTORIES + 8 * index, &rva.to_le_bytes());
            put(DIRECTORIES + 8 * index + 4, &size.to_le_bytes());
        }
        let mut from = HEADERS;
        let mut bodies = Vec::new();
        for ((mut part, end, flags), at) in parts.into_iter().zip((SECTIONS..).step_by(40)) {
            let used = part.bytes.len() as u32;
            part.bytes.resize(part.bytes.len().next_multiple_of(0x200), 0);
            let stored = part.bytes.len() as u32;
            let header = [end.map_or(used, |end| end - part.rva), part.rva, stored, from, 0, 0, 0, flags];
            put(at, b".made");
            put(at + 8, &little(&header));
            from += stored;
            bodies.push(part.bytes);
        }
        file.extend(bodies.concat());
        file
    }
}

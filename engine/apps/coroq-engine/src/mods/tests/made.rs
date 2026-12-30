// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const PAGE: u32 = 0x1000;
const HEADERS: usize = 0x200;
const PE: usize = 0x40;
const OPTIONAL: usize = PE + 24;
const SECTION: usize = OPTIONAL + 240;

struct Body(Vec<u8>);

impl Body {
    fn put(&mut self, bytes: &[u8]) -> u32 {
        self.0.resize(self.0.len().next_multiple_of(8), 0);
        let at = PAGE + self.0.len() as u32;
        self.0.extend_from_slice(bytes);
        at
    }

    fn text(&mut self, text: &str) -> u32 {
        self.put(&[text.as_bytes(), &[0]].concat())
    }

    fn words(&mut self, words: &[u32]) -> u32 {
        self.put(&little(words))
    }
}

fn little(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

pub(super) fn library(exports: &[&str], imports: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Body(Vec::new());
    let value = body.words(&[42, 0]);
    let mut rows = Vec::new();
    for (library, function) in imports {
        let name = body.text(&format!("\0\0{function}"));
        let (lookup, bound) = (body.words(&[name, 0, 0, 0]), body.words(&[name, 0, 0, 0]));
        rows.extend([lookup, 0, 0, body.text(library), bound]);
    }
    rows.extend([0; 5]);
    let wanted = (body.words(&rows), 4 * rows.len() as u32);
    let mut names = exports.to_vec();
    names.sort_unstable();
    let count = names.len() as u32;
    let names: Vec<u32> = names.iter().map(|name| body.text(name)).collect();
    let (names, places) = (body.words(&names), body.words(&vec![value; count as usize]));
    let order: Vec<u8> = (0..count as u16).flat_map(u16::to_le_bytes).collect();
    let order = body.put(&order);
    let own = body.text("made.dll");
    let given = (body.words(&[0, 0, 0, own, 1, count, count, places, names, order]), 40);
    let moved = (body.words(&[PAGE, 12, 0]), 12);
    let used = body.0.len() as u32;
    assert!(used <= PAGE);
    let stored = used.next_multiple_of(0x200);

    let mut file = vec![0; HEADERS];
    let mut put = |at: usize, bytes: &[u8]| file[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"MZ");
    put(0x3C, &little(&[PE as u32]));
    put(PE, b"PE\0\0");
    let shorts: [(usize, u16); 9] = [
        (PE + 4, 0x8664),
        (PE + 6, 1),
        (PE + 20, 240),
        (PE + 22, 0x2022),
        (OPTIONAL, 0x20B),
        (OPTIONAL + 40, 6),
        (OPTIONAL + 48, 6),
        (OPTIONAL + 68, 2),
        (OPTIONAL + 70, 0x160),
    ];
    for (at, value) in shorts {
        put(at, &value.to_le_bytes());
    }
    put(OPTIONAL + 24, &0x1_8000_0000_u64.to_le_bytes());
    put(OPTIONAL + 32, &little(&[PAGE, 0x200]));
    put(OPTIONAL + 56, &little(&[2 * PAGE, HEADERS as u32]));
    put(OPTIONAL + 72, &little(&[0x10_0000, 0, PAGE, 0, 0x10_0000, 0, PAGE, 0, 0, 16]));
    for (index, (at, size)) in [(0, given), (1, wanted), (5, moved)] {
        put(OPTIONAL + 112 + 8 * index, &little(&[at, size]));
    }
    put(SECTION, b".made");
    put(SECTION + 8, &little(&[used, PAGE, stored, HEADERS as u32, 0, 0, 0, 0xC000_0040]));
    body.0.resize(stored as usize, 0);
    [file, body.0].concat()
}

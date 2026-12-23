// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::ops::Range;

use super::gates::Memory;

pub(super) const BASE: usize = 0x1_4000_0000;
const TITLE_BYTES: usize = 0xB00_0000;
const OBJECTS: usize = 0x2_0000_0000;

#[derive(Clone, Default)]
pub(super) struct Fake {
    areas: Vec<Range<usize>>,
    values: HashMap<usize, u8>,
}

impl Memory for Fake {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        for (at, byte) in (at..).zip(&mut *into) {
            *byte = self.values.get(&at).copied().unwrap_or(0);
        }
        self.areas.iter().any(|area| area.start <= at && at + into.len() <= area.end)
    }
}

impl Fake {
    pub(super) fn title() -> Self {
        Fake { areas: vec![BASE..BASE + TITLE_BYTES], ..Fake::default() }
    }

    pub(super) fn put<const N: usize>(&mut self, at: usize, bytes: [u8; N]) {
        self.values.extend((at..).zip(bytes));
    }

    pub(super) fn set<const N: usize>(&mut self, rva: usize, bytes: [u8; N]) {
        self.put(BASE + rva, bytes);
    }

    pub(super) fn add_object(&mut self, rva: usize, len: usize) -> usize {
        let at = OBJECTS + 0x100_0000 * self.areas.len();
        self.areas.push(at..at + len);
        self.set(rva, (at as u64).to_le_bytes());
        at
    }

    pub(super) fn free(&mut self, object: usize) {
        self.areas.retain(|area| area.start != object);
    }
}

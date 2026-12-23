// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

const END: u64 = 0;
const BLOCK: u64 = 1;
const ABBREVIATION: u64 = 2;
const PLAIN: u64 = 3;

#[derive(Clone, Copy, Debug)]
pub(super) enum Field {
    Literal(u64),
    Fixed(u32),
    Variable(u32),
    Array,
    Letter,
    Bytes,
}

pub(super) type Abbreviation = Rc<[Field]>;

pub(super) struct Block {
    pub(super) width: u32,
    pub(super) abbreviations: Vec<Abbreviation>,
}

pub(super) enum Step {
    End,
    Block { id: u32, width: u32, words: u32 },
    Abbreviation(Abbreviation),
    Record(u32),
}

pub(super) struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    pub(super) fn of(bytes: &'a [u8]) -> Self {
        Bits { bytes, at: 0 }
    }

    #[inline]
    pub(super) fn take(&mut self, bits: u32) -> Option<u64> {
        let from = self.at / 8;
        let eight = match self.bytes.get(from..from + 8) {
            Some(eight) => u64::from_le_bytes(eight.try_into().ok()?),
            None => {
                let mut eight = [0; 8];
                eight.iter_mut().zip(self.bytes.get(from..)?).for_each(|(to, byte)| *to = *byte);
                u64::from_le_bytes(eight)
            }
        };
        if bits > 56 {
            return None;
        }
        let value = eight >> (self.at % 8) & ((1 << bits) - 1);
        self.at += bits as usize;
        (self.at <= self.bytes.len() * 8).then_some(value)
    }

    #[inline]
    pub(super) fn variable(&mut self, bits: u32) -> Option<u64> {
        let more = 1u64 << bits.checked_sub(1)?;
        let piece = self.take(bits)?;
        if piece & more == 0 {
            return Some(piece);
        }
        let mut value = piece & (more - 1);
        let mut shift = bits - 1;
        loop {
            let piece = self.take(bits)?;
            value |= (piece & (more - 1)).checked_shl(shift)?;
            if piece & more == 0 {
                return Some(value);
            }
            shift += bits - 1;
        }
    }

    fn align(&mut self) {
        self.at = self.at.next_multiple_of(32);
    }

    pub(super) fn skip(&mut self, words: u32) -> Option<()> {
        self.at = self.at.checked_add(words as usize * 32)?;
        (self.at <= self.bytes.len() * 8).then_some(())
    }

    fn scalar(&mut self, field: Field) -> Option<u64> {
        match field {
            Field::Literal(value) => Some(value),
            Field::Fixed(bits) => self.take(bits),
            Field::Variable(bits) => self.variable(bits),
            Field::Letter => self.take(6),
            Field::Array | Field::Bytes => None,
        }
    }

    fn abbreviation(&mut self) -> Option<Abbreviation> {
        let count = self.variable(5)?;
        let mut fields = Vec::new();
        for _ in 0..count {
            if self.take(1)? == 1 {
                fields.push(Field::Literal(self.variable(8)?));
                continue;
            }
            fields.push(match self.take(3)? {
                kind @ (1 | 2) => match (kind, u32::try_from(self.variable(5)?).ok()?) {
                    (_, 0) => Field::Literal(0),
                    (1, bits) => Field::Fixed(bits),
                    (_, bits) => Field::Variable(bits),
                },
                3 => Field::Array,
                4 => Field::Letter,
                5 => Field::Bytes,
                _ => return None,
            });
        }
        Some(fields.into())
    }

    fn plain(&mut self, values: &mut Vec<u64>) -> Option<u32> {
        let code = self.variable(6)?;
        for _ in 0..self.variable(6)? {
            values.push(self.variable(6)?);
        }
        u32::try_from(code).ok()
    }

    fn abbreviated(&mut self, fields: &[Field], values: &mut Vec<u64>) -> Option<u32> {
        let (code, mut fields) = fields.split_first()?;
        let code = self.scalar(*code)?;
        while let Some((field, rest)) = fields.split_first() {
            fields = rest;
            match field {
                Field::Array => {
                    let (of, rest) = fields.split_first()?;
                    fields = rest;
                    for _ in 0..self.variable(6)? {
                        values.push(self.scalar(*of)?);
                    }
                }
                Field::Bytes => {
                    let count = usize::try_from(self.variable(6)?).ok()?;
                    self.align();
                    self.at = self.at.checked_add(count.checked_mul(8)?)?;
                    self.align();
                }
                field => values.push(self.scalar(*field)?),
            }
        }
        u32::try_from(code).ok()
    }

    pub(super) fn step(&mut self, block: &Block, values: &mut Vec<u64>) -> Option<Step> {
        match self.take(block.width)? {
            END => {
                self.align();
                Some(Step::End)
            }
            BLOCK => {
                let id = u32::try_from(self.variable(8)?).ok()?;
                let width = u32::try_from(self.variable(4)?).ok()?;
                self.align();
                let words = u32::try_from(self.take(32)?).ok()?;
                Some(Step::Block { id, width, words })
            }
            ABBREVIATION => self.abbreviation().map(Step::Abbreviation),
            PLAIN => {
                values.clear();
                self.plain(values).map(Step::Record)
            }
            id => {
                values.clear();
                let fields = block.abbreviations.get(usize::try_from(id - PLAIN - 1).ok()?)?.clone();
                self.abbreviated(&fields, values).map(Step::Record)
            }
        }
    }
}

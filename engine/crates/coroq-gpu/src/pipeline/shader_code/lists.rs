// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, VecDeque};

use coroq_shader::emit::{HostShader, ROOT_CBV_SPACE, SLOT_TABLES, USER_DATA_SPACE, ZERO_WORD_SPACE};
use coroq_shader::{Container, DxilProgram, FourCC, RootType};

use crate::submission::draw::{LIST_MOST, ListReads};
use bitstream::{Abbreviation, Bits, Block, Step};

mod bitstream;
#[cfg(test)]
mod marks;
#[cfg(test)]
mod tests;

const LLVM_MAGIC: u64 = 0xDEC0_4342;
const OUTER_WIDTH: u32 = 2;

const BLOCK_INFO: u32 = 0;
const MODULE: u32 = 8;
const CONSTANTS: u32 = 11;
const FUNCTION: u32 = 12;
const TYPES: u32 = 17;

const SRV_CLASS: u32 = 0;
const CBV_CLASS: u32 = 2;

pub(crate) fn read(host: &HostShader, code: &[u8]) -> Option<ListReads> {
    if !host.root_srvs.contains(&SLOT_TABLES) {
        return by_table(host, &[]);
    }
    let container = Container::parse(code).ok()?;
    let program = DxilProgram::parse(container.part(FourCC::DXIL)?.data).ok()?;
    by_table(host, &entries_read(program.bitcode)?)
}

fn by_table(host: &HostShader, words: &[(u32, u32)]) -> Option<ListReads> {
    if !host.half_views.is_empty() || !host.root_indexed_views.is_empty() {
        return None;
    }
    let mut read: Vec<(u8, u32)> = host.direct_cbvs.iter().map(|&(slot, entry, _)| (slot, entry)).collect();
    for &(word, entry) in words {
        let user = host.user_data.iter().find(|user| user.index == word)?;
        if user.root != RootType::Table || user.dword != 0 {
            return None;
        }
        read.push((user.slot, entry));
    }
    read.iter().all(|&(_, entry)| entry < LIST_MOST).then(|| ListReads::of(read))
}

fn entries_read(bitcode: &[u8]) -> Option<Vec<(u32, u32)>> {
    let mut program = Program {
        bits: Bits::of(bitcode),
        record: Vec::new(),
        info: HashMap::new(),
        types: Vec::new(),
        bodies: VecDeque::new(),
        values: Vec::new(),
        fields: Vec::new(),
        read: Vec::new(),
    };
    if program.bits.take(32)? != LLVM_MAGIC {
        return None;
    }
    let outer = Block { width: OUTER_WIDTH, abbreviations: Vec::new() };
    match program.bits.step(&outer, &mut program.record)? {
        Step::Block { id: MODULE, width, .. } => program.module(program.inside(MODULE, width))?,
        _ => return None,
    }
    program.bodies.is_empty().then_some(program.read)
}

#[derive(Clone, Copy, Debug)]
enum Type {
    Void,
    Function { gives: bool, takes: u32 },
    Pointer(u32),
    Other,
}

#[derive(Clone, Copy, Debug)]
enum Known {
    Nothing,
    Declared,
    Undefined,
    Number(u32),
    Fields { from: u32, count: u32 },
    Lists,
    Words,
    Zeros,
    Row(u32),
    ZeroRow,
    Word { word: u32, plus: u32 },
    Eighth { word: u32, plus: u32 },
    Entry { word: u32, entry: u32 },
    Place { word: u32, byte: u32 },
}

struct Program<'a> {
    bits: Bits<'a>,
    record: Vec<u64>,
    info: HashMap<u32, Vec<Abbreviation>>,
    types: Vec<Type>,
    bodies: VecDeque<Type>,
    values: Vec<Known>,
    fields: Vec<u32>,
    read: Vec<(u32, u32)>,
}

impl Program<'_> {
    fn inside(&self, id: u32, width: u32) -> Block {
        Block { width, abbreviations: self.info.get(&id).cloned().unwrap_or_default() }
    }

    fn field(&self, at: usize) -> Option<u32> {
        u32::try_from(*self.record.get(at)?).ok()
    }

    fn module(&mut self, mut block: Block) -> Option<()> {
        const VERSION: u32 = 1;
        const GLOBAL: u32 = 7;
        const DECLARED: u32 = 8;
        const ALIASES: [u32; 2] = [9, 14];
        let mut relative = false;
        loop {
            match self.bits.step(&block, &mut self.record)? {
                Step::End => return Some(()),
                Step::Abbreviation(one) => block.abbreviations.push(one),
                Step::Block { id: BLOCK_INFO, width, .. } => self.block_info(Block { width, abbreviations: Vec::new() })?,
                Step::Block { id: TYPES, width, .. } => self.types(self.inside(TYPES, width))?,
                Step::Block { id: CONSTANTS, width, .. } => self.constants(self.inside(CONSTANTS, width))?,
                Step::Block { id: FUNCTION, width, .. } if relative => self.function(self.inside(FUNCTION, width))?,
                Step::Block { id: FUNCTION, .. } => return None,
                Step::Block { words, .. } => self.bits.skip(words)?,
                Step::Record(VERSION) => relative = self.field(0)? == 1,
                Step::Record(GLOBAL) => self.values.push(Known::Nothing),
                Step::Record(DECLARED) => {
                    let mut of = *self.types.get(self.field(0)? as usize)?;
                    if let Type::Pointer(to) = of {
                        of = *self.types.get(to as usize)?;
                    }
                    let has_body = self.field(2)? == 0;
                    if has_body {
                        self.bodies.push_back(of);
                    }
                    self.values.push(if has_body { Known::Nothing } else { Known::Declared });
                }
                Step::Record(code) if ALIASES.contains(&code) => return None,
                Step::Record(_) => {}
            }
        }
    }

    fn block_info(&mut self, block: Block) -> Option<()> {
        const OF: u32 = 1;
        let mut of = None;
        loop {
            match self.bits.step(&block, &mut self.record)? {
                Step::End => return Some(()),
                Step::Abbreviation(one) => self.info.entry(of?).or_default().push(one),
                Step::Record(OF) => of = Some(self.field(0)?),
                Step::Record(_) => {}
                Step::Block { words, .. } => self.bits.skip(words)?,
            }
        }
    }

    fn types(&mut self, mut block: Block) -> Option<()> {
        const COUNT: u32 = 1;
        const VOID: u32 = 2;
        const POINTER: u32 = 8;
        const NAME: u32 = 19;
        const FUNCTION_TYPE: u32 = 21;
        loop {
            let one = match self.bits.step(&block, &mut self.record)? {
                Step::End => return Some(()),
                Step::Abbreviation(one) => {
                    block.abbreviations.push(one);
                    continue;
                }
                Step::Block { words, .. } => {
                    self.bits.skip(words)?;
                    continue;
                }
                Step::Record(COUNT | NAME) => continue,
                Step::Record(VOID) => Type::Void,
                Step::Record(POINTER) => Type::Pointer(self.field(0)?),
                Step::Record(FUNCTION_TYPE) => {
                    let gives = !matches!(self.types.get(self.field(1)? as usize)?, Type::Void);
                    Type::Function { gives, takes: u32::try_from(self.record.len().checked_sub(2)?).ok()? }
                }
                Step::Record(_) => Type::Other,
            };
            self.types.push(one);
        }
    }

    fn constants(&mut self, mut block: Block) -> Option<()> {
        const OF_TYPE: u32 = 1;
        const NULL: u32 = 2;
        const UNDEFINED: u32 = 3;
        const INTEGER: u32 = 4;
        const AGGREGATE: u32 = 7;
        loop {
            let one = match self.bits.step(&block, &mut self.record)? {
                Step::End => return Some(()),
                Step::Abbreviation(one) => {
                    block.abbreviations.push(one);
                    continue;
                }
                Step::Block { words, .. } => {
                    self.bits.skip(words)?;
                    continue;
                }
                Step::Record(OF_TYPE) => continue,
                Step::Record(NULL) => Known::Number(0),
                Step::Record(UNDEFINED) => Known::Undefined,
                Step::Record(INTEGER) => {
                    let of = *self.record.first()?;
                    let value = of >> 1;
                    Known::Number(if of & 1 == 0 { value } else { value.wrapping_neg() } as u32)
                }
                Step::Record(AGGREGATE) => {
                    let from = u32::try_from(self.fields.len()).ok()?;
                    let count = u32::try_from(self.record.len()).ok()?;
                    for &id in &self.record {
                        self.fields.push(u32::try_from(id).ok()?);
                    }
                    Known::Fields { from, count }
                }
                Step::Record(_) => Known::Nothing,
            };
            self.values.push(one);
        }
    }

    fn function(&mut self, mut block: Block) -> Option<()> {
        let Type::Function { takes, .. } = self.bodies.pop_front()? else { return None };
        let outside = self.values.len();
        self.values.resize(outside + takes as usize, Known::Nothing);
        loop {
            match self.bits.step(&block, &mut self.record)? {
                Step::End => break,
                Step::Abbreviation(one) => block.abbreviations.push(one),
                Step::Block { id: CONSTANTS, width, .. } => self.constants(self.inside(CONSTANTS, width))?,
                Step::Block { words, .. } => self.bits.skip(words)?,
                Step::Record(code) => {
                    if let Some(made) = self.instruction(code)? {
                        self.values.push(made);
                    }
                }
            }
        }
        self.values.truncate(outside);
        Some(())
    }

    fn back(&self, back: u64) -> Known {
        let back = usize::try_from(back).unwrap_or(0);
        match self.values.len().checked_sub(back) {
            Some(at) if back != 0 => self.values[at],
            _ => Known::Nothing,
        }
    }

    fn typed(&self, at: &mut usize) -> Option<Known> {
        let back = *self.record.get(*at)?;
        *at += 1;
        let now = self.values.len() as u64;
        if back == 0 || back > now {
            *at += 1;
            return Some(Known::Nothing);
        }
        Some(self.back(back))
    }

    fn instruction(&mut self, code: u32) -> Option<Option<Known>> {
        const BINARY: u32 = 2;
        const SELECTS: [u32; 2] = [5, 29];
        const RETURN: u32 = 10;
        const PHI: u32 = 16;
        const EXTRACT: u32 = 26;
        const INSERT: u32 = 27;
        const CALL: u32 = 34;
        const STORES: [u32; 4] = [24, 42, 44, 45];
        let lists = |known: Known| matches!(known, Known::Lists);
        match code {
            BINARY => {
                let mut at = 0;
                let left = self.typed(&mut at)?;
                let right = self.back(*self.record.get(at)?);
                Some(Some(together(self.field(at + 1)?, left, right)))
            }
            EXTRACT => {
                let mut at = 0;
                let of = self.typed(&mut at)?;
                let part = self.field(at)?;
                Some(Some(match of {
                    Known::Row(row) if part < 4 => Known::Word { word: row.checked_mul(4)? + part, plus: 0 },
                    Known::ZeroRow if part == 0 => Known::Number(0),
                    of if lists(of) => return None,
                    _ => Known::Nothing,
                }))
            }
            CALL => self.call(),
            PHI => {
                let one = |pair: &[u64]| {
                    let back = pair[0] >> 1;
                    pair[0] & 1 == 0 && lists(self.back(back))
                };
                if self.record.get(1..)?.chunks(2).any(one) {
                    return None;
                }
                Some(Some(Known::Nothing))
            }
            code if SELECTS.contains(&code) => {
                let mut at = 0;
                let first = self.typed(&mut at)?;
                if lists(first) || lists(self.back(*self.record.get(at)?)) {
                    return None;
                }
                Some(Some(Known::Nothing))
            }
            code if STORES.contains(&code) || matches!(code, RETURN | INSERT) => {
                let mut at = 0;
                while at < self.record.len().min(2) {
                    if lists(self.typed(&mut at)?) {
                        return None;
                    }
                }
                Some((code == INSERT).then_some(Known::Nothing))
            }
            3 | 4 | 6..=9 | 19 | 20 | 23 | 28 | 30 | 37 | 38 | 41 | 43 | 46 => Some(Some(Known::Nothing)),
            1 | 11 | 12 | 15 | 33 | 35 | 36 => Some(None),
            _ => None,
        }
    }

    fn call(&mut self) -> Option<Option<Known>> {
        const EXPLICIT_TYPE: u64 = 1 << 15;
        const FAST_MATH: u64 = 1 << 17;
        let how = *self.record.get(1)?;
        if how & EXPLICIT_TYPE == 0 || how & FAST_MATH != 0 {
            return None;
        }
        let Type::Function { gives, takes } = *self.types.get(self.field(2)? as usize)? else { return None };
        let mut at = 3;
        let declared = matches!(self.typed(&mut at)?, Known::Declared);
        let arguments = self.record.get(at..)?;
        if arguments.len() != takes as usize {
            return None;
        }
        let argument = |i: usize| arguments.get(i).map_or(Known::Nothing, |&back| self.back(back));
        let made = match argument(0) {
            Known::Number(217) if declared => self.handle(argument(1), argument(2))?,
            Known::Number(216) if declared => argument(1),
            Known::Number(59) if declared => match (argument(1), argument(2)) {
                (Known::Words, Known::Number(row)) => Known::Row(row),
                (Known::Zeros, Known::Number(0)) => Known::ZeroRow,
                _ => Known::Nothing,
            },
            Known::Number(139) if declared && matches!(argument(1), Known::Lists) => {
                let (Known::Place { word, byte }, Known::Undefined, Known::Number(mask @ 1..=15)) =
                    (argument(2), argument(3), argument(4))
                else {
                    return None;
                };
                if !byte.is_multiple_of(4) {
                    return None;
                }
                for part in (0..4).filter(|part| mask & 1 << part != 0) {
                    self.read.push((word, byte / 4 + part));
                }
                Known::Nothing
            }
            Known::Number(57 | 160) if declared => return None,
            _ if (0..arguments.len()).any(|i| matches!(argument(i), Known::Lists)) => return None,
            _ => Known::Nothing,
        };
        Some(gives.then_some(made))
    }

    fn handle(&self, bound: Known, index: Known) -> Option<Known> {
        let [low, high, space, class] = match bound {
            Known::Number(0) => [0; 4],
            Known::Fields { from, count: 4 } => {
                let mut fields = [0; 4];
                for (i, field) in fields.iter_mut().enumerate() {
                    let id = *self.fields.get(from as usize + i)?;
                    let Known::Number(number) = *self.values.get(id as usize)? else { return None };
                    *field = number;
                }
                fields
            }
            _ => return None,
        };
        let index = match index {
            Known::Number(index) => Some(index),
            _ => None,
        };
        let tables = u32::from(SLOT_TABLES);
        Some(match (class, space) {
            (SRV_CLASS, ROOT_CBV_SPACE) if (low..=high).contains(&tables) => match index {
                Some(index) if index == tables => Known::Lists,
                Some(_) => Known::Nothing,
                None => return None,
            },
            (CBV_CLASS, USER_DATA_SPACE) if index == Some(0) => Known::Words,
            (CBV_CLASS, ZERO_WORD_SPACE) if index == Some(0) => Known::Zeros,
            _ => Known::Nothing,
        })
    }
}

fn together(how: u32, left: Known, right: Known) -> Known {
    const ADD: u32 = 0;
    const SUBTRACT: u32 = 1;
    const MULTIPLY: u32 = 2;
    const LEFT: u32 = 7;
    const RIGHT: u32 = 8;
    const AND: u32 = 10;
    const TO_PLACES: u32 = !0 >> 5 << 2;
    let (left, right) = match (left, right) {
        (Known::Number(_), Known::Number(_)) => (left, right),
        (Known::Number(_), _) if matches!(how, ADD | MULTIPLY | AND) => (right, left),
        _ => (left, right),
    };
    let Known::Number(number) = right else { return Known::Nothing };
    let whole = |plus: u32| plus < 1 << 31 && plus.is_multiple_of(32);
    match (how, left) {
        (ADD, Known::Number(left)) => Known::Number(left.wrapping_add(number)),
        (SUBTRACT, Known::Number(left)) => Known::Number(left.wrapping_sub(number)),
        (MULTIPLY, Known::Number(left)) => Known::Number(left.wrapping_mul(number)),
        (ADD, Known::Word { word, plus }) => Known::Word { word, plus: plus.wrapping_add(number) },
        (SUBTRACT, Known::Word { word, plus }) => Known::Word { word, plus: plus.wrapping_sub(number) },
        (ADD, Known::Entry { word, entry }) if number < 1 << 27 => Known::Entry { word, entry: entry + number },
        (ADD, Known::Place { word, byte }) if number < 1 << 29 => Known::Place { word, byte: byte + number },
        (RIGHT, Known::Word { word, plus }) if number == 5 && whole(plus) => Known::Entry { word, entry: plus >> 5 },
        (RIGHT, Known::Word { word, plus }) if number == 3 && whole(plus) => Known::Eighth { word, plus },
        (AND, Known::Eighth { word, plus }) if number == TO_PLACES => Known::Place { word, byte: plus >> 5 << 2 },
        (LEFT, Known::Entry { word, entry }) if number == 2 && entry < 1 << 28 => Known::Place { word, byte: entry << 2 },
        (MULTIPLY, Known::Entry { word, entry }) if number == 4 && entry < 1 << 28 => Known::Place { word, byte: entry << 2 },
        _ => Known::Nothing,
    }
}

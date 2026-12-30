// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const SAME_FOR_THE_WAVE: [u32; 11] = [94, 112, 113, 114, 115, 116, 117, 118, 119, 120, 135];

enum Made {
    Common,
    Apart,
    Of(Vec<usize>),
    Met(Vec<usize>),
    Place { index: usize, own: bool },
}

struct Body {
    first: usize,
    made: Vec<Made>,
}

impl Body {
    fn at(&self, value: usize) -> Option<usize> {
        value.checked_sub(self.first).filter(|&at| at < self.made.len())
    }

    fn apart(&self) -> Vec<bool> {
        let mut apart: Vec<bool> = self.made.iter().map(|made| matches!(made, Made::Apart)).collect();
        loop {
            let mut more = false;
            for (at, made) in self.made.iter().enumerate() {
                let from = match made {
                    Made::Of(from) | Made::Met(from) => from.as_slice(),
                    Made::Place { index, .. } => std::slice::from_ref(index),
                    Made::Common | Made::Apart => continue,
                };
                if !apart[at] && from.iter().any(|&from| self.at(from).is_some_and(|from| apart[from])) {
                    apart[at] = true;
                    more = true;
                }
            }
            if !more {
                return apart;
            }
        }
    }

    fn unmarked(&self) -> Vec<usize> {
        let places = || {
            self.made.iter().enumerate().filter_map(|(at, made)| match *made {
                Made::Place { index, own } => Some((self.first + at, index, own)),
                _ => None,
            })
        };
        let own: Vec<usize> = places().filter(|place| place.2).map(|place| place.1).collect();
        let met = |index: usize| match self.at(index).map(|at| &self.made[at]) {
            Some(Made::Met(from)) => from.as_slice(),
            _ => &[],
        };
        let apart = self.apart();
        let told = |index: usize| {
            self.at(index).is_some_and(|at| apart[at])
                || own.contains(&index)
                || met(index).iter().any(|from| own.contains(from))
        };
        places().filter(|&(_, index, own)| !own && told(index)).map(|place| place.0).collect()
    }

    fn marked(&self) -> usize {
        self.made.iter().filter(|made| matches!(made, Made::Place { own: true, .. })).count()
    }
}

fn bodies(code: &[u8]) -> Option<Vec<Body>> {
    let container = Container::parse(code).ok()?;
    let program = DxilProgram::parse(container.part(FourCC::DXIL)?.data).ok()?;
    let mut program = Program {
        bits: Bits::of(program.bitcode),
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
    let Step::Block { id: MODULE, width, .. } = program.bits.step(&outer, &mut program.record)? else { return None };
    let mut block = program.inside(MODULE, width);
    let mut read = Vec::new();
    loop {
        match program.bits.step(&block, &mut program.record)? {
            Step::End => return program.bodies.is_empty().then_some(read),
            Step::Abbreviation(one) => block.abbreviations.push(one),
            Step::Block { id: BLOCK_INFO, width, .. } => program.block_info(Block { width, abbreviations: Vec::new() })?,
            Step::Block { id: TYPES, width, .. } => program.types(program.inside(TYPES, width))?,
            Step::Block { id: CONSTANTS, width, .. } => program.constants(program.inside(CONSTANTS, width))?,
            Step::Block { id: FUNCTION, width, .. } => read.push(body(&mut program, width)?),
            Step::Block { words, .. } => program.bits.skip(words)?,
            Step::Record(7) => program.values.push(Known::Nothing),
            Step::Record(8) => {
                let mut of = *program.types.get(program.field(0)? as usize)?;
                if let Type::Pointer(to) = of {
                    of = *program.types.get(to as usize)?;
                }
                if program.field(2)? == 0 {
                    program.bodies.push_back(of);
                }
                program.values.push(Known::Declared);
            }
            Step::Record(_) => {}
        }
    }
}

fn body(program: &mut Program, width: u32) -> Option<Body> {
    let Type::Function { takes, .. } = program.bodies.pop_front()? else { return None };
    let outside = program.values.len();
    program.values.resize(outside + takes as usize, Known::Nothing);
    let mut block = program.inside(FUNCTION, width);
    let mut body = Body { first: 0, made: Vec::new() };
    loop {
        match program.bits.step(&block, &mut program.record)? {
            Step::End => break,
            Step::Abbreviation(one) => block.abbreviations.push(one),
            Step::Block { id: CONSTANTS, width, .. } => program.constants(program.inside(CONSTANTS, width))?,
            Step::Block { words, .. } => program.bits.skip(words)?,
            Step::Record(code) => {
                if let Some(made) = made(program, code)? {
                    if body.made.is_empty() {
                        body.first = program.values.len();
                    }
                    body.made.push(made);
                    program.values.push(Known::Nothing);
                }
            }
        }
    }
    program.values.truncate(outside);
    Some(body)
}

fn made(program: &Program, code: u32) -> Option<Option<Made>> {
    let record = program.record.as_slice();
    let now = program.values.len();
    let value = |back: u64| (now as u32).wrapping_sub(back as u32) as usize;
    let typed = |at: &mut usize| {
        let value = value(*record.get(*at)?);
        *at += if value < now { 1 } else { 2 };
        Some(value)
    };
    let mut at = 0;
    Some(Some(match code {
        2 | 28 => Made::Of(vec![typed(&mut at)?, value(*record.get(at)?)]),
        3 | 20 | 26 => Made::Of(vec![typed(&mut at)?]),
        27 => Made::Of(vec![typed(&mut at)?, typed(&mut at)?]),
        29 => {
            let one = typed(&mut at)?;
            let other = value(*record.get(at)?);
            at += 1;
            Made::Of(vec![one, other, typed(&mut at)?])
        }
        43 => {
            at = 2;
            let mut from = Vec::new();
            while at < record.len() {
                from.push(typed(&mut at)?);
            }
            Made::Of(from)
        }
        16 => {
            let from = |pair: &[u64]| {
                let apart = (pair[0] >> 1) as usize;
                if pair[0] & 1 == 0 { now.wrapping_sub(apart) } else { now + apart }
            };
            Made::Met(record.get(1..)?.chunks_exact(2).map(from).collect())
        }
        34 => {
            let after = 2 + usize::from(record.get(1)? & 1 << 17 != 0);
            let Type::Function { gives, .. } = *program.types.get(program.field(after)? as usize)? else { return None };
            let given = record.get(after + 2..)?;
            let number = |i: usize| match given.get(i).map(|&back| program.back(back)) {
                Some(Known::Number(number)) => Some(number),
                _ => None,
            };
            let place = |index: usize| Some(Made::Place { index: value(*given.get(index)?), own: number(3) != Some(0) });
            if !gives {
                return Some(None);
            }
            match number(0) {
                Some(57 | 160) => return None,
                Some(217) => place(2)?,
                Some(218) => place(1)?,
                Some(code) if SAME_FOR_THE_WAVE.contains(&code) => Made::Common,
                Some(6..=56 | 59 | 62 | 63 | 65 | 66 | 68 | 72..=74 | 124..=134 | 139 | 216) => {
                    Made::Of(given[1..].iter().map(|&back| value(back)).collect())
                }
                _ => Made::Apart,
            }
        }
        4..=9 | 19 | 23 | 30 | 37 | 38 | 41 | 46 | 56..=59 => Made::Apart,
        1 | 10..=12 | 15 | 24 | 31 | 33 | 35 | 36 | 42 | 44 | 45 => return Some(None),
        _ => return None,
    }))
}

#[test]
fn no_program_of_ours_forgets_that_a_place_of_the_heap_differs_between_the_lanes() {
    let shaders = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders");
    let mut folders = vec![shaders.join("replace-dxil"), shaders.join("by-hand")];
    let (mut programs, mut marked, mut forgotten) = (0, 0, Vec::new());
    while let Some(folder) = folders.pop() {
        for file in std::fs::read_dir(&folder).unwrap() {
            let path = file.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|kind| kind == "dxil") {
                let read = bodies(&std::fs::read(&path).unwrap());
                let read = read.unwrap_or_else(|| panic!("{} is not read", path.display()));
                assert!(!read.is_empty(), "{} holds no program", path.display());
                programs += 1;
                marked += read.iter().map(Body::marked).sum::<usize>();
                forgotten.extend(read.iter().flat_map(Body::unmarked).map(|at| format!("{} %{at}", path.display())));
            }
        }
    }
    assert!(programs > 120 && marked > 1000, "{programs} programs, {marked} marks");
    assert!(forgotten.is_empty(), "{forgotten:#?}");
}

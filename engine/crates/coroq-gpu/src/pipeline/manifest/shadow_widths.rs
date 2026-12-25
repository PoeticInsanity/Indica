// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};

use super::format::{Batch, Builder, Normalized, Sub};

const MESH: u8 = 7;
const RASTERIZER: u8 = 10;
const CULL: usize = 1;
const CLAMP: usize = 4;
const SLOPE: usize = 5;
const TWO_SIDED: u32 = 1;
const ONE_SIDED: u32 = 3;
const WIDTHS: [u16; 5] = [1024, 1280, 1536, 2048, 4096];

type Bias = [u32; 2];

#[derive(Default)]
struct Program<'a> {
    one_sided: BTreeMap<Bias, &'a Normalized>,
    two_sided: BTreeMap<Bias, &'a Normalized>,
}

impl Program<'_> {
    fn missing(&self) -> Vec<Normalized> {
        let alike = |(bias, met): (&Bias, &&Normalized)| {
            self.one_sided.get(bias).is_some_and(|one| two_sided(one) == **met)
        };
        if !self.two_sided.iter().all(alike) {
            return Vec::new();
        }
        let mut asked = BTreeSet::new();
        for &bias in self.one_sided.keys() {
            let widths = WIDTHS.map(|width| at_width(bias, width));
            if widths.iter().all(|b| self.one_sided.contains_key(b)) && widths.iter().any(|b| self.two_sided.contains_key(b)) {
                asked.extend(widths);
            }
        }
        asked.iter().filter(|b| !self.two_sided.contains_key(*b)).map(|b| two_sided(self.one_sided[b])).collect()
    }
}

fn rasterizer(n: &Normalized) -> Option<&[u32]> {
    n.state.iter().flatten().find_map(|sub| match sub {
        Sub::Fields(RASTERIZER, values) => Some(&values[..]),
        _ => None,
    })
}

fn two_sided(n: &Normalized) -> Normalized {
    let mut n = n.clone();
    for sub in n.state.iter_mut().flatten() {
        if let Sub::Fields(RASTERIZER, values) = sub {
            values[CULL] = TWO_SIDED;
        }
    }
    n
}

fn at_width(bias: Bias, width: u16) -> Bias {
    bias.map(|v| (f32::from_bits(v) * (1024.0 / f32::from(width))).to_bits())
}

pub(super) fn complete(builder: &mut Builder, drawn: usize) -> usize {
    let records = builder.records();
    let mut programs: BTreeMap<u64, Program<'_>> = BTreeMap::new();
    for n in &records {
        let &[(MESH, program)] = &n.shaders[..] else { continue };
        let Some(values) = rasterizer(n).filter(|values| values[SLOPE] != 0) else { continue };
        let program = programs.entry(program).or_default();
        let bias = [values[CLAMP], values[SLOPE]];
        match values[CULL] {
            ONE_SIDED => program.one_sided.insert(bias, n),
            TWO_SIDED => program.two_sided.insert(bias, n),
            _ => None,
        };
    }
    let missing: Vec<Normalized> = programs.values().flat_map(Program::missing).collect();
    for (rank, n) in (drawn..).zip(&missing) {
        let (at, _) = builder.push_at(n, Batch::Unknown);
        builder.mark(at).drawn = Some(rank as u32);
    }
    missing.len()
}

#[cfg(test)]
mod tests;

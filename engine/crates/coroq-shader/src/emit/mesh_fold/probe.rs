// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use super::super::bitcode::interp::lanes::{self, Group, Outputs, Stopped};
use super::super::bitcode::mesh_fold as fold;
use super::super::bitcode::mesh_fold::probe::{Served, WINDOW, made_twice};
use super::super::bitcode::{Attr, Bin, Cast, Module, Rmw, Term, V, code, pred};
use super::super::container::{self, SigElement};
use super::super::shader::{Mesh, SLOT_MEMORY, Shader, flags};
use super::super::{HostShader, exact_check, translate};
use super::{Folded, without};
use crate::{Container, FourCC};

pub const RECORD_SLOT: u8 = 249;
const PLACES: u32 = 128;
const HEADER: u32 = 4;
const COUNT_BITS: u32 = 12;
const SIZE_BITS: u32 = 7;
const POSITION: u8 = 3;
const TINY: f32 = 1.0 / 4096.0;
const UAVS_AT_EVERY_STAGE: (u64, u8) = (1 << 16, 1 << 2);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compared {
    pub groups: u32,
    pub unfinished: u32,
    pub empty: u32,
    pub fewer: u32,
    pub values: u64,
    pub vertices: u64,
    pub unlike: u64,
    pub triangles: u64,
    pub shown: u64,
    pub stray: u64,
    pub apart: u32,
    pub unwritten: u32,
    pub waves: [u64; 2],
    pub issued: [u64; 2],
    pub reads: [u64; 2],
}

fn made(f: impl FnOnce() -> Result<HostShader, crate::ShaderError>) -> Result<Module, String> {
    let (shader, kept) = exact_check::capture(f);
    let shader = shader.map_err(|e| e.to_string())?;
    exact_check::module_of(kept, &shader.dxil).ok_or_else(|| "the module was not kept".to_owned())
}

pub fn same(container: &[u8], seeds: Range<u32>, lanes: u32) -> Result<Compared, String> {
    let old = made(|| without(|| translate(container)))?;
    super::take_said();
    let new = made(|| translate(container))?;
    let Some(Ok(folded)) = super::take_said() else { return Err("not folded".into()) };
    ASKS_ONLY.set(true);
    let asks = made(|| translate(container));
    ASKS_ONLY.set(false);
    let asks = asks?;
    let mut out = Compared::default();
    for seed in seeds {
        let group = Group { threads: PLACES, lanes, number: seed.wrapping_mul(0x9e37) % 1021, loose: None, served: None };
        let seed = u64::from(seed);
        let asked = if folded.fixed.is_some() {
            None
        } else {
            match lanes::run(&asks, seed, group) {
                Ok(out) => Some(*out.asked.get(&0).ok_or_else(|| format!("seed {seed}: the first thread asks for nothing"))?),
                Err(Stopped::Running) => {
                    out.unfinished += 1;
                    continue;
                }
                Err(Stopped::Fault(why)) => return Err(format!("seed {seed}: as asked: {why}")),
            }
        };
        compare(&old, &new, seed, group, asked, &mut out).map_err(|e| format!("seed {seed}: {e}"))?;
    }
    Ok(out)
}

pub const IN_VAIN: &str = "known when compiled to output nothing, and its writes are still there";

pub struct Told {
    pub known: [Option<u64>; 2],
    pub outputs: u32,
}

impl Told {
    pub fn writes_in_vain(&self) -> bool {
        self.outputs > 0 && self.known.contains(&Some(0))
    }
}

pub fn counts_told(container: &[u8], folded: bool) -> Result<Option<Told>, String> {
    super::take_said();
    let of = || made(|| translate(container));
    let m = if folded { of() } else { without(of) }?;
    if folded && !matches!(super::take_said(), Some(Ok(_))) {
        return Ok(None);
    }
    told(&m, if folded { fold::LANES } else { PLACES }).map(Some)
}

fn told(m: &Module, threads: u32) -> Result<Told, String> {
    let (known, outputs) = m.counts_known().ok_or("no counts")?;
    if known.iter().all(|&(known, number)| !known || number.is_some()) {
        return Ok(Told { known: known.map(|(_, number)| number.map(|n| n as u64)), outputs });
    }
    let group = Group { threads, lanes: fold::LANES, number: 1, loose: None, served: None };
    let out = lanes::run(m, 1, group).map_err(|e| format!("{e:?}"))?;
    let counts = out.counts.ok_or("no counts")?;
    Ok(Told { known: [0, 1].map(|k| known[k].0.then_some(counts[k])), outputs })
}

fn compare(
    old: &Module,
    new: &Module,
    seed: u64,
    group: Group,
    asked: Option<u64>,
    into: &mut Compared,
) -> Result<(), String> {
    let run = |m: &Module, group: Group, which: &str| match lanes::run(m, seed, group) {
        Ok(out) => Ok(Some(out)),
        Err(Stopped::Running) => Ok(None),
        Err(Stopped::Fault(why)) => Err(format!("{which}: {why}")),
    };
    let a = run(old, Group { loose: None, ..group }, "old")?;
    let b = run(new, Group { threads: fold::LANES, ..group }, "folded")?;
    let (Some(a), Some(b)) = (a, b) else {
        into.unfinished += 1;
        return Ok(());
    };
    into.groups += 1;
    for (k, out) in [&a, &b].into_iter().enumerate() {
        into.waves[k] += u64::from(out.waves);
        into.issued[k] += out.issued;
        into.reads[k] += out.reads;
    }
    let (Some(said), Some([v, p])) = (a.counts, b.counts) else {
        return Err(format!("counts {:?} and {:?}", a.counts, b.counts));
    };
    if v > said[0] || p > said[1] {
        return Err(format!("counts {said:?}, folded {v}, {p}"));
    }
    let asked = asked.map(|word| [0, COUNT_BITS].map(|bits| word >> bits & ((1 << COUNT_BITS) - 1)));
    if let Some([vertices, primitives]) = asked {
        let slots = vertices.max(primitives).next_multiple_of(fold::LANES.into()).min(group.threads.into());
        if [v, p] != said.map(|most| most.min(slots)) {
            return Err(format!("counts asked {vertices}, {primitives}, folded {v}, {p}"));
        }
    }
    if let Some((at, x)) = a.triangles.iter().find(|(at, x)| (p..said[1]).contains(at) && !nothing(x)) {
        if asked.is_none_or(|n| *at < n[1]) {
            return Err(format!("triangle {at} is gone: {x:?}, counts {said:?}, folded {v}, {p}"));
        }
        into.apart += 1;
    }
    into.empty += u32::from(v == 0 && p == 0);
    into.fewer += u32::from([v, p] != said);
    let within = |c: &[u64; 5]| c[4] < if c[0] == code::MESH_VERTEX as u64 { v } else { p };
    if let Some(cell) = b.cells.keys().find(|c| !within(c)) {
        return Err(format!("the folded program writes output {cell:?}, beyond its counts {v}, {p}"));
    }
    if let Some(at) = b.triangles.keys().find(|at| **at >= p) {
        return Err(format!("the folded program writes triangle {at}, beyond the {p} announced"));
    }
    let kept = |out: &Outputs| -> (BTreeMap<[u64; 5], u64>, BTreeMap<u64, [u64; 3]>) {
        (
            out.cells.iter().filter(|(c, _)| within(c)).map(|(c, x)| (*c, *x)).collect(),
            out.triangles.iter().filter(|(at, _)| **at < p).map(|(at, c)| (*at, *c)).collect(),
        )
    };
    let (a, b) = (kept(&a), kept(&b));
    if let Some((cell, x)) = a.0.iter().find(|(c, x)| b.0.get(*c) != Some(x)) {
        return Err(format!("output {cell:?}: {x:#x}, folded {:x?}", b.0.get(cell)));
    }
    if let Some((at, x)) = a.1.iter().find(|(c, x)| b.1.get(*c) != Some(x)) {
        return Err(format!("triangle {at}: {x:?}, folded {:?}", b.1.get(at)));
    }
    if a.0.len() != b.0.len() || a.1.len() != b.1.len() {
        return Err("the folded program writes more".into());
    }
    if b.1.len() as u64 != p {
        return Err(format!("{p} triangles announced, folded {} written", b.1.len()));
    }
    into.unwritten += u32::from(!every_place_written(&a.0, [v, p]));
    into.values += a.0.len() as u64;
    into.vertices += v;
    into.unlike += unlike_vertices(&a.0) as u64;
    into.triangles += a.1.len() as u64;
    into.shown += a.1.values().filter(|x| !nothing(x) && x.iter().all(|&c| c < v)).count() as u64;
    into.stray += a.1.values().filter(|x| !nothing(x) && x.iter().any(|&c| c >= v)).count() as u64;
    Ok(())
}

fn unlike_vertices(cells: &BTreeMap<[u64; 5], u64>) -> usize {
    let mut each: BTreeMap<u64, Vec<([u64; 3], u64)>> = BTreeMap::new();
    for (&[_, id, row, col, at], &x) in cells.iter().filter(|(c, _)| c[0] == code::MESH_VERTEX as u64) {
        each.entry(at).or_default().push(([id, row, col], x));
    }
    each.into_values().collect::<BTreeSet<_>>().len()
}

fn every_place_written(cells: &BTreeMap<[u64; 5], u64>, places: [u64; 2]) -> bool {
    let mut written: BTreeMap<[u64; 4], u64> = BTreeMap::new();
    for &[of, id, row, col, _] in cells.keys() {
        *written.entry([of, id, row, col]).or_default() += 1;
    }
    written.iter().all(|(cell, &n)| n == places[usize::from(cell[0] != code::MESH_VERTEX as u64)])
}

fn nothing(corners: &[u64; 3]) -> bool {
    corners[0] == corners[1] || corners[1] == corners[2] || corners[2] == corners[0]
}

struct Maker {
    s: Shader,
    state: u64,
    block: usize,
    common: Vec<V>,
    own: Vec<V>,
    data: V,
    ends: bool,
    lanes: bool,
}

struct Made {
    s: Shader,
    threads: u32,
}

impl Maker {
    fn roll(&mut self, n: usize) -> usize {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.state ^ self.state >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ z >> 31) % n as u64) as usize
    }

    fn number(&mut self, n: u32) -> V {
        self.s.m.i32(n)
    }

    fn pick(&mut self, own: bool) -> V {
        if own && self.roll(3) != 0 {
            let k = self.roll(self.own.len());
            return self.own[k];
        }
        if self.common.is_empty() || self.roll(6) == 0 {
            let n = self.roll(200) as u32;
            return self.number(n);
        }
        let k = self.roll(self.common.len());
        self.common[k]
    }

    fn keep(&mut self, v: V, own: bool) {
        if own { self.own.push(v) } else { self.common.push(v) }
    }

    fn and(&mut self, v: V, mask: u32) -> V {
        let mask = self.number(mask);
        self.s.m.bin(self.block, Bin::And, v, mask)
    }

    fn math(&mut self, own: bool) {
        let (a, b) = (self.pick(own), self.pick(own));
        let op = [Bin::Add, Bin::Sub, Bin::Mul, Bin::And, Bin::Or, Bin::Xor][self.roll(6)];
        let v = self.s.m.bin(self.block, op, a, b);
        self.keep(v, own);
    }

    fn load(&mut self, own: bool) {
        let at = self.pick(own);
        self.load_at(at, own);
    }

    fn load_at(&mut self, at: V, own: bool) {
        let at = self.and(at, 0xffc);
        let i32t = self.s.t.i32;
        let ret = self.s.m.named_struct("dx.types.ResRet.i32", vec![i32t; 5]);
        let args = [self.data, at, self.s.m.undef(i32t), self.s.m.i8(3), self.s.m.i32(4)];
        let r = self.s.op(self.block, "rawBufferLoad.i32", Attr::ReadOnly, ret, 139, &args);
        for k in 0..2 {
            let v = self.s.m.extract(self.block, r, k);
            self.keep(v, own);
        }
    }

    fn first(&mut self, x: V) -> V {
        self.s.flags |= flags::WAVE_OPS;
        let i32t = self.s.t.i32;
        self.s.op(self.block, "waveReadLaneFirst.i32", Attr::NoUnwind, i32t, 118, &[x])
    }

    fn turns(&mut self) {
        let x = self.pick(true);
        let x = self.and(x, 7);
        let [head, then, again, after] = [0; 4].map(|_| self.s.m.new_block());
        self.s.m.terminate(self.block, Term::Br(head));
        self.block = head;
        let f = self.first(x);
        let mine = self.s.m.cmp(head, pred::EQ, f, x);
        self.s.m.terminate(head, Term::CondBr(mine, then, again));
        self.s.m.terminate(again, Term::Br(head));
        self.block = then;
        self.common.push(f);
        let was = self.common.len();
        self.load(false);
        let made: Vec<V> = self.common.drain(was - 1..).skip(1).collect();
        self.s.m.terminate(self.block, Term::Br(after));
        self.block = after;
        self.own.extend(made);
    }

    fn condition(&mut self, own: bool) -> V {
        let a = self.pick(own);
        let a = self.and(a, 15);
        let k = self.roll(16) as u32;
        let k = self.number(k);
        let p = [pred::IULT, pred::EQ, pred::IUGT, pred::NE][self.roll(4)];
        self.s.m.cmp(self.block, p, a, k)
    }

    fn some(&mut self, own: bool, depth: u32) {
        for _ in 0..self.roll(4) {
            self.statement(own, depth);
        }
    }

    fn branch(&mut self, own: bool, side: &dyn Fn(&mut Self)) {
        let c = self.condition(own);
        let [then, other, join] = [0; 3].map(|_| self.s.m.new_block());
        let two = self.roll(2) == 0;
        self.s.m.terminate(self.block, Term::CondBr(c, then, if two { other } else { join }));
        let mut came = Vec::new();
        if !two {
            self.s.m.terminate(other, Term::Ret);
            came.push((self.pick(false), self.pick(true), self.block));
        }
        let mark = (self.common.len(), self.own.len());
        for b in [then, other].into_iter().take(1 + usize::from(two)) {
            self.block = b;
            side(self);
            came.push((self.pick(false), self.pick(true), self.block));
            self.s.m.terminate(self.block, Term::Br(join));
            self.common.truncate(mark.0);
            self.own.truncate(mark.1);
        }
        self.block = join;
        let i32t = self.s.t.i32;
        if !own {
            let phi = self.s.m.phi(join, i32t);
            self.s.m.set_phi(phi, came.iter().map(|c| (c.0, c.2)).collect());
            self.common.push(phi);
        }
        if own || self.roll(2) == 0 {
            let phi = self.s.m.phi(join, i32t);
            self.s.m.set_phi(phi, came.iter().map(|c| (c.1, c.2)).collect());
            self.own.push(phi);
        }
    }

    fn view(&mut self) {
        let index = self.pick(false);
        let index = self.and(index, 255);
        let h = self.s.heap_handle(self.block, index, false, false, (11, 0));
        let data = std::mem::replace(&mut self.data, h);
        self.load(true);
        self.load(false);
        self.data = data;
    }

    fn start(&mut self, thread: V, outputs: bool, depth: u32) {
        match self.roll(10) {
            0 => self.math(true),
            1 => self.load(true),
            2 => self.view(),
            3 if self.lanes => {
                let x = self.pick(true);
                let f = self.first(x);
                self.own.push(f);
            }
            4 | 5 if outputs => {
                let own = self.roll(2) == 0;
                let (v, col) = (self.pick(own), self.roll(4) as u8);
                self.output(false, 1, col, v, thread);
            }
            6 | 7 if depth < 3 => self.branch(false, &|m| {
                for _ in 0..m.roll(4) {
                    m.start(thread, outputs, depth + 1);
                }
            }),
            _ => self.statement(false, depth.max(1)),
        }
    }

    fn rounds(&mut self, own: bool, depth: u32) {
        let n = self.pick(own);
        let n = self.and(n, 3);
        let start = self.pick(own);
        let (zero, one) = (self.number(0), self.number(1));
        let i32t = self.s.t.i32;
        let head = self.s.m.new_block();
        let from = self.block;
        self.s.m.terminate(from, Term::Br(head));
        let (k, sum) = (self.s.m.phi(head, i32t), self.s.m.phi(head, i32t));
        self.block = head;
        let mark = (self.common.len(), self.own.len());
        self.keep(k, own);
        self.keep(sum, own);
        let ends = std::mem::replace(&mut self.ends, false);
        self.some(own, depth + 1);
        self.ends = ends;
        let add = self.pick(own);
        let next_sum = self.s.m.bin(self.block, Bin::Add, sum, add);
        let next = self.s.m.bin(self.block, Bin::Add, k, one);
        let more = self.s.m.cmp(self.block, pred::IULT, next, n);
        let after = self.s.m.new_block();
        self.s.m.terminate(self.block, Term::CondBr(more, head, after));
        self.s.m.set_phi(k, vec![(zero, from), (next, self.block)]);
        self.s.m.set_phi(sum, vec![(start, from), (next_sum, self.block)]);
        self.common.truncate(mark.0);
        self.own.truncate(mark.1);
        self.block = after;
        self.keep(next_sum, own);
    }

    fn end_early(&mut self) {
        let c = self.condition(true);
        let (end, on) = (self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(self.block, Term::CondBr(c, end, on));
        self.s.m.terminate(end, Term::Ret);
        self.block = on;
    }

    fn statement(&mut self, own: bool, depth: u32) {
        match self.roll(14) {
            0..=4 => self.math(own),
            5 | 6 => self.load(own),
            7 => self.load(false),
            8 | 9 if depth < 3 => self.branch(own, &|m| m.some(own, depth + 1)),
            10 if depth < 2 => self.rounds(own, depth),
            11 if own && self.lanes => {
                let x = self.pick(true);
                let f = self.first(x);
                self.own.push(f);
            }
            12 if own && depth < 2 => self.turns(),
            13 if own && self.ends => self.end_early(),
            _ => self.math(own),
        }
    }

    fn guarded(&mut self, thread: V, count: V, side: &dyn Fn(&mut Self)) {
        let c = self.s.m.cmp(self.block, pred::IULT, thread, count);
        let (then, join) = (self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(self.block, Term::CondBr(c, then, join));
        let mark = (self.common.len(), self.own.len());
        self.block = then;
        side(self);
        self.s.m.terminate(self.block, Term::Br(join));
        self.common.truncate(mark.0);
        self.own.truncate(mark.1);
        self.block = join;
    }

    fn output(&mut self, primitive: bool, id: u32, col: u8, v: V, thread: V) {
        let float = self.s.m.type_of(v) == self.s.t.f32;
        let (name, code) = match (primitive, float) {
            (false, true) => ("storeVertexOutput.f32", 171),
            (false, false) => ("storeVertexOutput.i32", 171),
            (true, true) => ("storePrimitiveOutput.f32", 172),
            (true, false) => ("storePrimitiveOutput.i32", 172),
        };
        let args = [self.number(id), self.number(0), self.s.m.i8(col), v, thread];
        let void = self.s.t.void;
        self.s.op(self.block, name, Attr::NoUnwind, void, code, &args);
    }

    fn vertex(&mut self, thread: V) {
        let f32t = self.s.t.f32;
        for col in 0..4u8 {
            let v = if col < 2 {
                let x = self.pick(true);
                let x = self.and(x, 63);
                let x = self.s.m.cast(self.block, Cast::UiToFp, x, f32t);
                let (scale, less) = (self.s.m.f32(0.03125f32.to_bits()), self.s.m.f32((-1.0f32).to_bits()));
                let x = self.s.m.bin(self.block, Bin::Mul, x, scale);
                self.s.m.bin(self.block, Bin::Add, x, less)
            } else {
                self.s.m.f32(if col == 2 { 0.5f32 } else { 1.0 }.to_bits())
            };
            self.output(false, 0, col, v, thread);
        }
        for col in 0..4u8 {
            let v = self.pick(true);
            self.output(false, 1, col, v, thread);
        }
    }

    fn triangle(&mut self, thread: V, vertices: V) {
        let less = self.number(u32::MAX);
        let last = self.s.m.bin(self.block, Bin::Add, vertices, less);
        let corners: Vec<V> = (0..3)
            .map(|_| {
                let x = self.pick(true);
                let x = self.and(x, 127);
                self.least(x, last)
            })
            .collect();
        self.indices(thread, &corners);
        if !self.s.prims.is_empty() {
            let v = self.pick(true);
            self.output(true, 0, 0, v, thread);
        }
    }

    fn indices(&mut self, thread: V, corners: &[V]) {
        let void = self.s.t.void;
        let args = [thread, corners[0], corners[1], corners[2]];
        self.s.op(self.block, "emitIndices", Attr::NoUnwind, void, 169, &args);
    }

    fn counts(&mut self, v: V, p: V) {
        let void = self.s.t.void;
        self.s.op(self.block, "setMeshOutputCounts", Attr::NoUnwind, void, 168, &[v, p]);
    }

    fn copy(&mut self, thread: V) -> V {
        let i32t = self.s.t.i32;
        let (one, all) = (self.number(1), self.number(u32::MAX));
        let most = [31, 127, 255][self.roll(3)];
        let each = self.pick(false);
        let each = self.and(each, most);
        let each = self.s.m.bin(self.block, Bin::Or, each, one);
        let copy = if self.roll(2) == 0 {
            self.s.m.bin(self.block, Bin::UDiv, thread, each)
        } else {
            let part = self.s.m.bin(self.block, Bin::UDiv, all, each);
            let pair = self.s.m.named_struct("dx.types.twoi32", vec![i32t; 2]);
            let product = self.s.op(self.block, "binaryWithTwoOuts.i32", Attr::ReadNone, pair, 42, &[thread, part]);
            let copy = self.s.m.extract(self.block, product, 0);
            let before = self.s.m.bin(self.block, Bin::Mul, copy, each);
            let left = self.s.m.bin(self.block, Bin::Sub, thread, before);
            let short = self.s.m.cmp(self.block, pred::IUGE, left, each);
            let next = self.s.m.bin(self.block, Bin::Add, copy, one);
            self.s.m.select(self.block, short, next, copy)
        };
        let step = self.number(2);
        self.s.m.bin(self.block, Bin::Shl, copy, step)
    }

    fn mix(&mut self) {
        let own = self.pick(true);
        let common = self.common[self.common.len() - 1];
        let mixed = self.s.m.bin(self.block, Bin::Add, own, common);
        self.own.push(mixed);
    }

    fn whole(&mut self, thread: V) {
        let n = self.number(PLACES);
        self.counts(n, n);
        let corners = [0; 3].map(|k| self.number(k));
        self.indices(thread, &corners);
    }

    fn least(&mut self, a: V, b: V) -> V {
        let i32t = self.s.t.i32;
        self.s.op(self.block, "binary.i32", Attr::ReadNone, i32t, 40, &[a, b])
    }

    fn sizes(&mut self, most: [u32; 2]) -> [V; 2] {
        let zero = self.number(0);
        let mut n = most.map(|most| {
            let x = self.pick(false);
            let x = self.and(x, 255);
            let most = self.number(most);
            self.least(x, most)
        });
        if self.roll(3) == 0 {
            let gone = self.condition(false);
            n = n.map(|n| self.s.m.select(self.block, gone, zero, n));
        }
        let none = self.s.m.cmp(self.block, pred::EQ, n[0], zero);
        n[1] = self.s.m.select(self.block, none, zero, n[1]);
        n
    }

    fn disguised(&mut self, v: V, thread: V) -> V {
        let far = self.and(thread, 1 << COUNT_BITS);
        let v = self.s.m.bin(self.block, Bin::Add, v, far);
        if self.lanes { self.first(v) } else { v }
    }

    fn nothing_yet(&mut self, thread: V, [v, p]: [V; 2]) {
        self.counts(v, p);
        let zero = self.number(0);
        self.guarded(thread, p, &|m| {
            m.indices(thread, &[zero; 3]);
            if !m.s.prims.is_empty() {
                m.output(true, 0, 0, zero, thread);
            }
        });
        self.guarded(thread, v, &|m| {
            let none = m.s.m.f32(0);
            for col in 0..4 {
                m.output(false, 0, col, none, thread);
                m.output(false, 1, col, zero, thread);
            }
        });
    }

    fn part_for_arithmetic(&mut self, counts: [V; 2], most: V, thread: V) -> [V; 2] {
        let far = self.and(thread, 1 << COUNT_BITS);
        let x = self.pick(false);
        let mut own = [counts[0], counts[1], x].map(|v| self.s.m.bin(self.block, Bin::Add, v, far));
        own[2] = self.and(own[2], 15);
        let k = self.roll(16) as u32;
        let k = self.number(k);
        let c = self.s.m.cmp(self.block, pred::IULT, own[2], k);
        let (from, then, join) = (self.block, self.s.m.new_block(), self.s.m.new_block());
        let past_it = if self.roll(3) == 0 { join } else { self.s.m.new_block() };
        let (yes, no) = if self.roll(2) == 0 { (then, past_it) } else { (past_it, then) };
        self.s.m.terminate(from, Term::CondBr(c, yes, no));
        let mark = self.own.len();
        if past_it != join {
            self.block = past_it;
            for _ in 0..self.roll(3) {
                self.math(true);
            }
        }
        let past = self.pick(true);
        self.own.truncate(mark);
        if past_it != join {
            self.s.m.terminate(past_it, Term::Br(join));
        }
        self.block = then;
        for _ in 0..1 + self.roll(5) {
            self.math(true);
        }
        match self.roll(6) {
            0 => self.load(true),
            1 => {
                let x = self.pick(true);
                let f = self.first(x);
                self.own.push(f);
            }
            _ => {}
        }
        let beside = [own[0], own[1]].map(|n| {
            let by = self.pick(false);
            let by = self.first(by);
            let by = self.and(by, 31);
            let one = self.number(1);
            let by = self.s.m.bin(self.block, Bin::Add, by, one);
            let n = self.s.m.bin(self.block, Bin::Add, n, by);
            self.least(n, most)
        });
        let kept = self.pick(true);
        self.own.truncate(mark);
        self.s.m.terminate(then, Term::Br(join));
        self.block = join;
        let i32t = self.s.t.i32;
        let phis = [(own[0], beside[0]), (own[1], beside[1]), (past, kept)].map(|(past, beside)| {
            let phi = self.s.m.phi(join, i32t);
            self.s.m.set_phi(phi, vec![(past, if past_it == join { from } else { past_it }), (beside, then)]);
            phi
        });
        self.own.push(phis[2]);
        [phis[0], phis[1]].map(|n| if self.roll(3) == 0 { n } else { self.first(n) })
    }

    fn ask(&mut self, thread: V, v: V, p: V) {
        let far = self.and(thread, !(fold::LANES - 1));
        let zero = self.number(0);
        let first = self.s.m.cmp(self.block, pred::EQ, far, zero);
        let aside = (self.roll(2) == 0).then(|| [0; 2].map(|_| self.s.m.new_block()));
        if let Some([then, join]) = aside {
            self.s.m.terminate(self.block, Term::CondBr(first, then, join));
            self.s.m.terminate(then, Term::Br(join));
            self.block = then;
        }
        let bits = self.number(COUNT_BITS);
        let p = self.s.m.bin(self.block, Bin::Shl, p, bits);
        let word = self.s.m.bin(self.block, Bin::Or, v, p);
        if super::wants_request(&self.s) {
            super::request(&mut self.s, self.block, word);
        }
        if let Some([_, join]) = aside {
            self.block = join;
        }
    }
}

fn element(name: &str, kind: u8, comp: u8, cols: u8, row: u32) -> SigElement {
    SigElement {
        name: name.into(),
        index: 0,
        kind,
        comp,
        interp: if comp == 9 { if kind == 3 { 4 } else { 2 } } else { 1 },
        row: Some(row),
        col: 0,
        cols,
        usage: (1 << cols) - 1,
        half: false,
    }
}

fn shell(threads: u32, seed: u64, prims: bool) -> (Maker, V, V) {
    let mut s = Shader::new(false);
    s.threads = Some([threads, 1, 1]);
    s.mesh = Some(Mesh { max_vertices: PLACES, max_primitives: PLACES, topology: 2 });
    s.outputs = vec![element("SV_Position", 3, 9, 4, 0), element("VALUE", 0, 5, 4, 1)];
    if prims {
        s.prims = vec![element("EACH", 0, 5, 1, 2)];
    }
    let (block, i32t, zero) = (s.entry, s.t.i32, s.m.i32(0));
    let data = s.root_srv_handle(SLOT_MEMORY);
    let group = s.op(block, "groupId.i32", Attr::ReadNone, i32t, 94, &[zero]);
    let thread = s.op(block, "flattenedThreadIdInGroup.i32", Attr::ReadNone, i32t, 96, &[]);
    let maker =
        Maker { s, state: seed, block, common: vec![group], own: vec![thread], data, ends: false, lanes: false };
    (maker, group, thread)
}

fn make(seed: u64) -> Made {
    let threads = [128, 128, 128, 64, 96][seed as usize % 5];
    let (mut m, _, thread) = shell(threads, seed ^ 0x5bd1_e995, seed % 3 == 0);
    m.lanes = m.roll(2) == 0;
    let ends = m.roll(3) == 0;
    let most = (m.roll(4) != 0)
        .then(|| [0; 2].map(|_| if m.roll(5) == 0 { threads - 1 - m.roll(40) as u32 } else { threads }));
    m.load(false);
    if let Some(most) = most {
        let most = most.map(|n| m.number(n));
        m.nothing_yet(thread, most);
    }
    for _ in 0..m.roll(8) {
        m.start(thread, most == Some([threads; 2]), 0);
    }
    if m.roll(6) == 0 {
        m.rounds(false, 1);
    }
    let [mut v, mut p] = m.sizes(most.unwrap_or([threads; 2]));
    if most.is_none() && ends {
        m.nothing_yet(thread, [v, p]);
    } else if most.is_none() {
        m.counts(v, p);
    } else if m.roll(3) == 0 {
        [v, p] = [v, p].map(|n| m.disguised(n, thread));
    }
    m.ends = ends;
    m.some(false, 0);
    m.some(true, 0);
    let inner = |m: &mut Maker| {
        let ends = std::mem::replace(&mut m.ends, false);
        m.some(true, 1);
        m.ends = ends;
    };
    m.guarded(thread, v, &|m| {
        inner(m);
        m.vertex(thread);
    });
    m.some(true, 0);
    if most.is_some() {
        m.ask(thread, v, p);
    }
    m.guarded(thread, p, &|m| {
        inner(m);
        m.triangle(thread, v);
    });
    m.some(true, 0);
    m.s.m.terminate(m.block, Term::Ret);
    Made { s: m.s, threads }
}

fn make_parting(seed: u64) -> Made {
    let threads = [128, 128, 64][seed as usize % 3];
    let (mut m, _, thread) = shell(threads, seed ^ 0x6c8e_9cf5, seed % 4 == 0);
    m.lanes = true;
    let (most, zero) = (m.number(threads), m.number(0));
    m.load(false);
    m.counts(most, most);
    m.indices(thread, &[zero; 3]);
    m.some(false, 1);
    m.load(true);
    let counts = m.sizes([threads; 2]);
    let [v, p] = m.part_for_arithmetic(counts, most, thread);
    m.guarded(thread, v, &|m| {
        m.some(true, 1);
        m.vertex(thread);
    });
    m.some(true, 0);
    m.ask(thread, v, p);
    m.guarded(thread, p, &|m| {
        m.some(true, 1);
        m.triangle(thread, v);
    });
    m.s.m.terminate(m.block, Term::Ret);
    Made { s: m.s, threads }
}

fn make_with_copies(seed: u64) -> Made {
    let threads = [128, 128, 64][seed as usize % 3];
    let (mut m, _, thread) = shell(threads, seed ^ 0x2545_f491, seed % 4 == 0);
    m.lanes = m.roll(4) == 0;
    m.load(false);
    m.some(false, 1);
    let [v, p] = m.sizes([threads; 2]);
    m.counts(v, p);
    let copies: Vec<V> = (0..1 + m.roll(4) / 3).map(|_| m.copy(thread)).collect();
    let few = m.common.len().saturating_sub(m.roll(3));
    m.common.drain(..few);
    m.guarded(thread, v, &|m| {
        for &copy in &copies {
            m.load_at(copy, false);
            m.mix();
        }
        for _ in 0..3 + m.roll(8) {
            m.statement(false, 0);
            if m.roll(3) == 0 {
                m.statement(true, 1);
            }
        }
        m.mix();
        m.vertex(thread);
    });
    m.guarded(thread, p, &|m| {
        m.some(true, 1);
        m.triangle(thread, v);
    });
    m.s.m.terminate(m.block, Term::Ret);
    Made { s: m.s, threads }
}

fn nothing_to_output() -> Made {
    let (mut m, _, thread) = shell(PLACES, 1, false);
    let none = m.number(0);
    m.counts(none, none);
    m.indices(thread, &[none; 3]);
    m.s.m.terminate(m.block, Term::Ret);
    Made { s: m.s, threads: PLACES }
}

fn last_one_unwritten() -> Made {
    let (mut m, _, thread) = shell(PLACES, 1, false);
    let [all, less] = [PLACES, PLACES - 1].map(|n| m.number(n));
    m.counts(all, all);
    m.guarded(thread, less, &|m| {
        m.vertex(thread);
        m.triangle(thread, all);
    });
    m.s.m.terminate(m.block, Term::Ret);
    Made { s: m.s, threads: PLACES }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tried {
    pub folded: u32,
    pub refused: BTreeMap<&'static str, u32>,
    pub fixed: BTreeMap<&'static str, u32>,
    pub first_thread: u32,
    pub levelled: u32,
    pub several_ends: u32,
    pub first_lane: u32,
    pub apart: u32,
    pub own: u32,
    pub lifted: u32,
    pub wrong_if_not_refused: u32,
    pub compared: Compared,
}

pub fn random(seeds: Range<u64>) -> Result<Tried, String> {
    tried(seeds, make)
}

pub fn random_parting(seeds: Range<u64>) -> Result<Tried, String> {
    tried(seeds, make_parting)
}

fn tried(seeds: Range<u64>, make: fn(u64) -> Made) -> Result<Tried, String> {
    let mut out = Tried::default();
    for seed in seeds {
        let old = without(|| make(seed)).s.m;
        let Made { s, threads } = make(seed);
        let group = |lanes, number, loose| Group { threads, lanes, number, loose, served: None };
        let done = s.m.fold_mesh_threads(threads, super::levels()).and_then(|(new, folded)| {
            let mut clean = new.clone();
            clean.set_group(Some([fold::LANES, 1, 1]), None);
            clean.optimise_in(super::AFTER, false);
            clean.refused_once_folded().map_or(Ok((new, clean, folded)), Err)
        });
        let (new, clean, folded) = match done {
            Ok(done) => done,
            Err(fold::UNDEFINED) => return Err(format!("program {seed}: {}", fold::UNDEFINED)),
            Err(why) => {
                *out.refused.entry(why).or_default() += 1;
                if why == fold::FIRST_LANE_AFTER_END {
                    let mut new = s.m;
                    let folded = new.fold_mesh_threads_anyway(threads)?;
                    let loose = Some(folded.latch as usize);
                    let mut aside = Compared::default();
                    let wrong = (0..8).any(|n| compare(&old, &new, seed, group(32, n, loose), None, &mut aside).is_err());
                    out.wrong_if_not_refused += u32::from(wrong);
                }
                continue;
            }
        };
        out.folded += 1;
        if let Some(why) = folded.fixed {
            *out.fixed.entry(why).or_default() += 1;
        }
        out.first_thread += u32::from(folded.first_thread);
        out.levelled += u32::from(folded.levelled != 0);
        out.several_ends += u32::from(folded.ends > 1);
        out.first_lane += u32::from(folded.first_lane);
        out.apart += folded.apart;
        out.own += folded.own;
        out.lifted += folded.lifted;
        if told(&clean, fold::LANES)?.writes_in_vain() {
            return Err(format!("program {seed}: {IN_VAIN}"));
        }
        for (which, m) in [("folded", &new), ("cleaned", &clean)] {
            for lanes in [32, 16, 8, 4] {
                for number in 0..3 {
                    compare(&old, m, seed, group(lanes, number, None), None, &mut out.compared)
                        .map_err(|e| format!("program {seed}, {which}, waves of {lanes}, group {number}: {e}"))?;
                }
            }
        }
        if folded.ends > 1 {
            for lanes in [32, 4] {
                for number in 0..3 {
                    let loose = group(lanes, number, Some(folded.latch as usize));
                    compare(&old, &new, seed, loose, None, &mut out.compared)
                        .map_err(|e| format!("program {seed}, lanes that wait for none, {lanes} lanes, group {number}: {e}"))?;
                }
            }
        }
        if out.compared.stray != 0 {
            return Err(format!("program {seed}: a triangle beyond the vertices"));
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TriedKept {
    pub kept: u32,
    pub refused: BTreeMap<&'static str, u32>,
    pub values: u32,
    pub again: u32,
    pub loops: u32,
    pub two_keys: u32,
    pub fewer_reads: u32,
    pub wrong_if_blind: u32,
    pub compared: Compared,
}

pub fn random_kept(seeds: Range<u64>) -> Result<TriedKept, String> {
    let mut out = TriedKept::default();
    for seed in seeds {
        let old = without(|| make_with_copies(seed)).s.m;
        let Made { s, threads } = make_with_copies(seed);
        let group = |lanes, number| Group { threads, lanes, number, loose: None, served: None };
        let done = s.m.fold_mesh_threads(threads, super::levels()).and_then(|(mut folded, _)| {
            folded.set_group(Some([fold::LANES, 1, 1]), None);
            folded.optimise_in(super::AFTER, false);
            let why = folded.refused_once_folded();
            let (new, kept) = why.map_or_else(|| folded.keep_by_copy(0), Err)?;
            Ok((folded, new, kept))
        });
        let (folded, new, kept) = match done {
            Ok(done) => done,
            Err(why) => {
                *out.refused.entry(why).or_default() += 1;
                continue;
            }
        };
        out.kept += 1;
        out.values += kept.values;
        out.again += kept.again;
        out.loops += kept.loops;
        out.two_keys += u32::from(kept.keys > 1);
        let mut clean = new.clone();
        clean.optimise_in(super::TIDY, false);
        let mut reads = Compared::default();
        for (which, m) in [("folded", &folded), ("kept", &new), ("cleaned", &clean)] {
            for lanes in [32, 16, 8, 4] {
                for number in 0..3 {
                    let into = if which == "folded" { &mut reads } else { &mut out.compared };
                    compare(&old, m, seed, group(lanes, number), None, into)
                        .map_err(|e| format!("program {seed}, {which}, waves of {lanes}, group {number}: {e}"))?;
                }
            }
        }
        let mut after = Compared::default();
        for number in 0..3 {
            compare(&folded, &clean, seed, Group { threads: fold::LANES, ..group(32, number) }, None, &mut after)?;
        }
        out.fewer_reads += u32::from(after.reads[1] < after.reads[0]);
        let mut blind = new;
        blind.blind_to_the_copy(kept.guard);
        let mut aside = Compared::default();
        let wrong = (0..3).any(|n| compare(&old, &blind, seed, group(32, n), None, &mut aside).is_err());
        out.wrong_if_blind += u32::from(wrong);
    }
    Ok(out)
}

pub struct Refusal {
    pub wanted: &'static str,
    pub said: Option<&'static str>,
}

pub fn refusals() -> Vec<Refusal> {
    let case = |wanted: &'static str, build: &dyn Fn(&mut Maker, V, V)| {
        let (mut m, group, thread) = shell(128, 1, false);
        build(&mut m, group, thread);
        if m.s.m.term(m.block).is_none() {
            m.s.m.terminate(m.block, Term::Ret);
        }
        Refusal { wanted, said: m.s.m.fold_mesh_threads(PLACES, super::levels()).map_or_else(Some, |(_, folded)| folded.fixed) }
    };
    let whole = Maker::whole;
    let asked = |m: &mut Maker, word: V| super::request(&mut m.s, m.block, word);
    vec![
        case("", &|m, group, thread| {
            whole(m, thread);
            asked(m, group);
        }),
        case(fold::NOTHING, &|m, _, thread| {
            whole(m, thread);
            let none = m.number(0);
            asked(m, none);
        }),
        case(fold::NOTHING, &|m, _, thread| {
            whole(m, thread);
            let vertices_only = m.number(64);
            asked(m, vertices_only);
        }),
        case(fold::NOTHING, &|m, group, thread| {
            whole(m, thread);
            let bits = m.number(COUNT_BITS);
            let triangles_only = m.s.m.bin(m.block, Bin::Shl, group, bits);
            asked(m, triangles_only);
        }),
        case(fold::NOTHING, &|m, _, thread| {
            let none = m.number(0);
            m.counts(none, none);
            m.indices(thread, &[none; 3]);
        }),
        case(fold::NOT_ASKED, &|m, _, thread| whole(m, thread)),
        case(fold::NOT_ASKED, &|m, group, thread| {
            whole(m, thread);
            asked(m, group);
            asked(m, group);
        }),
        case(fold::ASKED_TWICE, &|m, group, thread| {
            let n = m.number(PLACES);
            let n = m.least(group, n);
            m.counts(n, n);
            let corners = [0; 3].map(|k| m.number(k));
            m.indices(thread, &corners);
            asked(m, group);
        }),
        case(fold::ASKED_ASIDE, &|m, group, thread| {
            whole(m, thread);
            let from = m.block;
            let c = m.condition(false);
            let (then, on) = (m.s.m.new_block(), m.s.m.new_block());
            m.s.m.terminate(from, Term::CondBr(c, then, on));
            m.s.m.terminate(then, Term::Br(on));
            let one = m.number(1);
            let word = m.s.m.bin(then, Bin::Add, group, one);
            m.block = then;
            asked(m, word);
            m.block = on;
        }),
        case(fold::ASKED_BELOW, &|m, group, thread| {
            whole(m, thread);
            let from = m.block;
            let c = m.condition(true);
            let (then, on) = (m.s.m.new_block(), m.s.m.new_block());
            m.s.m.terminate(from, Term::CondBr(c, then, on));
            m.s.m.terminate(then, Term::Br(on));
            let (i32t, zero) = (m.s.t.i32, m.number(0));
            let phi = m.s.m.phi(on, i32t);
            m.s.m.set_phi(phi, vec![(group, then), (zero, from)]);
            m.block = on;
            asked(m, phi);
        }),
        case(fold::ASKED_PER_THREAD, &|m, _, thread| {
            whole(m, thread);
            let c = m.condition(true);
            let (then, on) = (m.s.m.new_block(), m.s.m.new_block());
            m.s.m.terminate(m.block, Term::CondBr(c, then, on));
            m.s.m.terminate(then, Term::Br(on));
            m.block = then;
            let word = m.first(thread);
            asked(m, word);
            m.block = on;
        }),
        case(fold::WRITES, &|m, _, thread| {
            whole(m, thread);
            let to = m.s.root_uav_handle(RECORD_SLOT);
            store(&mut m.s, m.block, to, thread, &[thread]);
        }),
        case(fold::GROUP_MEMORY, &|m, _, thread| {
            whole(m, thread);
            m.s.lds_dwords = 4;
            let (lds, zero) = (m.s.lds(), m.s.m.i32(0));
            let at = m.s.m.element(m.block, lds, zero);
            m.s.m.atomic(m.block, Rmw::Add, at, thread);
        }),
        case(fold::BARRIER, &|m, _, thread| {
            whole(m, thread);
            let (void, mode) = (m.s.t.void, m.s.m.i32(9));
            m.s.op(m.block, "barrier", Attr::NoDuplicate, void, 80, &[mode]);
        }),
        case(fold::EXCHANGE, &|m, _, thread| {
            whole(m, thread);
            let (i32t, zero) = (m.s.t.i32, m.s.m.i32(0));
            m.s.op(m.block, "waveReadLaneAt.i32", Attr::NoUnwind, i32t, 117, &[thread, zero]);
        }),
        case(fold::EXCHANGE, &|m, _, thread| {
            whole(m, thread);
            let (i32t, zero) = (m.s.t.i32, m.s.m.i32(0));
            m.s.op(m.block, "quadReadLaneAt.i32", Attr::NoUnwind, i32t, 122, &[thread, zero]);
        }),
        case(fold::DISPATCH_THREAD, &|m, _, thread| {
            whole(m, thread);
            let (i32t, zero) = (m.s.t.i32, m.s.m.i32(0));
            m.s.op(m.block, "threadId.i32", Attr::ReadNone, i32t, 93, &[zero]);
        }),
        case(fold::THREAD_AXIS, &|m, group, thread| {
            whole(m, thread);
            let i32t = m.s.t.i32;
            m.s.op(m.block, "threadIdInGroup.i32", Attr::ReadNone, i32t, 95, &[group]);
        }),
        case(fold::COUNTS, &|m, _, thread| {
            whole(m, thread);
            whole(m, thread);
        }),
        case(fold::COUNTS, &|m, _, thread| {
            let corners = [0; 3].map(|k| m.number(k));
            m.indices(thread, &corners);
        }),
        case(fold::COUNTS_PER_THREAD, &|m, _, thread| {
            let n = m.number(PLACES);
            m.counts(n, thread);
        }),
        case(fold::COUNTS_ASIDE, &|m, _, thread| {
            let (head, out) = (m.s.m.new_block(), m.s.m.new_block());
            m.s.m.terminate(m.block, Term::Br(head));
            m.block = head;
            whole(m, thread);
            let c = m.condition(true);
            m.s.m.terminate(head, Term::CondBr(c, head, out));
            m.block = out;
        }),
        case(fold::COUNTS_ASIDE, &|m, group, thread| {
            let zero = m.number(0);
            let c = m.s.m.cmp(m.block, pred::EQ, group, zero);
            let (end, on) = (m.s.m.new_block(), m.s.m.new_block());
            m.s.m.terminate(m.block, Term::CondBr(c, end, on));
            m.s.m.terminate(end, Term::Ret);
            m.block = on;
            whole(m, thread);
        }),
        case(fold::EARLY_OUTPUT, &|m, _, thread| {
            let corners = [0; 3].map(|k| m.number(k));
            m.indices(thread, &corners);
            whole(m, thread);
        }),
        case(fold::OTHER_PLACE, &|m, _, thread| {
            let one = m.number(1);
            let other = m.s.m.bin(m.block, Bin::Xor, thread, one);
            whole(m, other);
        }),
        case(fold::VALUE_KIND, &|m, group, thread| {
            whole(m, thread);
            let double = m.s.m.double();
            let zero = m.number(0);
            let c = m.s.m.cmp(m.block, pred::EQ, group, zero);
            let (then, on) = (m.s.m.new_block(), m.s.m.new_block());
            m.s.m.terminate(m.block, Term::CondBr(c, then, on));
            m.s.m.terminate(then, Term::Br(on));
            let [a, b] = [group, thread].map(|v| m.s.m.cast(then, Cast::UiToFp, v, double));
            m.s.m.bin(then, Bin::Add, a, b);
            m.block = on;
        }),
        case(fold::FIRST_LANE_AFTER_END, &|m, _, thread| {
            whole(m, thread);
            m.end_early();
            let f = m.first(thread);
            m.output(false, 1, 0, f, thread);
        }),
        case(fold::NO_END, &|m, _, thread| {
            whole(m, thread);
            let around = m.s.m.new_block();
            m.s.m.terminate(m.block, Term::Br(around));
            m.s.m.terminate(around, Term::Br(around));
        }),
        case(fold::ENTRY, &|m, _, thread| {
            whole(m, thread);
            let entry = m.s.entry;
            m.s.m.terminate(entry, Term::Br(entry));
        }),
    ]
}

fn stays_as_before(why: &'static str, build: impl Fn(&mut Maker, V, V) -> V) -> bool {
    let made = || {
        let (mut m, group, thread) = shell(PLACES, 1, false);
        let word = build(&mut m, group, thread);
        if super::wants_request(&m.s) {
            super::request(&mut m.s, m.block, word);
        }
        m.s.m.terminate(m.block, Term::Ret);
        m.s.finish()
    };
    let folding = super::Fallback::new();
    super::take_said();
    made();
    super::take_said() == Some(Err(why)) && folding.again() && made() == without(made)
}

pub fn programs_without_outputs_stay_as_before() -> [bool; 2] {
    [false, true].map(|by_first_thread| {
        stays_as_before(fold::NOTHING, |m, group, thread| {
            m.whole(thread);
            let none = m.number(0);
            if !by_first_thread {
                return none;
            }
            let first = m.s.m.cmp(m.block, pred::EQ, thread, none);
            m.s.m.select(m.block, first, none, group)
        })
    })
}

pub fn a_test_of_an_undefined_value_stays_as_before() -> bool {
    stays_as_before(fold::UNDEFINED, |m, group, thread| {
        m.whole(thread);
        let [zero, nine] = [0, 9].map(|n| m.number(n));
        let from = m.block;
        let known = m.s.m.cmp(from, pred::NE, group, zero);
        let [then, on, tested, inside, end] = [0; 5].map(|_| m.s.m.new_block());
        m.s.m.terminate(from, Term::CondBr(known, then, on));
        let seen = m.s.m.cmp(then, pred::IULT, group, nine);
        m.s.m.terminate(then, Term::Br(on));
        let bit = m.s.t.i1;
        let (value, nothing) = (m.s.m.phi(on, bit), m.s.m.undef(bit));
        m.s.m.set_phi(value, vec![(seen, then), (nothing, from)]);
        m.s.m.terminate(on, Term::CondBr(known, tested, end));
        m.s.m.terminate(tested, Term::CondBr(value, inside, end));
        m.block = inside;
        m.output(false, 1, 0, thread, thread);
        m.s.m.terminate(inside, Term::Br(end));
        m.block = end;
        group
    })
}

fn store(s: &mut Shader, block: usize, handle: V, at: V, values: &[V]) {
    let undef = s.m.undef(s.t.i32);
    let mut args = vec![handle, at, undef];
    args.extend((0..4).map(|k| values.get(k).copied().unwrap_or(undef)));
    args.push(s.m.i8((1 << values.len()) - 1));
    args.push(s.m.i32(4));
    let void = s.t.void;
    s.op(block, "rawBufferStore.i32", Attr::NoUnwind, void, 140, &args);
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    vertex: Vec<u32>,
    primitive: Vec<u32>,
    pub vertex_words: u32,
    pub primitive_words: u32,
}

impl Places {
    fn of(s: &Shader) -> Self {
        let places = |l: &[SigElement]| {
            let mut next = 0;
            let at = l
                .iter()
                .map(|e| {
                    next += u32::from(e.cols);
                    next - u32::from(e.cols)
                })
                .collect();
            (at, next)
        };
        let ((vertex, vertex_words), (primitive, primitive_words)) = (places(&s.outputs), places(&s.prims));
        Places { vertex, primitive, vertex_words, primitive_words }
    }

    pub fn triangle(&self, at: u32) -> u32 {
        HEADER + 3 * at
    }

    pub fn vertex(&self, at: u32) -> u32 {
        HEADER + PLACES * 3 + at * self.vertex_words
    }

    pub fn primitive(&self, at: u32) -> u32 {
        self.vertex(PLACES) + at * self.primitive_words
    }

    pub fn words(&self) -> u32 {
        self.primitive(PLACES).next_multiple_of(4)
    }

    pub fn unlike(&self, group: &[u32]) -> u32 {
        let vertex = |at: u32| &group[self.vertex(at) as usize..][..self.vertex_words as usize];
        (0..group[0]).map(vertex).collect::<BTreeSet<_>>().len() as u32
    }

    pub fn same(&self, old: &[u32], new: &[u32], unwritten: u32) -> Result<[u32; 4], String> {
        let (said, [v, p]) = ([old[0], old[1]], [new[0], new[1]]);
        if said.iter().chain([&v, &p]).any(|&n| n > PLACES) || v > said[0] || p > said[1] {
            return Err(format!("counts {said:?}, folded {v}, {p}"));
        }
        let (mut stray, mut shown) = (0, 0);
        for at in 0..said[1] {
            let k = self.triangle(at) as usize;
            let (a, b) = (&old[k..k + 3], &new[k..k + 3]);
            let open = !nothing(&[a[0], a[1], a[2]].map(u64::from));
            if at < p && a != b {
                return Err(format!("triangle {at}: {a:?}, folded {b:?}"));
            }
            if at >= p && open {
                return Err(format!("triangle {at} is gone: {a:?}, counts {said:?}, folded {v}, {p}"));
            }
            let within = a.iter().all(|&c| c < v);
            stray += u32::from(open && !within);
            shown += u32::from(open && within);
        }
        let each = |n: u32, first: &dyn Fn(u32) -> u32, words: u32, what: &str| {
            (0..n).try_for_each(|at| {
                let k = first(at) as usize;
                let (a, b) = (&old[k..k + words as usize], &new[k..k + words as usize]);
                if a == b { Ok(()) } else { Err(format!("{what} {at}: {a:x?}, folded {b:x?}")) }
            })
        };
        each(v, &|at| self.vertex(at), self.vertex_words, "vertex")?;
        each(p, &|at| self.primitive(at), self.primitive_words, "primitive")?;
        let none_from = |n: u32, first: &dyn Fn(u32) -> u32, words: u32, what: &str| {
            let written = |at: &u32| new[first(*at) as usize..][..words as usize].iter().any(|&w| w != unwritten);
            (n..PLACES).find(written).map_or(Ok(()), |at| Err(format!("{what} {at} is written, beyond the {n} announced")))
        };
        none_from(p, &|at| self.triangle(at), 3, "triangle")?;
        none_from(v, &|at| self.vertex(at), self.vertex_words, "vertex")?;
        none_from(p, &|at| self.primitive(at), self.primitive_words, "primitive")?;
        Ok([v, p, stray, shown])
    }
}

pub struct Recorded {
    pub dxil: Vec<u8>,
    pub places: Places,
    pub folded: Option<Result<Folded, &'static str>>,
    pub hidden: u32,
    pub loops: bool,
    threads: u32,
    module: Module,
}

impl Recorded {
    pub fn threads(&self) -> u32 {
        self.threads
    }

    pub fn expected(&self, group: u32, lanes: u32) -> Result<Option<Vec<Option<u32>>>, String> {
        let threads = if matches!(self.folded, Some(Ok(_))) { fold::LANES } else { self.threads };
        let group = Group { threads, lanes, number: group, loose: None, served: Some([0; 4]) };
        let out = match lanes::run(&self.module, 0, group) {
            Ok(out) => out,
            Err(Stopped::Running) => return Ok(None),
            Err(Stopped::Fault(why)) => return Err(why),
        };
        let [_, p] = out.counts.ok_or("no counts")?;
        if let Some(at) = (0..p).find(|at| !out.triangles.contains_key(at)) {
            return Err(format!("triangle {at} of {p} is announced and never written"));
        }
        let mut words = vec![None; self.places.words() as usize];
        let base = 4 * u64::from(group.number) * u64::from(self.places.words());
        for (at, x) in out.stored {
            let word = at.checked_sub(base).and_then(|at| words.get_mut(at as usize / 4));
            *word.ok_or("a store out of its place")? = Some(x);
        }
        Ok(Some(words))
    }
}

pub enum Source<'a> {
    Random(u64),
    Copies(u64),
    Parting(u64),
    Nothing,
    Unwritten,
    Container(&'a [u8]),
}

#[derive(Debug, Clone, Copy)]
enum Wanted {
    Outputs,
    Pace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Before,
    Counted,
    Folded,
}

struct Kept {
    places: Places,
    hidden: u32,
    pixel: Vec<u8>,
}

thread_local! {
    static WAVES: Cell<Option<u32>> = const { Cell::new(None) };
    static WANTED: Cell<Option<Wanted>> = const { Cell::new(None) };
    static RECORD: RefCell<Option<Result<Kept, &'static str>>> = const { RefCell::new(None) };
    static ASKS_ONLY: Cell<bool> = const { Cell::new(false) };
    static SALT: Cell<u32> = const { Cell::new(0) };
    static WAY: Cell<Way> = const { Cell::new(Way::Folded) };
    static LEAST_SPARED: Cell<Option<Option<u32>>> = const { Cell::new(None) };
    static LEAST_WHEN_TRIED: Cell<Option<u32>> = const { Cell::new(None) };
    static LEVELS: Cell<Option<bool>> = const { Cell::new(None) };
}

pub(super) fn least_spared() -> Option<Option<u32>> {
    LEAST_SPARED.get()
}

pub(super) fn least_when_tried() -> Option<u32> {
    LEAST_WHEN_TRIED.get()
}

pub fn trying_from<R>(least: u32, f: impl FnOnce() -> R) -> R {
    let was = LEAST_WHEN_TRIED.replace(Some(least));
    let r = f();
    LEAST_WHEN_TRIED.set(was);
    r
}

pub fn keeping<R>(least: Option<u32>, f: impl FnOnce() -> R) -> R {
    let was = LEAST_SPARED.replace(Some(least));
    let r = f();
    LEAST_SPARED.set(was);
    r
}

pub fn in_way<R>(way: Way, f: impl FnOnce() -> R) -> R {
    let was = WAY.replace(way);
    let r = if way == Way::Before { without(f) } else { f() };
    WAY.set(was);
    r
}

pub(super) fn reshape(s: &mut Shader, folded: Folded, threads: u32) {
    if WAY.get() != Way::Counted {
        return;
    }
    s.threads = Some([threads, 1, 1]);
    if let Err(why) = s.m.unlooped(&folded) {
        RECORD.set(Some(Err(why)));
    }
}

pub(super) fn before(s: &Shader) -> bool {
    if s.mesh.is_some() {
        RECORD.take();
        made_twice(&HashMap::new());
    }
    ASKS_ONLY.get()
}

pub(super) fn waves() -> Option<u32> {
    WAVES.get()
}

pub(super) fn levels() -> Option<bool> {
    LEVELS.get()
}

pub fn with_levels<R>(levels: bool, f: impl FnOnce() -> R) -> R {
    let was = LEVELS.replace(Some(levels));
    let r = f();
    LEVELS.set(was);
    r
}

pub fn with_waves<R>(lanes: u32, f: impl FnOnce() -> R) -> R {
    let was = WAVES.replace(Some(lanes));
    let r = super::super::with_host_wave(lanes, f);
    WAVES.set(was);
    r
}

fn finished(made: impl Fn() -> Made) -> Vec<u8> {
    let folding = super::Fallback::new();
    let dxil = made().s.finish();
    if folding.again() { made().s.finish() } else { dxil }
}

pub fn translated(source: &Source<'_>, folded: bool) -> Result<Vec<u8>, String> {
    let made = || match source {
        Source::Random(seed) => Ok(finished(|| make(*seed))),
        Source::Copies(seed) => Ok(finished(|| make_with_copies(*seed))),
        Source::Parting(seed) => Ok(finished(|| make_parting(*seed))),
        Source::Nothing => Ok(finished(nothing_to_output)),
        Source::Unwritten => Ok(finished(last_one_unwritten)),
        Source::Container(container) => translate(container).map(|s| s.dxil).map_err(|e| e.to_string()),
    };
    if folded { made() } else { without(made) }
}

fn watched(source: &Source<'_>, folded: bool, wanted: Wanted) -> Result<(Vec<u8>, Kept, Module), String> {
    super::take_said();
    RECORD.take();
    WANTED.set(Some(wanted));
    let (dxil, code) = exact_check::capture(|| translated(source, folded));
    WANTED.set(None);
    let dxil = dxil?;
    let kept = RECORD.take().ok_or("not recorded")??;
    let module = exact_check::module_of(code, &dxil).ok_or("the module was not kept")?;
    Ok((dxil, kept, module))
}

pub fn salted<R>(salt: u32, f: impl FnOnce() -> R) -> R {
    let was = SALT.replace(salt);
    let r = f();
    SALT.set(was);
    r
}

pub fn recorded(source: &Source<'_>, folded: bool) -> Result<Recorded, String> {
    let threads = match source {
        Source::Random(seed) => make(*seed).threads,
        Source::Copies(seed) => make_with_copies(*seed).threads,
        Source::Parting(seed) => make_parting(*seed).threads,
        Source::Nothing | Source::Unwritten | Source::Container(_) => PLACES,
    };
    let (dxil, Kept { places, hidden, .. }, module) = watched(source, folded, Wanted::Outputs)?;
    let folded = super::take_said();
    if told(&module, if matches!(folded, Some(Ok(_))) { fold::LANES } else { threads })?.writes_in_vain() {
        return Err(IN_VAIN.into());
    }
    let dxil = declared(dxil).ok_or("no list of features")?;
    Ok(Recorded { dxil, places, folded, hidden, loops: module.has_loops(), threads, module })
}

fn declared(mut dxil: Vec<u8>) -> Option<Vec<u8>> {
    let features = Container::parse(&dxil).ok()?.part(FourCC::SFI0)?.data.as_ptr();
    let at = features.addr() - dxil.as_ptr().addr();
    dxil[at] |= UAVS_AT_EVERY_STAGE.1;
    let digest = container::hash(&dxil[20..]);
    dxil[4..20].copy_from_slice(&digest);
    Some(dxil)
}

pub(super) fn after(s: &mut Shader) {
    let Some(wanted) = WANTED.get() else { return };
    if s.mesh.is_none() || RECORD.with_borrow(Option::is_some) {
        return;
    }
    RECORD.set(Some(match wanted {
        Wanted::Outputs => record(s),
        Wanted::Pace => paced(s),
    }));
}

fn alone(s: &mut Shader) {
    s.root_cbvs.clear();
    s.direct_cbvs.clear();
    s.root_srvs.clear();
    s.table_srvs.clear();
    s.table_samplers.clear();
    s.table_uavs.clear();
    (s.samplers, s.user_data, s.zero_word) = (0, 0, false);
    s.flags &= flags::RAW_BUFFERS | flags::WAVE_OPS | flags::NATIVE_LOW_PRECISION;
    s.m.set_fast_fp(false);
}

fn record(s: &mut Shader) -> Result<Kept, &'static str> {
    let (entry, i32t, zero) = (s.entry, s.t.i32, s.m.i32(0));
    let first = s.m.take_body(entry);
    let start = s.m.made();
    let zeros = s.root_srv_handle(RECORD_SLOT);
    let kept = start..s.m.made();
    first.into_iter().for_each(|i| s.m.put_back(entry, i));
    let hidden = s.m.hide_reads(&Served { kept, low: None, zeros: (zeros, zero), salt: SALT.get() })?;
    alone(s);
    s.root_srvs.push((RECORD_SLOT, zeros));
    s.flags |= UAVS_AT_EVERY_STAGE.0;
    let places = Places::of(s);
    let first = s.m.take_body(entry);
    let to = s.root_uav_handle(RECORD_SLOT);
    let group = s.op(entry, "groupId.i32", Attr::ReadNone, i32t, 94, &[zero]);
    let size = s.m.i32(4 * places.words());
    let base = s.m.bin(entry, Bin::Mul, group, size);
    let mut first = Some(first);
    let mut last = zero;
    for b in s.m.blocks_in_order() {
        let body = if b == entry { first.take().unwrap_or_default() } else { s.m.take_body(b) };
        for i in body {
            let (op, args) = (s.m.op_code(i), s.m.op_args(i));
            if op == Some(code::MESH_INDICES) {
                let mut within = args.clone();
                for v in &mut within[2..5] {
                    *v = s.op(b, "binary.i32", Attr::ReadNone, i32t, 40, &[*v, last]);
                }
                s.m.call_again(b, i, within);
            } else {
                s.m.put_back(b, i);
            }
            let Some(c) = op else { continue };
            if c == code::MESH_COUNTS {
                let less = s.m.i32(u32::MAX);
                last = s.m.bin(b, Bin::Add, args[1], less);
            }
            let word = |s: &Shader, k: usize| s.m.int_value(args[k]).ok_or("an output without its number");
            let (start, each, index, values) = match c {
                code::MESH_COUNTS => (0, 0, zero, args[1..3].to_vec()),
                code::MESH_INDICES => (places.triangle(0), 3, args[1], args[2..5].to_vec()),
                code::MESH_VERTEX | code::MESH_PRIMITIVE => {
                    let (id, col) = (word(s, 1)? as usize, word(s, 3)? as u32);
                    let (at, each, own) = if c == code::MESH_VERTEX {
                        (places.vertex(0), places.vertex_words, &places.vertex)
                    } else {
                        (places.primitive(0), places.primitive_words, &places.primitive)
                    };
                    let v = if s.m.type_of(args[4]) == i32t {
                        args[4]
                    } else if s.m.type_of(args[4]) == s.t.f32 {
                        s.m.cast(b, Cast::Bitcast, args[4], i32t)
                    } else {
                        return Err("an output of another width");
                    };
                    (at + own[id] + col, each, args[5], vec![v])
                }
                _ => continue,
            };
            let (stride, start) = (s.m.i32(4 * each), s.m.i32(4 * start));
            let own = s.m.bin(b, Bin::Mul, index, stride);
            let own = s.m.bin(b, Bin::Add, own, start);
            let at = s.m.bin(b, Bin::Add, base, own);
            store(s, b, to, at, &values);
        }
    }
    s.m.swept();
    Ok(Kept { places, hidden, pixel: Vec::new() })
}

fn paced(s: &mut Shader) -> Result<Kept, &'static str> {
    let (entry, i32t, f32t) = (s.entry, s.t.i32, s.t.f32);
    let first = s.m.take_body(entry);
    let start = s.m.made();
    let from = s.root_srv_handle(RECORD_SLOT);
    let zero = s.m.i32(0);
    let head = s.m.load_words(entry, from, zero, 4);
    let (low, own, last, nothing) = (head[0], head[1], head[2], head[3]);
    let group = s.op(entry, "groupId.i32", Attr::ReadNone, i32t, 94, &[zero]);
    let base = s.m.bin(entry, Bin::Mul, group, own);
    let after = s.m.i32(PACE_HEAD);
    let base = s.m.bin(entry, Bin::Add, base, after);
    let kept = start..s.m.made();
    first.into_iter().for_each(|i| s.m.put_back(entry, i));
    let low = ((1 << 2 * SIZE_BITS) - 1, low);
    let hidden = s.m.hide_reads(&Served { kept, low: Some(low), zeros: (from, base), salt: SALT.get() })?;
    alone(s);
    s.root_srvs.push((RECORD_SLOT, from));
    let position = s.outputs.iter().position(|e| e.kind == POSITION).ok_or("no position")? as i64;
    for b in s.m.blocks_in_order() {
        for i in s.m.take_body(b) {
            let mut args = s.m.op_args(i);
            let given = |s: &Shader, k: usize| s.m.is_constant(args[k]);
            let still = |s: &mut Shader, b: usize, v: V| s.m.bin(b, Bin::And, v, nothing);
            match s.m.op_code(i) {
                Some(code::MESH_INDICES) if !(2..5).all(|k| given(s, k)) => {
                    let one = s.m.i32(1);
                    let half = s.m.bin(b, Bin::LShr, args[1], one);
                    for k in 0..3 {
                        let own = still(s, b, args[2 + k]);
                        let next = s.m.i32(k as u32);
                        let v = s.m.bin(b, Bin::Add, half, next);
                        let v = s.m.bin(b, Bin::Add, v, own);
                        args[2 + k] = s.op(b, "binary.i32", Attr::ReadNone, i32t, 40, &[v, last]);
                    }
                }
                Some(code::MESH_VERTEX) if s.m.int_value(args[1]) == Some(position) && !given(s, 4) => {
                    let own = s.m.cast(b, Cast::Bitcast, args[4], i32t);
                    let own = still(s, b, own);
                    let placed = match s.m.int_value(args[3]).ok_or("a position without its column")? {
                        col @ (0 | 1) => {
                            let (col, one, tiny) = (s.m.i32(col as u32), s.m.i32(1), s.m.i32(TINY.to_bits()));
                            let bit = s.m.bin(b, Bin::LShr, args[5], col);
                            let bit = s.m.bin(b, Bin::And, bit, one);
                            s.m.bin(b, Bin::Mul, bit, tiny)
                        }
                        2 => s.m.i32(0.5f32.to_bits()),
                        _ => s.m.i32(1.0f32.to_bits()),
                    };
                    let v = s.m.bin(b, Bin::Or, own, placed);
                    args[4] = s.m.cast(b, Cast::Bitcast, v, f32t);
                }
                _ => {
                    s.m.put_back(b, i);
                    continue;
                }
            }
            s.m.call_again(b, i, args);
        }
    }
    s.m.swept();
    Ok(Kept { places: Places::of(s), hidden, pixel: reader(&s.outputs) })
}

fn reader(outputs: &[SigElement]) -> Vec<u8> {
    let mut s = Shader::new(true);
    s.inputs = outputs.iter().filter(|e| e.kind == 0 || e.kind == POSITION).cloned().collect();
    s.outputs = vec![SigElement { interp: 0, ..element("SV_Target", 16, 9, 1, 0) }];
    let (entry, void, f32t, i32t) = (s.entry, s.t.void, s.t.f32, s.t.i32);
    let mut sum = s.m.f32(0);
    for (id, e) in s.inputs.clone().iter().enumerate().filter(|(_, e)| e.kind == 0) {
        for col in 0..e.cols {
            let args = [s.m.i32(id as u32), s.m.i32(0), s.m.i8(col), s.m.undef(i32t)];
            let v = if e.comp == 9 {
                s.op(entry, "loadInput.f32", Attr::ReadNone, f32t, 4, &args)
            } else {
                let v = s.op(entry, "loadInput.i32", Attr::ReadNone, i32t, 4, &args);
                s.m.cast(entry, Cast::UiToFp, v, f32t)
            };
            sum = s.m.bin(entry, Bin::Add, sum, v);
        }
    }
    let args = [s.m.i32(0), s.m.i32(0), s.m.i8(0), sum];
    s.op(entry, "storeOutput.f32", Attr::NoUnwind, void, 5, &args);
    s.m.terminate(entry, Term::Ret);
    s.finish()
}

pub const ZERO_BYTES: u32 = WINDOW;
pub const PACE_HEAD: u32 = 8192;

pub fn pace_words([vertices, primitives]: [u32; 2], cold: bool) -> [u32; 4] {
    [vertices - 1 | primitives - 1 << SIZE_BITS, if cold { WINDOW } else { 0 }, vertices - 1, 0]
}

pub struct Pace {
    pub dxil: Vec<u8>,
    pub pixel: Vec<u8>,
    pub hidden: u32,
    pub folded: Option<Folded>,
    threads: u32,
    module: Module,
}

pub struct Paced {
    pub counts: [u32; 2],
    pub triangles: u32,
    pub issued: u64,
    pub reads: u64,
}

impl Pace {
    pub fn of(&self, sizes: [u32; 2]) -> Result<Paced, String> {
        let served = Some(pace_words(sizes, true));
        let group = Group { threads: self.threads, lanes: fold::LANES, number: 1, loose: None, served };
        let out = lanes::run(&self.module, 0, group).map_err(|e| format!("{e:?}"))?;
        let counts = out.counts.ok_or("no counts")?.map(|n| n as u32);
        let triangles = out.triangles.values().filter(|x| !nothing(x)).count() as u32;
        Ok(Paced { counts, triangles, issued: out.issued, reads: out.reads })
    }
}

pub fn pace(container: &[u8], way: Way) -> Result<Pace, String> {
    let (dxil, Kept { hidden, pixel, .. }, module) =
        in_way(way, || watched(&Source::Container(container), true, Wanted::Pace))?;
    let folded = super::take_said().and_then(Result::ok);
    let threads = if folded.is_none() || way == Way::Counted { PLACES } else { fold::LANES };
    Ok(Pace { dxil, pixel, hidden, folded, threads, module })
}

pub fn pixel() -> Vec<u8> {
    let mut s = Shader::new(true);
    s.outputs = vec![SigElement { interp: 0, ..element("SV_Target", 16, 9, 1, 0) }];
    let (entry, void) = (s.entry, s.t.void);
    let args = [s.m.i32(0), s.m.i32(0), s.m.i8(0), s.m.f32(1.0f32.to_bits())];
    s.op(entry, "storeOutput.f32", Attr::NoUnwind, void, 5, &args);
    s.m.terminate(entry, Term::Ret);
    s.finish()
}

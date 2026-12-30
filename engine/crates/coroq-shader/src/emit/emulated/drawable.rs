// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};

use super::super::bitcode::emulated::Plan;
use super::super::bitcode::{Attr, Bin, Cast, V, code, pred};
use super::super::lower::with_helpers_waiting;
use super::super::shader::{Shader, flags};
use super::super::{HostShader, mesh_fold, translate as native};
use super::{Form, corners_gs, elements, samples, translate, wants_corners};
use crate::HwStage;
use crate::dxbc::FourCC;

const TARGET: u8 = 16;
const KEPT_FLAGS: u64 = flags::BARYCENTRICS
    | flags::WAVE_OPS
    | flags::EARLY_DEPTH
    | flags::STENCIL_REF
    | flags::DOUBLES
    | flags::INT64
    | flags::NATIVE_LOW_PRECISION;

thread_local! {
    static ALONE: Cell<Option<u32>> = const { Cell::new(None) };
    static REFUSED: RefCell<Option<String>> = const { RefCell::new(None) };
    static ENDS: Cell<bool> = const { Cell::new(true) };
    static PLAN: RefCell<Option<Plan>> = const { RefCell::new(None) };
    static LISTS: Cell<Option<Lists>> = const { Cell::new(None) };
}

const NO_END: &str = "a loop that no way out ends at each turn";

pub(super) fn settle_ahead(s: &mut Shader) {
    let Some(seed) = ALONE.get() else { return };
    if s.pixel {
        super::optimised(s);
        let mut plan = s.m.plan_of_answers();
        plan.lists = LISTS.get().is_some();
        PLAN.set(Some(plan));
        if LISTS.get() == Some(Lists::CutShort) {
            s.m.end_lists_at_once();
        }
    }
    if s.mesh.is_some() {
        let plan = s.m.plan_of_answers();
        let ends = s.m.answer_by_itself(&plan, true, seed);
        let done = ends.and_then(|ends| if ends { in_sight(s) } else { Err(NO_END.to_owned()) });
        by_itself(s, done);
    }
}

pub(super) fn settle(s: &mut Shader) {
    let Some(plan) = PLAN.take().filter(|_| s.pixel) else { return };
    let done = s.m.answer_by_itself(&plan, false, ALONE.get().unwrap_or(0)).map(|ends| ENDS.set(ends));
    s.m.keep_all_exact();
    by_itself(s, done);
}

fn by_itself(s: &mut Shader, done: Result<(), String>) {
    if let Err(why) = done {
        REFUSED.set(Some(why));
        return super::nothing_left(s);
    }
    s.m.drop_unneeded();
    s.m.forget_the_dropped();
    (s.user_data, s.zero_word, s.samplers, s.cmp_samplers) = (0, false, 0, 0);
    s.root_cbvs.clear();
    s.root_srvs.clear();
    s.root_uavs.clear();
    s.direct_cbvs.clear();
    s.table_srvs.clear();
    s.table_samplers.clear();
    s.table_uavs.clear();
    s.flags &= KEPT_FLAGS;
}

const STEPS: u32 = 1023;
const POSITION: u8 = 3;
const DISTANCES: std::ops::RangeInclusive<u8> = 6..=7;

fn placed(s: &mut Shader, b: usize, v: V, vertex: V, (kind, col): (u8, u32)) -> V {
    let (word, float, group) = (s.t.i32, s.t.f32, s.m.i32(0));
    let bits = if s.m.type_of(v) == word { v } else { s.m.cast(b, Cast::Bitcast, v, word) };
    let (own, steps, many) = (s.m.i32(col * 977 + 1), s.m.i32(STEPS), s.m.i32(251));
    let group = s.op(b, "groupId.i32", Attr::ReadNone, word, code::GROUP_ID as u32, &[group]);
    let groups = s.m.bin(b, Bin::Mul, group, many);
    let vertex = s.m.bin(b, Bin::Add, groups, vertex);
    let vertex = s.m.mix(b, vertex);
    let bits = s.m.bin(b, Bin::Xor, bits, vertex);
    let bits = s.m.bin(b, Bin::Add, bits, own);
    let noise = s.m.mix(b, bits);
    let noise = s.m.bin(b, Bin::And, noise, steps);
    let noise = s.m.cast(b, Cast::UiToFp, noise, float);
    let (wide, least) = match (kind, col) {
        (POSITION, 0 | 1) => (2.2, -1.1),
        (POSITION, 3) => (1.0, 1.0),
        (POSITION, _) => (1.0, 0.0),
        _ => (1.25, -0.25),
    };
    let (wide, least) = (s.m.f32((wide / STEPS as f32).to_bits()), s.m.f32(f32::to_bits(least)));
    let noise = s.m.bin(b, Bin::Mul, noise, wide);
    s.m.bin(b, Bin::Add, noise, least)
}

fn by_default(s: &mut Shader, b: usize, primitive: V, all: V) -> [V; 3] {
    [0, 1, 2].map(|k| {
        let more = s.m.i32(k);
        let corner = s.m.bin(b, Bin::Add, primitive, more);
        s.m.bin(b, Bin::URem, corner, all)
    })
}

fn in_sight(s: &mut Shader) -> Result<(), String> {
    let mesh = s.mesh.ok_or("no mesh program")?;
    let threads = s.threads.ok_or("no thread count")?[0];
    let kinds: Vec<u8> = s.outputs.iter().map(|e| e.kind).collect();
    if !kinds.contains(&POSITION) {
        return Err("no position".to_owned());
    }
    if threads > mesh.max_vertices.min(mesh.max_primitives) {
        return Err("more threads than outputs".to_owned());
    }
    let (word, void) = (s.t.i32, s.t.void);
    let [zero, all] = [0, threads].map(|n| s.m.i32(n));
    let mut most = None;
    for b in s.m.blocks_in_order() {
        for i in s.m.take_body(b) {
            let args = s.m.op_args(i);
            match s.m.op_code(i) {
                Some(code::MESH_COUNTS) => {
                    most = Some(args[2]);
                    s.op(b, "setMeshOutputCounts", Attr::NoUnwind, void, 168, &[all, all]);
                    let own = s.op(b, "flattenedThreadIdInGroup.i32", Attr::ReadNone, word, 96, &[]);
                    let [first, second, third] = by_default(s, b, own, all);
                    s.op(b, "emitIndices", Attr::NoUnwind, void, 169, &[own, first, second, third]);
                    for id in 0..s.outputs.len() {
                        let float = s.outputs[id].comp == 9;
                        let name = if float { "storeVertexOutput.f32" } else { "storeVertexOutput.i32" };
                        for col in 0..s.outputs[id].cols {
                            s.outputs[id].usage |= 1 << col;
                            let v = match kinds[id] {
                                POSITION => placed(s, b, zero, own, (POSITION, col.into())),
                                _ if float => s.m.f32(0),
                                _ => zero,
                            };
                            let args = [s.m.i32(id as u32), zero, s.m.i8(col), v, own];
                            s.op(b, name, Attr::NoUnwind, void, 171, &args);
                        }
                    }
                }
                Some(code::MESH_INDICES) => {
                    let most = most.ok_or("indices ahead of their number")?;
                    let on = s.m.cmp(b, pred::IULT, args[1], most);
                    let apart = s.m.cmp(b, pred::NE, args[2], args[3]);
                    let on = s.m.bin(b, Bin::And, on, apart);
                    let mut other = by_default(s, b, args[1], all).into_iter();
                    let [first, second, third] = [args[2], args[3], args[4]].map(|corner| {
                        let within = s.m.bin(b, Bin::URem, corner, all);
                        s.m.select(b, on, within, other.next().unwrap_or(zero))
                    });
                    s.op(b, "emitIndices", Attr::NoUnwind, void, 169, &[args[1], first, second, third]);
                }
                Some(code::MESH_VERTEX) => {
                    let kind = s.m.int_value(args[1]).and_then(|id| kinds.get(id as usize).copied()).ok_or("an output of no number")?;
                    if kind != POSITION && !DISTANCES.contains(&kind) {
                        s.m.put_back(b, i);
                        continue;
                    }
                    let col = s.m.int_value(args[3]).filter(|col| (0..4).contains(col)).ok_or("a fifth column")?;
                    let v = placed(s, b, args[4], args[5], (kind, col as u32));
                    s.op(b, "storeVertexOutput.f32", Attr::NoUnwind, void, 171, &[args[1], args[2], args[3], v, args[5]]);
                }
                _ => s.m.put_back(b, i),
            }
        }
    }
    s.m.keep_all_exact();
    most.map(|_| ()).ok_or("no number of primitives".to_owned())
}

struct Alone;

impl Alone {
    fn begun(seed: u32) -> Self {
        ALONE.set(Some(seed));
        REFUSED.set(None);
        ENDS.set(true);
        Alone
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        ALONE.set(None);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    Floats,
    Words,
    Numbers,
}

pub struct Drawable {
    pub dxil: Vec<u8>,
    pub targets: Vec<(u32, Written)>,
    pub depth: bool,
    pub ends: bool,
}

pub(super) fn alone(container: &[u8], form: Option<Form>, seed: u32) -> Result<HostShader, String> {
    let _alone = Alone::begun(seed);
    let made = form.map_or_else(|| mesh_fold::without(|| native(container)), |form| translate(container, form));
    REFUSED.take().map_or_else(|| made.map_err(|e| e.to_string()), Err)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lists {
    OfEachPixel,
    WaitedFor,
    CutShort,
}

impl Lists {
    fn within<T>(self, f: impl FnOnce() -> T) -> T {
        if self == Lists::WaitedFor { with_helpers_waiting(f) } else { f() }
    }
}

pub fn has_lists(container: &[u8]) -> Result<bool, String> {
    let made = |lists: Lists| lists.within(|| native(container)).map(|made| made.dxil).map_err(|e| e.to_string());
    Ok(made(Lists::OfEachPixel)? != made(Lists::WaitedFor)?)
}

pub fn with_lists(container: &[u8], lists: Lists, seed: u32) -> Result<Drawable, String> {
    LISTS.set(Some(lists));
    let made = lists.within(|| alone(container, None, seed));
    LISTS.set(None);
    drawable(made?.dxil)
}

pub fn pixel(container: &[u8], without_weights: bool, seed: u32) -> Result<Drawable, String> {
    drawable(alone(container, without_weights.then_some(Form::Weights), seed)?.dxil)
}

fn drawable(dxil: Vec<u8>) -> Result<Drawable, String> {
    let outputs = elements(&dxil, FourCC::OSG1).map_err(|e| e.to_string())?;
    let targets = outputs
        .iter()
        .filter(|e| e.kind == TARGET)
        .filter_map(|e| {
            let written = match e.comp {
                5 => Written::Words,
                4 => Written::Numbers,
                _ => Written::Floats,
            };
            e.row.map(|row| (row, written))
        })
        .collect();
    Ok(Drawable { targets, depth: outputs.iter().any(|e| (17..=19).contains(&e.kind)), ends: ENDS.get(), dxil })
}

pub fn mesh(container: &[u8], as_vertices: bool) -> Result<HostShader, String> {
    let made = alone(container, as_vertices.then_some(Form::Corner), 0)?;
    Ok(samples::by_itself(if as_vertices { HwStage::Vs } else { HwStage::Ms }, made.dxil))
}

pub fn after(mesh: &HostShader) -> Result<HostShader, String> {
    let given = [FourCC::OSG1, FourCC::PSG1].map(|part| elements(&mesh.dxil, part));
    let given: Result<Vec<_>, _> = given.into_iter().collect();
    Ok(samples::after(&given.map_err(|e| e.to_string())?.concat()))
}

pub struct Ahead {
    pub vertex: HostShader,
    pub geometry: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corners {
    Alike,
    Apart,
    InDepth,
}

pub fn ahead_of(native: &Drawable, drawn: &Drawable, seed: u32, corners: Corners) -> Result<Ahead, String> {
    let inputs = elements(&native.dxil, FourCC::ISG1).map_err(|e| e.to_string())?;
    let vertex = samples::ahead_of(&inputs, seed, corners);
    let geometry = wants_corners(&drawn.dxil).then(|| corners_gs(&vertex.dxil, &drawn.dxil)).transpose();
    Ok(Ahead { geometry: geometry.map_err(|e| e.to_string())?, vertex })
}

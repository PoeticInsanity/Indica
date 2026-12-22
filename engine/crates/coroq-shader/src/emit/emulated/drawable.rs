// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};

use super::super::bitcode::emulated::code;
use super::super::bitcode::{Attr, Bin, Cast, V, pred};
use super::super::shader::{Shader, flags};
use super::super::{HostShader, translate as native};
use super::{Form, corners_gs, elements, samples, translate, wants_corners};
use crate::HwStage;
use crate::dxbc::FourCC;

const TARGET: u8 = 16;
const KEPT_FLAGS: u64 =
    flags::BARYCENTRICS | flags::WAVE_OPS | flags::EARLY_DEPTH | flags::STENCIL_REF | flags::DOUBLES | flags::INT64;

thread_local! {
    static ALONE: Cell<bool> = const { Cell::new(false) };
    static REFUSED: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(super) fn settle_ahead(s: &mut Shader) {
    if s.mesh.is_none() || !ALONE.get() {
        return;
    }
    let done = s.m.answer_by_itself(true).and_then(|()| in_sight(s));
    by_itself(s, done);
}

pub(super) fn settle(s: &mut Shader) {
    if !s.pixel || !ALONE.get() {
        return;
    }
    let done = s.m.answer_by_itself(false);
    by_itself(s, done);
}

fn by_itself(s: &mut Shader, done: Result<(), String>) {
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
    REFUSED.set(done.err());
}

const STEPS: u32 = 1023;

fn placed(s: &mut Shader, b: usize, v: V, col: u32) -> V {
    let (word, float) = (s.t.i32, s.t.f32);
    let bits = if s.m.type_of(v) == word { v } else { s.m.cast(b, Cast::Bitcast, v, word) };
    let (own, steps) = (s.m.i32(col * 977 + 1), s.m.i32(STEPS));
    let bits = s.m.bin(b, Bin::Add, bits, own);
    let noise = s.m.mix(b, bits);
    let noise = s.m.bin(b, Bin::And, noise, steps);
    let noise = s.m.cast(b, Cast::UiToFp, noise, float);
    let (wide, least) = [(2.2, -1.1), (2.2, -1.1), (1.0, 0.0), (1.0, 1.0)][col as usize];
    let (wide, least) = (s.m.f32((wide / STEPS as f32).to_bits()), s.m.f32(f32::to_bits(least)));
    let noise = s.m.bin(b, Bin::Mul, noise, wide);
    s.m.bin(b, Bin::Add, noise, least)
}

fn in_sight(s: &mut Shader) -> Result<(), String> {
    let mesh = s.mesh.ok_or("no mesh program")?;
    let threads = s.threads.ok_or("no thread count")?[0];
    let position = s.outputs.iter().position(|e| e.kind == 3).ok_or("no position")?;
    if threads > mesh.max_vertices.min(mesh.max_primitives) {
        return Err("more threads than outputs".to_owned());
    }
    let (word, void) = (s.t.i32, s.t.void);
    let [zero, vertices, primitives] = [0, mesh.max_vertices, mesh.max_primitives].map(|n| s.m.i32(n));
    let mut most = None;
    for b in s.m.blocks_in_order() {
        for i in s.m.take_body(b) {
            let args = s.m.op_args(i);
            match s.m.op_code(i) {
                Some(code::MESH_COUNTS) => {
                    most = Some(args[2]);
                    s.op(b, "setMeshOutputCounts", Attr::NoUnwind, void, 168, &[vertices, primitives]);
                    let own = s.op(b, "flattenedThreadIdInGroup.i32", Attr::ReadNone, word, 96, &[]);
                    s.op(b, "emitIndices", Attr::NoUnwind, void, 169, &[own, zero, zero, zero]);
                    for id in 0..s.outputs.len() {
                        let float = s.outputs[id].comp == 9;
                        let name = if float { "storeVertexOutput.f32" } else { "storeVertexOutput.i32" };
                        for col in 0..s.outputs[id].cols {
                            s.outputs[id].usage |= 1 << col;
                            let v = if float { s.m.f32(f32::to_bits(f32::from(u8::from(col == 3)))) } else { zero };
                            let args = [s.m.i32(id as u32), zero, s.m.i8(col), v, own];
                            s.op(b, name, Attr::NoUnwind, void, 171, &args);
                        }
                    }
                }
                Some(code::MESH_INDICES) => {
                    let most = most.ok_or("indices ahead of their number")?;
                    let on = s.m.cmp(b, pred::IULT, args[1], most);
                    let [first, second, third] = [args[2], args[3], args[4]].map(|corner| {
                        let within = s.m.bin(b, Bin::URem, corner, vertices);
                        s.m.select(b, on, within, zero)
                    });
                    s.op(b, "emitIndices", Attr::NoUnwind, void, 169, &[args[1], first, second, third]);
                }
                Some(code::MESH_VERTEX) if s.m.int_value(args[1]) == Some(position as i64) => {
                    let col = s.m.int_value(args[3]).filter(|col| (0..4).contains(col)).ok_or("a fifth column")?;
                    let v = placed(s, b, args[4], col as u32);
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
    fn begun() -> Self {
        ALONE.set(true);
        REFUSED.set(None);
        Alone
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        ALONE.set(false);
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
}

pub fn pixel(container: &[u8], without_weights: bool) -> Result<Drawable, String> {
    let _alone = Alone::begun();
    let made = if without_weights { translate(container, Form::Weights) } else { native(container) };
    let dxil = made.map_err(|e| e.to_string())?.dxil;
    if let Some(why) = REFUSED.take() {
        return Err(why);
    }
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
    Ok(Drawable { targets, depth: outputs.iter().any(|e| (17..=19).contains(&e.kind)), dxil })
}

pub fn mesh(container: &[u8], as_vertices: bool) -> Result<HostShader, String> {
    let _alone = Alone::begun();
    let made = if as_vertices { translate(container, Form::Corner) } else { native(container) };
    let made = made.map_err(|e| e.to_string())?;
    let stage = if as_vertices { HwStage::Vs } else { HwStage::Ms };
    REFUSED.take().map_or_else(|| Ok(samples::by_itself(stage, made.dxil)), Err)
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

pub fn ahead_of(native: &Drawable, drawn: &Drawable, seed: u32, sloped: bool) -> Result<Ahead, String> {
    let inputs = elements(&native.dxil, FourCC::ISG1).map_err(|e| e.to_string())?;
    let vertex = samples::ahead_of(&inputs, seed, sloped);
    let geometry = wants_corners(&drawn.dxil).then(|| corners_gs(&vertex.dxil, &drawn.dxil)).transpose();
    Ok(Ahead { geometry: geometry.map_err(|e| e.to_string())?, vertex })
}

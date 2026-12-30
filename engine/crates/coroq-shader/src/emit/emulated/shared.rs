// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashMap;

use super::super::bitcode::{Bin, Term, V, code, pred};
use super::super::mesh_fold;
use super::super::shader::Shader;
use super::super::{HostShader, translate as translate_mesh, with_promotions_off};
use super::{
    LIMIT, Lane, Stores, Why, bodies, nothing_left, number, one_lane, own_index, run_as, settle, store_output, threads_of,
};
use crate::{HwStage, ShaderError};

mod reads;

pub use reads::{
    BOUNDED, COPIES_AT, Copies, Counted, Entry, LIST_AT, MOST_IN_A_GROUP, NAMED, NO_NAMES, Names, Of, Reads, triangle,
};

pub const SOURCES: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/whole_sources.rs"));
pub const CORNERS_AT: u32 = 7;
pub const UNLISTED: u32 = 1 << 23;

type Made = Result<Reads, Why>;

thread_local! {
    static ASKED: Cell<bool> = const { Cell::new(false) };
    static MADE: Cell<Option<Made>> = const { Cell::new(None) };
}

struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        ASKED.set(self.0);
    }
}

pub fn translate_shared(container: &[u8]) -> Result<(HostShader, Reads), ShaderError> {
    let refused = |what| ShaderError::Unsupported { offset: 0, what };
    MADE.set(None);
    let mut shader = {
        let _restore = Restore(ASKED.replace(true));
        mesh_fold::without(|| with_promotions_off(|| translate_mesh(container)))?
    };
    let reads = MADE.take().ok_or(refused("no mesh program"))?.map_err(refused)?;
    shader.stage = HwStage::Vs;
    Ok((shader, reads))
}

pub(super) fn rewrite(s: &mut Shader) -> bool {
    if !ASKED.get() || s.pixel || s.mesh.is_none() {
        return false;
    }
    let made = shared(s);
    if made.is_err() {
        nothing_left(s);
    }
    MADE.set(Some(made));
    true
}

fn shared(s: &mut Shader) -> Made {
    let threads = threads_of(s)?;
    if threads > MOST_IN_A_GROUP {
        return Err("more threads than a list numbers");
    }
    if !s.prims.is_empty() {
        return Err("attributes of primitives, that a corner of several primitives cannot give");
    }
    one_lane(s, threads)?;
    let reads = reads::of(&s.m, threads, s.user_data)?;
    let body = s.m.blocks_in_order();
    let [first, again] = [(); 2].map(|()| s.m.copied(&body));
    let [finds, starts] = [&first, &again].map(|copy| copy[0].1);
    bodies(s, body);
    let [corners, draws] = [first, again].map(|copy| bodies(s, copy.into_iter().map(|c| c.1)));
    let entry = s.entry;
    let position = s.outputs.iter().position(|e| e.kind == 3).ok_or("a mesh program without a position")?;
    s.mesh = None;
    s.inputs.clear();
    let (vertex, instance) = (number(s, "SV_VertexID", 1), number(s, "SV_InstanceID", 2));
    let [low, up, unlisted] = [MOST_IN_A_GROUP - 1, CORNERS_AT, UNLISTED].map(|n| s.m.i32(n));
    let thread = s.m.bin(entry, Bin::And, vertex, low);
    let more = s.m.bin(entry, Bin::LShr, vertex, up);
    let group = s.m.bin(entry, Bin::Add, instance, more);
    let listed = s.m.cmp(entry, pred::IULT, vertex, unlisted);
    let mut with: HashMap<u32, V> = HashMap::new();
    let alone = s.m.new_block();
    s.m.terminate(entry, Term::Br(alone));
    let (found, joined, left) = corner_found(s, corners, (alone, finds), (vertex, instance), threads, &mut with)?;
    let of_a_corner = [(thread, found), (group, instance)].map(|(listed, unlisted)| {
        let met = s.m.phi(starts, s.t.i32);
        s.m.set_phi(met, vec![(listed, entry), (unlisted, joined.0)]);
        met
    });
    let [thread, group] = of_a_corner;
    s.m.terminate(joined.0, Term::CondBr(joined.1, starts, left));
    s.m.terminate(entry, Term::CondBr(listed, starts, alone));
    let end = s.m.new_block();
    let mut vertices = Stores::of_a_vertex(s, position);
    run_as(s, draws, &Lane { thread, group, threads }, &mut with, |s, b, c, args| match c {
        code::MESH_VERTEX if own_index(s, args[5]) => vertices.output(s, b, 0, args),
        code::MESH_VERTEX => Err("a vertex written by another thread"),
        _ => Ok(()),
    })?;
    let own = vertices.met(s, end);
    for ((id, col), v) in vertices.outputs.into_iter().zip(own) {
        store_output(s, end, id, col, v);
    }
    s.m.terminate(end, Term::Ret);
    s.threads = None;
    settle(s, &with);
    Ok(reads)
}

fn corner_found(
    s: &mut Shader,
    bodies: Vec<(usize, Vec<u32>)>,
    (at, finds): (usize, usize),
    (vertex, group): (V, V),
    threads: u32,
    with: &mut HashMap<u32, V>,
) -> Result<(V, (usize, V), usize), Why> {
    let [own, three] = [UNLISTED - 1, 3].map(|n| s.m.i32(n));
    let number = s.m.bin(at, Bin::And, vertex, own);
    let primitive = s.m.bin(at, Bin::UDiv, number, three);
    let corner = s.m.bin(at, Bin::URem, number, three);
    s.m.terminate(at, Term::Br(finds));
    let mut primitives = Stores::of_a_primitive(s);
    run_as(s, bodies, &Lane { thread: primitive, group, threads }, with, |s, b, c, args| match c {
        code::MESH_VERTEX | code::MESH_PRIMITIVE => Ok(()),
        _ => primitives.list(s, b, c, args),
    })?;
    let (join, left) = (s.m.new_block(), s.m.new_block());
    let list = primitives.met(s, join);
    let mut on = s.m.cmp(join, pred::IULT, primitive, list[LIMIT]);
    for (a, b) in [(0, 1), (1, 2), (0, 2)] {
        let apart = s.m.cmp(join, pred::NE, list[a], list[b]);
        on = s.m.bin(join, Bin::And, on, apart);
    }
    let mut thread = list[0];
    for (k, &other) in list[1..3].iter().enumerate() {
        let n = s.m.i32(k as u32 + 1);
        let this = s.m.cmp(join, pred::EQ, corner, n);
        thread = s.m.select(join, this, other, thread);
    }
    s.m.terminate(left, Term::Ret);
    Ok((thread, (join, on), left))
}

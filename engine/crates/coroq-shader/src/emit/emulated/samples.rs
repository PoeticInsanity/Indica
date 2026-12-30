// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::bitcode::{Attr, Bin, Cast, Term, V, pred};
use super::super::container::SigElement;
use super::super::shader::{Mesh, Shader, flags};
use super::super::{HostShader, UserData};
use super::drawable::Corners;
use crate::HwStage;
use crate::native::RootType;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Meshes {
    pub threads: u32,
    pub vertices: u32,
    pub primitives: u32,
    pub counted: bool,
    pub clipped: bool,
    pub of_primitives: bool,
    pub first_lane: bool,
    pub cut_short: bool,
    pub quads: bool,
    pub shared: bool,
    pub voted: bool,
    pub in_parts: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pixels {
    Bits,
    Blended,
    Weights,
    Unread,
    Thrown,
    Sums,
}

impl Pixels {
    pub fn weighed(self) -> bool {
        !matches!(self, Pixels::Bits | Pixels::Blended)
    }

    pub fn wants_corners(self) -> bool {
        self == Pixels::Weights
    }
}

pub const CONSTANTS: u32 = 4;

const POSITION: usize = 0;
const COLOUR: usize = 1;
const FLAT: usize = 2;
const CLIP: usize = 3;
const TINT: usize = 0;
const SERIAL: usize = 1;

fn element(name: &str, kind: u8, comp: u8, interp: u8, row: Option<u32>, cols: u8) -> SigElement {
    SigElement { name: name.into(), index: 0, kind, comp, interp, row, col: 0, cols, usage: 0, half: false }
}

fn of_vertices(clipped: bool) -> Vec<SigElement> {
    let mut all = vec![
        element("SV_Position", 3, 9, 4, Some(0), 4),
        element("COLOUR", 0, 9, 2, Some(1), 4),
        element("FLAT", 0, 5, 1, Some(2), 2),
    ];
    if clipped {
        all.push(element("SV_ClipDistance", 6, 9, 2, Some(3), 2));
    }
    all
}

fn of_primitives() -> Vec<SigElement> {
    vec![element("TINT", 0, 9, 1, Some(4), 4), element("SERIAL", 0, 5, 1, Some(5), 1)]
}

struct Make {
    s: Shader,
    at: usize,
}

impl Make {
    fn new(pixel: bool) -> Self {
        let s = Shader::new(pixel);
        Make { at: s.entry, s }
    }

    fn int(&mut self, n: u32) -> V {
        self.s.m.i32(n)
    }

    fn bin(&mut self, op: Bin, a: V, b: V) -> V {
        self.s.m.bin(self.at, op, a, b)
    }

    fn by(&mut self, op: Bin, a: V, n: u32) -> V {
        let n = self.int(n);
        self.bin(op, a, n)
    }

    fn cmp(&mut self, how: u8, a: V, b: V) -> V {
        self.s.m.cmp(self.at, how, a, b)
    }

    fn select(&mut self, on: V, a: V, b: V) -> V {
        self.s.m.select(self.at, on, a, b)
    }

    fn mix(&mut self, x: V) -> V {
        let x = self.by(Bin::Mul, x, 0x9e37_79b1);
        let high = self.by(Bin::LShr, x, 15);
        let x = self.bin(Bin::Xor, x, high);
        let x = self.by(Bin::Mul, x, 0x85eb_ca77);
        let high = self.by(Bin::LShr, x, 13);
        self.bin(Bin::Xor, x, high)
    }

    fn part(&mut self, x: V, shift: u32, bits: u32) -> V {
        let x = self.by(Bin::LShr, x, shift);
        self.by(Bin::And, x, (1 << bits) - 1)
    }

    fn scaled(&mut self, x: V, scale: f32, more: f32) -> V {
        let float = self.s.t.f32;
        let x = self.s.m.cast(self.at, Cast::UiToFp, x, float);
        let (scale, more) = (self.s.m.f32(scale.to_bits()), self.s.m.f32(more.to_bits()));
        let x = self.bin(Bin::Mul, x, scale);
        self.bin(Bin::Add, x, more)
    }

    fn bits(&mut self, x: V) -> V {
        let word = self.s.t.i32;
        self.s.m.cast(self.at, Cast::Bitcast, x, word)
    }

    fn under(&mut self, on: V, then: impl FnOnce(&mut Self)) {
        let (inside, after) = (self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(self.at, Term::CondBr(on, inside, after));
        self.at = inside;
        then(self);
        self.s.m.terminate(self.at, Term::Br(after));
        self.at = after;
    }

    fn turns(&mut self, turns: V, each: impl FnOnce(&mut Self, V)) {
        let (enter, head, after) = (self.at, self.s.m.new_block(), self.s.m.new_block());
        let (word, zero) = (self.s.t.i32, self.int(0));
        self.s.m.terminate(enter, Term::Br(head));
        self.at = head;
        let turn = self.s.m.phi(head, word);
        each(self, turn);
        let next = self.by(Bin::Add, turn, 1);
        let more = self.cmp(pred::IULT, next, turns);
        self.s.m.terminate(self.at, Term::CondBr(more, head, after));
        self.s.m.set_phi(turn, vec![(zero, enter), (next, self.at)]);
        self.at = after;
    }

    fn output(&mut self, id: usize, col: u8, v: V, of: V, primitive: bool) {
        let s = &mut self.s;
        let element = if primitive { &mut s.prims[id] } else { &mut s.outputs[id] };
        element.usage |= 1 << col;
        let suffix = if element.comp == 9 { "f32" } else { "i32" };
        let (name, op) = if primitive { ("storePrimitiveOutput", 172) } else { ("storeVertexOutput", 171) };
        let args = [s.m.i32(id as u32), s.m.i32(0), s.m.i8(col), v, of];
        let void = s.t.void;
        s.op(self.at, &format!("{name}.{suffix}"), Attr::NoUnwind, void, op, &args);
    }

    fn own_output(&mut self, id: usize, col: u8, v: V) {
        let s = &mut self.s;
        s.outputs[id].usage |= 1 << col;
        let name = if s.outputs[id].comp == 9 { "storeOutput.f32" } else { "storeOutput.i32" };
        let args = [s.m.i32(id as u32), s.m.i32(0), s.m.i8(col), v];
        let void = s.t.void;
        s.op(self.at, name, Attr::NoUnwind, void, 5, &args);
    }

    fn mesh_op(&mut self, name: &str, op: u32, args: &[V]) {
        let void = self.s.t.void;
        self.s.op(self.at, name, Attr::NoUnwind, void, op, args);
    }

    fn first_lane(&mut self, x: V) -> V {
        self.s.flags |= flags::WAVE_OPS;
        let word = self.s.t.i32;
        self.s.op(self.at, "waveReadLaneFirst.i32", Attr::NoUnwind, word, 118, &[x])
    }

    fn each_lane_in_turn(&mut self, x: V) -> V {
        let (head, own, after) = (self.s.m.new_block(), self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(self.at, Term::Br(head));
        self.at = head;
        let first = self.first_lane(x);
        let same = self.cmp(pred::EQ, x, first);
        self.s.m.terminate(head, Term::CondBr(same, own, head));
        self.at = own;
        let made = self.by(Bin::Mul, first, 3);
        self.s.m.terminate(own, Term::Br(after));
        self.at = after;
        made
    }

    fn each_lane_in_turn_counted(&mut self, x: V) -> V {
        let (enter, head, after) = (self.at, self.s.m.new_block(), self.s.m.new_block());
        let (word, zero, most) = (self.s.t.i32, self.int(0), self.int(4096));
        self.s.m.terminate(enter, Term::Br(head));
        self.at = head;
        let [round, was] = [(); 2].map(|()| self.s.m.phi(head, word));
        let first = self.first_lane(x);
        let same = self.cmp(pred::EQ, first, x);
        let made = self.by(Bin::Mul, first, 5);
        let now = self.select(same, made, was);
        let next = self.by(Bin::Add, round, 1);
        let last = self.cmp(pred::IUGE, next, most);
        let done = self.bin(Bin::Or, same, last);
        self.s.m.terminate(head, Term::CondBr(done, after, head));
        for (phi, more) in [(round, next), (was, now)] {
            self.s.m.set_phi(phi, vec![(zero, enter), (more, head)]);
        }
        self.at = after;
        now
    }

    fn several_turns_each(&mut self, x: V, cut_short: bool) -> V {
        let turns = self.part(x, 0, 2);
        let (enter, head, after) = (self.at, self.s.m.new_block(), self.s.m.new_block());
        let (word, zero, most, no) = (self.s.t.i32, self.int(0), self.int(4096), self.s.m.bool(false));
        self.s.m.terminate(enter, Term::Br(head));
        self.at = head;
        let [round, turn, was] = [(); 3].map(|()| self.s.m.phi(head, word));
        let mine = self.by(Bin::Mul, turn, 256);
        let mine = self.bin(Bin::Add, mine, x);
        let first = self.first_lane(mine);
        let same = self.cmp(pred::EQ, first, mine);
        let made = self.by(Bin::Mul, was, 5);
        let made = self.bin(Bin::Add, made, first);
        let now = self.select(same, made, was);
        let more = self.by(Bin::Add, turn, 1);
        let then = self.select(same, more, turn);
        let enough = self.cmp(pred::IUGE, turn, turns);
        let out = self.select(same, enough, no);
        let next = self.by(Bin::Add, round, 1);
        let last = self.cmp(pred::IUGE, next, most);
        if !cut_short {
            self.s.m.mark_round_limit(last);
        }
        let done = self.bin(Bin::Or, out, last);
        self.s.m.terminate(head, Term::CondBr(done, after, head));
        for (phi, more) in [(round, next), (turn, then), (was, now)] {
            self.s.m.set_phi(phi, vec![(zero, enter), (more, head)]);
        }
        self.at = after;
        now
    }

    fn of_quad(&mut self, x: V, lane: u32) -> V {
        self.s.flags |= flags::WAVE_OPS;
        let (word, lane) = (self.s.t.i32, self.int(lane));
        self.s.op(self.at, "quadReadLaneAt.i32", Attr::NoUnwind, word, 122, &[x, lane])
    }

    fn lanes_where(&mut self, on: V) -> V {
        let word = self.s.t.i32;
        let four = self.s.m.named_struct("dx.types.fouri32", vec![word; 4]);
        let ballot = self.s.op(self.at, "waveActiveBallot", Attr::NoUnwind, four, 116, &[on]);
        let [low, high] = [0, 1].map(|n| {
            let bits = self.s.m.extract(self.at, ballot, n);
            self.s.op(self.at, "unaryBits.i32", Attr::ReadNone, word, 31, &[bits])
        });
        self.bin(Bin::Add, low, high)
    }

    fn either(&mut self, on: V, then: impl FnOnce(&mut Self) -> V, other: impl FnOnce(&mut Self) -> V) -> V {
        let [yes, no, after] = [(); 3].map(|()| self.s.m.new_block());
        self.s.m.terminate(self.at, Term::CondBr(on, yes, no));
        let mut met = Vec::new();
        self.at = yes;
        met.push((then(self), self.at));
        self.at = no;
        met.push((other(self), self.at));
        for &(_, from) in &met {
            self.s.m.terminate(from, Term::Br(after));
        }
        self.at = after;
        let word = self.s.t.i32;
        let phi = self.s.m.phi(after, word);
        self.s.m.set_phi(phi, met);
        phi
    }

    fn agreed(&mut self, x: V) -> V {
        let first = self.first_lane(x);
        let (same, none, yes) = (self.cmp(pred::EQ, first, x), self.s.m.bool(false), self.s.m.bool(true));
        let other = self.select(same, none, yes);
        let others = self.lanes_where(other);
        let zero = self.int(0);
        let apart = self.cmp(pred::NE, others, zero);
        self.either(apart, |k| k.each_lane_in_turn(x), |k| k.by(Bin::Mul, first, 3))
    }

    fn of_the_group(&mut self, threads: u32, thread: V, of_group: V, mine: V) -> V {
        self.s.lds_dwords = threads;
        let shared = self.s.lds();
        let place = self.s.m.element(self.at, shared, thread);
        self.s.m.store(self.at, place, mine);
        let meet = self.int(9);
        let void = self.s.t.void;
        self.s.op(self.at, "barrier", Attr::NoDuplicate, void, 80, &[meet]);
        let odd = self.by(Bin::And, of_group, 16);
        let zero = self.int(0);
        let odd = self.cmp(pred::NE, odd, zero);
        let which = self.either(odd, |k| k.int(5), |k| k.int(2));
        let own = self.by(Bin::And, thread, !7);
        let own = self.bin(Bin::Add, own, which);
        let back = self.int(threads - 1);
        let back = self.bin(Bin::Sub, back, thread);
        let [near, far] = [own, back].map(|at| {
            let place = self.s.m.element(self.at, shared, at);
            self.s.m.load(self.at, place)
        });
        let near = self.by(Bin::Mul, near, 3);
        self.bin(Bin::Add, near, far)
    }

    fn input(&mut self, id: usize, col: u8) -> V {
        let s = &mut self.s;
        s.inputs[id].usage |= 1 << col;
        let (name, ty) = if s.inputs[id].comp == 9 { ("loadInput.f32", s.t.f32) } else { ("loadInput.i32", s.t.i32) };
        let args = [s.m.i32(id as u32), s.m.i32(0), s.m.i8(col), s.m.undef(s.t.i32)];
        s.op(self.at, name, Attr::ReadNone, ty, 4, &args)
    }

    fn of_vertex(&mut self, id: usize, col: u8, vertex: u8) -> V {
        let s = &mut self.s;
        s.inputs[id].usage |= 1 << col;
        s.flags |= flags::BARYCENTRICS;
        let (name, ty) =
            if s.inputs[id].comp == 9 { ("attributeAtVertex.f32", s.t.f32) } else { ("attributeAtVertex.i32", s.t.i32) };
        let args = [s.m.i32(id as u32), s.m.i32(0), s.m.i8(col), s.m.i8(vertex)];
        s.op(self.at, name, Attr::ReadNone, ty, 137, &args)
    }

    fn sum(&mut self, id: usize, col: u8, [i, j]: [V; 2], way: u8) -> V {
        let [first, second, third] = [0, 1, 2].map(|vertex| self.of_vertex(id, col, vertex));
        let (second, third) = (self.bin(Bin::Sub, second, first), self.bin(Bin::Sub, third, first));
        let (word, float) = (self.s.t.i32, self.s.t.f32);
        let mut sum = first;
        for (apart, weight) in [(second, i), (third, j)] {
            if way == 0 {
                sum = self.s.op(self.at, "tertiary.f32", Attr::ReadNone, float, 46, &[weight, apart, sum]);
            } else {
                let more = self.bin(Bin::Mul, apart, weight);
                sum = self.bin(Bin::Add, sum, more);
            }
            if way == 2 {
                let bits = self.s.m.cast(self.at, Cast::Bitcast, sum, word);
                sum = self.s.m.cast(self.at, Cast::Bitcast, bits, float);
            }
        }
        self.bits(sum)
    }

    fn done(mut self, stage: HwStage, constants: u32) -> HostShader {
        self.s.m.terminate(self.at, Term::Ret);
        let dxil = self.s.finish();
        let user_data = (0..constants).map(|index| UserData { index, slot: 0, root: RootType::Constants, dword: index });
        HostShader { user_data: user_data.collect(), ..by_itself(stage, dxil) }
    }
}

pub(super) fn by_itself(stage: HwStage, dxil: Vec<u8>) -> HostShader {
    HostShader {
        stage,
        dxil,
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        direct_cbvs: Vec::new(),
        promoted_cbvs: Vec::new(),
        promoted_srvs: Vec::new(),
        promoted_table_srvs: Vec::new(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: Vec::new(),
        raw_uav_shift_base: 0,
        packed_shifts: false,
    }
}

pub fn mesh(p: Meshes) -> HostShader {
    mesh_told(p, None)
}

pub(super) fn mesh_told(p: Meshes, known: Option<[u32; 3]>) -> HostShader {
    let mut k = Make::new(false);
    k.s.threads = Some([p.threads, 1, 1]);
    k.s.mesh = Some(Mesh { max_vertices: p.vertices, max_primitives: p.primitives, topology: 2 });
    k.s.outputs = of_vertices(p.clipped);
    if p.of_primitives {
        k.s.prims = of_primitives();
    }
    k.s.user_data = CONSTANTS;
    let handle = k.s.user_data_handle();
    let (word, row) = (k.s.t.i32, k.s.t.cbuf_ret);
    let zero = k.int(0);
    let constants = k.s.op(k.at, "cbufferLoadLegacy.i32", Attr::ReadOnly, row, 59, &[handle, zero]);
    let read = [0, 1, 2].map(|n| k.s.m.extract(k.at, constants, n));
    let [salt, rejected, columns] = known.map_or(read, |all| all.map(|n| k.int(n)));
    let thread = k.s.op(k.at, "flattenedThreadIdInGroup.i32", Attr::ReadNone, word, 96, &[]);
    let group = k.s.op(k.at, "groupId.i32", Attr::ReadNone, word, 94, &[zero]);
    let of_group = k.bin(Bin::Xor, group, salt);
    let of_group = k.mix(of_group);
    let (mut vertices, mut primitives) = (k.int(p.vertices), k.int(p.primitives));
    if p.counted {
        let some = k.by(Bin::LShr, of_group, 3);
        primitives = k.by(Bin::URem, some, p.primitives + 1);
        let fewer = k.part(of_group, 9, 2);
        let fewer = k.bin(Bin::Sub, vertices, fewer);
        let none = k.cmp(pred::EQ, primitives, zero);
        vertices = k.select(none, zero, fewer);
    }
    k.mesh_op("setMeshOutputCounts", 168, &[vertices, primitives]);
    for pass in 0..p.primitives.div_ceil(p.threads) {
        let slot = k.by(Bin::Add, thread, pass * p.threads);
        let inside = k.cmp(pred::IULT, slot, primitives);
        k.under(inside, |k| k.mesh_op("emitIndices", 169, &[slot, zero, zero, zero]));
    }
    let mut own = thread;
    if p.first_lane {
        let all = k.first_lane(of_group);
        let same = k.cmp(pred::EQ, all, of_group);
        let turn = k.by(Bin::And, thread, 3);
        let turn = k.each_lane_in_turn(turn);
        let counted = k.part(thread, 2, 2);
        let counted = k.each_lane_in_turn_counted(counted);
        let turn = k.bin(Bin::Add, turn, counted);
        let several = k.several_turns_each(thread, p.cut_short);
        let turn = k.bin(Bin::Xor, turn, several);
        let other = k.by(Bin::Add, turn, 1000);
        let turn = k.select(same, turn, other);
        let turn = k.by(Bin::Mul, turn, 7919);
        own = k.bin(Bin::Add, thread, turn);
    }
    if p.quads {
        let mine = k.bin(Bin::Xor, thread, of_group);
        let mine = k.mix(mine);
        for lane in 0..4 {
            let other = k.of_quad(mine, lane);
            let more = k.bin(Bin::Xor, own, other);
            own = k.by(Bin::Mul, more, 31);
        }
    }
    if p.shared {
        let mine = k.bin(Bin::Add, thread, of_group);
        let mine = k.mix(mine);
        let met = k.of_the_group(p.threads, thread, of_group, mine);
        own = k.bin(Bin::Add, own, met);
    }
    if p.voted {
        let same = k.by(Bin::LShr, of_group, 7);
        let apart = k.by(Bin::And, thread, 3);
        for x in [same, apart] {
            let made = k.agreed(x);
            own = k.bin(Bin::Xor, own, made);
            own = k.by(Bin::Mul, own, 37);
        }
    }
    let inside = k.cmp(pred::IULT, thread, vertices);
    k.under(inside, |k| vertex(k, p, thread, own, of_group, columns));
    let inside = k.cmp(pred::IULT, thread, primitives);
    k.under(inside, |k| primitive(k, p, (thread, group), of_group, (vertices, rejected, columns)));
    k.done(HwStage::Ms, CONSTANTS)
}

fn vertex(k: &mut Make, p: Meshes, thread: V, own: V, of_group: V, columns: V) {
    let noise = k.by(Bin::Mul, own, 977);
    let noise = k.bin(Bin::Add, noise, of_group);
    let noise = k.mix(noise);
    let (column, line) = (k.bin(Bin::URem, thread, columns), k.bin(Bin::UDiv, thread, columns));
    let mut place = [column, line];
    for (axis, at) in place.iter_mut().enumerate() {
        let shift = 4 * axis as u32;
        let cell = k.part(of_group, shift, 4);
        let cell = k.by(Bin::Mul, cell, 16);
        let own = k.by(Bin::Mul, *at, 6);
        let off = k.part(noise, 3 * axis as u32, 3);
        let sum = k.bin(Bin::Add, cell, own);
        let sum = k.bin(Bin::Add, sum, off);
        *at = k.scaled(sum, 1.0 / 120.0, -1.1);
    }
    let w = k.part(noise, 14, 2);
    let w = k.scaled(w, 0.5, 1.0);
    let z = k.part(noise, 6, 8);
    let z = k.scaled(z, 1.0 / 280.0, 0.02);
    for (col, v) in [place[0], place[1], z].into_iter().enumerate() {
        let v = k.bin(Bin::Mul, v, w);
        k.output(POSITION, col as u8, v, thread, false);
    }
    k.output(POSITION, 3, w, thread, false);
    for col in 0..4 {
        let v = k.part(noise, 5 * col, 7);
        let v = k.scaled(v, 1.0 / 127.0, 0.0);
        k.output(COLOUR, col as u8, v, thread, false);
    }
    k.output(FLAT, 0, noise, thread, false);
    k.output(FLAT, 1, of_group, thread, false);
    if p.clipped {
        for col in 0..2 {
            let v = k.part(noise, 11 + 4 * col, 6);
            let v = k.scaled(v, 1.0 / 32.0, -0.4);
            k.output(CLIP, col as u8, v, thread, false);
        }
    }
    if p.in_parts {
        again_in_parts(k, thread, noise);
    }
}

fn again_in_parts(k: &mut Make, thread: V, noise: V) {
    let zero = k.int(0);
    let turns = k.by(Bin::And, thread, 3);
    let turns = k.by(Bin::Add, turns, 1);
    k.turns(turns, |k, turn| {
        let v = k.bin(Bin::Add, noise, turn);
        let v = k.mix(v);
        let odd = k.by(Bin::And, v, 1);
        let odd = k.cmp(pred::NE, odd, zero);
        k.output(FLAT, 0, v, thread, false);
        k.under(odd, |k| {
            let v = k.part(v, 8, 7);
            let v = k.scaled(v, 1.0 / 127.0, 0.0);
            k.output(COLOUR, 1, v, thread, false);
        });
    });
    let some = k.by(Bin::And, noise, 1 << 20);
    let some = k.cmp(pred::NE, some, zero);
    k.under(some, |k| {
        let v = k.by(Bin::Xor, noise, 0x5555);
        k.output(FLAT, 1, v, thread, false);
    });
}

fn primitive(k: &mut Make, p: Meshes, (thread, group): (V, V), of_group: V, (vertices, rejected, columns): (V, V, V)) {
    let zero = k.int(0);
    let quad = k.by(Bin::LShr, thread, 1);
    let odd = k.by(Bin::And, thread, 1);
    let odd = k.cmp(pred::NE, odd, zero);
    let wide = k.by(Bin::Sub, columns, 1);
    let (column, line) = (k.bin(Bin::URem, quad, wide), k.bin(Bin::UDiv, quad, wide));
    let first = k.bin(Bin::Mul, line, columns);
    let first = k.bin(Bin::Add, first, column);
    let right = k.by(Bin::Add, first, 1);
    let below = k.bin(Bin::Add, first, columns);
    let across = k.by(Bin::Add, below, 1);
    let mut corners = [k.select(odd, right, first), k.select(odd, across, right), below];
    let noise = k.by(Bin::Mul, thread, 733);
    let noise = k.bin(Bin::Add, noise, of_group);
    let noise = k.mix(noise);
    let kind = k.part(noise, 4, 4);
    let kind_of = |k: &mut Make, n: u32| {
        let n = k.int(n);
        k.cmp(pred::EQ, kind, n)
    };
    let twice = kind_of(k, 3);
    corners[1] = k.select(twice, corners[0], corners[1]);
    let every = k.by(Bin::Or, rejected, 1);
    let left = k.bin(Bin::URem, noise, every);
    let chosen = k.cmp(pred::EQ, left, zero);
    let asked = k.cmp(pred::NE, rejected, zero);
    let mut out = k.bin(Bin::And, chosen, asked);
    let written = k.int(p.vertices.min(p.threads));
    for corner in corners {
        let past = k.cmp(pred::IUGE, corner, written);
        out = k.bin(Bin::Or, out, past);
        let past = k.cmp(pred::IUGE, corner, vertices);
        out = k.bin(Bin::Or, out, past);
    }
    let corners = corners.map(|corner| k.select(out, zero, corner));
    k.mesh_op("emitIndices", 169, &[thread, corners[0], corners[1], corners[2]]);
    if p.of_primitives {
        for col in 0..4 {
            let v = k.part(noise, 6 * col, 8);
            let v = k.scaled(v, 1.0 / 255.0, 0.0);
            k.output(TINT, col as u8, v, thread, true);
        }
        let serial = k.by(Bin::Mul, group, 1024);
        let serial = k.bin(Bin::Add, serial, thread);
        k.output(SERIAL, 0, serial, thread, true);
    }
}

pub fn pixel(kind: Pixels, with_primitives: bool) -> HostShader {
    let mut k = Make::new(true);
    k.s.inputs = of_vertices(false);
    let tint = k.s.inputs.len();
    if with_primitives {
        k.s.inputs.extend(of_primitives());
    }
    let colours = if kind == Pixels::Blended { 9 } else { 5 };
    k.s.outputs = vec![element("SV_Target", 16, colours, 0, Some(0), 4)];
    let [i, j] = if kind.weighed() {
        let id = k.s.inputs.len();
        k.s.inputs.push(element("SV_Barycentrics", 28, 9, 2, None, 3));
        k.s.flags |= flags::BARYCENTRICS;
        [k.input(id, 1), k.input(id, 2)]
    } else {
        [k.s.m.f32(0); 2]
    };
    let flat = |k: &mut Make| {
        let (noise, group) = (k.input(FLAT, 0), k.input(FLAT, 1));
        k.bin(Bin::Xor, noise, group)
    };
    let mut target = match kind {
        Pixels::Bits | Pixels::Unread => {
            if kind == Pixels::Unread {
                k.bin(Bin::Add, i, j);
            }
            let [red, green, blue] = [0, 1, 2].map(|col| {
                let v = k.input(COLOUR, col);
                k.bits(v)
            });
            let flat = flat(&mut k);
            [red, green, blue, flat]
        }
        Pixels::Blended => {
            let mut all = [0, 1, 2, 3].map(|col| k.input(COLOUR, col));
            let half = k.s.m.f32(0.5f32.to_bits());
            all[3] = k.bin(Bin::Mul, all[3], half);
            all
        }
        Pixels::Thrown => {
            let [red, green, blue, alpha] = [0, 1, 2, 3].map(|col| k.input(COLOUR, col));
            let least = k.s.m.f32(0.4f32.to_bits());
            let kept = k.cmp(pred::OGT, alpha, least);
            let red = k.select(kept, red, i);
            let red = k.bits(red);
            let (green, old) = (k.bits(green), k.bits(j));
            let green = k.select(kept, green, old);
            let blue = k.either(kept, |k| k.bits(blue), |k| k.bits(i));
            let (flat, yes, void) = (flat(&mut k), k.s.m.bool(true), k.s.t.void);
            let thrown = k.bin(Bin::Xor, kept, yes);
            k.s.op(k.at, "discard", Attr::NoUnwind, void, 82, &[thrown]);
            [red, green, blue, flat]
        }
        Pixels::Sums => {
            k.s.inputs[COLOUR].interp = 1;
            let [red, green, blue] = [0, 1, 2].map(|col| k.sum(COLOUR, col, [i, j], col));
            let flat = flat(&mut k);
            [red, green, blue, flat]
        }
        Pixels::Weights => {
            k.s.inputs[COLOUR].interp = 1;
            let shade = k.sum(COLOUR, 0, [i, j], 1);
            let mut flat = k.int(0);
            for vertex in 0..3 {
                let own = k.of_vertex(FLAT, 0, vertex);
                let own = k.bin(Bin::Add, own, flat);
                flat = k.mix(own);
            }
            let [i, j] = [i, j].map(|v| k.bits(v));
            [i, j, shade, flat]
        }
    };
    if with_primitives {
        let serial = k.input(tint + SERIAL, 0);
        if kind == Pixels::Blended {
            for (col, v) in target.iter_mut().enumerate().take(3) {
                let own = k.input(tint + TINT, col as u8);
                *v = k.bin(Bin::Mul, *v, own);
            }
        } else {
            let own = k.input(tint + TINT, 3);
            let own = k.bits(own);
            let own = k.bin(Bin::Xor, own, serial);
            target[3] = k.bin(Bin::Xor, target[3], own);
        }
    }
    for (col, v) in target.into_iter().enumerate() {
        k.own_output(0, col as u8, v);
    }
    k.done(HwStage::Ps, 0)
}

pub fn strip() -> HostShader {
    let mut k = Make::new(false);
    k.s.outputs = of_vertices(false);
    k.s.inputs = vec![element("SV_VertexID", 1, 5, 0, Some(0), 1)];
    k.s.user_data = CONSTANTS;
    let handle = k.s.user_data_handle();
    let row = k.s.t.cbuf_ret;
    let zero = k.int(0);
    let constants = k.s.op(k.at, "cbufferLoadLegacy.i32", Attr::ReadOnly, row, 59, &[handle, zero]);
    let salt = k.s.m.extract(k.at, constants, 0);
    let number = k.input(0, 0);
    let of_draw = k.mix(salt);
    let own = k.bin(Bin::Add, of_draw, number);
    let noise = k.mix(own);
    let one = k.s.m.f32(1.0f32.to_bits());
    let (side, line) = (k.by(Bin::And, number, 1), k.by(Bin::LShr, number, 1));
    for (axis, at) in [side, line].into_iter().enumerate() {
        let corner = k.part(of_draw, 6 * axis as u32, 5);
        let at = k.by(Bin::Mul, at, 9);
        let at = k.bin(Bin::Add, at, corner);
        let at = k.scaled(at, 1.0 / 20.0, -1.0);
        k.own_output(POSITION, axis as u8, at);
    }
    let depth = k.part(noise, 3, 5);
    let depth = k.scaled(depth, 1.0 / 40.0, 0.1);
    k.own_output(POSITION, 2, depth);
    k.own_output(POSITION, 3, one);
    for col in 0..4 {
        let v = k.part(noise, 7 * col, 7);
        let v = k.scaled(v, 1.0 / 127.0, 0.0);
        k.own_output(COLOUR, col as u8, v);
    }
    k.own_output(FLAT, 0, noise);
    k.own_output(FLAT, 1, of_draw);
    k.done(HwStage::Vs, CONSTANTS)
}

const NO_NUMBER: u32 = 0x7fc0_0000;

pub(super) fn after(outputs: &[SigElement]) -> HostShader {
    let mut k = Make::new(true);
    let read = outputs.iter().filter(|e| e.kind == 0 && e.row.is_some());
    k.s.inputs = read.map(|e| SigElement { usage: 0, interp: 1, ..e.clone() }).collect();
    k.s.outputs = vec![element("SV_Target", 16, 5, 0, Some(0), 4)];
    let mut target = [k.int(1); 4];
    let all = k.s.inputs.len();
    for id in 0..all {
        let (cols, float) = (k.s.inputs[id].cols, k.s.inputs[id].comp == 9);
        for col in 0..cols {
            let mut v = k.input(id, col);
            if float {
                let (is_none, bits, none) = (k.cmp(pred::UNO, v, v), k.bits(v), k.int(NO_NUMBER));
                v = k.select(is_none, none, bits);
            }
            let met = &mut target[4 * id / all];
            let sum = k.bin(Bin::Xor, *met, v);
            *met = k.mix(sum);
        }
    }
    for (col, v) in target.into_iter().enumerate() {
        k.own_output(0, col as u8, v);
    }
    k.done(HwStage::Ps, 0)
}

const CELLS: u32 = 8;
pub const TRIANGLES: u32 = 2 * CELLS * CELLS;

fn given_by_vertices(kind: u8) -> bool {
    matches!(kind, 0 | 3..=7)
}

pub(super) fn ahead_of(pixel: &[SigElement], seed: u32, corners: Corners) -> HostShader {
    let mut k = Make::new(false);
    k.s.outputs = pixel
        .iter()
        .filter(|e| e.row.is_some() && given_by_vertices(e.kind))
        .map(|e| SigElement { usage: 0, interp: e.interp.max(1), ..e.clone() })
        .collect();
    if !k.s.outputs.iter().any(|e| e.kind == 3) {
        let taken: Vec<u32> = k.s.outputs.iter().filter_map(|e| e.row).collect();
        let row = (0..32).rev().find(|row| !taken.contains(row));
        k.s.outputs.push(element("SV_Position", 3, 9, 4, row, 4));
    }
    k.s.inputs = vec![element("SV_VertexID", 1, 5, 0, Some(0), 1)];
    let number = k.input(0, 0);
    let three = k.int(3);
    let (triangle, corner) = (k.bin(Bin::UDiv, number, three), k.bin(Bin::URem, number, three));
    let (one, two, zero) = (k.int(1), k.int(2), k.int(0));
    let (cell, half) = (k.by(Bin::LShr, triangle, 1), k.by(Bin::And, triangle, 1));
    let second = k.cmp(pred::EQ, half, one);
    let [at_first, at_second, at_third] = [zero, one, two].map(|n| k.cmp(pred::EQ, corner, n));
    let past = k.s.m.bin(k.at, Bin::Or, at_first, at_second);
    let right = k.select(second, past, at_second);
    let past = k.s.m.bin(k.at, Bin::Or, at_second, at_third);
    let low = k.select(second, past, at_third);
    let (column, line) = (k.by(Bin::URem, cell, CELLS), k.by(Bin::UDiv, cell, CELLS));
    let owner = if corners == Corners::Alike { triangle } else { number };
    let own = k.by(Bin::Add, owner, seed.wrapping_mul(7919).wrapping_add(1));
    let own = k.mix(own);
    let float = |n: f32| n.to_bits();
    let w = if corners == Corners::InDepth {
        let w = k.part(own, 3, 2);
        k.scaled(w, 0.5, 1.0)
    } else {
        k.s.m.f32(float(1.0))
    };
    let step = 2.0 / CELLS as f32;
    let place = [(column, right, step), (line, low, -step)].map(|(at, far, step)| {
        let next = k.by(Bin::Add, at, 1);
        let at = k.select(far, next, at);
        let at = k.scaled(at, step, -step.signum());
        k.bin(Bin::Mul, at, w)
    });
    let half = k.s.m.f32(float(0.5));
    let depth = k.bin(Bin::Mul, w, half);
    for id in 0..k.s.outputs.len() {
        let e = k.s.outputs[id].clone();
        for col in 0..e.cols {
            let v = match (e.kind, col) {
                (3, 0 | 1) => place[usize::from(col)],
                (3, 2) => depth,
                (3, _) => w,
                (4 | 5, _) => zero,
                (6 | 7, _) => half,
                _ => {
                    let place = e.row.unwrap_or(0) * 4 + u32::from(e.col + col);
                    let noise = k.by(Bin::Add, own, place.wrapping_mul(977));
                    let noise = k.mix(noise);
                    if e.comp != 9 {
                        k.part(noise, 5, 3)
                    } else {
                        let noise = k.part(noise, 5, 10);
                        let (scale, more) = if place % 3 == 0 { (4.0 / 1024.0, -2.0) } else { (1.0 / 1024.0, 0.0) };
                        k.scaled(noise, scale, more)
                    }
                }
            };
            k.own_output(id, col, v);
        }
    }
    k.done(HwStage::Vs, 0)
}

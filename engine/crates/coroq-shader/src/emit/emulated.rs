// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};

use super::HostShader;
use super::bitcode::emulated::{Exchanges, LaneRead, Lanes, Ordinary, Rule, Who};
use super::bitcode::sig_ids::{INPUT_READS, renumber};
use super::bitcode::{Attr, Bin, Cast, Term, V, code, opt, pred, strict_kind};
use super::by_hash::Feed;
use super::container::SigElement;
use super::out_rows;
use super::shader::{Geometry, Shader, flags};
use crate::dxbc::{Container, FourCC};
use crate::native::StageIo;
use crate::{HwStage, ShaderError};

#[cfg(feature = "test-kernels")]
pub mod drawable;
#[cfg(feature = "test-kernels")]
pub mod probe;
#[cfg(feature = "test-kernels")]
pub mod samples;
pub mod shared;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Form {
    Weights,
    Corner,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Form::Weights => "weights",
            Form::Corner => "corner",
        }
    }

    pub fn stage(self) -> HwStage {
        match self {
            Form::Weights => HwStage::Ps,
            Form::Corner => HwStage::Vs,
        }
    }

    fn program_kind(self) -> u32 {
        match self {
            Form::Weights => 0,
            Form::Corner => 1,
        }
    }
}

const MOST_IN_A_GROUP: u32 = 256;
const LAST_ROW: u32 = 31;
const WEIGHTS: &str = "CORNER_WEIGHTS";
const CORNERS: [&str; 2] = ["CORNER_B_", "CORNER_C_"];
const TAG: u64 = 0x454d_554c_4154_4544;
const VERSION: u64 = 1;

type Why = &'static str;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Forms {
    pub mesh: Option<Form>,
    pub weights: bool,
}

impl Forms {
    pub const NONE: Forms = Forms { mesh: None, weights: false };

    fn of(self, stage: HwStage) -> Option<Form> {
        match stage {
            HwStage::Ms => self.mesh,
            HwStage::Ps => self.weights.then_some(Form::Weights),
            _ => None,
        }
    }
}

impl From<Form> for Forms {
    fn from(form: Form) -> Self {
        match form {
            Form::Weights => Forms { mesh: None, weights: true },
            form => Forms { mesh: Some(form), weights: false },
        }
    }
}

thread_local! {
    static FORMS: Cell<Forms> = const { Cell::new(Forms::NONE) };
    static REFUSED: Cell<Option<Why>> = const { Cell::new(None) };
    static WAVE: Cell<u32> = const { Cell::new(64) };
}

struct Restore(Forms);

impl Drop for Restore {
    fn drop(&mut self) {
        FORMS.set(self.0);
    }
}

pub fn with_forms<R>(forms: impl Into<Forms>, f: impl FnOnce() -> R) -> R {
    let _restore = Restore(FORMS.replace(forms.into()));
    f()
}

pub fn asked() -> Forms {
    FORMS.get()
}

pub(super) fn scoped() -> bool {
    asked() != Forms::NONE
}

pub(super) fn of_waves(wide: bool) {
    WAVE.set(if wide { 64 } else { 32 });
}

pub(super) fn feed(f: &mut Feed, c: &Container) -> bool {
    if !scoped() {
        return false;
    }
    let Some(form) = super::translated_program(c).ok().and_then(|p| asked().of(p.stage)) else { return false };
    f.u64(TAG);
    f.u64(VERSION);
    f.u64(form as u64);
    f.list(&super::was::digest(sources()), |f, &b| f.u8(b));
    true
}

pub fn sources() -> &'static [u8; 32] {
    const SOURCES: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/emulated_sources.rs"));
    &SOURCES
}

pub fn translate(container: &[u8], form: Form) -> Result<HostShader, ShaderError> {
    let refused = |what| ShaderError::Unsupported { offset: 0, what };
    REFUSED.set(None);
    let mut shader = with_forms(form, || super::translate(container))?;
    if let Some(why) = REFUSED.take() {
        return Err(refused(why));
    }
    if !takes(&shader.dxil, form) {
        return Err(refused("a program without the form asked for"));
    }
    shader.stage = form.stage();
    Ok(shader)
}

pub fn takes(dxil: &[u8], form: Form) -> bool {
    program_kind(dxil) == Some(form.program_kind()) && !(form == Form::Weights && reads_barycentrics(dxil))
}

fn program_kind(dxil: &[u8]) -> Option<u32> {
    let c = Container::parse(dxil).ok()?;
    let code = c.part(FourCC::DXIL)?.data;
    crate::dxbc::u32_at(code, 0).ok().map(|v| v >> 16)
}

pub fn reads_barycentrics(dxil: &[u8]) -> bool {
    let Ok(c) = Container::parse(dxil) else { return false };
    c.part(FourCC::SFI0)
        .and_then(|p| crate::dxbc::u32_at(p.data, 0).ok())
        .is_some_and(|features| features & 0x2_0000 != 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Groups {
    pub threads: u32,
    pub primitives: u32,
}

pub fn groups(container: &[u8]) -> Result<Groups, ShaderError> {
    let native = super::translated_program(&Container::parse(container)?)?;
    let StageIo::Ms(ms) = &native.io else {
        return Err(ShaderError::Malformed("no mesh program"));
    };
    Ok(Groups { threads: ms.threads, primitives: ms.max_primitives.min(ms.threads) })
}

pub(super) fn rewrite(s: &mut Shader) {
    if shared::rewrite(s) {
        return;
    }
    #[cfg(feature = "test-kernels")]
    drawable::settle_ahead(s);
    as_asked(s);
    #[cfg(feature = "test-kernels")]
    drawable::settle(s);
}

fn as_asked(s: &mut Shader) {
    let stage = match (s.pixel, s.mesh) {
        (true, _) => HwStage::Ps,
        (_, Some(_)) => HwStage::Ms,
        _ => return,
    };
    let Some(form) = asked().of(stage) else { return };
    let done = match form {
        Form::Weights if s.flags & flags::BARYCENTRICS == 0 => return,
        Form::Weights => weights(s),
        Form::Corner => corner(s),
    };
    REFUSED.set(done.err());
    if done.is_err() {
        nothing_left(s);
    }
}

fn nothing_left(s: &mut Shader) {
    *s = Shader::new(!s.pixel);
    let entry = s.entry;
    s.m.terminate(entry, Term::Ret);
}

fn free_rows(taken: &[SigElement]) -> impl Iterator<Item = u32> + use<> {
    let rows: Vec<u32> = taken.iter().filter_map(|e| e.row).collect();
    (0..=LAST_ROW).rev().filter(move |r| !rows.contains(r))
}

fn optimised(s: &mut Shader) {
    if super::fast_fp() {
        s.m.set_fast_fp(true);
        let strict = |id: &usize| strict_kind(u32::from(s.outputs[*id].kind));
        s.m.set_strict_outputs((0..s.outputs.len()).filter(strict).map(|id| id as u32).collect());
    }
    s.m.keep_heap_marks(super::amd::kept_heap_marks(), super::amd::kept_first_lane(true));
    s.m.optimise_in(super::shader_opt() & opt::MODULE & !opt::ASKS, false);
    s.m.drop_unneeded();
    s.m.forget_the_dropped();
}

fn weights(s: &mut Shader) -> Result<(), Why> {
    let weighted: Vec<usize> = (0..s.inputs.len()).filter(|&i| s.inputs[i].kind == 28).collect();
    optimised(s);
    let reads: Vec<u32> = s.m.input_reads(code::LOAD_INPUT).into_iter().filter(|x| weighted.contains(&x.1)).map(|x| x.0).collect();
    if !reads.is_empty() {
        s.m.settle_unread_halves(&reads);
        s.m.settle_known_ways(&weighted, &reads);
        s.m.settle_the_unseen(&weighted, &reads);
        s.m.drop_unneeded();
        interpolate(s, &weighted);
    }
    corners(s, &weighted)?;
    s.m.drop_unneeded();
    let mut next = 0;
    let map: Vec<Option<u32>> = (0..s.inputs.len())
        .map(|i| {
            let kept = !weighted.contains(&i) || s.inputs[i].usage != 0;
            next += u32::from(kept);
            kept.then(|| next - 1)
        })
        .collect();
    renumber(&mut s.m, &INPUT_READS, &map, false)?;
    let mut kept = map.iter().map(Option::is_some);
    s.inputs.retain(|_| kept.next().unwrap_or(true));
    s.flags &= !flags::BARYCENTRICS;
    Ok(())
}

fn note_usage(s: &mut Shader) {
    let noted = |e: &SigElement| out_rows::packs(e.kind);
    s.inputs.iter_mut().filter(|e| noted(e)).for_each(|e| e.usage = 0);
    for read in INPUT_READS {
        for (i, id) in s.m.input_reads(read) {
            let col = s.m.op_args(i).get(3).and_then(|&c| s.m.int_value(c));
            if let (Some(e), Some(col)) = (s.inputs.get_mut(id).filter(|e| noted(e)), col) {
                e.usage |= 1 << (col & 3);
            }
        }
    }
}

fn interpolate(s: &mut Shader, weighted: &[usize]) {
    note_usage(s);
    let mut sums = s.m.ordinary_sums(weighted);
    sums.retain(|_, sum| s.inputs[sum.input].comp == 9);
    if sums.is_empty() {
        return;
    }
    let mut without = s.m.clone();
    let zero = without.f32(0);
    without.replace_values(&sums.keys().map(|&i| (i, zero)).collect());
    without.drop_unneeded();
    let otherwise: Vec<usize> = INPUT_READS.into_iter().flat_map(|read| without.input_reads(read)).map(|x| x.1).collect();
    let mut modes: Vec<BTreeSet<u8>> = vec![BTreeSet::new(); s.inputs.len()];
    for (id, e) in s.inputs.iter().enumerate().filter(|(id, e)| e.usage != 0 && otherwise.contains(id)) {
        modes[id].insert(e.interp);
    }
    for sum in sums.values() {
        modes[sum.input].insert(s.inputs[sum.weights].interp);
    }
    let alike = |sum: &Ordinary| {
        let row = |e: &SigElement| out_rows::packs(e.kind) && e.row == s.inputs[sum.input].row;
        let of_row = s.inputs.iter().zip(&modes).filter(|(e, _)| row(e));
        of_row.flat_map(|x| x.1).collect::<BTreeSet<_>>().len() == 1
    };
    sums.retain(|_, sum| alike(sum));
    let mut with: HashMap<u32, V> = HashMap::new();
    for b in s.m.blocks_in_order() {
        for i in s.m.take_body(b) {
            match sums.get(&i) {
                Some(&Ordinary { input, col, weights }) => {
                    s.inputs[input].interp = s.inputs[weights].interp;
                    let v = load(s, b, input, col, false, None);
                    with.insert(i, v);
                }
                None => s.m.put_back(b, i),
            }
        }
    }
    s.m.replace_values(&with);
    s.m.drop_unneeded();
    note_usage(s);
    s.one_mode_per_row();
}

fn corners(s: &mut Shader, weighted: &[usize]) -> Result<(), Why> {
    let blocks = s.m.blocks_in_order();
    let mut corners: HashMap<(usize, i64), usize> = HashMap::new();
    let mut added: Vec<SigElement> = Vec::new();
    let mut with: HashMap<u32, V> = HashMap::new();
    for &id in weighted {
        s.inputs[id].usage = 0;
    }
    for &b in &blocks {
        for i in s.m.take_body(b) {
            match s.m.op_code(i) {
                Some(code::LOAD_INPUT) => {
                    let args = s.m.op_args(i);
                    let id = s.m.int_value(args[1]).ok_or("an input without its number")? as usize;
                    if !weighted.contains(&id) {
                        s.m.put_back(b, i);
                        continue;
                    }
                    let col = s.m.int_value(args[3]).filter(|c| (1..3).contains(c)).ok_or("a third weight")? as u8;
                    let r = read_input(s, b, id, col - 1);
                    with.insert(i, r);
                }
                Some(code::VERTEX_VALUE) => {
                    let args = s.m.op_args(i);
                    let id = s.m.int_value(args[1]).ok_or("an input without its number")? as usize;
                    let col = s.m.int_value(args[3]).ok_or("an input without its column")? as u8;
                    let corner = s.m.int_value(args[4]).ok_or("a vertex without its number")?;
                    let at = match corner {
                        0 => id,
                        1 | 2 => {
                            let next = s.inputs.len() + added.len();
                            *corners.entry((id, corner)).or_insert_with(|| {
                                let e = &s.inputs[id];
                                added.push(SigElement {
                                    name: format!("{}{}", CORNERS[corner as usize - 1], e.name),
                                    interp: 1,
                                    row: None,
                                    usage: 0,
                                    ..e.clone()
                                });
                                next
                            })
                        }
                        _ => return Err("a fourth vertex"),
                    };
                    let base = s.inputs.len();
                    let r = if at < base {
                        read_input(s, b, at, col)
                    } else {
                        added[at - base].usage |= 1 << col;
                        let int = added[at - base].comp != 9;
                        load(s, b, at, col, int, None)
                    };
                    with.insert(i, r);
                }
                _ => s.m.put_back(b, i),
            }
        }
    }
    s.m.replace_values(&with);
    let mut rows = free_rows(&s.inputs);
    let used: Vec<usize> = weighted.iter().copied().filter(|&id| s.inputs[id].usage != 0).collect();
    for (n, id) in used.into_iter().enumerate() {
        let e = &mut s.inputs[id];
        *e = SigElement {
            name: WEIGHTS.into(),
            index: n as u32,
            kind: 0,
            comp: 9,
            interp: e.interp,
            row: Some(rows.next().ok_or("no input row left for the weights")?),
            col: 0,
            cols: 2,
            usage: e.usage,
            half: false,
        };
    }
    let mut row = None;
    let mut next = 4;
    for e in &mut added {
        if next + e.cols > 4 {
            row = Some(rows.next().ok_or("no input row left for the corners")?);
            next = 0;
        }
        (e.row, e.col) = (row, next);
        next += e.cols;
    }
    drop(rows);
    s.inputs.extend(added);
    Ok(())
}

fn read_input(s: &mut Shader, block: usize, id: usize, col: u8) -> V {
    let e = &mut s.inputs[id];
    e.usage |= 1 << col;
    let int = e.comp != 9;
    load(s, block, id, col, int, None)
}

fn load(s: &mut Shader, block: usize, id: usize, col: u8, int: bool, vertex: Option<u32>) -> V {
    let (name, ty) = if int { ("loadInput.i32", s.t.i32) } else { ("loadInput.f32", s.t.f32) };
    let vertex = match vertex {
        Some(k) => s.m.i32(k),
        None => s.m.undef(s.t.i32),
    };
    let args = [s.m.i32(id as u32), s.m.i32(0), s.m.i8(col), vertex];
    s.op(block, name, Attr::ReadNone, ty, 4, &args)
}

fn threads_of(s: &Shader) -> Result<u32, Why> {
    let mesh = s.mesh.ok_or("no mesh program")?;
    let threads = s.threads.ok_or("no thread count")?[0];
    if mesh.topology != 2 || threads.max(mesh.max_vertices).max(mesh.max_primitives) > MOST_IN_A_GROUP {
        return Err("a mesh program beyond the emulation's limits");
    }
    Ok(threads)
}

struct Ahead {
    join: usize,
    entry: usize,
}

const QUADS_DEEPEST: u32 = 3;
const MOST_RUNS: usize = 5;

fn one_lane(s: &mut Shader, threads: u32) -> Result<Option<Ahead>, Why> {
    let lanes = Lanes { threads, wave: WAVE.get() };
    if s.m.writes_memory() {
        return Err("a mesh program that writes memory");
    }
    if s.m.has_group_memory() {
        let Exchanges { cases, writers, reads } = s.m.exchanges(threads)?;
        if !reads.is_empty() {
            ask(s, &reads, lanes, (&cases, &writers))?;
            s.m.drop_unneeded();
        }
        if s.m.strip_write_only_lds(1) != 0 {
            return Err("group memory still read");
        }
        s.lds_dwords = 0;
    }
    let left = s.m.settle_lane_reads(lanes)?;
    let mut ahead = None;
    if !left.is_empty() {
        ahead = Some(ask(s, &left, lanes, (&[], &[]))?).filter(|_| lanes.threads <= lanes.wave);
    }
    s.m.drop_unneeded();
    for _ in 0..QUADS_DEEPEST {
        let left = s.m.settle_quad_reads()?;
        if left.is_empty() {
            break;
        }
        ask(s, &left, lanes, (&[], &[]))?;
        ahead = None;
        s.m.drop_unneeded();
    }
    if s.m.first_wave_op().is_some() {
        return Err("a wave operation");
    }
    s.flags &= !flags::WAVE_OPS;
    s.wave_size = None;
    Ok(ahead)
}

fn writer(s: &mut Shader, at: usize, rules: &[Rule], cases: &[u32], (own, case): (V, Option<V>), threads: u32) -> V {
    let mut thread = own;
    for (n, rule) in rules.iter().enumerate() {
        let [keep, times, more] = [rule.keep, rule.times, rule.more].map(|n| s.m.i32(n));
        let kept = s.m.bin(at, Bin::And, own, keep);
        let far = s.m.bin(at, Bin::Mul, kept, times);
        let this = s.m.bin(at, Bin::Add, far, more);
        thread = match case.filter(|_| n > 0) {
            Some(case) => {
                let wanted = s.m.i32(cases[n]);
                let on = s.m.cmp(at, pred::EQ, case, wanted);
                s.m.select(at, on, this, thread)
            }
            None => this,
        };
    }
    let (threads, zero) = (s.m.i32(threads), s.m.i32(0));
    let within = s.m.cmp(at, pred::IULT, thread, threads);
    s.m.select(at, within, thread, zero)
}

fn thread_of(s: &mut Shader, at: usize, who: Who, own: V, Lanes { threads, wave }: Lanes) -> V {
    match who {
        Who::First if threads <= wave => s.m.i32(0),
        Who::First => {
            let mask = s.m.i32(!(wave - 1));
            s.m.bin(at, Bin::And, own, mask)
        }
        Who::OfQuad(k) => {
            let (mask, k) = (s.m.i32(!3), s.m.i32(k));
            let quad = s.m.bin(at, Bin::And, own, mask);
            s.m.bin(at, Bin::Or, quad, k)
        }
        Who::Itself | Who::Writer(_) => own,
    }
}

type Told = Vec<(V, Vec<(usize, V)>)>;

fn ask(s: &mut Shader, reads: &[LaneRead], lanes: Lanes, (cases, writers): (&[u32], &[Vec<Rule>])) -> Result<Ahead, Why> {
    let mut asked: Vec<Who> = reads.iter().map(|r| r.who).collect();
    asked.sort_unstable();
    asked.dedup();
    if asked.len() > MOST_RUNS {
        return Err("too many other lanes to run for one");
    }
    let body = s.m.blocks_in_order();
    let mut runs: Vec<Vec<(usize, usize)>> = vec![body.iter().map(|&b| (b, b)).collect()];
    runs.extend(asked.iter().map(|_| s.m.copied(&body)));
    let main = runs.pop().ok_or("no copy of the program")?;
    let joins: Vec<usize> = asked.iter().map(|_| s.m.new_block()).collect();
    let mut with: HashMap<u32, V> = HashMap::new();
    let mut told: Vec<Told> = Vec::new();
    let twin = |s: &Shader, run: &[(usize, usize)], block: usize, i: u32| {
        let again = s.m.twin(run, block, i).ok_or("a read of a lane without its copy")?;
        let place = run.iter().find(|c| c.0 == block).ok_or("a block without its copy")?.1;
        Ok::<_, Why>((place, again))
    };
    for (n, &who) in asked.iter().enumerate() {
        let mut values = Told::new();
        for r in reads.iter().filter(|r| r.who == who) {
            let ty = s.m.type_of(V::Inst(r.read));
            let met = s.m.phi(joins[n], ty);
            with.insert(twin(s, &main, r.block, r.read)?.1, met);
            let mut from = Vec::new();
            for &(block, i) in &r.from {
                let (block, i) = twin(s, &runs[n], block, i)?;
                from.push((block, s.m.given(i)));
            }
            match who {
                Who::First => {
                    let read = twin(s, &runs[n], r.block, r.read)?.1;
                    with.insert(read, s.m.given(read));
                }
                Who::Itself => {
                    for run in &runs[n + 1..] {
                        with.insert(twin(s, run, r.block, r.read)?.1, met);
                    }
                }
                _ => {}
            }
            values.push((met, from));
        }
        told.push(values);
    }
    let all: Vec<Bodies> = runs.iter().map(|run| bodies(s, run.iter().map(|c| c.1))).collect();
    let (own, group) = (flat_thread(s), group_number(s));
    let case = told[0].first().map(|x| x.0).filter(|_| asked[0] == Who::Itself);
    for (n, bodies) in all.into_iter().enumerate() {
        let at = if n == 0 { s.entry } else { joins[n - 1] };
        let thread = match asked[n] {
            Who::Writer(k) => writer(s, at, &writers[k], cases, (own, case), lanes.threads),
            who => thread_of(s, at, who, own, lanes),
        };
        run_as(s, bodies, &Lane { thread, group, threads: lanes.threads }, &mut with, |_, _, _, _| Ok(()))?;
        let mut unset = Vec::new();
        let mut sets = Vec::new();
        for (k, (met, from)) in told[n].iter().enumerate() {
            unset.push(match s.m.type_of(*met) {
                ty if ty == s.t.i32 => s.m.i32(0),
                ty if ty == s.t.f32 => s.m.f32(0),
                _ => return Err("a lane's value that is not of 32 bits"),
            });
            sets.extend(from.iter().map(|&(block, v)| (block, k, v)));
        }
        let ends = s.m.settled_at_the_ends(&unset, &sets);
        for (k, (met, _)) in told[n].iter().enumerate() {
            s.m.set_phi(*met, ends.iter().map(|(b, v)| (v[k], *b)).collect());
        }
        for (b, _) in &ends {
            s.m.terminate(*b, Term::Br(joins[n]));
        }
        let next = runs.get(n + 1).unwrap_or(&main)[0].1;
        s.m.terminate(joins[n], Term::Br(next));
    }
    s.m.replace_values(&with);
    Ok(Ahead { join: joins[0], entry: main[0].1 })
}

fn own_index(s: &Shader, v: V) -> bool {
    matches!(v, V::Inst(i) if s.m.op_code(i) == Some(code::FLAT_THREAD))
}

fn number(s: &mut Shader, name: &str, kind: u8) -> V {
    let id = s.inputs.len();
    s.inputs.push(SigElement {
        name: name.into(),
        index: 0,
        kind,
        comp: 5,
        interp: 0,
        row: Some(id as u32),
        col: 0,
        cols: 1,
        usage: 1,
        half: false,
    });
    let entry = s.entry;
    load(s, entry, id, 0, true, None)
}

type Bodies = Vec<(usize, Vec<u32>)>;

fn bodies(s: &mut Shader, blocks: impl IntoIterator<Item = usize>) -> Bodies {
    blocks.into_iter().map(|b| (b, s.m.take_body(b))).collect()
}

struct Lane {
    thread: V,
    group: V,
    threads: u32,
}

fn run_as(
    s: &mut Shader,
    bodies: Bodies,
    lane: &Lane,
    with: &mut HashMap<u32, V>,
    mut output: impl FnMut(&mut Shader, usize, i64, &[V]) -> Result<(), Why>,
) -> Result<(), Why> {
    let zero = s.m.i32(0);
    for (b, body) in bodies {
        for i in body {
            let args = s.m.op_args(i);
            let first = args.get(1).and_then(|&a| s.m.int_value(a)) == Some(0);
            let v = match s.m.op_code(i) {
                Some(code::FLAT_THREAD) => lane.thread,
                Some(code::THREAD_IN_GROUP) if first => lane.thread,
                Some(code::GROUP_ID) if first => lane.group,
                Some(code::THREAD_ID) if first => {
                    let n = s.m.i32(lane.threads);
                    let base = s.m.bin(b, Bin::Mul, lane.group, n);
                    s.m.bin(b, Bin::Add, base, lane.thread)
                }
                Some(code::THREAD_IN_GROUP | code::GROUP_ID | code::THREAD_ID) => zero,
                Some(code::BARRIER) => continue,
                Some(c @ (code::MESH_COUNTS | code::MESH_INDICES | code::MESH_VERTEX | code::MESH_PRIMITIVE)) => {
                    output(s, b, c, &args)?;
                    continue;
                }
                _ => {
                    s.m.put_back(b, i);
                    continue;
                }
            };
            with.insert(i, v);
        }
    }
    Ok(())
}

fn flat_primitives(s: &mut Shader) -> Result<usize, Why> {
    let own = s.outputs.len();
    let mask = |e: &SigElement| ((1u32 << e.cols) - 1) << e.col;
    for e in std::mem::take(&mut s.prims) {
        if e.row.is_none() {
            return Err("an attribute of primitives without a register");
        }
        if s.outputs[..own].iter().any(|o| o.row == e.row && mask(o) & mask(&e) != 0) {
            return Err("attributes of primitives over those of vertices");
        }
        s.outputs.push(SigElement { interp: 1, ..e });
    }
    Ok(own)
}

fn corner(s: &mut Shader) -> Result<(), Why> {
    let threads = threads_of(s)?;
    let ahead = one_lane(s, threads)?;
    let body = s.m.blocks_in_order();
    let copies = s.m.copied(&body);
    let lists = bodies(s, copies.iter().map(|c| c.0));
    let draws = bodies(s, copies.iter().map(|c| c.1));
    let entry = s.entry;
    let position = s.outputs.iter().position(|e| e.kind == 3).ok_or("a mesh program without a position")?;
    s.mesh = None;
    s.inputs.clear();
    let first = flat_primitives(s)?;
    let (vertex, group) = (number(s, "SV_VertexID", 1), number(s, "SV_InstanceID", 2));
    let three = s.m.i32(3);
    let primitive = s.m.bin(entry, Bin::UDiv, vertex, three);
    let corner = s.m.bin(entry, Bin::URem, vertex, three);
    let mut with: HashMap<u32, V> = HashMap::new();
    let start = match ahead {
        Some(Ahead { join, entry }) => {
            with.extend(s.m.twins(&copies, join).into_iter().map(|(first, again)| (again, V::Inst(first))));
            copies.iter().find(|c| c.0 == entry).ok_or("a program without its start")?.1
        }
        None => copies[0].1,
    };
    let mut primitives = Stores::of_a_primitive(s);
    run_as(s, lists, &Lane { thread: primitive, group, threads }, &mut with, |s, b, c, args| match c {
        code::MESH_PRIMITIVE if own_index(s, args[5]) => primitives.output(s, b, first, args),
        code::MESH_PRIMITIVE => Err("an attribute of another thread's primitive"),
        code::MESH_VERTEX => Ok(()),
        _ => primitives.list(s, b, c, args),
    })?;
    let (join, left, end) = (s.m.new_block(), s.m.new_block(), s.m.new_block());
    let list = primitives.met(s, join);
    let mut on = s.m.cmp(join, pred::IULT, primitive, list[LIMIT]);
    for (a, b) in [(0, 1), (1, 2), (0, 2)] {
        let apart = s.m.cmp(join, pred::NE, list[a], list[b]);
        on = s.m.bin(join, Bin::And, on, apart);
    }
    let (second, third) = (s.m.i32(1), s.m.i32(2));
    let is_second = s.m.cmp(join, pred::EQ, corner, second);
    let is_third = s.m.cmp(join, pred::EQ, corner, third);
    let thread = s.m.select(join, is_second, list[1], list[0]);
    let thread = s.m.select(join, is_third, list[2], thread);
    s.m.terminate(join, Term::CondBr(on, start, left));
    s.m.terminate(left, Term::Ret);
    let mut vertices = Stores::of_a_vertex(s, position);
    run_as(s, draws, &Lane { thread, group, threads }, &mut with, |s, b, c, args| match c {
        code::MESH_VERTEX if own_index(s, args[5]) => vertices.output(s, b, 0, args),
        code::MESH_VERTEX => Err("a vertex written by another thread"),
        _ => Ok(()),
    })?;
    let own = vertices.met(s, end);
    let shared = primitives.outputs.into_iter().zip(list[LISTED..].iter().copied());
    for ((id, col), v) in vertices.outputs.into_iter().zip(own).chain(shared) {
        store_output(s, end, id, col, v);
    }
    s.m.terminate(end, Term::Ret);
    s.threads = None;
    settle(s, &with);
    Ok(())
}

fn settle(s: &mut Shader, with: &HashMap<u32, V>) {
    s.m.replace_values(with);
    s.m.drop_unneeded();
    s.m.mark_unlike_indices();
}

const LIMIT: usize = 3;
const LISTED: usize = 4;

struct Stores {
    before: Vec<V>,
    sets: Vec<(usize, usize, V)>,
    outputs: Vec<(usize, u8)>,
}

impl Stores {
    fn of_a_primitive(s: &mut Shader) -> Self {
        Stores { before: vec![s.m.i32(0); LISTED], sets: Vec::new(), outputs: Vec::new() }
    }

    fn of_a_vertex(s: &mut Shader, position: usize) -> Self {
        let nowhere = [0.0f32, 0.0, 0.0, -1.0].map(|v| s.m.f32(v.to_bits()));
        Stores { before: nowhere.to_vec(), sets: Vec::new(), outputs: (0..4).map(|col| (position, col)).collect() }
    }

    fn output(&mut self, s: &mut Shader, b: usize, first: usize, args: &[V]) -> Result<(), Why> {
        let id = s.m.int_value(args[1]).ok_or("an output without its number")? as usize;
        let col = s.m.int_value(args[3]).ok_or("an output without its column")? as u8;
        if s.m.int_value(args[2]) != Some(0) {
            return Err("an output of several rows");
        }
        let (place, ty) = ((first + id, col), s.m.type_of(args[4]));
        let at = self.outputs.iter().position(|&x| x == place).unwrap_or_else(|| {
            self.before.push(if ty == s.t.i32 { s.m.i32(0) } else { s.m.f32(0) });
            self.outputs.push(place);
            self.outputs.len() - 1
        });
        let var = self.before.len() - self.outputs.len() + at;
        let kept = s.m.type_of(self.before[var]);
        let v = if kept == ty { args[4] } else { s.m.cast(b, Cast::Bitcast, args[4], kept) };
        self.set(b, var, v);
        Ok(())
    }

    fn met(&self, s: &mut Shader, join: usize) -> Vec<V> {
        let ends = s.m.settled_at_the_ends(&self.before, &self.sets);
        for (b, _) in &ends {
            s.m.terminate(*b, Term::Br(join));
        }
        if let [(_, only)] = &ends[..] {
            return only.clone();
        }
        let of = |s: &mut Shader, k: usize| {
            let ty = s.m.type_of(self.before[k]);
            let met = s.m.phi(join, ty);
            s.m.set_phi(met, ends.iter().map(|(b, v)| (v[k], *b)).collect());
            met
        };
        (0..self.before.len()).map(|k| of(s, k)).collect()
    }

    fn list(&mut self, s: &mut Shader, b: usize, code: i64, args: &[V]) -> Result<(), Why> {
        match code {
            code::MESH_COUNTS => self.set(b, LIMIT, args[2]),
            code::MESH_INDICES if own_index(s, args[1]) => {
                for (k, &v) in args[2..5].iter().enumerate() {
                    self.set(b, k, v);
                }
            }
            code::MESH_INDICES => {
                let zero = s.m.i32(0);
                if args[2..5].iter().any(|&v| v != zero) {
                    return Err("a primitive written by another thread");
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn set(&mut self, b: usize, var: usize, v: V) {
        self.sets.retain(|x| (x.0, x.1) != (b, var));
        self.sets.push((b, var, v));
    }
}

fn flat_thread(s: &mut Shader) -> V {
    let (entry, i32t) = (s.entry, s.t.i32);
    s.op(entry, "flattenedThreadIdInGroup.i32", Attr::ReadNone, i32t, 96, &[])
}

fn group_number(s: &mut Shader) -> V {
    let (entry, i32t, zero) = (s.entry, s.t.i32, s.m.i32(0));
    s.op(entry, "groupId.i32", Attr::ReadNone, i32t, 94, &[zero])
}

fn store_output(s: &mut Shader, block: usize, id: usize, col: u8, v: V) {
    let void = s.t.void;
    s.outputs[id].usage |= 1 << col;
    let (name, v) = match (s.outputs[id].comp, s.m.type_of(v) == s.t.i32) {
        (9, true) => ("storeOutput.f32", s.m.cast(block, Cast::Bitcast, v, s.t.f32)),
        (9, false) => ("storeOutput.f32", v),
        (_, true) => ("storeOutput.i32", v),
        (_, false) => ("storeOutput.i32", s.m.cast(block, Cast::Bitcast, v, s.t.i32)),
    };
    let args = [s.m.i32(id as u32), s.m.i32(0), s.m.i8(col), v];
    s.op(block, name, Attr::NoUnwind, void, 5, &args);
}

fn elements(dxil: &[u8], fourcc: FourCC) -> Result<Vec<SigElement>, ShaderError> {
    let c = Container::parse(dxil)?;
    let mut elements = match c.part(fourcc) {
        Some(part) => super::signature(part.data)?,
        None => Vec::new(),
    };
    if let Some(modes) = c.part(FourCC::PSV0).and_then(|p| super::psv_interps(p.data, fourcc == FourCC::ISG1)) {
        for e in &mut elements {
            if let Some(row) = e.row {
                e.interp = modes.get(&(true, row, e.col, 0)).copied().unwrap_or(0);
            }
        }
    }
    Ok(elements)
}

pub fn wants_corners(ps: &[u8]) -> bool {
    elements(ps, FourCC::ISG1)
        .is_ok_and(|l| l.iter().any(|e| e.kind == 0 && (e.name == WEIGHTS || CORNERS.iter().any(|c| e.name.starts_with(c)))))
}

enum Source {
    Own(usize),
    Corner(usize, usize),
    Weights,
    Primitive,
}

pub fn corners_gs(first: &[u8], ps: &[u8]) -> Result<Vec<u8>, ShaderError> {
    let refused = |what| ShaderError::Unsupported { offset: 0, what };
    let inputs = elements(first, FourCC::OSG1)?;
    if inputs.iter().any(|e| e.row.is_none()) {
        return Err(refused("an output without a register before the corners"));
    }
    let wanted = elements(ps, FourCC::ISG1)?;
    let named = |name: &str, index: u32| {
        inputs.iter().position(|e| e.kind == 0 && e.index == index && e.name.eq_ignore_ascii_case(name))
    };
    let mut outputs: Vec<(SigElement, Source)> = Vec::new();
    for (id, e) in inputs.iter().enumerate() {
        let read = |w: &SigElement| w.kind == 0 && w.index == e.index && w.name.eq_ignore_ascii_case(&e.name);
        if e.kind != 0 || wanted.iter().any(read) {
            outputs.push((e.clone(), Source::Own(id)));
        }
    }
    for w in &wanted {
        let corner = CORNERS.iter().position(|c| w.name.starts_with(c)).filter(|_| w.kind == 0);
        let from = match (w.kind, corner) {
            (0, Some(k)) => {
                let id = named(&w.name[CORNERS[k].len()..], w.index).ok_or(refused("a corner of an output the first stage lacks"))?;
                Source::Corner(id, k + 1)
            }
            (0, None) if w.name == WEIGHTS => Source::Weights,
            (10, _) if w.row.is_some() && !inputs.iter().any(|e| e.kind == 10) => Source::Primitive,
            _ => continue,
        };
        outputs.push((w.clone(), from));
    }
    let mask = |e: &SigElement| ((1u32 << e.cols) - 1) << e.col;
    for (k, (a, _)) in outputs.iter().enumerate() {
        if outputs[..k].iter().any(|(b, _)| a.row == b.row && mask(a) & mask(b) != 0) {
            return Err(refused("no register left for the corners"));
        }
    }
    let mut s = Shader::new(false);
    s.geometry = Some(Geometry { max_vertices: 3 });
    s.inputs = inputs;
    for e in &mut s.inputs {
        e.usage = (1 << e.cols) - 1;
    }
    s.outputs = outputs.iter().map(|(e, _)| SigElement { usage: 0, ..e.clone() }).collect();
    let entry = s.entry;
    let read: Vec<Vec<[V; 3]>> = (0..s.inputs.len())
        .map(|id| {
            let int = s.inputs[id].comp != 9;
            (0..s.inputs[id].cols).map(|col| [0, 1, 2].map(|k| load(&mut s, entry, id, col, int, Some(k)))).collect()
        })
        .collect();
    let i32t = s.t.i32;
    let primitive = outputs
        .iter()
        .any(|(_, from)| matches!(from, Source::Primitive))
        .then(|| s.op(entry, "primitiveID.i32", Attr::ReadNone, i32t, 108, &[]));
    let stream = s.m.i8(0);
    let void = s.t.void;
    for vertex in 0..3 {
        for (id, (e, from)) in outputs.iter().enumerate() {
            for col in 0..e.cols {
                let v = match *from {
                    Source::Own(input) => read[input][usize::from(col)][vertex],
                    Source::Corner(input, k) => read[input][usize::from(col)][k],
                    Source::Weights => s.m.f32(f32::from(u8::from(usize::from(col) + 1 == vertex)).to_bits()),
                    Source::Primitive => primitive.expect("made above"),
                };
                store_output(&mut s, entry, id, col, v);
            }
        }
        s.op(entry, "emitStream", Attr::NoUnwind, void, 97, &[stream]);
    }
    s.op(entry, "cutStream", Attr::NoUnwind, void, 98, &[stream]);
    s.m.terminate(entry, Term::Ret);
    Ok(s.finish())
}

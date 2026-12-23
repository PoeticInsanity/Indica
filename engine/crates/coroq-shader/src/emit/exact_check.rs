// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};

use super::HostShader;
use super::bitcode::Module;
use super::bitcode::interp::{self, End};
use crate::dxbc::Container;
use crate::native::{NativeProgram, StageIo};
use crate::{ShaderError, io, ir, resource, structure};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Same,
    Equal { seeds: u32 },
    Differs { seed: u64, first: String },
    Failed(String),
    Proven(String),
}

thread_local! {
    static KEEP: Cell<bool> = const { Cell::new(false) };
    static KEPT: RefCell<Vec<(Vec<u8>, Module)>> = const { RefCell::new(Vec::new()) };
    static SHAPES: Cell<[[u64; 3]; 2]> = const { Cell::new([[0; 3]; 2]) };
    static MESH_NOTE: Cell<Option<MeshNote>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshNote {
    pub channels: [u32; 2],
    pub peak: [u32; 2],
    pub more_cells: u64,
}

pub fn take_mesh_note() -> Option<MeshNote> {
    MESH_NOTE.take()
}

pub fn take_shapes() -> [[u64; 3]; 2] {
    SHAPES.take()
}

pub(super) fn keep(m: &Module, bitcode: &[u8]) {
    if KEEP.get() {
        KEPT.with_borrow_mut(|k| k.push((bitcode.to_vec(), m.clone())));
    }
}

pub(super) fn capture<T>(f: impl FnOnce() -> T) -> (T, Vec<(Vec<u8>, Module)>) {
    let was = KEEP.replace(true);
    let outer = KEPT.take();
    let r = f();
    KEEP.set(was);
    (r, KEPT.replace(outer))
}

pub(super) fn module_of(kept: Vec<(Vec<u8>, Module)>, dxil: &[u8]) -> Option<Module> {
    kept.into_iter().rev().find(|(b, _)| !b.is_empty() && dxil.ends_with(b)).map(|(_, m)| m)
}

pub fn check(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    compare(
        || super::exact::without(|| super::emit(c, native, p, st, io, res)),
        || super::emit(c, native, p, st, io, res),
        seeds,
    )
}

pub fn check_flow(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    compare(
        || super::without_flow(|| super::emit(c, native, p, st, io, res)),
        || super::emit(c, native, p, st, io, res),
        seeds,
    )
}

pub fn check_nested_joins(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    compare(
        || super::amd::without_nested_joins(|| super::emit(c, native, p, st, io, res)),
        || super::emit(c, native, p, st, io, res),
        seeds,
    )
}

pub fn check_zero_order(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    let translated = |ordered| move || super::zero_order::with(ordered, || super::emit(c, native, p, st, io, res));
    compare(translated(false), translated(true), seeds)
}

pub fn check_mesh_outputs(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    MESH_NOTE.set(None);
    let mesh = native.stage == crate::native::HwStage::Ms;
    compare_runs(
        || super::without_mesh_early_outputs(|| super::emit(c, native, p, st, io, res)),
        || super::emit(c, native, p, st, io, res),
        seeds,
        mesh.then_some(&mut MeshNote::default()),
    )
}

pub fn check_meetings(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    _: u32,
) -> Verdict {
    let (made, kept) = capture(|| super::emit(c, native, p, st, io, res));
    let Ok(shader) = made else { return Verdict::Same };
    let Some(m) = module_of(kept, &shader.dxil) else {
        return Verdict::Failed("the module of the translation was not kept".into());
    };
    let Some((threads, wave)) = interp::lanes_of(&m) else { return Verdict::Same };
    if wave.is_some_and(|w| threads <= w) {
        return Verdict::Same;
    }
    let found = m.meetings(threads);
    match found.apart.first() {
        _ if found.syncs == 0 => Verdict::Same,
        None if found.ends == 0 => Verdict::Proven(format!("{} group syncs, each met by every wave of the group", found.syncs)),
        None => Verdict::Proven(format!(
            "{} group syncs, each met by every wave of the group that has not ended ({} choices end one)",
            found.syncs, found.ends
        )),
        Some(a) => Verdict::Failed(format!(
            "{} group syncs, {} choices with syncs under them that two waves of a group may make differently; block {} has {}, \
             by {}",
            found.syncs,
            found.apart.len(),
            a.block,
            a.syncs,
            a.from
        )),
    }
}

pub fn check_halves(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    _: u32,
) -> Verdict {
    let (made, kept) = capture(|| super::emit(c, native, p, st, io, res));
    let Ok(shader) = made else { return Verdict::Same };
    let Some(m) = module_of(kept, &shader.dxil) else {
        return Verdict::Failed("the module of the translation was not kept".into());
    };
    let Some((threads, wave)) = interp::lanes_of(&m) else { return Verdict::Same };
    let (lds, paired) = match &native.io {
        StageIo::Cs(cs) => (super::by_hash::lds_bytes(&native.code, cs) / 4, cs.threads.iter().product::<u32>() == 2 * threads),
        _ => (0, false),
    };
    let console = if native.wave64 { 64 } else { 32 };
    let one_wave = paired || wave.unwrap_or(32) >= console || wave.is_some_and(|w| threads <= w);
    let show = std::env::var("COROQ_HALVES_SHOW").ok().and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    let found = m.shared_cells(one_wave, lds, show);
    let group = match (one_wave, paired) {
        (_, true) => format!("{threads} threads by pairs"),
        (true, _) if wave.is_none_or(|w| threads > w) => format!("{threads} threads by whole waves"),
        (true, _) => format!("{threads} threads in one wave"),
        _ => format!("{threads} threads"),
    };
    let mut two = String::new();
    for (n, what) in [
        (found.listed, "one place memory names for both"),
        (found.two_lists, "in two lists, each with its own counter"),
        (found.two_views, "two views, one of them written"),
        (found.read_first, "read before a wait of the group, then written"),
        (found.between_waves, "shared by two of the title's waves as well"),
    ] {
        if n != 0 {
            two += &format!("; {what}, {n} times");
        }
    }
    match (found.read_again, found.unwaited) {
        (0, _) => two += "; it reads nothing it writes",
        (n, 0) => two += &format!("; {n} reads of what it writes, a wait between them all"),
        (n, k) => two += &format!("; {n} reads of what it writes, {k} without a wait"),
    }
    if found.told.is_empty() {
        return Verdict::Proven(format!("{group}: nothing is written that another lane reads or writes in the same view{two}"));
    }
    let shown: String = found.shown.iter().map(|l| format!("\n    {l}")).collect();
    Verdict::Failed(format!("{group}: {}{two}{shown}", found.told.join("; ")))
}

pub fn check_wide_tiles(raw: &[u8], native: &NativeProgram) -> Verdict {
    let table = super::by_hash::wide_tile_role(&native.code);
    let code = super::wide_tiles_check::role_by_code(&native.code, native.wave64);
    if code != table {
        return Verdict::Failed(format!("wide tiles: the code says {code:?}, the table {table:?}"));
    }
    let a = crate::wide_tiles::without(|| super::translate(raw));
    let b = super::translate(raw);
    let listed = crate::wide_tiles::enabled() && table.is_some();
    let (a, b) = match (a, b) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(x), Err(y)) if x == y && !listed => return Verdict::Same,
        (Err(x), Err(y)) => return Verdict::Failed(format!("A {x}; B {y}")),
        (Err(x), Ok(_)) => return Verdict::Failed(format!("only B translates; A: {x}")),
        (Ok(_), Err(y)) => return Verdict::Failed(format!("only A translates; B: {y}")),
    };
    if a.dxil == b.dxil {
        return if listed { Verdict::Failed("a patch of the widened word changes nothing".into()) } else { Verdict::Same };
    }
    match super::wide_tiles_check::check(&native.code, native.wave64) {
        super::wide_tiles_check::Outcome::Proven { role, ranges, inputs } => Verdict::Proven(format!(
            "wide tiles: {role:?}, {ranges} range(s) proven over {inputs} inputs, the word dead after them"
        )),
        super::wide_tiles_check::Outcome::NotListed => {
            Verdict::Failed("changed by the widened word, and no patch of it names the program".into())
        }
        super::wide_tiles_check::Outcome::Failed(why) => Verdict::Failed(format!("wide tiles: {why}")),
    }
}

pub(crate) fn compare(
    a: impl FnOnce() -> Result<HostShader, ShaderError>,
    b: impl FnOnce() -> Result<HostShader, ShaderError>,
    seeds: u32,
) -> Verdict {
    compare_runs(a, b, seeds, None)
}

fn compare_runs(
    a: impl FnOnce() -> Result<HostShader, ShaderError>,
    b: impl FnOnce() -> Result<HostShader, ShaderError>,
    seeds: u32,
    mut outputs: Option<&mut MeshNote>,
) -> Verdict {
    let (a, kept_a) = capture(a);
    if outputs.is_some() {
        super::take_mesh_early_tally();
    }
    let (b, kept_b) = capture(b);
    if let Some(note) = outputs.as_deref_mut() {
        note.channels = super::take_mesh_early_tally().unwrap_or_default();
    }
    let (a, b) = match (a, b) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(x), Err(y)) if x == y => return Verdict::Same,
        (Err(x), Err(y)) => return Verdict::Failed(format!("both fail, otherwise: A {x}; B {y}")),
        (Err(x), Ok(_)) => return Verdict::Failed(format!("only B translates; A: {x}")),
        (Ok(_), Err(y)) => return Verdict::Failed(format!("only A translates; B: {y}")),
    };
    let (ma, mb) = (module_of(kept_a, &a.dxil), module_of(kept_b, &b.dxil));
    if let (Some(x), Some(y)) = (&ma, &mb) {
        let (sx, sy) = (x.shape(), y.shape());
        let mut sum = SHAPES.get();
        for k in 0..3 {
            sum[0][k] += sx[k];
            sum[1][k] += sy[k];
        }
        SHAPES.set(sum);
        if let Some(note) = outputs.as_deref_mut() {
            note.peak = [x.peak_live(), y.peak_live()];
        }
    }
    let verdict = runs_compared(&a, &b, ma, mb, seeds, outputs.as_deref_mut());
    if let Some(note) = outputs {
        MESH_NOTE.set(Some(*note));
    }
    verdict
}

fn runs_compared(
    a: &HostShader,
    b: &HostShader,
    ma: Option<Module>,
    mb: Option<Module>,
    seeds: u32,
    mut outputs: Option<&mut MeshNote>,
) -> Verdict {
    if a.dxil == b.dxil {
        return Verdict::Same;
    }
    let (Some(ma), Some(mb)) = (ma, mb) else {
        return Verdict::Failed("the module of a translation was not kept".into());
    };
    for seed in 0..u64::from(seeds) {
        let ((ta, ca), (tb, cb)) = if outputs.is_some() {
            (interp::run_outputs(&ma, seed), interp::run_outputs(&mb, seed))
        } else {
            ((interp::run(&ma, seed), Default::default()), (interp::run(&mb, seed), Default::default()))
        };
        for (t, which) in [(&ta, "A"), (&tb, "B")] {
            if let End::Fault(why) = &t.end {
                return Verdict::Failed(format!("seed {seed}: the run of {which} stops: {why}"));
            }
        }
        if let Some(first) = interp::first_difference(&ta, &tb) {
            return Verdict::Differs { seed, first };
        }
        let Some(note) = outputs.as_deref_mut() else { continue };
        if ta.end != End::Ret || tb.end != End::Ret {
            continue;
        }
        for (cell, &x) in &ca {
            match cb.get(cell) {
                Some(&y) if y == x => {}
                y => {
                    return Verdict::Differs {
                        seed,
                        first: format!("output {cell:?}: A {x:#x}, B {}", y.map_or("unwritten".to_owned(), |y| format!("{y:#x}"))),
                    };
                }
            }
        }
        note.more_cells += cb.keys().filter(|k| !ca.contains_key(*k)).count() as u64;
    }
    Verdict::Equal { seeds }
}

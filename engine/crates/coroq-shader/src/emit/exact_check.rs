// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

use super::lower::relief::{NUMBERS, title_step, without};
use super::{HostShader, USER_RELIEF_STEPS, UserData};
use super::bitcode::Module;
use super::bitcode::interp::{self, End, Event, Lists, Trace, Val};
use crate::dxbc::Container;
use crate::native::{NativeProgram, RootType, StageIo};
use crate::{ShaderError, io, ir, resource, structure};

type Run = fn(&Module, u64) -> Trace;

const LEAST_WHOLE_SCENES_IN: u32 = 4;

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

pub fn check_zero_tests(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    let made = || super::by_hash::with_ruled_products(|| super::emit(c, native, p, st, io, res));
    interp::by_value(|| compare(|| super::bitcode::opt::with_every_zero_test(made), made, seeds))
}

pub fn check_plain_products(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    use super::by_hash::{with_plain_products, with_ruled_products};
    let made = || super::emit(c, native, p, st, io, res);
    let compared = || compare(|| with_ruled_products(made), || with_plain_products(made), seeds);
    interp::by_value(|| interp::with_scenes_alone(compared))
}

pub fn check_early_asks(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    compare(
        || super::bitcode::opt::without_early_asks(|| super::emit(c, native, p, st, io, res)),
        || super::emit(c, native, p, st, io, res),
        seeds,
    )
}

pub fn check_reductions(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    or_for_the_first_lane(|run| {
        compare_runs(
            || super::bitcode::opt::without_reductions(|| super::emit(c, native, p, st, io, res)),
            || super::emit(c, native, p, st, io, res),
            seeds,
            run,
            None,
        )
    })
}

pub fn check_ranges(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    let compared = |run| {
        compare_runs(
            || super::bitcode::opt::without_ranges_by_bits(|| super::emit(c, native, p, st, io, res)),
            || super::emit(c, native, p, st, io, res),
            seeds,
            run,
            None,
        )
    };
    match or_for_the_first_lane(compared) {
        Verdict::Differs { .. } => match compared(interp::run_with_lane_reads) {
            Verdict::Equal { seeds } => Verdict::Proven(format!("equal over {seeds} seeds, but for reads of other lanes that nothing uses")),
            verdict => verdict,
        },
        verdict => verdict,
    }
}

pub fn check_own_lights(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    compare_runs(
        || super::bitcode::opt::own_lights::without_own_lights(|| super::emit(c, native, p, st, io, res)),
        || super::emit(c, native, p, st, io, res),
        seeds,
        interp::run_by_own_lights,
        None,
    )
}

pub fn check_lane_reads(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    compare_runs(
        || super::bitcode::opt::lane_reads::with_halves_read_as_they_are(|| super::emit(c, native, p, st, io, res)),
        || super::emit(c, native, p, st, io, res),
        seeds,
        interp::run_with_lanes_alike,
        None,
    )
}

pub fn check_shifts(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    use super::lower::with_table_slot_shifts;
    let made = |table| move || with_table_slot_shifts(table, || super::emit(c, native, p, st, io, res));
    shifts_compared(made(true), made(false), seeds)
}

pub fn check_listed_shifts(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    if super::global_promote_bindings_enabled() {
        return Verdict::Failed("this machine reads its views without lists: COROQ_PROMOTE_BINDINGS=0 is needed".into());
    }
    let made = || super::emit(c, native, p, st, io, res);
    let table = || super::lower::with_table_slot_shifts(true, made);
    shifts_compared(table, || super::tried::trying(&[super::tried::LISTED_SHIFTS], made), seeds)
}

fn shifts_compared(
    table: impl Fn() -> Result<HostShader, ShaderError>,
    words: impl Fn() -> Result<HostShader, ShaderError>,
    seeds: u32,
) -> Verdict {
    let with = |lists| {
        interp::with_lists(lists, || or_for_the_first_lane(|run| compare_runs(&table, &words, seeds, run, None)))
    };
    let verdict = || match with(Lists::Agreeing) {
        Verdict::Equal { seeds } => match with(Lists::Apart) {
            Verdict::Differs { .. } => Verdict::Equal { seeds },
            _ => Verdict::Proven(format!("equal over {seeds} seeds, and with other shifts in the words too: nothing shows them")),
        },
        verdict => verdict,
    };
    super::lower::with_the_root_of(|| drop(table()), verdict)
}

pub fn check_relief(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    let made = || super::emit(c, native, p, st, io, res);
    let expected = if super::by_hash::takes_relief(c) { NUMBERS } else { 0 };
    let ((written, kept_written), (given, kept_given)) = (capture(|| without(made)), capture(made));
    if let (Ok(written), Ok(given)) = (written, given) {
        let words = known_words([&written, &given]);
        let modules = module_of(kept_written, &written.dxil).zip(module_of(kept_given, &given.dxil));
        if let Some(why) = beside_the_steps(written, given, expected) {
            return Verdict::Failed(why);
        }
        if expected != 0 {
            let Some((written, given)) = modules else {
                return Verdict::Failed("the module of a translation was not kept".into());
            };
            if let Some(wrong) = by_the_reads(&written, &given, &words, seeds) {
                return wrong;
            }
        }
    }
    compare(|| without(made), made, seeds)
}

pub(super) fn by_the_reads(written: &Module, given: &Module, words: &[(u64, u32)], seeds: u32) -> Option<Verdict> {
    let told = |m: &Module, words: &[(u64, u32)], seed: u64| interp::with_words(words.to_vec(), || interp::run_telling_reads(m, seed));
    let apart = |words: &[(u64, u32)]| {
        (0..u64::from(seeds)).find_map(|seed| {
            let first = interp::first_difference(&told(written, words, seed), &told(given, words, seed))?;
            Some(Verdict::Differs { seed, first })
        })
    };
    let half: Vec<(u64, u32)> = words.iter().map(|&(index, bits)| (index, (0.5 * f32::from_bits(bits)).to_bits())).collect();
    match (apart(words), apart(&half)) {
        (None, None) => Some(Verdict::Failed("with half the steps nothing else is read: the comparison does not see them".into())),
        (wrong, _) => wrong,
    }
}

pub(super) fn beside_the_steps(written: HostShader, given: HostShader, expected: usize) -> Option<String> {
    let apart = |shader: HostShader| {
        let words = shader.user_data.iter().copied();
        let (steps, title): (Vec<UserData>, Vec<UserData>) = words.partition(|word| word.root == RootType::Other(USER_RELIEF_STEPS));
        (steps, title, shader.root_dwords(), HostShader { dxil: Vec::new(), user_data: Vec::new(), ..shader })
    };
    let (none, title, room, around) = apart(written);
    let (steps, title_now, room_now, around_now) = apart(given);
    let numbers: BTreeSet<u32> = steps.iter().filter(|word| word.slot == 0).map(|word| word.dword % NUMBERS as u32).collect();
    let taken = steps.iter().any(|step| title.iter().any(|word| word.index == step.index));
    let wrong = [
        (!none.is_empty(), "steps are read from the engine where the program has them written"),
        (steps.len() != expected || numbers.len() != expected, "the engine is not asked for each of the three numbers once"),
        (taken, "a number takes the place of a word the title reads"),
        (title != title_now, "the words the title reads are not the same"),
        (room != room_now, "the steps take room in the root signature"),
        (around != around_now, "the views or the promotions are not the same"),
    ];
    wrong.into_iter().find(|&(is, _)| is).map(|(_, why)| why.to_owned())
}

fn or_for_the_first_lane(compared: impl Fn(Run) -> Verdict) -> Verdict {
    match compared(interp::run) {
        Verdict::Differs { .. } => match compared(interp::run_as_first_lane) {
            Verdict::Equal { seeds } => Verdict::Proven(format!("equal over {seeds} seeds for the first lane of a wave")),
            verdict => verdict,
        },
        verdict => verdict,
    }
}

pub fn check_since(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    let now = || super::emit(c, native, p, st, io, res);
    let together = || super::bitcode::opt::own_lights::without_own_lights(now);
    let before = || super::was::as_it_was(now);
    interp::with_scenes(|| since(&before, &|| super::with_whole_rule_kept(before), &together, &now, seeds))
}

type Made<'a> = &'a dyn Fn() -> Result<HostShader, ShaderError>;

pub(super) fn since(before: Made, ruled: Made, together: Made, now: Made, seeds: u32) -> Verdict {
    let mut verdict = compare(before, now, seeds);
    let looser: [(&str, &dyn Fn() -> Verdict); 4] = [
        ("equal but for the sign of a zero", &|| interp::by_value(|| compare(before, now, seeds))),
        ("equal once both keep zero times anything at zero", &|| interp::by_value(|| compare(ruled, now, seeds))),
        ("equal for the first lane of a wave", &|| {
            interp::by_value(|| compare_runs(ruled, now, seeds, interp::run_as_first_lane, None))
        }),
        ("equal in two steps, the second for a walk of its own lights alone", &|| {
            match compare_runs(together, now, seeds, interp::run_by_own_lights, None) {
                Verdict::Same | Verdict::Equal { .. } => {
                    or_for_the_first_lane(|run| interp::by_value(|| compare_runs(ruled, together, seeds, run, None)))
                }
                verdict => verdict,
            }
        }),
    ];
    for (words, again) in looser {
        if !matches!(verdict, Verdict::Differs { .. }) {
            break;
        }
        verdict = match again() {
            Verdict::Same | Verdict::Equal { .. } => Verdict::Proven(format!("{words}, over {seeds} seeds")),
            Verdict::Proven(how) => Verdict::Proven(format!("{words}: {how}")),
            verdict => verdict,
        };
    }
    verdict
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
        interp::run,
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
        None if found.ends.is_empty() => Verdict::Proven(format!("{} group syncs, each met by every wave of the group", found.syncs)),
        None => Verdict::Proven(format!(
            "{} group syncs, each met by every wave of the group that has not ended ({} choices end one)",
            found.syncs,
            found.ends.len()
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

pub fn check_waits(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    let made = || super::emit(c, native, p, st, io, res);
    use super::bitcode::opt::{with_every_wait, with_needed_waits};
    let (a, b) = match both(|| with_every_wait(made), || with_needed_waits(made)) {
        Ok(two) => two,
        Err(verdict) => return verdict,
    };
    let ways = std::env::var("COROQ_GROUP_WAYS").ok().and_then(|n| n.trim().parse().ok()).unwrap_or(16);
    let Some(found) = interp::groups::compared(&a, &b, seeds, ways) else {
        return Verdict::Failed("a program without a group".into());
    };
    if let Some((seed, first)) = found.differs {
        return Verdict::Differs { seed, first };
    }
    let head = format!(
        "{} waits, {} left; {} whole groups run alike, {} and {} meetings",
        a.group_waits(),
        b.group_waits(),
        found.runs,
        found.waits[0],
        found.waits[1]
    );
    told(head, &b, found)
}

pub fn check_widths(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    let made = |any| move || super::any_width::trying(any, || super::emit(c, native, p, st, io, res));
    let (a, b) = match both(made(false), made(true)) {
        Ok(two) => two,
        Err(verdict) => return verdict,
    };
    let Some(found) = interp::groups::widths(&a, &b, seeds) else {
        return Verdict::Failed("a program without a group or without a width".into());
    };
    if let Some((seed, first)) = found.differs {
        return Verdict::Differs { seed, first };
    }
    told(format!("the same in waves of 32, 16 and 8 lanes, {} whole groups", found.runs), &b, found)
}

fn both(
    a: impl FnOnce() -> Result<HostShader, ShaderError>,
    b: impl FnOnce() -> Result<HostShader, ShaderError>,
) -> Result<(Module, Module), Verdict> {
    let ((a, kept), (b, left)) = (capture(a), capture(b));
    let (a, b) = match (a, b) {
        (Ok(a), Ok(b)) if a.dxil == b.dxil => return Err(Verdict::Same),
        (Ok(a), Ok(b)) => (a, b),
        (Err(x), Err(y)) if x == y => return Err(Verdict::Same),
        (a, b) => return Err(Verdict::Failed(format!("A {:?}; B {:?}", a.err(), b.err()))),
    };
    let modules = (module_of(kept, &a.dxil), module_of(left, &b.dxil));
    let (Some(a), Some(b)) = modules else {
        return Err(Verdict::Failed("the module of the translation was not kept".into()));
    };
    Ok((a, b))
}

fn told(mut told: String, m: &Module, found: interp::groups::Compared) -> Verdict {
    told += &format!(", {} of {} blocks", found.seen, m.blocks_reached());
    for (n, what) in [
        (found.cut, "runs cut before their end"),
        (found.by_order, "runs whose answer follows the order of the waves"),
        (found.shared as u32, "words of the title two threads reach at once"),
        (found.ways, "runs along drawn ways"),
        (found.astray, "drawn ways given up"),
        (found.early, "runs where a wave ends before another one waits"),
        (found.tied, "runs where two threads write one place of a view"),
    ] {
        if n != 0 {
            told += &format!(", {n} {what}");
        }
    }
    match found.stopped {
        Some(why) => Verdict::Failed(format!("{told}; a run stopped: {why}")),
        None => Verdict::Proven(told),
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

pub fn check_leaf_kills(raw: &[u8], native: &NativeProgram, seeds: u32) -> Verdict {
    use super::by_hash::{kills_come_early, with_early_kills, with_late_kills};
    let early = with_early_kills(|| kills_come_early(&native.code));
    let (late, kept_late) = capture(|| with_late_kills(|| super::translate(raw)));
    let (now, kept_now) = capture(|| with_early_kills(|| super::translate(raw)));
    let (late, now) = match (late, now) {
        (Ok(late), Ok(now)) => (late, now),
        (Err(x), Err(y)) if x == y && !early => return Verdict::Same,
        (late, now) => return Verdict::Failed(format!("late kill: {:?}; early kill: {:?}", late.err(), now.err())),
    };
    match (late.dxil == now.dxil, early) {
        (true, false) => return Verdict::Same,
        (true, true) => return Verdict::Failed("an early kill changes nothing".into()),
        (false, false) => return Verdict::Failed("changed, and no early kill names the program".into()),
        (false, true) => {}
    }
    let around = |shader: &HostShader| {
        let mut views: Vec<_> = shader.promoted_table_srvs.iter().map(|&(_, slot, entry, shape)| (0, slot, entry, shape)).collect();
        views.sort_unstable();
        HostShader { dxil: Vec::new(), promoted_table_srvs: views, ..shader.clone() }
    };
    if around(&late) != around(&now) {
        return Verdict::Failed("the views, the constants or the outputs are not the same".into());
    }
    let (Some(late_module), Some(now_module)) = (module_of(kept_late, &late.dxil), module_of(kept_now, &now.dxil)) else {
        return Verdict::Failed("the module of a translation was not kept".into());
    };
    same_pixels([(&late_module, views_of(&late)), (&now_module, views_of(&now))], seeds)
}

pub fn check_helper_lists(
    c: &Container,
    native: &NativeProgram,
    p: &ir::Program,
    st: &structure::Structured,
    io: &io::Io,
    res: &resource::Resources,
    seeds: u32,
) -> Verdict {
    let made = || super::emit(c, native, p, st, io, res);
    match both(|| super::lower::with_helpers_waiting(made), made) {
        Ok((waiting, own)) => same_shown_pixels([&waiting, &own], seeds),
        Err(verdict) => verdict,
    }
}

pub(super) fn same_shown_pixels(sides: [&Module; 2], seeds: u32) -> Verdict {
    let (mut shown, mut otherwise, mut too_long) = (0u32, 0u32, 0u32);
    for seed in 0..u64::from(seeds) {
        let [a, b] = sides.map(|m| interp::with_scenes(|| interp::groups::quad(m, seed)));
        if let Some(why) = a.iter().chain(&b).map(|(_, run)| &run.end).find(|end| matches!(end, End::Fault(_))) {
            return Verdict::Failed(format!("seed {seed}: a run stops: {why}"));
        }
        match [&a, &b].map(|runs| runs.iter().any(|(_, run)| run.end == End::Running)) {
            [false, false] => {}
            [false, true] => return Verdict::Differs { seed, first: "only A ends".into() },
            [true, _] => {
                too_long += 1;
                continue;
            }
        }
        for (place, ((helper, a), (_, b))) in a.into_iter().zip(b).enumerate() {
            if helper {
                otherwise += u32::from(interp::first_difference(&a, &b).is_some());
                continue;
            }
            match same_pixel(seed, place, a, b) {
                Ok(pixel) => shown += u32::from(!pixel.gone),
                Err(apart) => return apart,
            }
        }
    }
    let told = format!(
        "{seeds} quads, {too_long} of them too long to compare: {shown} pixels shown, all alike, {otherwise} helper pixels with \
         other values"
    );
    if shown == 0 || otherwise == 0 || too_long * 2 > seeds {
        return Verdict::Failed(format!("{told}: too little was compared"));
    }
    Verdict::Proven(told)
}

fn views_of(shader: &HostShader) -> Vec<(u64, u64)> {
    let place = |slot: u8, entry: u32, shape: u8| u64::from(slot) << 40 | u64::from(shape) << 32 | u64::from(entry);
    let views = shader.promoted_table_srvs.iter();
    views.map(|&(register, slot, entry, shape)| (register.into(), place(slot, entry, shape))).collect()
}

pub(super) fn same_pixels(sides: [(&Module, Vec<(u64, u64)>); 2], seeds: u32) -> Verdict {
    let (mut met, mut too_long) = ([0u32; 3], 0);
    for seed in 0..u64::from(seeds) {
        let played = |(m, views): &(&Module, Vec<(u64, u64)>)| {
            interp::with_views(views.clone(), || interp::with_scenes(|| interp::groups::quad(m, seed)))
        };
        let [a, b] = sides.each_ref().map(played);
        let ends = || a.iter().chain(&b).map(|(_, run)| &run.end);
        if let Some(why) = ends().find(|end| matches!(end, End::Fault(_))) {
            return Verdict::Failed(format!("seed {seed}: a run stops: {why}"));
        }
        match [&a, &b].map(|runs| runs.iter().any(|(_, run)| run.end == End::Running)) {
            [false, false] => {}
            [true, true] => {
                too_long += 1;
                continue;
            }
            [_, late] => return Verdict::Differs { seed, first: format!("only {} ends", if late { "A" } else { "B" }) },
        }
        for (place, ((helper, a), (_, b))) in a.into_iter().zip(b).enumerate() {
            if helper {
                continue;
            }
            match same_pixel(seed, place, a, b) {
                Ok(pixel) => met[usize::from(pixel.gone) + usize::from(pixel.with_its_quad)] += 1,
                Err(apart) => return apart,
            }
        }
    }
    let [shown, thrown, left] = met;
    let told = format!(
        "{seeds} quads, {too_long} of them too long to compare: {shown} pixels shown, {thrown} thrown away beside one that lives, \
         {left} with their quad"
    );
    if met.contains(&0) || too_long * 2 > seeds {
        return Verdict::Failed(format!("{told}: too little was compared"));
    }
    Verdict::Proven(told)
}

fn same_pixel(seed: u64, place: usize, a: Trace, b: Trace) -> Result<Pixel, Verdict> {
    let [a, b] = [a, b].map(pixel_of);
    let told = |p: &Pixel| match (p.gone, p.with_its_quad) {
        (false, _) => "shown",
        (true, false) => "thrown away beside one that lives",
        (true, true) => "thrown away with its quad",
    };
    let apart = (told(&a) != told(&b)).then(|| format!("A {}, B {}", told(&a), told(&b)));
    match apart.or_else(|| interp::first_difference(&a.left, &b.left)) {
        Some(first) => Err(Verdict::Differs { seed, first: format!("pixel {place}: {first}") }),
        None => Ok(a),
    }
}

struct Pixel {
    gone: bool,
    with_its_quad: bool,
    left: Trace,
}

fn pixel_of(mut run: Trace) -> Pixel {
    let stores = |e: &Event| matches!(e, Event::Call { name, .. } if name.starts_with("dx.op.storeOutput"));
    let discards = |e: &Event| match e {
        Event::Call { name, args } if name.starts_with("dx.op.discard") => args.get(1).and_then(Val::bits),
        _ => None,
    };
    let gone = run.events.iter().any(|e| discards(e) == Some(1));
    let stored = run.events.iter().any(stores);
    run.events.retain(|e| discards(e) != Some(0) && !(gone && stores(e)));
    Pixel { gone, with_its_quad: gone && !stored, left: run }
}

pub(crate) fn compare(
    a: impl FnOnce() -> Result<HostShader, ShaderError>,
    b: impl FnOnce() -> Result<HostShader, ShaderError>,
    seeds: u32,
) -> Verdict {
    compare_runs(a, b, seeds, interp::run, None)
}

fn compare_runs(
    a: impl FnOnce() -> Result<HostShader, ShaderError>,
    b: impl FnOnce() -> Result<HostShader, ShaderError>,
    seeds: u32,
    run: Run,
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
    let verdict = interp::with_words(known_words([&a, &b]), || runs_compared(&a, &b, ma, mb, seeds, run, outputs.as_deref_mut()));
    if let Some(note) = outputs {
        MESH_NOTE.set(Some(*note));
    }
    verdict
}

fn known_words(shaders: [&HostShader; 2]) -> Vec<(u64, u32)> {
    let steps = shaders.into_iter().flat_map(|shader| &shader.user_data);
    let steps = steps.filter(|word| word.root == RootType::Other(USER_RELIEF_STEPS));
    steps.filter_map(|word| Some((word.index.into(), title_step(word.dword)?.to_bits()))).collect()
}

fn runs_compared(
    a: &HostShader,
    b: &HostShader,
    ma: Option<Module>,
    mb: Option<Module>,
    seeds: u32,
    run: Run,
    mut outputs: Option<&mut MeshNote>,
) -> Verdict {
    if a.dxil == b.dxil {
        return Verdict::Same;
    }
    let (Some(ma), Some(mb)) = (ma, mb) else {
        return Verdict::Failed("the module of a translation was not kept".into());
    };
    let (mut whole, mut vanished) = (0, 0);
    for seed in 0..u64::from(seeds) {
        let ((ta, ca), (tb, cb)) = if outputs.is_some() {
            (interp::run_outputs(&ma, seed), interp::run_outputs(&mb, seed))
        } else {
            let run = |of: &HostShader, m| (interp::with_lists_of(of.packed_shifts, || run(m, seed)), Default::default());
            (run(a, &ma), run(b, &mb))
        };
        for (t, which) in [(&ta, "A"), (&tb, "B")] {
            if let End::Fault(why) = &t.end {
                return Verdict::Failed(format!("seed {seed}: the run of {which} stops: {why}"));
            }
        }
        if let Some(first) = interp::first_difference(&ta, &tb) {
            let until = || interp::first_difference(&run(&ma, seed), &run(&mb, seed)).is_none();
            if !interp::scenes_alone() || !interp::until_a_product_vanishes(until) {
                return Verdict::Differs { seed, first };
            }
            vanished += 1;
            continue;
        }
        whole += u32::from(ta.end == End::Ret);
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
    if interp::scenes_alone() { over_scenes(whole, vanished, seeds) } else { Verdict::Equal { seeds } }
}

pub(super) fn over_scenes(whole: u32, vanished: u32, seeds: u32) -> Verdict {
    match vanished {
        _ if whole < seeds.div_ceil(LEAST_WHOLE_SCENES_IN) => {
            Verdict::Failed(format!("only {whole} of {seeds} scenes ran to their end: too little was compared"))
        }
        0 => Verdict::Equal { seeds: whole },
        _ => Verdict::Proven(format!("equal over {whole} whole scenes, and over {vanished} until a product vanishes by its size")),
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::super::bitcode::{Module, code};
use super::super::bitcode::emulated::{LaneRead, Who};
use super::super::bitcode::interp::{self, End, Event, Trace, Val};
use super::super::{exact_check, mesh_fold};
use super::samples::{self, Meshes, Pixels};
use super::{CORNERS, Form, Groups, WEIGHTS, drawable, groups, translate};
use crate::dxbc::{Container, FourCC};
use crate::emit::container::SigElement;

#[path = "shared/probe.rs"]
mod shared;
pub use shared::{same_shared, same_unlisted};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Compared {
    pub threads: u32,
    pub outputs: u32,
    pub corners: u32,
    pub left_out: u32,
    pub alike: u32,
    pub unfinished: u32,
}

fn native(container: &[u8]) -> Result<super::HostShader, crate::ShaderError> {
    mesh_fold::without(|| super::super::translate(container))
}

fn made<E: std::fmt::Display>(
    f: impl FnOnce() -> Result<super::HostShader, E>,
) -> Result<Module, String> {
    let (shader, kept) = exact_check::capture(f);
    let shader = shader.map_err(|e| e.to_string())?;
    exact_check::module_of(kept, &shader.dxil).ok_or_else(|| "the module was not kept".to_owned())
}

fn fixed(m: &Module, value: impl Fn(i64, i64) -> Option<u32>) -> Module {
    let mut m = m.clone();
    let mut with = HashMap::new();
    for wanted in [code::LOAD_INPUT, code::THREAD_ID, code::GROUP_ID, code::THREAD_IN_GROUP, code::FLAT_THREAD] {
        for (i, args) in m.call_named(wanted) {
            let which = args.get(1).and_then(|&c| m.int_value(c)).unwrap_or(0);
            if let Some(x) = value(wanted, which) {
                let v = m.i32(x);
                with.insert(i, v);
            }
        }
    }
    m.replace_values(&with);
    m.read_whole();
    m
}

fn as_thread(m: &Module, group: u32, thread: u32, threads: u32) -> Module {
    fixed(m, |op, which| {
        Some(match (op, which) {
            (code::FLAT_THREAD, _) | (code::THREAD_IN_GROUP, 0) => thread,
            (code::GROUP_ID, 0) => group,
            (code::THREAD_ID, 0) => group * threads + thread,
            _ => 0,
        })
    })
}

fn calls<'t>(t: &'t Trace, wanted: u64) -> impl Iterator<Item = Vec<u64>> + 't {
    t.events.iter().filter_map(move |e| match e {
        Event::Call { args, .. } if args.first().and_then(Val::bits) == Some(wanted) => {
            Some(args.iter().map(|a| a.bits().unwrap_or(0)).collect())
        }
        _ => None,
    })
}

type Reads = BTreeMap<(String, usize), u64>;

fn noted(t: &Trace, prefix: &str) -> Reads {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut out = Reads::new();
    for e in &t.events {
        if let Event::Call { name, args } = e
            && name.starts_with(prefix)
        {
            let n = seen.entry(name).or_default();
            out.insert((name.clone(), *n), args.get(1).and_then(Val::bits).unwrap_or(0));
            *n += 1;
        }
    }
    out
}

fn ended(t: &Trace) -> Result<bool, String> {
    match &t.end {
        End::Fault(why) => Err(why.clone()),
        End::Running => Ok(true),
        End::Ret => Ok(false),
    }
}

type Outputs = BTreeMap<(u64, u64), u64>;

struct Seen {
    outputs: Outputs,
    of_primitive: Outputs,
    indices: [u64; 3],
    limit: u64,
}

struct Native {
    m: Module,
    asked: Vec<LaneRead>,
    threads: u32,
    wave: u32,
    seen: HashMap<(u64, u32, u32), Option<std::rc::Rc<Seen>>>,
    reads: HashMap<(u64, u32), Reads>,
    memory: HashMap<(u64, u32), std::rc::Rc<HashMap<u64, u64>>>,
    alike: u32,
}

type Given = HashMap<(u32, u32), u32>;

impl Native {
    fn given(&self, lane: u32, given: &Given) -> Module {
        let mut m = self.m.clone();
        let mut with = Vec::new();
        for r in &self.asked {
            let from = match r.who {
                Who::OfQuad(k) => lane & !3 | k,
                _ => lane & !(self.wave - 1),
            };
            let v = m.like(r.read, given.get(&(from, r.read)).copied().unwrap_or(0));
            with.push((r.read, v));
        }
        m.note("asked", &with, &[]);
        m
    }

    fn shared(&mut self, seed: u64, group: u32) -> std::rc::Rc<HashMap<u64, u64>> {
        if let Some(known) = self.memory.get(&(seed, group)) {
            return known.clone();
        }
        let mut memory = HashMap::new();
        for thread in 0..self.threads {
            let (t, _) = interp::run_outputs(&as_thread(&self.m, group, thread, self.threads), seed);
            memory.extend(t.events.iter().filter_map(|e| match e {
                Event::Shared { index, value, .. } => Some((*index, *value)),
                _ => None,
            }));
        }
        let memory = std::rc::Rc::new(memory);
        self.memory.insert((seed, group), memory.clone());
        memory
    }

    fn after_the_meeting(&mut self, seed: u64, group: u32, thread: u32) -> Module {
        let memory = self.shared(seed, group);
        let mut m = self.m.clone();
        let loads = m.note_group_loads();
        let (t, _) = interp::run_outputs(&as_thread(&m, group, thread, self.threads), seed);
        let places = noted(&t, "place.");
        let mut with = HashMap::new();
        for load in loads {
            let place = places.get(&(format!("place.{load}"), 0));
            let bits = place.and_then(|place| memory.get(place)).copied().unwrap_or(0);
            with.insert(load, m.like(load, bits as u32));
        }
        m.replace_values(&with);
        as_thread(&m, group, thread, self.threads)
    }

    fn own(&mut self, seed: u64, group: u32, thread: u32) -> Module {
        let mut given = Given::new();
        if self.m.has_group_memory() {
            return self.after_the_meeting(seed, group, thread);
        }
        if self.asked.is_empty() {
            return as_thread(&self.m, group, thread, self.threads);
        }
        let mut lanes = vec![thread & !(self.wave - 1)];
        lanes.extend((0..4).map(|k| thread & !3 | k).filter(|&t| t < self.threads));
        for _ in 0..8 {
            let mut now = Given::new();
            for &lane in &lanes {
                let (t, _) = interp::run_outputs(&as_thread(&self.given(lane, &given), group, lane, self.threads), seed);
                let seen = noted(&t, "asked.");
                for r in &self.asked {
                    if let Some(&x) = seen.get(&(format!("asked.{}", r.read), 0)) {
                        now.insert((lane, r.read), x as u32);
                    }
                }
            }
            if now == given {
                break;
            }
            given = now;
        }
        as_thread(&self.given(thread, &given), group, thread, self.threads)
    }

    fn run(&mut self, seed: u64, group: u32, thread: u32) -> Result<Option<std::rc::Rc<Seen>>, String> {
        if let Some(done) = self.seen.get(&(seed, group, thread)) {
            return Ok(done.clone());
        }
        let own = self.own(seed, group, thread);
        let (t, cells) = interp::run_outputs(&own, seed);
        let reads = self.reads.entry((seed, group)).or_default();
        for (site, x) in noted(&t, "noted.") {
            match reads.get(&site) {
                Some(&other) if other != x => {
                    return Err(format!("seed {seed}, thread {thread}: {site:?} reads {x:#x}, another thread {other:#x}"));
                }
                Some(_) => self.alike += 1,
                None => {
                    reads.insert(site, x);
                }
            }
        }
        let made = match &t.end {
            End::Fault(why) => return Err(format!("seed {seed}, thread {thread}: native: {why}")),
            End::Running => None,
            End::Ret => {
                let [mut outputs, mut of_primitive] = [0; 2].map(|_| Outputs::new());
                for (&[kind, id, _, col, at], &x) in &cells {
                    let (to, what) = match kind as i64 {
                        code::MESH_PRIMITIVE => (&mut of_primitive, "primitive"),
                        _ => (&mut outputs, "vertex"),
                    };
                    if at != u64::from(thread) {
                        return Err(format!("seed {seed}, thread {thread}: writes {what} {at}"));
                    }
                    to.insert((id, col), x);
                }
                let limit = calls(&t, 168).last().map_or(0, |a| a[2]);
                let mut indices = [0; 3];
                for a in calls(&t, 169).filter(|a| a[1] == u64::from(thread)) {
                    indices = [a[2], a[3], a[4]];
                }
                Some(std::rc::Rc::new(Seen { outputs, of_primitive, indices, limit }))
            }
        };
        self.seen.insert((seed, group, thread), made.clone());
        Ok(made)
    }
}

fn stored(t: &Trace) -> Outputs {
    calls(t, 5).map(|a| ((a[1], a[3]), a[4])).collect()
}

fn differ(wanted: &Outputs, found: &Outputs, place: impl Fn() -> String) -> Result<u32, String> {
    for (&(id, col), &x) in wanted {
        if found.get(&(id, col)) != Some(&x) {
            return Err(format!("{}, output {id}.{col}: native {x:#x}, emulated {:x?}", place(), found.get(&(id, col))));
        }
    }
    if found.len() != wanted.len() {
        return Err(format!("{}: {} outputs, not {}", place(), found.len(), wanted.len()));
    }
    Ok(wanted.len() as u32)
}

type Places = BTreeSet<(u64, u64)>;

fn places_stored(m: &Module) -> Result<Places, String> {
    let all = m.call_named(code::STORE_OUTPUT);
    let of = |v| m.int_value(v).map(|x| x as u64).ok_or("an output without its place");
    let places = all.iter().map(|(_, args)| Ok((of(args[1])?, of(args[3])?))).collect::<Result<Places, String>>()?;
    if places.len() != all.len() {
        return Err(format!("{} outputs written {} times", places.len(), all.len()));
    }
    Ok(places)
}

fn is_nowhere(at: (u64, u64), x: u64) -> bool {
    at.1 == 3 && x == u64::from((-1.0f32).to_bits())
}

fn all_written(places: &Places, wanted: &Outputs, found: &Outputs) -> Result<(), String> {
    if !found.keys().eq(places) {
        return Err(format!("{} outputs of {} written", found.len(), places.len()));
    }
    let mut others = found.iter().filter(|(at, x)| !wanted.contains_key(*at) && **x != 0);
    if others.any(|(&at, &x)| !is_nowhere(at, x)) {
        return Err(format!("{found:x?} where the program writes {wanted:x?}"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Voted {
    pub threads: u32,
    pub outputs: u32,
    pub marked: u32,
    pub unfinished: u32,
}

pub fn votes_agree(container: &[u8], seeds: u32, tried: u32) -> Result<Option<Voted>, String> {
    let m = made(|| native(container))?;
    let threads = groups(container).map_err(|e| e.to_string())?.threads;
    let (mut together, mut apart) = (m.clone(), m);
    if !together.alone_in_its_wave(false) || !apart.alone_in_its_wave(true) {
        return Ok(None);
    }
    let mut out = Voted::default();
    for seed in 0..u64::from(seeds) {
        let group = (seed as u32).wrapping_mul(0x9e37) % 1021;
        for n in 0..tried {
            let thread = (n * 37 + seed as u32 * 11) % threads;
            let run = |m: &Module| interp::run_outputs(&as_thread(m, group, thread, threads), seed);
            let ((a, wanted), (b, found)) = (run(&together), run(&apart));
            if ended(&a)? || ended(&b)? {
                out.unfinished += 1;
                continue;
            }
            if noted(&b, "merged.").values().any(|&x| x == u64::from(u32::MAX)) {
                out.marked += 1;
                continue;
            }
            let told = |t: &Trace| calls(t, 168).chain(calls(t, 169)).collect::<Vec<_>>();
            if told(&a) != told(&b) || wanted.len() != found.len() {
                return Err(format!("seed {seed}, thread {thread}: other primitives when the lanes are told apart"));
            }
            for (at, x) in &wanted {
                if found.get(at) != Some(x) {
                    return Err(format!("seed {seed}, thread {thread}: output {at:?} {x:#x}, {:x?} when the lanes are told apart", found.get(at)));
                }
            }
            out.threads += 1;
            out.outputs += wanted.len() as u32;
        }
    }
    Ok(Some(out))
}

pub fn same(container: &[u8], seeds: u32, tried: u32) -> Result<Compared, String> {
    let both = [made(|| native(container))?, made(|| translate(container, Form::Corner))?];
    compared_groups(both, groups(container).map_err(|e| e.to_string())?, seeds, tried)
}

pub fn same_by_themselves(container: &[u8], seeds: u32, tried: u32) -> Result<Compared, String> {
    let both = [made(|| drawable::alone(container, None, 0))?, made(|| drawable::alone(container, Some(Form::Corner), 0))?];
    compared_groups(both, groups(container).map_err(|e| e.to_string())?, seeds, tried)
}

pub fn same_mesh_sample(p: Meshes, seeds: u32, tried: u32) -> Result<Compared, String> {
    let sample = || Ok::<_, String>(samples::mesh_told(p, Some([7, 3, 8])));
    let both = [made(|| mesh_fold::without(sample))?, made(|| super::with_forms(Form::Corner, sample))?];
    compared_groups(both, Groups { primitives: p.primitives.min(p.threads), threads: p.threads }, seeds, tried)
}

fn compared_groups([mut m, corner]: [Module; 2], of: Groups, seeds: u32, tried: u32) -> Result<Compared, String> {
    let Groups { primitives, threads } = of;
    let mut asked = m.read_own_values_and_note();
    asked.extend(m.settle_quad_reads().map_err(str::to_owned)?);
    if m.has_group_memory() && !asked.is_empty() {
        return Err("group memory and reads of other lanes in one program".to_owned());
    }
    let after = m.call_named(code::MESH_VERTEX).iter().filter_map(|(_, args)| m.int_value(args[1])).max();
    let after = after.map_or(0, |last| last as u64 + 1);
    let mut native = Native {
        m,
        asked,
        threads,
        wave: super::WAVE.get(),
        seen: HashMap::new(),
        reads: HashMap::new(),
        memory: HashMap::new(),
        alike: 0,
    };
    let places = places_stored(&corner)?;
    let mut out = Compared::default();
    for seed in 0..u64::from(seeds) {
        let group = (seed as u32).wrapping_mul(0x9e37) % 1021;
        for n in 0..tried {
            let thread = if n < 2 { n } else { (n * 37 + seed as u32 * 11) % threads };
            let Some(own) = native.run(seed, group, thread)? else {
                out.unfinished += 1;
                continue;
            };
            out.threads += 1;
            if thread >= primitives {
                continue;
            }
            let [a, b, c] = own.indices;
            let drawn = u64::from(thread) < own.limit && a != b && b != c && a != c;
            let shared: Outputs = own.of_primitive.iter().map(|(&(id, col), &x)| ((after + id, col), x)).collect();
            for k in 0..3 {
                let place = || format!("seed {seed}, primitive {thread}, corner {k}");
                let number = shared::first_number() + 3 * thread + k as u32;
                let (v, _) = interp::run_outputs(&fixed(&corner, |_, which| Some(if which == 0 { number } else { group })), seed);
                if ended(&v).map_err(|why| format!("{}: {why}", place()))? {
                    out.unfinished += 1;
                    continue;
                }
                let mut written = stored(&v);
                if !drawn {
                    let hidden = all_written(&places, &shared, &written);
                    hidden.map_err(|why| format!("{}, of no primitive: {why}", place()))?;
                    if !written.iter().any(|(&at, &x)| is_nowhere(at, x) && !shared.contains_key(&at)) {
                        return Err(format!("{}: a corner of no primitive is in sight", place()));
                    }
                    out.left_out += 1;
                    continue;
                }
                let Some(vertex) = native.run(seed, group, own.indices[k] as u32)? else {
                    out.unfinished += 1;
                    continue;
                };
                out.corners += 1;
                let mut wanted = vertex.outputs.clone();
                wanted.extend(&shared);
                all_written(&places, &wanted, &written).map_err(|why| format!("{}: {why}", place()))?;
                written.retain(|at, _| wanted.contains_key(at));
                out.outputs += differ(&wanted, &written, place)?;
            }
        }
    }
    out.alike = native.alike;
    Ok(out)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ComparedPixels {
    pub pixels: u32,
    pub thrown: u32,
    pub outputs: u32,
    pub unfinished: u32,
    pub corners: bool,
}

struct Pixel(u64);

impl Pixel {
    fn number(&self, e: &SigElement, col: u8, corner: u8) -> u64 {
        let name = CORNERS.iter().find_map(|c| e.name.strip_prefix(c)).unwrap_or(&e.name);
        let mut h = blake3::Hasher::new();
        h.update(name.as_bytes());
        h.update(&e.index.to_le_bytes());
        h.update(&[e.kind, col, corner]);
        h.update(&self.0.to_le_bytes());
        u64::from_le_bytes(h.finalize().as_bytes()[..8].try_into().expect("eight bytes"))
    }

    fn weights(&self, mode: u8) -> [f32; 2] {
        let h = self.0.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (8 + 4 * u32::from(mode));
        let i = h & 7;
        [i as f32 / 8.0, ((h >> 3) % (9 - i)) as f32 / 8.0]
    }

    fn corner(&self, e: &SigElement, col: u8, corner: u8) -> u32 {
        let h = self.number(e, col, corner);
        match (e.kind, e.comp) {
            (3, _) if col == 3 => 2.0f32.to_bits(),
            (3, _) => ((h % 64) as f32 + 0.5).to_bits(),
            (13, _) => if h & 1 != 0 { u32::MAX } else { 0 },
            (_, 9) => ((h % 33) as f32 / 4.0 - 4.0).to_bits(),
            (0, _) if h & 256 != 0 => (h >> 32) as u32,
            _ => (h & 7) as u32,
        }
    }

    fn read(&self, e: &SigElement, mode: u8, col: u8) -> u32 {
        if e.kind == 28 || e.name == WEIGHTS {
            let [i, j] = self.weights(mode);
            let all = if e.kind == 28 { [1.0 - i - j, i, j] } else { [i, j, 0.0] };
            return all[usize::from(col)].to_bits();
        }
        if e.kind == 0 && e.comp == 9 && mode > 1 {
            let [first, second, third] = [0, 1, 2].map(|k| f32::from_bits(self.corner(e, col, k)));
            let [i, j] = self.weights(mode);
            return (first + i * (second - first) + j * (third - first)).to_bits();
        }
        self.corner(e, col, CORNERS.iter().position(|c| e.name.starts_with(c)).map_or(0, |k| k as u8 + 1))
    }

    fn sees(&self, m: &Module, inputs: &[(SigElement, u8)]) -> Module {
        let mut m = m.clone();
        let mut with = HashMap::new();
        for wanted in [code::LOAD_INPUT, code::VERTEX_VALUE] {
            for (i, args) in m.call_named(wanted) {
                let int = |k: usize| args.get(k).and_then(|&v| m.int_value(v)).unwrap_or(0);
                let Some((e, mode)) = inputs.get(int(1) as usize) else { continue };
                let col = int(3) as u8;
                let x = if wanted == code::VERTEX_VALUE { self.corner(e, col, int(4) as u8) } else { self.read(e, *mode, col) };
                with.insert(i, x);
            }
        }
        let with = with.into_iter().map(|(i, x)| (i, m.like(i, x))).collect();
        m.replace_values(&with);
        m
    }
}

fn inputs_in_order(dxil: &[u8]) -> Option<Vec<(SigElement, u8)>> {
    let mut left = super::elements(dxil, FourCC::ISG1).ok()?;
    let c = Container::parse(dxil).ok()?;
    let d = c.part(FourCC::PSV0)?.data;
    let word = |at: usize| crate::dxbc::u32_at(d, at).ok().map(|x| x as usize);
    let mut at = 4 + word(0)?;
    at += 4 + if word(at)? > 0 { 4 + word(at)? * word(at + 4)? } else { 0 };
    at += 4 + word(at)?;
    at += 4 + 4 * word(at)?;
    let each = d.get(at + 4..)?.chunks_exact(16).take(left.len());
    let mut out = Vec::new();
    for e in each {
        let (row, col) = ((e[10] & 0x40 != 0).then_some(u32::from(e[9])), e[10] >> 4 & 3);
        let which = left.iter().position(|x| x.row == row && (row.is_none() && x.kind == e[11] || row.is_some() && x.col == col))?;
        out.push((left.remove(which), e[13]));
    }
    Some(out)
}

const THROWN_FOR_ONE_KEPT: u32 = 10;

struct PixelProgram {
    m: Module,
    inputs: Vec<(SigElement, u8)>,
    corners: bool,
}

impl PixelProgram {
    fn of<E: std::fmt::Display>(f: impl FnOnce() -> Result<super::HostShader, E>) -> Result<Self, String> {
        let mut dxil = Vec::new();
        let mut m = made(|| f().inspect(|made| dxil.clone_from(&made.dxil)))?;
        m.multiply_then_add();
        m.read_low_halves_only();
        m.note_what_others_see();
        let inputs = inputs_in_order(&dxil).ok_or("the inputs are not found in their order")?;
        Ok(PixelProgram { m, inputs, corners: super::wants_corners(&dxil) })
    }

    fn seen_by(&self, pixel: &Pixel, seed: u64) -> Trace {
        interp::run_outputs(&pixel.sees(&self.m, &self.inputs), seed).0
    }
}

fn beside_the_picture(t: &Trace) -> Vec<String> {
    let of_the_picture = |e: &&Event| {
        let what = |args: &[Val]| args.first().and_then(Val::bits);
        matches!(e, Event::Call { name, args } if name.starts_with("dx.op.")
            && matches!(what(args), Some(x) if x == code::STORE_OUTPUT as u64 || x == code::DISCARD as u64))
    };
    let mut all: Vec<String> = t.events.iter().filter(|e| !of_the_picture(e)).map(|e| format!("{e:?}")).collect();
    all.sort();
    all.dedup();
    all
}

fn compared(own: &PixelProgram, form: &PixelProgram, kept: u32) -> Result<ComparedPixels, String> {
    let mut out = ComparedPixels { corners: form.corners, ..Default::default() };
    for seed in 0..u64::from(kept * THROWN_FOR_ONE_KEPT) {
        if out.pixels - out.thrown == kept {
            break;
        }
        let pixel = Pixel(seed);
        let (a, b) = (own.seen_by(&pixel, seed), form.seen_by(&pixel, seed));
        if ended(&a)? || ended(&b)? {
            out.unfinished += 1;
            continue;
        }
        let (wanted, found) = (beside_the_picture(&a), beside_the_picture(&b));
        let of_one = |these: &[String], those: &[String]| these.iter().filter(|x| !those.contains(x)).cloned().collect::<Vec<_>>();
        let (lost, more) = (of_one(&wanted, &found), of_one(&found, &wanted));
        if !lost.is_empty() || !more.is_empty() {
            return Err(format!("seed {seed}: done natively only: {lost:?}, by the form only: {more:?}"));
        }
        let thrown = |t: &Trace| calls(t, code::DISCARD as u64).any(|args| args[1] & 1 != 0);
        if thrown(&a) != thrown(&b) {
            return Err(format!("seed {seed}: only one of the two throws the pixel away"));
        }
        out.pixels += 1;
        if thrown(&a) {
            out.thrown += 1;
        } else {
            out.outputs += differ(&stored(&a), &stored(&b), || format!("seed {seed}"))?;
        }
    }
    Ok(out)
}

fn weights_form(container: &[u8]) -> Result<PixelProgram, String> {
    PixelProgram::of(|| translate(container, Form::Weights))
}

pub fn same_pixels(container: &[u8], kept: u32) -> Result<ComparedPixels, String> {
    compared(&PixelProgram::of(|| native(container))?, &weights_form(container)?, kept)
}

pub fn same_pixels_by_themselves(container: &[u8], seed: u32, kept: u32) -> Result<ComparedPixels, String> {
    let of = |form| PixelProgram::of(|| drawable::alone(container, form, seed));
    compared(&of(None)?, &of(Some(Form::Weights))?, kept)
}

pub fn same_sample(kind: Pixels, of_primitives: bool, kept: u32) -> Result<ComparedPixels, String> {
    let (own, form) = sample(kind, of_primitives)?;
    compared(&own, &form, kept)
}

fn sample(kind: Pixels, of_primitives: bool) -> Result<(PixelProgram, PixelProgram), String> {
    let made = || Ok::<_, String>(samples::pixel(kind, of_primitives));
    Ok((PixelProgram::of(made)?, PixelProgram::of(|| super::with_forms(Form::Weights, made))?))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Faults {
    pub planted: u32,
    pub seen: u32,
}

fn planted(own: &PixelProgram, form: &PixelProgram, kept: u32) -> Faults {
    let mut out = Faults::default();
    for (read, _) in form.m.call_named(code::LOAD_INPUT) {
        let mut m = form.m.clone();
        if !m.read_another_column(read) {
            continue;
        }
        out.planted += 1;
        out.seen += u32::from(compared(own, &PixelProgram { m, inputs: form.inputs.clone(), corners: form.corners }, kept).is_err());
    }
    out
}

pub fn faults_seen(container: &[u8], kept: u32) -> Result<Faults, String> {
    Ok(planted(&PixelProgram::of(|| native(container))?, &weights_form(container)?, kept))
}

pub fn faults_seen_in_sample(kind: Pixels, of_primitives: bool, kept: u32) -> Result<Faults, String> {
    let (own, form) = sample(kind, of_primitives)?;
    Ok(planted(&own, &form, kept))
}

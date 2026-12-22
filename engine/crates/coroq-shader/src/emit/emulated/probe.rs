// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};

use super::super::bitcode::Module;
use super::super::bitcode::emulated::{LaneRead, Who, code};
use super::super::bitcode::interp::{self, End, Event, Trace, Val};
use super::super::{exact_check, translate as native};
use super::{Form, Groups, VERTEX_SHIFT, groups, translate};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Compared {
    pub threads: u32,
    pub outputs: u32,
    pub primitives: u32,
    pub corners: u32,
    pub left_out: u32,
    pub alike: u32,
    pub unfinished: u32,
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
                let mut outputs = Outputs::new();
                for (&[_, id, _, col, at], &x) in &cells {
                    if at != u64::from(thread) {
                        return Err(format!("seed {seed}, thread {thread}: writes vertex {at}"));
                    }
                    outputs.insert((id, col), x);
                }
                let limit = calls(&t, 168).last().map_or(0, |a| a[2]);
                let mut indices = [0; 3];
                for a in calls(&t, 169).filter(|a| a[1] == u64::from(thread)) {
                    indices = [a[2], a[3], a[4]];
                }
                Some(std::rc::Rc::new(Seen { outputs, indices, limit }))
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
    let mut m = made(|| native(container))?;
    let corner = made(|| translate(container, Form::Corner))?;
    let [vertex, indices] = [Form::Vertex, Form::Indices].map(|form| made(|| translate(container, form)));
    let Groups { primitives, threads, .. } = groups(container).map_err(|e| e.to_string())?;
    let mut asked = m.read_own_values_and_note();
    asked.extend(m.settle_quad_reads().map_err(str::to_owned)?);
    if m.has_group_memory() && !asked.is_empty() {
        return Err("group memory and reads of other lanes in one program".to_owned());
    }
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
    let mut out = Compared::default();
    for seed in 0..u64::from(seeds) {
        let group = (seed as u32).wrapping_mul(0x9e37) % 1021;
        for n in 0..tried {
            let thread = if n < 2 { n } else { (n * 37 + seed as u32 * 11) % threads };
            let place = || format!("seed {seed}, thread {thread}");
            let Some(own) = native.run(seed, group, thread)? else {
                out.unfinished += 1;
                continue;
            };
            out.threads += 1;
            if let Ok(vertex) = &vertex {
                let (v, _) = interp::run_outputs(&fixed(vertex, |_, _| Some(group << VERTEX_SHIFT | thread)), seed);
                if ended(&v).map_err(|why| format!("{}: vertex: {why}", place()))? {
                    out.unfinished += 1;
                    continue;
                }
                out.outputs += differ(&own.outputs, &stored(&v), place)?;
            }
            if thread >= primitives {
                continue;
            }
            let drawn = u64::from(thread) < own.limit;
            if let Ok(indices) = &indices {
                let (i, _) = interp::run_outputs(&as_thread(indices, group, thread, threads), seed);
                if ended(&i).map_err(|why| format!("{}: indices: {why}", place()))? {
                    out.unfinished += 1;
                    continue;
                }
                let wanted = own.indices.map(|k| u64::from(group) << VERTEX_SHIFT | if drawn { k } else { 0 });
                let written: Vec<Vec<u64>> = calls(&i, 140).collect();
                let at = u64::from((group * primitives + thread) * 12);
                match &written[..] {
                    [w] if w[2] == at && w[4..7] == wanted => out.primitives += 1,
                    w => return Err(format!("{}: indices {w:x?}, not {wanted:x?} at {at:#x}", place())),
                }
            }
            let [a, b, c] = own.indices;
            let drawn = drawn && a != b && b != c && a != c;
            for k in 0..3 {
                let number = 3 * thread + k as u32;
                let (v, _) = interp::run_outputs(&fixed(&corner, |_, which| Some(if which == 0 { number } else { group })), seed);
                if ended(&v).map_err(|why| format!("{}: corner: {why}", place()))? {
                    out.unfinished += 1;
                    continue;
                }
                if !drawn {
                    let place = stored(&v);
                    let values: Vec<u64> = place.values().copied().collect();
                    if values != [0, 0, 0, u64::from((-1.0f32).to_bits())] {
                        return Err(format!("seed {seed}, thread {thread}: corner {k} of no primitive writes {place:x?}"));
                    }
                    out.left_out += 1;
                    continue;
                }
                let Some(wanted) = native.run(seed, group, own.indices[k] as u32)? else {
                    out.unfinished += 1;
                    continue;
                };
                out.corners += 1;
                differ(&wanted.outputs, &stored(&v), || format!("seed {seed}, primitive {thread}, corner {k}"))?;
            }
        }
    }
    out.alike = native.alike;
    Ok(out)
}

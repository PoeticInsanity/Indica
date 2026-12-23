// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use coroq_shader::emit::{BYTES_IN_HEAP, TABLE_SLOT_MASK};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::super::title_for_test::ledger::{self, Written};
use super::card::{Calls, blank, change};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Arg {
    Word(u64),
    Words(Vec<u32>),
    Object(usize),
    Resource(usize),
    Memory(u64),
    From(usize, u64, u64),
    Into(usize, u64),
    Landing(u64),
    Query(usize, u32),
    Table(u64),
    Target(Option<(usize, Vec<u32>)>),
    Of(&'static str, u32),
}
use Arg::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Seen {
    Nothing,
    Shape(Vec<u32>),
    Held(usize, u64),
    Bytes(Vec<(u32, Option<Written>)>),
    Views(Vec<Option<Written>>),
}

#[derive(Clone, Debug)]
pub(super) struct Call {
    pub(super) name: &'static str,
    pub(super) args: Vec<Arg>,
    pub(super) seen: Vec<Seen>,
}

#[derive(Debug, PartialEq)]
pub(super) struct List {
    pub(super) through: u32,
    pub(super) word: (u32, u32),
    pub(super) read: Vec<u32>,
}

#[derive(Debug, PartialEq)]
pub(super) struct Program {
    pub(super) compute: bool,
    pub(super) lists: Vec<List>,
    pub(super) views: HashMap<u32, u32>,
}

type Targets = BTreeMap<usize, (usize, Vec<u32>)>;
type Of<T> = Box<dyn Fn(u64) -> Option<T> + Send + Sync>;

static MADE: Mutex<Option<HashMap<usize, Vec<Call>>>> = Mutex::new(None);
static RAN: Mutex<Vec<Call>> = Mutex::new(Vec::new());
static TARGETS: Mutex<Targets> = Mutex::new(BTreeMap::new());
static VIEWS: OnceLock<(Of<u64>, Of<Written>)> = OnceLock::new();
static PROGRAMS: OnceLock<HashMap<usize, Program>> = OnceLock::new();
static MEMORY: Mutex<BTreeMap<u64, (usize, u64)>> = Mutex::new(BTreeMap::new());
static ADDRESS: OnceLock<unsafe extern "system" fn(*mut c_void) -> u64> = OnceLock::new();

static BY_THE_STREAMS: AtomicU64 = AtomicU64::new(0);

pub(super) fn by_the_streams() -> u64 {
    BY_THE_STREAMS.load(Relaxed)
}

fn note(this: *mut c_void, name: &'static str, args: Vec<Arg>) {
    let by_a_stream = std::thread::current().name().is_some_and(|name| name.starts_with("coroq-stream-"));
    BY_THE_STREAMS.fetch_add(by_a_stream.into(), Relaxed);
    MADE.lock().unwrap().get_or_insert_default().entry(this as usize).or_default().push(Call { name, args, seen: Vec::new() });
}

impl Call {
    fn all(args: &[Arg], seen: &[Seen]) -> String {
        const MOST: usize = 4;
        let seen = seen.iter().map(|seen| match seen {
            Seen::Nothing | Seen::Shape(_) => String::new(),
            Seen::Held(buffer, at) => format!(" {at:#x} within {buffer:#x}"),
            Seen::Bytes(all) => format!(" {:?} of {} words", &all[..all.len().min(MOST)], all.len()),
            Seen::Views(all) => format!(" {:?} of {} views", &all[..all.len().min(MOST)], all.len()),
        });
        let args: Vec<_> = args.iter().zip(seen).map(|(arg, seen)| format!("{arg:?}{seen}")).collect();
        args.join(", ")
    }

    pub(super) fn short(&self) -> String {
        if self.name == IN_EFFECT { self.name.to_owned() } else { format!("{}({})", self.name, Self::all(&self.args, &self.seen)) }
    }

    pub(super) fn what(&self, n: usize) -> String {
        match self.args[..=n].iter().rposition(|arg| matches!(arg, Of(..))) {
            Some(of) => format!("{:?} {}, word {}", self.args[of], self.name, n - of),
            None => format!("{}, argument {n}", self.name),
        }
    }

    pub(super) fn told(&self, n: usize) -> String {
        let shape = if let Seen::Shape(words) = &self.seen[n] { format!(" {words:?}") } else { String::new() };
        Self::all(&self.args[n..=n], &self.seen[n..=n]) + &shape
    }

    pub(super) fn set(&self) -> Vec<&Arg> {
        self.args.iter().filter(|arg| matches!(arg, Of(..))).collect()
    }
}

impl Seen {
    fn bytes(all: Vec<u32>) -> Seen {
        let (_, view) = VIEWS.get().expect("the title's views");
        let named = |word: u32| if word & BYTES_IN_HEAP == 0 { view(u64::from(word & TABLE_SLOT_MASK)) } else { None };
        Seen::Bytes(all.into_iter().map(|word| (word, named(word))).collect())
    }

    fn of(arg: &Arg) -> Seen {
        const BYTES: u64 = 256;
        let shown = |of: usize| if of == 0 { Seen::Nothing } else { Seen::Shape(shape(of).to_vec()) };
        let bytes = Seen::bytes;
        match *arg {
            Resource(of) | Target(Some((of, _))) => shown(of),
            From(buffer, at, len) if buffer != 0 => read(buffer, at, len).map_or_else(|| shown(buffer), bytes),
            Memory(address) => held_at(address).map_or(Seen::Nothing, |(buffer, at)| {
                read(buffer, at, BYTES).map_or(Seen::Held(buffer, at), bytes)
            }),
            _ => Seen::Nothing,
        }
    }
}

#[derive(Default)]
struct Side {
    root: usize,
    words: BTreeMap<u32, BTreeMap<u32, (u32, bool)>>,
    tables: BTreeMap<u32, u64>,
    views: BTreeMap<u32, (&'static str, Arg, Seen)>,
}

#[derive(Default)]
struct Follow {
    sides: [Side; 2],
    both: BTreeMap<(&'static str, u32), Vec<(Arg, Seen)>>,
    program: Option<&'static Program>,
    written: HashSet<usize>,
}

impl Follow {
    fn takes(&mut self, call: Call) -> Option<Call> {
        let side = &mut self.sides[usize::from(call.name.starts_with("compute"))];
        match (call.name, &call.args[..]) {
            ("close", _) => {}
            ("compute_root" | "graphics_root", &[Object(root)]) => {
                if side.root != root {
                    *side = Side { root, ..Side::default() };
                }
            }
            ("compute_word" | "graphics_word", &[Word(at), Word(value), Word(first)]) => {
                side.words.entry(at as u32).or_default().insert(first as u32, (value as u32, false));
            }
            ("compute_words" | "graphics_words", [Word(at), Words(words), Word(first)]) => {
                let words = (*first as u32..).zip(words.iter().map(|&word| (word, false)));
                side.words.entry(*at as u32).or_default().extend(words);
            }
            ("compute_table" | "graphics_table", &[Word(at), Table(table)]) => drop(side.tables.insert(at as u32, table)),
            (
                "compute_block" | "graphics_block" | "compute_read" | "graphics_read" | "compute_write" | "graphics_write",
                [Word(at), address],
            ) => drop(side.views.insert(*at as u32, (call.name, address.clone(), call.seen[1].clone()))),
            ("vertex_buffers", [Word(start), Word(count), spans @ ..]) => {
                for k in 0..*count as usize {
                    let of = spans.iter().cloned().zip(call.seen[2..].iter().cloned()).skip(3 * k).take(3);
                    self.both.insert((call.name, *start as u32 + k as u32), of.collect());
                }
            }
            (
                "pipeline" | "heaps" | "topology" | "viewports" | "scissors" | "blend_factor" | "stencil" | "two_stencils" | "index_buffer"
                | "targets" | "depth_bounds" | "depth_bias" | "strip_cut" | "shading_rate",
                args,
            ) => {
                if let ("pipeline", [Object(made)]) = (call.name, args) {
                    self.program = PROGRAMS.get().expect("the programs").get(made);
                }
                self.both.insert((call.name, 0), call.args.into_iter().zip(call.seen).collect());
            }
            _ => return Some(call),
        }
        None
    }

    fn before(&mut self, work: &Call) -> Vec<Call> {
        let compute = match work.name {
            "dispatch" => true,
            "draw" | "draw_indexed" | "mesh" => false,
            "indirect" => self.program.expect("a program of the title").compute,
            _ => return Vec::new(),
        };
        let lists = self.lists_read();
        [Some(self.in_effect(compute)), lists].into_iter().flatten().collect()
    }

    fn in_effect(&mut self, compute: bool) -> Call {
        let (slot, view) = VIEWS.get().expect("the title's views");
        let side = &self.sides[usize::from(compute)];
        let mut all: Vec<(Arg, Seen)> = Vec::new();
        for (&(name, at), of) in self.both.iter().filter(|((name, _), _)| !compute || ["pipeline", "heaps"].contains(name)) {
            all.push((Of(name, at), Seen::Nothing));
            all.extend(of.iter().cloned());
        }
        for (&at, words) in &side.words {
            let words = words.iter().flat_map(|(&k, &(word, offset))| [k, if offset { 0 } else { word }]).collect();
            all.extend([(Of("words", at), Seen::Nothing), (Words(words), Seen::Nothing)]);
        }
        for (&at, &table) in &side.tables {
            let seen = match self.program.map(|program| (program.views.get(&at), program)) {
                Some((Some(&count), program)) => {
                    let first = slot(table).expect("a slot of the view heap");
                    let through = program.lists.iter().any(|list| list.through == at);
                    let shown = |k| match view(first + k) {
                        Some(Written::Read(_, shape)) if through => Some(Written::Read(0, shape)),
                        seen => seen,
                    };
                    Seen::Views((0..u64::from(count)).map(shown).collect())
                }
                Some((None, _)) => continue,
                None => Seen::Nothing,
            };
            all.extend([(Of("table", at), Seen::Nothing), (Table(table), seen)]);
        }
        for (&at, (name, address, seen)) in &side.views {
            let own = match *address {
                Memory(address) if self.program.is_none() && *name == "compute_write" => held_at(address),
                _ => None,
            };
            let told = own.map_or_else(|| (address.clone(), seen.clone()), |(buffer, at)| (Into(buffer, at), Seen::Nothing));
            self.written.extend(own.map(|(buffer, _)| buffer));
            all.extend([(Of(name, at), Seen::Nothing), told]);
        }
        let (args, seen) = all.into_iter().unzip();
        Call { name: IN_EFFECT, args, seen }
    }

    fn lists_read(&mut self) -> Option<Call> {
        let program = self.program?;
        let side = &mut self.sides[usize::from(program.compute)];
        let (slot, view) = VIEWS.get().expect("the title's views");
        let read = |list: &List| {
            let through = slot(side.tables[&list.through]).and_then(view);
            let Some(Written::Read(chunk, Some(desc))) = through else { panic!("lists read through {through:?}") };
            let first = u64::from(desc[4]) | u64::from(desc[5]) << 32;
            let (offset, is_offset) = side.words.get_mut(&list.word.0).and_then(|words| words.get_mut(&list.word.1)).expect("a word");
            *is_offset = true;
            let Some(entries) = list.read.last().map(|last| last + 1) else {
                return (From(chunk as usize, 0, 0), Seen::Nothing);
            };
            let dword = first + u64::from(*offset / u32::BITS);
            let words = read(ledger::object(chunk), dword * 4, u64::from(entries) * 4).expect("a chunk in reach");
            assert_eq!(words.len() as u32, entries);
            (From(chunk as usize, 0, u64::from(entries) * 4), Seen::bytes(list.read.iter().map(|&k| words[k as usize]).collect()))
        };
        let (args, seen) = program.lists.iter().map(read).unzip();
        Some(Call { name: LISTS, args, seen })
    }

    fn by_place(&self, mut work: Call) -> Call {
        for (arg, seen) in work.args.iter_mut().zip(&mut work.seen) {
            if let From(buffer, at, _) = *arg
                && self.written.contains(&buffer)
            {
                (*arg, *seen) = (Into(buffer, at), Seen::Nothing);
            }
        }
        work
    }
}

pub(super) const LISTS: &str = "the lists read";
pub(super) const IN_EFFECT: &str = "in effect";

fn words<T>(items: *const T, count: u32) -> Arg {
    const { assert!(size_of::<T>().is_multiple_of(4)) };
    if items.is_null() {
        return Words(Vec::new());
    }
    Words(unsafe { std::slice::from_raw_parts(items.cast::<u32>(), count as usize * size_of::<T>() / 4) }.to_vec())
}

fn target(at: usize) -> Arg {
    Target(if at == 0 { None } else { TARGETS.lock().unwrap().get(&at).cloned() })
}

fn all<T: Copy>(items: *const T, count: u32) -> Vec<T> {
    if items.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(items, count as usize) }.to_vec() }
}

fn float(value: f32) -> Arg {
    Word(value.to_bits().into())
}

macro_rules! heard {
    ($($slot:literal $name:ident($($arg:ident: $kind:ty),* $(,)?) $said:expr;)*) => {
        $(unsafe extern "system" fn $name(this: *mut c_void $(, $arg: $kind)*) -> usize {
            note(this, stringify!($name), $said);
            0
        })*

        pub(super) static HEARD: Calls = {
            let mut calls = blank();
            $(calls[$slot] = $name as *const ();)*
            Calls(calls)
        };
    };
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Span {
    address: u64,
    size: u32,
    form: u32,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Place {
    resource: usize,
    kind: u32,
    footprint: [u32; 9],
}

const _: () = assert!(size_of::<Place>() == size_of::<D3D12_TEXTURE_COPY_LOCATION>());

fn place(at: *const Place, read: bool) -> Vec<Arg> {
    let Some(at) = (unsafe { at.as_ref() }) else { return vec![Word(0)] };
    if at.kind == D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT.0 as u32 {
        let [_, low, high, _, _, rows, _, row, _] = at.footprint.map(u64::from);
        let offset = low | high << 32;
        let memory = if read { From(at.resource, offset, row * rows) } else { Into(at.resource, offset) };
        return vec![memory, Word(at.kind.into()), Words(at.footprint[3..8].to_vec())];
    }
    vec![Resource(at.resource), Word(at.kind.into()), Word(at.footprint[1].into())]
}

fn spans(items: *const Span, count: u32) -> Vec<Arg> {
    all(items, count).into_iter().flat_map(|span| [Memory(span.address), Word(span.size.into()), Word(span.form.into())]).collect()
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Older {
    kind: u32,
    flags: u32,
    first: usize,
    second: [u32; 2],
    third: [u32; 2],
}

fn older(barrier: Older) -> Vec<Arg> {
    let Older { kind, flags, first, second, third } = barrier;
    let mut said = vec![Word(kind.into()), Word(flags.into()), Resource(first)];
    match kind {
        0 => said.push(Words(vec![second[0], second[1], third[0]])),
        1 => said.push(Resource(second[0] as usize | (second[1] as usize) << 32)),
        _ => {}
    }
    said
}

fn group(group: &D3D12_BARRIER_GROUP) -> Vec<Arg> {
    let mut said = vec![Word(group.Type.0 as u64), Word(group.NumBarriers.into())];
    unsafe {
        match group.Type {
            D3D12_BARRIER_TYPE_GLOBAL => said.push(words(group.Anonymous.pGlobalBarriers, group.NumBarriers)),
            D3D12_BARRIER_TYPE_BUFFER => {
                for barrier in all(group.Anonymous.pBufferBarriers.cast::<[u64; 5]>(), group.NumBarriers) {
                    said.push(words(&raw const barrier, 1));
                    let Some(Words(sync)) = said.pop() else { unreachable!() };
                    said.extend([Words(sync[..4].to_vec()), Resource(barrier[2] as usize), Word(barrier[3]), Word(barrier[4])]);
                }
            }
            _ => {
                for barrier in all(group.Anonymous.pTextureBarriers.cast::<[u32; 16]>(), group.NumBarriers) {
                    let resource = barrier[6] as usize | (barrier[7] as usize) << 32;
                    said.extend([Words(barrier[..6].to_vec()), Resource(resource), Words(barrier[8..15].to_vec())]);
                }
            }
        }
    }
    said
}

heard! {
    9 close() vec![];
    12 draw(vertices: u32, instances: u32, first: u32, first_instance: u32)
        [vertices, instances, first, first_instance].map(|n| Word(n.into())).to_vec();
    13 draw_indexed(indices: u32, instances: u32, first: u32, base: i32, first_instance: u32)
        [indices, instances, first, base as u32, first_instance].map(|n| Word(n.into())).to_vec();
    14 dispatch(x: u32, y: u32, z: u32) [x, y, z].map(|n| Word(n.into())).to_vec();
    15 copy_buffer(to: usize, at: u64, from: usize, first: u64, bytes: u64)
        vec![Into(to, at), From(from, first, bytes), Word(bytes)];
    16 copy_texture(to: *const Place, x: u32, y: u32, z: u32, from: *const Place, cut: *const [u32; 6])
        [place(to, false), [x, y, z].map(|n| Word(n.into())).to_vec(), place(from, true), vec![words(cut, 1)]].concat();
    17 copy_resource(to: usize, from: usize) vec![Resource(to), Resource(from)];
    19 resolve(to: usize, to_sub: u32, from: usize, from_sub: u32, format: u32)
        vec![Resource(to), Word(to_sub.into()), Resource(from), Word(from_sub.into()), Word(format.into())];
    20 topology(kind: u32) vec![Word(kind.into())];
    21 viewports(count: u32, items: *const [f32; 6]) vec![Word(count.into()), words(items, count)];
    22 scissors(count: u32, items: *const [i32; 4]) vec![Word(count.into()), words(items, count)];
    23 blend_factor(factor: *const [f32; 4]) vec![words(factor, 1)];
    24 stencil(reference: u32) vec![Word(reference.into())];
    25 pipeline(made: usize) vec![Object(made)];
    26 older_barriers(count: u32, items: *const Older) all(items, count).into_iter().flat_map(older).collect();
    28 heaps(count: u32, items: *const usize) all(items, count).into_iter().map(Object).collect();
    29 compute_root(root: usize) vec![Object(root)];
    30 graphics_root(root: usize) vec![Object(root)];
    31 compute_table(at: u32, table: u64) vec![Word(at.into()), Table(table)];
    32 graphics_table(at: u32, table: u64) vec![Word(at.into()), Table(table)];
    33 compute_word(at: u32, value: u32, offset: u32) vec![Word(at.into()), Word(value.into()), Word(offset.into())];
    34 graphics_word(at: u32, value: u32, offset: u32) vec![Word(at.into()), Word(value.into()), Word(offset.into())];
    35 compute_words(at: u32, count: u32, items: *const u32, offset: u32) vec![Word(at.into()), words(items, count), Word(offset.into())];
    36 graphics_words(at: u32, count: u32, items: *const u32, offset: u32) vec![Word(at.into()), words(items, count), Word(offset.into())];
    37 compute_block(at: u32, address: u64) vec![Word(at.into()), Memory(address)];
    38 graphics_block(at: u32, address: u64) vec![Word(at.into()), Memory(address)];
    39 compute_read(at: u32, address: u64) vec![Word(at.into()), Memory(address)];
    40 graphics_read(at: u32, address: u64) vec![Word(at.into()), Memory(address)];
    41 compute_write(at: u32, address: u64) vec![Word(at.into()), Memory(address)];
    42 graphics_write(at: u32, address: u64) vec![Word(at.into()), Memory(address)];
    43 index_buffer(view: *const Span) spans(view, 1);
    44 vertex_buffers(start: u32, count: u32, views: *const Span)
        [vec![Word(start.into()), Word(count.into())], spans(views, count)].concat();
    46 targets(count: u32, handles: *const usize, one_range: i32, depth: *const usize) {
        let first = all(handles, count.min(1));
        let handles = if one_range != 0 && count > 0 { vec![first[0]] } else { all(handles, count) };
        let depth = all(depth, 1).first().copied().unwrap_or(0);
        [vec![Word(count.into()), Word(one_range as u64)], handles.into_iter().map(target).collect(), vec![target(depth)]].concat()
    };
    47 clear_depth(view: usize, flags: u32, depth: f32, stencil: u8, count: u32, rects: *const [i32; 4])
        vec![target(view), Word(flags.into()), float(depth), Word(stencil.into()), words(rects, count)];
    48 clear_target(view: usize, colour: *const [f32; 4], count: u32, rects: *const [i32; 4])
        vec![target(view), words(colour, 1), words(rects, count)];
    51 discard(resource: usize, region: *const c_void) vec![Resource(resource), Word(u64::from(!region.is_null()))];
    52 begin_query(heap: usize, kind: u32, index: u32) vec![Query(heap, index), Word(kind.into())];
    53 end_query(heap: usize, kind: u32, index: u32) vec![Query(heap, index), Word(kind.into())];
    54 resolve_query(heap: usize, kind: u32, first: u32, count: u32, to: usize, at: u64)
        vec![Query(heap, first), Word(kind.into()), Word(count.into()), Into(to, at)];
    59 indirect(signature: usize, most: u32, records: usize, at: u64, count: usize, count_at: u64)
        vec![Object(signature), Word(most.into()), From(records, at, u64::from(most) * 12), From(count, count_at, 4)];
    62 depth_bounds(least: f32, most: f32) vec![float(least), float(most)];
    64 resolve_region(to: usize, to_sub: u32, x: u32, y: u32, from: usize, from_sub: u32, cut: *const [i32; 4], format: u32, mode: u32)
        vec![Resource(to), Words(vec![to_sub, x, y]), Resource(from), Word(from_sub.into()), words(cut, 1), Words(vec![format, mode])];
    66 write_values(count: u32, values: *const Span, modes: *const u32)
        [all(values, count).into_iter().flat_map(|v| [Landing(v.address), Word(v.size.into())]).collect(), vec![words(modes, count)]].concat();
    77 shading_rate(rate: u32, combiners: *const [u32; 2]) vec![Word(rate.into()), words(combiners, 1)];
    79 mesh(x: u32, y: u32, z: u32) [x, y, z].map(|n| Word(n.into())).to_vec();
    80 barriers(count: u32, groups: *const D3D12_BARRIER_GROUP)
        (0..count as usize).flat_map(|k| group(unsafe { &*groups.add(k) })).collect();
    81 two_stencils(front: u32, back: u32) vec![Word(front.into()), Word(back.into())];
    82 depth_bias(bias: f32, clamp: f32, slope: f32) vec![float(bias), float(clamp), float(slope)];
    83 strip_cut(value: u32) vec![Word(value.into())];
}

pub(super) fn ran(queue: *mut c_void, lists: &[*mut c_void]) {
    let kind = unsafe { ID3D12CommandQueue::from_raw_borrowed(&queue).expect("a queue").GetDesc().Type };
    if kind == D3D12_COMMAND_LIST_TYPE_COPY {
        return;
    }
    if VIEWS.get().is_none() {
        let mut made = MADE.lock().unwrap();
        let made = made.get_or_insert_default();
        return lists.iter().for_each(|list| drop(made.remove(&(*list as usize))));
    }
    let mut ran = RAN.lock().unwrap();
    for list in lists {
        ran.push(Call { name: "list", args: vec![Word(kind.0 as u64)], seen: vec![Seen::Nothing] });
        let made = MADE.lock().unwrap().get_or_insert_default().remove(&(*list as usize)).unwrap_or_default();
        let mut follow = Follow::default();
        for mut call in made {
            call.seen = call.args.iter().map(Seen::of).collect();
            let Some(work) = follow.takes(call) else { continue };
            ran.extend(follow.before(&work));
            ran.push(follow.by_place(work));
        }
    }
}

pub(super) fn taken() -> Vec<Call> {
    std::mem::take(&mut *RAN.lock().unwrap())
}

unsafe extern "system" fn target_view(_: *mut c_void, resource: *mut c_void, desc: *const [u32; 6], at: usize) {
    TARGETS.lock().unwrap().insert(at, (resource as usize, all(desc, 1).concat()));
}

unsafe extern "system" fn depth_view(_: *mut c_void, resource: *mut c_void, desc: *const [u32; 6], at: usize) {
    TARGETS.lock().unwrap().insert(at, (resource as usize, all(desc, 1).concat()));
}

unsafe extern "system" fn address(this: *mut c_void) -> u64 {
    let at = unsafe { ADDRESS.get().expect("the buffers' own call")(this) };
    if at != 0 {
        let len = unsafe { ID3D12Resource::from_raw_borrowed(&this).expect("a buffer").GetDesc().Width };
        let mut memory = MEMORY.lock().unwrap();
        let over: Vec<u64> = memory.range(..at + len).rev().take_while(|(from, (_, bytes))| **from + bytes > at).map(|(from, _)| *from).collect();
        over.iter().for_each(|from| drop(memory.remove(from)));
        memory.insert(at, (this as usize, len));
    }
    at
}

const _: () = assert!(size_of::<D3D12_RENDER_TARGET_VIEW_DESC>() == 24 && size_of::<D3D12_DEPTH_STENCIL_VIEW_DESC>() == 24);

pub(super) fn keep(slot: Of<u64>, view: Of<Written>, programs: HashMap<usize, Program>) {
    assert!(VIEWS.set((slot, view)).is_ok() && PROGRAMS.set(programs).is_ok());
    let device = &crate::host::made().expect("WARP").device;
    unsafe {
        change::<ID3D12Device_Vtbl>(device.as_raw(), |calls| {
            calls.CreateRenderTargetView = std::mem::transmute::<*const (), _>(target_view as *const ());
            calls.CreateDepthStencilView = std::mem::transmute::<*const (), _>(depth_view as *const ());
        });
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let desc = super::super::title_for_test::buffer(256);
        let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..desc };
        let mut made: Option<ID3D12Resource> = None;
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut made)
            .expect("a buffer");
        change::<ID3D12Resource_Vtbl>(made.expect("a buffer").as_raw(), |calls| {
            assert!(ADDRESS.set(calls.GetGPUVirtualAddress).is_ok());
            calls.GetGPUVirtualAddress = address;
        });
    }
}

fn held_at(address: u64) -> Option<(usize, u64)> {
    let memory = MEMORY.lock().unwrap();
    let (from, &(buffer, len)) = memory.range(..=address).next_back()?;
    (address - from < len).then_some((buffer, address - from))
}

fn shape(resource: usize) -> [u32; 14] {
    let raw = resource as *mut c_void;
    let mut desc = unsafe { ID3D12Resource::from_raw_borrowed(&raw).expect("a resource").GetDesc() };
    if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
    }
    let mut words: [u32; 14] = super::super::title_for_test::words(&desc);
    (words[1], words[13]) = (0, 0);
    words
}

fn read(buffer: usize, offset: u64, most: u64) -> Option<Vec<u32>> {
    let raw = buffer as *mut c_void;
    let resource = unsafe { ID3D12Resource::from_raw_borrowed(&raw) }?;
    let left = unsafe { resource.GetDesc() }.Width.checked_sub(offset)?;
    let mut seen: *mut c_void = std::ptr::null_mut();
    unsafe { resource.Map(0, None, Some(&raw mut seen)) }.ok()?;
    let from = unsafe { seen.cast::<u8>().add(offset as usize) }.cast::<u32>();
    (!seen.is_null()).then(|| (0..(most.min(left) / 4) as usize).map(|k| unsafe { from.add(k).read_unaligned() }).collect())
}

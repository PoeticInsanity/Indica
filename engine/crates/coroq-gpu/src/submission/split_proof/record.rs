// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex, PoisonError};

use coroq_shader::{ResourceType, RootType};

use super::reads::{Mask, Reads};
use super::tally::{Command, Key, List, Move, NONE, Read, Recorded, Span, mix};
use super::watch::{Watch, Watched};
use crate::host::FastMap;
use crate::pipeline::Shader;
use crate::pipeline::host::HostPipeline;
use crate::submission::descriptor::{View, host::buffer_range, read_record, recorded_view};

const CONSTANTS_MOST: u32 = 4096;
const CONSTANTS_LEAST: u32 = 1024;
const ROOT_CONSTANTS_MOST: u32 = 1024;
const WATCHED_MOST: u32 = 2048;
const WATCHED_IN_A_PART: usize = 16_384;
const NTH_MOST: u8 = 3;
const SPARE_MOST: usize = 24;

pub(super) mod name {
    pub(crate) const VIEW: u32 = 1 << 24;
    pub(crate) const WRITES: u32 = 2 << 24;
    pub(crate) const CONSTANTS: u32 = 3 << 24;
    pub(crate) const ENTRY: u32 = 4 << 24;
    pub(crate) const ROOT_VIEW: u32 = 5 << 24;
    pub(crate) const ROOT_WORD: u32 = 6 << 24;
    pub(crate) const FIXED: u32 = 7 << 24;
    pub(crate) const OPERAND: u32 = 8 << 24;
    pub(crate) const CLASS: u32 = 0xFF << 24;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fixed {
    Target(u32),
    Depth,
    Topology,
    Viewports,
    Scissors,
    Blend,
    Stencil,
    DepthBounds,
    ShadingRate,
    Arguments,
    Indices,
    Vertices(u32),
}

impl Fixed {
    fn name(self) -> u32 {
        name::FIXED
            | match self {
                Fixed::Target(n) => n,
                Fixed::Depth => 16,
                Fixed::Topology => 17,
                Fixed::Viewports => 18,
                Fixed::Scissors => 19,
                Fixed::Blend => 20,
                Fixed::Stencil => 21,
                Fixed::DepthBounds => 22,
                Fixed::ShadingRate => 23,
                Fixed::Arguments => 24,
                Fixed::Indices => 25,
                Fixed::Vertices(n) => 32 + n,
            }
    }
}

pub(super) fn says(read: u32) -> String {
    let at = read & !name::CLASS;
    match read & name::CLASS {
        name::VIEW => format!("the view of name {at:#x}"),
        name::WRITES => format!("the written view of name {at:#x}"),
        name::CONSTANTS => format!("the constants of name {at:#x}"),
        name::ENTRY => format!("entry {} of table {}", at & 0xFFFF, at >> 16),
        name::ROOT_VIEW => format!("root view {at}"),
        name::ROOT_WORD => format!("root constant {}+{}", at >> 16, at & 0xFFFF),
        name::OPERAND => ["the destination", "the source", "the value"][at as usize % 3].to_owned(),
        _ => match at {
            0..16 => format!("render target {at}"),
            16 => "the depth target".to_owned(),
            17 => "the topology".to_owned(),
            18 => "the viewports".to_owned(),
            19 => "the scissors".to_owned(),
            20 => "the blend factor".to_owned(),
            21 => "the stencil value".to_owned(),
            22 => "the depth bounds".to_owned(),
            23 => "the shading rate".to_owned(),
            24 => "the arguments".to_owned(),
            25 => "the index buffer".to_owned(),
            n => format!("vertex buffer {}", n - 32),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    Entry { slot: u8, entry: u32, end: u32 },
    Picked { slot: u8, offset: u32, by: u8, dword: u32, shift: u8 },
    View { slot: u8, constants: bool },
    Word { slot: u8, dword: u32 },
}

impl Wanted {
    fn same_place(&self, other: &Wanted) -> bool {
        match (*self, *other) {
            (Wanted::Entry { slot, entry, .. }, Wanted::Entry { slot: s, entry: e, .. }) => (slot, entry) == (s, e),
            _ => self == other,
        }
    }

    fn widen(&mut self, other: &Wanted) {
        if let (Wanted::Entry { end, .. }, Wanted::Entry { end: more, .. }) = (self, other) {
            *end = if *end == 0 || *more == 0 { 0 } else { (*end).max(*more) };
        }
    }

    fn words(&self) -> [u32; 4] {
        match *self {
            Wanted::Entry { slot, entry, .. } => [0, u32::from(slot), entry, 0],
            Wanted::Picked { slot, offset, by, dword, shift } => {
                [1 | u32::from(slot) << 8 | u32::from(by) << 16 | u32::from(shift) << 24, offset, dword, 0]
            }
            Wanted::View { slot, constants } => [2, u32::from(slot), u32::from(constants), 0],
            Wanted::Word { slot, dword } => [3, u32::from(slot), dword, 0],
        }
    }

    fn mask(&self, stages: &[Reads]) -> Mask {
        let mut all = Mask::default();
        for reads in stages {
            match *self {
                Wanted::Entry { slot, entry, .. } => all.merge(&reads.entry(slot, entry)),
                Wanted::View { slot, .. } => all.merge(&reads.view(slot)),
                Wanted::Picked { .. } | Wanted::Word { .. } => all.merge(&Some(Mask::every())),
            }
        }
        if all.is_none() { Mask::every() } else { all }
    }
}

pub(crate) struct Program {
    pub(crate) id: u32,
    pub(crate) wanted: Vec<Wanted>,
    pub(crate) vertices: Vec<u32>,
}

struct Known {
    hash: u64,
    says: String,
    wanted: Arc<[Wanted]>,
    shaders: Arc<[Arc<Shader>]>,
    masks: Option<Arc<[Mask]>>,
}

static PROGRAMS: Mutex<Vec<Known>> = Mutex::new(Vec::new());

fn known_program<R>(id: u32, of: impl FnOnce(&Known) -> R) -> Option<R> {
    let programs = PROGRAMS.lock().unwrap_or_else(PoisonError::into_inner);
    id.checked_sub(1).and_then(|k| programs.get(k as usize)).map(of)
}

pub(super) fn program_says(id: u32) -> String {
    known_program(id, |p| p.says.clone()).unwrap_or_default()
}

pub(super) fn program_masks(id: u32) -> Option<Arc<[Mask]>> {
    let (masks, wanted, shaders) = known_program(id, |p| (p.masks.clone(), p.wanted.clone(), p.shaders.clone()))?;
    if masks.is_some() {
        return masks;
    }
    let reads: Vec<Reads> = shaders.iter().map(|s| Reads::of(s.title_container())).collect();
    let made: Arc<[Mask]> = wanted.iter().map(|w| w.mask(&reads)).collect();
    if let Some(p) = PROGRAMS.lock().unwrap_or_else(PoisonError::into_inner).get_mut(id as usize - 1) {
        p.masks = Some(made.clone());
    }
    Some(made)
}

fn program_id(hash: u64, make: impl FnOnce() -> Known) -> u32 {
    let mut programs = PROGRAMS.lock().unwrap_or_else(PoisonError::into_inner);
    let at = programs.iter().position(|p| p.hash == hash).unwrap_or_else(|| {
        programs.push(make());
        programs.len() - 1
    });
    at as u32 + 1
}

impl Program {
    fn of(p: &HostPipeline) -> Program {
        let mut wanted: Vec<Wanted> = Vec::new();
        let mut add = |w: Wanted| match wanted.iter_mut().find(|have| have.same_place(&w)) {
            Some(have) => have.widen(&w),
            None => wanted.push(w),
        };
        let mut hash = u64::from(p.compute);
        for stage in &p.stages {
            for b in stage.shader.hash.bytes() {
                hash = mix(hash, u64::from(b));
            }
            let t = stage.translated();
            let end_of = |slot: u8, dword: u32| {
                t.host.constant_reads.iter().find(|r| (r.0, r.1) == (slot, dword)).map_or(0, |r| if r.3 == 0 { r.2 } else { 0 })
            };
            for u in &t.used {
                match (u.root, u.kind) {
                    (RootType::Table, kind) => {
                        let end = if kind == ResourceType::Cbv { end_of(u.slot, u.table_offset_dwords) } else { 0 };
                        add(Wanted::Entry { slot: u.slot, entry: u.table_offset_dwords / 8, end });
                    }
                    (RootType::Descriptor, kind) => add(Wanted::View { slot: u.slot, constants: kind == ResourceType::Cbv }),
                    _ => {}
                }
            }
            for i in &t.host.root_indexed_views {
                add(Wanted::Picked { slot: i.table_slot, offset: i.byte_offset, by: i.constant_slot, dword: i.constant_dword, shift: i.shift });
            }
            for u in t.host.user_data.iter().filter(|u| u.root == RootType::Constants) {
                add(Wanted::Word { slot: u.slot, dword: u.dword });
            }
        }
        for w in wanted.iter().flat_map(Wanted::words) {
            hash = mix(hash, u64::from(w));
        }
        let id = program_id(hash, || {
            let stages = p.stages.iter().map(|s| format!("{} {}", s.shader.stage, s.shader.hash.get(..8).unwrap_or(&s.shader.hash)));
            Known {
                hash,
                says: stages.collect::<Vec<_>>().join(", "),
                wanted: wanted.clone().into(),
                shaders: p.stages.iter().map(|s| s.shader.clone()).collect(),
                masks: None,
            }
        });
        let mut vertices: Vec<u32> = p.inputs.iter().map(|i| i.slot).collect();
        vertices.sort_unstable();
        vertices.dedup();
        Program { id, wanted, vertices }
    }
}

#[derive(Clone, Copy)]
enum Found {
    Nothing,
    Constants(u64, u32),
    Buffer { value: u64, address: u64, len: u32 },
    Other { value: u64, owner: usize },
}

impl Found {
    fn of(view: Option<View>) -> Found {
        const BUFFER: u32 = 1;
        let all = |start: u64, words: &[u32]| words.iter().fold(mix(0x51, start), |h, &w| mix(h, u64::from(w)));
        match view {
            None => Found::Nothing,
            Some(View::Constant(address, size)) => {
                if address == 0 { Found::Nothing } else { Found::Constants(address, size) }
            }
            Some(View::Shader(resource, desc)) => {
                let value = all(resource as u64, desc.as_ref().map_or(&[][..], |d| &d[..]));
                let bytes = desc.filter(|d| d[1] == BUFFER).and_then(|d| {
                    let (address, width) = crate::textures::resource::buffer_bytes(resource as crate::device::object::This)?;
                    let stride = u64::from(if d[7] == 0 { 4 } else { d[7] });
                    let from = (u64::from(d[5]) << 32 | u64::from(d[4])).saturating_mul(stride);
                    let len = u64::from(d[6]).saturating_mul(stride).min(width.saturating_sub(from)).min(u64::from(WATCHED_MOST));
                    (len >= 4).then_some((address as u64 + from, len as u32))
                });
                match bytes {
                    Some((address, len)) => Found::Buffer { value, address, len },
                    None => Found::Other { value, owner: resource },
                }
            }
            Some(View::Unordered(resource, counter, desc)) => {
                let value = all(mix(resource as u64, counter as u64), desc.as_ref().map_or(&[][..], |d| &d[..]));
                Found::Other { value, owner: resource }
            }
            Some(View::Sampler(words)) => Found::Other { value: all(1, &words), owner: 0 },
            Some(View::ConsoleSampler(words)) => Found::Other { value: all(2, &words), owner: 0 },
            Some(view @ View::Placed(unordered, resource, desc)) => match buffer_range(&view) {
                Some((address, len)) if !unordered => {
                    if address == 0 { Found::Nothing } else { Found::Constants(address, len.min(u64::from(u32::MAX)) as u32) }
                }
                _ => Found::Other { value: mix(all(u64::from(unordered), &resource), all(3, &desc)), owner: 0 },
            },
        }
    }
}

#[derive(Default)]
pub(crate) struct Recorder {
    made: Box<Recorded>,
    watched: Vec<Watched>,
    watching: FastMap<(u64, u32, bool), u32>,
    views: FastMap<[u32; 3], Found>,
    nths: FastMap<(u32, u32, u8), u8>,
    programs: FastMap<(usize, usize), Arc<Program>>,
    from: u32,
}

static SPARE: Mutex<Vec<Box<Recorded>>> = Mutex::new(Vec::new());

pub(super) fn give_back(all: impl Iterator<Item = Box<Recorded>>) {
    let mut spare = SPARE.lock().unwrap_or_else(PoisonError::into_inner);
    for mut recorded in all {
        if spare.len() < SPARE_MOST {
            recorded.commands.clear();
            recorded.reads.clear();
            recorded.words.clear();
            recorded.lists.clear();
            recorded.moves.clear();
            recorded.before.clear();
            recorded.late.clear();
            recorded.unwatched = 0;
            spare.push(recorded);
        }
    }
}

impl Recorder {
    pub(super) fn take(&mut self, watch: &Watch) -> Box<Recorded> {
        self.watching.clear();
        self.views.clear();
        self.nths.clear();
        self.from = 0;
        watch.fill(std::mem::take(&mut self.watched), std::mem::take(&mut self.made.words), self.made.lists.len());
        let next = SPARE.lock().unwrap_or_else(PoisonError::into_inner).pop().unwrap_or_default();
        std::mem::replace(&mut self.made, next)
    }

    pub(crate) fn program(&mut self, pipeline: usize, p: &HostPipeline) -> Arc<Program> {
        let key = (pipeline, std::ptr::from_ref(p) as usize);
        self.programs.entry(key).or_insert_with(|| Arc::new(Program::of(p))).clone()
    }

    pub(super) fn moves(&mut self) -> &mut Vec<Move> {
        &mut self.made.moves
    }

    pub(super) fn lists(&self) -> usize {
        self.made.lists.len()
    }

    pub(super) fn list_begins(&mut self) {
        let made = &mut *self.made;
        made.lists.push(List { commands: made.commands.len() as u32, moves: made.moves.len() as u32 });
    }

    fn begin(&mut self) {
        self.from = self.made.reads.len() as u32;
    }

    pub(crate) fn command(&mut self, kind: u8, call: u32, program: u32) {
        let nth = self.nths.entry((call, program, kind)).or_insert(0);
        let key = Key { call, program, kind, nth: *nth };
        *nth = (*nth + 1).min(NTH_MOST);
        let made = &mut *self.made;
        let reads = Span { at: self.from, len: made.reads.len() as u32 - self.from };
        made.commands.push(Command { key, reads, moves: made.moves.len() as u32 });
        self.begin();
    }

    pub(super) fn plain(&mut self, call: u32, kind: u8, reads: &[(usize, u64)]) {
        self.begin();
        for (k, &(owner, value)) in reads.iter().enumerate() {
            self.made.reads.push(Read { owner, ..Read::plain(name::OPERAND | k as u32, value) });
        }
        self.command(kind, call, 0);
    }

    pub(crate) fn fixed(&mut self, what: Fixed, value: u64, owner: usize) {
        self.made.reads.push(Read { owner, ..Read::plain(what.name(), value) });
    }

    pub(crate) fn missing(&mut self, name: u32) {
        self.made.reads.push(Read::plain(name, 0));
    }

    pub(crate) fn word(&mut self, slot: u8, dword: u32, value: Option<u32>) {
        let name = name::ROOT_WORD | u32::from(slot) << 16 | dword & 0xFFFF;
        self.made.reads.push(Read::plain(name, value.map_or(0, |v| 1 << 32 | u64::from(v))));
    }

    pub(crate) fn root_view(&mut self, slot: u8, address: u64, size: u64, constants: bool) {
        let name = name::ROOT_VIEW | u32::from(slot);
        if constants && address != 0 {
            let len = if size == 0 { 256 } else { size.min(u64::from(ROOT_CONSTANTS_MOST)) as u32 };
            self.constants(name, address, len);
        } else {
            self.made.reads.push(Read::plain(name, address));
        }
    }

    pub(crate) fn entry(&mut self, names: &[(u32, u32)], slot: u8, table: u64, entry: u32, end: u32) {
        let named = names.iter().find(|n| n.0 == entry);
        let name = named.map_or(name::ENTRY | u32::from(slot) << 16 | entry & 0xFFFF, |n| n.1);
        let at = table.wrapping_add(u64::from(entry) * 32);
        if table == 0 || named.is_none() && !crate::host::read_title(at as *const u8, &mut [0; 32]) {
            return self.missing(name);
        }
        let record = read_record::<8>(at);
        let found = *self.views.entry([record[0], record[1], record[2]]).or_insert_with(|| Found::of(recorded_view(&record)));
        match found {
            Found::Nothing => self.missing(name),
            Found::Constants(address, size) => self.constants(name, address, constants_len(size, end)),
            Found::Buffer { value, address, len } => {
                let watched = self.watch(address, len, false).0;
                self.made.reads.push(Read { watched, ..Read::plain(name, value) });
            }
            Found::Other { value, owner } => self.made.reads.push(Read { owner, ..Read::plain(name, value) }),
        }
    }

    fn constants(&mut self, name: u32, address: u64, len: u32) {
        let (watched, words) = self.watch(address, len, true);
        self.made.reads.push(Read { words, watched, ..Read::plain(name, 1) });
    }

    fn watch(&mut self, address: u64, len: u32, copied: bool) -> (u32, Span) {
        if let Some(&at) = self.watching.get(&(address, len, copied)) {
            return (at, self.watched[at as usize].copy.unwrap_or_default());
        }
        if self.watched.len() >= WATCHED_IN_A_PART {
            self.made.unwatched += 1;
            return (NONE, Span::default());
        }
        let copy = copied.then(|| {
            let at = self.made.words.len();
            self.made.words.resize(at + (len / 4) as usize, 0);
            Span { at: at as u32, len: len / 4 }
        });
        let at = self.watched.len() as u32;
        self.watched.push(Watched::new(self.lists().saturating_sub(1), address, len, copy));
        self.watching.insert((address, len, copied), at);
        (at, copy.unwrap_or_default())
    }
}

fn constants_len(size: u32, end: u32) -> u32 {
    let read = if end == 0 { CONSTANTS_MOST } else { end.next_multiple_of(4).max(CONSTANTS_LEAST) };
    size.min(read).min(CONSTANTS_MOST)
}

pub(crate) fn table_names(described: crate::submission::tablefill::Described, out: &mut Vec<(u32, u32)>) {
    use crate::submission::tablefill::{CBV, UAV};
    out.clear();
    crate::submission::tablefill::names(described, |entry, class, at| {
        let class = match class {
            UAV => name::WRITES,
            CBV => name::CONSTANTS,
            _ => name::VIEW,
        };
        out.push((entry, class | at));
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::tally::Late;
    use super::*;

    fn ended(r: &mut Recorder, watch: &Watch) -> Box<Recorded> {
        let mut made = r.take(watch);
        watch.settle(&mut made);
        made
    }

    #[test]
    fn an_entry_read_by_two_stages_is_read_as_far_as_the_longer() {
        let entry = |end| Wanted::Entry { slot: 1, entry: 4, end };
        let mut a = entry(64);
        assert!(a.same_place(&entry(128)) && !a.same_place(&Wanted::Entry { slot: 2, entry: 4, end: 64 }));
        a.widen(&entry(128));
        assert_eq!(a, entry(128));
        a.widen(&entry(0));
        assert_eq!(a, entry(0), "read at places the program computes: all of it");
        a.widen(&entry(16));
        assert_eq!(a, entry(0));
        assert_eq!([(256, 64), (4096, 64), (4096, 2050), (65536, 0)].map(|(size, end)| constants_len(size, end)), [256, 1024, 2052, 4096]);
    }

    #[test]
    fn a_command_keeps_what_it_read_and_which_of_its_kind_it_was() {
        let mut r = Recorder::default();
        r.list_begins();
        r.plain(0x200, 5, &[(7, 70), (8, 80)]);
        r.moves().push(Move { texture: 7, shape: [1; 3], sub: [0; 6], from: 1, to: 2 });
        r.list_begins();
        assert_eq!(r.lists(), 2);
        for _ in 0..6 {
            r.fixed(Fixed::Topology, 4, 0);
            r.command(0, 0x210, 3);
        }
        let made = ended(&mut r, &Watch::default());
        assert_eq!(made.lists, [List { commands: 0, moves: 0 }, List { commands: 1, moves: 1 }]);
        assert_eq!(r.lists(), 0);
        assert_eq!(made.commands[0].key, Key { call: 0x200, program: 0, kind: 5, nth: 0 });
        assert_eq!((made.commands[0].reads, made.commands[0].moves), (Span { at: 0, len: 2 }, 0));
        assert_eq!((made.commands[1].reads, made.commands[1].moves), (Span { at: 2, len: 1 }, 1));
        let nths: Vec<u8> = made.commands[1..].iter().map(|c| c.key.nth).collect();
        assert_eq!(nths, [0, 1, 2, 3, 3, 3]);
        assert_eq!(made.reads[1], Read { owner: 8, ..Read::plain(name::OPERAND | 1, 80) });
        r.plain(0x200, 5, &[]);
        assert_eq!(ended(&mut r, &Watch::default()).commands[0].key.nth, 0, "each part counts again");
    }

    #[test]
    fn constants_are_copied_as_the_card_will_read_them() {
        let mut memory = [1u32, 2, 3, 4];
        let mut r = Recorder::default();
        let write = |at: usize, value: u32, memory: &mut [u32; 4]| unsafe { (&raw mut memory[at]).write_volatile(value) };
        r.root_view(2, memory.as_ptr() as u64, 16, true);
        write(1, 9, &mut memory);
        r.root_view(2, memory.as_ptr() as u64, 16, true);
        r.root_view(3, 0, 0, true);
        r.command(0, 0x210, 3);
        let watch = Watch::default();
        let mut made = r.take(&watch);
        write(2, 7, &mut memory);
        watch.handed(0, Vec::new());
        write(3, 5, &mut memory);
        watch.settle_within(&mut made, Duration::MAX);
        assert_eq!(made.words, [1, 9, 7, 4], "with all that was written until they were handed over");
        assert_eq!(made.reads[0].words, Span { at: 0, len: 4 });
        assert_eq!(made.reads[1], made.reads[0]);
        assert_eq!(made.reads[2], Read::plain(name::ROOT_VIEW | 3, 0), "a view of nothing is missing");
        assert_eq!(made.late, [Late::Words([1 << 3].into())]);
    }

    #[test]
    fn an_entry_outside_the_memory_of_the_title_is_missing_and_never_read() {
        let mut r = Recorder::default();
        let mut has = |names: &[(u32, u32)], table: u64, entry: u32| {
            r.entry(names, 3, table, entry, 0);
            *r.made.reads.last().unwrap()
        };
        let unnamed = |entry: u32| Read::plain(name::ENTRY | 3 << 16 | entry & 0xFFFF, 0);
        assert_eq!(has(&[], 0x40, 5), unnamed(5));
        assert_eq!(has(&[(4, name::VIEW | 9)], 0x40, 5), unnamed(5));
        assert_eq!(has(&[], u64::MAX - 32, 7), unnamed(7));
        assert_eq!(has(&[(5, name::VIEW | 9)], 0, 5), Read::plain(name::VIEW | 9, 0), "no table is set");
        let records = [[0u32; 8]; 2];
        assert_eq!(has(&[], records.as_ptr() as u64, 1), unnamed(1), "a place that holds no view");
    }

    #[test]
    fn a_buffer_placed_in_memory_is_compared_by_what_it_holds() {
        let memory = [7u32; 32];
        let address = memory.as_ptr() as u64;
        let (mut resource, mut desc) = ([0u32; 14], [0u32; 16]);
        resource[0] = 1;
        (desc[1], desc[4], desc[6], desc[7]) = (1, 2, 3, 16);
        (desc[10], desc[11]) = (address as u32, (address >> 32) as u32);
        let found = |unordered, resource| Found::of(Some(View::Placed(unordered, resource, desc)));
        assert!(matches!(found(false, resource), Found::Constants(at, 48) if at == address + 32));
        assert!(matches!(found(true, resource), Found::Other { owner: 0, .. }));
        resource[0] = 3;
        assert!(matches!(found(false, resource), Found::Other { owner: 0, .. }), "a texture keeps its place");
    }

    #[test]
    fn a_name_is_said_in_words() {
        assert_eq!(says(name::CONSTANTS | 0x2A), "the constants of name 0x2a");
        assert_eq!(says(name::ENTRY | 3 << 16 | 5), "entry 5 of table 3");
        assert_eq!(says(name::ROOT_WORD | 2 << 16 | 7), "root constant 2+7");
        assert_eq!(says(Fixed::Target(1).name()), "render target 1");
        assert_eq!(says(Fixed::Arguments.name()), "the arguments");
        assert_eq!(says(Fixed::Vertices(2).name()), "vertex buffer 2");
        assert_eq!(says(name::OPERAND | 1), "the source");
    }
}

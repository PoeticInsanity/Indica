// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use super::super::Hook;
use super::super::event::{Event, WORDS};
use super::super::methods::{self, EXECUTE, EXECUTE_X, IN_WORDS, Method, RESET, RESET_X, ROOMS};
use super::super::record::landed;
use crate::device::object::{FENCE, LIST, PIPELINE, QUEUE};
use crate::submission::descriptor::recorded::uncarried;

pub(super) const NONE: u32 = u32::MAX;

#[derive(Clone, Copy)]
pub(super) enum Do {
    Call(&'static Method),
    Hook(Hook),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Word(u8),
    Bytes(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fix {
    place: Place,
    pub(super) slot: u32,
    add: u32,
}

pub(super) struct Step {
    pub(super) order: u64,
    pub(super) thread: u16,
    pub(super) what: Do,
    pub(super) answer: u64,
    pub(super) words: [u64; WORDS],
    pub(super) made: u32,
    fixes: Range<u32>,
    rooms: Range<u32>,
    bytes: Range<usize>,
}

pub(super) struct Object {
    pub(super) address: u64,
    pub(super) table: usize,
    made: usize,
    gone: usize,
    pub(super) live: u64,
}

pub(super) struct Seen {
    pub(super) order: u64,
    pub(super) thread: u16,
    pub(super) at: usize,
    pub(super) landing: bool,
    pub(super) bytes: Vec<u8>,
}

pub(super) struct Program {
    pub(super) steps: Vec<Step>,
    pub(super) seen: Arc<Vec<Seen>>,
    pub(super) objects: Vec<Object>,
    fixes: Vec<Fix>,
    rooms: Vec<[u64; 2]>,
    bytes: Vec<u64>,
    skies: Vec<(usize, f32)>,
    photographed: usize,
    live: HashMap<u64, u32>,
}

const UNITS: usize = 2;
const FENCE_BYTES: u64 = 64;
const FIRST_ADDRESSED: usize = 69;
const LAST_ADDRESSED: usize = 72;

struct Builder {
    program: Program,
    current: BTreeMap<u64, u32>,
}

impl Builder {
    fn put(&mut self, bytes: &[u8]) -> usize {
        let at = self.program.bytes.len();
        let units = bytes.len().div_ceil(8).next_multiple_of(UNITS).max(UNITS);
        self.program.bytes.resize(at + units, 0);
        let to = unsafe { self.program.bytes.as_mut_ptr().add(at) };
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast::<u8>(), bytes.len()) };
        to as usize
    }

    fn step(&mut self, event: Event) {
        let mut words = [0; WORDS];
        words[..event.words.len()].copy_from_slice(&event.words);
        let start = |n: usize| n as u32;
        let (fixes, rooms) = (start(self.program.fixes.len()), start(self.program.rooms.len()));
        let mut step = Step {
            order: event.order,
            thread: event.thread,
            what: Do::Hook(Hook::ObjectGone),
            answer: event.answer,
            words,
            made: NONE,
            fixes: fixes..fixes,
            rooms: rooms..rooms,
            bytes: 0..0,
        };
        let n = self.program.steps.len();
        if let Some(hook) = Hook::of(event.id) {
            step.what = Do::Hook(hook);
            if let Some(blob) = event.blobs.first() {
                let at = self.put(&blob.bytes);
                step.bytes = at..at + blob.bytes.len();
            }
            if hook == Hook::SkyShare {
                self.program.skies.push((n, f32::from_bits(words[0] as u32)));
            }
            if on_a_list(hook) {
                let slot = self.current.get(&words[0]).copied().unwrap_or(NONE);
                self.program.fixes.push(Fix { place: Place::Word(0), slot, add: 0 });
                step.fixes.end = self.program.fixes.len() as u32;
            }
            if hook == Hook::ObjectGone
                && let Some(slot) = self.current.remove(&words[0])
            {
                self.program.objects[slot as usize].gone = n;
                step.made = slot;
            }
            self.program.steps.push(step);
            return;
        }
        let Some(method) = methods::of(event.id) else { return };
        step.what = Do::Call(method);
        let places: Vec<usize> = event.blobs.iter().map(|blob| if blob.owner == ROOMS { 0 } else { self.put(&blob.bytes) }).collect();
        for (blob, &at) in event.blobs.iter().zip(&places) {
            match blob.owner {
                ROOMS => self.program.rooms.extend(super::words(&blob.bytes).as_chunks::<2>().0),
                IN_WORDS => step.words[blob.offset as usize] = at as u64,
                owner => unsafe { ((places[usize::from(owner)] + blob.offset as usize) as *mut u64).write_unaligned(at as u64) },
            }
        }
        for (owner, offset) in methods::objects(method, &event.words, &event.blobs) {
            let (address, place) = if owner == IN_WORDS {
                (event.words[offset as usize], Place::Word(offset as u8))
            } else {
                let at = places[usize::from(owner)] + offset as usize;
                (unsafe { (at as *const u64).read_unaligned() }, Place::Bytes(at))
            };
            let slot = self.current.get(&address).copied().unwrap_or(NONE);
            self.program.fixes.push(Fix { place, slot, add: 0 });
        }
        if method.table == LIST
            && (FIRST_ADDRESSED..=LAST_ADDRESSED).contains(&method.slot)
            && let Some((&at, &slot)) = self.current.range(..=words[1]).next_back()
            && self.program.objects[slot as usize].table == FENCE
            && words[1] - at < FENCE_BYTES
        {
            self.program.fixes.push(Fix { place: Place::Word(1), slot, add: (words[1] - at) as u32 });
        }
        step.fixes.end = self.program.fixes.len() as u32;
        step.rooms.end = self.program.rooms.len() as u32;
        if let Some((at, table)) = method.made() {
            let address = words[at];
            if address == 0 {
                return;
            }
            let slot = self.program.objects.len() as u32;
            self.program.objects.push(Object { address, table, made: n, gone: usize::MAX, live: 0 });
            self.current.insert(address, slot);
            step.made = slot;
        }
        self.program.steps.push(step);
    }
}

fn on_a_list(hook: Hook) -> bool {
    matches!(hook, Hook::StructuresBuilt | Hook::StructureCopied)
}

const READY: u16 = Hook::TextureReady as u16;
const SEEN: u16 = Hook::Seen as u16;

fn seen_since(photographed: u64, events: Vec<Event>) -> Vec<Seen> {
    let since = events.into_iter().filter(|event| event.order > photographed);
    let seen = since.filter_map(|Event { order, thread, words, mut blobs, .. }| {
        let [at, landing] = words[..] else { return None };
        Some(Seen { order, thread, at: at as usize, landing: landing != 0, bytes: blobs.pop()?.bytes })
    });
    let mut seen: Vec<Seen> = seen.collect();
    seen.sort_unstable_by_key(|seen| seen.order);
    seen
}

fn ready_before_the_call(events: &mut [Event]) {
    let mut calls: HashMap<u16, u64> = HashMap::new();
    for event in events.iter_mut().rev() {
        if event.id == READY {
            let call = calls.get(&event.thread).copied().unwrap_or(event.order);
            event.order = event.order.min(call);
        } else if methods::of(event.id).is_some() {
            calls.insert(event.thread, event.order);
        }
    }
}

fn without_the_codes_never_named(events: &mut [Event]) {
    let makes = |event: &Event| methods::of(event.id)?.made().filter(|&(_, table)| table == PIPELINE).map(|(at, _)| event.words[at]);
    let mut named = HashSet::new();
    for event in events.iter().filter(|event| makes(event).is_none()) {
        let Some(method) = methods::of(event.id) else { continue };
        named.extend(methods::objects(method, &event.words, &event.blobs).into_iter().map(|(owner, offset)| match owner {
            IN_WORDS => event.words[offset as usize],
            owner => methods::word(&event.blobs[usize::from(owner)].bytes, offset as usize),
        }));
    }
    for event in events {
        if makes(event).is_some_and(|pipeline| !named.contains(&pipeline)) {
            event.blobs = Vec::new();
        }
    }
}

pub(super) fn read_by_any_process(mut events: Vec<Event>) -> Vec<Event> {
    let seen = events.iter_mut().filter(|event| event.id == SEEN);
    seen.flat_map(|event| &mut event.blobs).for_each(|blob| uncarried(&mut blob.bytes));
    events
}

impl Program {
    pub(super) fn new(events: Vec<Event>, photographed: u64) -> Program {
        let (seen, mut events): (Vec<Event>, Vec<Event>) = events.into_iter().partition(|event| event.id == SEEN);
        without_the_codes_never_named(&mut events);
        ready_before_the_call(&mut events);
        events.sort_unstable_by_key(|event| (event.order, event.id != READY));
        let units = |event: &Event| -> usize {
            event.blobs.iter().map(|blob| blob.bytes.len().div_ceil(8).next_multiple_of(UNITS).max(UNITS)).sum()
        };
        let program = Program {
            steps: Vec::with_capacity(events.len()),
            seen: Arc::new(seen_since(photographed, seen)),
            objects: Vec::new(),
            fixes: Vec::new(),
            rooms: Vec::new(),
            bytes: Vec::with_capacity(events.iter().map(units).sum()),
            skies: Vec::new(),
            photographed: 0,
            live: HashMap::new(),
        };
        let mut builder = Builder { program, current: BTreeMap::new() };
        for event in events {
            builder.step(event);
        }
        let mut program = builder.program;
        program.photographed = program.at(photographed);
        program
    }

    pub(super) fn at(&self, order: u64) -> usize {
        self.steps.partition_point(|step| step.order <= order)
    }

    pub(super) fn is_photographed(&self, n: usize) -> bool {
        n < self.photographed
    }

    pub(super) fn seen_at(&self, order: u64) -> usize {
        self.seen.partition_point(|seen| seen.order <= order)
    }

    pub(super) fn sky_from(&self, n: usize) -> Option<f32> {
        self.skies.get(self.skies.partition_point(|sky| sky.0 < n)).map(|sky| sky.1)
    }

    pub(super) fn fixes_of(&self, n: usize) -> &[Fix] {
        let range = &self.steps[n].fixes;
        &self.fixes[range.start as usize..range.end as usize]
    }

    pub(super) fn named_again(&self, n: usize) -> Option<[u64; WORDS]> {
        let mut words = self.steps[n].words;
        for fix in self.fixes_of(n) {
            let live = self.objects.get(fix.slot as usize).map(|object| object.live).filter(|&live| live != 0)?;
            match fix.place {
                Place::Word(at) => words[usize::from(at)] = live + u64::from(fix.add),
                Place::Bytes(at) => unsafe { (at as *mut u64).write_unaligned(live) },
            }
        }
        Some(words)
    }

    pub(super) fn rooms_of(&self, n: usize) -> impl Iterator<Item = [u64; 2]> + '_ {
        let range = self.steps[n].rooms.clone();
        self.rooms[range.start as usize..range.end as usize].iter().copied()
    }

    pub(super) fn rooms_held(&self) -> impl Iterator<Item = [u64; 2]> + '_ {
        let held = self.objects.iter().filter(|object| object.gone >= self.photographed);
        held.flat_map(|object| self.rooms_of(object.made))
    }

    pub(super) fn bytes_of(&self, n: usize) -> (*const u8, usize) {
        let range = self.steps[n].bytes.clone();
        (range.start as *const u8, range.len())
    }

    pub(super) fn landings(&self, steps: Range<usize>) -> impl Iterator<Item = (u64, impl Iterator<Item = (usize, &[u8])>)> {
        let landings = self.steps[steps].iter().filter(|step| matches!(step.what, Do::Hook(Hook::Landed)));
        landings.map(|step| {
            let bytes = unsafe { std::slice::from_raw_parts(step.bytes.start as *const u8, step.bytes.len()) };
            let [at, _, replaced, written, ..] = step.words;
            (step.order, landed(at, written, bytes.get(replaced as usize..).unwrap_or_default()))
        })
    }

    fn stood(&self, object: &Object) -> bool {
        object.made < self.photographed && object.gone >= self.photographed
    }

    pub(super) fn live_at(&self, address: u64) -> Option<u64> {
        self.live.get(&address).map(|&slot| self.objects[slot as usize].live)
    }

    pub(super) fn lives(&mut self, n: usize, live: u64) {
        let slot = self.steps[n].made;
        let object = &mut self.objects[slot as usize];
        object.live = live;
        self.live.insert(object.address, slot);
    }

    pub(super) fn is_gone(&self, n: usize) -> bool {
        self.objects.get(self.steps[n].made as usize).is_some_and(|object| object.live == 0)
    }

    pub(super) fn made_at(&self, n: usize) -> u64 {
        self.objects.get(self.steps[n].made as usize).map_or(0, |object| object.address)
    }

    pub(super) fn made_since(&mut self, start: usize) -> Vec<u64> {
        let made = self.objects.iter_mut().filter(|object| object.made >= start && object.live != 0);
        made.map(|object| std::mem::take(&mut object.live)).collect()
    }

    pub(super) fn taken(&mut self, slots: &BTreeSet<u32>) -> Vec<u64> {
        let live = slots.iter().map(|&slot| std::mem::take(&mut self.objects[slot as usize].live));
        live.filter(|&live| live != 0).collect()
    }

    pub(super) fn relived(&mut self) {
        let living = self.objects.iter().enumerate().filter(|(_, object)| object.live != 0);
        self.live = living.map(|(slot, object)| (object.address, slot as u32)).collect();
    }

    pub(super) fn live_list(&self, n: usize) -> Option<u64> {
        let fix = self.fixes_of(n).first()?;
        self.objects.get(fix.slot as usize).map(|object| object.live).filter(|&live| live != 0)
    }

    pub(super) fn list(&self, n: usize) -> Option<u32> {
        let made = self.steps[n].made;
        self.list_of(n).map(|(slot, _)| slot).or_else(|| self.objects.get(made as usize).filter(|object| object.table == LIST).map(|_| made))
    }

    pub(super) fn gone(&mut self, n: usize) -> Option<u64> {
        let slot = self.steps[n].made;
        let object = self.objects.get_mut(slot as usize)?;
        if self.live.get(&object.address) == Some(&slot) {
            self.live.remove(&object.address);
        }
        Some(std::mem::take(&mut object.live)).filter(|&live| live != 0)
    }

    pub(super) fn named(&self, table: usize) -> impl Iterator<Item = [u64; 2]> {
        self.objects.iter().filter(move |object| object.table == table && object.live != 0).map(|object| [object.address, object.live])
    }

    pub(super) fn live_of(&self, table: usize) -> Vec<u64> {
        self.named(table).map(|[_, live]| live).collect()
    }

    fn named_from(&self, start: usize) -> BTreeSet<u32> {
        self.steps[start..].iter().flat_map(|step| &self.fixes[step.fixes.start as usize..step.fixes.end as usize]).map(|fix| fix.slot).collect()
    }

    pub(super) fn needed(&self, start: usize, played_from: usize) -> Vec<usize> {
        let mut needed = BTreeSet::new();
        let named = self.named_from(played_from);
        let wanted = |(slot, object): &(usize, &Object)| {
            self.stood(object) && (object.table != PIPELINE || named.contains(&(*slot as u32)))
        };
        let mut asked: Vec<usize> = self.objects.iter().enumerate().filter(wanted).map(|(_, object)| object.made).collect();
        while let Some(n) = asked.pop() {
            if needed.insert(n) {
                let of = self.fixes_of(n).iter().filter(|fix| fix.slot != NONE);
                asked.extend(of.map(|fix| self.objects[fix.slot as usize].made));
            }
        }
        let hooks = (0..start).filter(|&n| matches!(self.steps[n].what, Do::Hook(Hook::Reserved)));
        needed.extend(hooks);
        needed.into_iter().collect()
    }

    fn list_of(&self, n: usize) -> Option<(u32, &'static Method)> {
        let Do::Call(method) = self.steps[n].what else { return None };
        (method.table == LIST).then(|| self.fixes_of(n).first().map(|fix| (fix.slot, method)))?
    }

    pub(super) fn never_reset(&self, begun: &[usize], start: usize) -> BTreeSet<u32> {
        let mut first: BTreeMap<u32, bool> = BTreeMap::new();
        for n in begun.iter().copied().chain(start..self.steps.len()) {
            if let Some((slot, method)) = self.list_of(n) {
                first.entry(slot).or_insert(matches!(method.slot, RESET | RESET_X));
            }
        }
        first.into_iter().filter(|&(slot, reset)| !reset && slot != NONE).map(|(slot, _)| slot).collect()
    }

    pub(super) fn begun(&self, start: usize) -> Vec<usize> {
        let mut opened: BTreeMap<u32, usize> = BTreeMap::new();
        let mut wanted: BTreeMap<u32, usize> = BTreeMap::new();
        for (n, step) in self.steps.iter().enumerate() {
            let Do::Call(method) = step.what else { continue };
            if step.made != NONE && self.objects[step.made as usize].table == LIST {
                opened.insert(step.made, n);
            }
            match (method.table, method.slot) {
                (LIST, RESET | RESET_X) => {
                    if let Some((slot, _)) = self.list_of(n) {
                        opened.insert(slot, n);
                    }
                }
                (QUEUE, EXECUTE | EXECUTE_X) if n >= start => {
                    for fix in self.fixes_of(n) {
                        if fix.place != Place::Word(0)
                            && let Some(&at) = opened.get(&fix.slot)
                            && at < start
                        {
                            wanted.entry(fix.slot).or_insert(at);
                        }
                    }
                }
                _ => {}
            }
        }
        let first = wanted.values().copied().min().unwrap_or(start);
        let sent_later = |slot: u32, n: usize| wanted.get(&slot).is_some_and(|&at| n >= at);
        (first..start)
            .filter(|&n| match self.steps[n].what {
                Do::Hook(hook) if on_a_list(hook) => self.fixes_of(n).iter().any(|fix| sent_later(fix.slot, n)),
                Do::Hook(hook) => {
                    matches!(hook, Hook::TableFilled | Hook::RootLearned | Hook::Phase | Hook::Skinning | Hook::SkyShare)
                }
                Do::Call(_) => self.list_of(n).is_some_and(|(slot, _)| self.steps[n].made == NONE && sent_later(slot, n)),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::event::Blob;
    use super::*;

    #[test]
    fn the_code_of_a_pipeline_that_no_call_names_is_not_kept() {
        const CODE: usize = 4096;
        let event = |order, id, words: &[u64], blobs| Event { order, thread: 1, id, answer: 0, words: words.to_vec(), blobs };
        let made = |order, pipeline, code| {
            let blob = Blob { owner: IN_WORDS, offset: 1, bytes: vec![code; CODE] };
            event(order, 11, &[0x10, 0, 0, pipeline], vec![blob])
        };
        let set = event(3, (LIST << 8 | 25) as u16, &[0x20, 0xb00], Vec::new());
        let program = Program::new(vec![made(1, 0xa00, 1), made(2, 0xb00, 2), set], 5);
        assert_eq!(program.steps.iter().map(|step| step.made).collect::<Vec<_>>(), [0, 1, NONE]);
        assert_eq!(program.bytes, vec![0x0202_0202_0202_0202; CODE / 8]);
        assert_eq!(program.steps[1].words[1], program.bytes.as_ptr() as u64);
        assert_eq!(program.fixes_of(2).last().map(|fix| fix.slot), Some(1));
        assert_eq!(program.needed(2, 2), [1]);
    }
}

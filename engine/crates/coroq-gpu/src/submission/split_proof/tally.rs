// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::OnceCell;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use super::reads::Mask;
use super::record::name;
use crate::host::FastMap;
use crate::textures::resource::{Layouts, made_side};

pub(super) const NONE: u32 = u32::MAX;
const NOT_MOVED: u32 = u32::MAX - 1;
const SEVERAL: u64 = u64::MAX;
const KEYS_MOST: usize = 8_000;
const FEW: usize = 4;
const RARE: usize = 8;
const SURE_BITS: f64 = 20.0;
const LIKELY_BITS: f64 = 6.0;

pub(crate) fn mix(hash: u64, value: u64) -> u64 {
    ((hash ^ value) ^ (value >> 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub(super) at: u32,
    pub(super) len: u32,
}

impl Span {
    fn of<T>(self, all: &[T]) -> &[T] {
        all.get(self.at as usize..(self.at + self.len) as usize).unwrap_or(&[])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Read {
    pub(super) name: u32,
    pub(super) value: u64,
    pub(super) owner: usize,
    pub(super) words: Span,
    pub(super) watched: u32,
}

impl Read {
    pub(super) fn plain(name: u32, value: u64) -> Read {
        Read { name, value, owner: 0, words: Span::default(), watched: NONE }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Key {
    pub(super) call: u32,
    pub(super) program: u32,
    pub(super) kind: u8,
    pub(super) nth: u8,
}

#[derive(Clone, Copy)]
pub(super) struct Command {
    pub(super) key: Key,
    pub(super) reads: Span,
    pub(super) moves: u32,
}

#[cfg(test)]
impl Command {
    pub(super) fn named(call: u32) -> Command {
        Command { key: Key { call, program: 0, kind: 0, nth: 0 }, reads: Span::default(), moves: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Move {
    pub(super) texture: usize,
    pub(super) shape: [u32; 3],
    pub(super) sub: [u32; 6],
    pub(super) from: u32,
    pub(super) to: u32,
}

impl Move {
    pub(super) fn of(texture: usize, sub: [u32; 6], [from, to]: [u32; 2]) -> Option<Move> {
        let shape = if texture == 0 { [1; 3] } else { made_side(texture as crate::device::object::This)?.0.shape() };
        Some(Move { texture, shape, sub, from, to })
    }

    fn waits(&self) -> Option<Wait> {
        let word = || mix(self.texture as u64, u64::from(self.from) << 32 | u64::from(self.to)) | 1;
        (self.texture == 0 || self.from == self.to).then(|| Wait { word: word(), texture: self.texture })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wait {
    word: u64,
    texture: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Late {
    No,
    Somewhere,
    Words(Box<[u64]>),
}

impl Late {
    fn touches(&self, asks: &Asks) -> Option<bool> {
        match (self, asks) {
            (Late::No, _) => None,
            (Late::Somewhere, _) => Some(false),
            (Late::Words(words), asks) => match asks.mask() {
                Some(mask) if !mask.meets(words) => mask.computed.then_some(false),
                _ => Some(true),
            },
        }
    }
}

pub(super) type Masks<'a> = &'a dyn Fn(u32) -> Option<Arc<[Mask]>>;

struct Asks<'a> {
    program: u32,
    at: usize,
    masks: Masks<'a>,
    known: &'a OnceCell<Option<Arc<[Mask]>>>,
}

impl Asks<'_> {
    fn mask(&self) -> Option<&Mask> {
        self.known.get_or_init(|| (self.masks)(self.program)).as_ref()?.get(self.at)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct List {
    pub(super) commands: u32,
    pub(super) moves: u32,
}

#[derive(Default)]
pub(super) struct Recorded {
    pub(super) commands: Vec<Command>,
    pub(super) reads: Vec<Read>,
    pub(super) words: Vec<u32>,
    pub(super) lists: Vec<List>,
    pub(super) before: Vec<(usize, Vec<Move>)>,
    pub(super) moves: Vec<Move>,
    pub(super) late: Vec<Late>,
    pub(super) unwatched: u64,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Blocks {
    n: u32,
    last: u32,
}

impl Recorded {
    fn ahead(&self, list: usize) -> impl Iterator<Item = &Move> {
        self.before.iter().filter(move |b| b.0 == list).flat_map(|b| &b.1)
    }

    fn moves_until(&self, moved: &mut usize, until: u32) -> &[Move] {
        let from = *moved;
        *moved = (until as usize).min(self.moves.len()).max(from);
        &self.moves[from..*moved]
    }
}

impl Blocks {
    fn see(&mut self, block: u32) -> bool {
        let new = self.n == 0 || self.last != block;
        if new {
            self.n += 1;
            self.last = block;
        }
        new
    }
}

fn bits_of(seen: u32, with: u32, without: u32) -> f64 {
    if with == 0 || without == 0 {
        return 0.0;
    }
    f64::from(seen) * (f64::from(with + without) / f64::from(with)).log2()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Missing,
    Link,
    State,
    Wait,
    Chain,
    Late,
    Value,
    Word,
}

pub(super) const STEADY: [Kind; 6] = [Kind::Missing, Kind::Link, Kind::State, Kind::Wait, Kind::Chain, Kind::Late];

#[derive(Clone, Copy, Debug)]
struct Fault {
    kind: Kind,
    word: u32,
    certain: bool,
    usual: u64,
    here: u64,
    seen: Blocks,
    at: [u32; RARE],
    since: [u32; 2],
    said: u32,
}

impl Fault {
    fn bits(&self, side: usize, seen: [Blocks; 2]) -> f64 {
        let with = seen[side].n.saturating_sub(self.since[side]) + 1;
        let without = seen[1 - side].n.saturating_sub(self.since[1 - side]);
        bits_of(self.seen.n, with, without)
    }

    fn rare(&self) -> Option<&[u32]> {
        (self.seen.n as usize <= RARE).then(|| &self.at[..self.seen.n as usize])
    }
}

#[derive(Default)]
struct Faults(Vec<Fault>);

struct Strange {
    kind: Kind,
    word: u32,
    certain: bool,
    usual: u64,
    here: u64,
}

impl Strange {
    fn plain(kind: Kind, usual: u64, here: u64) -> Strange {
        Strange { kind, word: 0, certain: true, usual, here }
    }
}

impl Faults {
    fn see(&mut self, s: Strange, block: u32, seen: [Blocks; 2]) {
        let at = match self.0.iter().position(|f| f.kind == s.kind) {
            Some(at) => at,
            None => {
                self.0.push(Fault {
                    kind: s.kind,
                    word: s.word,
                    certain: s.certain,
                    usual: s.usual,
                    here: s.here,
                    seen: Blocks::default(),
                    at: [0; RARE],
                    since: seen.map(|b| b.n),
                    said: 0,
                });
                self.0.len() - 1
            }
        };
        let f = &mut self.0[at];
        if f.seen.see(block)
            && let Some(slot) = f.at.get_mut(f.seen.n as usize - 1)
        {
            *slot = block;
        }
        if s.certain && !f.certain || s.certain == f.certain && s.word == f.word {
            (f.word, f.certain, f.usual, f.here) = (s.word, s.certain, s.usual, s.here);
        }
    }

    fn drop_if(&mut self, kind: Kind, gone: impl Fn(&Fault) -> bool) {
        if !self.0.is_empty() {
            self.0.retain(|f| f.kind != kind || !gone(f));
        }
    }
}

#[derive(Default)]
struct Few {
    n: u8,
    values: [u64; FEW],
}

impl Few {
    fn moving(&self) -> bool {
        usize::from(self.n) > FEW
    }

    fn give_up(&mut self) {
        self.n = FEW as u8 + 1;
    }

    fn add(&mut self, value: u64) -> bool {
        if self.moving() || self.values[..usize::from(self.n)].contains(&value) {
            return false;
        }
        if let Some(free) = self.values.get_mut(usize::from(self.n)) {
            *free = value;
        }
        self.n += 1;
        true
    }

    fn strange(&self, value: u64) -> bool {
        self.n != 0 && !self.moving() && !self.values[..usize::from(self.n)].contains(&value)
    }
}

struct Words {
    first: Box<[u32]>,
    still: Box<[u64]>,
    alike: Box<[u64]>,
    linked: bool,
}

fn has(bits: &[u64], k: usize) -> bool {
    bits.get(k / 64).is_some_and(|b| b & 1 << (k % 64) != 0)
}

fn first_word(n: usize, asks: &Asks, strange: impl Fn(usize) -> bool) -> Option<(usize, bool)> {
    let first = (0..n).find(|&k| strange(k))?;
    let Some(mask) = asks.mask() else { return Some((first, true)) };
    let exact = (first..n).find(|&k| mask.has(k) && strange(k));
    exact.map(|k| (k, true)).or_else(|| mask.computed.then_some((first, false)))
}

impl Words {
    fn new(words: &[u32]) -> Words {
        let bits = words.len().div_ceil(64);
        Words { first: words.into(), still: vec![u64::MAX; bits].into(), alike: vec![u64::MAX; bits].into(), linked: false }
    }

    fn learn(&mut self, now: &[u32], before: Option<&[u32]>) -> bool {
        let mut lost = false;
        let mut keep = |bits: &mut [u64], k: usize, same: bool| {
            if !same && has(bits, k) {
                bits[k / 64] &= !(1 << (k % 64));
                lost = true;
            }
        };
        for k in 0..self.first.len() {
            keep(&mut self.still, k, now.get(k) == Some(&self.first[k]));
            if let Some(before) = before.filter(|b| k < b.len()) {
                keep(&mut self.alike, k, now.get(k) == Some(&before[k]));
            }
        }
        self.linked |= before.is_some();
        lost
    }

    fn strange(&self, now: &[u32], asks: &Asks) -> Option<Strange> {
        let n = self.first.len().min(now.len());
        let (k, certain) = first_word(n, asks, |k| now[k] != self.first[k] && has(&self.still, k))?;
        let [usual, here] = [self.first[k], now[k]].map(u64::from);
        Some(Strange { kind: Kind::Word, word: k as u32, certain, usual, here })
    }

    fn unlinked(&self, now: &[u32], before: &[u32], asks: &Asks) -> Option<Strange> {
        let n = if self.linked { self.first.len().min(now.len()).min(before.len()) } else { 0 };
        let (k, certain) = first_word(n, asks, |k| now[k] != before[k] && has(&self.alike, k))?;
        let [usual, here] = [before[k], now[k]].map(u64::from);
        Some(Strange { kind: Kind::Link, word: k as u32, certain, usual, here })
    }
}

struct Seen<'a> {
    read: Read,
    words: &'a [u32],
    before: Option<(u64, &'a [u32])>,
    state: u64,
    late: Option<bool>,
    asks: Asks<'a>,
}

#[derive(Default)]
struct Side {
    learned: bool,
    missing: bool,
    late: bool,
    linked: bool,
    unlike: bool,
    values: Few,
    states: Few,
    words: Option<Box<Words>>,
}

impl Side {
    fn learn(&mut self, s: &Seen, explains: &mut Faults) {
        self.learned = true;
        if s.late.is_some() {
            self.late = true;
            explains.drop_if(Kind::Late, |_| true);
        }
        if self.states.add(s.state) {
            if s.state == SEVERAL {
                self.states.give_up();
            }
            let moving = self.states.moving();
            explains.drop_if(Kind::State, |f| moving || f.here == s.state);
        }
        if s.read.value == 0 {
            self.missing = true;
            explains.drop_if(Kind::Missing, |_| true);
            return;
        }
        if !s.words.is_empty() {
            let before = s.before.map(|b| b.1).filter(|b| !b.is_empty());
            let words = self.words.get_or_insert_with(|| Box::new(Words::new(s.words)));
            if words.learn(s.words, before) {
                explains.drop_if(Kind::Word, |f| !has(&words.still, f.word as usize));
                explains.drop_if(Kind::Link, |f| !has(&words.alike, f.word as usize));
            }
            return;
        }
        if self.values.add(s.read.value) {
            let moving = self.values.moving();
            explains.drop_if(Kind::Value, |f| moving || f.here == s.read.value);
        }
        if let Some((before, _)) = s.before.filter(|b| b.0 != 0) {
            self.linked = true;
            if before != s.read.value {
                self.unlike = true;
                explains.drop_if(Kind::Link, |_| true);
            }
        }
    }

    fn check(&self, s: &Seen, block: u32, seen: [Blocks; 2], faults: &mut Faults) {
        if !self.learned {
            return;
        }
        if let Some(certain) = s.late.filter(|_| !self.late) {
            faults.see(Strange { certain, ..Strange::plain(Kind::Late, 0, 1) }, block, seen);
        }
        if s.read.owner != 0 && self.states.strange(s.state) {
            let certain = s.state != SEVERAL;
            faults.see(Strange { certain, ..Strange::plain(Kind::State, self.states.values[0], s.state) }, block, seen);
        }
        if s.read.value == 0 {
            if !self.missing {
                faults.see(Strange::plain(Kind::Missing, self.values.values[0], 0), block, seen);
            }
            return;
        }
        if let Some(words) = self.words.as_ref().filter(|_| !s.words.is_empty()) {
            let unlinked = s.before.and_then(|b| words.unlinked(s.words, b.1, &s.asks));
            for strange in [words.strange(s.words, &s.asks), unlinked].into_iter().flatten() {
                faults.see(strange, block, seen);
            }
            return;
        }
        if s.words.is_empty() && self.values.strange(s.read.value) {
            faults.see(Strange::plain(Kind::Value, self.values.values[0], s.read.value), block, seen);
        }
        if let Some((before, _)) = s.before.filter(|b| b.0 != 0 && b.0 != s.read.value)
            && self.linked
            && !self.unlike
        {
            faults.see(Strange::plain(Kind::Link, before, s.read.value), block, seen);
        }
    }
}

#[derive(Default)]
struct KnownRead {
    name: u32,
    sides: [Side; 2],
    faults: [Faults; 2],
}

impl KnownRead {
    fn take(&mut self, side: usize, s: &Seen, block: u32, seen: [Blocks; 2]) {
        self.name = s.read.name;
        self.sides[1 - side].check(s, block, seen, &mut self.faults[side]);
        self.sides[side].learn(s, &mut self.faults[1 - side]);
    }
}

struct Known {
    seen: [Blocks; 2],
    born: [u32; 2],
    said: u32,
    reads: Vec<KnownRead>,
    masks: OnceCell<Option<Arc<[Mask]>>>,
    waits: [Option<Vec<Wait>>; 2],
    faults: [Faults; 2],
}

impl Known {
    fn new(born: [u32; 2]) -> Known {
        Known {
            seen: Default::default(),
            born,
            said: 0,
            reads: Vec::new(),
            masks: OnceCell::new(),
            waits: Default::default(),
            faults: Default::default(),
        }
    }

    fn waited(&mut self, pending: &[Wait], opening: &[Wait], side: usize, block: u32) {
        let made = |w: &Wait| pending.contains(w) || opening.contains(w);
        if let Some(&gone) = self.waits[1 - side].iter().flatten().find(|w| !made(w)) {
            let another = gone.texture == 0 && pending.iter().chain(opening).any(|w| w.texture == 0);
            let strange = Strange { certain: !another, ..Strange::plain(Kind::Wait, gone.word, 0) };
            self.faults[side].see(strange, block, self.seen);
        }
        match &mut self.waits[side] {
            Some(waits) => {
                let had = waits.len();
                waits.retain(|w| pending.contains(w));
                if waits.len() != had {
                    self.faults[1 - side].drop_if(Kind::Wait, |f| !waits.iter().any(|w| w.word == f.usual));
                }
            }
            none => *none = Some(pending.to_vec()),
        }
    }
}

struct Texture {
    shape: [u32; 3],
    layouts: Layouts,
}

impl Texture {
    fn new(shape: [u32; 3]) -> Texture {
        Texture { shape, layouts: Layouts::all_in(NOT_MOVED) }
    }

    fn moved(&mut self, m: &Move) -> Option<u32> {
        if self.shape != m.shape {
            *self = Texture::new(m.shape);
        }
        let one = self.layouts.one().or_else(|| (m.sub[1] == 0).then(|| self.layouts.at(m.sub[0])).flatten());
        self.layouts.state(self.shape, m.sub, m.to);
        one.filter(|&l| l != NOT_MOVED)
    }

    fn state(&self) -> u64 {
        match self.layouts.one() {
            Some(NOT_MOVED) => 0,
            Some(layout) => u64::from(layout) + 1,
            None => SEVERAL,
        }
    }
}

#[derive(Default)]
struct Chain {
    seen: [Blocks; 2],
    broken: [bool; 2],
    faults: [Faults; 2],
}

#[derive(Default)]
struct Phase {
    totals: [Blocks; 2],
    frames: [u64; 2],
    commands: [u64; 2],
    compared: u64,
    refused: u64,
    keys: FastMap<Key, Known>,
    chains: FastMap<(usize, [u32; 6]), Chain>,
}

struct Last {
    value: u64,
    part: usize,
    words: Span,
}

#[derive(Default)]
struct Scratch {
    last: FastMap<u32, Last>,
    textures: FastMap<usize, Texture>,
    pending: Vec<Wait>,
    opening: Vec<Wait>,
}

impl Scratch {
    fn texture(&mut self, m: &Move) -> Option<u32> {
        if m.texture == 0 {
            return None;
        }
        self.textures.entry(m.texture).or_insert_with(|| Texture::new(m.shape)).moved(m)
    }
}

impl Phase {
    fn moved(&mut self, m: &Move, scratch: &mut Scratch, side: usize, block: u32) {
        let before = scratch.texture(m);
        if m.texture == 0 || m.from == u32::MAX {
            return;
        }
        let chain = self.chains.entry((m.texture, m.sub)).or_default();
        chain.seen[side].see(block);
        if let Some(before) = before.filter(|&b| b != m.from) {
            if !chain.broken[1 - side] {
                let strange = Strange::plain(Kind::Chain, u64::from(before), u64::from(m.from));
                chain.faults[side].see(strange, block, chain.seen);
            }
            chain.broken[side] = true;
            chain.faults[1 - side].0.clear();
        }
    }

    fn take(&mut self, split: bool, block: u32, parts: &[&Recorded], scratch: &mut Scratch, masks: Masks) {
        let side = usize::from(split);
        self.totals[side].see(block);
        self.frames[side] += 1;
        scratch.last.clear();
        scratch.textures.clear();
        scratch.pending.clear();
        for (at, part) in parts.iter().enumerate() {
            scratch.opening.clear();
            for m in part.ahead(0) {
                if at == 0 {
                    scratch.texture(m);
                } else {
                    self.moved(m, scratch, side, block);
                }
                scratch.opening.extend(m.waits());
            }
            let first = part.commands.first().map_or(0, |c| c.moves as usize).min(part.moves.len());
            scratch.opening.extend(part.moves[..first].iter().filter_map(Move::waits));
            let mut moved = 0;
            let mut later = part.lists.iter().enumerate().skip(1).peekable();
            self.refused += part.unwatched;
            for (k, command) in part.commands.iter().enumerate() {
                while let Some((nth, list)) = later.next_if(|l| l.1.commands as usize <= k) {
                    self.all_moved(part.moves_until(&mut moved, list.moves).iter().chain(part.ahead(nth)), scratch, side, block);
                }
                self.all_moved(part.moves_until(&mut moved, command.moves).iter(), scratch, side, block);
                self.commands[side] += 1;
                self.command(command, at, parts, side, block, scratch, masks);
            }
            for (nth, list) in later {
                self.all_moved(part.moves_until(&mut moved, list.moves).iter().chain(part.ahead(nth)), scratch, side, block);
            }
            self.all_moved(part.moves_until(&mut moved, u32::MAX).iter(), scratch, side, block);
        }
    }

    fn all_moved<'m>(&mut self, all: impl Iterator<Item = &'m Move>, scratch: &mut Scratch, side: usize, block: u32) {
        for m in all {
            self.moved(m, scratch, side, block);
            scratch.pending.extend(m.waits());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn command(&mut self, command: &Command, at: usize, parts: &[&Recorded], side: usize, block: u32, scratch: &mut Scratch, masks: Masks) {
        let part = parts[at];
        let reads = command.reads.of(&part.reads);
        let full = self.keys.len() >= KEYS_MOST;
        let known = match self.keys.entry(command.key) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(_) if full => {
                self.refused += 1;
                scratch.pending.clear();
                return;
            }
            Entry::Vacant(e) => e.insert(Known::new(self.totals.map(|t| t.n))),
        };
        known.seen[side].see(block);
        known.waited(&scratch.pending, &scratch.opening, side, block);
        scratch.pending.clear();
        if known.reads.len() < reads.len() {
            known.reads.resize_with(reads.len(), KnownRead::default);
        }
        if side == 1 && known.seen[0].n != 0 {
            self.compared += 1;
        }
        for (at, (read, known_read)) in reads.iter().zip(&mut known.reads).enumerate() {
            let asks = Asks { program: command.key.program, at, masks, known: &known.masks };
            let late = part.late.get(read.watched as usize).and_then(|l| l.touches(&asks));
            let state = if read.owner == 0 { 0 } else { scratch.textures.get(&read.owner).map_or(0, Texture::state) };
            let last = scratch.last.get(&read.name).filter(|_| read.name & name::CLASS != name::OPERAND);
            let before = last.map(|l| (l.value, l.words.of(&parts[l.part].words)));
            let seen = Seen { read: *read, words: read.words.of(&part.words), before, state, late, asks };
            known_read.take(side, &seen, block, known.seen);
        }
        for read in reads {
            scratch.last.insert(read.name, Last { value: read.value, part: at, words: read.words });
        }
    }

    fn each_fault(&self, mut each: impl FnMut(usize, &Fault)) {
        let known = self.keys.values().flat_map(|k| k.reads.iter().map(|r| &r.faults).chain([&k.faults]));
        for faults in known.chain(self.chains.values().map(|c| &c.faults)) {
            for (side, faults) in faults.iter().enumerate() {
                faults.0.iter().for_each(|f| each(side, f));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum What {
    OnlyWhole,
    OnlySplit,
    Read { at: usize, name: u32, kind: Kind, word: u32, whole: u64, split: u64 },
    Texture { texture: usize, sub: [u32; 6], before: u64, from: u64 },
    Wait,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Finding {
    pub(super) key: Option<Key>,
    pub(super) what: What,
    pub(super) in_whole: bool,
    pub(super) blocks: u32,
    pub(super) of: [u32; 2],
    pub(super) grade: Grade,
    pub(super) new: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Grade {
    Sure,
    ToCheck,
    Few,
}

fn graded(bits: f64, certain: bool) -> Option<Grade> {
    match certain {
        _ if bits < LIKELY_BITS => None,
        _ if bits < SURE_BITS => Some(Grade::Few),
        true => Some(Grade::Sure),
        false => Some(Grade::ToCheck),
    }
}

fn news(grade: Grade, blocks: u32, said: &mut u32) -> bool {
    let new = grade != Grade::Few && blocks >= said.saturating_mul(2).max(1);
    if new {
        *said = blocks;
    }
    new
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Totals {
    pub(super) blocks: [u32; 2],
    pub(super) frames: [u64; 2],
    pub(super) commands: [u64; 2],
    pub(super) compared: u64,
    pub(super) refused: u64,
    pub(super) rare: [[u32; 2]; STEADY.len()],
}

#[derive(Default)]
pub(super) struct Tally {
    phases: [Phase; super::PHASES],
    scratch: Scratch,
}

impl Tally {
    pub(super) fn take(&mut self, phase: usize, split: bool, block: u32, parts: &[&Recorded], masks: Masks) {
        self.phases[phase].take(split, block, parts, &mut self.scratch, masks);
    }

    pub(super) fn totals(&self, phase: usize) -> Totals {
        let p = &self.phases[phase];
        let mut rare: [[std::collections::BTreeSet<u32>; 2]; STEADY.len()] = Default::default();
        p.each_fault(|side, f| {
            if let (Some(k), Some(blocks)) = (STEADY.iter().position(|&k| k == f.kind), f.rare().filter(|_| f.certain)) {
                rare[k][side].extend(blocks);
            }
        });
        Totals {
            blocks: p.totals.map(|t| t.n),
            frames: p.frames,
            commands: p.commands,
            compared: p.compared,
            refused: p.refused,
            rare: rare.map(|sides| sides.map(|blocks| blocks.len() as u32)),
        }
    }

    pub(super) fn findings(&mut self, phase: usize, wanted: &[Kind]) -> Vec<Finding> {
        let p = &mut self.phases[phase];
        let totals = p.totals.map(|t| t.n);
        let mut found = Vec::new();
        let grade_of = |f: &Fault, side: usize, seen: [Blocks; 2]| {
            let few = (side == 1 && f.certain && wanted.contains(&f.kind)).then_some(Grade::Few);
            graded(f.bits(side, seen), f.certain).or(few)
        };
        for (key, known) in &mut p.keys {
            if key.call == super::AT_START_AGAIN && key.kind == super::VALUE {
                continue;
            }
            let seen = known.seen;
            let of = seen.map(|b| b.n);
            for (side, what) in [(0, What::OnlyWhole), (1, What::OnlySplit)] {
                if seen[1 - side].n == 0 && seen[side].n != 0 {
                    let could = [0, 1].map(|s| totals[s] - known.born[s] + u32::from(s == side));
                    if let Some(grade) = graded(bits_of(seen[side].n, could[side], could[1 - side]), true) {
                        let new = news(grade, seen[side].n, &mut known.said);
                        let blocks = seen[side].n;
                        found.push(Finding { key: Some(*key), what, in_whole: side == 0, blocks, of: could, grade, new });
                    }
                }
            }
            for f in &mut known.faults[1].0 {
                if let Some(grade) = grade_of(f, 1, seen) {
                    let new = news(grade, f.seen.n, &mut f.said);
                    let blocks = f.seen.n;
                    found.push(Finding { key: Some(*key), what: What::Wait, in_whole: false, blocks, of, grade, new });
                }
            }
            for (at, read) in known.reads.iter_mut().enumerate() {
                let name = read.name;
                let by_parts: Vec<Kind> = read.faults[1].0.iter().map(|f| f.kind).collect();
                for (side, faults) in read.faults.iter_mut().enumerate() {
                    let told = |f: &Fault| side == 1 || f.kind != Kind::Late && !by_parts.contains(&f.kind);
                    for f in faults.0.iter_mut().filter(|f| told(f)) {
                        let Some(grade) = grade_of(f, side, seen) else { continue };
                        let new = news(grade, f.seen.n, &mut f.said);
                        let [w, s] = if side == 0 { [f.here, f.usual] } else { [f.usual, f.here] };
                        let what = What::Read { at, name, kind: f.kind, word: f.word, whole: w, split: s };
                        found.push(Finding { key: Some(*key), what, in_whole: side == 0, blocks: f.seen.n, of, grade, new });
                    }
                }
            }
        }
        for (&(texture, sub), chain) in &mut p.chains {
            let seen = chain.seen;
            for f in &mut chain.faults[1].0 {
                if let Some(grade) = grade_of(f, 1, seen) {
                    let new = news(grade, f.seen.n, &mut f.said);
                    let what = What::Texture { texture, sub, before: f.usual, from: f.here };
                    let of = seen.map(|b| b.n);
                    found.push(Finding { key: None, what, in_whole: false, blocks: f.seen.n, of, grade, new });
                }
            }
        }
        found.sort_by_key(|f| (f.grade, f.key, std::cmp::Reverse(f.blocks)));
        found
    }
}

#[cfg(test)]
mod taped;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::barriers::WHOLE;

    const LIGHTS: u32 = 0x300_0022;
    const SHADOWS: u32 = 7;
    const TARGET: usize = 0x5000;

    #[derive(Clone, Copy)]
    struct Frame {
        time: u32,
        sun: u32,
        inherited: Option<u32>,
        shadows: u64,
        layout: u32,
        bound: bool,
        late: bool,
    }

    impl Frame {
        fn at(time: u32) -> Frame {
            Frame { time, sun: 0x3F80_0000, inherited: None, shadows: 0x77, layout: 5, bound: true, late: false }
        }
    }

    fn turn(from: u32, to: u32) -> Move {
        Move { texture: TARGET, shape: [4, 1, 1], sub: WHOLE, from, to }
    }

    fn command(part: &mut Recorded, call: u32, reads: &[(Read, &[u32])]) {
        let at = part.reads.len() as u32;
        for (read, words) in reads {
            let span = Span { at: part.words.len() as u32, len: words.len() as u32 };
            part.words.extend_from_slice(words);
            part.reads.push(Read { words: span, ..*read });
        }
        let key = Key { call, program: 1, kind: 0, nth: 0 };
        let (reads, moves) = (Span { at, len: reads.len() as u32 }, part.moves.len() as u32);
        part.commands.push(Command { key, reads, moves });
    }

    fn parts(f: Frame) -> [Recorded; 2] {
        let mut a = Recorded { late: vec![if f.late { Late::Somewhere } else { Late::No }], ..Default::default() };
        let mut c = Recorded::default();
        let sun = |sun: u32| [f.time, sun, f.time ^ 0x55];
        let lights = Read::plain(LIGHTS, 1);
        a.moves.push(turn(0, 3));
        let own = [(lights, &sun(f.sun)[..]), (Read { watched: 0, ..Read::plain(1, 9) }, &[][..])];
        command(&mut a, 0x100, &own);
        a.moves.push(turn(3, f.layout));
        let mut before = sun(f.sun);
        if let Some(stale) = f.inherited {
            before[0] = stale;
        }
        let view = Read { owner: TARGET, ..Read::plain(SHADOWS, if f.bound { f.shadows } else { 0 }) };
        command(&mut c, 0x200, &[(lights, &before), (view, &[])]);
        [a, c]
    }

    fn play_masked(tally: &mut Tally, blocks: std::ops::Range<u32>, masks: Masks, wrong: impl Fn(Frame, bool, u32) -> Frame) {
        for block in blocks {
            let split = block % 2 == 1;
            for frame in 0..6 {
                let made = parts(wrong(Frame::at(block * 6 + frame), split, block));
                let all: Vec<&Recorded> = made.iter().collect();
                tally.take(0, split, block, &all, masks);
            }
        }
    }

    fn play(tally: &mut Tally, blocks: std::ops::Range<u32>, wrong: impl Fn(Frame, bool, u32) -> Frame) {
        play_masked(tally, blocks, &|_| None, wrong);
    }

    fn told(tally: &mut Tally) -> Vec<Finding> {
        tally.findings(0, &[]).into_iter().filter(|f| f.grade != Grade::Few).collect()
    }

    fn call(f: &Finding) -> u32 {
        f.key.map_or(0, |k| k.call)
    }

    #[test]
    fn the_same_frames_in_parts_and_whole_change_no_order() {
        let mut tally = Tally::default();
        play(&mut tally, 0..80, |f, _, _| f);
        assert_eq!(tally.findings(0, &STEADY), []);
        let totals = tally.totals(0);
        assert_eq!((totals.blocks, totals.frames, totals.commands), ([40, 40], [240, 240], [480, 480]));
        assert_eq!((totals.compared, totals.rare), (480, [[0; 2]; 6]));
    }

    #[test]
    fn a_view_the_part_no_longer_has_is_named() {
        let mut tally = Tally::default();
        play(&mut tally, 0..60, |f, split, _| Frame { bound: !split, ..f });
        let found = told(&mut tally);
        let missing = What::Read { at: 1, name: SHADOWS, kind: Kind::Missing, word: 0, whole: 0x77, split: 0 };
        assert!(matches!(found[..], [Finding { what, in_whole: false, .. }] if what == missing), "{found:?}");
        assert_eq!(call(&found[0]), 0x200);
    }

    #[test]
    fn a_view_the_part_has_and_the_whole_phase_has_not_is_named_too() {
        let mut tally = Tally::default();
        play(&mut tally, 0..60, |f, split, _| Frame { bound: split, ..f });
        let found = told(&mut tally);
        assert!(
            matches!(found[..], [Finding { what: What::Read { kind: Kind::Missing, whole: 0, split: 0x77, .. }, in_whole: true, .. }]),
            "{found:?}"
        );
    }

    #[test]
    fn a_constant_kept_from_another_phase_is_found_at_its_word() {
        let mut tally = Tally::default();
        play(&mut tally, 0..60, |f, split, _| Frame { inherited: split.then_some(f.time - 1), ..f });
        let found = told(&mut tally);
        assert!(
            matches!(found[..], [Finding { what: What::Read { at: 0, name: LIGHTS, kind: Kind::Link, word: 0, .. }, .. }]),
            "a moving value differs from the one the command before read: {found:?}"
        );
        let mut tally = Tally::default();
        play(&mut tally, 0..60, |f, split, _| Frame { sun: if split { 0 } else { f.sun }, ..f });
        let found = told(&mut tally);
        assert_eq!(found.len(), 2);
        for f in found {
            assert!(
                matches!(f.what, What::Read { kind: Kind::Word, word: 1, whole: 0x3F80_0000, split: 0, .. }),
                "a fixed value differs from the whole phase's: {f:?}"
            );
        }
    }

    #[test]
    fn a_word_the_program_does_not_read_says_nothing() {
        let of = |words: &[u32], computed: bool| -> Option<Arc<[Mask]>> { Some([Mask::of(words, computed)].into()) };
        let stale = |f: Frame, split: bool, _: u32| Frame { inherited: split.then_some(f.time - 1), ..f };
        let mut tally = Tally::default();
        play_masked(&mut tally, 0..60, &|_| of(&[1, 2], false), stale);
        assert_eq!(told(&mut tally), []);
        let mut tally = Tally::default();
        play_masked(&mut tally, 0..60, &|_| of(&[0], false), stale);
        assert_eq!(told(&mut tally)[0].grade, Grade::Sure);
        let mut tally = Tally::default();
        play_masked(&mut tally, 0..60, &|_| of(&[1], true), stale);
        assert_eq!(told(&mut tally)[0].grade, Grade::ToCheck, "read at a place it computes: perhaps this one");
    }

    #[test]
    fn a_texture_read_in_another_state_is_found_where_it_moves_and_where_it_is_read() {
        let mut tally = Tally::default();
        play(&mut tally, 0..60, |f, split, _| Frame { layout: if split { 8 } else { 5 }, ..f });
        let found = told(&mut tally);
        assert!(
            matches!(found[..], [Finding { what: What::Read { kind: Kind::State, whole: 6, split: 9, .. }, .. }]),
            "{found:?}"
        );
        let mut tally = Tally::default();
        for block in 0..60 {
            let split = block % 2 == 1;
            let mut a = Recorded::default();
            a.moves.push(turn(0, 3));
            a.moves.push(turn(if split { 5 } else { 3 }, 8));
            tally.take(0, split, block, &[&a], &|_| None);
        }
        let found = told(&mut tally);
        assert!(matches!(found[..], [Finding { what: What::Texture { texture: TARGET, before: 3, from: 5, .. }, .. }]), "{found:?}");
    }

    #[test]
    fn a_buffer_written_after_its_commands_were_handed_over_is_named() {
        let mut tally = Tally::default();
        play(&mut tally, 0..60, |f, split, _| Frame { late: split, ..f });
        let found = told(&mut tally);
        assert!(matches!(found[..], [Finding { what: What::Read { at: 1, kind: Kind::Late, .. }, .. }]), "{found:?}");
        assert_eq!(found[0].grade, Grade::ToCheck, "what of a buffer the program reads is not known");
        let mut tally = Tally::default();
        play(&mut tally, 0..60, |f, _, _| Frame { late: true, ..f });
        assert_eq!(told(&mut tally), [], "one that changes with the whole phase too says nothing");
        let touches = |late: Late, mask: Option<Mask>| {
            let masks = || mask.clone().map(|m| [m].into());
            late.touches(&Asks { program: 1, at: 0, masks: &|_| masks(), known: &OnceCell::new() })
        };
        let words = || Late::Words([1 << 3].into());
        assert_eq!(touches(words(), Some(Mask::of(&[3], false))), Some(true));
        assert_eq!(touches(words(), Some(Mask::of(&[4], false))), None);
        assert_eq!(touches(words(), Some(Mask::of(&[4], true))), Some(false));
        assert_eq!([touches(words(), None), touches(Late::No, None), touches(Late::Somewhere, None)], [Some(true), None, Some(false)]);
    }

    #[test]
    fn a_wait_the_parts_no_longer_make_is_named_wherever_the_whole_phase_made_it() {
        let run = |wrong: bool| {
            let mut tally = Tally::default();
            for block in 0..60 {
                let split = block % 2 == 1;
                let wait = |from| Move { texture: 0, shape: [1; 3], sub: WHOLE, from, to: 0 };
                let (mut a, mut b) = (Recorded::default(), Recorded::default());
                command(&mut a, 0x100, &[]);
                if split && !wrong {
                    a.moves.push(wait(1));
                    b.moves.push(wait(9));
                } else if !split {
                    b.moves.push(wait(1));
                }
                if block % 3 == 0 {
                    b.moves.push(wait(2));
                }
                command(&mut b, 0x200, &[]);
                tally.take(0, split, block, &[&a, &b], &|_| None);
            }
            told(&mut tally).iter().map(|f| (call(f), f.what)).collect::<Vec<_>>()
        };
        assert_eq!(run(false), [], "the end of the part before made it, and one more does no harm");
        assert_eq!(run(true), [(0x200, What::Wait)]);
    }

    #[test]
    fn a_change_of_the_scene_is_no_fault() {
        let mut tally = Tally::default();
        play(&mut tally, 0..80, |f, _, block| Frame { shadows: u64::from(block / 9) + 1, sun: block / 13, ..f });
        assert_eq!(told(&mut tally), []);
        play(&mut tally, 80..81, |f, _, _| Frame { bound: false, ..f });
        play(&mut tally, 81..160, |f, split, block| Frame { bound: !(split && block < 100), ..f });
        assert_eq!(told(&mut tally), [], "what a whole frame did too is the title's own");
    }

    #[test]
    fn a_rare_fault_needs_enough_blocks_on_both_sides() {
        let mut tally = Tally::default();
        play(&mut tally, 0..100, |f, split, block| Frame { bound: !(split && block % 10 == 1), ..f });
        assert_eq!(told(&mut tally), []);
        assert_eq!(tally.findings(0, &[]).len(), 1, "seen ten times: likely, not sure");
        play(&mut tally, 100..240, |f, split, block| Frame { bound: !(split && block % 10 == 1), ..f });
        let found = tally.findings(0, &[]);
        assert!(found[0].grade == Grade::Sure && found[0].new);
        assert_eq!((found[0].blocks, found[0].of), (24, [120, 120]));
        assert!(!tally.findings(0, &[])[0].new, "a finding is said again only once it has doubled");
    }

    #[test]
    fn faults_too_rare_to_say_one_by_one_are_counted_against_those_of_the_whole_phase() {
        let rare = |only_parts: bool| {
            let mut tally = Tally::default();
            play(&mut tally, 0..200, |f, _, _| f);
            for block in 200..230 {
                let split = block % 2 == 1;
                let mut a = Recorded::default();
                command(&mut a, 0x1000 + block / 2, &[(Read::plain(SHADOWS, 5), &[])]);
                tally.take(0, split, block, &[&a], &|_| None);
                tally.take(0, !split, block + 100, &[&a], &|_| None);
                if split || !only_parts {
                    let mut b = Recorded::default();
                    command(&mut b, 0x1000 + block / 2, &[(Read::plain(SHADOWS, 0), &[])]);
                    tally.take(0, split, block, &[&b], &|_| None);
                }
            }
            let quiet = tally.findings(0, &[]).len();
            (tally.totals(0).rare[0], quiet, tally.findings(0, &[Kind::Missing]).len())
        };
        assert_eq!(rare(true), ([0, 15], 0, 15), "each seen once, all in the parts");
        assert_eq!(rare(false), ([0, 0], 0, 0), "what both do is no difference");
    }

    #[test]
    fn a_command_of_one_side_only_is_named() {
        let mut tally = Tally::default();
        for block in 0..60 {
            let mut a = Recorded::default();
            command(&mut a, 0x100, &[]);
            command(&mut a, if block % 2 == 1 { 0x140 } else { 0x180 }, &[]);
            tally.take(0, block % 2 == 1, block, &[&a], &|_| None);
        }
        let found: Vec<_> = told(&mut tally).iter().map(|f| (call(f), f.what)).collect();
        assert_eq!(found, [(0x140, What::OnlySplit), (0x180, What::OnlyWhole)]);
    }

    #[test]
    fn the_value_a_part_writes_again_at_its_own_start_says_nothing() {
        use crate::submission::split_proof::{AT_START_AGAIN, COPY, VALUE};
        let run = |kind: u8| {
            let mut tally = Tally::default();
            for block in 0..60 {
                let split = block % 2 == 1;
                let at = |value: u64| Read::plain(name::OPERAND, value);
                let (mut a, mut b) = (Recorded::default(), Recorded::default());
                command(&mut a, 0x100, &[(at(5), &[])]);
                if split {
                    command(&mut b, AT_START_AGAIN, &[(at(9), &[])]);
                    b.commands[0].key.kind = kind;
                }
                command(&mut b, 0x200, &[(at(5), &[])]);
                tally.take(0, split, block, &[&a, &b], &|_| None);
            }
            told(&mut tally).iter().map(|f| (call(f), f.what)).collect::<Vec<_>>()
        };
        assert_eq!(run(VALUE), [], "nor does it change what the command after it is given");
        assert_eq!(run(COPY), [(AT_START_AGAIN, What::OnlySplit)]);
    }

    #[test]
    fn chance_is_weighed_by_the_blocks_that_could_have_shown_it() {
        assert_eq!(bits_of(20, 20, 20), 20.0);
        assert_eq!(bits_of(5, 10, 0), 0.0, "nothing to compare with");
        assert!(bits_of(20, 30, 10) < 10.0);
        assert!(bits_of(10, 10, 30) == 20.0);
    }

    #[test]
    fn a_texture_moved_part_by_part_is_in_one_state_once_all_have_moved() {
        let mut texture = Texture::new([4, 1, 1]);
        assert_eq!((texture.state(), texture.moved(&turn(0, 3))), (0, None));
        assert_eq!(texture.state(), 4);
        for mip in 0..4 {
            assert_eq!(texture.moved(&Move { sub: [mip, 0, 0, 0, 0, 0], ..turn(3, 5) }), Some(3));
            assert_eq!(texture.state(), if mip == 3 { 6 } else { SEVERAL });
        }
        assert_eq!(texture.moved(&turn(5, 3)), Some(5));
        assert_eq!(texture.moved(&Move { shape: [2, 1, 1], ..turn(3, 5) }), None, "another texture at the same place");
    }

    #[test]
    fn what_is_put_ahead_of_a_later_list_comes_just_before_its_first_command() {
        let view = Read { owner: TARGET, ..Read::plain(SHADOWS, 5) };
        let run = |then: u32| {
            let mut tally = Tally::default();
            for block in 0..60 {
                let split = block % 2 == 1;
                let (mut a, mut b) = (Recorded::default(), Recorded::default());
                a.before.push((0, vec![turn(1, 3)]));
                a.lists.push(List { commands: 0, moves: 0 });
                command(&mut a, 0x100, &[(view, &[])]);
                a.moves.push(turn(3, 7));
                if split {
                    b.before.push((0, vec![turn(7, then)]));
                    command(&mut b, 0x200, &[(view, &[])]);
                } else {
                    a.lists.push(List { commands: 1, moves: 1 });
                    a.before.push((1, vec![turn(7, 5)]));
                    command(&mut a, 0x200, &[(view, &[])]);
                }
                let all = if split { vec![&a, &b] } else { vec![&a] };
                tally.take(0, split, block, &all, &|_| None);
            }
            told(&mut tally).iter().map(|f| (call(f), f.what)).collect::<Vec<_>>()
        };
        assert_eq!(run(5), []);
        let found = run(9);
        assert!(matches!(found[..], [(0x200, What::Read { kind: Kind::State, whole: 6, split: 10, .. })]), "{found:?}");
    }

    #[test]
    fn what_is_asked_first_in_a_part_may_come_ahead_of_the_whole_part() {
        let uav = Move { sub: WHOLE, ..turn(9, 9) };
        let run = |wrong: bool| {
            let mut tally = Tally::default();
            for block in 0..60 {
                let split = block % 2 == 1;
                let (mut a, mut b) = (Recorded::default(), Recorded::default());
                let view = |shadows: u64| Read { owner: TARGET, ..Read::plain(SHADOWS, shadows) };
                a.before.push((0, vec![turn(1, 3)]));
                command(&mut a, 0x100, &[(view(5), &[])]);
                command(&mut b, 0x200, &[]);
                if split && !wrong {
                    b.before.push((0, vec![turn(3, 9), uav]));
                } else if !split {
                    b.moves.extend([turn(3, 9), uav]);
                }
                command(&mut b, 0x240, &[(view(5), &[])]);
                tally.take(0, split, block, &[&a, &b], &|_| None);
            }
            told(&mut tally).iter().map(|f| f.what).collect::<Vec<_>>()
        };
        assert_eq!(run(false), [], "the title puts it between the two lists");
        let found = run(true);
        assert!(
            matches!(found[..], [What::Wait, What::Read { kind: Kind::State, whole: 10, split: 4, .. }]),
            "neither the wait nor the state: {found:?}"
        );
    }
}

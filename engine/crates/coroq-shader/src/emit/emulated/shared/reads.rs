// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::bitcode::Module;
use super::super::super::bitcode::emulated::{Held, Place, Read, Told, Walk};
use super::super::super::shader::{SLOT_SHIFTS, SLOT_TABLES, USER_DATA_SPACE};
use super::super::Why;

pub const COPIES_AT: u32 = 29;
pub const NAMED: u32 = 1 << 28;
pub const BOUNDED: u32 = 1 << 27;
pub const LIST_AT: u32 = 0x7f8;
pub const NO_NAMES: u32 = 0x7fff;
pub const MOST_IN_A_GROUP: u32 = 128;

const CONSTANTS: u32 = 2;
const VIEWS: u32 = 0;
const VIEWS_SPACE: u32 = 1;
const ZERO_SPACE: u32 = 2;
const TABLE: u32 = 20;
const ENTRY: u32 = 5;
const SLOT: u32 = 12;
const CASES: u32 = 192;
const MOST_USERS: u32 = 64;
const WORDS_LOOKED_AT: u32 = 0x155;
const ONE_COPY: u32 = 1 << COPIES_AT;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    pub user: u32,
    pub entry: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Names {
    pub user: Option<u32>,
    pub kind: Option<u32>,
    pub below_zero: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Counted {
    pub words: Entry,
    pub list: Option<(Entry, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Copies {
    None,
    Any,
    Bounded,
    BoundedAndNamed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Reads {
    pub mesh: Entry,
    pub word: Option<u32>,
    pub wraps: bool,
    pub copies: Copies,
    pub names: Option<Names>,
    pub skips_names: bool,
    pub counted: Option<Counted>,
}

const ABSENT: u32 = u32::MAX;
const COPIES: [Copies; 4] = [Copies::None, Copies::Any, Copies::Bounded, Copies::BoundedAndNamed];

impl Reads {
    pub const WORDS: usize = 11;

    pub fn words(&self) -> [u32; Self::WORDS] {
        let Reads { mesh, word, wraps, copies, names, skips_names, counted } = *self;
        let none = Entry { user: ABSENT, entry: ABSENT };
        let list = counted.and_then(|c| c.list);
        let is = [
            wraps,
            skips_names,
            names.is_some(),
            names.is_some_and(|n| n.below_zero),
            counted.is_some(),
            list.is_some(),
            list.is_some_and(|(_, constants)| constants),
        ];
        let is = is.into_iter().enumerate().map(|(n, on)| u32::from(on) << n).sum();
        let copies = COPIES.iter().position(|&c| c == copies).map_or(ABSENT, |n| n as u32);
        let [user, kind] = [names.and_then(|n| n.user), names.and_then(|n| n.kind)].map(|n| n.unwrap_or(ABSENT));
        let (words, list) = (counted.map_or(none, |c| c.words), list.map_or(none, |(list, _)| list));
        let word = word.unwrap_or(ABSENT);
        [mesh.user, mesh.entry, word, is, copies, user, kind, words.user, words.entry, list.user, list.entry]
    }

    pub fn of_words(words: [u32; Self::WORDS]) -> Option<Reads> {
        let [mesh, entry, word, is, copies, user, kind, of_words, words_at, of_list, list_at] = words;
        let on = |n: u32| is >> n & 1 != 0;
        let given = |n: u32| (n != ABSENT).then_some(n);
        let list = on(5).then_some((Entry { user: of_list, entry: list_at }, on(6)));
        let reads = Reads {
            mesh: Entry { user: mesh, entry },
            word: given(word),
            wraps: on(0),
            copies: *COPIES.get(copies as usize)?,
            names: on(2).then_some(Names { user: given(user), kind: given(kind), below_zero: on(3) }),
            skips_names: on(1),
            counted: on(4).then_some(Counted { words: Entry { user: of_words, entry: words_at }, list }),
        };
        (reads.words() == words).then_some(reads)
    }

    pub fn heard(&self, word: u32) -> u32 {
        match self.word {
            None => 0,
            Some(_) if self.skips_names => word & !NAMED,
            Some(_) => word,
        }
    }

    pub fn takes(&self, word: u32) -> bool {
        let word = self.heard(word);
        let copies = match self.copies {
            Copies::None => false,
            Copies::Any => true,
            Copies::Bounded => word & BOUNDED != 0,
            Copies::BoundedAndNamed => word & NAMED != 0 && word & BOUNDED != 0,
        };
        self.word.is_none()
            || (copies || word >> COPIES_AT == 0)
                && (self.names.is_some() || word & NAMED == 0)
                && (self.counted.is_some_and(|c| c.list.is_some() || word & NAMED == 0) || word & BOUNDED == 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Mesh,
    Names(u32),
    Words,
    List,
}

pub fn triangle(reads: &Reads, word: u32, [group, thread]: [u32; 2], memory: &mut dyn FnMut(Of, u32) -> u32) -> Option<[u32; 3]> {
    let word = reads.heard(word);
    let power = word >> COPIES_AT;
    let (named, bounded) = (word & NAMED != 0, word & BOUNDED != 0);
    let first = group.wrapping_shl(power);
    let counted = if bounded && (named || power != 0) { memory(Of::Words, word << 2 & 0x1fff_fffc) } else { 0 };
    let limit = counted >> 15;
    let copies = match power {
        0 => 1,
        _ if bounded => first.wrapping_add(1 << power).min(limit).wrapping_sub(first),
        _ => 1 << power,
    };
    let (mut copy, mut of_the_copy, mut piece_of) = (0, thread, 0);
    if power != 0 {
        let row = memory(Of::Mesh, 12);
        let [vertices, each] = [0, 7].map(|at| (row >> at & 127) + 1);
        (copy, of_the_copy, piece_of) = (thread / each, thread % each, thread / vertices);
    }
    let n = first.wrapping_add(piece_of);
    let list = match (named, bounded) {
        (false, _) => None,
        (true, false) => Some((word & 0x3ff, word >> 6 & 0x1f_fff0)),
        (true, true) if counted & NO_NAMES == NO_NAMES => None,
        (true, true) => Some((memory(Of::List, LIST_AT), (counted & NO_NAMES) << 4)),
    };
    let name = list.map(|(list, from)| {
        let n = if bounded && power != 0 { n.min(limit.wrapping_sub(1)) } else { n };
        memory(Of::Names(list), from.wrapping_add(n)) as i32
    });
    let pieces = memory(Of::Mesh, 0) & 0x1_ffff;
    let piece = match name {
        Some(name) if name >= 0 || reads.names.is_some_and(|names| names.below_zero) => name as u32 & 0xffff,
        _ if reads.wraps => n.checked_rem(pieces)?,
        _ if n < pieces => n,
        _ => 0,
    };
    let of_piece = [0, 4].map(|at| memory(Of::Mesh, 12 + 16 * piece + at));
    let [vertices, triangles] = [0, 7].map(|at| (of_piece[0] >> at & 127) + 1);
    let whole = [vertices, triangles].map(|each| copies.checked_mul(each).filter(|n| (1..=MOST_IN_A_GROUP).contains(n)));
    if whole[0].is_none() || whole[1].is_none_or(|n| thread >= n) {
        return None;
    }
    let from = (of_piece[0] << 1 & 0x1_0000) | of_piece[1] >> 16;
    let corners = memory(Of::Mesh, 12 + 16 * pieces + 4 * (from + of_the_copy));
    Some([0, 7, 14].map(|at| (corners >> at & 127) + copy * vertices)).filter(|&c| apart(c))
}

fn apart([a, b, c]: [u32; 3]) -> bool {
    a != b && b != c && a != c
}

fn told_triangle(told: &Told, thread: u32) -> Option<[u32; 3]> {
    let [_, triangles] = told.counts?;
    let (at, corners) = told.corners?;
    (at == thread && thread < triangles).then_some(corners).filter(|&c| apart(c))
}

fn mix(mut z: u32) -> u32 {
    z = z.wrapping_add(0x9e37_79b9);
    z = (z ^ z >> 16).wrapping_mul(0x21f0_aaad);
    z = (z ^ z >> 15).wrapping_mul(0x735a_2d97);
    z ^ z >> 15
}

fn mostly_small(noise: u32) -> u32 {
    if noise >> 30 == 0 { noise } else { noise % 8 }
}

fn of_a_table(user: u32) -> u32 {
    (user + 1) << TABLE
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Heap(u32),
    Table(Entry),
}

fn slot_of(entry: Entry) -> u32 {
    (entry.user + 1) << SLOT | entry.entry
}

fn slot(number: u32) -> Slot {
    match number >> SLOT {
        0 => Slot::Heap(number),
        user => Slot::Table(Entry { user: user - 1, entry: number & ((1 << SLOT) - 1) }),
    }
}

type Touched = (Slot, Read, u32);

struct Tried<'a> {
    users: Vec<u32>,
    salt: u32,
    shifts: bool,
    touched: Vec<Touched>,
    content: Box<dyn FnMut(Slot, Read, u32) -> Option<u32> + 'a>,
}

impl Tried<'_> {
    fn shift(&self, slot: u32) -> u32 {
        if self.shifts { mix(self.salt ^ slot) % 1024 * 4 } else { 0 }
    }

    fn stray(&self, of: u32, at: u32) -> u32 {
        mostly_small(mix(self.salt.rotate_left(13) ^ mix(of ^ mix(at))))
    }

    fn read(&mut self, held: Held, read: Read, at: u32) -> u32 {
        match held {
            Held::Bound { class: CONSTANTS, space: USER_DATA_SPACE, register: 0 } => {
                self.users.get(at as usize / 4).copied().unwrap_or(0)
            }
            Held::Bound { class: CONSTANTS, space: ZERO_SPACE, .. } => 0,
            Held::Bound { class: VIEWS, space: VIEWS_SPACE, register } if register == u32::from(SLOT_TABLES) => {
                let at = at.wrapping_mul(8);
                let (user, entry) = (at >> TABLE, (at & ((1 << TABLE) - 1)) >> ENTRY);
                let inside = user != 0 && user as usize <= self.users.len() && entry < 1 << SLOT;
                if inside { slot_of(Entry { user: user - 1, entry }) } else { 0 }
            }
            Held::Bound { class: VIEWS, space: VIEWS_SPACE, register } if register == u32::from(SLOT_SHIFTS) => self.shift(at / 4),
            Held::Bound { class, space, register } => self.stray(class << 28 | space << 16 | register, at),
            Held::Other(call) => self.stray(!call, at),
            Held::Heap(number) => {
                let at = if read == Read::Raw { at.wrapping_sub(self.shift(number)) } else { at };
                self.touched.push((slot(number), read, at));
                (self.content)(slot(number), read, at).unwrap_or_else(|| self.stray(number, at))
            }
        }
    }
}

fn tried(walk: &mut Walk<'_>, tried: &mut Tried<'_>, [group, thread]: [u32; 2]) -> Option<Told> {
    tried.touched.clear();
    walk.told(Place { thread, group }, &mut |held, read, at| tried.read(held, read, at))
}

const PIECE: [u32; 2] = [23, 5];
const PLAIN: [u32; 3] = [0, 1, 2];
const LIST: u32 = 37;
const COUNTED: u32 = 5 << 15 | 3;

fn small_mesh(at: u32) -> u32 {
    match at {
        0 => 3,
        12 | 28 | 44 => PIECE[0] - 1 | PIECE[1] - 1 << 7,
        16 | 32 | 48 => (at - 16) / 16 * PIECE[0] | (at - 16) / 16 * PIECE[1] << 16,
        60..124 => 1 << 7 | 2 << 14,
        _ => 0,
    }
}

struct Search<'m> {
    walk: Walk<'m>,
    users: Vec<u32>,
}

impl Search<'_> {
    fn look(&mut self, word: Option<(u32, u32)>, mesh: Option<Entry>, thread: u32) -> Result<(Told, Vec<Touched>), Why> {
        let mut users = self.users.clone();
        if let Some((at, word)) = word {
            users[at as usize] = word;
        }
        let content = move |slot: Slot, read: Read, at: u32| match read {
            Read::Raw if mesh.is_some_and(|mesh| slot == Slot::Table(mesh)) => Some(small_mesh(at)),
            Read::Typed(_) => Some(1),
            Read::Raw if at == WORDS_LOOKED_AT * 4 => Some(COUNTED),
            Read::Raw | Read::Constants if at == LIST_AT => Some(LIST),
            _ => None,
        };
        let mut of = Tried { users, salt: 0x0c0a_57a1, shifts: false, touched: Vec::new(), content: Box::new(content) };
        let told = tried(&mut self.walk, &mut of, [0, thread]).ok_or("a wrapper that is not followed")?;
        Ok((told, of.touched))
    }

    fn says(&mut self, word: Option<(u32, u32)>, mesh: Entry, thread: u32) -> Result<Option<[u32; 3]>, Why> {
        Ok(told_triangle(&self.look(word, Some(mesh), thread)?.0, thread))
    }

    fn mesh(&mut self) -> Result<Entry, Why> {
        let mut seen = Vec::new();
        for (slot, read, _) in self.look(None, None, 0)?.1 {
            let Slot::Table(entry) = slot else { continue };
            if read != Read::Raw || seen.contains(&entry) {
                continue;
            }
            seen.push(entry);
            if self.says(None, entry, 0)? == Some(PLAIN) && self.says(None, entry, PIECE[1])?.is_none() {
                return Ok(entry);
            }
        }
        Err("a wrapper without a mesh as the others read theirs")
    }

    fn reads(&mut self) -> Result<Reads, Why> {
        let mesh = self.mesh()?;
        let mut reads =
            Reads { mesh, word: None, wraps: true, copies: Copies::None, names: None, skips_names: false, counted: None };
        let users = 0..self.users.len() as u32;
        let bounded = BOUNDED | WORDS_LOOKED_AT;
        let anyway = self.look(None, Some(mesh), 0)?.1;
        for (kind, word) in [NAMED, ONE_COPY].into_iter().flat_map(|kind| users.clone().map(move |word| (kind, word))) {
            let touched = self.look(Some((word, kind | bounded)), Some(mesh), 0)?.1;
            let elsewhere = |x: &&Touched| x.0 != Slot::Table(mesh);
            let of_a_word = |x: &&Touched| x.1 == Read::Raw && x.2 == WORDS_LOOKED_AT * 4 && !anyway.contains(x);
            let words = touched.iter().filter(elsewhere).find(of_a_word);
            let Some(&(Slot::Table(words), ..)) = words else { continue };
            let list = touched.iter().filter(elsewhere).find_map(|x| match x {
                (Slot::Table(list), read @ (Read::Constants | Read::Raw), at) if *list != words && at & !15 == LIST_AT & !15 => {
                    Some((*list, *read == Read::Constants))
                }
                _ => None,
            });
            reads.names = names(&touched, mesh);
            reads.counted = Some(Counted { words, list });
            reads.word = Some(word);
            break;
        }
        if reads.word.is_none() {
            for word in users.clone() {
                reads.names = names(&self.look(Some((word, NAMED | LIST)), Some(mesh), 0)?.1, mesh);
                if reads.names.is_some() {
                    reads.word = Some(word);
                    break;
                }
            }
        }
        let second = Some(PLAIN.map(|corner| corner + PIECE[0]));
        match reads.word {
            Some(word) if self.says(Some((word, ONE_COPY)), mesh, PIECE[1])? == second => reads.copies = Copies::Any,
            Some(word) if self.says(Some((word, ONE_COPY | bounded)), mesh, PIECE[1])? == second => reads.copies = Copies::Bounded,
            Some(word) if self.says(Some((word, ONE_COPY | NAMED | bounded)), mesh, PIECE[1])? == second => {
                reads.copies = Copies::BoundedAndNamed;
            }
            Some(_) => {}
            None => {
                for word in users {
                    if self.says(Some((word, ONE_COPY)), mesh, PIECE[1])? == second {
                        (reads.word, reads.copies) = (Some(word), Copies::Any);
                        break;
                    }
                }
            }
        }
        Ok(reads)
    }
}

fn names(touched: &[Touched], mesh: Entry) -> Option<Names> {
    touched.iter().filter(|x| x.0 != Slot::Table(mesh)).find_map(|&(slot, read, _)| {
        let user = match slot {
            Slot::Heap(LIST) => None,
            Slot::Table(Entry { user, entry: LIST }) => Some(user),
            _ => return None,
        };
        let kind = if let Read::Typed(kind) = read { Some(kind) } else { None };
        Some(Names { user, kind, below_zero: false })
    })
}

struct Case {
    salt: u32,
    word: u32,
    group: u32,
    pieces: u32,
    corners: u32,
    copies: u32,
    counted: u32,
}

impl Case {
    fn of(reads: &Reads, n: u32) -> Case {
        let salt = mix(0x5ca1_ab1e ^ n.wrapping_mul(0x0101_0101));
        let draw = |k: u32, below: u32| mix(salt ^ k.wrapping_mul(0x9e37_79b1)) % below;
        let copies = if reads.copies != Copies::None && draw(1, 3) == 0 { 1 + draw(2, 4) } else { 0 };
        let mut word = copies << COPIES_AT | draw(3, 1 << 20) << 4 & 0x7ff_ffff | draw(4, 16);
        if (reads.names.is_some() || reads.skips_names) && draw(5, 4) != 0 {
            word |= NAMED;
        }
        if reads.counted.is_some() && (draw(6, 2) == 0 || reads.copies == Copies::Bounded && copies != 0) {
            word |= BOUNDED;
        }
        if reads.copies == Copies::BoundedAndNamed && copies != 0 {
            word |= NAMED | BOUNDED;
        }
        for without in [NAMED, NAMED | BOUNDED] {
            if !reads.takes(word) {
                word &= !without;
            }
        }
        let group = draw(7, 40);
        let limit = (group << copies) + draw(8, (1 << copies) + 2);
        let from = if draw(9, 6) == 0 { NO_NAMES } else { draw(10, 0x7ffe) };
        Case {
            salt,
            word,
            group,
            pieces: if copies == 0 || draw(13, 3) == 0 { 1 + draw(11, 9) } else { 1 },
            corners: if copies == 0 { 3 + draw(12, 60) } else { 3 + draw(12, (100 >> copies) - 2) },
            copies,
            counted: limit << 15 | from,
        }
    }

    fn draw(&self, k: u32, below: u32) -> u32 {
        mix(self.salt.rotate_left(9) ^ k.wrapping_mul(0x85eb_ca6b)) % below
    }

    fn mesh(&self, at: u32) -> u32 {
        let rows = 12 + 16 * self.pieces;
        match at {
            0 => self.pieces | self.draw(0, 0x7fff) << 17,
            12.. if at < rows => {
                let (piece, k) = ((at - 12) / 16, (at - 12) % 16 / 4);
                let piece = if self.copies == 0 { piece } else { 0 };
                match k {
                    0 => {
                        let most = (MOST_IN_A_GROUP >> self.copies).max(self.corners);
                        let vertices = self.corners + self.draw(piece << 4 | 1, most - self.corners + 1);
                        let triangles = 1 + self.draw(piece << 4 | 2, MOST_IN_A_GROUP >> self.copies);
                        vertices - 1 | triangles - 1 << 7 | self.draw(piece << 4 | 3, 0x3_ffff) << 14
                    }
                    _ => mix(self.salt ^ at),
                }
            }
            _ if at >= rows => {
                let a = self.draw(at, self.corners);
                let b = (a + 1 + self.draw(at ^ 1, self.corners - 1)) % self.corners;
                let c = self.draw(at ^ 2, self.corners);
                a | b << 7 | c << 14 | self.draw(at ^ 3, 0x7ff) << 21
            }
            _ => mix(self.salt ^ at),
        }
    }

    fn name(&self, list: u32, at: u32) -> u32 {
        let h = self.draw(list.rotate_left(20) ^ at, u32::MAX);
        u32::from(h % 9 == 0) << 31 | (h & 0x7fff) << 16 | (h >> 15) % self.pieces
    }
}

fn agrees(walk: &mut Walk<'_>, reads: &Reads, threads: u32, users: &[u32]) -> Result<(), Why> {
    let mut seen = [0u32; 2];
    let of_tables = [
        Some(reads.mesh.user),
        reads.names.and_then(|names| names.user),
        reads.counted.map(|counted| counted.words.user),
        reads.counted.and_then(|counted| counted.list).map(|list| list.0.user),
    ];
    for n in 0..CASES {
        let case = Case::of(reads, n);
        let word_of = |(user, &table): (usize, &u32)| match Some(user as u32) {
            user if user == reads.word => case.word,
            user if of_tables.contains(&user) => table,
            _ => mostly_small(mix(case.salt ^ 0x3a5e ^ (user as u32) << 20)),
        };
        let users = users.iter().enumerate().map(word_of).collect();
        let list = case.draw(77, 0x3ff);
        let answered = |slot: Slot, read: Read, at: u32| match (slot, read) {
            (Slot::Table(entry), Read::Raw) if entry == reads.mesh => Some(case.mesh(at)),
            (Slot::Table(entry), Read::Raw) if reads.counted.is_some_and(|c| c.words == entry) => {
                (at == case.word << 2 & 0x1fff_fffc).then_some(case.counted)
            }
            (Slot::Table(entry), Read::Raw | Read::Constants)
                if reads.counted.is_some_and(|c| c.list == Some((entry, read == Read::Constants))) =>
            {
                (at == LIST_AT).then_some(list)
            }
            _ => {
                let (user, list) = match slot {
                    Slot::Heap(list) => (None, list),
                    Slot::Table(Entry { user, entry }) => (Some(user), entry),
                };
                let (kind, at) = if let Read::Typed(kind) = read { (Some(kind), at) } else { (None, at / 4) };
                reads.names.is_some_and(|names| (names.user, names.kind) == (user, kind)).then(|| case.name(list, at))
            }
        };
        let mut of = Tried { users, salt: case.salt, shifts: true, touched: Vec::new(), content: Box::new(answered) };
        for thread in [0, case.draw(90, threads), case.draw(91, threads), case.draw(92, 24)] {
            let told = tried(walk, &mut of, [case.group, thread]).ok_or("a wrapper that is not followed everywhere")?;
            let ours = triangle(reads, case.word, [case.group, thread], &mut |of, at| match of {
                Of::Mesh => case.mesh(at),
                Of::Names(list) => case.name(list, at),
                Of::Words => case.counted,
                Of::List => list,
            });
            if told_triangle(&told, thread) != ours {
                return Err("a wrapper that draws other triangles than the lists");
            }
            seen[usize::from(ours.is_some())] += 1;
        }
    }
    if seen[1] < CASES { Err("a wrapper that hardly draws") } else { Ok(()) }
}

pub(super) fn of(m: &Module, threads: u32, users: u32) -> Result<Reads, Why> {
    if users == 0 || users > MOST_USERS {
        return Err("a wrapper without its words");
    }
    let m = m.only_what_groups_ask();
    let users: Vec<u32> = (0..users).map(of_a_table).collect();
    let mut search = Search { walk: Walk::new(&m), users };
    let found = search.reads()?;
    let may_skip = found.word.is_some() && found.names.is_none();
    let mut why = Ok(());
    for skips_names in [true, false].into_iter().filter(|&skips| may_skip || !skips) {
        for (wraps, below_zero) in [(true, false), (false, true), (false, false), (true, true)] {
            let names = found.names.map(|names| Names { below_zero, ..names });
            let reads = Reads { wraps, names, skips_names, ..found };
            why = agrees(&mut search.walk, &reads, threads, &search.users);
            if why.is_ok() {
                return Ok(reads);
            }
        }
    }
    why.map(|()| found)
}

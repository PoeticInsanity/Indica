// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;

use super::*;
use crate::memory::buffer_objects::Object;
use crate::tape::Run;

pub(crate) const ROW: usize = 8;

const TAKEN: u64 = 1;
const UPLOAD: u64 = 1 << 1;
const OBJECT: u64 = 1 << 2;
const MADE: u64 = 1 << 3;
const LOOSE_ONE: u64 = 1 << 4;
const PENDING: u64 = 1 << 5;

const OWNED: u32 = 16;
const LENT: u32 = 17;
const FED: u32 = 18;
const UPLOADED: u32 = 19;
pub(crate) const MIRRORED: u32 = 20;

fn class(shadow: &Shadow) -> Option<u32> {
    if shadow.pieces || shadow.direct.is_some() {
        return None;
    }
    Some(if shadow.uploaded.is_some() {
        UPLOADED
    } else if shadow.fed {
        FED
    } else if shadow.taken {
        LENT
    } else if shadow.owned {
        OWNED
    } else {
        MIRRORED
    })
}

struct Copies {
    runs: Vec<Run>,
    owners: BTreeMap<usize, u32>,
}

impl Copies {
    fn owner(&mut self, shadow: &Arc<Shadow>) -> u64 {
        let Some(class) = class(shadow) else { return 0 };
        let next = self.runs.len() as u32 + 1;
        let owner = *self.owners.entry(Arc::as_ptr(shadow) as usize).or_insert(next);
        if owner == next {
            self.runs.push(Run {
                owner,
                class,
                flags: u32::from(shadow.writes_pending()),
                at: shadow.start,
                len: shadow.len,
                buffer: shadow.buffer.clone(),
                offset: shadow.base_offset(),
                unlike: true,
                kept: shadow.clone(),
            });
        }
        let pending = if shadow.writes_pending() { PENDING } else { 0 };
        u64::from(owner) << 32 | u64::from(class) | pending << 16
    }
}

pub(crate) fn rows() -> (Vec<u64>, Vec<Run>) {
    let mut words = Vec::new();
    let mut copies = Copies { runs: Vec::new(), owners: BTreeMap::new() };
    for (key, entry) in buffers().map() {
        let flag = |is: bool, bit: u64| if is { bit } else { 0 };
        let flags = flag(entry.taken, TAKEN)
            | flag(entry.upload, UPLOAD)
            | flag(entry.object.is_some(), OBJECT)
            | flag(entry.shadow.is_some(), MADE);
        words.extend([key.0, entry.end, key.1 as u64, flags]);
        words.extend(entry.object.as_ref().map_or([0; 3], |object| object.recorded()));
        words.push(entry.shadow.as_ref().map_or(0, |shadow| copies.owner(shadow)));
    }
    for (&(start, len), shadow) in LOOSE.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        words.extend([start, start + len, 0, LOOSE_ONE | MADE, 0, 0, 0, copies.owner(shadow)]);
    }
    (words, copies.runs)
}

pub(crate) fn loose_one(row: &[u64; ROW]) -> bool {
    row[3] & LOOSE_ONE != 0
}

pub(crate) fn class_words(class: &Registered) -> [u64; 4] {
    match class {
        Registered::Mirrored => [0; 4],
        Registered::Taken(data) => [TAKEN | if *data { UPLOAD } else { 0 }, 0, 0, 0],
        Registered::Uploaded(object) => {
            let [a, b, c] = object.recorded();
            [OBJECT, a, b, c]
        }
    }
}

fn class_of(flags: u64, object: [u64; 3]) -> Registered {
    if flags & OBJECT != 0 {
        Registered::Uploaded(Object::from_recorded(object))
    } else if flags & TAKEN != 0 {
        Registered::Taken(flags & UPLOAD != 0)
    } else {
        Registered::Mirrored
    }
}

fn stood(resource: usize, start: u64, end: u64, flags: u64, object: [u64; 3]) {
    if flags & TAKEN != 0 {
        crate::memory::regions::take(start as usize, (end - start) as usize);
    }
    insert(resource, start, end - start, class_of(flags, object));
}

static NOT_YET: AtomicBool = AtomicBool::new(false);

pub(crate) fn hold_back(on: bool) {
    NOT_YET.store(on, Ordering::Relaxed);
}

pub(super) fn held_back() -> bool {
    NOT_YET.load(Ordering::Relaxed)
}

pub(crate) fn stand(words: &[u64], live: impl Fn(u64) -> Option<u64>) -> [usize; 2] {
    let mut done = [0; 2];
    for row in words.as_chunks::<ROW>().0 {
        let [start, end, resource, flags, a, b, c, _] = *row;
        if flags & LOOSE_ONE != 0 {
            continue;
        }
        match if resource == 0 { Some(0) } else { live(resource) } {
            Some(resource) => stood(resource as usize, start, end, flags, [a, b, c]),
            None => done[1] += 1,
        }
        done[0] += 1;
    }
    done
}

pub(crate) fn meeting(words: &[u64], ranges: &[(usize, usize)]) -> Vec<u64> {
    let meets = |row: &[u64; ROW]| {
        let after = ranges.partition_point(|&(at, _)| (at as u64) < row[1]);
        after > 0 && (ranges[after - 1].0 + ranges[after - 1].1) as u64 > row[0]
    };
    words.as_chunks::<ROW>().0.iter().filter(|row| meets(row)).flatten().copied().collect()
}

pub(crate) fn fed(words: &[u64]) -> Vec<u64> {
    let fed = |row: &&[u64; ROW]| row[7] >> 32 != 0 && row[7] as u16 as u32 == FED;
    words.as_chunks::<ROW>().0.iter().filter(fed).flatten().copied().collect()
}

pub(crate) fn absent(words: &[u64], live: impl Fn(u64) -> Option<u64>) -> Vec<u64> {
    let table = buffers();
    let standing = |row: &[u64; ROW]| {
        let resource = if row[2] == 0 { Some(0) } else { live(row[2]) };
        loose_one(row) || resource.is_none_or(|resource| table.map().contains_key(&(row[0], resource as usize)))
    };
    words.as_chunks::<ROW>().0.iter().filter(|row| !standing(row)).flatten().copied().collect()
}

#[derive(Debug, Default)]
pub(crate) struct Made {
    pub(crate) copies: usize,
    pub(crate) otherwise: usize,
    pub(crate) bytes: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct Copy {
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) class: u32,
    flags: u64,
}

impl Copy {
    pub(crate) fn told(&self) -> bool {
        self.class != MIRRORED || self.flags & PENDING != 0
    }
}

pub(crate) fn owners(words: &[u64]) -> BTreeMap<u32, Copy> {
    let mut owners = BTreeMap::new();
    for row in words.as_chunks::<ROW>().0 {
        let [start, end, _, flags, .., of] = *row;
        let owner = (of >> 32) as u32;
        if owner != 0 {
            owners.entry(owner).or_insert(Copy { start, end, class: of as u16 as u32, flags: flags | (of >> 16 & 0xffff) });
        }
    }
    owners
}

pub(crate) fn range_at(at: u64) -> Option<[u64; 2]> {
    let table = buffers();
    let near = table.map().range(..=(at, usize::MAX)).rev().take(NEAR);
    near.map(|(key, entry)| [key.0, entry.end]).find(|&[_, end]| end > at)
}

const NEAR: usize = 64;

pub(crate) struct Making {
    owners: BTreeMap<u32, Copy>,
    parts: Vec<(u64, Vec<u8>)>,
    of: u32,
    again: bool,
    waiting: u64,
    pub(crate) made: Made,
}

const WAITING_MOST: u64 = 64 << 20;

impl Making {
    pub(crate) fn new(words: &[u64], again: bool) -> Making {
        Making { owners: owners(words), parts: Vec::new(), of: 0, again, waiting: 0, made: Made::default() }
    }

    pub(crate) fn of_these(&self, owner: u32) -> bool {
        self.owners.contains_key(&owner)
    }

    pub(crate) fn part(&mut self, owner: u32, at: u64, bytes: Vec<u8>) {
        if owner != self.of {
            self.give();
            self.of = owner;
        }
        self.parts.push((at, bytes));
    }

    pub(crate) fn finished(mut self) -> Made {
        self.give();
        for owner in std::mem::take(&mut self.owners).into_values() {
            self.make(owner, Vec::new());
        }
        self.made
    }

    fn sent_by_parts(&mut self, len: u64) {
        self.waiting += len;
        if self.waiting >= WAITING_MOST
            && let Some(host) = crate::host::host()
        {
            host.execute(&[]);
            crate::host::idle();
            if !self.again {
                crate::tape::contents_dropped();
            }
            self.waiting = 0;
        }
    }

    fn give(&mut self) {
        let parts = std::mem::take(&mut self.parts);
        if let Some(owner) = self.owners.remove(&self.of) {
            self.make(owner, parts);
        }
    }

    fn make(&mut self, copy: Copy, mut parts: Vec<(u64, Vec<u8>)>) {
        let Copy { start, end, class: wanted, flags } = copy;
        let given = copy.told();
        let swap = |parts: &mut Vec<(u64, Vec<u8>)>| {
            for (at, bytes) in parts.iter_mut().filter(|_| given) {
                unsafe { std::ptr::swap_nonoverlapping(*at as *mut u8, bytes.as_mut_ptr(), bytes.len()) };
            }
        };
        swap(&mut parts);
        let copy = if flags & LOOSE_ONE != 0 {
            loose(start, end, false, &mut Request::Read)
        } else {
            find(start, end - start)
        };
        let found = copy.as_ref().and_then(|copy| class(copy));
        let whole = matches!(found, Some(OWNED | LENT)) || self.again && found == Some(UPLOADED);
        if let Some(copy) = copy.filter(|copy| copy.start == start && whole) {
            owned_upload_locked(&copy, Upload::First);
            self.sent_by_parts(copy.len);
        } else if crate::tape::nothing_sent() {
            self.sent_by_parts(end - start);
        }
        if self.again && found == Some(FED) {
            crate::memory::fed_heap::recorded::sent_again(parts.iter().map(|(at, bytes)| (*at as usize, bytes.len())));
        }
        if given {
            self.made.bytes += parts.iter().map(|(_, bytes)| bytes.len() as u64).sum::<u64>();
        }
        self.made.copies += 1;
        self.made.otherwise += usize::from(found != Some(wanted));
        if wanted != MIRRORED {
            swap(&mut parts);
        }
    }
}

thread_local! {
    static GIVEN: RefCell<Vec<[u64; 6]>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn registered(words: [u64; 7]) {
    let [resource, start, end, flags, a, b, c] = words;
    if resource == 0 {
        stood(0, start, end, flags, [a, b, c]);
    } else {
        GIVEN.with_borrow_mut(|given| given.push([start, end, flags, a, b, c]));
    }
}

pub(super) fn given(at: u64, len: u64) -> Option<Registered> {
    let found = GIVEN.with_borrow_mut(|given| {
        let n = given.iter().position(|words| (words[0], words[1]) == (at, at + len))?;
        Some(given.remove(n))
    });
    let [start, _, flags, a, b, c] = found?;
    if flags & TAKEN != 0 {
        crate::memory::regions::take(start as usize, len as usize);
    }
    Some(class_of(flags, [a, b, c]))
}

pub(crate) fn object_at(start: u64) -> Option<Arc<Object>> {
    let table = buffers();
    table.map().range((start, 0)..=(start, usize::MAX)).find_map(|(_, entry)| entry.object.clone())
}

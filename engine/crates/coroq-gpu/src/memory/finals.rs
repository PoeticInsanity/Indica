// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release, fence};
use std::sync::{Arc, Mutex, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Class {
    Streamed = 0,
    WcHeap = 1,
}

#[cfg(feature = "diagnostics")]
pub(crate) const CLASSES: usize = 2;

pub(crate) struct Final {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) generation: u64,
    pub(crate) class: Class,
    pub(crate) origin: usize,
}

#[derive(Clone, Copy, Debug)]
struct ClassBounds {
    count: usize,
    min: usize,
    max: usize,
}

impl ClassBounds {
    const EMPTY: Self = Self { count: 0, min: usize::MAX, max: 0 };
}

struct FinalsTable {
    map: BTreeMap<usize, Arc<Final>>,
    classes: [ClassBounds; 2],
}

impl FinalsTable {
    const fn new() -> Self {
        Self { map: BTreeMap::new(), classes: [ClassBounds::EMPTY; 2] }
    }

    fn recompute_bounds(&mut self) {
        self.classes = [ClassBounds::EMPTY; 2];
        for f in self.map.values() {
            let c = &mut self.classes[f.class as usize];
            c.count += 1;
            c.min = c.min.min(f.start);
            c.max = c.max.max(f.end);
        }
    }

    fn note_removed(&mut self, gone: &[Arc<Final>]) {
        let mut removed = [0usize; 2];
        let mut min_gone = [None::<usize>; 2];
        let mut max_gone = [None::<usize>; 2];
        for f in gone {
            let i = f.class as usize;
            removed[i] += 1;
            if f.start == self.classes[i].min {
                min_gone[i] = Some(f.start);
            }
            if f.end == self.classes[i].max {
                max_gone[i] = Some(f.start);
            }
        }
        for class in [Class::Streamed, Class::WcHeap] {
            let i = class as usize;
            if removed[i] == 0 {
                continue;
            }
            let c = &mut self.classes[i];
            c.count -= removed[i];
            if c.count == 0 {
                *c = ClassBounds::EMPTY;
                continue;
            }
            if let Some(old) = min_gone[i] {
                c.min = self.map.range(old..).find(|(_, r)| r.class == class).map_or(usize::MAX, |(_, r)| r.start);
            }
            if let Some(old) = max_gone[i] {
                c.max = self.map.range(..old).rev().find(|(_, r)| r.class == class).map_or(0, |(_, r)| r.end);
            }
        }
    }

    fn remove_overlapping(&mut self, from: usize, to: usize) -> Vec<Arc<Final>> {
        let gone = overlapping(&self.map, from, to);
        if gone.is_empty() {
            return gone;
        }
        for f in &gone {
            self.map.remove(&f.start);
        }
        self.note_removed(&gone);
        gone
    }

    fn insert_replacing(&mut self, entry: Arc<Final>) -> Vec<Arc<Final>> {
        let gone = self.remove_overlapping(entry.start, entry.end);
        let (class, start, end) = (entry.class, entry.start, entry.end);
        if self.map.insert(start, entry).is_some() {
            self.recompute_bounds();
        } else {
            let c = &mut self.classes[class as usize];
            c.count += 1;
            c.min = c.min.min(start);
            c.max = c.max.max(end);
        }
        gone
    }

    fn remove_origin(&mut self, class: Class, origin: usize) -> Vec<Arc<Final>> {
        let starts: Vec<usize> = self
            .map
            .range(origin..)
            .take_while(|(_, f)| f.class == class && f.origin == origin)
            .map(|(&start, _)| start)
            .collect();
        let gone: Vec<Arc<Final>> = starts.iter().filter_map(|s| self.map.remove(s)).collect();
        if !gone.is_empty() {
            self.note_removed(&gone);
        }
        gone
    }
}

#[repr(align(64))]
struct FinalsFast {
    seq: AtomicU64,
    bounds: [[AtomicUsize; 3]; 2],
}

impl FinalsFast {
    const fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            bounds: [const { [AtomicUsize::new(0), AtomicUsize::new(usize::MAX), AtomicUsize::new(0)] }; 2],
        }
    }

    fn begin(&self) -> u64 {
        let s = self.seq.load(Relaxed);
        self.seq.store(s.wrapping_add(1), Relaxed);
        fence(Release);
        s
    }

    fn end(&self, s: u64, table: &FinalsTable) {
        for (to, c) in self.bounds.iter().zip(table.classes) {
            to[0].store(c.count, Relaxed);
            to[1].store(c.min, Relaxed);
            to[2].store(c.max, Relaxed);
        }
        self.seq.store(s.wrapping_add(2), Release);
    }

    #[inline]
    fn snapshot(&self) -> Option<[ClassBounds; 2]> {
        let s = self.seq.load(Acquire);
        if s & 1 != 0 {
            return None;
        }
        let read = |b: &[AtomicUsize; 3]| ClassBounds {
            count: b[0].load(Relaxed),
            min: b[1].load(Relaxed),
            max: b[2].load(Relaxed),
        };
        let classes = [read(&self.bounds[0]), read(&self.bounds[1])];
        fence(Acquire);
        (self.seq.load(Acquire) == s).then_some(classes)
    }
}

struct FinalsIndex {
    table: RwLock<FinalsTable>,
    fast: FinalsFast,
}

impl FinalsIndex {
    const fn new() -> Self {
        Self { table: RwLock::new(FinalsTable::new()), fast: FinalsFast::new() }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, FinalsTable> {
        self.table.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, FinalsTable> {
        self.table.write().unwrap_or_else(|e| e.into_inner())
    }

    #[inline]
    fn may_meet(&self, from: usize, to: usize) -> bool {
        if from >= to {
            return false;
        }
        let Some(classes) = self.fast.snapshot() else { return true };
        classes.iter().any(|c| c.count > 0 && from < c.max && to > c.min)
    }

    #[inline]
    fn may_meet_class(&self, class: Class, from: usize, to: usize) -> bool {
        if from >= to {
            return false;
        }
        let Some(classes) = self.fast.snapshot() else { return true };
        let c = classes[class as usize];
        c.count > 0 && from < c.max && to > c.min
    }

    #[inline]
    fn in_class(&self, class: Class, at: usize) -> bool {
        if !self.may_meet_class(class, at, at.saturating_add(1)) {
            return false;
        }
        self.read().map.range(..=at).next_back().is_some_and(|(_, f)| at < f.end && f.class == class)
    }

    fn insert_replacing(&self, entry: Arc<Final>) -> Vec<Arc<Final>> {
        let mut table = self.write();
        let s = self.fast.begin();
        let gone = table.insert_replacing(entry);
        self.fast.end(s, &table);
        gone
    }

    fn remove_overlapping(&self, from: usize, to: usize) -> Vec<Arc<Final>> {
        let mut table = self.write();
        if !has_overlapping(&table.map, from, to) {
            return Vec::new();
        }
        let s = self.fast.begin();
        let gone = table.remove_overlapping(from, to);
        self.fast.end(s, &table);
        gone
    }

    fn remove_origin(&self, class: Class, origin: usize) -> Vec<Arc<Final>> {
        let Some(classes) = self.fast.snapshot() else { return self.remove_origin_locked(class, origin) };
        let c = classes[class as usize];
        if c.count == 0 || origin > c.max {
            return Vec::new();
        }
        let first = |map: &BTreeMap<usize, Arc<Final>>| {
            map.range(origin..).next().is_some_and(|(_, f)| f.class == class && f.origin == origin)
        };
        if !first(&self.read().map) {
            return Vec::new();
        }
        self.remove_origin_locked(class, origin)
    }

    fn remove_origin_locked(&self, class: Class, origin: usize) -> Vec<Arc<Final>> {
        let mut table = self.write();
        if !table.map.range(origin..).next().is_some_and(|(_, f)| f.class == class && f.origin == origin) {
            return Vec::new();
        }
        let s = self.fast.begin();
        let gone = table.remove_origin(class, origin);
        self.fast.end(s, &table);
        gone
    }
}

static FINALS: FinalsIndex = FinalsIndex::new();
static GENERATION: AtomicU64 = AtomicU64::new(1);

fn finals() -> std::sync::RwLockReadGuard<'static, FinalsTable> {
    FINALS.read()
}

#[inline]
pub(crate) fn touches(from: usize, to: usize) -> bool {
    FINALS.may_meet(from, to)
}

#[inline]
fn has_overlapping(map: &BTreeMap<usize, Arc<Final>>, from: usize, to: usize) -> bool {
    map.range(..to).next_back().is_some_and(|(_, f)| f.end > from)
}

fn overlapping(map: &BTreeMap<usize, Arc<Final>>, from: usize, to: usize) -> Vec<Arc<Final>> {
    let mut v: Vec<Arc<Final>> =
        map.range(..to).rev().take_while(|(_, f)| f.end > from).map(|(_, f)| f.clone()).collect();
    v.reverse();
    v
}

enum SmallFinals {
    One(Arc<Final>),
    Many(Vec<Arc<Final>>),
}

impl SmallFinals {
    #[inline]
    fn as_slice(&self) -> &[Arc<Final>] {
        match self {
            SmallFinals::One(f) => std::slice::from_ref(f),
            SmallFinals::Many(v) => v.as_slice(),
        }
    }
}

fn overlapping_small(map: &BTreeMap<usize, Arc<Final>>, from: usize, to: usize) -> Option<SmallFinals> {
    if from >= to {
        return None;
    }
    let mut iter = map.range(..to).rev().take_while(|(_, f)| f.end > from);
    let first = iter.next()?.1.clone();
    let Some((_, second)) = iter.next() else {
        return Some(SmallFinals::One(first));
    };
    let mut v = Vec::with_capacity(4);
    v.push(first);
    v.push(second.clone());
    v.extend(iter.map(|(_, f)| f.clone()));
    v.reverse();
    Some(SmallFinals::Many(v))
}

#[inline]
pub(crate) fn in_class(class: Class, at: usize) -> bool {
    FINALS.in_class(class, at)
}

#[cfg(feature = "diagnostics")]
pub(crate) fn meeting(from: usize, to: usize) -> Vec<Arc<Final>> {
    if !touches(from, to) {
        return Vec::new();
    }
    overlapping(&finals().map, from, to)
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Ended {
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    Replaced,
    Released,
    ReleasedInMap,
    CopiedBack,
    Written,
    LockOpened,
    BufferReleased,
    Allocated,
}

#[cfg(feature = "diagnostics")]
pub(crate) const ENDS: usize = 8;

fn gone_for(gone: &[Arc<Final>], why: Ended) {
    #[cfg(feature = "diagnostics")]
    for f in gone {
        counts::gone(f.class, f.end - f.start);
        counts::ended(f.class, why);
        if f.class == Class::WcHeap && matches!(why, Ended::CopiedBack | Ended::Written) {
            crate::memory::wc_heap::final_ranges::ended_by_us(f);
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = (gone, why);
}

pub(crate) fn end(from: usize, to: usize, why: Ended) {
    if !touches(from, to) {
        return;
    }
    if !has_overlapping(&finals().map, from, to) {
        return;
    }
    crate::tape::note(crate::tape::Hook::FinalEnded, &[from as u64, to as u64, why as u64], &[]);
    let gone = FINALS.remove_overlapping(from, to);
    gone_for(&gone, why);
}

pub(crate) fn recorded() -> Vec<u64> {
    let table = finals();
    table.map.values().flat_map(|f| [f.class as u64, f.start as u64, f.end as u64, f.origin as u64]).collect()
}

fn class_of(word: u64) -> Class {
    if word == Class::Streamed as u64 { Class::Streamed } else { Class::WcHeap }
}

pub(crate) fn made_again([class, start, end, origin]: [u64; 4]) {
    make(class_of(class), start as usize, end as usize, origin as usize);
}

pub(crate) fn ended_again([from, to]: [u64; 2]) {
    end(from as usize, to as usize, Ended::Released);
}

pub(crate) fn origin_ended_again([class, origin]: [u64; 2]) {
    end_origin(class_of(class), origin as usize, Ended::Released);
}

pub(crate) fn end_origin(class: Class, origin: usize, why: Ended) {
    crate::tape::note(crate::tape::Hook::FinalOriginEnded, &[class as u64, origin as u64, why as u64], &[]);
    let gone = FINALS.remove_origin(class, origin);
    gone_for(&gone, why);
}

pub(crate) fn make(class: Class, start: usize, end: usize, origin: usize) -> u64 {
    crate::tape::note(crate::tape::Hook::Final, &[class as u64, start as u64, end as u64, origin as u64], &[]);
    let generation = GENERATION.fetch_add(1, Relaxed);
    let gone = FINALS.insert_replacing(Arc::new(Final { start, end, generation, class, origin }));
    gone_for(&gone, Ended::Replaced);
    #[cfg(feature = "diagnostics")]
    counts::made(class, end - start);
    generation
}

pub(crate) fn written(at: usize, len: usize, copy_back: bool) {
    if len == 0 {
        return;
    }
    let why = if copy_back { Ended::CopiedBack } else { Ended::Written };
    let to = at.saturating_add(len);
    end(at, to, why);
    if let Some(bound) = crate::memory::streamed::chunks::alias(at) {
        end(bound, bound.saturating_add(len), why);
    }
}

pub(crate) fn remapped(at: usize, len: usize) {
    #[cfg(feature = "diagnostics")]
    if touches(at, at.saturating_add(len)) {
        for f in overlapping(&finals().map, at, at.saturating_add(len)) {
            counts::add(f.class, counts::REMAPS, 1);
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = (at, len);
}

#[derive(Default)]
pub(crate) struct Held(Mutex<BTreeMap<usize, (u64, Vec<(usize, usize)>)>>);

impl Held {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<usize, (u64, Vec<(usize, usize)>)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn mark_batch(&self, uploaded: &[(usize, usize, &Arc<Final>)]) {
        let mut held = self.lock();
        for &(a, b, f) in uploaded {
            let entry = held.entry(f.start).or_insert_with(|| (f.generation, Vec::new()));
            if entry.0 != f.generation {
                continue;
            }
            merge_interval(&mut entry.1, a, b);
        }
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn holds(&self, f: &Final, a: usize, b: usize) -> usize {
        let held = self.lock();
        match held.get(&f.start) {
            Some((generation, parts)) if *generation == f.generation => {
                (b - a) - missing(parts, a, b).iter().map(|r| r.1 - r.0).sum::<usize>()
            }
            _ => 0,
        }
    }
}

fn merge_interval(parts: &mut Vec<(usize, usize)>, a: usize, b: usize) {
    if let Some(last) = parts.last_mut()
        && a >= last.0
    {
        if a <= last.1 {
            last.1 = last.1.max(b);
        } else {
            parts.push((a, b));
        }
        return;
    }
    parts.push((a, b));
    parts.sort_unstable();
    let mut write = 0usize;
    for read in 1..parts.len() {
        let (x, y) = parts[read];
        if x <= parts[write].1 {
            parts[write].1 = parts[write].1.max(y);
        } else {
            write += 1;
            parts[write] = (x, y);
        }
    }
    parts.truncate(write + 1);
}

fn missing(parts: &[(usize, usize)], a: usize, b: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = a;
    for &(x, y) in parts {
        if y <= at {
            continue;
        }
        if x >= b {
            break;
        }
        if x > at {
            out.push((at, x));
        }
        at = at.max(y);
        if at >= b {
            break;
        }
    }
    if at < b {
        out.push((at, b));
    }
    out
}

#[derive(Clone, Copy)]
pub(crate) enum Path {
    Refresh,
    BySize,
}

pub(crate) fn refresh(
    held: &Held,
    from: usize,
    to: usize,
    path: Path,
    mut copy: impl FnMut(usize, usize) -> usize,
) -> Option<(Vec<(usize, usize)>, usize)> {
    if !touches(from, to) {
        return None;
    }
    let found = overlapping_small(&finals().map, from, to)?;
    let finals = found.as_slice();
    let mut plain = Vec::new();
    let mut upload: Vec<(usize, usize, &Arc<Final>)> = Vec::new();
    #[cfg(feature = "diagnostics")]
    let mut skipped = [0usize; CLASSES];
    {
        let mut h = held.lock();
        let stale: Vec<usize> = h
            .range(from..to)
            .filter(|&(&start, &(generation, _))| {
                !finals.binary_search_by_key(&start, |f| f.start).is_ok_and(|i| finals[i].generation == generation)
            })
            .map(|(&start, _)| start)
            .collect();
        for start in stale {
            h.remove(&start);
        }
        let mut at = from;
        for f in finals {
            let (a, b) = (f.start.max(from), f.end.min(to));
            if at < a {
                plain.push((at, a));
            }
            let entry = h.entry(f.start).or_insert_with(|| (f.generation, Vec::new()));
            if entry.0 != f.generation {
                *entry = (f.generation, Vec::new());
            }
            let wanted = missing(&entry.1, a, b);
            #[cfg(feature = "diagnostics")]
            {
                let taking: usize = wanted.iter().map(|r| r.1 - r.0).sum();
                if taking < b - a {
                    skipped[f.class as usize] += b - a - taking;
                }
            }
            upload.extend(wanted.into_iter().map(|(x, y)| (x, y, f)));
            at = b;
        }
        if at < to {
            plain.push((at, to));
        }
    }
    let mut copied = 0;
    for &(a, b, f) in &upload {
        copied += copy(a, b);
        #[cfg(feature = "diagnostics")]
        counts::uploaded(f.class, path, b - a);
        #[cfg(not(feature = "diagnostics"))]
        let _ = f;
    }
    if !upload.is_empty() {
        held.mark_batch(&upload);
    }
    #[cfg(feature = "diagnostics")]
    {
        let nothing_else = upload.is_empty() && plain.is_empty();
        let mut met = [false; CLASSES];
        for f in finals {
            met[f.class as usize] = true;
        }
        for class in [Class::Streamed, Class::WcHeap] {
            if met[class as usize] {
                counts::skipped(class, path, skipped[class as usize], nothing_else);
            }
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = path;
    Some((plain, copied))
}

#[cfg(feature = "diagnostics")]
pub(crate) fn view_bound(at: usize, len: usize) {
    let end = at.saturating_add(len.max(1));
    let over: Vec<Arc<Final>> = if touches(at, end) {
        overlapping(&finals().map, at, end).into_iter().filter(|f| f.class == Class::Streamed).collect()
    } else {
        Vec::new()
    };
    let which = match over.as_slice() {
        [] => counts::VIEWS_OUTSIDE,
        [f] if f.start <= at && end <= f.end => counts::VIEWS_INSIDE,
        _ => counts::VIEWS_PARTLY,
    };
    counts::add(Class::Streamed, which, 1);
}

#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Reader {
    Other = 0,
    Refresh,
    BySize,
    Once,
    Check,
}

#[cfg(feature = "diagnostics")]
pub(crate) const READERS: usize = 5;

#[cfg(feature = "diagnostics")]
thread_local! {
    static READING: std::cell::Cell<Reader> = const { std::cell::Cell::new(Reader::Other) };
}

#[cfg(feature = "diagnostics")]
pub(crate) fn reading(reader: Reader) {
    READING.set(reader);
}

#[cfg(feature = "diagnostics")]
pub(crate) fn read(from: usize, len: usize) {
    let reader = READING.replace(Reader::Other);
    let to = from.saturating_add(len);
    if !touches(from, to) {
        return;
    }
    for f in overlapping(&finals().map, from, to) {
        counts::add(f.class, counts::READ_INSIDE + reader as usize, (f.end.min(to) - f.start.max(from)) as u64);
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) mod counts {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use super::{CLASSES, Class, ENDS, Ended, Path, READERS};

    static NOW: [[AtomicU64; 2]; CLASSES] = [const { [const { AtomicU64::new(0) }; 2] }; CLASSES];

    pub(crate) const MADE: usize = 0;
    pub(crate) const MADE_BYTES: usize = 1;
    pub(crate) const ENDED: usize = 2;
    pub(crate) const REMAPS: usize = ENDED + ENDS;
    pub(crate) const SKIPS: usize = REMAPS + 1;
    pub(crate) const SKIP_BYTES: usize = SKIPS + 2;
    pub(crate) const SKIPPED_WHOLE: usize = SKIP_BYTES + 2;
    pub(crate) const UPLOADS: usize = SKIPPED_WHOLE + 2;
    pub(crate) const UPLOAD_BYTES: usize = UPLOADS + 2;
    pub(crate) const VIEWS_INSIDE: usize = UPLOAD_BYTES + 2;
    pub(crate) const VIEWS_PARTLY: usize = VIEWS_INSIDE + 1;
    pub(crate) const VIEWS_OUTSIDE: usize = VIEWS_PARTLY + 1;
    pub(crate) const READ_INSIDE: usize = VIEWS_OUTSIDE + 1;
    pub(crate) const N: usize = READ_INSIDE + READERS;

    static FRAME: [[AtomicU64; N]; CLASSES] = [const { [const { AtomicU64::new(0) }; N] }; CLASSES];
    static EVER: [[AtomicU64; 1]; CLASSES] = [const { [const { AtomicU64::new(0) }; 1] }; CLASSES];
    pub(crate) const EVER_COPIED_BACK: usize = 0;

    pub(crate) fn add(class: Class, what: usize, n: u64) {
        FRAME[class as usize][what].fetch_add(n, Relaxed);
    }

    pub(crate) fn take(class: Class) -> [u64; N] {
        std::array::from_fn(|i| FRAME[class as usize][i].swap(0, Relaxed))
    }

    pub(crate) fn now(class: Class) -> (u64, u64) {
        (NOW[class as usize][0].load(Relaxed), NOW[class as usize][1].load(Relaxed))
    }

    pub(crate) fn ever(class: Class, what: usize) -> u64 {
        EVER[class as usize][what].load(Relaxed)
    }

    fn ever_add(class: Class, what: usize) {
        EVER[class as usize][what].fetch_add(1, Relaxed);
    }

    pub(super) fn made(class: Class, size: usize) {
        add(class, MADE, 1);
        add(class, MADE_BYTES, size as u64);
        NOW[class as usize][0].fetch_add(1, Relaxed);
        NOW[class as usize][1].fetch_add(size as u64, Relaxed);
    }

    pub(super) fn gone(class: Class, size: usize) {
        NOW[class as usize][0].fetch_sub(1, Relaxed);
        NOW[class as usize][1].fetch_sub(size as u64, Relaxed);
    }

    pub(super) fn ended(class: Class, why: Ended) {
        add(class, ENDED + why as usize, 1);
        if matches!(why, Ended::CopiedBack) {
            ever_add(class, EVER_COPIED_BACK);
        }
    }

    pub(super) fn skipped(class: Class, path: Path, bytes: usize, whole: bool) {
        if bytes > 0 {
            add(class, SKIPS + path as usize, 1);
            add(class, SKIP_BYTES + path as usize, bytes as u64);
        }
        if whole {
            add(class, SKIPPED_WHOLE + path as usize, 1);
        }
    }

    pub(super) fn uploaded(class: Class, path: Path, bytes: usize) {
        add(class, UPLOADS + path as usize, 1);
        add(class, UPLOAD_BYTES + path as usize, bytes as u64);
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    crate::memory::streamed::chunks::report(frames);
    crate::memory::wc_heap::final_ranges::report(frames);
}

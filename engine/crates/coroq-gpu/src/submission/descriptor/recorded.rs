// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::*;

const NOT_LIVE: u32 = 9;

fn pair(value: u64) -> [u32; 2] {
    [value as u32, (value >> 32) as u32]
}

fn described<const N: usize>(desc: &Option<[u32; N]>) -> impl Iterator<Item = u32> {
    [u32::from(desc.is_some())].into_iter().chain(desc.unwrap_or([0; N]))
}

fn written(view: &View, out: &mut Vec<u32>) {
    match view {
        View::Constant(address, size) => {
            out.push(0);
            out.extend(pair(*address));
            out.push(*size);
        }
        View::Shader(resource, desc) => {
            out.push(1);
            out.extend(pair(*resource as u64));
            out.extend(described(desc));
        }
        View::Unordered(resource, counter, desc) => {
            out.push(2);
            out.extend(pair(*resource as u64));
            out.extend(pair(*counter as u64));
            out.extend(described(desc));
        }
        View::Sampler(words) => {
            out.push(3);
            out.extend(words);
        }
        View::ConsoleSampler(words) => {
            out.push(4);
            out.extend(words);
        }
        View::Placed(unordered, resource, desc) => {
            out.push(5);
            out.push(u32::from(*unordered));
            out.extend(resource);
            out.extend(desc);
        }
    }
}

struct Words<'a>(&'a [u32]);

impl Words<'_> {
    fn next(&mut self) -> Option<u32> {
        let (&first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(first)
    }

    fn some<const N: usize>(&mut self) -> Option<[u32; N]> {
        let (first, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*first)
    }

    fn long(&mut self) -> Option<u64> {
        let [low, high] = self.some::<2>()?;
        Some(u64::from(low) | u64::from(high) << 32)
    }

    fn described<const N: usize>(&mut self) -> Option<Option<[u32; N]>> {
        let is = self.next()? != 0;
        let desc = self.some::<N>()?;
        Some(is.then_some(desc))
    }
}

pub(crate) struct Imported {
    pub(crate) views: usize,
    pub(crate) lost: usize,
}

fn read(kind: u32, words: &mut Words, live: &impl Fn(u64) -> Option<u64>) -> Option<Option<View>> {
    let object = |address: u64| if address == 0 { Some(0) } else { live(address).map(|a| a as usize) };
    Some(match kind {
        0 => Some(View::Constant(words.long()?, words.next()?)),
        1 => {
            let resource = object(words.long()?);
            let desc = words.described()?;
            resource.map(|r| View::Shader(r, desc))
        }
        2 => {
            let (resource, counter) = (object(words.long()?), object(words.long()?));
            let desc = words.described()?;
            resource.zip(counter).map(|(r, c)| View::Unordered(r, c, desc))
        }
        3 => Some(View::Sampler(words.some()?)),
        4 => Some(View::ConsoleSampler(words.some()?)),
        5 => Some(View::Placed(words.next()? != 0, words.some()?, words.some()?)),
        _ => None,
    })
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn words_in(bytes: &[u8]) -> Vec<u32> {
    bytes.chunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().unwrap_or_default())).collect()
}

pub(crate) fn views_out() -> Vec<u8> {
    let views = VIEWS.read().unwrap_or_else(|e| e.into_inner());
    let mut out = vec![views.list.len() as u32, views.free.len() as u32];
    out.extend(&views.free);
    for (i, (view, generation)) in views.list.iter().enumerate() {
        out.push(*generation);
        if views.index.get(view) == Some(&(i as u32)) {
            written(view, &mut out);
        } else {
            out.push(NOT_LIVE);
        }
    }
    bytes(&out)
}

pub(crate) fn views_in(bytes: &[u8], live: impl Fn(u64) -> Option<u64>) -> Option<Imported> {
    let words = words_in(bytes);
    let mut words = Words(&words);
    let (len, free) = (words.next()?, words.next()?);
    let free: Vec<u32> = (0..free).map(|_| words.next()).collect::<Option<_>>()?;
    let mut views = views_mut();
    let mut ended = ENDED.lock().unwrap_or_else(|e| e.into_inner());
    let mut found = Imported { views: 0, lost: 0 };
    for i in 0..len {
        let (generation, kind) = (words.next()?, words.next()?);
        let view = if kind == NOT_LIVE { None } else { read(kind, &mut words, &live)? };
        found.lost += usize::from(kind != NOT_LIVE && view.is_none());
        match view {
            Some(view) => {
                views.stand(i, generation, view, &mut ended);
                found.views += 1;
            }
            None => views.vacate(i, generation, &mut ended),
        }
    }
    for i in len..views.list.len() as u32 {
        let next = views.list[i as usize].1;
        views.vacate(i, next, &mut ended);
    }
    let spare: Vec<u32> = (len..views.list.len() as u32).collect();
    views.free = spare.into_iter().chain(free).collect();
    Some(found)
}

pub(crate) fn viewed() -> Vec<usize> {
    VIEWS.read().unwrap_or_else(|e| e.into_inner()).by_resource.keys().copied().collect()
}

pub(crate) fn shapes_out() -> Vec<u8> {
    let shapes = VIEWS.read().unwrap_or_else(|e| e.into_inner()).shapes;
    let mut out = Vec::with_capacity(shapes * 29);
    for (unordered, resource, desc) in (0..shapes).map_while(shape_at) {
        out.push(u32::from(*unordered));
        out.extend(resource);
        out.extend(desc);
    }
    bytes(&out)
}

pub(crate) fn shapes_in(bytes: &[u8]) -> bool {
    let words = words_in(bytes);
    let mut words = Words(&words);
    let mut views = views_mut();
    let mut n = 0;
    while let (Some(unordered), Some(resource), Some(desc)) = (words.next(), words.some(), words.some()) {
        let shape = (unordered != 0, resource, desc);
        let h = shape_hash(&shape);
        if views.shape(shape, h) != Some(n) {
            return false;
        }
        n += 1;
    }
    true
}

thread_local! {
    static GIVEN: Cell<Option<[u32; 2]>> = const { Cell::new(None) };
}

static PUT_ELSEWHERE: AtomicU32 = AtomicU32::new(0);

pub(crate) fn give(words: Option<u64>) {
    GIVEN.set(words.map(pair));
}

pub(crate) fn put_elsewhere() -> u32 {
    PUT_ELSEWHERE.swap(0, Relaxed)
}

pub(super) fn entry_words(view: View) -> [u32; 2] {
    if crate::tape::replaying()
        && let Some([i, generation]) = GIVEN.take().filter(|w| w[1] >> KIND_SHIFT == 0 && w[1] != 0)
    {
        let mut views = views_mut();
        let mut ended = ENDED.lock().unwrap_or_else(|e| e.into_inner());
        views.stand(i, generation, view, &mut ended);
        return [i, generation];
    }
    views_mut().entry(view)
}

type Log = std::collections::VecDeque<(u64, u32)>;

impl Views {
    fn holds(&self, i: u32) -> bool {
        self.list.get(i as usize).is_some_and(|(view, _)| self.index.get(view) == Some(&i))
    }

    fn vacate(&mut self, i: u32, next: u32, ended: &mut Log) {
        self.reach(i);
        if self.holds(i) {
            let (view, generation) = self.list[i as usize].clone();
            self.index.remove(&view);
            let kind = entry_kind(&view);
            self.kinds[kind] = self.kinds[kind].saturating_sub(1);
            self.free.push(i);
            note_ended(ended, i);
            stage::forgot(i, generation);
        }
        self.list[i as usize].1 = next;
        note_standing(i, next);
    }

    fn reach(&mut self, i: u32) {
        while self.list.len() <= i as usize {
            let n = self.list.len() as u32;
            self.list.push((View::Constant(0, 0), 1));
            self.read.push(AtomicU32::new(0));
            self.free.push(n);
            note_standing(n, 1);
        }
    }

    fn stand(&mut self, i: u32, generation: u32, view: View, ended: &mut Log) {
        self.reach(i);
        if self.index.get(&view) == Some(&i) && self.list[i as usize].1 == generation {
            return;
        }
        if let Some(&other) = self.index.get(&view)
            && other != i
        {
            PUT_ELSEWHERE.fetch_add(1, Relaxed);
            let next = (self.list[other as usize].1 + 1) & GENERATIONS;
            self.vacate(other, next.max(1), ended);
        }
        self.vacate(i, generation, ended);
        if let Some(at) = self.free.iter().rposition(|&f| f == i) {
            self.free.remove(at);
        }
        stage::stands(i, generation);
        self.read[i as usize].store(use_frame() as u32, Relaxed);
        for r in view.resources().into_iter().filter(|&r| r != 0) {
            self.by_resource.entry(r).or_default().push(i);
        }
        let kind = entry_kind(&view);
        self.kinds[kind] += 1;
        if ownerless_kind(kind) {
            self.ownerless.made(i);
        }
        self.list[i as usize].0 = view.clone();
        self.index.insert(view, i);
    }
}

pub(crate) fn kept_views_cleared() {
    kept_views::cleared();
}

pub(crate) fn kept_views_cleared_here() {
    kept_views::cleared_here();
}

pub(crate) fn uncarried(bytes: &mut [u8]) {
    let word = |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
    let mut at = 0;
    while at + 12 <= bytes.len() {
        if word(bytes, at) != VIEW_TAG {
            at += 4;
            continue;
        }
        if word(bytes, at + 8) >> KIND_SHIFT >= PLACED {
            let end = (at + 32).min(bytes.len());
            bytes[at + 12..end].fill(0);
        }
        at += 12;
    }
}

pub(crate) fn heap_shown_again(this: This) -> [usize; 2] {
    let heap = heap(this);
    let step = u64::from(increment(heap.desc.kind).unwrap_or(0));
    let mut shown = [0; 2];
    if step == 0 || !matches!(heap.desc.kind, VIEWS_KIND | SAMPLERS) {
        return shown;
    }
    for handle in (0..u64::from(shown_by(heap))).map(|n| heap.start + n * step) {
        if let Some(is) = slot_shown_again(handle) {
            shown[usize::from(!is)] += 1;
        }
    }
    shown
}

fn shown_by(heap: &Heap) -> u32 {
    heap.host().map_or(heap.desc.count, |host| host.count().min(heap.desc.count))
}

fn slot_shown_again(handle: u64) -> Option<bool> {
    if unsafe { (handle as *const u32).read_unaligned() } != VIEW_TAG {
        return None;
    }
    let Some(view) = view(handle) else { return Some(false) };
    match view {
        View::Placed(false, resource, desc) if crate::textures::events::recorded::takes(&view) => {
            event_record(handle, View::Placed(false, resource, desc));
        }
        View::Placed(false, resource, desc) => create_placed_srv(std::ptr::null(), &resource, &desc, handle),
        View::Placed(true, resource, desc) => create_placed_uav(std::ptr::null(), &resource, &desc, handle),
        view => record(handle, view),
    }
    Some(true)
}

pub(crate) fn texture_shown(resource: *const [u32; 14], desc: *const [u32; 16]) -> Option<(usize, usize)> {
    let (resource, desc) = placed_read(false, words(resource)?, words(desc)?);
    crate::textures::events::recorded::read_from(&resource, &desc)
}

pub(crate) fn heap_memory(this: This) -> (usize, usize) {
    let heap = heap(this);
    let len = u64::from(increment(heap.desc.kind).unwrap_or(0)) * u64::from(heap.desc.count);
    (heap.start as usize, len as usize)
}

pub(crate) fn page_compared(this: This, at: usize, page: &[u8], live: impl Fn(u64) -> Option<u64>) -> [usize; 2] {
    const TARGET: usize = size_of::<RtvRecord>();
    const NAMES: usize = 12;
    let heap = heap(this);
    let mut slots = [0; 2];
    let Some(step) = increment(heap.desc.kind).map(|step| step as usize) else { return slots };
    let views = matches!(heap.desc.kind, VIEWS_KIND | SAMPLERS);
    let (start, len) = heap_memory(this);
    let first = at.max(start).next_multiple_of(step);
    let shown = start + step * shown_by(heap) as usize;
    let used = if views { NAMES } else { TARGET };
    for handle in (first..(at + page.len()).min(start + len)).step_by(step) {
        let Some(recorded) = page.get(handle - at..handle - at + used) else { continue };
        let tag = u32::from_le_bytes(recorded[..4].try_into().unwrap_or_default());
        let mut wanted = [0u8; TARGET];
        wanted[..used].copy_from_slice(recorded);
        if !views {
            let of = u64::from_le_bytes(wanted[8..16].try_into().unwrap_or_default());
            let resource = if of == 0 { Some(0) } else { live(of) };
            let Some(resource) = resource else { continue };
            wanted[8..16].copy_from_slice(&resource.to_le_bytes());
        }
        slots[0] += 1;
        let there = unsafe { std::slice::from_raw_parts_mut(handle as *mut u8, used) };
        if there == &wanted[..used] || !matches!(tag, VIEW_TAG | RTV_TAG | DSV_TAG) {
            continue;
        }
        there.copy_from_slice(&wanted[..used]);
        if views && handle < shown {
            slot_shown_again(handle as u64);
        }
        slots[1] += 1;
    }
    slots
}

pub(crate) fn targets_given(this: This, live: impl Fn(u64) -> Option<u64>) -> [usize; 2] {
    let heap = heap(this);
    let step = u64::from(increment(heap.desc.kind).unwrap_or(0));
    let mut given = [0; 2];
    if step == 0 || matches!(heap.desc.kind, VIEWS_KIND | SAMPLERS) {
        return given;
    }
    for at in (0..u64::from(heap.desc.count)).map(|n| (heap.start + n * step) as *mut RtvRecord) {
        let mut record = unsafe { at.read_unaligned() };
        if (record.tag != RTV_TAG && record.tag != DSV_TAG) || record.resource.is_null() {
            continue;
        }
        let resource = live(record.resource as u64);
        given[usize::from(resource.is_none())] += 1;
        record.resource = resource.unwrap_or(0) as This;
        unsafe { at.write_unaligned(record) };
    }
    given
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_are_written_and_read_as_they_are() {
        let views = [
            View::Constant(0x12_3456_7800, 512),
            View::Shader(0x7000, None),
            View::Unordered(0x7000, 0x8000, Some([7; 10])),
            View::Sampler([3; 13]),
            View::ConsoleSampler([4; 27]),
            View::Placed(true, [5; 14], [6; 16]),
        ];
        let mut out = Vec::new();
        views.iter().for_each(|view| written(view, &mut out));
        let mut words = Words(&out);
        for view in views {
            let kind = words.next().expect("a kind");
            assert_eq!(read(kind, &mut words, &|a| Some(a)), Some(Some(view)));
        }
        assert!(words.0.is_empty());
        let mut lost = Vec::new();
        written(&View::Shader(0x7000, Some([1; 10])), &mut lost);
        assert_eq!(read(1, &mut Words(&lost[1..]), &|_| None), Some(None));
    }

    #[test]
    fn carried_words_of_placed_views_alone_are_cleared() {
        let record = |kind: u32| [VIEW_TAG, 5, kind << KIND_SHIFT | 3, 11, 12, 13, 14, 15];
        let samplers = [VIEW_TAG, 5, 3, 11, VIEW_TAG, 6, 4, 11];
        let all = [record(0), record(PLACED), samplers, record(MIP), record(CONSTANT)];
        let mut read = bytes(&all.concat());
        uncarried(&mut read);
        let cleared = |kind: u32| [VIEW_TAG, 5, kind << KIND_SHIFT | 3, 0, 0, 0, 0, 0];
        assert_eq!(words_in(&read), [record(0), cleared(PLACED), samplers, cleared(MIP), record(CONSTANT)].concat());
    }
}

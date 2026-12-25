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

const NAME: usize = 12;
const RECORD: usize = 32;
const TARGET: usize = size_of::<RtvRecord>();

fn tag_of(slot: &[u8]) -> Option<u32> {
    slot.first_chunk().map(|tag| u32::from_le_bytes(*tag))
}

fn record_in(slot: &[u8]) -> Option<Record> {
    let slot = slot.first_chunk::<RECORD>().filter(|slot| tag_of(*slot) == Some(VIEW_TAG))?;
    Some(Record::of(&std::array::from_fn(|n| u32::from_le_bytes([slot[4 * n], slot[4 * n + 1], slot[4 * n + 2], slot[4 * n + 3]]))))
}

fn record_to(record: &Record, slot: &mut [u8]) {
    for (to, word) in slot.chunks_exact_mut(4).zip(record.words()) {
        to.copy_from_slice(&word.to_le_bytes());
    }
}

fn each_record(bytes: &mut [u8], change: impl Fn(&Record) -> Option<Record>) {
    let mut at = 0;
    while at + RECORD <= bytes.len() {
        let Some(record) = record_in(&bytes[at..]) else {
            at += size_of::<u32>();
            continue;
        };
        if let Some(record) = change(&record) {
            record_to(&record, &mut bytes[at..at + RECORD]);
        }
        at += NAME;
    }
}

pub(crate) fn uncarried(bytes: &mut [u8]) {
    each_record(bytes, |record| stage::recorded::carries(record).then(|| stage::recorded::uncarried(record)));
}

pub(crate) fn alike(then: &[u8], now: &[u8]) -> bool {
    let names = |bytes: &[u8]| {
        let mut bytes = smallvec::SmallVec::<[u8; 64]>::from_slice(bytes);
        each_record(&mut bytes, |record| stage::recorded::carries(record).then(|| Record { carried: [0; 5], ..*record }));
        bytes
    };
    then == now || names(then) == names(now)
}

pub(crate) fn own_bytes(step: usize, slot: &[u8]) -> usize {
    match tag_of(slot) {
        Some(VIEW_TAG) if slot.len() < step => slot.len(),
        Some(VIEW_TAG) if record_in(slot).is_some_and(|record| stage::recorded::as_written(&record)) => RECORD,
        Some(VIEW_TAG) => NAME,
        Some(RTV_TAG | DSV_TAG) => TARGET.min(slot.len()),
        _ => 0,
    }
}

pub(crate) fn own_bytes_once_given_back(step: usize, slot: &[u8]) -> usize {
    if tag_of(slot) == Some(VIEW_TAG) { 0 } else { own_bytes(step, slot) }
}

pub(crate) fn slots_again(table: u64, slots: &[u8]) {
    for (n, slot) in slots.as_chunks::<RECORD>().0.iter().enumerate() {
        let mut slot = *slot;
        if let Some(record) = record_in(&slot).filter(stage::recorded::carries) {
            record_to(&stage::recorded::carried_here(&record), &mut slot);
        }
        unsafe { (table as *mut [u8; RECORD]).add(n).write_unaligned(slot) };
    }
    crate::memory::fed_heap::frame_pages::table_filled_again(table, slots.len());
}

pub(crate) fn heap_shown_again(this: This) -> [usize; 2] {
    let heap = heap(this);
    let step = u64::from(increment(heap.desc.kind).unwrap_or(0));
    let mut shown = [0; 2];
    if step == 0 || !matches!(heap.desc.kind, VIEWS_KIND | SAMPLERS) {
        return shown;
    }
    for handle in (0..u64::from(shown_by(heap))).map(|n| heap.start + n * step) {
        if let Some(is) = slot_shown_again(handle, step as usize) {
            shown[usize::from(!is)] += 1;
        }
    }
    shown
}

fn shown_by(heap: &Heap) -> u32 {
    heap.host().map_or(heap.desc.count, |host| host.count().min(heap.desc.count))
}

fn slot_shown_again(handle: u64, step: usize) -> Option<bool> {
    let slot = unsafe { std::slice::from_raw_parts_mut(handle as *mut u8, step) };
    if tag_of(slot) != Some(VIEW_TAG) {
        return None;
    }
    let of_the_title = slot[own_bytes(step, slot)..].to_vec();
    let is = view(handle).map(|view| view_shown_again(handle, view)).is_some();
    slot[step - of_the_title.len()..].copy_from_slice(&of_the_title);
    Some(is)
}

fn view_shown_again(handle: u64, view: View) {
    match view {
        View::Placed(false, resource, desc) if crate::textures::events::recorded::takes(&view) => {
            event_record(handle, View::Placed(false, resource, desc));
        }
        View::Placed(false, resource, desc) => create_placed_srv(std::ptr::null(), &resource, &desc, handle),
        View::Placed(true, resource, desc) => create_placed_uav(std::ptr::null(), &resource, &desc, handle),
        view => record(handle, view),
    }
}

pub(crate) fn texture_shown(resource: *const [u32; 14], desc: *const [u32; 16]) -> Option<(usize, usize)> {
    let (resource, desc) = placed_read(false, words(resource)?, words(desc)?);
    crate::textures::events::recorded::read_from(&resource, &desc)
}

pub(crate) fn heap_memory(this: This) -> [usize; 3] {
    let heap = heap(this);
    let step = increment(heap.desc.kind).unwrap_or(0) as usize;
    [heap.start as usize, step * heap.desc.count as usize, step]
}

pub(crate) fn page_compared(this: This, at: usize, page: &[u8], live: impl Fn(u64) -> Option<u64>) -> [usize; 2] {
    let heap = heap(this);
    let mut slots = [0; 2];
    let [start, len, step] = heap_memory(this);
    if step == 0 {
        return slots;
    }
    let views = matches!(heap.desc.kind, VIEWS_KIND | SAMPLERS);
    let first = start + (at.max(start) - start).next_multiple_of(step);
    let shown = start + step * shown_by(heap) as usize;
    let used = if views { NAME } else { TARGET };
    for handle in (first..(at + page.len()).min(start + len)).step_by(step) {
        let recorded = &page[handle - at..(handle - at + step).min(page.len())];
        if recorded.len() < used {
            continue;
        }
        let tag = tag_of(recorded).unwrap_or_default();
        let mut wanted = [0u8; TARGET];
        wanted[..used].copy_from_slice(&recorded[..used]);
        if !views {
            let of = u64::from_le_bytes(wanted[8..16].try_into().unwrap_or_default());
            let resource = if of == 0 { Some(0) } else { live(of) };
            let Some(resource) = resource else { continue };
            wanted[8..16].copy_from_slice(&resource.to_le_bytes());
        }
        slots[0] += 1;
        let there = unsafe { std::slice::from_raw_parts_mut(handle as *mut u8, recorded.len()) };
        if there[..used] == wanted[..used] || !matches!(tag, VIEW_TAG | RTV_TAG | DSV_TAG) {
            continue;
        }
        there.copy_from_slice(recorded);
        there[..used].copy_from_slice(&wanted[..used]);
        if views && handle < shown {
            slot_shown_again(handle as u64, step);
        }
        let now = unsafe { std::slice::from_raw_parts(handle as *const u8, recorded.len()) };
        crate::memory::fed_heap::frame_pages::written_again(handle, now);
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
pub(crate) fn slot_of_a_view(i: u32) -> [u8; RECORD] {
    let mut slot = [0; RECORD];
    record_to(&stage::recorded::carrying_bytes(i, PLACED << KIND_SHIFT | 1, 0x4000, 80), &mut slot);
    slot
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
    fn the_words_beyond_a_name_that_only_their_process_can_read_are_marked() {
        let carrying = |i: u32| stage::recorded::carrying_bytes(i, PLACED << KIND_SHIFT | 3, 0x4000, 80);
        let marked = |i: u32| stage::recorded::uncarried(&carrying(i)).words();
        let of = |kind: u32, carried: [u32; 5]| Record { i: 5, generation: kind << KIND_SHIFT | 3, carried }.words();
        let written_over = [of(PLACED, [11, 12, 13, 14, 15]), of(MIP, [0, 1, 2, 3, 0]), of(CONSTANT, [1, 1, 1, 1, 1])];
        let samplers = [VIEW_TAG, 5, 3, 11, VIEW_TAG, 6, 4, 11];
        let before = [carrying(7).words(), written_over[0], samplers, written_over[1], carrying(8).words(), written_over[2]];
        let mut read = bytes(&before.concat());
        read.extend(&bytes(&carrying(9).words())[..20]);
        uncarried(&mut read);
        let after = [marked(7), written_over[0], samplers, written_over[1], marked(8), written_over[2]].concat();
        assert_eq!(words_in(&read), [after, carrying(9).words()[..5].to_vec()].concat(), "a record cut short is left as it is");
        let again = read.clone();
        uncarried(&mut read);
        assert_eq!(read, again);
        assert!(alike(&read, &bytes(&before.concat()).into_iter().chain(read[192..].to_vec()).collect::<Vec<u8>>()));
    }

    #[test]
    fn two_names_are_alike_whatever_goes_with_them_and_constants_are_not() {
        let of = |i: u32, carried: [u32; 5]| bytes(&Record { i, generation: PLACED << KIND_SHIFT | 3, carried }.words());
        let carrying = stage::recorded::carrying_bytes(7, PLACED << KIND_SHIFT | 3, 0x4000, 80);
        let [plain, carried, marked] = [[0; 5], carrying.carried, [u32::MAX; 5]].map(|words| of(7, words));
        assert!(alike(&plain, &carried) && alike(&carried, &marked) && alike(&marked, &plain));
        assert!(!alike(&plain, &of(8, [0; 5])) && !alike(&carried, &of(8, [u32::MAX; 5])));
        assert!(!alike(&carried, &of(7, [1, 2, 3, 4, 5])), "constants written over what went with the name");
        assert!(!alike(&bytes(&[1, 2]), &bytes(&[1, 3])) && alike(&[], &[]));
    }

    #[test]
    fn what_a_slot_holds_of_the_layer_ends_where_the_title_wrote_over_it() {
        let carrying = stage::recorded::carrying_bytes(7, PLACED << KIND_SHIFT | 3, 0x4000, 80);
        let slot = |r: &Record| bytes(&r.words());
        let but = |carried: [u32; 5]| slot(&Record { carried, ..carrying });
        assert_eq!([slot(&carrying), but([u32::MAX; 5])].map(|slot| own_bytes(32, &slot)), [RECORD; 2]);
        assert_eq!([but([0; 5]), but([9; 5])].map(|slot| own_bytes(32, &slot)), [NAME; 2]);
        let constant = |carried: [u32; 5]| slot(&Record { i: 1, generation: CONSTANT << KIND_SHIFT | 3, carried });
        assert_eq!([constant([0; 5]), constant([0, 0, 0, 0, 1])].map(|slot| own_bytes(32, &slot)), [RECORD, NAME]);
        assert_eq!(own_bytes(32, &slot(&carrying)[..16]), 16, "cut short: what follows is not known");
        assert_eq!(own_bytes(16, &bytes(&[VIEW_TAG, 5, 3, 1])), NAME, "a sampler's");
        assert_eq!([RTV_TAG, DSV_TAG].map(|tag| own_bytes(128, &bytes(&[[tag; 1].to_vec(), vec![1; 31]].concat()))), [TARGET; 2]);
        assert_eq!([own_bytes(32, &bytes(&[1.0f32.to_bits(); 8])), own_bytes(32, &[b'v', b'V']), own_bytes(32, &[])], [0; 3]);
        assert_eq!([slot(&carrying), but([9; 5]), constant([0; 5])].map(|slot| own_bytes_once_given_back(32, &slot)), [0; 3]);
        let target = bytes(&[[RTV_TAG; 1].to_vec(), vec![1; 31]].concat());
        assert_eq!(own_bytes_once_given_back(128, &target), TARGET, "it names what only its process has");
    }

    #[test]
    fn a_table_filled_again_names_nothing_of_the_process_it_was_recorded_in() {
        let of = |i: u32, carried: [u32; 5]| Record { i, generation: PLACED << KIND_SHIFT | 3, carried };
        let bytes_there = stage::recorded::carrying_bytes(7, PLACED << KIND_SHIFT | 3, 0x4000, 80);
        let slots = [bytes_there.words(), of(8, [u32::MAX; 5]).words(), [0, 1, 2, 3, 4, 5, 6, 7], of(9, [1; 5]).words()];
        let mut table = [0u32; 32];
        slots_again(table.as_mut_ptr() as u64, &bytes(&slots.concat()));
        assert_eq!(table[..], [slots[0], of(8, [0; 5]).words(), slots[2], slots[3]].concat());
    }
}

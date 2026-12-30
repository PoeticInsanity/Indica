// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::textures::mips::{HANDLE, is_handle};

pub(super) struct Rng(pub(super) u64);

impl Rng {
    pub(super) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % n.max(1) as u64) as usize
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

#[derive(Default)]
struct Ordered {
    entries: BTreeMap<u64, (Arc<Shape>, Arc<Hosted>)>,
    by_handle: BTreeMap<u64, u64>,
    by_address: BTreeMap<u64, Vec<(u64, Arc<Hosted>)>>,
    lingering: BTreeMap<u64, (u64, Arc<Hosted>)>,
}

impl Ordered {
    fn clear_slot(&mut self, slot: u64) {
        self.lingering.remove(&slot);
        let Some(at) = self.by_handle.remove(&slot) else { return };
        if let Some(slots) = self.by_address.get_mut(&at) {
            slots.retain(|(one, _)| *one != slot);
            if slots.is_empty() {
                self.by_address.remove(&at);
            }
        }
    }

    fn record_shown(&mut self, slot: u64, at: u64, hosted: Option<Arc<Hosted>>) {
        self.clear_slot(slot);
        let Some(hosted) = hosted else { return };
        self.by_handle.insert(slot, at);
        self.by_address.entry(at).or_default().push((slot, hosted));
    }

    fn unbind_at(&mut self, at: u64, unbind: &mut Vec<(u64, Arc<Hosted>)>) {
        for (slot, hosted) in self.by_address.remove(&at).unwrap_or_default() {
            if let Some(shown) = self.by_handle.remove(&slot) {
                self.lingering.insert(slot, (shown, hosted.clone()));
            }
            unbind.push((slot, hosted));
        }
    }

    fn overlaps_from_before(&self, start: u64, end: u64) -> Option<u64> {
        let (&at, (shape, _)) = self.entries.range(..start).next_back()?;
        shape.overlaps_range(at, start, end).then_some(at)
    }

    fn showed(&self, slot: u64) -> Option<(u64, Arc<Hosted>, bool)> {
        let Some(&at) = self.by_handle.get(&slot) else {
            return self.lingering.get(&slot).map(|(at, hosted)| (*at, hosted.clone(), true));
        };
        let (_, hosted) = self.by_address.get(&at)?.iter().find(|(one, _)| *one == slot)?;
        Some((at, hosted.clone(), false))
    }

    fn slots_behind(&self, at: u64) -> Vec<u64> {
        let now = self.entries.get(&at).map(|(_, hosted)| hosted);
        let slots = self.by_address.get(&at).into_iter().flatten();
        slots.filter(|(_, shown)| !now.is_some_and(|now| Arc::ptr_eq(shown, now))).map(|(slot, _)| *slot).collect()
    }
}

fn which(hosted: &Arc<Hosted>) -> usize {
    Arc::as_ptr(hosted) as usize
}

fn named(unbind: &[(u64, Arc<Hosted>)]) -> Vec<(u64, usize)> {
    unbind.iter().map(|(slot, hosted)| (*slot, which(hosted))).collect()
}

fn sorted<T: Ord>(all: impl Iterator<Item = T>) -> Vec<T> {
    let mut all: Vec<T> = all.collect();
    all.sort_unstable();
    all
}

fn alike(r: &TextureTracker, o: &Ordered, filter: &shown::Filter) {
    let entries = sorted(r.entries.all().map(|(at, e)| (at, which(&e.hosted))));
    assert!(entries.into_iter().eq(o.entries.iter().map(|(at, (_, hosted))| (*at, which(hosted)))));
    let shown = r.by_handle.all().into_iter().map(|(slot, shown)| (slot, shown.address));
    assert!(shown.eq(o.by_handle.iter().map(|(slot, at)| (*slot, *at))));
    let slots = |slots: &shown::Slots| -> Vec<(u64, usize)> {
        slots.all().iter().map(|slot| (*slot, which(&r.by_handle.get(slot).expect("its record").hosted))).collect()
    };
    let places = sorted(r.by_address.all().map(|(at, all)| (at, slots(all))));
    assert!(places.into_iter().eq(o.by_address.iter().map(|(at, slots)| (*at, named(slots)))));
    let lingering = r.lingering.all().into_iter().map(|(slot, shown)| (slot, shown.address, which(&shown.hosted)));
    assert!(lingering.eq(o.lingering.iter().map(|(slot, (at, hosted))| (*slot, *at, which(hosted)))));
    assert!(o.by_handle.keys().chain(o.lingering.keys()).all(|slot| filter.may_have(*slot)));
}

fn a_title_at_work(by_place: bool, places: &[u64], slots: &[u64], steps: usize, seed: u64) {
    static FILTER: shown::Filter = shown::Filter::new();
    let _alone = {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
    };
    let key = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
    let sizes = [(64, 0x1_0001), (256, 0x1_0001), (512, 0x9_0001), (1_024, 0xA_0006)];
    let shapes = sizes.map(|(side, levels)| {
        let mut key = key;
        (key[4], key[6], key[7]) = (side, side, levels);
        [0, 1].map(|first| Arc::new(make_shape(&key, first, first == 0).expect("a shape")))
    });
    let mut rng = Rng(seed);
    let (mut r, mut o) = (TextureTracker::counted(&FILTER, by_place), Ordered::default());
    let mut waiting: Vec<(u64, Arc<Hosted>)> = Vec::new();
    let mut met = [0_usize; 8];
    let insert = |r: &mut TextureTracker, o: &mut Ordered, rng: &mut Rng, at: u64| {
        let hosted = Hosted::unallocated_handle();
        hosted.attach_entry();
        let shape = shapes[rng.below(4)][usize::from(!is_handle(at))].clone();
        let entry = Entry {
            key,
            retry_source: false,
            first: 0,
            serial: 0,
            kind: NEW,
            shape: shape.clone(),
            hosted: hosted.clone(),
            hash: None,
            frame: 0,
            #[cfg(feature = "diagnostics")]
            chain: Default::default(),
        };
        let old = r.entries.insert(at, entry).map(|e| which(&e.hosted));
        assert_eq!(old, o.entries.insert(at, (shape, hosted)).map(|(_, hosted)| which(&hosted)));
    };
    let show = |r: &mut TextureTracker, o: &mut Ordered, slot: u64, at: u64, hosted: Option<Arc<Hosted>>| {
        let mut desc = [0; 16];
        (desc[10], desc[11]) = (at as u32, (at >> 32) as u32);
        let texture = hosted.clone().map(|hosted| (hosted, [0; 10])).ok_or(Miss::NoEntry);
        r.record_shown(slot, &View::Placed(false, key, desc), &Found { texture, miss: None, clamped: false });
        o.record_shown(slot, at, hosted);
    };
    for (nth, &at) in places.iter().enumerate() {
        insert(&mut r, &mut o, &mut rng, at);
        let hosted = o.entries.get(&at).map(|(_, hosted)| hosted.clone());
        show(&mut r, &mut o, slots[nth % slots.len()], at, hosted);
    }
    alike(&r, &o, &FILTER);
    for step in 0..steps {
        let (at, slot) = (rng.one_of(places), rng.one_of(slots));
        match rng.below(100) {
            0..34 => {
                let hosted = match rng.below(12) {
                    0 => None,
                    1 => o.showed(rng.one_of(slots)).map(|(_, hosted, _)| hosted),
                    _ => o.entries.get(&at).map(|(_, hosted)| hosted.clone()),
                };
                met[0] += usize::from(o.by_address.get(&at).is_some_and(|slots| !slots.is_empty()));
                show(&mut r, &mut o, slot, at, hosted);
            }
            34..56 => {
                insert(&mut r, &mut o, &mut rng, at);
                let behind = o.slots_behind(at);
                met[1] += usize::from(behind.len() > 1);
                assert_eq!(r.slots_behind(at), behind);
            }
            56..60 => {
                r.clear_slot(slot);
                o.clear_slot(slot);
            }
            60..66 => {
                let (mut one, mut other) = (Vec::new(), Vec::new());
                for at in (0..1 + rng.below(6)).map(|_| rng.one_of(places)).collect::<Vec<_>>() {
                    r.remove_at(at);
                    r.unbind_at(at, &mut one);
                    o.entries.remove(&at);
                    o.unbind_at(at, &mut other);
                }
                assert_eq!(named(&one), named(&other));
                met[2] += one.len();
                waiting.append(&mut one);
            }
            66..72 => {
                let start = at - rng.one_of(&[0, 0, 0x40, 0x8000]).min(at & 0xFFFF_FFFF);
                let few = is_handle(start);
                let end = start
                    + if few { rng.one_of(&[1, 1, 1, 1, 1, 1, 1, 3]) } else { rng.one_of(&[1, 0x1000, 0x4_0000]) };
                let (gone, theirs) = (r.entries.within(start, end), o.entries.range(start..end));
                assert_eq!(gone, theirs.map(|(at, _)| *at).collect::<Vec<_>>());
                for at in &gone {
                    r.remove_at(*at);
                    o.entries.remove(at);
                }
                let before = o.overlaps_from_before(start, end).filter(|at| !is_handle(*at));
                assert_eq!(r.overlaps_from_before(start, end).map(|(at, _)| at), before);
                let shown: Vec<u64> = o.by_address.range(start..end).map(|(at, _)| *at).collect();
                assert_eq!(r.by_address.within(start, end), shown);
                let (mut one, mut other) = (Vec::new(), Vec::new());
                shown.iter().for_each(|at| r.unbind_at(*at, &mut one));
                shown.iter().for_each(|at| o.unbind_at(*at, &mut other));
                assert_eq!(named(&one), named(&other));
                met[3] += usize::from(before.is_some());
                met[4] += usize::from(!few && gone.len() > 1);
                waiting.append(&mut one);
            }
            72..76 if !is_handle(at) => {
                let (start, end) = (at + rng.one_of(&[0, 0x100, 0x2000]), at + rng.one_of(&[0x2001, 0x4_0000]));
                let mut hit: Vec<u64> = o.overlaps_from_before(start, end).into_iter().collect();
                hit.extend(o.entries.range(start..end).map(|(at, _)| *at));
                met[5] += usize::from(hit.len() > 1);
                assert_eq!(r.overlapping_starts(start, end), hit);
            }
            76..84 if !waiting.is_empty() => {
                let (slot, hosted) = waiting.swap_remove(rng.below(waiting.len()));
                let its = |shown: Option<&Arc<Hosted>>| shown.is_some_and(|shown| Arc::ptr_eq(shown, &hosted));
                let over = its(r.lingering.get(&slot).map(|shown| &shown.hosted));
                assert_eq!(over, its(o.lingering.get(&slot).map(|(_, hosted)| hosted)));
                if over {
                    r.lingering.remove(&slot);
                    o.lingering.remove(&slot);
                    met[6] += 1;
                }
                assert_eq!(r.by_handle.contains_key(&slot), o.by_handle.contains_key(&slot));
            }
            _ => {
                let (shown, lingers) = r.showed(slot);
                let shown = shown.map(|shown| (shown.address, which(&shown.hosted), lingers));
                let theirs = o.showed(slot).map(|(at, hosted, lingers)| (at, which(&hosted), lingers));
                met[7] += usize::from(theirs.is_some_and(|(.., lingers)| lingers));
                assert_eq!(shown, theirs);
            }
        }
        if step % (steps / 10) == 0 {
            alike(&r, &o, &FILTER);
        }
    }
    alike(&r, &o, &FILTER);
    assert!(met.iter().all(|times| *times > 20), "{met:?}");
    for &slot in slots {
        r.clear_slot(slot);
        assert!(r.showed(slot).0.is_none());
    }
    assert!(r.by_handle.len() + r.lingering.len() + r.by_address.len() == 0);
    assert!(slots.iter().all(|slot| !FILTER.may_have(*slot)));
}

fn mip_handles(count: u64) -> impl Iterator<Item = u64> {
    (0..count).map(|index| HANDLE | index % 5 << 24 | index)
}

fn in_memory(count: u64) -> impl Iterator<Item = u64> {
    (0..count).map(|nth| 0x2_0000_0000 + nth * 0x3_0000 + (nth % 3) * 0x8000)
}

fn view_slots(count: u64) -> Vec<u64> {
    (0..count).map(|nth| 0x1000 + 32 * nth).collect()
}

#[test]
fn a_registry_as_large_as_the_titles_answers_as_ordered_maps_do() {
    let places: Vec<u64> = mip_handles(33_000).chain(in_memory(1_000)).collect();
    a_title_at_work(true, &places, &view_slots(36_000), 1_500_000, 0xC0_0B1E);
    a_title_at_work(false, &places, &view_slots(36_000), 300_000, 0xC0_0B1E);
}

#[test]
fn a_small_registry_full_of_neighbours_answers_as_ordered_maps_do() {
    let twice = (0..40).map(|index| HANDLE | 9 << 24 | index);
    let places: Vec<u64> = mip_handles(200).chain(twice).chain(in_memory(200)).collect();
    for seed in 1..=8 {
        a_title_at_work(seed % 4 != 0, &places, &view_slots(400), 100_000, seed * 0x9E37);
    }
}

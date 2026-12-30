// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::growth::{Gate, Probe};
use super::{ID3D12Heap, SPARE_IDLE_MS};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const REFUSE_COOLDOWN: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Creation {
    #[default]
    Open,
    Paused(Instant),
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    Paused,
    Closed,
}

impl Creation {
    pub(super) fn refused(&self, now: impl FnOnce() -> Instant) -> bool {
        match *self {
            Self::Open => false,
            Self::Paused(until) => now() < until,
            Self::Closed => true,
        }
    }

    pub(super) fn refuse(&mut self, out_of_memory: bool, now: impl FnOnce() -> Instant) -> Option<Refusal> {
        match (*self, out_of_memory) {
            (Self::Closed, _) => None,
            (_, false) => {
                *self = Self::Closed;
                Some(Refusal::Closed)
            }
            (was, true) => {
                *self = Self::Paused(now() + REFUSE_COOLDOWN);
                (was == Self::Open).then_some(Refusal::Paused)
            }
        }
    }

    pub(super) fn reopen(&mut self) -> bool {
        let paused = matches!(self, Self::Paused(_));
        if paused {
            *self = Self::Open;
        }
        paused
    }
}

pub(super) struct Heap<H = ID3D12Heap> {
    heap: H,
    device: usize,
    publication: u64,
    pub(super) size: u64,
    free: BTreeMap<u64, u64>,
    pub(super) free_bytes: u64,
    pub(super) empty_ms: Option<u64>,
    side: bool,
}

impl<H> Heap<H> {
    pub(super) fn empty(&self) -> bool {
        self.free_bytes == self.size
    }

    pub(super) fn made(&self) -> &H {
        &self.heap
    }
}

#[derive(Default)]
pub(super) struct Pool<H = ID3D12Heap> {
    pub(super) heaps: Vec<Option<Heap<H>>>,
    creation: Creation,
    pub(super) publications: u64,
    uploads: BTreeMap<usize, Upload>,
    side: bool,
}

#[derive(Default)]
struct Upload {
    gate: Arc<Gate>,
    creation: Creation,
}

impl<H: Clone> Pool<H> {
    pub(super) const EMPTY: Self = Self {
        heaps: Vec::new(),
        creation: Creation::Open,
        publications: 0,
        uploads: BTreeMap::new(),
        side: false,
    };

    pub(super) fn gate(&mut self, device: usize) -> Option<Arc<Gate>> {
        (device != 0).then(|| self.uploads.entry(device).or_default().gate.clone())
    }

    pub(super) fn probe(&mut self, device: usize, len: u64, best: bool) -> Probe<(H, usize, u64)> {
        self.probe_at(device, len, best, Instant::now)
    }

    fn probe_at(
        &mut self,
        device: usize,
        len: u64,
        best: bool,
        now: impl FnOnce() -> Instant,
    ) -> Probe<(H, usize, u64)> {
        if let Some(piece) = self.cut_for(device, len, best) {
            return Probe::Cut(piece);
        }
        let refused = if device == 0 {
            self.creation.refused(now)
        } else {
            self.uploads
                .get(&device)
                .is_some_and(|upload| upload.creation.refused(now))
        };
        if refused { Probe::Refused } else { Probe::Full }
    }

    pub(super) fn creation(&mut self, device: usize) -> &mut Creation {
        if device == 0 {
            &mut self.creation
        } else {
            &mut self.uploads.entry(device).or_default().creation
        }
    }

    pub(super) fn resumed(&mut self, device: usize) -> bool {
        self.creation(device).reopen()
    }

    fn released(&mut self, device: usize) {
        if device == 0 {
            self.creation.reopen();
        } else if let Some(upload) = self.uploads.get_mut(&device) {
            upload.creation.reopen();
        }
    }

    pub(super) fn fits_since(&self, device: usize, len: u64, since: u64) -> bool {
        self.heaps.iter().flatten().any(|h| {
            h.device == device && h.side == self.side && h.publication > since && h.free.values().any(|&n| n >= len)
        })
    }

    pub(super) fn cut(&mut self, len: u64, best: bool) -> Option<(H, usize, u64)> {
        self.cut_for(0, len, best)
    }

    fn cut_for(&mut self, device: usize, len: u64, best: bool) -> Option<(H, usize, u64)> {
        let (i, at, n) = self.choose(device, len, best)?;
        let h = self.heaps[i].as_mut()?;
        h.free.remove(&at);
        if n > len {
            h.free.insert(at + len, n - len);
        }
        h.free_bytes -= len;
        h.empty_ms = None;
        Some((h.heap.clone(), i, at))
    }

    fn choose(&self, device: usize, len: u64, best: bool) -> Option<(usize, u64, u64)> {
        let mut chosen: Option<(u64, usize, u64, u64)> = None;
        for (i, h) in self.heaps.iter().enumerate() {
            let Some(h) = h.as_ref().filter(|h| h.device == device && h.side == self.side) else {
                continue;
            };
            if h.free_bytes < len || chosen.is_some_and(|(free, ..)| h.free_bytes >= free) {
                continue;
            }
            if let Some((at, n)) = fit(&h.free, len, best) {
                chosen = Some((h.free_bytes, i, at, n));
            }
        }
        chosen.map(|(_, i, at, n)| (i, at, n))
    }

    #[cfg(test)]
    pub(super) fn install(&mut self, heap: H, size: u64, len: u64) -> usize {
        self.install_for(0, heap, size, len)
    }

    pub(super) fn install_for(&mut self, device: usize, heap: H, size: u64, len: u64) -> usize {
        let mut free = BTreeMap::new();
        if size > len {
            free.insert(len, size - len);
        }
        self.publications += 1;
        let made = Heap {
            publication: self.publications,
            heap,
            device,
            size,
            free,
            free_bytes: size - len,
            empty_ms: None,
            side: self.side,
        };
        match self.heaps.iter().position(Option::is_none) {
            Some(i) => {
                self.heaps[i] = Some(made);
                i
            }
            None => {
                self.heaps.push(Some(made));
                self.heaps.len() - 1
            }
        }
    }

    pub(super) fn install_empty(&mut self, device: usize, heap: H, size: u64, now: u64) -> usize {
        let number = self.install_for(device, heap, size, 0);
        if let Some(h) = self.heaps[number].as_mut() {
            h.empty_ms = Some(now);
        }
        number
    }

    pub(super) fn belongs(&mut self, number: usize, side: bool) {
        if let Some(Some(h)) = self.heaps.get_mut(number) {
            h.side = side;
        }
    }

    pub(super) fn turn(&mut self, side: bool) -> Vec<Heap<H>> {
        self.side = side;
        self.empties_behind()
    }

    pub(super) fn empties_behind(&mut self) -> Vec<Heap<H>> {
        let side = self.side;
        self.heaps.iter_mut().filter_map(|slot| slot.take_if(|h| h.side != side && h.empty())).collect()
    }

    #[cfg(test)]
    pub(super) fn put(&mut self, heap: usize, at: u64, len: u64, now: impl FnOnce() -> u64) -> Option<Heap<H>> {
        self.put_keeping(heap, at, len, now, 1)
    }

    pub(super) fn put_keeping(
        &mut self,
        heap: usize,
        mut at: u64,
        mut len: u64,
        now: impl FnOnce() -> u64,
        keep: usize,
    ) -> Option<Heap<H>> {
        let side = self.side;
        let Some(Some(h)) = self.heaps.get_mut(heap) else {
            return None;
        };
        let behind = h.side != side;
        h.free_bytes += len;
        if let Some((&before, &n)) = h.free.range(..at).next_back()
            && before + n == at
        {
            h.free.remove(&before);
            at = before;
            len += n;
        }
        if let Some(&n) = h.free.get(&(at + len)) {
            h.free.remove(&(at + len));
            len += n;
        }
        h.free.insert(at, len);
        if !h.empty() {
            return None;
        }
        let other_empty = self
            .heaps
            .iter()
            .enumerate()
            .filter(|(i, h)| *i != heap && h.as_ref().is_some_and(|h| h.empty()))
            .count();
        if behind || other_empty >= keep {
            let released = self.heaps[heap].take();
            if let Some(h) = &released {
                self.released(h.device);
            }
            return released;
        }
        if let Some(h) = self.heaps[heap].as_mut() {
            h.empty_ms = Some(now());
        }
        None
    }

    pub(super) fn empties_past(&mut self, keep: usize) -> Vec<Heap<H>> {
        let numbers = past_kept(self.heaps.iter().enumerate().filter_map(|(i, h)| Some((i, h.as_ref()?.empty()))), keep);
        let out: Vec<Heap<H>> = numbers.into_iter().filter_map(|i| self.heaps[i].take()).collect();
        for h in &out {
            self.released(h.device);
        }
        out
    }

    pub(super) fn longest_idle_past(&mut self, now: u64, idle_ms: u64, mut keep: Keep) -> Option<Heap<H>> {
        let mut empty: Vec<(u64, usize, u64)> = self
            .idle(now, 0)
            .filter_map(|number| self.heaps[number].as_ref().map(|h| (h.empty_ms.unwrap_or(now), number, h.size)))
            .collect();
        empty.sort_unstable_by(|a, b| b.cmp(a));
        let (since, number, _) = empty.into_iter().filter(|&(_, _, size)| !keep.takes(size)).last()?;
        if now.saturating_sub(since) < idle_ms {
            return None;
        }
        let gone = self.heaps[number].take()?;
        self.released(gone.device);
        Some(gone)
    }

    pub(super) fn idle_spares(&mut self, now: u64, pressed: bool) -> Vec<Heap<H>> {
        self.idle_spares_after(now, pressed, SPARE_IDLE_MS)
    }

    pub(super) fn idle_spares_after(
        &mut self,
        now: u64,
        pressed: bool,
        idle_ms: u64,
    ) -> Vec<Heap<H>> {
        if !pressed {
            return Vec::new();
        }
        self.idle_spares_past(now, idle_ms, Keep::NONE)
    }

    pub(super) fn idle_spares_past(&mut self, now: u64, idle_ms: u64, mut keep: Keep) -> Vec<Heap<H>> {
        let mut out = Vec::new();
        for slot in &mut self.heaps {
            let Some(h) = slot.as_ref().filter(|h| h.empty()) else {
                continue;
            };
            if !keep.takes(h.size)
                && h.empty_ms
                    .is_some_and(|since| now.saturating_sub(since) >= idle_ms)
            {
                out.extend(slot.take());
            }
        }
        for h in &out {
            self.released(h.device);
        }
        out
    }
}

impl<H> Pool<H> {
    pub(super) fn idle(&self, now: u64, idle_ms: u64) -> impl Iterator<Item = usize> {
        self.heaps.iter().enumerate().filter_map(move |(number, h)| {
            let h = h.as_ref().filter(|h| h.side == self.side && h.empty())?;
            h.empty_ms.is_some_and(|since| now.saturating_sub(since) >= idle_ms).then_some(number)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Keep {
    pub(super) heaps: usize,
    pub(super) bytes: u64,
}

impl Keep {
    pub(super) const NONE: Keep = Keep { heaps: 0, bytes: 0 };

    pub(super) fn heaps(heaps: usize) -> Keep {
        Keep { heaps, bytes: u64::MAX }
    }

    fn takes(&mut self, size: u64) -> bool {
        let takes = self.heaps > 0 && self.bytes > 0;
        if takes {
            self.heaps -= 1;
            self.bytes = self.bytes.saturating_sub(size);
        }
        takes
    }
}

fn fit(free: &BTreeMap<u64, u64>, len: u64, best: bool) -> Option<(u64, u64)> {
    let mut fitting = free.iter().filter(|&(_, &n)| n >= len);
    if best {
        fitting.min_by_key(|&(&at, &n)| (n, at)).map(|(&at, &n)| (at, n))
    } else {
        fitting.next().map(|(&at, &n)| (at, n))
    }
}

fn past_kept(heaps: impl Iterator<Item = (usize, bool)>, keep: usize) -> Vec<usize> {
    heaps.filter(|&(_, empty)| empty).map(|(i, _)| i).skip(keep).collect()
}

impl<H> Pool<H> {
    pub(super) fn widest(&self) -> u64 {
        self.heaps.iter().flatten().flat_map(|h| h.free.values()).copied().max().unwrap_or(0)
    }

    pub(super) fn held(&self) -> (usize, u64, usize, u64) {
        self.heaps.iter().flatten().filter(|h| h.side == self.side).fold((0, 0, 0, 0), |(n, size, empty, free), h| {
            (n + 1, size + h.size, empty + usize::from(h.empty()), free + h.free_bytes)
        })
    }

    pub(super) fn behind(&self) -> (usize, u64, u64) {
        self.heaps.iter().flatten().filter(|h| h.side != self.side).fold((0, 0, 0), |(n, size, used), h| {
            (n + 1, size + h.size, used + h.size - h.free_bytes)
        })
    }

    pub(super) fn occupancy(&self) -> [u64; 3] {
        let mut bytes = [0; 3];
        for h in self.heaps.iter().flatten() {
            bytes[0] += h.size;
            bytes[if h.empty() { 2 } else { 1 }] += h.free_bytes;
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn unused_clock() -> Instant {
        panic!("this state should not need the clock");
    }

    #[test]
    fn out_of_memory_pauses_creation_for_the_cooldown() {
        let start = Instant::now();
        let mut creation = Creation::Open;
        assert!(!creation.refused(unused_clock));
        assert_eq!(creation.refuse(true, || start), Some(Refusal::Paused));
        assert!(creation.refused(|| start));
        assert!(creation.refused(|| start + REFUSE_COOLDOWN - MS));
        assert!(!creation.refused(|| start + REFUSE_COOLDOWN));

        let retried = start + REFUSE_COOLDOWN;
        assert_eq!(creation.refuse(true, || retried), None);
        assert!(creation.refused(|| retried + REFUSE_COOLDOWN - MS));
        assert!(!creation.refused(|| retried + REFUSE_COOLDOWN));

        assert!(creation.reopen());
        assert_eq!(creation, Creation::Open);
        assert!(!creation.reopen());
        assert_eq!(creation.refuse(true, || retried), Some(Refusal::Paused));
    }

    #[test]
    fn another_error_closes_creation_for_good() {
        let start = Instant::now();
        for mut creation in [Creation::Open, Creation::Paused(start)] {
            assert_eq!(creation.refuse(false, unused_clock), Some(Refusal::Closed));
            assert!(creation.refused(unused_clock));
            assert_eq!(creation.refuse(true, unused_clock), None);
            assert_eq!(creation.refuse(false, unused_clock), None);
            assert!(!creation.reopen());
            assert_eq!(creation, Creation::Closed);
        }
    }

    #[test]
    fn a_paused_pool_refuses_until_the_cooldown_ends_or_a_heap_is_released() {
        let start = Instant::now();
        let mut pool = Pool::<u8>::EMPTY;
        let a = pool.install(1, 64, 64);
        let b = pool.install(2, 64, 64);
        assert!(matches!(pool.probe_at(0, 64, false, unused_clock), Probe::Full));

        assert_eq!(pool.creation(0).refuse(true, || start), Some(Refusal::Paused));
        assert!(matches!(pool.probe_at(0, 64, false, || start), Probe::Refused));
        assert!(matches!(pool.probe_at(0, 64, false, || start + REFUSE_COOLDOWN), Probe::Full));

        assert!(pool.put(a, 0, 64, || 0).is_none());
        assert!(matches!(pool.probe_at(0, 64, false, unused_clock), Probe::Cut((1, _, 0))));
        assert!(pool.put(a, 0, 64, || 0).is_none());
        assert!(pool.put(b, 0, 64, || 0).is_some());
        assert_eq!(*pool.creation(0), Creation::Open);

        assert_eq!(pool.creation(0).refuse(true, || start), Some(Refusal::Paused));
        assert_eq!(pool.idle_spares_after(0, true, 0).len(), 1);
        assert_eq!(*pool.creation(0), Creation::Open);
    }

    #[test]
    fn the_best_fit_takes_the_shortest_free_piece_that_fits() {
        let mut free = BTreeMap::new();
        free.insert(4, 2);
        free.insert(7, 9);
        free.insert(20, 1);
        assert_eq!(fit(&free, 1, false), Some((4, 2)));
        assert_eq!(fit(&free, 1, true), Some((20, 1)));
        assert_eq!(fit(&free, 2, true), Some((4, 2)));
        assert_eq!(fit(&free, 3, true), Some((7, 9)));
        assert_eq!(fit(&free, 10, true), None);
    }

    #[test]
    fn a_heap_emptied_is_kept_while_fewer_than_keep_others_are_empty() {
        let mut pool = Pool::<u8>::EMPTY;
        let a = pool.install(1, 64, 64);
        let b = pool.install(2, 64, 64);
        let c = pool.install(3, 64, 64);
        assert!(pool.put_keeping(a, 0, 64, || 1, 2).is_none());
        assert!(pool.put_keeping(b, 0, 64, || 2, 2).is_none());
        assert!(pool.put_keeping(c, 0, 64, || 3, 2).is_some());
        assert_eq!(pool.held(), (2, 128, 2, 128));
        assert_eq!(pool.empties_past(1).len(), 1);
        assert_eq!(pool.empties_past(1).len(), 0);
        assert_eq!(pool.empties_past(0).len(), 1);
    }

    #[test]
    fn a_heap_of_the_side_left_serves_nothing_more_and_goes_with_its_last_piece() {
        let mut pool: Pool<u32> = Pool::EMPTY;
        let (used, _empty) = (pool.install(1, 64, 16), pool.install_empty(0, 2, 64, 0));
        assert_eq!(pool.turn(true).iter().map(|h| *h.made()).collect::<Vec<_>>(), [2], "an empty one goes at once");
        assert!(pool.cut(16, true).is_none(), "48 free in the one left, and none of it is given");
        assert_eq!((pool.held(), pool.behind()), ((0, 0, 0, 0), (1, 64, 16)));
        let made = pool.install(3, 64, 8);
        assert_eq!(pool.cut(16, true), Some((3, made, 8)));
        assert_eq!((pool.held(), pool.behind()), ((1, 64, 0, 40), (1, 64, 16)));
        assert_eq!(pool.put_keeping(used, 0, 16, || 0, usize::MAX).map(|h| *h.made()), Some(1), "kept for nobody");
        assert_eq!(pool.behind(), (0, 0, 0));
        for (at, len) in [(8, 16), (0, 8)] {
            assert!(pool.put_keeping(made, at, len, || 0, 1).is_none(), "the side in use keeps its spare");
        }
    }

    #[test]
    fn a_heap_made_for_the_side_left_while_it_was_being_left_goes_too() {
        let mut pool: Pool<u32> = Pool::EMPTY;
        assert!(pool.turn(true).is_empty());
        let late = pool.install_empty(0, 1, 64, 0);
        pool.belongs(late, false);
        assert_eq!(pool.empties_behind().iter().map(|h| *h.made()).collect::<Vec<_>>(), [1], "empty: at once");
        let late = pool.install(2, 64, 16);
        pool.belongs(late, false);
        assert!(pool.empties_behind().is_empty() && pool.cut(16, true).is_none(), "its piece is in use, the rest is not given");
        assert!(pool.put_keeping(late, 0, 16, || 0, usize::MAX).is_some());
        let mine = pool.install_empty(0, 3, 64, 0);
        pool.belongs(mine, true);
        assert!(pool.empties_behind().is_empty());
        assert_eq!(pool.held(), (1, 64, 1, 64));
    }

    #[test]
    fn a_side_taken_again_gives_the_room_its_heaps_still_have() {
        let mut pool: Pool<u32> = Pool::EMPTY;
        let first = pool.install(1, 64, 16);
        assert!(pool.turn(true).is_empty());
        let second = pool.install(2, 64, 16);
        assert!(pool.turn(false).is_empty());
        assert_eq!(pool.cut(16, true), Some((1, first, 16)));
        assert_eq!(pool.behind(), (1, 64, 16));
        assert!(pool.put_keeping(second, 0, 16, || 0, usize::MAX).is_some());
    }

    #[test]
    fn a_heap_made_ahead_is_installed_empty_and_idle() {
        let mut pool = Pool::<u8>::EMPTY;
        let a = pool.install_empty(0, 1, 64, 10);
        assert_eq!(pool.held(), (1, 64, 1, 64));
        assert_eq!(pool.idle_spares_after(15, true, 5).len(), 1);
        let b = pool.install_empty(0, 2, 64, 10);
        assert_eq!((a, b), (0, 0));
        assert!(matches!(pool.probe_at(0, 64, true, unused_clock), Probe::Cut((2, 0, 0))));
    }

    #[test]
    fn the_sweep_releases_the_empty_heaps_past_those_kept() {
        let heaps = [(0, false), (1, true), (2, true), (3, false), (4, true)];
        assert_eq!(past_kept(heaps.into_iter(), 0), [1, 2, 4]);
        assert_eq!(past_kept(heaps.into_iter(), 1), [2, 4]);
        assert!(past_kept(heaps.into_iter(), 3).is_empty());
    }

    #[test]
    fn a_made_heap_ends_the_pause_of_its_device_only() {
        let start = Instant::now();
        let mut pool = Pool::<u8>::EMPTY;
        assert_eq!(pool.creation(7).refuse(true, || start), Some(Refusal::Paused));
        assert_eq!(pool.creation(0).refuse(true, || start), Some(Refusal::Paused));
        assert!(matches!(pool.probe_at(7, 64, false, || start), Probe::Refused));
        assert!(matches!(pool.probe_at(9, 64, false, unused_clock), Probe::Full));

        pool.install_for(7, 1, 64, 64);
        assert!(pool.resumed(7));
        assert!(!pool.resumed(7));
        assert!(matches!(pool.probe_at(7, 64, false, unused_clock), Probe::Full));
        assert!(matches!(pool.probe_at(0, 64, false, || start), Probe::Refused));
    }
}

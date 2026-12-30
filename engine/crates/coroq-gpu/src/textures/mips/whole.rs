// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Store;
use crate::host::FastMap;
use crate::memory::card_budget::{WholeHeap, whole_heaps};
use crate::textures::heap;

const SWITCH: &str = "COROQ_WHOLE_HEAPS_REAL_SIZE";

fn real_size() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "mip store: when the card is short, the streamed heaps that hold kept textures alone go back until what was \
             asked is there, each counted as {} ({SWITCH}{})",
            if on { "what it really holds" } else { "64 MB whatever its size" },
            if on { "=1" } else { ": off, =1 turns it on" }
        );
        on
    })
}

fn asked(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

fn counted(size: u64, real: bool) -> u64 {
    if real && size > 0 { size } else { heap::BLOCK }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Emptied {
    pub(super) heaps: u64,
    pub(super) textures: u64,
    pub(super) bytes: u64,
}

#[derive(Default)]
struct OfOneHeap {
    kept: u64,
    since: Vec<u64>,
    recent: bool,
}

impl Store {
    pub(super) fn empty_whole(&mut self, frame: u64, hold_recent: bool, asked: u64) -> Emptied {
        let (began, real) = (Instant::now(), real_size());
        let mut by_heap: FastMap<usize, OfOneHeap> = FastMap::default();
        for k in self.kept_pieces() {
            let Some((heap, bytes)) = k.piece else { continue };
            let one = by_heap.entry(heap).or_default();
            one.kept += bytes;
            one.since.push(k.since);
            one.recent |= k.recent;
        }
        let heaps: Vec<usize> = by_heap.keys().copied().collect();
        let (mut whole, mut held, mut mixed) = (Vec::new(), 0, 0);
        for (heap, [taken, size]) in heaps.iter().zip(heap::taken_and_size(&heaps)) {
            let Some(one) = by_heap.remove(heap) else { continue };
            if one.kept != taken {
                mixed += 1;
            } else if one.recent && hold_recent {
                held += 1;
            } else {
                whole.push(WholeHeap { kept: one.kept, size: counted(size, real), name: (one.since, size) });
            }
        }
        let offered = whole.len() as u64;
        let (mut gone, mut room) = (Emptied::default(), 0);
        for (since, size) in whole_heaps(whole, asked) {
            for at in since {
                if let Some(bytes) = self.drop_kept(at, frame) {
                    gone.bytes += bytes;
                    gone.textures += 1;
                }
            }
            gone.heaps += 1;
            room += size;
        }
        for (told, n) in TOLD.iter().zip([1, asked, offered, held, mixed, gone.heaps, room]) {
            told.fetch_add(n, Relaxed);
        }
        LONGEST_US.fetch_max(began.elapsed().as_micros() as u64, Relaxed);
        gone
    }
}

static TOLD: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
static LONGEST_US: AtomicU64 = AtomicU64::new(0);

pub(super) fn report() {
    static SAID: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let [passes, asked, offered, held, mixed, heaps, room] = TOLD.each_ref().map(|n| n.load(Relaxed));
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let quiet = |&(at, last): &(Instant, u64)| last == passes || at.elapsed() < Duration::from_secs(30);
        if said.as_ref().map_or(passes == 0, quiet) {
            return;
        }
        *said = Some((Instant::now(), passes));
    }
    tracing::info!(
        "streamed heaps asked to go back whole since the start ({SWITCH} {}): {passes} times, {} MB asked in all; heaps \
         given back {heaps} ({} MB), of {offered} that held old kept textures alone; left there {held} for a texture let \
         go a moment ago and {mixed} for one in use; the longest look {:.1} ms",
        if real_size() { "on" } else { "off" },
        asked >> 20,
        room >> 20,
        LONGEST_US.load(Relaxed) as f64 / 1e3
    );
}

#[cfg(test)]
mod tests {
    use super::super::to_card::tests::{shown, texture_of};
    use super::super::{Name, Slot, recent};
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
    use crate::textures::events::Maker;

    const MB: u64 = 1 << 20;
    const EIGHT_IN_A_HEAP: u32 = 500;

    #[test]
    fn the_real_size_is_asked_for() {
        assert_eq!([None, Some(""), Some("0"), Some(" 1 "), Some("on")].map(asked), [false, false, false, true, false]);
        assert_eq!((counted(8 * MB, true), counted(0, true), counted(8 * MB, false)), (8 * MB, 64 * MB, 64 * MB));
    }

    fn keep(store: &mut Store, path: usize, slot: &Slot) {
        let (name, hosted) = (Name { path: path as u32, index: 0, first: 0 }, texture_of(slot));
        assert!(store.enter(name, [0; 14], hosted));
        store.release_with(name, hosted, || hosted.bytes(), |_| {}, false);
    }

    #[test]
    fn a_short_card_gets_back_all_it_asked_from_the_small_heaps() {
        const NAME: &str = "a_short_card_gets_back_all_it_asked_from_the_small_heaps";
        if !is_the_child() {
            for real in ["0", "1"] {
                in_a_process_with(module_path!(), NAME, true, &[("COROQ_CARD_SMALL_GRAIN", "1"), (SWITCH, real)]);
            }
            return;
        }
        crate::host::install_warp_or_say_why();
        crate::host::host().expect("a device");
        let heap_of = |slot: &Slot| {
            let texture = texture_of(slot).texture(Maker::Thread).expect("a texture").clone();
            heap::piece_of(&texture).expect("a texture in a heap that is followed").0
        };
        let slots: Vec<Slot> = (0..56).map(|_| shown(EIGHT_IN_A_HEAP)).collect();
        let mut heaps: Vec<usize> = slots.iter().map(heap_of).collect();
        assert!(heaps.chunks(8).all(|one| one.iter().all(|h| *h == one[0])), "eight in a heap");
        heaps.dedup();
        assert_eq!(heap::taken_and_size(&heaps).iter().map(|h| h[1]).collect::<Vec<_>>(), [8 * MB; 7]);
        let mut store = Store::default();
        let in_use = 3;
        slots.iter().enumerate().filter(|(i, _)| *i != in_use).for_each(|(i, slot)| keep(&mut store, i, slot));
        let last = *store.kept.last_key_value().unwrap().0;
        store.kept.iter_mut().filter(|(at, _)| **at != last).for_each(|(_, k)| k.at -= recent::USUAL);

        let gone = store.empty_whole(1, true, 32 * MB);
        let (heaps, left) = if real_size() { (4, 23) } else { (1, 47) };
        assert_eq!((gone.heaps, gone.textures, store.kept.len()), (heaps, heaps * 8, left));
        let rest = store.empty_whole(2, true, 1 << 40);
        assert_eq!(rest.heaps, 5 - heaps, "neither the heap with a texture in use nor the one with a texture just let go");
        assert_eq!((store.empty_whole(3, false, 1 << 40).heaps, store.kept.len()), (1, 7));
    }
}

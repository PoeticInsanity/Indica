// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use super::{Patch, Read, Seen, lock};
use crate::memory::fed_heap;
use crate::presentation::between::watched::{self, Astray, Of, Place};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_WATCHED";
const IMAGES: usize = 0;
const ASTRAY: usize = 1;
const BEFORE: usize = 2;
const MEANWHILE: usize = 3;
const ON_THE_CARD: usize = 4;
const MOST_SAID: [u64; 5] = [0, 400, 40, 40, 400];

static SUMS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static SAID: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static WAITS: Mutex<Option<(u64, Watched)>> = Mutex::new(None);

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).is_ok_and(|value| value.trim() == "1");
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: what it draws from is looked at again before it goes and once the card has drawn it, to \
                 find what does not move as the title says ({SWITCH}=1, slow)"
            );
        }
        on
    })
}

pub(in crate::host::middle) struct Watched {
    places: Vec<Place>,
    bytes: Vec<u8>,
}

fn is_said(said: &[AtomicU64; 5], of: usize) -> bool {
    said[of].fetch_add(1, Relaxed) < MOST_SAID[of]
}

fn say(of: usize, place: &Place, why: &str, [one, other]: [[[f32; 3]; 2]; 2]) {
    SUMS[of].fetch_add(1, Relaxed);
    if is_said(&SAID, of) {
        let mut with = [0; 12];
        let known = place.with != 0 && place.of != Of::Card && crate::host::read_title((place.with + 48) as *const u8, &mut with);
        let stands: [f32; 3] = std::array::from_fn(|n| f32::from_le_bytes(std::array::from_fn(|k| with[4 * n + k])));
        tracing::warn!(
            target: "coroq_gpu::host",
            "the image in the middle, watched: {:?} {} at {:#x} ({} bytes, of a thing at {:?}), {why}: {one:?}, then {other:?} \
             ({SWITCH}; the first {} of this kind are said)",
            place.of,
            place.name,
            place.at,
            place.len,
            known.then_some(stands),
            MOST_SAID[of],
        );
    }
}

fn raw(places: &[Place]) -> Option<Vec<u8>> {
    let read = Read { tables: &[], copied: &[], told: &[], over: [&[]; 2], filled: &[] };
    all(&read, places)
}

fn all(read: &Read<'_>, places: &[Place]) -> Option<Vec<u8>> {
    let asked: Vec<_> = places.iter().map(|place| (place.at, place.len)).collect();
    let mut bytes = vec![0; asked.iter().map(|(_, len)| len).sum()];
    read.all(&asked, &mut bytes).then_some(bytes)
}

impl Watched {
    pub(super) fn begun(read: &Read<'_>, seen: &Seen, patches: &[Patch]) -> Option<Watched> {
        let places = read.image(|image| watched::places(image, seen));
        let title = all(read, &places)?;
        let mut between = title.clone();
        watched::laid(&places, &mut between, patches);
        for Astray { place, in_the_title, in_between } in watched::astray(&places, &title, &between) {
            say(ASTRAY, &place, "it goes otherwise than in the title's image", [[in_the_title; 2], [in_between; 2]]);
        }
        let bytes = raw(&places)?;
        Some(Watched { places, bytes })
    }

    fn looks(&mut self, of: usize, why: &str) -> usize {
        let Some(again) = raw(&self.places) else { return 0 };
        let (mut from, mut found) = (0, 0);
        for place in &self.places {
            let all = from..from + place.len;
            from = all.end;
            let [one, other] = [&self.bytes[all.clone()], &again[all]];
            if one != other {
                found += 1;
                say(of, place, why, [one, other].map(|bytes| place.stands(bytes)));
            }
        }
        self.bytes = again;
        found
    }

    pub(in crate::host::middle) fn goes(&mut self) {
        SUMS[IMAGES].fetch_add(1, Relaxed);
        self.looks(BEFORE, "written over before it went");
    }

    pub(in crate::host::middle) fn until(self, ends: u64) {
        *lock(&WAITS) = Some((ends, self));
    }

    fn on_the_card(&self) {
        let (mut from, mut held) = (0, Vec::new());
        for place in &self.places {
            let title = &self.bytes[from..from + place.len];
            from += place.len;
            held.resize(place.len, 0);
            if !fed_heap::read_from_the_card(place.at, &mut held) {
                continue;
            }
            let [title, card] = [title, &held[..]].map(|bytes| place.stands(bytes));
            if (0..2).any(|n| watched::far(title[n], card[n])) {
                say(ON_THE_CARD, place, "the card holds it elsewhere than the title", [title, card]);
            }
        }
    }
}

pub(in crate::host::middle) fn landed(done: u64) {
    if !on() {
        return;
    }
    let over = lock(&WAITS).take_if(|(ends, _)| *ends <= done);
    if let Some((_, mut over)) = over {
        over.looks(MEANWHILE, "written over while the card drew it");
        over.on_the_card();
    }
}

pub(super) fn taken() -> String {
    match SUMS.each_ref().map(|sum| sum.swap(0, Relaxed)) {
        [0, ..] => String::new(),
        [images, astray, before, meanwhile, card] => format!(
            "; {images} watched: {astray} things go otherwise than in the title's image, {before} pieces written over before it went, \
             {meanwhile} while the card drew it, {card} held elsewhere by the card ({SWITCH})"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_found_often_does_not_silence_what_is_rare() {
        let said = [const { AtomicU64::new(0) }; 5];
        let often = (0..1000).filter(|_| is_said(&said, MEANWHILE)).count();
        assert_eq!(often as u64, MOST_SAID[MEANWHILE]);
        assert!(is_said(&said, ASTRAY) && is_said(&said, ON_THE_CARD));
    }

    #[test]
    fn what_is_written_over_after_the_image_was_made_is_found() {
        let mut title: Vec<f32> = vec![0.0; 32];
        title[12..15].copy_from_slice(&[3.0, 4.0, 5.0]);
        let place = Place { of: Of::Card, name: 282, at: title.as_ptr() as u64, len: 128, with: 0 };
        let mut watched = Watched { bytes: raw(&[place]).expect("the card"), places: vec![place] };
        assert_eq!(watched.looks(BEFORE, "for the test"), 0);
        title[28] = 7.0;
        assert_eq!(watched.looks(BEFORE, "for the test"), 1);
        assert_eq!(watched.looks(BEFORE, "for the test"), 0, "it is said once");
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use super::lock;
use crate::diag::turns::Turns;
use crate::memory::fed_heap::{self, frame_pages};
use crate::presentation::between::lamps::{self, Count, HALO, HELD, Lamps, SWITCH, TitleLamp};
use crate::presentation::between::{Block, Drawn, Image, Patch, Seen};
use crate::presentation::middle_image;

const IMAGES: usize = 4;
const DRAWS: usize = 64;

static TURNS: Turns = Turns::of(SWITCH);
static TAKEN: Mutex<Taken> = Mutex::new(Taken(VecDeque::new()));
static TOLD: Mutex<Told> = Mutex::new(Told::NONE);

struct Taken(VecDeque<Lamps>);

struct Told {
    images: u64,
    unknown: u64,
    lamps: u64,
    halos: u64,
    traced: u64,
    held: u64,
    turned: u64,
    on_him: u64,
    again: u64,
}

impl Taken {
    fn lamps(&mut self, taken: Vec<TitleLamp>) {
        if self.0.len() == IMAGES {
            self.0.pop_front();
        }
        self.0.push_back(Lamps { taken, halos: Vec::new() });
    }

    fn halos(&mut self, at: usize, corners: u32) {
        if let Some(last) = self.0.back_mut().filter(|last| last.halos.len() < DRAWS) {
            last.halos.push(Block { at: at as u64, len: corners / 4 * HALO as u32 });
        }
    }

    fn known(&self, holds: impl Fn(&Block) -> bool) -> Vec<Lamps> {
        let halos = |halos: &[Block]| halos.iter().copied().filter(|block| holds(block)).collect();
        self.0.iter().map(|Lamps { taken, halos: all }| Lamps { taken: taken.clone(), halos: halos(all) }).collect()
    }
}

impl Told {
    const NONE: Told = Told { images: 0, unknown: 0, lamps: 0, halos: 0, traced: 0, held: 0, turned: 0, on_him: 0, again: 0 };

    fn one_more(&mut self, count: Option<Count>) -> Option<String> {
        self.images += 1;
        let Count { lamps, halos, traced, held, turned, on_him } = count.unwrap_or_default();
        self.unknown += u64::from(count.is_none());
        self.lamps += lamps as u64;
        self.halos += halos as u64;
        self.traced += traced as u64;
        self.held += held as u64;
        self.turned += turned as u64;
        self.on_him += on_him as u64;
        let each = |all: u64| all as f64 / self.images as f64;
        self.images.is_power_of_two().then(|| {
            format!(
                "{:.1} moving lamps, {:.1} of their halos and {:.1} of their lights for the rays went on with it, over {} images; \
                 the lamps of {} were not known; {} times a lamp was in the hand, {} of them while the mouse turned the view; \
                 {} times one went with a bone of the player's, {} of them placed again once his pose came",
                each(self.lamps),
                each(self.halos),
                each(self.traced),
                self.images,
                self.unknown,
                self.held,
                self.turned,
                self.on_him,
                self.again
            )
        })
    }
}

pub fn middle_image_moves_lamps() -> bool {
    lamps::asked() && super::moves()
}

pub fn title_took_its_lamps(taken: Vec<TitleLamp>) {
    lock(&TAKEN).lamps(taken);
}

pub fn title_drew_halos(at: usize, corners: u32) {
    lock(&TAKEN).halos(frame_pages::title_side(at), corners);
}

fn known() -> Vec<Lamps> {
    lock(&TAKEN).known(|block| fed_heap::holds(block.at, block.len.into()))
}

#[cfg(test)]
pub(crate) fn halos_for_test() -> Vec<Block> {
    known().pop().map_or_else(Vec::new, |lamps| lamps.halos)
}

fn go_as_what_holds_them() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(HELD);
    let asked = *ASKED.get_or_init(|| {
        let asked = middle_image::brings(HELD);
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: a lamp in the hand stays with what holds it where the mouse turns the view once more \
                 ({HELD}=0: it turns with the view)"
            );
        }
        asked
    });
    asked && TURNS.on()
}

pub(super) fn moved(image: &Image<'_>, seen: &Seen, drawn: &Drawn, patches: Vec<Patch>) -> Vec<Patch> {
    if !lamps::asked() || !TURNS.on() {
        return patches;
    }
    let (patches, count) = drawn.with_lamps(image, seen, &known(), patches, go_as_what_holds_them());
    if let Some(told) = lock(&TOLD).one_more(count) {
        tracing::info!(target: "coroq_gpu::host", "the image in the middle: {told} ({SWITCH})");
    }
    patches
}

pub(super) fn posed_again(image: &Image<'_>, seen: &Seen, drawn: &Drawn, patches: Vec<Patch>) -> Vec<Patch> {
    if !lamps::asked() || !TURNS.on() || !go_as_what_holds_them() {
        return patches;
    }
    let (patches, again) = drawn.with_his_lamps(image, seen, &known(), patches);
    lock(&TOLD).again += again as u64;
    patches
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(rank: usize) -> TitleLamp {
        TitleLamp { rank, ..TitleLamp::default() }
    }

    #[test]
    fn halos_go_with_the_lamps_taken_last() {
        let mut taken = Taken(VecDeque::new());
        taken.halos(0x1000, 8);
        assert!(taken.known(|_| true).is_empty());
        taken.lamps(vec![lamp(3)]);
        taken.halos(0x2000, 8);
        taken.halos(0x9000, 24);
        taken.lamps(vec![lamp(4), lamp(5)]);
        taken.halos(0x3000, 4);
        let halos = |all: &[(u64, u32)]| all.iter().map(|&(at, len)| Block { at, len }).collect::<Vec<_>>();
        let wanted = [
            Lamps { taken: vec![lamp(3)], halos: halos(&[(0x2000, 0x180)]) },
            Lamps { taken: vec![lamp(4), lamp(5)], halos: halos(&[(0x3000, 0xC0)]) },
        ];
        assert_eq!(taken.known(|block| block.at < 0x9000), wanted);
    }

    #[test]
    fn no_more_is_kept_than_a_few_images() {
        let mut taken = Taken(VecDeque::new());
        for rank in 0..10 {
            taken.lamps(vec![lamp(rank)]);
            (0..100).for_each(|n| taken.halos(0x1000 * n, 4));
        }
        let known = taken.known(|_| true);
        assert_eq!(known.iter().map(|lamps| lamps.taken[0].rank).collect::<Vec<_>>(), [6, 7, 8, 9]);
        assert!(known.iter().all(|lamps| lamps.halos.len() == DRAWS));
    }

    #[test]
    fn what_went_on_is_told_less_and_less_often() {
        let mut told = Told::NONE;
        let one_in = |n: u32, of: u32| usize::from(n % of == 0);
        let held = |n: u32| Count { held: one_in(n, 4), turned: one_in(n, 8), on_him: one_in(n, 16), ..Count::default() };
        let count = |n: u32| (n % 2 == 0).then(|| Count { lamps: 12, halos: 48, traced: 3, ..held(n) });
        let mut one_more = |n: u32| {
            told.again += one_in(n, 32) as u64;
            told.one_more(count(n))
        };
        let said: Vec<_> = (0..64).filter_map(&mut one_more).collect();
        let last = "6.0 moving lamps, 24.0 of their halos and 1.5 of their lights for the rays went on with it, over 64 images; \
                    the lamps of 32 were not known; 16 times a lamp was in the hand, 8 of them while the mouse turned the view; \
                    4 times one went with a bone of the player's, 2 of them placed again once his pose came";
        assert_eq!((said.len(), said[6].as_str()), (7, last));
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

const KEPT: usize = 32;
const MIX_BITS: u32 = u16::BITS;
const TURN_BITS: u32 = 4;
const MARKS: usize = 4;

static NOTED: AtomicBool = AtomicBool::new(false);
static RESTING: AtomicU32 = AtomicU32::new(0);
static FRAMES: Mutex<Frames> = Mutex::new(Frames::new());
static PACED: Paced = Paced::new();

struct Paced {
    pictures: AtomicU64,
    rested: AtomicU64,
}

impl Paced {
    const fn new() -> Paced {
        Paced { pictures: AtomicU64::new(0), rested: AtomicU64::new(0) }
    }

    fn picture(&self, what: u16) {
        self.rested.fetch_add(u64::from(what != 0), Relaxed);
        self.pictures.fetch_add(1, Relaxed);
    }

    fn so_far(&self) -> Option<[u64; 2]> {
        let pictures = self.pictures.load(Relaxed);
        (pictures > 0).then(|| [pictures, self.rested.load(Relaxed)])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Card {
    pub busy_ms: f64,
    pub frames: u32,
}

impl Card {
    pub fn mean_ms(self) -> Option<f64> {
        (self.frames > 0).then(|| self.busy_ms / f64::from(self.frames))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    pub place: u8,
    pub of: u8,
}

impl Turn {
    pub const MOST: u8 = 1 << TURN_BITS;

    pub fn new(place: u32, of: u32) -> Option<Turn> {
        let told = (2..u32::from(Turn::MOST)).contains(&of) && place < of;
        told.then_some(Turn { place: place as u8, of: of as u8 })
    }
}

fn mark(what: u16, turn: Option<Turn>) -> u32 {
    let turn = turn.map_or(0, |turn| u32::from(turn.place) | u32::from(turn.of) << TURN_BITS);
    u32::from(what) | turn << MIX_BITS
}

fn mix_of(mark: u32) -> u16 {
    mark as u16
}

fn turn_of(mark: u32) -> Option<Turn> {
    let part = |bit: u32| mark >> bit & (1 << TURN_BITS) - 1;
    Turn::new(part(MIX_BITS), part(MIX_BITS + TURN_BITS))
}

#[derive(Default)]
pub(crate) struct Recorded([AtomicU32; 2]);

impl Recorded {
    pub(crate) fn opened(&self) {
        self.0[0].store(RESTING.load(Relaxed), Relaxed);
    }

    pub(crate) fn closed(&self) {
        self.0[1].store(RESTING.load(Relaxed), Relaxed);
    }

    fn under(&self) -> Option<u32> {
        let [opened, closed] = [0, 1].map(|end| self.0[end].load(Relaxed));
        (opened == closed).then_some(opened)
    }
}

#[derive(Clone, Copy)]
struct Sent {
    marks: [(u32, u32); MARKS],
    lists: u32,
}

impl Sent {
    const NONE: Sent = Sent { marks: [(0, 0); MARKS], lists: 0 };

    fn note(&mut self, mark: u32) {
        self.lists += 1;
        if let Some(known) = self.marks.iter_mut().find(|known| known.1 == 0 || known.0 == mark) {
            *known = (mark, known.1 + 1);
        }
    }

    fn most(&self) -> Option<u32> {
        let (mark, lists) = self.marks.into_iter().max_by_key(|&(_, lists)| lists)?;
        (lists > 0 && 4 * lists >= 3 * self.lists).then_some(mark)
    }
}

struct Frames {
    sent: Sent,
    timed: VecDeque<(u64, u16)>,
    card: BTreeMap<u16, Card>,
}

impl Frames {
    const fn new() -> Frames {
        Frames { sent: Sent::NONE, timed: VecDeque::new(), card: BTreeMap::new() }
    }

    fn sent(&mut self, mark: u32) {
        self.sent.note(mark);
    }

    fn turn(&self) -> Option<Turn> {
        self.sent.most().and_then(turn_of)
    }

    fn ended(&mut self, timed: u64) {
        let Some(mark) = std::mem::replace(&mut self.sent, Sent::NONE).most() else { return };
        if self.timed.len() == KEPT {
            self.timed.pop_front();
        }
        self.timed.push_back((timed, mix_of(mark)));
    }

    fn measured(&mut self, timed: u64, busy_ms: f64) {
        let Some(at) = self.timed.iter().position(|&(of, _)| of == timed) else { return };
        if let Some((_, mix)) = self.timed.remove(at) {
            let card = self.card.entry(mix).or_default();
            card.busy_ms += busy_ms;
            card.frames += 1;
        }
    }

    fn take(&mut self) -> Vec<(u16, Card)> {
        std::mem::take(&mut self.card).into_iter().collect()
    }
}

fn frames() -> MutexGuard<'static, Frames> {
    FRAMES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn paced() -> Option<[u64; 2]> {
    PACED.so_far()
}

pub fn resting(what: u16, turn: Option<Turn>) {
    PACED.picture(what);
    RESTING.store(mark(what, turn), Relaxed);
    NOTED.store(true, Relaxed);
}

pub(crate) fn sent<'a>(lists: impl IntoIterator<Item = &'a Recorded>) {
    if NOTED.load(Relaxed) {
        let mut frames = frames();
        lists.into_iter().filter_map(Recorded::under).for_each(|mark| frames.sent(mark));
    }
}

pub(crate) fn turn() -> Option<Turn> {
    NOTED.load(Relaxed).then(|| frames().turn()).flatten()
}

pub(crate) fn ended(timed: u64) {
    if NOTED.load(Relaxed) {
        frames().ended(timed);
    }
}

pub(crate) fn measured(timed: u64, busy_ms: f64) {
    if NOTED.load(Relaxed) {
        frames().measured(timed, busy_ms);
    }
}

pub fn take() -> Vec<(u16, Card)> {
    frames().take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_time_goes_to_what_rested_in_its_own_frame() {
        let mut frames = Frames::new();
        let rests = |title: u64| if title.is_multiple_of(3) { 0b01 } else { 0b10 };
        for title in 1..=90u64 {
            (0..200).for_each(|_| frames.sent(rests(title)));
            (0..8).for_each(|_| frames.sent(rests(title + 1)));
            frames.ended(title);
            if title > 2 {
                frames.measured(title - 2, if rests(title - 2) == 0b01 { 13.0 } else { 14.5 });
            }
        }
        frames.measured(5000, 40.0);
        let card = frames.take();
        assert_eq!(card.iter().map(|&(mix, card)| (mix, card.mean_ms())).collect::<Vec<_>>(), [(1, Some(13.0)), (2, Some(14.5))]);
        assert_eq!(card.iter().map(|(_, card)| card.frames).collect::<Vec<_>>(), [29, 59]);
        assert_eq!(frames.take(), []);
        assert_eq!(Card::default().mean_ms(), None);
    }

    #[test]
    fn the_pictures_with_something_at_rest_are_counted_among_all() {
        let paced = Paced::new();
        assert_eq!(paced.so_far(), None);
        [0, 1, 0, 0b10_0001, 0b10].into_iter().for_each(|what| paced.picture(what));
        assert_eq!(paced.so_far(), Some([5, 3]));
    }

    #[test]
    fn a_frame_of_two_minds_or_of_no_list_is_left_out() {
        let mut frames = Frames::new();
        frames.ended(1);
        (0..100).for_each(|list| frames.sent(u32::from(list % 3 == 0)));
        frames.ended(2);
        frames.sent(1);
        frames.ended(3);
        (1..=3).for_each(|timed| frames.measured(timed, 10.0));
        assert_eq!(frames.take(), [(1, Card { busy_ms: 10.0, frames: 1 })]);
    }

    #[test]
    fn a_list_counts_only_when_it_was_opened_and_closed_under_one_choice() {
        let list = Recorded::default();
        let recorded = |[opened, closed]: [u32; 2]| {
            RESTING.store(opened, Relaxed);
            list.opened();
            RESTING.store(closed, Relaxed);
            list.closed();
            list.under()
        };
        assert_eq!([[2, 2], [2, 1], [0, 0], [0, 2]].map(recorded), [Some(2), None, Some(0), None]);
    }

    #[test]
    fn the_frame_being_shown_knows_its_place_in_the_turn() {
        let mut frames = Frames::new();
        let marks = |title: u32| mark(u16::from(!title.is_multiple_of(3)), Turn::new(title % 3, 3));
        assert_eq!(frames.turn(), None);
        for title in 1..=60u32 {
            (0..200).for_each(|_| frames.sent(marks(title)));
            assert_eq!(frames.turn(), Turn::new(title % 3, 3));
            frames.ended(title.into());
            (0..8).for_each(|_| frames.sent(marks(title)));
        }
        frames.measured(60, 14.0);
        frames.measured(59, 13.0);
        assert_eq!(frames.take().iter().map(|&(mix, card)| (mix, card.busy_ms)).collect::<Vec<_>>(), [(0, 14.0), (1, 13.0)]);
        (0..9).for_each(|_| frames.sent(mark(1, None)));
        assert_eq!(frames.turn(), Turn::new(0, 3).filter(|_| false), "nothing takes turns");
    }

    #[test]
    fn a_mark_holds_what_rests_and_the_place_in_the_turn() {
        for what in [0, 1, 0b10_0110, 1 << 6, 1 << 15, u16::MAX] {
            for turn in [None, Turn::new(0, 2), Turn::new(1, 2), Turn::new(4, 9), Turn::new(14, 15)] {
                let mark = mark(what, turn);
                assert_eq!((mix_of(mark), turn_of(mark)), (what, turn));
            }
        }
        assert_eq!([(0, 1), (2, 2), (0, 16), (0, 0)].map(|(place, of)| Turn::new(place, of)), [None; 4]);
    }

    #[test]
    fn frames_that_are_never_measured_are_let_go_of() {
        let mut frames = Frames::new();
        for timed in 0..1000 {
            frames.sent(0);
            frames.ended(timed);
        }
        assert_eq!((frames.timed.len(), frames.timed.front()), (KEPT, Some(&(968, 0))));
    }
}

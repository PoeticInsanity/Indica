// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12Heap;
use windows::core::Interface;

use super::{Mips, evacuation};
use crate::memory::card_budget::again::may_fill_to;
use crate::memory::{card_budget, resident};
use crate::textures::{events::Maker, heap};

mod watch;
use watch::{End, Look, Said, Watch};

const EVERY: Duration = Duration::from_millis(250);
const LONGEST: Duration = Duration::from_millis(3);
const HEAPS_A_PASS: usize = 4;
const REFUSED_MOST: u32 = 8;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_MOVED_OUT_BACK").ok().as_deref());
        tracing::info!(
            on,
            "card memory: shown textures the system moved out of a full card {} (COROQ_MOVED_OUT_BACK: off unless 1)",
            if on {
                "are copied into new heaps once the card has had room for ten seconds, heap by heap, and the old heaps \
                 are given back"
            } else {
                "stay out until the system brings them back or the title gives them up"
            }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

static GOING: AtomicBool = AtomicBool::new(false);
static ALL_LOOKED: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);
static ROUND: Mutex<Option<Round>> = Mutex::new(None);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
static DONE: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

const TEXTURES: usize = 0;
const BYTES: usize = 1;
const EMPTIED: usize = 2;
const STUCK: usize = 3;
const REFUSED: usize = 4;

fn count(what: usize, n: u64) {
    DONE[what].fetch_add(n, Relaxed);
}

fn locked<T>(of: &'static Mutex<T>) -> MutexGuard<'static, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Waiting {
    heap: usize,
    again: bool,
}

struct Round {
    held: Vec<ID3D12Heap>,
    old: Vec<usize>,
    waiting: VecDeque<Waiting>,
    moves: VecDeque<evacuation::Move>,
    placed: Vec<evacuation::Move>,
    refused: u32,
}

enum Found {
    Moves(Vec<evacuation::Move>),
    Nothing,
    Stuck,
}

impl Round {
    fn new() -> Self {
        let mut filled = heap::held_and_filled();
        filled.sort_by_key(|(_, taken)| std::cmp::Reverse(*taken));
        let waiting = filled.iter().map(|(heap, _)| Waiting { heap: heap.as_raw() as usize, again: false }).collect();
        let mut round = Self {
            held: filled.into_iter().map(|(heap, _)| heap).collect(),
            old: Vec::new(),
            waiting,
            moves: VecDeque::new(),
            placed: Vec::new(),
            refused: 0,
        };
        round.held.sort_by_key(|heap| heap.as_raw() as usize);
        round.name_old();
        round
    }

    fn name_old(&mut self) {
        self.old = self.held.iter().map(|heap| heap.as_raw() as usize).collect();
    }

    fn let_go(&mut self) {
        let taken = heap::taken_in(&self.old);
        let before = self.held.len();
        let mut taken = taken.into_iter();
        self.held.retain(|_| taken.next().is_some_and(|taken| taken != 0));
        if self.held.len() != before {
            count(EMPTIED, (before - self.held.len()) as u64);
            self.name_old();
        }
    }

    fn over(&self) -> bool {
        self.moves.is_empty() && self.waiting.is_empty()
    }

    fn choose(&mut self, m: &mut Mips) {
        self.let_go();
        if !self.moves.is_empty() {
            return;
        }
        for looked in 0..HEAPS_A_PASS {
            let Some(next) = self.waiting.pop_front() else {
                heap::leaving(None);
                return;
            };
            if next.again && looked != 0 {
                self.waiting.push_front(next);
                return;
            }
            match look_in(m, next.heap, next.again) {
                Found::Moves(moves) => {
                    heap::leaving(Some(next.heap));
                    self.moves = moves.into();
                    return;
                }
                Found::Nothing => {}
                Found::Stuck if next.again => count(STUCK, 1),
                Found::Stuck => self.waiting.push_back(Waiting { again: true, ..next }),
            }
        }
    }

    fn place(&mut self, room_for_a_block: impl Fn() -> bool) {
        let began = Instant::now();
        let mut copied = 0;
        while let Some(mut one) = self.moves.pop_front() {
            let (bytes, placed) = (one.bytes(), self.placed.len());
            let fits = card_budget::evacuate_fits(copied, placed, bytes) && began.elapsed() < LONGEST;
            if placed != 0 && !fits || !room_for_a_block() {
                self.moves.push_front(one);
                return;
            }
            let made = one.make(|new| {
                heap::afresh(&self.old, || new.texture(Maker::Thread).and_then(heap::piece_of)).is_some()
            });
            if made {
                copied += bytes;
                self.placed.push(one);
                continue;
            }
            count(REFUSED, 1);
            self.refused += 1;
            if self.refused < REFUSED_MOST {
                self.moves.push_front(one);
            } else {
                self.moves.clear();
                self.waiting.clear();
            }
            return;
        }
    }

    fn show(&mut self, m: &mut Mips) {
        for one in self.placed.drain(..) {
            let bytes = one.bytes();
            if one.show(&mut m.store, &mut m.slots) {
                count(TEXTURES, 1);
                count(BYTES, bytes);
            }
        }
    }
}

fn look_in(m: &mut Mips, target: usize, again: bool) -> Found {
    let inside = heap::pieces_in(target);
    let taken: u64 = inside.values().sum();
    let kept: Vec<(u64, u64)> = m
        .store
        .kept_pieces()
        .iter()
        .filter_map(|k| k.piece.filter(|piece| piece.0 == target).map(|piece| (k.since, piece.1)))
        .collect();
    let aside: u64 = kept.iter().map(|k| k.1).sum();
    if taken == 0 || aside.saturating_mul(2) >= taken {
        return Found::Nothing;
    }
    let (shown, order) = evacuation::candidates(&m.slots, 0, target);
    let mut moved = 0;
    let moves: Vec<evacuation::Move> = order
        .into_iter()
        .filter_map(|index| {
            let slot = &m.slots[index];
            let (old, bytes) = evacuation::movable(slot, &shown, target)?;
            moved += inside.get(&(old.made()?.as_raw() as usize)).copied().unwrap_or(0);
            evacuation::Move::of(slot, index, bytes)
        })
        .collect();
    let empties = moved.saturating_add(aside) >= taken;
    if moves.is_empty() || !(empties || again && moved.saturating_mul(2) >= taken) {
        return Found::Stuck;
    }
    let frame = crate::submission::frame::current();
    for (since, _) in kept {
        m.store.drop_kept(since, frame);
    }
    Found::Moves(moves)
}

pub(super) fn due() -> bool {
    on()
        && if GOING.load(Acquire) { !ALL_LOOKED.load(Relaxed) } else { HELD.load(Relaxed) }
        && locked(&LAST).is_none_or(|last| last.elapsed() >= EVERY)
}

fn begin() -> Option<Round> {
    *locked(&LAST) = Some(Instant::now());
    let round = locked(&ROUND).take();
    if GOING.load(Acquire) {
        HELD.store(true, Relaxed);
        return Some(round.unwrap_or_else(Round::new));
    }
    if let Some(mut round) = round {
        round.let_go();
    }
    heap::leaving(None);
    HELD.store(false, Relaxed);
    None
}

fn end(round: Round) {
    if round.over() {
        ALL_LOOKED.store(true, Release);
    }
    *locked(&ROUND) = Some(round);
}

fn go(mut with: impl FnMut(&mut dyn FnMut(&mut Mips))) {
    let Some(mut round) = begin() else { return };
    let began = Instant::now();
    let before = DONE[BYTES].load(Relaxed);
    with(&mut |m| round.choose(m));
    round.place(|| card_budget::may_bring_back(heap::BLOCK));
    if !round.placed.is_empty() {
        with(&mut |m| round.show(m));
    }
    crate::diag::hitch::note_timed(
        crate::diag::hitch::Activity::MipEvacuations,
        began.elapsed().as_micros() as u64,
        DONE[BYTES].load(Relaxed) - before,
    );
    end(round);
}

pub(super) fn run(m: &mut Mips) {
    if due() {
        go(|f| f(m));
    }
}

pub(super) fn pass() {
    if due() {
        go(|f| super::with_mips(|m| f(m)));
    }
}

pub(crate) fn second() {
    static WATCH: Mutex<Watch> = Mutex::new(Watch::NEW);
    if !on() || !heap::tracked() {
        return;
    }
    let Some(f) = card_budget::figures() else { return };
    let mut watch = locked(&WATCH);
    let all = resident::moved_out();
    let look = Look {
        outside: if watch.rests() && all < watch::OUTSIDE { all } else { resident::shown_out() },
        used: f.used,
        most: may_fill_to(&f),
        level: card_budget::pressure::level(),
        over: card_budget::pressure::over(),
    };
    let Some(said) = watch.second(crate::host::now_ms(), &look, ALL_LOOKED.load(Acquire)) else { return };
    drop(watch);
    let mb = |bytes: u64| bytes >> 20;
    match said {
        Said::Begins { outside } => {
            DONE.iter().for_each(|n| n.store(0, Relaxed));
            ALL_LOOKED.store(false, Relaxed);
            GOING.store(true, Release);
            tracing::info!(
                outside_mb = mb(outside),
                used_mb = mb(f.used),
                most_mb = mb(look.most),
                "card memory: the card has had room for a while and shown textures are still out of it: they are copied \
                 into new heaps (COROQ_MOVED_OUT_BACK)"
            );
        }
        Said::Ends(end) => {
            GOING.store(false, Release);
            let done = DONE.each_ref().map(|n| n.load(Relaxed));
            tracing::info!(
                textures = done[TEXTURES],
                copied_mb = mb(done[BYTES]),
                heaps_left = done[STUCK],
                refused = done[REFUSED],
                outside_mb = mb(look.outside),
                used_mb = mb(f.used),
                most_mb = mb(look.most),
                "card memory: the copies into new heaps stop, {} (COROQ_MOVED_OUT_BACK)",
                match end {
                    End::Back => "the shown textures are back on the card",
                    End::NoRoom => "the card holds as much as they may fill",
                    End::AllLooked => "every heap there was has been looked at",
                }
            );
        }
        Said::Judged { back, stays, out_again, wait_ms } => tracing::info!(
            back_mb = mb(back),
            stays_mb = mb(stays),
            out_again_mb = mb(out_again),
            heaps_emptied = DONE[EMPTIED].load(Relaxed),
            next_waits_s = wait_ms / 1000,
            "card memory: a minute after the copies, what came back to the card, what stayed out and what went out again \
             (COROQ_MOVED_OUT_BACK)"
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::to_card::tests::{shown, texture_of};
    use super::super::{Hosted, Name, OPS, Op, Slot};
    use super::*;

    const PLAYED: &str = "COROQ_TEST_MOVED_OUT_BACK_PLAYED";
    const QUARTER_OF_A_HEAP: u32 = 2_048;
    const MORE_THAN_A_QUARTER: u32 = 2_304;
    const SMALL: u32 = 1_152;

    #[test]
    fn nothing_is_copied_unless_asked() {
        assert_eq!([None, Some(""), Some("0"), Some(" 1 "), Some("on")].map(on_of), [false, false, false, true, false]);
    }

    fn played_here() -> bool {
        if std::env::var_os(PLAYED).is_some() {
            crate::host::install_warp_or_say_why();
            crate::host::host().expect("a device");
            assert!(on());
            return true;
        }
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("COROQ_MOVED_OUT_BACK", "1")
            .env("COROQ_CARD_SMALL_GRAIN", "0")
            .env("COROQ_D3D12_WARP", "1")
            .env(PLAYED, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && said.contains("1 passed;"),
            "{said}{}",
            String::from_utf8_lossy(&child.stderr)
        );
        false
    }

    fn heap_of(slot: &Slot) -> usize {
        let texture = texture_of(slot).texture(Maker::Thread).expect("a texture").clone();
        heap::piece_of(&texture).expect("a texture in a heap that is followed").0
    }

    fn landed(slots: &[Slot]) {
        for slot in slots {
            texture_of(slot).drained();
            texture_of(slot).set_sent(1);
        }
    }

    fn copies() -> Vec<(Arc<Hosted>, Arc<Hosted>)> {
        std::mem::take(&mut OPS.lock().unwrap().ops)
            .into_iter()
            .filter_map(|op| match op {
                Op::Copy { from, into, .. } => Some((from, into)),
                _ => None,
            })
            .collect()
    }

    fn keep(m: &mut Mips, path: u32, slot: &Slot) {
        let (name, hosted) = (Name { path, index: 0, first: 0 }, texture_of(slot));
        assert!(m.store.enter(name, [0; 14], hosted));
        m.store.release_with(name, hosted, || hosted.bytes(), |_| {}, false);
    }

    fn textures_of(m: &Mips) -> Vec<Arc<Hosted>> {
        m.slots.iter().map(|slot| texture_of(slot).clone()).collect()
    }

    #[test]
    fn every_shown_texture_leaves_the_heaps_there_were_for_new_ones() {
        if !played_here() {
            return;
        }
        let mut m = Mips { slots: [QUARTER_OF_A_HEAP; 3].map(shown).into(), ..Default::default() };
        let kept = shown(SMALL);
        let full = heap_of(&kept);
        assert!(m.slots.iter().all(|slot| heap_of(slot) == full));
        m.slots.extend([MORE_THAN_A_QUARTER, SMALL].map(shown));
        let half = heap_of(&m.slots[3]);
        let old = [full, half];
        assert!(half != full && old.contains(&heap_of(&m.slots[4])));
        landed(&m.slots);
        keep(&mut m, 1, &kept);
        let before = textures_of(&m);
        OPS.lock().unwrap().ops.clear();

        GOING.store(true, Release);
        let mut copied = Vec::new();
        go(|f| f(&mut m));
        copied.extend(copies());
        assert_eq!(copied.len(), 1, "16 MB a pass");
        assert_ne!(heap_of(&shown(SMALL)), full, "what the title shows meanwhile keeps out of the heap that empties");
        for _ in 0..20 {
            landed(&m.slots);
            go(|f| f(&mut m));
            copied.extend(copies());
        }
        assert!(m.slots.iter().all(|slot| !old.contains(&heap_of(slot))));
        assert!(before.iter().zip(&m.slots).all(|(old, slot)| !Arc::ptr_eq(old, texture_of(slot))));
        assert_eq!(copied.len(), 5);
        assert!(before.iter().all(|old| copied.iter().filter(|(from, _)| Arc::ptr_eq(from, old)).count() == 1));
        assert_eq!((m.store.kept.len(), DONE[TEXTURES].load(Relaxed)), (0, 5));
        assert!(ALL_LOOKED.load(Acquire) && !due());

        GOING.store(false, Release);
        assert!(HELD.load(Relaxed));
        go(|_| panic!("nothing to look at once it is over"));
        assert!(locked(&ROUND).is_none() && !HELD.load(Relaxed));
    }

    #[test]
    fn nothing_is_copied_while_the_card_has_no_room_for_one_more_block() {
        if !played_here() {
            return;
        }
        let mut m = Mips { slots: [QUARTER_OF_A_HEAP; 3].map(shown).into(), ..Default::default() };
        let target = heap_of(&m.slots[0]);
        assert!(m.slots.iter().all(|slot| heap_of(slot) == target));
        landed(&m.slots);
        let mut round = Round::new();
        round.choose(&mut m);
        assert_eq!((round.moves.len(), round.placed.len()), (3, 0));
        round.place(|| false);
        assert_eq!((round.moves.len(), round.placed.len(), round.refused), (3, 0, 0));
        round.place(|| true);
        assert_eq!((round.moves.len(), round.placed.len()), (2, 1));
        round.show(&mut m);
        assert_eq!(DONE[TEXTURES].load(Relaxed), 1);
    }

    #[test]
    fn a_heap_that_would_stay_waits_for_a_second_look_and_one_put_aside_is_left() {
        if !played_here() {
            return;
        }
        let mut m = Mips { slots: [QUARTER_OF_A_HEAP; 3].map(shown).into(), ..Default::default() };
        let target = heap_of(&m.slots[0]);
        assert!(m.slots.iter().all(|slot| heap_of(slot) == target));
        landed(&m.slots);
        let moves = |m: &mut Mips, again| match look_in(m, target, again) {
            Found::Moves(moves) => Some(moves.len()),
            Found::Nothing => None,
            Found::Stuck => Some(0),
        };
        assert_eq!(moves(&mut m, false), Some(3));

        let twice = |m: &mut Mips, of: usize| {
            let mut other = shown(64);
            other.record.as_mut().unwrap().shown = m.slots[of].record.as_ref().unwrap().shown.clone();
            m.slots.push(other);
        };
        twice(&mut m, 0);
        assert_eq!([false, true].map(|again| moves(&mut m, again)), [Some(0), Some(2)]);
        twice(&mut m, 1);
        assert_eq!([false, true].map(|again| moves(&mut m, again)), [Some(0), Some(0)]);

        let aside: Vec<Slot> = std::mem::take(&mut m.slots);
        for (path, slot) in (1..).zip(&aside[..2]) {
            keep(&mut m, path, slot);
        }
        m.slots.extend(aside.into_iter().nth(2));
        assert_eq!([false, true].map(|again| moves(&mut m, again)), [None, None]);
        assert_eq!(m.store.kept.len(), 2);
    }
}

// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::array::from_fn;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::given::Given;
use super::objects::{self, POSE, Pose, ROWS, STILL, Vector, jumps, less, moved_by, spin};
use super::{Block, Image, Patch, Seen, Why};
use crate::host::FastMap;

pub(super) const BOTH: u32 = 1004;
pub(super) const NOW: u32 = 717;
pub(super) const BEFORE: u32 = 1314;
pub(super) const TURNS: u32 = 1548;

const MOST: usize = 1 << 16;
const FEW: usize = 16;
const ANGLE: usize = 4;

static WENT_ON: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(crate) fn taken() -> [u64; 3] {
    WENT_ON.each_ref().map(|count| count.swap(0, Relaxed))
}

type Rows = [u8; ROWS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kept {
    before: Rows,
    shown: Option<Rows>,
}

pub(super) type Own = FastMap<u64, Kept>;

#[derive(Clone, Copy)]
struct Next {
    rows: Rows,
    turns: bool,
}

#[derive(Default)]
pub(super) struct Shown {
    instead: FastMap<Rows, Next>,
    moved: FastMap<u64, Vec<u64>>,
    widest: f64,
}

impl Shown {
    pub(super) fn widest_step(&self) -> f64 {
        self.widest
    }
}

#[derive(Clone, Copy)]
struct Lot {
    now: u64,
    held: u64,
    step: usize,
    many: usize,
}

impl Lot {
    fn of(&(name, block, held): &Given) -> Option<Lot> {
        let (held, step) = if name == BOTH { (block.at + ROWS as u64, 2 * POSE) } else { (held, POSE) };
        let many = block.len as usize / step;
        (1..=MOST).contains(&many).then_some(Lot { now: block.at, held, step, many })
    }

    fn len(&self) -> usize {
        (self.many - 1) * self.step + ROWS
    }

    fn places(self) -> impl Iterator<Item = usize> {
        (0..self.many).map(move |n| n * self.step)
    }

    fn turns(&self, seen: &Seen) -> Option<u64> {
        let of_all = |(_, turns, wheels): &&Given| *wheels == self.now && turns.len as usize >= ANGLE * self.many;
        seen.turns.iter().find(of_all).filter(|_| self.step == 2 * POSE).map(|(_, turns, _)| turns.at)
    }
}

pub(super) fn lots(seen: &Seen) -> impl Iterator<Item = (Block, Option<u64>)> {
    seen.instances.iter().map(|&(name, lot, held)| (lot, (name != BOTH).then_some(held)))
}

fn drawn_from(seen: &Seen) -> Vec<(u64, usize)> {
    let mut lots: Vec<_> = seen.instances.iter().chain(&seen.alone).map(|(_, lot, _)| (lot.at, lot.len as usize)).collect();
    lots.sort_unstable();
    lots.dedup();
    lots
}

fn piece_of(&(at, len): &(u64, usize), pieces: &[Range<u64>]) -> Option<usize> {
    pieces.iter().position(|piece| piece.start <= at && at + len as u64 <= piece.end)
}

fn own_and_others(lots: &[(u64, usize)], pieces: &[Range<u64>]) -> Vec<Option<bool>> {
    let mut many = vec![0; pieces.len()];
    lots.iter().filter_map(|lot| piece_of(lot, pieces)).for_each(|piece| many[piece] += 1);
    let long = |piece: usize| pieces[piece].end - pieces[piece].start;
    let most = |piece: usize| {
        let of_its_heap = (0..pieces.len()).filter(|&other| long(other) == long(piece));
        of_its_heap.map(|other| many[other]).max().filter(|&most| most != 0)
    };
    (0..pieces.len()).map(|piece| most(piece).map(|most| many[piece] == most)).collect()
}

pub(super) fn in_its_own_places(seen: &Seen, pieces: &[Range<u64>]) -> Vec<(u64, usize)> {
    let mut lots = drawn_from(seen);
    let own = own_and_others(&lots, pieces);
    lots.retain(|lot| piece_of(lot, pieces).is_some_and(|piece| own[piece] == Some(true)));
    lots
}

pub(super) fn places_of_others(seen: &Seen, pieces: &[Range<u64>]) -> Vec<Range<u64>> {
    let own = own_and_others(&drawn_from(seen), pieces);
    pieces.iter().zip(own).filter(|(_, own)| *own == Some(false)).map(|(piece, _)| piece.clone()).collect()
}

pub(super) fn wanted(name: u32) -> bool {
    [BOTH, NOW, BEFORE].contains(&name)
}

pub(super) fn apart(now: Block, before: Block) -> bool {
    before.at != now.at && before.len == now.len
}

pub(super) fn few(lot: Block) -> bool {
    (1..=FEW).contains(&(lot.len as usize / POSE))
}

fn rows(of: &[u8], from: usize) -> &Rows {
    of[from..].first_chunk().expect("an instance is within its lot")
}

fn further(now: &Rows, before: &Rows, ahead: f64, flown: Vector) -> Option<(Rows, f64)> {
    if ahead == -1.0 {
        return Some((*before, 0.0));
    }
    let [now, before] = [now, before].map(|rows| Pose::of_axes(rows));
    if !now.has_axes() || !before.has_axes() || jumps(&now, &before, flown, None) {
        return None;
    }
    let push = less(now.place(), before.place()).map(|step| step * ahead);
    let spin = spin(&now, &before, ahead);
    let turned = spin.map_or(now, |spin| now.turned(&spin));
    Some((turned.pushed(push).axes(), moved_by(push, spin.as_ref())))
}

pub(super) fn patches(
    image: &Image<'_>, seen: &Seen, ahead: f32, flown: [f32; 3], own: Option<&Own>, out: &mut Vec<Patch>,
) -> Result<Shown, Why> {
    let (mut shown, mut went_on) = (Shown::default(), 0);
    if ahead == 0.0 {
        return Ok(shown);
    }
    let (ahead, flown) = (f64::from(ahead), flown.map(f64::from));
    let lots: Vec<Lot> = seen.instances.iter().filter_map(Lot::of).collect();
    let pieces: Vec<(u64, usize)> = lots.iter().flat_map(|lot| [lot.now, lot.held].map(|at| (at, lot.len()))).collect();
    let room = image.bytes(&pieces).ok_or(Why::Unread)?;
    let mut left = &room[..];
    for lot in lots {
        let (nows, rest) = left.split_at(lot.len());
        let (helds, rest) = rest.split_at(lot.len());
        left = rest;
        let (mut moved, turns) = (Vec::new(), lot.turns(seen).is_some());
        for from in lot.places() {
            let (now, held) = (rows(nows, from), rows(helds, from));
            let kept = own.and_then(|own| own.get(&(lot.held + from as u64)));
            if let Some(shown) = kept.and_then(|kept| kept.shown) {
                out.push(Patch { at: lot.held + from as u64, was: held.into(), now: shown.into() });
            }
            if now == held {
                continue;
            }
            let before = kept.map_or(held, |kept| &kept.before);
            let Some((next, by)) = (now != before).then(|| further(now, before, ahead, flown)).flatten() else { continue };
            if next != *now {
                shown.widest = shown.widest.max(by);
                let turns = turns || shown.instead.get(now).is_some_and(|known| known.turns);
                shown.instead.insert(*now, Next { rows: next, turns });
                moved.push(from as u64);
                went_on += 1;
                out.push(Patch { at: lot.now + from as u64, was: now.into(), now: next.into() });
            }
        }
        if !moved.is_empty() || !shown.moved.contains_key(&lot.now) {
            shown.moved.insert(lot.now, moved);
        }
    }
    WENT_ON[0].fetch_add(went_on, Relaxed);
    Ok(shown)
}

pub(super) fn alone(
    image: &Image<'_>, seen: &Seen, shown: &Shown, (objects, again): (&objects::Shown, bool), out: &mut Vec<Patch>,
) -> Result<Vec<Given>, Why> {
    let mut with_the_body = Vec::new();
    if shown.instead.is_empty() && objects.is_empty() {
        return Ok(with_the_body);
    }
    let others = seen.alone.iter().filter(|(_, lot, _)| !shown.moved.contains_key(&lot.at));
    let lots: Vec<(u64, usize)> = others.map(|(_, lot, _)| (lot.at, (lot.len as usize / POSE - 1) * POSE + ROWS)).collect();
    let (room, known) = (image.bytes(&lots).ok_or(Why::Unread)?, out.len());
    let mut left = &room[..];
    for (at, len) in lots {
        let (bytes, rest) = left.split_at(len);
        left = rest;
        for from in (0..len).step_by(POSE) {
            let now = rows(bytes, from);
            let with_its_object = || {
                let pose = Pose::of_axes(now);
                let moved = objects.of(&pose, Some(STILL))?;
                if moved.with_the_body {
                    with_the_body.push((0, Block { at: at + from as u64, len: POSE as u32 }, 0));
                }
                Some(moved.shown(&pose, STILL).axes())
            };
            let with_others = shown.instead.get(now).map(|next| next.rows);
            if let Some(next) = with_others.or_else(with_its_object).filter(|next| again || next != now) {
                out.push(Patch { at: at + from as u64, was: now.into(), now: next.into() });
            }
        }
    }
    WENT_ON[1].fetch_add((out.len() - known) as u64, Relaxed);
    Ok(with_the_body)
}

fn part_of_the_way(now: &Rows, before: &Rows, shown: &Rows, angle: f64, part: f64) -> Rows {
    let at = |rows: &Rows, n: usize| f64::from(f32::from_le_bytes(from_fn(|k| rows[4 * n + k])));
    let (sine, cosine) = angle.sin_cos();
    let back = |n: usize| match n / 4 {
        1 => cosine * at(now, n) - sine * at(now, n + 4),
        2 => sine * at(now, n - 4) + cosine * at(now, n),
        _ => at(now, n),
    };
    let of = |n: usize| if n % 4 == 3 { at(shown, n) } else { part * at(before, n) + (1.0 - part) * back(n) };
    let rows: [f32; ROWS / 4] = from_fn(|n| of(n) as f32);
    from_fn(|n| rows[n / 4].to_le_bytes()[n % 4])
}

fn turned(image: &Image<'_>, lot: Lot, turns: u64, part: f64, told: &mut [Patch], own: &mut Own) -> Result<(), Why> {
    let of = |patch: &Patch| {
        let from = patch.at - lot.held;
        [(turns + from / lot.step as u64 * ANGLE as u64, ANGLE), (lot.now + from, ROWS)]
    };
    let mut room = vec![0; told.len() * (ANGLE + ROWS)];
    if !(image.read_all)(&told.iter().flat_map(of).collect::<Vec<_>>(), &mut room) {
        return Err(Why::Unread);
    }
    let mut many = 0;
    for (patch, bytes) in told.iter_mut().zip(room.as_chunks::<{ ANGLE + ROWS }>().0) {
        let angle = f32::from_le_bytes(from_fn(|n| bytes[n]));
        if angle == 0.0 || !angle.is_finite() {
            continue;
        }
        let shown = *rows(&patch.now, 0);
        patch.now = part_of_the_way(rows(bytes, ANGLE), rows(&patch.was, 0), &shown, angle.into(), part).into();
        if let Some(kept) = own.get_mut(&patch.at) {
            kept.shown = Some(shown);
        }
        many += 1;
    }
    WENT_ON[2].fetch_add(many, Relaxed);
    Ok(())
}

pub(super) fn before(image: &Image<'_>, seen: &Seen, shown: &Shown, ahead: f32, out: &mut Vec<Patch>) -> Result<Own, Why> {
    let (mut own, mut room) = (Own::default(), Vec::new());
    if shown.instead.is_empty() {
        return Ok(own);
    }
    for lot in seen.instances.iter().filter_map(Lot::of) {
        let asked: Vec<(u64, usize)> = match shown.moved.get(&lot.held) {
            Some(moved) => moved.iter().filter(|&&from| from < lot.len() as u64).map(|from| (lot.held + from, ROWS)).collect(),
            None => vec![(lot.held, lot.len())],
        };
        room.resize(asked.iter().map(|(_, len)| len).sum(), 0);
        if !(image.read_all)(&asked, &mut room) {
            return Err(Why::Unread);
        }
        let (mut left, known, turns) = (room.as_slice(), out.len(), lot.turns(seen));
        let waits_for_its_angle = |next: &Next| next.turns && turns.is_none() && lot.step == 2 * POSE;
        for (at, len) in asked {
            let (held, rest) = left.split_at(len);
            left = rest;
            for from in (0..len).step_by(lot.step) {
                let was = rows(held, from);
                if let Some(next) = shown.instead.get(was).filter(|next| !waits_for_its_angle(next)) {
                    out.push(Patch { at: at + from as u64, was: was.into(), now: next.rows.into() });
                    own.insert(at + from as u64, Kept { before: *was, shown: None });
                }
            }
        }
        let part = 1.0 - f64::from(ahead);
        if let Some(turns) = turns.filter(|_| (0.0..1.0).contains(&part)) {
            turned(image, lot, turns, part, &mut out[known..], &mut own)?;
        }
    }
    Ok(own)
}

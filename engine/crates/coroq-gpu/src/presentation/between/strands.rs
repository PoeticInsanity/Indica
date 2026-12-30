// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::sync::Once;

use super::camera::Camera;
use super::objects::{Hand, POSE, Pose, ROWS, STILL, Shown, Vector, jumps, less, onward};
use super::given::Given;
use super::next_body::Follow;
use super::{Block, Image, Patch, Seen, Why};
use crate::host::FastMap;

pub(super) const NAME: u32 = 184;

pub(super) const RECORD: usize = 176;
pub(super) const NOW: usize = 48;
const HELD: usize = NOW + ROWS;
const MOST: usize = 1024 * RECORD;
const SAME_PLACE: f64 = 1e-4;

type Rows = [u8; ROWS];

pub(super) type Own = FastMap<u64, Rows>;

struct Record {
    at: u64,
    now: Pose,
    held: Pose,
}

fn read(image: &Image<'_>, seen: &Seen) -> Result<Vec<Record>, Why> {
    let whole = seen.strands.iter().map(|(_, card, _)| (card.at, card.len as usize / RECORD * RECORD));
    let cards: Vec<_> = whole.filter(|(_, len)| (RECORD..=MOST).contains(len)).collect();
    let room = image.bytes(&cards).ok_or(Why::Unread)?;
    let (mut left, mut records) = (&room[..], Vec::new());
    for (at, len) in cards {
        let (card, rest) = left.split_at(len);
        left = rest;
        for (n, record) in card.chunks_exact(RECORD).enumerate() {
            let [now, held] = [NOW, HELD].map(|from| Pose::of_rows(&record[from..]));
            if now.is_a_place() && held.is_a_place() {
                records.push(Record { at: at + (n * RECORD + NOW) as u64, now, held });
            }
        }
    }
    Ok(records)
}

fn worn(mut places: Vec<Vector>, objects: &[Patch]) -> Vec<Vector> {
    let mut worn = Vec::new();
    for object in objects.iter().filter(|object| object.was.len() >= POSE) {
        if places.is_empty() {
            break;
        }
        let stands = Pose::of(&object.was).place();
        places.retain(|&place| {
            let there = less(place, stands).iter().all(|apart| apart.abs() <= SAME_PLACE);
            worn.extend(there.then_some(place));
            !there
        });
    }
    worn
}

pub(super) fn patches(
    image: &Image<'_>, seen: &Seen, ahead: f32, camera: &Camera, own: Option<&Own>, first_object: usize, out: &mut Vec<Patch>,
) -> Result<Vec<Given>, Why> {
    let mut with_the_body = Vec::new();
    if ahead == 0.0 && camera.shift == [0.0; 3] {
        return Ok(with_the_body);
    }
    let (records, mut places) = (read(image, seen)?, Vec::new());
    for place in records.iter().map(|record| record.now.place()) {
        if !places.contains(&place) {
            places.push(place);
        }
    }
    let [flown, shift] = [camera.moved, camera.shift].map(|by| by.map(f64::from));
    let (ahead, back, hand) = (f64::from(ahead), less(STILL, shift), Hand::of(camera));
    let eye = camera.minus.map(f64::from);
    let mut goes_on = |at: u64, now: Pose, held: &Pose| {
        if let Some((push, spin)) = camera.body.as_ref().and_then(|body| body.carries(&now, held, Some(eye))) {
            with_the_body.push((NAME, Block { at: at - NOW as u64, len: RECORD as u32 }, 0));
            return spin.map_or(now, |spin| now.turned(&spin)).pushed(less(push, shift));
        }
        if ahead == 0.0 || now.same(held) || jumps(&now, held, flown, None) {
            return now.pushed(back);
        }
        let (push, spin) = onward(&now, held, ahead, hand.as_ref());
        spin.map_or(now, |spin| now.turned(&spin)).pushed(less(push, shift))
    };
    let (worn, known) = (worn(places, &out[first_object..]), out.len());
    let again = camera.body.as_ref().is_some_and(Follow::is_told_again);
    for Record { at, now, held } in records.into_iter().filter(|record| worn.contains(&record.now.place())) {
        let before = own.and_then(|own| own.get(&(at + ROWS as u64))).map_or(held, |rows| Pose::of_rows(rows));
        let on = if ahead == -1.0 { before.pushed(back) } else { goes_on(at, now, &before) };
        let [was, now] = [[now, held], [on, held.pushed(back)]].map(|poses| poses.map(|pose| pose.rows()).concat());
        if again || was != now {
            out.push(Patch { at, was: was.into(), now: now.into() });
        }
    }
    static SAID: Once = Once::new();
    if out.len() > known {
        SAID.call_once(|| {
            tracing::info!(
                target: "coroq_gpu::host",
                groups = out.len() - known,
                "the image in the middle: strands of hair go half a step on with whoever wears them (said once)"
            );
        });
    }
    Ok(with_the_body)
}

pub(super) fn before(
    image: &Image<'_>, seen: &Seen, camera: &Camera, shown: &Shown, known: Option<&Own>, out: &mut Vec<Patch>,
) -> Result<Own, Why> {
    let (mut own, eye) = (Own::default(), camera.minus.map(f64::from));
    if shown.is_empty() {
        return Ok(own);
    }
    for Record { at, held, .. } in read(image, seen)? {
        let at = at + ROWS as u64;
        if known.is_some_and(|known| known.contains_key(&at)) {
            continue;
        }
        if let Some(moved) = shown.of(&held, Some(eye)) {
            let was = held.rows();
            out.push(Patch { at, was: was.into(), now: moved.shown(&held, STILL).rows().into() });
            own.insert(at, was);
        }
    }
    Ok(own)
}

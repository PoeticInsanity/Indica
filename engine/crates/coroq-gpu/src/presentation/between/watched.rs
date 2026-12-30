// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;

use super::objects::POSE;
use super::{Image, Patch, Seen, bones, instances};
use crate::host::FastSet;

const FAR: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    Card,
    Bones,
    BonesBefore,
    Lot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) of: Of,
    pub(crate) name: u32,
    pub(crate) at: u64,
    pub(crate) len: usize,
    pub(crate) with: u64,
}

impl Place {
    pub(crate) fn stands(&self, bytes: &[u8]) -> [[f32; 3]; 2] {
        let float = |at: usize| f32::from_le_bytes(from_fn(|n| bytes[at + n]));
        let pose = |from: usize| from_fn(|n| if from + POSE <= bytes.len() { float(from + 48 + 4 * n) } else { 0.0 });
        if self.of == Of::Card {
            return [pose(0), pose(POSE)];
        }
        let each = if self.of == Of::Lot { 2 * POSE } else { bones::BONE };
        let many = (bytes.len() / each).max(1) as f32;
        let mean = |from: usize| from_fn(|n| (0..bytes.len() / each).map(|k| float(k * each + from + 16 * n + 12)).sum::<f32>() / many);
        [mean(0), if self.of == Of::Lot { mean(48) } else { [0.0; 3] }]
    }
}

pub(crate) fn far(a: [f32; 3], b: [f32; 3]) -> bool {
    let far = (0..3).map(|n| (a[n] - b[n]) * (a[n] - b[n])).sum::<f32>();
    !(far <= FAR * FAR)
}

pub(crate) fn less(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    from_fn(|n| a[n] - b[n])
}

pub(crate) fn places(image: &Image<'_>, seen: &Seen) -> Vec<Place> {
    let of = |of: Of, name: u32, at: u64, len: usize, with: u64| Place { of, name, at, len, with };
    let mut places: Vec<_> = seen
        .objects
        .iter()
        .filter(|(_, card, _)| card.len as usize >= POSE)
        .map(|&(name, card, view)| of(Of::Card, name, card.at, (card.len as usize).min(2 * POSE), view))
        .collect();
    let lots = seen.instances.iter().filter(|(name, lot, _)| *name == instances::BOTH && lot.len as usize >= 2 * POSE);
    places.extend(lots.map(|&(name, lot, _)| of(Of::Lot, name, lot.at, lot.len as usize / (2 * POSE) * (2 * POSE), 0)));
    let (room, mut once) = (bones::room(seen), FastSet::<u32>::default());
    for ([now, before, many], with) in room.into_iter().flat_map(|_| bones::all_told(image, seen)) {
        let Some(room) = room.filter(|_| many != 0 && now != before && once.insert(now)) else { continue };
        let at = |first: u32| room.at + u64::from(first) * bones::BONE as u64;
        let len = many as usize * bones::BONE;
        if [now, before].iter().all(|&first| (u64::from(first) + u64::from(many)) * bones::BONE as u64 <= room.len.into()) {
            places.push(of(Of::Bones, many, at(now), len, with));
            places.push(of(Of::BonesBefore, many, at(before), len, with));
        }
    }
    places
}

pub(crate) struct Astray {
    pub(crate) place: Place,
    pub(crate) in_the_title: [f32; 3],
    pub(crate) in_between: [f32; 3],
}

pub(crate) fn astray(places: &[Place], title: &[u8], between: &[u8]) -> Vec<Astray> {
    let mut from = 0;
    let stood: Vec<_> = places
        .iter()
        .map(|place| {
            let all = from..from + place.len;
            from = all.end;
            [title, between].map(|bytes| place.stands(&bytes[all.clone()]))
        })
        .collect();
    let step = |n: usize, k: usize| match places[n].of {
        Of::Bones => less(stood[n][k][0], stood[n + 1][k][0]),
        _ => less(stood[n][k][0], stood[n][k][1]),
    };
    let steps = |n: &usize| match places[*n].of {
        Of::Card => places[*n].len == 2 * POSE,
        of => of != Of::BonesBefore,
    };
    let told = |n: usize| Astray { place: places[n], in_the_title: step(n, 0), in_between: step(n, 1) };
    (0..places.len()).filter(steps).map(told).filter(|told| far(told.in_the_title, told.in_between)).collect()
}

pub(crate) fn laid(places: &[Place], bytes: &mut [u8], patches: &[Patch]) {
    let mut from = 0;
    for place in places {
        let (start, end) = (place.at, place.at + place.len as u64);
        let ends = |patch: &Patch| patch.at + patch.now.len() as u64;
        for patch in patches[patches.partition_point(|patch| ends(patch) <= start)..].iter().take_while(|patch| patch.at < end) {
            let (first, last) = (patch.at.max(start), ends(patch).min(end));
            let of = &patch.now[(first - patch.at) as usize..(last - patch.at) as usize];
            bytes[from + (first - start) as usize..from + (last - start) as usize].copy_from_slice(of);
        }
        from += place.len;
    }
}
